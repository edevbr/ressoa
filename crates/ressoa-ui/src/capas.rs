//! Capas dos jogos: um preset com `image = "steam:<appid>"` mostra a imagem `header.jpg` da loja da Steam, baixada na
//! primeira vez que o cartão aparece e guardada em `%LOCALAPPDATA%\Ressoa\capas\<appid>.jpg`. O download roda em
//! thread própria e a interface nunca espera por ele; sem a capa, quem chama pinta as iniciais.

use egui::Context;
use ressoa_config::paths;
use ressoa_win::atualizacao_net;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

const PREFIXO: &str = "steam:";
/// Teto do corpo da resposta (um `header.jpg` tem poucas dezenas de KiB).
const LIMITE_BYTES: usize = 512 * 1024;
/// Teto da resposta da API da loja (`appdetails` com `filters=basic` traz a descrição do jogo).
const LIMITE_LOJA: usize = 1024 * 1024;
/// Servidor de imagens da Steam: o único de onde uma capa é baixada.
const IMAGENS: &str = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/";
/// Downloads ao mesmo tempo; os cartões que ficaram esperando pedem de novo quando um termina.
const SIMULTANEOS: usize = 4;
const ASSINATURA_JPEG: [u8; 3] = [0xFF, 0xD8, 0xFF];

type Baixar = fn(u32, &Path) -> Result<(), String>;
/// Fim de um download: o appid e o endereço da imagem, se deu certo.
type Fim = (u32, Option<String>);

/// O appid de uma imagem `steam:<appid>`: só dígitos, cabe em `u32` e é maior que zero.
/// Qualquer outra coisa (caminho de arquivo, texto vazio) é `None`.
pub fn steam_appid(image: &str) -> Option<u32> {
    let digitos = image.strip_prefix(PREFIXO)?;
    // `parse` aceitaria "+5"; aqui valem só os dígitos.
    if !digitos.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digitos.parse().ok().filter(|&id| id > 0)
}

/// Endereço `file:///` de um arquivo, no formato que o carregador de imagens do egui lê.
pub fn file_uri(path: &Path) -> String {
    format!("file:///{}", path.to_string_lossy().replace('\\', "/"))
}

/// A URL é montada só com o appid numérico: nada de endereço vindo de arquivo de presets.
fn url(appid: u32) -> String {
    format!("{IMAGENS}{appid}/header.jpg")
}

fn baixar(appid: u32, destino: &Path) -> Result<(), String> {
    let corpo = atualizacao_net::baixar_bytes(&url(appid), LIMITE_BYTES)
        .or_else(|_| imagem_da_loja(appid))?;
    guardar(destino, &corpo)
}

/// Jogos mais novos guardam a capa num endereço com hash, que só a API pública da loja informa.
fn imagem_da_loja(appid: u32) -> Result<Vec<u8>, String> {
    let loja =
        format!("https://store.steampowered.com/api/appdetails?appids={appid}&filters=basic");
    let json = atualizacao_net::baixar_texto(&loja, LIMITE_LOJA)?;
    let url = header_image(&json, appid).ok_or("a loja não informou a capa")?;
    atualizacao_net::baixar_bytes(&url, LIMITE_BYTES)
}

/// `header_image` da resposta do `appdetails`, aceito só quando aponta para o servidor de imagens da Steam e para o
/// mesmo appid: a resposta vem da rede e não escolhe para onde o Ressoa se conecta.
fn header_image(json: &str, appid: u32) -> Option<String> {
    let resposta: serde_json::Value = serde_json::from_str(json).ok()?;
    let url = resposta
        .get(appid.to_string())?
        .get("data")?
        .get("header_image")?
        .as_str()?;
    url.starts_with(&format!("{IMAGENS}{appid}/"))
        .then(|| url.to_owned())
}

/// Grava `corpo` em `destino` por um arquivo temporário ao lado, então nunca fica capa pela metade.
/// Corpo que não começa com a assinatura JPEG não é gravado.
fn guardar(destino: &Path, corpo: &[u8]) -> Result<(), String> {
    if !corpo.starts_with(&ASSINATURA_JPEG) {
        return Err("a resposta não é uma imagem JPEG".into());
    }
    let erro = |e: std::io::Error| format!("não foi possível gravar {}: {e}", destino.display());
    if let Some(pasta) = destino.parent() {
        fs::create_dir_all(pasta).map_err(erro)?;
    }
    let tmp = destino.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, corpo)
        .and_then(|()| fs::rename(&tmp, destino))
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            erro(e)
        })
}

/// Capas prontas e downloads em andamento. Vive no estado da tela de presets: uma capa que falhou só é tentada de
/// novo quando a janela abre outra vez.
pub struct Capas {
    prontas: HashMap<u32, String>,
    /// Appids com download iniciado (em andamento, concluído ou falho): cada um começa uma única vez.
    iniciadas: HashSet<u32>,
    ativas: usize,
    fim: (Sender<Fim>, Receiver<Fim>),
    baixar: Baixar,
}

impl Default for Capas {
    fn default() -> Self {
        Capas::com(baixar)
    }
}

impl Capas {
    fn com(baixar: Baixar) -> Self {
        Capas {
            prontas: HashMap::new(),
            iniciadas: HashSet::new(),
            ativas: 0,
            fim: channel(),
            baixar,
        }
    }

    /// Endereço da capa `appid` quando o arquivo já está no cache. Senão começa o download (uma vez por appid, com
    /// até `SIMULTANEOS` ao mesmo tempo) e devolve `None`; ao terminar, a thread pede um novo quadro.
    pub fn uri(&mut self, ctx: &Context, appid: u32) -> Option<&str> {
        while let Ok((id, uri)) = self.fim.1.try_recv() {
            self.ativas -= 1;
            self.prontas.extend(uri.map(|u| (id, u)));
        }
        if !self.prontas.contains_key(&appid) && !self.iniciadas.contains(&appid) {
            self.pedir(ctx, appid);
        }
        self.prontas.get(&appid).map(String::as_str)
    }

    fn pedir(&mut self, ctx: &Context, appid: u32) {
        let arquivo = paths::cover_file(appid);
        if arquivo.is_file() {
            self.prontas.insert(appid, file_uri(&arquivo));
        } else if self.ativas < SIMULTANEOS {
            self.iniciadas.insert(appid);
            self.ativas += 1;
            let (ctx, fim, baixar) = (ctx.clone(), self.fim.0.clone(), self.baixar);
            thread::spawn(move || {
                let uri = baixar(appid, &arquivo).ok().map(|()| file_uri(&arquivo));
                let _ = fim.send((appid, uri));
                ctx.request_repaint();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn only_digits_after_the_prefix_make_an_appid() {
        assert_eq!(steam_appid("steam:1921480"), Some(1_921_480));
        assert_eq!(steam_appid("steam:4294967295"), Some(u32::MAX));
        assert_eq!(steam_appid("steam:007"), Some(7));
        for bad in [
            "",
            "steam:",
            "1921480",
            "games/x.jpg",
            "Steam:1921480",
            "steam:abc",
            "steam:12a",
            "steam:0",
            "steam:000",
            "steam:4294967296",
            "steam:99999999999999999999",
            "steam: 1921480",
            "steam:1921480 ",
            "steam:+5",
            "steam:-5",
            "steam:1.5",
            "steam:1/../x",
        ] {
            assert_eq!(steam_appid(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_url_only_carries_the_numeric_appid() {
        assert_eq!(
            url(1_921_480),
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1921480/header.jpg"
        );
    }

    #[test]
    fn the_store_answer_only_counts_for_the_steam_image_server_and_the_same_appid() {
        let resposta = |url: &str| {
            format!(r#"{{"2288340":{{"success":true,"data":{{"header_image":"{url}"}}}}}}"#)
        };
        let certa = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/2288340/13dea80/header.jpg?t=1";
        assert_eq!(
            header_image(&resposta(certa), 2_288_340).as_deref(),
            Some(certa)
        );
        for errada in [
            "https://evil.example/store_item_assets/steam/apps/2288340/header.jpg",
            "http://shared.akamai.steamstatic.com/store_item_assets/steam/apps/2288340/header.jpg",
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1921480/header.jpg",
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/22883401/header.jpg",
            "https://shared.akamai.steamstatic.com.evil.example/store_item_assets/steam/apps/2288340/x.jpg",
        ] {
            assert_eq!(header_image(&resposta(errada), 2_288_340), None, "{errada}");
        }
        assert_eq!(
            header_image(&resposta(certa), 1_921_480),
            None,
            "outro appid na chave"
        );
        assert_eq!(
            header_image(r#"{"2288340":{"success":false}}"#, 2_288_340),
            None
        );
        assert_eq!(header_image("não é json", 2_288_340), None);
    }

    #[test]
    fn file_uri_uses_forward_slashes() {
        assert_eq!(
            file_uri(Path::new(r"C:\Users\x\capas\7.jpg")),
            "file:///C:/Users/x/capas/7.jpg"
        );
    }

    fn pasta_de_teste(nome: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ressoa-capas-{}-{nome}", std::process::id()))
    }

    #[test]
    fn a_jpeg_is_saved_atomically_and_replaces_the_old_cover() {
        let pasta = pasta_de_teste("jpeg");
        let destino = pasta.join("capas").join("7.jpg");
        guardar(&destino, &[0xFF, 0xD8, 0xFF, 0xE0, 1]).unwrap();
        assert_eq!(fs::read(&destino).unwrap(), [0xFF, 0xD8, 0xFF, 0xE0, 1]);
        guardar(&destino, &[0xFF, 0xD8, 0xFF, 0xDB]).unwrap();
        assert_eq!(fs::read(&destino).unwrap(), [0xFF, 0xD8, 0xFF, 0xDB]);
        let sobras: Vec<_> = fs::read_dir(destino.parent().unwrap()).unwrap().collect();
        assert_eq!(sobras.len(), 1, "o temporário não pode sobrar");
        let _ = fs::remove_dir_all(&pasta);
    }

    #[test]
    fn a_body_without_the_jpeg_signature_is_not_saved() {
        let pasta = pasta_de_teste("html");
        let destino = pasta.join("capas").join("7.jpg");
        for corpo in [
            &b""[..],
            b"<html>403</html>",
            &[0xFF, 0xD8],
            &[0x89, b'P', b'N', b'G'],
        ] {
            assert!(guardar(&destino, corpo).is_err(), "{corpo:?}");
        }
        assert!(!pasta.exists(), "nada é criado no disco");
    }

    /// Rede real (HTTPS, proxy do sistema, CDN da Steam): `cargo test -p ressoa-ui -- --ignored --nocapture steam_real`.
    #[test]
    #[ignore]
    fn steam_real_header_of_blud_is_a_jpeg_in_the_cache_folder() {
        let pasta = pasta_de_teste("rede");
        let destino = pasta.join("capas").join("1921480.jpg");
        baixar(1_921_480, &destino).unwrap();
        let jpeg = fs::read(&destino).unwrap();
        let _ = fs::remove_dir_all(&pasta);
        println!("{} bytes, assinatura {:02X?}", jpeg.len(), &jpeg[..3]);
        assert!(jpeg.starts_with(&ASSINATURA_JPEG) && jpeg.len() <= LIMITE_BYTES);
    }

    /// Jogo novo, com a capa num endereço com hash (o simples dá 404): passa pela API da loja.
    #[test]
    #[ignore]
    fn steam_real_header_of_a_new_game_comes_through_the_store_api() {
        let pasta = pasta_de_teste("rede-loja");
        let destino = pasta.join("capas").join("2288340.jpg");
        baixar(2_288_340, &destino).unwrap();
        let jpeg = fs::read(&destino).unwrap();
        let _ = fs::remove_dir_all(&pasta);
        println!("{} bytes, assinatura {:02X?}", jpeg.len(), &jpeg[..3]);
        assert!(jpeg.starts_with(&ASSINATURA_JPEG) && jpeg.len() <= LIMITE_BYTES);
    }

    /// Chama `capas.uri` até a thread de download terminar (ou 5 s).
    fn esperar_fim(capas: &mut Capas, ctx: &Context, appid: u32) -> Option<String> {
        let limite = Instant::now() + Duration::from_secs(5);
        while Instant::now() < limite {
            if let Some(uri) = capas.uri(ctx, appid) {
                return Some(uri.to_owned());
            }
            if capas.ativas == 0 {
                return None;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("o download não terminou");
    }

    static CHAMADAS_OK: AtomicUsize = AtomicUsize::new(0);

    fn baixar_ok(_: u32, _: &Path) -> Result<(), String> {
        CHAMADAS_OK.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    #[test]
    fn a_cover_is_downloaded_once_and_then_served() {
        let (ctx, mut capas) = (Context::default(), Capas::com(baixar_ok));
        // Appids de teste bem acima dos da Steam, para um arquivo real no cache do usuário não interferir.
        let id = 4_000_000_001;
        let uri = esperar_fim(&mut capas, &ctx, id).expect("pronta");
        assert!(uri.starts_with("file:///") && uri.ends_with("/capas/4000000001.jpg"));
        for _ in 0..5 {
            assert_eq!(capas.uri(&ctx, id), Some(uri.as_str()));
        }
        assert_eq!(CHAMADAS_OK.load(Ordering::SeqCst), 1);
    }

    static CHAMADAS_ERRO: AtomicUsize = AtomicUsize::new(0);

    fn baixar_erro(_: u32, _: &Path) -> Result<(), String> {
        CHAMADAS_ERRO.fetch_add(1, Ordering::SeqCst);
        Err("sem rede".into())
    }

    #[test]
    fn a_failed_cover_is_not_tried_again() {
        let (ctx, mut capas) = (Context::default(), Capas::com(baixar_erro));
        let id = 4_000_000_002;
        assert_eq!(esperar_fim(&mut capas, &ctx, id), None);
        for _ in 0..5 {
            assert_eq!(capas.uri(&ctx, id), None);
        }
        assert_eq!(CHAMADAS_ERRO.load(Ordering::SeqCst), 1);
        assert_eq!(capas.ativas, 0);
    }

    static CHAMADAS_PRESAS: AtomicUsize = AtomicUsize::new(0);
    static SOLTAR: AtomicBool = AtomicBool::new(false);

    fn baixar_preso(_: u32, _: &Path) -> Result<(), String> {
        CHAMADAS_PRESAS.fetch_add(1, Ordering::SeqCst);
        while !SOLTAR.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    #[test]
    fn only_a_few_downloads_run_at_once_and_the_rest_wait_their_turn() {
        let (ctx, mut capas) = (Context::default(), Capas::com(baixar_preso));
        let ids: Vec<u32> = (0..SIMULTANEOS as u32 + 2)
            .map(|i| 4_000_000_010 + i)
            .collect();
        for &id in &ids {
            assert_eq!(capas.uri(&ctx, id), None);
        }
        let limite = Instant::now() + Duration::from_secs(5);
        while CHAMADAS_PRESAS.load(Ordering::SeqCst) < SIMULTANEOS && Instant::now() < limite {
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(CHAMADAS_PRESAS.load(Ordering::SeqCst), SIMULTANEOS);
        SOLTAR.store(true, Ordering::SeqCst);
        // Os dois que esperavam entram quando as vagas se abrem.
        for &id in &ids {
            assert!(esperar_fim(&mut capas, &ctx, id).is_some(), "{id}");
        }
        assert_eq!(CHAMADAS_PRESAS.load(Ordering::SeqCst), ids.len());
    }
}
