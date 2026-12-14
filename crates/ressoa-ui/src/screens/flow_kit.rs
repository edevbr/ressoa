//! Peças de desenho compartilhadas pelos blocos do diagrama: moldura, texto em uma linha com reticências, selos e a
//! área clicável de um bloco inteiro.

use crate::theme::{self, DESK, RULE, SLOT};
use egui::epaint::Galley;
use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Color32, CornerRadius, FontId, Layout, Mesh, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;
use ressoa_config::ChannelId;
use std::hash::Hash;
use std::sync::Arc;

pub const NODE_RADIUS: u8 = 9;

/// Moldura de um bloco; com `accent`, a faixa de 5 px na cor do canal à esquerda.
pub fn node(painter: &Painter, rect: Rect, accent: Option<Color32>) {
    let round = CornerRadius::same(NODE_RADIUS);
    painter.rect_filled(rect, round, DESK);
    painter.rect_stroke(rect, round, Stroke::new(1.0, RULE), StrokeKind::Inside);
    if let Some(color) = accent {
        let stripe = Rect::from_min_max(rect.min, pos2(rect.left() + 5.0, rect.bottom()));
        let corner = CornerRadius {
            nw: NODE_RADIUS - 1,
            sw: NODE_RADIUS - 1,
            ne: 0,
            se: 0,
        };
        painter.rect_filled(stripe, corner, color);
    }
}

/// Texto em uma linha que termina em reticências ao passar de `width`.
pub fn fit(painter: &Painter, text: &str, font: FontId, ink: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

/// Desenha `fit` com o meio da borda esquerda em `at`. Devolve a largura usada.
pub fn text_fit(
    painter: &Painter,
    at: Pos2,
    text: &str,
    font: FontId,
    ink: Color32,
    width: f32,
) -> f32 {
    let galley = fit(painter, text, font, ink, width);
    let used = galley.size().x;
    let top = pos2(at.x, at.y - galley.size().y / 2.0);
    painter.galley(top, galley, ink);
    used
}

/// Texto que quebra em até `rows` linhas dentro de `width`, com o canto de cima à esquerda em `at`. Devolve a altura.
pub fn text_wrapped(
    painter: &Painter,
    at: Pos2,
    text: &str,
    font: FontId,
    ink: Color32,
    (width, rows): (f32, usize),
) -> f32 {
    let mut job = LayoutJob::simple(text.to_owned(), font, ink, width.max(1.0));
    job.wrap.max_rows = rows;
    let galley = painter.layout_job(job);
    let height = galley.size().y;
    painter.galley(at, galley, ink);
    height
}

/// Quadradinho de 22 px com o ícone do bloco.
pub fn tile(painter: &Painter, rect: Rect, glyph: &str, ink: Color32) {
    painter.rect_filled(rect, CornerRadius::same(6), SLOT);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(14.0),
        ink,
    );
}

/// Selo de 15 px de altura com o texto, com o meio da borda esquerda em `at`. Devolve a largura.
pub fn tag_left(painter: &Painter, at: Pos2, text: &str, ink: Color32, fill: Color32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::f_micro(), ink);
    let size = vec2(galley.size().x + 14.0, 15.0);
    let rect = Rect::from_min_size(pos2(at.x, at.y - size.y / 2.0), size);
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.galley(
        pos2(rect.left() + 7.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    size.x
}

/// Como `tag_left`, encostado à direita em `right_center`. Devolve o x da borda esquerda.
pub fn tag_right(
    painter: &Painter,
    right_center: Pos2,
    text: &str,
    ink: Color32,
    fill: Color32,
) -> f32 {
    let width = painter
        .layout_no_wrap(text.to_owned(), theme::f_micro(), ink)
        .size()
        .x
        + 14.0;
    let left = right_center.x - width;
    tag_left(painter, pos2(left, right_center.y), text, ink, fill);
    left
}

/// Selo com contorno fino e um pontinho (como "Em uso"), com o meio da borda esquerda em `at`. Devolve a largura.
pub fn tag_dot(painter: &Painter, at: Pos2, text: &str, color: Color32) -> f32 {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::f_micro(), color);
    let size = vec2(galley.size().x + 19.0, 15.0);
    let rect = Rect::from_min_size(pos2(at.x, at.y - size.y / 2.0), size);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, theme::alpha(color, 0.6)),
        StrokeKind::Inside,
    );
    painter.circle_filled(pos2(rect.left() + 8.0, rect.center().y), 2.5, color);
    painter.galley(
        pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    size.x
}

/// Área clicável de um bloco inteiro, com a mão no ponteiro e a dica.
pub fn hit(ui: &Ui, rect: Rect, id: impl Hash + std::fmt::Debug, tip: &str) -> Response {
    ui.interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// Executa `add` com o cursor no canto de `rect`, itens centralizados na vertical.
pub fn place<R>(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add)
        .inner
}

/// Tamanho do traço e do vão do pontilhado.
const DASH: f32 = 4.0;

/// Pontilhado ao longo de segmentos retos (horizontais ou verticais), numa só malha: bordas e cabos tracejados eram
/// centenas de formas a cada quadro.
pub fn dashed(painter: &Painter, points: &[Pos2], thickness: f32, color: Color32) {
    let mut mesh = Mesh::default();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        if length <= 0.0 {
            continue;
        }
        let dir = (b - a) / length;
        let wide = vec2(dir.y.abs(), dir.x.abs()) * (thickness / 2.0);
        let mut at = 0.0;
        while at < length {
            let end = (at + DASH).min(length);
            let dash = Rect::from_two_pos(a + dir * at, a + dir * end);
            mesh.add_colored_rect(dash.expand2(wide), color);
            at += 2.0 * DASH;
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Ícone de cada coluna do diagrama.
pub fn glyph_of(row: usize) -> &'static str {
    match row {
        0 => ph::GAME_CONTROLLER,
        1 => ph::CHAT_CIRCLE,
        2 => ph::MUSIC_NOTES,
        3 => ph::WAVEFORM,
        _ => ph::MICROPHONE,
    }
}

/// Linha de `ChannelId` para a posição `row` do diagrama (0..4).
pub fn channel_of(row: usize) -> ChannelId {
    ChannelId::ALL[row.min(3)]
}

/// Nome de um endpoint virtual sem o driver entre parênteses no fim: "Ressoa: PRO X 2 LIGHTSPEED (SteelSeries Sonar
/// Virtual Audio Device)" vira "Ressoa: PRO X 2 LIGHTSPEED". Só para endpoints virtuais; os físicos ficam inteiros.
pub fn virtual_name(name: &str) -> &str {
    if !name.ends_with(')') {
        return name;
    }
    let mut depth = 0_i32;
    for (at, c) in name.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            let head = name[..at].trim_end();
            return if head.is_empty() { name } else { head };
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::virtual_name;

    #[test]
    fn the_driver_in_parentheses_leaves_the_virtual_name() {
        let full = "Ressoa: PRO X 2 LIGHTSPEED (SteelSeries Sonar Virtual Audio Device)";
        assert_eq!(virtual_name(full), "Ressoa: PRO X 2 LIGHTSPEED");
        assert_eq!(
            virtual_name("Ressoa Chat: Fone (Driver (WDM))"),
            "Ressoa Chat: Fone"
        );
    }

    #[test]
    fn names_without_a_trailing_group_stay_whole() {
        assert_eq!(virtual_name("Ressoa Mídia"), "Ressoa Mídia");
        assert_eq!(virtual_name("(Só o grupo)"), "(Só o grupo)");
        assert_eq!(virtual_name(""), "");
    }
}
