//! Lógica pura da atualização automática: manifesto, versões, decisão e o estado gravado em disco.
//! Sem rede e sem criptografia (isso fica em `ressoa_win::atualizacao_net`); tudo aqui é testável sem Windows.

use crate::{paths, store};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Todo instalador precisa vir daqui.
pub const PREFIXO_DOWNLOAD: &str = "https://github.com/edevbr/ressoa/releases/download/";
/// Onde o motor busca o manifesto assinado.
pub const URL_MANIFESTO: &str = "https://ressoa.evandro.dev.br/atualizacao.json";

/// Maior instalador aceito (o do Discord sem Nitro já limita em 20 MB; 200 MB é folga larga, não um alvo).
pub const TAMANHO_MAXIMO: u64 = 200 * 1024 * 1024;

/// Chaves públicas ECDSA P-256 (X||Y, 64 bytes) que podem assinar o manifesto. Até duas, para trocar a chave
/// sem deixar versões antigas sem como atualizar.
pub const CHAVES_PUBLICAS: &[[u8; 64]] = &[hex_const(
    "9d01120746450b0f089f989bfa4599f57886cb937609109be93e9f5d7bddfa8d0fe1748b7f252f7d3ec839d1e5c1608859c6705a3f55d07feab16acad732e9e3",
)];

/// Decodifica hex em tempo de compilação: texto com tamanho errado ou caractere fora do alfabeto não compila.
const fn hex_const<const N: usize>(s: &str) -> [u8; N] {
    let s = s.as_bytes();
    assert!(s.len() == 2 * N, "tamanho do hex diferente do esperado");
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        let (Some(alto), Some(baixo)) = (nibble(s[2 * i]), nibble(s[2 * i + 1])) else {
            panic!("caractere fora do alfabeto hexadecimal");
        };
        out[i] = alto << 4 | baixo;
        i += 1;
    }
    out
}

const fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// O que o site serve: `dados` é o texto JSON exato que foi assinado; `assinatura` é base64 de `r||s` (64 bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub dados: String,
    pub assinatura: String,
}

/// O conteúdo assinado do manifesto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dados {
    pub versao: String,
    pub publicada: String,
    pub minima: String,
    pub obrigatoria: bool,
    pub url: String,
    pub tamanho: u64,
    /// Hex minúsculo, 64 caracteres.
    pub sha256: String,
    pub notas: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decisao {
    Nada,
    Normal(Dados),
    Obrigatoria(Dados),
}

/// O que o motor grava e a interface lê.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estado {
    pub dados: Dados,
    pub obrigatoria: bool,
    /// Segundos unix da última checagem que deu certo.
    pub verificado_em: u64,
    /// Versão já avisada pela notificação do Windows; vazio se nenhuma.
    pub notificada: String,
}

/// Partes numéricas de uma versão (`2026.12.15.42`); `None` com parte vazia, sinal, letra ou número grande demais.
fn partes(versao: &str) -> Option<Vec<u64>> {
    versao
        .split('.')
        .map(|p| {
            let digitos = !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit());
            digitos.then(|| p.parse().ok()).flatten()
        })
        .collect()
}

/// Compara versões parte a parte, como números (`.100` é maior que `.9`). Parte faltando conta 0;
/// texto que não seja números separados por ponto não tem ordem.
pub fn comparar_versoes(a: &str, b: &str) -> Option<Ordering> {
    let (mut a, mut b) = (partes(a)?, partes(b)?);
    let tamanho = a.len().max(b.len());
    a.resize(tamanho, 0);
    b.resize(tamanho, 0);
    Some(a.cmp(&b))
}

/// Só o que o GitHub serve para releases do Ressoa: depois do prefixo, letras, números e `. - _ /`, sem `..`.
/// (O hash e a assinatura já protegem o arquivo; isto impede o endereço de sair da pasta de releases.)
fn url_permitida(url: &str) -> bool {
    url.strip_prefix(PREFIXO_DOWNLOAD).is_some_and(|resto| {
        let caracteres =
            |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b'/');
        !resto.is_empty() && !resto.contains("..") && resto.bytes().all(caracteres)
    })
}

fn validar(d: &Dados) -> Result<(), String> {
    if !url_permitida(&d.url) {
        return Err(format!("endereço de download não permitido: {}", d.url));
    }
    if !hex_decodificar(&d.sha256).is_some_and(|b| b.len() == 32) {
        return Err("SHA-256 do manifesto inválido".to_string());
    }
    if d.tamanho == 0 || d.tamanho > TAMANHO_MAXIMO {
        return Err(format!(
            "tamanho do instalador inválido: {} bytes",
            d.tamanho
        ));
    }
    Ok(())
}

/// Valida o manifesto e decide o que fazer com a versão `instalada`:
/// `Nada` em build de desenvolvimento (`0.0.0`) ou quando a publicada não é mais nova; `Obrigatoria` quando a
/// instalada é menor que a `minima`; senão `Normal`. A obrigatoriedade vem só da `minima`, nunca do campo `obrigatoria`.
pub fn decidir(instalada: &str, dados: Dados) -> Result<Decisao, String> {
    validar(&dados)?;
    let ordem = |a: &str, b: &str| {
        comparar_versoes(a, b).ok_or_else(|| format!("versão inválida: {a:?} ou {b:?}"))
    };
    let nova = ordem(&dados.versao, instalada)?;
    let abaixo_da_minima = ordem(instalada, &dados.minima)? == Ordering::Less;
    Ok(if instalada == "0.0.0" || nova != Ordering::Greater {
        Decisao::Nada
    } else if abaixo_da_minima {
        Decisao::Obrigatoria(dados)
    } else {
        Decisao::Normal(dados)
    })
}

fn base64_valor(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Base64 padrão (RFC 4648, alfabeto `+/` e `=` no fim); qualquer outro caractere ou tamanho recusa.
pub fn base64_decodificar(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    let preenchimento = bytes.iter().rev().take_while(|&&c| c == b'=').count();
    if !bytes.len().is_multiple_of(4) || preenchimento > 2 {
        return None;
    }
    let mut saida = Vec::with_capacity(bytes.len() / 4 * 3);
    let (mut acumulado, mut bits) = (0u32, 0u32);
    for &c in &bytes[..bytes.len() - preenchimento] {
        acumulado = acumulado << 6 | base64_valor(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            saida.push((acumulado >> bits) as u8);
            acumulado &= (1 << bits) - 1;
        }
    }
    Some(saida)
}

/// Hex em maiúsculas ou minúsculas, de tamanho par.
pub fn hex_decodificar(s: &str) -> Option<Vec<u8>> {
    let (pares, resto) = s.as_bytes().as_chunks::<2>();
    if !resto.is_empty() {
        return None;
    }
    pares
        .iter()
        .map(|&[alto, baixo]| Some(nibble(alto)? << 4 | nibble(baixo)?))
        .collect()
}

/// `<pasta de dados>\atualizacao.json`.
pub fn caminho_estado() -> PathBuf {
    paths::data_dir().join("atualizacao.json")
}

/// `None` se o arquivo não existe ou não é um estado válido.
pub fn ler_estado(p: &Path) -> Option<Estado> {
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}

/// Grava em arquivo temporário ao lado e renomeia por cima: quem lê vê o estado antigo ou o novo, nunca um pedaço.
pub fn gravar_estado(p: &Path, e: &Estado) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(e).map_err(io::Error::other)?;
    store::write_atomic(p, &json)
}

/// Remove o estado (por exemplo, depois de instalar); arquivo ausente não é erro.
pub fn apagar_estado(p: &Path) {
    let _ = fs::remove_file(p);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    const SHA: &str = "f063c9f3a1b2c3d4e5f60718293a4b5c6d7e8f90112233445566778899aabbcc";

    fn dados(versao: &str, minima: &str) -> Dados {
        Dados {
            versao: versao.to_string(),
            publicada: "2026-12-15".to_string(),
            minima: minima.to_string(),
            obrigatoria: false,
            url: format!("{PREFIXO_DOWNLOAD}v{versao}/Ressoa-Instalador-{versao}.exe"),
            tamanho: 7_340_032,
            sha256: SHA.to_string(),
            notas: vec!["Primeira nota".to_string()],
        }
    }

    // ---- comparar_versoes ----

    #[test]
    fn versoes_comparam_numericamente_e_nao_como_texto() {
        assert_eq!(
            comparar_versoes("2026.12.15.42", "2026.12.9.100"),
            Some(Ordering::Greater)
        );
        assert_eq!(
            comparar_versoes("2026.12.9.100", "2026.12.15.42"),
            Some(Ordering::Less)
        );
        assert_eq!(
            comparar_versoes("2026.12.15.9", "2026.12.15.10"),
            Some(Ordering::Less)
        );
        assert_eq!(
            comparar_versoes("2027.1.1.1", "2026.12.31.999"),
            Some(Ordering::Greater)
        );
    }

    #[test]
    fn versoes_iguais_inclusive_com_zeros_a_esquerda() {
        assert_eq!(
            comparar_versoes("2026.12.15.42", "2026.12.15.42"),
            Some(Ordering::Equal)
        );
        assert_eq!(
            comparar_versoes("2026.12.15.042", "2026.12.15.42"),
            Some(Ordering::Equal)
        );
    }

    #[test]
    fn parte_faltando_conta_zero() {
        assert_eq!(comparar_versoes("1.2", "1.2.0.0"), Some(Ordering::Equal));
        assert_eq!(comparar_versoes("1.2", "1.2.1"), Some(Ordering::Less));
        assert_eq!(comparar_versoes("1.2.1", "1.2"), Some(Ordering::Greater));
        assert_eq!(
            comparar_versoes("2026.12", "2026.12.0.1"),
            Some(Ordering::Less)
        );
        assert_eq!(
            comparar_versoes("0.0.0", "2026.12.15.1"),
            Some(Ordering::Less)
        );
    }

    #[test]
    fn texto_invalido_nao_tem_ordem() {
        for ruim in [
            "",
            ".",
            "a.b",
            "1..2",
            "1.2.",
            ".1.2",
            "-1.2",
            "+1.2",
            "1.2x",
            " 1.2",
            "1.2 ",
            "1,2",
            "1.2-beta",
            "99999999999999999999999.1",
        ] {
            assert_eq!(comparar_versoes(ruim, "1.2.3"), None, "esquerda: {ruim:?}");
            assert_eq!(comparar_versoes("1.2.3", ruim), None, "direita: {ruim:?}");
        }
    }

    // ---- decidir ----

    #[test]
    fn versao_nova_sem_obrigatoriedade_e_normal() {
        let d = dados("2026.12.15.42", "2026.12.1.1");
        assert_eq!(decidir("2026.12.10.30", d.clone()), Ok(Decisao::Normal(d)));
    }

    #[test]
    fn instalada_menor_que_a_minima_e_obrigatoria() {
        let d = dados("2026.12.15.42", "2026.12.10.30");
        assert_eq!(
            decidir("2026.12.9.100", d.clone()),
            Ok(Decisao::Obrigatoria(d))
        );
    }

    #[test]
    fn minima_igual_ou_menor_que_a_instalada_nao_obriga() {
        let igual = dados("2026.12.15.42", "2026.12.10.30");
        assert_eq!(
            decidir("2026.12.10.30", igual.clone()),
            Ok(Decisao::Normal(igual))
        );
        let menor = dados("2026.12.15.42", "2026.12.1.1");
        assert_eq!(
            decidir("2026.12.10.30", menor.clone()),
            Ok(Decisao::Normal(menor))
        );
    }

    #[test]
    fn quem_pulou_varias_versoes_tambem_e_obrigado() {
        let d = dados("2026.12.15.42", "2026.12.14.40");
        assert_eq!(
            decidir("2026.11.1.3", d.clone()),
            Ok(Decisao::Obrigatoria(d))
        );
    }

    #[test]
    fn a_obrigatoriedade_vem_da_minima_e_nao_do_campo_do_manifesto() {
        let mut d = dados("2026.12.15.42", "2026.12.10.30");
        d.obrigatoria = false;
        assert!(matches!(
            decidir("2026.12.9.1", d.clone()),
            Ok(Decisao::Obrigatoria(_))
        ));
        d.obrigatoria = true;
        assert!(matches!(decidir("2026.12.12.1", d), Ok(Decisao::Normal(_))));
    }

    #[test]
    fn nada_para_build_de_desenvolvimento() {
        assert_eq!(
            decidir("0.0.0", dados("2026.12.15.42", "2026.12.15.42")),
            Ok(Decisao::Nada)
        );
    }

    #[test]
    fn nada_quando_a_versao_e_igual_ou_menor_que_a_instalada() {
        let d = dados("2026.12.15.42", "2026.12.1.1");
        assert_eq!(decidir("2026.12.15.42", d.clone()), Ok(Decisao::Nada));
        assert_eq!(decidir("2026.12.16.43", d), Ok(Decisao::Nada));
    }

    #[test]
    fn recusa_url_fora_do_github_do_ressoa() {
        for ruim in [
            "https://evil.example/Ressoa-Instalador.exe".to_string(),
            "http://github.com/edevbr/ressoa/releases/download/v1/Ressoa.exe".to_string(),
            "https://github.com/outro/ressoa/releases/download/v1/Ressoa.exe".to_string(),
            "https://github.com/edevbr/ressoa/releases/download".to_string(),
            "https://github.com/edevbr/ressoa/releases/download.evil.example/x.exe".to_string(),
            "https://github.com.evil.example/edevbr/ressoa/releases/download/v1/x.exe".to_string(),
            String::new(),
            PREFIXO_DOWNLOAD.to_string(),
            format!("{PREFIXO_DOWNLOAD}../../../evil/repo/x.exe"),
            format!("{PREFIXO_DOWNLOAD}v1/../../x.exe"),
            format!("{PREFIXO_DOWNLOAD}v1/x.exe?token=1"),
            format!("{PREFIXO_DOWNLOAD}v1/x.exe#frag"),
            format!("{PREFIXO_DOWNLOAD}v1/a b.exe"),
            format!("{PREFIXO_DOWNLOAD}v1\\x.exe"),
            format!("{PREFIXO_DOWNLOAD}@evil.example/x.exe"),
            format!("{PREFIXO_DOWNLOAD}v1/x.exe\r\nHost: evil"),
            format!("{PREFIXO_DOWNLOAD}%2e%2e/x.exe"),
        ] {
            let mut d = dados("2026.12.15.42", "2026.12.1.1");
            d.url = ruim.clone();
            assert!(decidir("2026.12.10.30", d).is_err(), "url aceita: {ruim:?}");
        }
    }

    #[test]
    fn recusa_sha256_que_nao_e_hex_de_64_caracteres() {
        for ruim in [
            String::new(),
            SHA[..63].to_string(),
            format!("{SHA}0"),
            SHA.replace('f', "g"),
            format!("{} ", &SHA[..63]),
            "é".repeat(32),
            "0x".to_string() + &SHA[..62],
        ] {
            let mut d = dados("2026.12.15.42", "2026.12.1.1");
            d.sha256 = ruim.clone();
            assert!(decidir("2026.12.10.30", d).is_err(), "sha aceito: {ruim:?}");
        }
    }

    #[test]
    fn recusa_tamanho_zero_ou_maior_que_o_limite() {
        let mut d = dados("2026.12.15.42", "2026.12.1.1");
        d.tamanho = 0;
        assert!(decidir("2026.12.10.30", d.clone()).is_err());
        d.tamanho = TAMANHO_MAXIMO + 1;
        assert!(decidir("2026.12.10.30", d.clone()).is_err());
        d.tamanho = u64::MAX;
        assert!(decidir("2026.12.10.30", d.clone()).is_err());
        d.tamanho = TAMANHO_MAXIMO;
        assert!(matches!(
            decidir("2026.12.10.30", d.clone()),
            Ok(Decisao::Normal(_))
        ));
        d.tamanho = 1;
        assert!(matches!(
            decidir("2026.12.10.30", d),
            Ok(Decisao::Normal(_))
        ));
    }

    #[test]
    fn recusa_versao_invalida_em_qualquer_um_dos_tres_campos() {
        let mut d = dados("2026.12.15.42", "2026.12.1.1");
        d.versao = "nova".to_string();
        assert!(decidir("2026.12.10.30", d).is_err());
        let mut d = dados("2026.12.15.42", "2026.12.1.1");
        d.minima = "1..2".to_string();
        assert!(decidir("2026.12.10.30", d).is_err());
        let d = dados("2026.12.15.42", "2026.12.1.1");
        assert!(decidir("", d.clone()).is_err());
        assert!(decidir("2026.12.x", d).is_err());
    }

    #[test]
    fn manifesto_invalido_e_erro_mesmo_quando_nao_ha_o_que_instalar() {
        // Manifesto adulterado não vira "Nada" por acaso: o erro aparece para quem diagnostica.
        let mut d = dados("2026.12.1.1", "2026.12.1.1");
        d.tamanho = 0;
        assert!(decidir("2026.12.15.42", d).is_err());
    }

    // ---- manifesto em JSON ----

    #[test]
    fn manifesto_do_site_vira_envelope_e_dados() {
        let dados_json = format!(
            r#"{{"versao":"2026.12.15.42","publicada":"2026-12-15","minima":"2026.12.1.1","obrigatoria":false,"url":"{PREFIXO_DOWNLOAD}v2026.12.15.42/Ressoa-Instalador-2026.12.15.42.exe","tamanho":7340032,"sha256":"{SHA}","notas":["Uma","Duas"]}}"#
        );
        let envelope = serde_json::json!({ "dados": dados_json, "assinatura": "AAAA" }).to_string();
        let e: Envelope = serde_json::from_str(&envelope).expect("envelope");
        assert_eq!(e.assinatura, "AAAA");
        let d: Dados = serde_json::from_str(&e.dados).expect("dados");
        assert_eq!(d.versao, "2026.12.15.42");
        assert_eq!(d.tamanho, 7_340_032);
        assert_eq!(d.sha256, SHA);
        assert_eq!(d.notas, ["Uma", "Duas"]);
        assert!(!d.obrigatoria);
    }

    // ---- base64 ----

    #[test]
    fn base64_vetores_do_rfc_4648() {
        for (texto, codificado) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(
                base64_decodificar(codificado).as_deref(),
                Some(texto.as_bytes()),
                "{codificado:?}"
            );
        }
    }

    #[test]
    fn base64_usa_o_alfabeto_padrao_e_decodifica_binario() {
        assert_eq!(
            base64_decodificar("+/8=").as_deref(),
            Some(&[0xfb, 0xff][..])
        );
        assert_eq!(
            base64_decodificar("AP8A").as_deref(),
            Some(&[0x00, 0xff, 0x00][..])
        );
    }

    #[test]
    fn base64_recusa_o_que_nao_e_padrao() {
        for ruim in [
            "Zg=", "Zg", "Zm9", "Z===", "====", "Zm9v====", "Zm=v", "Zg==Zg==", "Zm9v!A==",
            "Zm 9v", "Zm9v\n", "-_8=", "Zm9é",
        ] {
            assert_eq!(base64_decodificar(ruim), None, "{ruim:?}");
        }
    }

    #[test]
    fn base64_da_assinatura_de_interop_tem_64_bytes() {
        let assinatura = base64_decodificar(
            "6v6rZfrWFQHbB8OVpxGDEF7Jc3kwkVzfwYbRaZ9cBGFOc4L548KQ3V2kQ2ZXvSCIWy34ak2xl95+banuVu7vpg==",
        )
        .expect("base64");
        assert_eq!(assinatura.len(), 64);
        assert_eq!(assinatura[..3], [0xea, 0xfe, 0xab]);
    }

    // ---- hex ----

    #[test]
    fn hex_aceita_maiusculas_e_minusculas() {
        assert_eq!(hex_decodificar(""), Some(Vec::new()));
        assert_eq!(hex_decodificar("00ff7A"), Some(vec![0x00, 0xff, 0x7a]));
        assert_eq!(
            hex_decodificar("DEADbeef"),
            Some(vec![0xde, 0xad, 0xbe, 0xef])
        );
    }

    #[test]
    fn hex_recusa_tamanho_impar_e_caractere_fora_do_alfabeto() {
        for ruim in [
            "abc", "0", "zz", "0g", "0x12", "12 ", "é1", "éé", "+1", "-1",
        ] {
            assert_eq!(hex_decodificar(ruim), None, "{ruim:?}");
        }
    }

    #[test]
    fn chave_publica_embutida_e_a_chave_atual() {
        let esperada = hex_decodificar(
            "9d01120746450b0f089f989bfa4599f57886cb937609109be93e9f5d7bddfa8d0fe1748b7f252f7d3ec839d1e5c1608859c6705a3f55d07feab16acad732e9e3",
        )
        .expect("hex");
        assert_eq!(CHAVES_PUBLICAS.len(), 1);
        assert_eq!(CHAVES_PUBLICAS[0][..], esperada[..]);
    }

    // ---- estado em disco ----

    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Tmp {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "ressoa-atualizacao-{}-{}",
                std::process::id(),
                N.fetch_add(1, Relaxed)
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Tmp(dir)
        }

        fn arquivo(&self) -> PathBuf {
            self.0.join("atualizacao.json")
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn estado(versao: &str, notificada: &str) -> Estado {
        Estado {
            dados: dados(versao, "2026.12.1.1"),
            obrigatoria: false,
            verificado_em: 1_765_800_000,
            notificada: notificada.to_string(),
        }
    }

    #[test]
    fn estado_grava_e_le_o_mesmo_valor() {
        let tmp = Tmp::new();
        let e = estado("2026.12.15.42", "2026.12.15.42");
        gravar_estado(&tmp.arquivo(), &e).expect("gravar");
        assert_eq!(ler_estado(&tmp.arquivo()), Some(e));
    }

    #[test]
    fn gravar_substitui_o_estado_anterior_sem_deixar_arquivo_temporario() {
        let tmp = Tmp::new();
        gravar_estado(&tmp.arquivo(), &estado("2026.12.15.42", "")).expect("primeiro");
        let novo = estado("2026.12.16.43", "2026.12.15.42");
        gravar_estado(&tmp.arquivo(), &novo).expect("segundo");
        assert_eq!(ler_estado(&tmp.arquivo()), Some(novo));
        let nomes: Vec<_> = fs::read_dir(&tmp.0)
            .expect("ls")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(nomes, ["atualizacao.json"]);
    }

    #[test]
    fn ler_estado_ausente_ou_ilegivel_da_none() {
        let tmp = Tmp::new();
        assert_eq!(ler_estado(&tmp.arquivo()), None);
        for lixo in ["", "{", "[]", r#"{"dados":{}}"#, "\u{0}\u{0}"] {
            fs::write(tmp.arquivo(), lixo).expect("write");
            assert_eq!(ler_estado(&tmp.arquivo()), None, "{lixo:?}");
        }
    }

    #[test]
    fn apagar_remove_o_estado_e_aceita_arquivo_ausente() {
        let tmp = Tmp::new();
        gravar_estado(&tmp.arquivo(), &estado("2026.12.15.42", "")).expect("gravar");
        apagar_estado(&tmp.arquivo());
        assert_eq!(ler_estado(&tmp.arquivo()), None);
        assert!(!tmp.arquivo().exists());
        apagar_estado(&tmp.arquivo());
    }

    #[test]
    fn caminho_do_estado_fica_na_pasta_de_dados() {
        let caminho = caminho_estado();
        assert_eq!(
            caminho.file_name().and_then(|n| n.to_str()),
            Some("atualizacao.json")
        );
        assert_eq!(caminho.parent(), Some(paths::data_dir().as_path()));
    }
}
