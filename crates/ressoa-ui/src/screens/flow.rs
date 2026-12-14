//! Tela única: o caminho do som em quatro colunas (Origem, Tratamento, Mistura e Destino) ligadas por cabos na cor de
//! cada canal, e a gaveta de detalhe embaixo. Aqui só a ordem de desenho; cada coluna tem o seu módulo `flow_*`.

use super::flow_cables::{self as cables, Wiring};
use super::flow_layout::{self, FlowLayout};
use super::{drawer, flow_dest, flow_mix, flow_origin, flow_treat};
use crate::app::App;
use crate::theme::{self, AUX, CHAT, GAME, INK, INK_OFF, MEDIA, MIC, RULE_SOFT};
use egui::{
    pos2, vec2, Align2, Color32, ColorImage, Context, Rect, Sense, TextureHandle, TextureOptions,
    TextureWrapMode, Ui,
};
use ressoa_config::ChannelId;

/// Lado, em pixels, do ladrilho do fundo pontilhado.
const DOT_TILE: usize = 16;

const HEADS: [(&str, &str); 4] = [
    ("Origem", "Onde cada app toca"),
    ("Tratamento", "Preset e equalizador"),
    ("Mistura", "Volume, mudo e ChatMix"),
    ("Destino", "Fone e microfone virtual"),
];

/// Ladrilho 16 x 16 com um ponto de 2 px; pintado repetido, vira o fundo pontilhado com um só retângulo.
pub fn dots_texture(ctx: &Context) -> TextureHandle {
    let mut pixels = vec![Color32::TRANSPARENT; DOT_TILE * DOT_TILE];
    let dot = Color32::from_rgba_unmultiplied(190, 205, 220, 22);
    for (x, y) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        pixels[y * DOT_TILE + x] = dot;
    }
    let image = ColorImage::new([DOT_TILE, DOT_TILE], pixels);
    let mut options = TextureOptions::NEAREST;
    options.wrap_mode = TextureWrapMode::Repeat;
    ctx.load_texture("dots", image, options)
}

pub fn show(app: &mut App, ui: &mut Ui) {
    app.dragging = None;
    app.ensure_library();
    let avail = ui.available_rect_before_wrap();
    ui.allocate_rect(avail, Sense::hover());
    let lay = flow_layout::compute(avail, app.drawer.is_some());
    backdrop(app, ui, avail);
    let wiring = wiring(app);
    cables::pipes(ui.painter(), &lay, &wiring);
    headings(ui, &lay);
    flow_origin::show(app, ui, &lay);
    flow_treat::show(app, ui, &lay);
    flow_mix::show(app, ui, &lay);
    flow_dest::show(app, ui, &lay);
    cables::plugs(ui.painter(), &lay, &wiring);
    drawer::show(app, ui, &lay);
}

fn wiring(app: &App) -> Wiring {
    Wiring {
        running: app.engine_running(),
        channel_on: ChannelId::ALL.map(|ch| app.cfg.channels.get(ch).enabled),
        pass_on: app.cfg.input.enabled,
        protected: app.protected(),
        colors: [GAME, CHAT, MEDIA, AUX, MIC],
    }
}

fn backdrop(app: &App, ui: &Ui, avail: Rect) {
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(
            avail.width() / DOT_TILE as f32,
            avail.height() / DOT_TILE as f32,
        ),
    );
    ui.painter().image(app.dots.id(), avail, uv, Color32::WHITE);
}

/// Título de cada coluna, com a linha fina embaixo; o subtítulo some quando as linhas ficam baixas.
fn headings(ui: &Ui, lay: &FlowLayout) {
    let p = ui.painter();
    for (rect, (title, subtitle)) in lay.heads.iter().zip(HEADS) {
        p.text(
            rect.left_top(),
            Align2::LEFT_TOP,
            title,
            theme::f_title(),
            INK,
        );
        if !lay.dense {
            p.text(
                rect.left_top() + vec2(0.0, 20.0),
                Align2::LEFT_TOP,
                subtitle,
                theme::f_small(),
                INK_OFF,
            );
        }
        p.hline(
            rect.x_range(),
            rect.bottom() + 2.0,
            egui::Stroke::new(1.0, RULE_SOFT),
        );
    }
}
