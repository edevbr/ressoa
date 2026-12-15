//! Versão nova do Ressoa: faixa no topo (atualização normal) ou tela inteira (obrigatória), com o botão que baixa o
//! instalador, confere o SHA-256 e o roda em modo silencioso. O supervisor grava o estado em `atualizacao.json`; antes
//! de baixar, o manifesto é buscado e conferido de novo (a assinatura vale mais que o arquivo local).

use crate::app::App;
use crate::theme::{self, alpha, DESK, INK, INK_DIM, RULE_SOFT, WARN};
use crate::widgets::{self, Tone};
use egui::{Align, Context, Frame, Layout, Margin, ProgressBar, RichText, Stroke, Ui};
use egui_phosphor::regular as ph;
use ressoa_config::atualizacao::{self as at, Dados, Decisao, Estado};
use ressoa_config::{paths, VERSAO};
use ressoa_win::{atualizacao, atualizacao_net};
use std::cmp::Ordering;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Releitura do estado gravado pelo supervisor.
const RELEITURA: Duration = Duration::from_secs(60);
pub const FAIXA_ALTURA: f32 = 44.0;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[derive(Clone, PartialEq, Debug)]
enum Fase {
    Baixando { baixado: u64, total: u64 },
    Instalando,
    Erro(String),
}

#[derive(Default)]
pub struct AtualizacaoState {
    estado: Option<Estado>,
    lido: Option<Instant>,
    /// "Agora não": esconde a faixa desta versão até a interface fechar.
    dispensada: Option<String>,
    notas: bool,
    tarefa: Option<Arc<Mutex<Fase>>>,
}

impl AtualizacaoState {
    /// Relê o estado a cada minuto. Versão igual ou mais antiga que a instalada (logo depois de atualizar) é ignorada.
    pub fn reler(&mut self) {
        if self.lido.is_some_and(|t| t.elapsed() < RELEITURA) {
            return;
        }
        self.lido = Some(Instant::now());
        self.estado = at::ler_estado(&at::caminho_estado())
            .filter(|e| at::comparar_versoes(&e.dados.versao, VERSAO) == Some(Ordering::Greater));
    }

    pub fn obrigatoria(&self) -> bool {
        self.estado.as_ref().is_some_and(|e| e.obrigatoria)
    }

    /// Versão normal ainda não dispensada nesta sessão.
    pub fn faixa_visivel(&self) -> bool {
        self.estado.as_ref().is_some_and(|e| {
            !e.obrigatoria && self.dispensada.as_deref() != Some(e.dados.versao.as_str())
        })
    }

    fn fase(&self) -> Option<Fase> {
        self.tarefa
            .as_ref()
            .map(|t| t.lock().map(|f| f.clone()).unwrap_or(Fase::Instalando))
    }

    fn ocupado(&self) -> bool {
        matches!(self.fase(), Some(Fase::Baixando { .. } | Fase::Instalando))
    }

    fn atualizar(&mut self, ctx: &Context) {
        if self.ocupado() {
            return;
        }
        let fase = Arc::new(Mutex::new(Fase::Baixando {
            baixado: 0,
            total: 0,
        }));
        self.tarefa = Some(fase.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Err(e) = baixar_e_instalar(&fase, &ctx) {
                definir(&fase, Fase::Erro(e));
            }
            ctx.request_repaint();
        });
    }
}

fn definir(fase: &Mutex<Fase>, nova: Fase) {
    if let Ok(mut f) = fase.lock() {
        *f = nova;
    }
}

/// Busca o manifesto de novo, baixa o instalador, confere o SHA-256 e o roda com `/S /abrir` (o `ressoa install` dele
/// fecha esta janela e o instalador reabre a interface já atualizada).
fn baixar_e_instalar(fase: &Mutex<Fase>, ctx: &Context) -> Result<(), String> {
    let dados = match atualizacao::buscar(VERSAO)? {
        Decisao::Normal(d) | Decisao::Obrigatoria(d) => d,
        Decisao::Nada => return Err("Não há versão nova para instalar.".into()),
    };
    let pasta = paths::data_dir().join("atualizacao");
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta)
        .map_err(|e| format!("Não foi possível criar a pasta da atualização: {e}"))?;
    let destino = pasta.join(format!("Ressoa-Instalador-{}.exe", dados.versao));
    let mut progresso = |baixado, total| {
        definir(fase, Fase::Baixando { baixado, total });
        ctx.request_repaint();
    };
    let sha = atualizacao_net::baixar_arquivo(&dados.url, &destino, dados.tamanho, &mut progresso)?;
    conferir(&dados, &sha, &destino)?;
    definir(fase, Fase::Instalando);
    ctx.request_repaint();
    Command::new(&destino)
        .args(["/S", "/abrir"])
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Não foi possível abrir o instalador: {e}"))
}

fn conferir(dados: &Dados, sha: &[u8; 32], arquivo: &Path) -> Result<(), String> {
    if at::hex_decodificar(&dados.sha256).as_deref() == Some(&sha[..]) {
        return Ok(());
    }
    let _ = std::fs::remove_file(arquivo);
    Err("O arquivo baixado não confere com a versão publicada. Tente de novo.".into())
}

/// Faixa do topo para a versão normal.
pub fn faixa(app: &mut App, ui: &mut Ui) {
    let Some(dados) = app.atualizacao.estado.as_ref().map(|e| e.dados.clone()) else {
        return;
    };
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, RULE_SOFT),
    );
    ui.horizontal_centered(|ui| {
        ui.add_space(14.0);
        ui.label(theme::icon(ph::ARROW_CIRCLE_UP, 18.0, theme::LIVE));
        ui.label(theme::strong(format!("Versão {} disponível", dados.versao)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(14.0);
            acoes_faixa(app, ui, &dados);
        });
    });
}

fn acoes_faixa(app: &mut App, ui: &mut Ui, dados: &Dados) {
    if let Some(fase) = app.atualizacao.fase() {
        progresso(ui, &fase, 220.0);
        if !matches!(fase, Fase::Erro(_)) {
            return;
        }
    }
    let ctx = ui.ctx().clone();
    if widgets::button_small(ui, Tone::Primary, Some(ph::DOWNLOAD_SIMPLE), "Atualizar").clicked() {
        app.atualizacao.atualizar(&ctx);
    }
    if widgets::button_small(ui, Tone::Ghost, None, "Agora não").clicked() {
        app.atualizacao.dispensada = Some(dados.versao.clone());
    }
    let rotulo = if app.atualizacao.notas {
        "Fechar novidades"
    } else {
        "Novidades"
    };
    if widgets::button_small(ui, Tone::Normal, None, rotulo).clicked() {
        app.atualizacao.notas = !app.atualizacao.notas;
    }
}

/// Lista das novidades, embaixo da faixa, quando aberta.
pub fn notas_abertas(app: &App) -> bool {
    app.atualizacao.notas && app.atualizacao.faixa_visivel()
}

pub fn notas(app: &App, ui: &mut Ui) {
    if let Some(e) = &app.atualizacao.estado {
        Frame::new()
            .inner_margin(Margin::symmetric(18, 10))
            .show(ui, |ui| lista_notas(ui, &e.dados));
    }
}

fn lista_notas(ui: &mut Ui, dados: &Dados) {
    for nota in &dados.notas {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::icon(ph::DOT_OUTLINE, 14.0, INK_DIM));
            ui.label(theme::dim(nota));
        });
    }
}

/// Tela inteira da atualização obrigatória: não deixa usar o mixer até atualizar (o som continua tocando).
pub fn tela(app: &mut App, ui: &mut Ui) {
    let Some(dados) = app.atualizacao.estado.as_ref().map(|e| e.dados.clone()) else {
        return;
    };
    let largura = ui.available_width().min(520.0);
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.18).max(24.0));
        Frame::new()
            .fill(DESK)
            .stroke(Stroke::new(1.0, alpha(WARN, 0.5)))
            .corner_radius(theme::R_DESK)
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.set_width(largura);
                corpo_obrigatoria(app, ui, &dados);
            });
    });
}

fn corpo_obrigatoria(app: &mut App, ui: &mut Ui, dados: &Dados) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(theme::icon(ph::WARNING_CIRCLE, 28.0, WARN));
        ui.add_space(6.0);
        ui.label(RichText::new("Atualização obrigatória").font(theme::f_big()).color(INK));
        ui.add_space(4.0);
        ui.label(theme::dim(format!(
            "A versão {} corrige um problema importante. Para continuar usando o Ressoa, atualize agora. O som continua \
             funcionando até a instalação.",
            dados.versao
        )));
        ui.add_space(10.0);
        lista_notas(ui, dados);
        ui.add_space(14.0);
        botao_obrigatoria(app, ui);
    });
}

fn botao_obrigatoria(app: &mut App, ui: &mut Ui) {
    let fase = app.atualizacao.fase();
    if let Some(f) = &fase {
        progresso(ui, f, ui.available_width());
        ui.add_space(8.0);
    }
    if matches!(fase, None | Some(Fase::Erro(_))) {
        let ctx = ui.ctx().clone();
        let largura = ui.available_width();
        if widgets::button_wide(
            ui,
            Tone::Primary,
            true,
            (Some(ph::DOWNLOAD_SIMPLE), "Atualizar agora"),
            largura,
        )
        .clicked()
        {
            app.atualizacao.atualizar(&ctx);
        }
    }
}

fn progresso(ui: &mut Ui, fase: &Fase, largura: f32) {
    match fase {
        Fase::Baixando { baixado, total } => {
            let parte = if *total > 0 {
                *baixado as f32 / *total as f32
            } else {
                0.0
            };
            let texto = format!("Baixando {:.1} de {:.1} MB", mb(*baixado), mb(*total));
            ui.add(ProgressBar::new(parte).desired_width(largura).text(texto));
        }
        Fase::Instalando => {
            ui.label(theme::dim(
                "Instalando. O Ressoa reabre sozinho em alguns segundos.",
            ));
        }
        Fase::Erro(e) => {
            ui.label(RichText::new(e).font(theme::f_body()).color(theme::MUTE));
        }
    }
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// Altura da faixa e da lista de novidades (zero quando nada aparece).
pub fn altura_topo(app: &App) -> f32 {
    if !app.atualizacao.faixa_visivel() {
        return 0.0;
    }
    FAIXA_ALTURA
}

#[cfg(test)]
mod tests {
    use super::*;

    fn estado(versao: &str, obrigatoria: bool) -> Estado {
        Estado {
            dados: Dados {
                versao: versao.into(),
                publicada: "2026-12-15".into(),
                minima: "0.0.0".into(),
                obrigatoria,
                url: format!(
                    "{}v{versao}/Ressoa-Instalador-{versao}.exe",
                    at::PREFIXO_DOWNLOAD
                ),
                tamanho: 10,
                sha256: "0".repeat(64),
                notas: vec!["Nota".into()],
            },
            obrigatoria,
            verificado_em: 0,
            notificada: String::new(),
        }
    }

    #[test]
    fn faixa_some_ao_dispensar_e_nunca_na_obrigatoria() {
        let mut st = AtualizacaoState {
            estado: Some(estado("9999.1.1.1", false)),
            ..Default::default()
        };
        assert!(st.faixa_visivel() && !st.obrigatoria());
        st.dispensada = Some("9999.1.1.1".into());
        assert!(!st.faixa_visivel());
        st.estado = Some(estado("9999.1.1.2", false));
        assert!(st.faixa_visivel(), "versão nova volta a aparecer");
        st.estado = Some(estado("9999.1.1.2", true));
        assert!(st.obrigatoria() && !st.faixa_visivel());
    }

    #[test]
    fn arquivo_que_nao_confere_e_apagado() {
        let pasta =
            std::env::temp_dir().join(format!("ressoa-ui-atualizacao-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arquivo = pasta.join("instalador.exe");
        std::fs::write(&arquivo, b"x").unwrap();
        let dados = estado("9999.1.1.1", false).dados;
        assert!(conferir(&dados, &[1u8; 32], &arquivo).is_err());
        assert!(!arquivo.exists());
        let mut certo = dados.clone();
        certo.sha256 = "01".repeat(32);
        assert!(conferir(&certo, &[1u8; 32], &arquivo).is_ok());
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
