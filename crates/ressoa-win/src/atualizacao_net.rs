//! Rede e assinatura da atualização automática, sem crate novo: WinHTTP (download) e CNG (SHA-256 e ECDSA P-256).
use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows::core::{w, Owned, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_INTERNET_SCHEME_HTTPS, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::Cryptography::{
    BCryptCreateHash, BCryptFinishHash, BCryptHashData, BCryptImportKeyPair,
    BCryptOpenAlgorithmProvider, BCryptVerifySignature, BCRYPT_ALG_HANDLE, BCRYPT_ECCKEY_BLOB,
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    BCRYPT_FLAGS, BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS,
    BCRYPT_SHA256_ALGORITHM,
};

const AGENTE: &str = "Ressoa";
/// Timeout de cada operação de rede (resolver, conectar, enviar, receber).
const TIMEOUT_MS: i32 = 30_000;
const BLOCO: usize = 64 * 1024;

fn erro_win(contexto: &str) -> impl FnOnce(windows::core::Error) -> String + '_ {
    move |e| format!("{contexto}: {e}")
}

// ---------------------------------------------------------------- API pública

/// Baixa `url` (só `https://`) e devolve o corpo; erro se passar de `limite` bytes.
pub fn baixar_bytes(url: &str, limite: usize) -> Result<Vec<u8>, String> {
    let mut corpo = Vec::new();
    transmitir(url, &mut |bloco| {
        if corpo.len() + bloco.len() > limite {
            return Err(format!("a resposta passa de {limite} bytes"));
        }
        corpo.extend_from_slice(bloco);
        Ok(())
    })?;
    Ok(corpo)
}

/// Baixa `url` (só `https://`) e devolve o corpo como texto UTF-8; erro se passar de `limite` bytes.
pub fn baixar_texto(url: &str, limite: usize) -> Result<String, String> {
    String::from_utf8(baixar_bytes(url, limite)?)
        .map_err(|_| "a resposta não é texto UTF-8".to_string())
}

/// Baixa `url` para `destino` (criado ou truncado) calculando o SHA-256 no caminho. Erro se o arquivo passar de
/// `tamanho_esperado` ou terminar com outro tamanho; em qualquer erro o arquivo parcial é apagado.
/// `progresso(baixado, tamanho_esperado)` roda a cada bloco gravado.
pub fn baixar_arquivo(
    url: &str,
    destino: &Path,
    tamanho_esperado: u64,
    progresso: &mut dyn FnMut(u64, u64),
) -> Result<[u8; 32], String> {
    let r = gravar(url, destino, tamanho_esperado, progresso);
    if r.is_err() {
        let _ = std::fs::remove_file(destino);
    }
    r
}

/// SHA-256 do conteúdo de um arquivo, lido em blocos.
pub fn sha256_arquivo(p: &Path) -> Result<[u8; 32], String> {
    let mut f =
        File::open(p).map_err(|e| format!("não foi possível abrir {}: {e}", p.display()))?;
    let mut sha = Sha256::novo()?;
    let mut buf = vec![0u8; BLOCO];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("falha ao ler {}: {e}", p.display()))?;
        if n == 0 {
            return sha.finalizar();
        }
        sha.atualizar(&buf[..n])?;
    }
}

/// ECDSA P-256 com SHA-256: `chave_xy` é X||Y (64 bytes), `assinatura_rs` é r||s (64 bytes). Qualquer falha
/// (chave que não está na curva, assinatura de outro tamanho, erro do CNG) conta como assinatura inválida.
pub fn verificar_assinatura(chave_xy: &[u8; 64], mensagem: &[u8], assinatura_rs: &[u8]) -> bool {
    assinatura_rs.len() == 64 && verificar(chave_xy, mensagem, assinatura_rs).is_ok()
}

// ---------------------------------------------------------------- WinHTTP

/// Handle do WinHTTP, fechado no `Drop`.
struct Http(*mut c_void);

impl Http {
    fn novo(h: *mut c_void, contexto: &str) -> Result<Self, String> {
        if h.is_null() {
            Err(format!(
                "{contexto}: {}",
                windows::core::Error::from_thread()
            ))
        } else {
            Ok(Self(h))
        }
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        // SAFETY: handle devolvido pelo WinHTTP, só nosso, fechado uma única vez.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Sessão, conexão e requisição vivas; a ordem dos campos é a ordem de fechamento (requisição primeiro).
struct Resposta {
    req: Http,
    _conexao: Http,
    _sessao: Http,
}

impl Resposta {
    /// Lê até `buf.len()` bytes do corpo; 0 é o fim.
    fn ler(&self, buf: &mut [u8]) -> Result<usize, String> {
        let mut lidos = 0u32;
        // SAFETY: `buf` é válido para `buf.len()` bytes durante a chamada.
        unsafe {
            WinHttpReadData(
                self.req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut lidos,
            )
        }
        .map_err(erro_win("WinHttpReadData"))?;
        Ok(lidos as usize)
    }
}

struct Alvo {
    seguro: bool,
    porta: u16,
    host: String,
    caminho: String,
    com_credenciais: bool,
}

impl Alvo {
    /// `https://`; em debug também o `127.0.0.1` local (testes). Nunca credenciais na URL.
    fn validar(&self) -> Result<(), String> {
        let local = cfg!(debug_assertions) && self.host == "127.0.0.1";
        if self.com_credenciais || self.host.is_empty() || !(self.seguro || local) {
            return Err("URL recusada (host ou credenciais inesperados)".into());
        }
        Ok(())
    }
}

fn esquema_permitido(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:"))
}

/// Texto de um trecho que o `WinHttpCrackUrl` apontou para dentro da URL.
///
/// # Safety
/// `p` é nulo ou aponta para `n` `u16` válidos.
unsafe fn trecho(p: PWSTR, n: u32) -> String {
    if p.is_null() || n == 0 {
        return String::new();
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p.0, n as usize))
}

fn decompor(url: &str) -> Result<Alvo, String> {
    if !esquema_permitido(url) {
        return Err("URL recusada (só https:// é permitido)".into());
    }
    let wide: Vec<u16> = url.encode_utf16().collect();
    // Comprimento -1 com ponteiro nulo: o WinHTTP devolve ponteiros para dentro de `wide`.
    let mut c = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwSchemeLength: u32::MAX,
        dwHostNameLength: u32::MAX,
        dwUserNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..Default::default()
    };
    // SAFETY: `wide` e `c` vivem até o fim da função; os ponteiros devolvidos apontam para dentro de `wide`.
    unsafe { WinHttpCrackUrl(&wide, 0, &mut c) }.map_err(|e| format!("URL recusada ({e})"))?;
    // SAFETY: idem, `wide` ainda está vivo e os comprimentos vieram do WinHTTP.
    let (host, caminho, extra) = unsafe {
        (
            trecho(c.lpszHostName, c.dwHostNameLength),
            trecho(c.lpszUrlPath, c.dwUrlPathLength),
            trecho(c.lpszExtraInfo, c.dwExtraInfoLength),
        )
    };
    let alvo = Alvo {
        seguro: c.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS,
        porta: c.nPort,
        host,
        caminho: if caminho.is_empty() {
            format!("/{extra}")
        } else {
            caminho + &extra
        },
        com_credenciais: c.dwUserNameLength != 0,
    };
    alvo.validar()?;
    Ok(alvo)
}

fn abrir_sessao() -> Result<Http, String> {
    let agente = HSTRING::from(AGENTE);
    // SAFETY: `agente` é uma string terminada em nulo viva durante a chamada; proxy automático do sistema.
    let h = unsafe {
        WinHttpOpen(
            &agente,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    let sessao = Http::novo(h, "WinHttpOpen")?;
    // SAFETY: handle de sessão válido.
    unsafe { WinHttpSetTimeouts(sessao.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) }
        .map_err(erro_win("WinHttpSetTimeouts"))?;
    Ok(sessao)
}

fn conectar(sessao: &Http, alvo: &Alvo) -> Result<Http, String> {
    let host = HSTRING::from(alvo.host.as_str());
    // SAFETY: sessão válida; `host` é terminada em nulo e vive durante a chamada.
    let h = unsafe { WinHttpConnect(sessao.0, &host, alvo.porta, 0) };
    Http::novo(h, "WinHttpConnect")
}

fn abrir_requisicao(conexao: &Http, alvo: &Alvo) -> Result<Http, String> {
    let caminho = HSTRING::from(alvo.caminho.as_str());
    let flags = if alvo.seguro {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    // SAFETY: conexão válida; strings terminadas em nulo vivas durante a chamada; sem tipos aceitos explícitos.
    let h = unsafe {
        WinHttpOpenRequest(
            conexao.0,
            w!("GET"),
            &caminho,
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            flags,
        )
    };
    let req = Http::novo(h, "WinHttpOpenRequest")?;
    // Segue redirects (o GitHub manda para objects.githubusercontent.com), mas nunca de https para http.
    let politica = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP.to_ne_bytes();
    // SAFETY: requisição válida; o valor da opção é um DWORD.
    unsafe {
        WinHttpSetOption(
            Some(req.0.cast_const()),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&politica),
        )
    }
    .map_err(erro_win("WinHttpSetOption"))?;
    Ok(req)
}

fn status(req: &Http) -> Result<u32, String> {
    let mut codigo = 0u32;
    let mut tamanho = std::mem::size_of::<u32>() as u32;
    // SAFETY: com FLAG_NUMBER o WinHTTP grava um DWORD em `codigo`.
    unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut codigo as *mut u32).cast()),
            &mut tamanho,
            null_mut(),
        )
    }
    .map_err(erro_win("WinHttpQueryHeaders"))?;
    Ok(codigo)
}

/// Envia o GET, espera os cabeçalhos e exige HTTP 200.
fn enviar(req: &Http) -> Result<(), String> {
    // SAFETY: requisição válida, sem cabeçalhos extras nem corpo.
    unsafe { WinHttpSendRequest(req.0, None, None, 0, 0, 0) }
        .map_err(erro_win("WinHttpSendRequest"))?;
    // SAFETY: requisição já enviada.
    unsafe { WinHttpReceiveResponse(req.0, null_mut()) }
        .map_err(erro_win("WinHttpReceiveResponse"))?;
    match status(req)? {
        200 => Ok(()),
        s => Err(format!("o servidor respondeu HTTP {s}")),
    }
}

fn abrir_resposta(url: &str) -> Result<Resposta, String> {
    let alvo = decompor(url)?;
    let sessao = abrir_sessao()?;
    let conexao = conectar(&sessao, &alvo)?;
    let req = abrir_requisicao(&conexao, &alvo)?;
    enviar(&req)?;
    Ok(Resposta {
        req,
        _conexao: conexao,
        _sessao: sessao,
    })
}

/// Abre `url` e entrega o corpo em blocos a `consumir` até o fim ou o primeiro erro.
fn transmitir(
    url: &str,
    consumir: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let resposta = abrir_resposta(url)?;
    let mut buf = vec![0u8; BLOCO];
    loop {
        let n = resposta.ler(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        consumir(&buf[..n])?;
    }
}

fn gravar(
    url: &str,
    destino: &Path,
    esperado: u64,
    progresso: &mut dyn FnMut(u64, u64),
) -> Result<[u8; 32], String> {
    let mut arquivo = File::create(destino)
        .map_err(|e| format!("não foi possível criar {}: {e}", destino.display()))?;
    let mut sha = Sha256::novo()?;
    let mut baixado = 0u64;
    transmitir(url, &mut |bloco| {
        baixado += bloco.len() as u64;
        if baixado > esperado {
            return Err(format!(
                "o arquivo passa do tamanho esperado ({esperado} bytes)"
            ));
        }
        sha.atualizar(bloco)?;
        arquivo
            .write_all(bloco)
            .map_err(|e| format!("falha ao gravar: {e}"))?;
        progresso(baixado, esperado);
        Ok(())
    })?;
    if baixado != esperado {
        return Err(format!(
            "o arquivo veio com {baixado} bytes e eram esperados {esperado}"
        ));
    }
    sha.finalizar()
}

// ---------------------------------------------------------------- CNG

fn abrir_algoritmo(id: PCWSTR) -> Result<Owned<BCRYPT_ALG_HANDLE>, String> {
    let mut h = BCRYPT_ALG_HANDLE(null_mut());
    // SAFETY: `h` é local; em sucesso o `Owned` assume a posse do provedor aberto.
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut h,
            id,
            PCWSTR::null(),
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .ok()
        .map_err(erro_win("BCryptOpenAlgorithmProvider"))?;
        Ok(Owned::new(h))
    }
}

fn abrir_ecdsa() -> Result<Owned<BCRYPT_ALG_HANDLE>, String> {
    abrir_algoritmo(BCRYPT_ECDSA_P256_ALGORITHM)
}

/// SHA-256 incremental. O hash fecha antes do provedor (ordem dos campos).
struct Sha256 {
    hash: Owned<BCRYPT_HASH_HANDLE>,
    _alg: Owned<BCRYPT_ALG_HANDLE>,
}

impl Sha256 {
    fn novo() -> Result<Self, String> {
        let alg = abrir_algoritmo(BCRYPT_SHA256_ALGORITHM)?;
        let mut h = BCRYPT_HASH_HANDLE(null_mut());
        // SAFETY: provedor válido; o CNG aloca o objeto de hash; o `Owned` assume a posse do handle.
        unsafe {
            BCryptCreateHash(*alg, &mut h, None, None, 0)
                .ok()
                .map_err(erro_win("BCryptCreateHash"))?;
            Ok(Self {
                hash: Owned::new(h),
                _alg: alg,
            })
        }
    }

    fn atualizar(&mut self, dados: &[u8]) -> Result<(), String> {
        // SAFETY: hash válido.
        unsafe { BCryptHashData(*self.hash, dados, 0) }
            .ok()
            .map_err(erro_win("BCryptHashData"))
    }

    fn finalizar(self) -> Result<[u8; 32], String> {
        let mut saida = [0u8; 32];
        // SAFETY: hash válido; a saída tem o tamanho de um SHA-256.
        unsafe { BCryptFinishHash(*self.hash, &mut saida, 0) }
            .ok()
            .map_err(erro_win("BCryptFinishHash"))?;
        Ok(saida)
    }
}

fn sha256_bytes(dados: &[u8]) -> Result<[u8; 32], String> {
    let mut sha = Sha256::novo()?;
    sha.atualizar(dados)?;
    sha.finalizar()
}

/// Importa X||Y como chave pública ECDSA P-256 (`BCRYPT_ECCKEY_BLOB` + X + Y). O CNG recusa ponto fora da curva.
fn importar_publica(
    alg: BCRYPT_ALG_HANDLE,
    xy: &[u8; 64],
) -> Result<Owned<BCRYPT_KEY_HANDLE>, String> {
    const CABECALHO: usize = std::mem::size_of::<BCRYPT_ECCKEY_BLOB>();
    let cab = BCRYPT_ECCKEY_BLOB {
        dwMagic: BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
        cbKey: 32,
    };
    let mut blob = [0u8; CABECALHO + 64];
    blob[..4].copy_from_slice(&cab.dwMagic.to_le_bytes());
    blob[4..CABECALHO].copy_from_slice(&cab.cbKey.to_le_bytes());
    blob[CABECALHO..].copy_from_slice(xy);
    let mut h = BCRYPT_KEY_HANDLE(null_mut());
    // SAFETY: provedor válido; `blob` tem o layout do BCRYPT_ECCPUBLIC_BLOB; o `Owned` assume a posse da chave.
    unsafe {
        BCryptImportKeyPair(alg, None, BCRYPT_ECCPUBLIC_BLOB, &mut h, &blob, 0)
            .ok()
            .map_err(erro_win("BCryptImportKeyPair"))?;
        Ok(Owned::new(h))
    }
}

fn verificar(chave_xy: &[u8; 64], mensagem: &[u8], assinatura: &[u8]) -> Result<(), String> {
    let resumo = sha256_bytes(mensagem)?;
    let alg = abrir_ecdsa()?;
    let chave = importar_publica(*alg, chave_xy)?;
    // SAFETY: chave válida; `resumo` e `assinatura` são buffers vivos; ECDSA não usa informação de preenchimento.
    unsafe { BCryptVerifySignature(*chave, None, &resumo, assinatura, BCRYPT_FLAGS(0)) }
        .ok()
        .map_err(erro_win("BCryptVerifySignature"))
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use windows::core::Owned;
    use windows::Win32::Security::Cryptography::{
        BCryptExportKey, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptSignHash,
        BCRYPT_ALG_HANDLE, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE,
    };

    /// Chave pública real do contrato (X||Y de P-256) e a fixture assinada por ela (PowerShell `ECDsaCng`).
    const CHAVE_REAL: &str = "9d01120746450b0f089f989bfa4599f57886cb937609109be93e9f5d7bddfa8d0fe1748b7f252f7d3ec839d1e5c1608859c6705a3f55d07feab16acad732e9e3";
    const ASSINATURA_REAL: &str =
        "6v6rZfrWFQHbB8OVpxGDEF7Jc3kwkVzfwYbRaZ9cBGFOc4L548KQ3V2kQ2ZXvSCIWy34ak2xl95+banuVu7vpg==";
    const MENSAGEM: &[u8] = br#"{"versao":"teste"}"#;
    const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn hex_de(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn base64(s: &str) -> Vec<u8> {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let (mut saida, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
        for c in s.bytes().take_while(|&c| c != b'=') {
            acc = (acc << 6) | A.iter().position(|&a| a == c).unwrap() as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                saida.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        saida
    }

    fn chave_real() -> [u8; 64] {
        hex(CHAVE_REAL).try_into().unwrap()
    }

    fn assinatura_real() -> Vec<u8> {
        base64(ASSINATURA_REAL)
    }

    /// Par P-256 gerado na hora: assina com a privada e entrega o X||Y exportado pelo CNG.
    struct Par {
        publica: [u8; 64],
        chave: Owned<BCRYPT_KEY_HANDLE>,
        _alg: Owned<BCRYPT_ALG_HANDLE>,
    }

    fn par_efemero() -> Par {
        let alg = abrir_ecdsa().unwrap();
        let mut h = BCRYPT_KEY_HANDLE(std::ptr::null_mut());
        // SAFETY: handles locais; o `Owned` abaixo assume a posse da chave gerada.
        unsafe {
            BCryptGenerateKeyPair(*alg, &mut h, 256, 0).ok().unwrap();
            let chave = Owned::new(h);
            BCryptFinalizeKeyPair(*chave, 0).ok().unwrap();
            let mut blob = [0u8; 72];
            let mut n = 0u32;
            BCryptExportKey(
                *chave,
                None,
                BCRYPT_ECCPUBLIC_BLOB,
                Some(&mut blob),
                &mut n,
                0,
            )
            .ok()
            .unwrap();
            assert_eq!(n, 72, "cabeçalho de 8 bytes + X + Y");
            Par {
                publica: blob[8..].try_into().unwrap(),
                chave,
                _alg: alg,
            }
        }
    }

    fn assinar(par: &Par, mensagem: &[u8]) -> Vec<u8> {
        let resumo = sha256_bytes(mensagem).unwrap();
        let mut sig = [0u8; 64];
        let mut n = 0u32;
        // SAFETY: buffers locais com o tamanho de uma assinatura r||s de P-256.
        unsafe {
            BCryptSignHash(
                *par.chave,
                None,
                &resumo,
                Some(&mut sig),
                &mut n,
                BCRYPT_FLAGS(0),
            )
            .ok()
            .unwrap();
        }
        assert_eq!(n, 64);
        sig.to_vec()
    }

    fn temporario(nome: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ressoa-net-{}-{nome}", std::process::id()))
    }

    /// Servidor local de uma única resposta (só em debug, onde `http://127.0.0.1:` é aceito).
    fn servir(status: &str, corpo: &'static [u8]) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/x", l.local_addr().unwrap().port());
        let cabecalho = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            corpo.len()
        );
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0u8; 2048]); // o GET cabe num pacote
            let _ = s.write_all(cabecalho.as_bytes());
            let _ = s.write_all(corpo);
        });
        url
    }

    #[test]
    fn assinatura_real_do_contrato_e_aceita() {
        assert_eq!(assinatura_real().len(), 64);
        assert!(verificar_assinatura(
            &chave_real(),
            MENSAGEM,
            &assinatura_real()
        ));
    }

    #[test]
    fn mensagem_alterada_e_recusada() {
        let alterada = br#"{"versao":"Teste"}"#;
        assert!(!verificar_assinatura(
            &chave_real(),
            alterada,
            &assinatura_real()
        ));
    }

    #[test]
    fn assinatura_com_um_byte_trocado_e_recusada() {
        for i in [0, 31, 32, 63] {
            let mut sig = assinatura_real();
            sig[i] ^= 1;
            assert!(
                !verificar_assinatura(&chave_real(), MENSAGEM, &sig),
                "byte {i}"
            );
        }
    }

    #[test]
    fn chave_errada_e_recusada() {
        let sig = assinatura_real();
        let outra = par_efemero().publica;
        assert!(!verificar_assinatura(&outra, MENSAGEM, &sig));
        let mut fora_da_curva = chave_real();
        fora_da_curva[0] ^= 1;
        assert!(!verificar_assinatura(&fora_da_curva, MENSAGEM, &sig));
    }

    #[test]
    fn assinatura_de_tamanho_errado_e_recusada() {
        let sig = assinatura_real();
        assert!(!verificar_assinatura(&chave_real(), MENSAGEM, &sig[..63]));
        assert!(!verificar_assinatura(
            &chave_real(),
            MENSAGEM,
            &[&sig[..], &[0u8]].concat()
        ));
        assert!(!verificar_assinatura(&chave_real(), MENSAGEM, &[]));
    }

    #[test]
    fn par_efemero_assina_e_verifica_ida_e_volta() {
        let par = par_efemero();
        let sig = assinar(&par, b"mensagem de teste");
        assert!(verificar_assinatura(
            &par.publica,
            b"mensagem de teste",
            &sig
        ));
        assert!(!verificar_assinatura(
            &par.publica,
            b"mensagem de teste.",
            &sig
        ));
        assert!(!verificar_assinatura(
            &par_efemero().publica,
            b"mensagem de teste",
            &sig
        ));
    }

    #[test]
    fn sha256_arquivo_de_abc() {
        let p = temporario("abc");
        std::fs::write(&p, b"abc").unwrap();
        let r = sha256_arquivo(&p);
        let _ = std::fs::remove_file(&p);
        assert_eq!(hex_de(&r.unwrap()), SHA256_ABC);
    }

    #[test]
    fn sha256_de_arquivo_maior_que_um_bloco() {
        // 200 000 bytes cruzam vários blocos de leitura; o resultado tem de bater com o resumo de uma vez só.
        let dados: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let p = temporario("grande");
        std::fs::write(&p, &dados).unwrap();
        let r = sha256_arquivo(&p);
        let _ = std::fs::remove_file(&p);
        assert_eq!(r.unwrap(), sha256_bytes(&dados).unwrap());
    }

    #[test]
    fn sha256_de_arquivo_inexistente_da_erro() {
        assert!(sha256_arquivo(&temporario("nao-existe")).is_err());
    }

    #[test]
    fn baixar_texto_recusa_o_que_nao_e_https() {
        for url in [
            "http://exemplo.com",
            "ftp://exemplo.com/arquivo",
            "file:///C:/Windows/win.ini",
            "exemplo.com/atualizacao.json",
            "http://127.0.0.1:80@exemplo.com/x", // credenciais disfarçando o host local
            "https://usuario:senha@exemplo.com/x",
        ] {
            let e = baixar_texto(url, 1000).unwrap_err();
            assert!(e.starts_with("URL recusada"), "{url}: {e}");
        }
    }

    #[test]
    fn baixar_arquivo_recusa_url_ruim_e_nao_deixa_arquivo() {
        let p = temporario("recusado");
        let e = baixar_arquivo("http://exemplo.com/a.exe", &p, 10, &mut |_, _| {}).unwrap_err();
        assert!(e.starts_with("URL recusada"), "{e}");
        assert!(!p.exists());
    }

    #[cfg(debug_assertions)]
    #[test]
    fn texto_local_com_status_200() {
        assert_eq!(
            baixar_texto(&servir("200 OK", b"Ressoa"), 100).unwrap(),
            "Ressoa"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn bytes_locais_nao_precisam_ser_utf8_e_respeitam_o_limite() {
        let jpeg: &'static [u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        assert_eq!(baixar_bytes(&servir("200 OK", jpeg), 6).unwrap(), jpeg);
        assert!(baixar_bytes(&servir("200 OK", jpeg), 5).is_err());
        let e = baixar_texto(&servir("200 OK", jpeg), 6).unwrap_err();
        assert!(e.contains("UTF-8"), "{e}");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn texto_com_status_diferente_de_200_e_recusado() {
        let e = baixar_texto(&servir("404 Not Found", b"nada"), 100).unwrap_err();
        assert!(e.contains("404"), "{e}");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn texto_acima_do_limite_e_recusado() {
        assert!(baixar_texto(&servir("200 OK", b"0123456789"), 5).is_err());
        assert_eq!(
            baixar_texto(&servir("200 OK", b"01234"), 5).unwrap(),
            "01234"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn arquivo_local_confere_tamanho_hash_e_progresso() {
        let p = temporario("ok");
        let mut visto = Vec::new();
        let r = baixar_arquivo(&servir("200 OK", b"abc"), &p, 3, &mut |b, t| {
            visto.push((b, t))
        });
        let gravado = std::fs::read(&p);
        let _ = std::fs::remove_file(&p);
        assert_eq!(hex_de(&r.unwrap()), SHA256_ABC);
        assert_eq!(gravado.unwrap(), b"abc");
        assert_eq!(visto.last(), Some(&(3, 3)));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn arquivo_com_tamanho_diferente_e_recusado_e_apagado() {
        for esperado in [3u64, 10] {
            let p = temporario(&format!("tam{esperado}"));
            let r = baixar_arquivo(&servir("200 OK", b"abcdef"), &p, esperado, &mut |_, _| {});
            assert!(r.is_err(), "esperado {esperado}");
            assert!(!p.exists(), "parcial de esperado {esperado} ficou no disco");
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn arquivo_com_status_de_erro_e_apagado() {
        let p = temporario("status");
        let e = baixar_arquivo(&servir("500 Erro", b"abc"), &p, 3, &mut |_, _| {}).unwrap_err();
        assert!(e.contains("500"), "{e}");
        assert!(!p.exists());
    }

    /// Rede real (HTTPS, redirects e proxy do sistema). A URL vem de `RESSOA_URL_REDE_TESTE` (a página inicial
    /// do site do Ressoa, que contém "Ressoa"): `cargo test -p ressoa-win -- --ignored atualizacao`.
    #[test]
    #[ignore]
    fn rede_real_site_do_ressoa() {
        let url = std::env::var("RESSOA_URL_REDE_TESTE").expect("defina RESSOA_URL_REDE_TESTE");
        let t = baixar_texto(&url, 2_000_000).unwrap();
        assert!(t.contains("Ressoa"));
    }

    /// HTTPS de verdade com redirect entre hosts (github.com para raw.githubusercontent.com), como o download do
    /// instalador em releases: `cargo test -p ressoa-win -- --ignored atualizacao`.
    #[test]
    #[ignore]
    fn rede_real_https_com_redirect() {
        let t = baixar_texto(
            "https://github.com/rust-lang/rust/raw/HEAD/README.md",
            2_000_000,
        )
        .unwrap();
        assert!(t.contains("Rust"));
    }
}
