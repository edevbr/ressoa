//! Controles comuns: botões (normal, principal, discreto, perigo), interruptor, abas de canal, campo de busca, selos e
//! pontos de estado. O fader e o medidor ficam em `faderview.rs`.

use crate::theme::{
    self, alpha, lighten, BASE, DESK_HI, DESK_HOVER, INK, INK_DIM, INK_OFF, MUTE, RULE, R_CONTROL,
    SLOT,
};
use egui::{
    pos2, vec2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Response, Sense, Stroke,
    StrokeKind, TextEdit, Ui, UiBuilder, WidgetInfo,
};
use egui_phosphor::regular as ph;
use ressoa_config::ChannelId;

const BUTTON_HEIGHT: f32 = 32.0;
const ICON_SIZE: f32 = 16.0;
const GLYPH_GAP: f32 = 6.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// Botão comum, em DESK_HI.
    Normal,
    /// Ação principal da tela: fundo giz, texto escuro.
    Primary,
    /// Sem fundo; aparece só ao passar o mouse.
    Ghost,
    /// Estado aceso de perigo (mudo ligado).
    Danger,
}

/// Cores de fundo e de texto de um botão no estado atual.
pub fn button_colors(
    tone: Tone,
    enabled: bool,
    hovered: bool,
    pressed: bool,
) -> (Color32, Color32) {
    if !enabled {
        let fill = if tone == Tone::Ghost {
            Color32::TRANSPARENT
        } else {
            alpha(DESK_HI, 0.5)
        };
        return (fill, INK_OFF);
    }
    let (fill, ink) = match tone {
        Tone::Normal => (DESK_HI, INK),
        Tone::Primary => (INK, BASE),
        Tone::Ghost => (Color32::TRANSPARENT, INK_DIM),
        Tone::Danger => (MUTE, Color32::WHITE),
    };
    match (hovered, pressed) {
        (_, true) => (press_shade(tone, fill), hover_ink(tone, ink)),
        (true, false) => (hover_shade(tone, fill), hover_ink(tone, ink)),
        _ => (fill, ink),
    }
}

fn hover_shade(tone: Tone, fill: Color32) -> Color32 {
    match tone {
        Tone::Normal => DESK_HOVER,
        Tone::Ghost => DESK_HI,
        Tone::Primary | Tone::Danger => lighten(fill, 0.18),
    }
}

fn press_shade(tone: Tone, fill: Color32) -> Color32 {
    match tone {
        Tone::Normal | Tone::Ghost => RULE,
        Tone::Primary | Tone::Danger => theme::mix(fill, BASE, 0.12),
    }
}

fn hover_ink(tone: Tone, ink: Color32) -> Color32 {
    if tone == Tone::Ghost {
        INK
    } else {
        ink
    }
}

fn focus_ring(ui: &Ui, rect: Rect, radius: u8) {
    ui.painter().rect_stroke(
        rect.expand(1.0),
        CornerRadius::same(radius + 1),
        Stroke::new(1.5, INK),
        StrokeKind::Outside,
    );
}

/// Rótulo de um botão: ícone opcional e texto, já medidos.
struct Label {
    glyph: Option<std::sync::Arc<egui::Galley>>,
    text: Option<std::sync::Arc<egui::Galley>>,
}

impl Label {
    fn new(ui: &Ui, glyph: Option<&str>, text: &str, ink: Color32) -> Label {
        let paint = ui.painter();
        let glyph =
            glyph.map(|g| paint.layout_no_wrap(g.to_owned(), FontId::proportional(ICON_SIZE), ink));
        let text = (!text.is_empty())
            .then(|| paint.layout_no_wrap(text.to_owned(), theme::f_button(), ink));
        Label { glyph, text }
    }

    fn width(&self) -> f32 {
        let widths =
            [self.glyph.as_ref(), self.text.as_ref()].map(|g| g.map_or(0.0, |g| g.size().x));
        let gap = if self.glyph.is_some() && self.text.is_some() {
            GLYPH_GAP
        } else {
            0.0
        };
        widths[0] + gap + widths[1]
    }

    fn paint(&self, ui: &Ui, rect: Rect) {
        let mut x = rect.center().x - self.width() / 2.0;
        for galley in [&self.glyph, &self.text].into_iter().flatten() {
            let y = rect.center().y - galley.size().y / 2.0;
            ui.painter().galley(pos2(x, y), galley.clone(), INK);
            x += galley.size().x + GLYPH_GAP;
        }
    }
}

fn paint_button(
    ui: &mut Ui,
    tone: Tone,
    enabled: bool,
    label: (Option<&str>, &str),
    size: (Option<f32>, f32),
) -> Response {
    let (width, height) = size;
    let measure = Label::new(ui, label.0, label.1, INK);
    let padding = if height < BUTTON_HEIGHT { 16.0 } else { 24.0 };
    let w = width.unwrap_or(measure.width() + padding).max(height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(w, height), sense);
    let (fill, ink) = button_colors(
        tone,
        enabled,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    ui.painter()
        .rect_filled(rect, CornerRadius::same(R_CONTROL), fill);
    Label::new(ui, label.0, label.1, ink).paint(ui, rect);
    if response.has_focus() {
        focus_ring(ui, rect, R_CONTROL);
    }
    let name = label.1.to_owned();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, &name));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Botão com ícone opcional e texto, na largura do conteúdo.
pub fn button(ui: &mut Ui, tone: Tone, enabled: bool, glyph: Option<&str>, text: &str) -> Response {
    paint_button(ui, tone, enabled, (glyph, text), (None, BUTTON_HEIGHT))
}

/// Botão baixo (26 px) para as listas dos blocos do diagrama.
pub fn button_small(ui: &mut Ui, tone: Tone, glyph: Option<&str>, text: &str) -> Response {
    paint_button(ui, tone, true, (glyph, text), (None, 26.0))
}

/// Botão com largura fixa (ocupa a largura inteira de uma coluna, por exemplo).
pub fn button_wide(
    ui: &mut Ui,
    tone: Tone,
    enabled: bool,
    label: (Option<&str>, &str),
    width: f32,
) -> Response {
    paint_button(ui, tone, enabled, label, (Some(width), BUTTON_HEIGHT))
}

/// Botão quadrado discreto só com ícone, com dica.
pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str, size: f32) -> Response {
    icon_button_tone(ui, glyph, tip, size, Tone::Ghost)
}

/// Botão quadrado só com ícone, no tom escolhido.
pub fn icon_button_tone(ui: &mut Ui, glyph: &str, tip: &str, size: f32, tone: Tone) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let (fill, ink) = button_colors(
        tone,
        true,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    ui.painter()
        .rect_filled(rect, CornerRadius::same(R_CONTROL), fill);
    let galley =
        ui.painter()
            .layout_no_wrap(glyph.to_owned(), FontId::proportional(ICON_SIZE), ink);
    let pos = rect.center() - galley.size() / 2.0;
    ui.painter().galley(pos, galley, ink);
    if response.has_focus() {
        focus_ring(ui, rect, R_CONTROL);
    }
    let name = tip.to_owned();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
    response
        .on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Selo clicável totalmente arredondado, com ícone e texto, de altura `height`.
pub fn chip_button(
    ui: &mut Ui,
    label: (&str, &str),
    ink: Color32,
    fill: Color32,
    height: f32,
) -> Response {
    let paint = ui.painter();
    let glyph = paint.layout_no_wrap(label.0.to_owned(), FontId::proportional(14.0), ink);
    let text = paint.layout_no_wrap(label.1.to_owned(), theme::f_chip(), ink);
    let width = 12.0 + glyph.size().x + GLYPH_GAP + text.size().x + 12.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let shade = if response.hovered() {
        lighten(fill, 0.1)
    } else {
        fill
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same((height / 2.0) as u8), shade);
    let y = |h: f32| rect.center().y - h / 2.0;
    ui.painter().galley(
        pos2(rect.left() + 12.0, y(glyph.size().y)),
        glyph.clone(),
        ink,
    );
    ui.painter().galley(
        pos2(
            rect.left() + 12.0 + glyph.size().x + GLYPH_GAP,
            y(text.size().y),
        ),
        text,
        ink,
    );
    if response.has_focus() {
        focus_ring(ui, rect, (height / 2.0) as u8);
    }
    let name = label.1.to_owned();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Ponto de estado de 8 px.
pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// Interruptor liga/desliga de 36x20 na cor dada quando ligado.
pub fn switch(ui: &mut Ui, on: &mut bool, color: Color32, label: &str) -> Response {
    switch_sized(ui, vec2(36.0, 20.0), on, color, label)
}

/// Interruptor pequeno (26x15) dos blocos do diagrama.
pub fn mini_switch(ui: &mut Ui, on: &mut bool, color: Color32, label: &str) -> Response {
    switch_sized(ui, vec2(26.0, 15.0), on, color, label)
}

fn switch_sized(
    ui: &mut Ui,
    size: egui::Vec2,
    on: &mut bool,
    color: Color32,
    label: &str,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let value = *on;
    let name = label.to_owned();
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, value, &name));
    let t = ui.ctx().animate_bool_with_time(response.id, value, 0.12);
    let radius = rect.height() / 2.0;
    let track = if value { color } else { DESK_HOVER };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius as u8), track);
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    let knob = if value { BASE } else { INK_DIM };
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), radius - 3.0, knob);
    if response.has_focus() {
        focus_ring(ui, rect, radius as u8);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Caixa de seleção de 18 px: vazia em SLOT com contorno, marcada na cor dada com o ícone de confirmação.
pub fn check(ui: &mut Ui, on: &mut bool, color: Color32, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let value = *on;
    let name = label.to_owned();
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, value, &name));
    let round = CornerRadius::same(4);
    if value {
        ui.painter().rect_filled(rect, round, color);
        let galley =
            ui.painter()
                .layout_no_wrap(ph::CHECK.to_owned(), FontId::proportional(13.0), BASE);
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, BASE);
    } else {
        ui.painter().rect_filled(rect, round, SLOT);
        let edge = if response.hovered() { INK_DIM } else { RULE };
        ui.painter()
            .rect_stroke(rect, round, Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    if response.has_focus() {
        focus_ring(ui, rect, 4);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Abas de canal em pílulas dentro de um trilho escuro: bolinha na cor do canal, nome e, se houver, a contagem.
/// Retorna o canal clicado.
pub fn channel_pills(
    ui: &mut Ui,
    current: ChannelId,
    counts: Option<[usize; 4]>,
) -> Option<ChannelId> {
    let mut picked = None;
    Frame::new()
        .fill(SLOT)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for ch in ChannelId::ALL {
                    let count = counts.map(|c| c[ch as usize]);
                    if channel_pill(ui, ch, ch == current, count).clicked() {
                        picked = Some(ch);
                    }
                }
            });
        });
    picked
}

fn channel_pill(ui: &mut Ui, ch: ChannelId, selected: bool, count: Option<usize>) -> Response {
    let ink = if selected { INK } else { INK_DIM };
    let name = ui
        .painter()
        .layout_no_wrap(ch.label().to_owned(), theme::f_button(), ink);
    let number = count.map(|n| {
        ui.painter()
            .layout_no_wrap(n.to_string(), theme::f_small(), INK_OFF)
    });
    let tail = number.as_ref().map_or(0.0, |n| 6.0 + n.size().x);
    let width = 11.0 + 8.0 + 6.0 + name.size().x + tail + 11.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(R_CONTROL), DESK_HOVER);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(R_CONTROL), alpha(INK, 0.06));
    }
    let cy = rect.center().y;
    let dot = pos2(rect.left() + 15.0, cy);
    ui.painter()
        .circle_filled(dot, 4.0, theme::color_of_channel(ch));
    let mut x = rect.left() + 29.0;
    let name_width = name.size().x;
    ui.painter()
        .galley(pos2(x, cy - name.size().y / 2.0), name, ink);
    x += name_width + 6.0;
    if let Some(n) = number {
        ui.painter()
            .galley(pos2(x, cy - n.size().y / 2.0), n, INK_OFF);
    }
    if response.has_focus() {
        focus_ring(ui, rect, R_CONTROL);
    }
    let label = ch.label().to_owned();
    response.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, selected, &label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Campo de busca em SLOT com a lupa dentro. Retorna `true` se o texto mudou.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(R_CONTROL), SLOT);
    let glyph = theme::icon(ph::MAGNIFYING_GLASS, ICON_SIZE, INK_OFF);
    let galley = ui.painter().layout_no_wrap(
        glyph.text().to_owned(),
        FontId::proportional(ICON_SIZE),
        INK_OFF,
    );
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        INK_OFF,
    );
    let inner = Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top()),
        pos2(rect.right() - 8.0, rect.bottom()),
    );
    // O campo de texto vive num Ui filho que não aloca espaço no pai: o retângulo já foi reservado acima.
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(layout));
    let response = child.add_sized(
        inner.size(),
        TextEdit::singleline(text)
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new(hint).color(INK_OFF))
            .align(egui::Align2::LEFT_CENTER),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(R_CONTROL),
            Stroke::new(1.0, RULE),
            StrokeKind::Inside,
        );
    }
    response.changed()
}

/// Linha divisória fina na altura `y`, de `x0` a `x1`.
pub fn hrule(ui: &Ui, x0: f32, x1: f32, y: f32) {
    ui.painter()
        .hline(x0..=x1, y, Stroke::new(1.0, theme::RULE_SOFT));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_buttons_are_muted() {
        let (fill, ink) = button_colors(Tone::Primary, false, true, false);
        assert_eq!(ink, INK_OFF);
        assert_ne!(fill, INK);
    }

    #[test]
    fn primary_is_chalk_on_dark_and_lightens_on_hover() {
        let (fill, ink) = button_colors(Tone::Primary, true, false, false);
        assert_eq!((fill, ink), (INK, BASE));
        let (hover, _) = button_colors(Tone::Primary, true, true, false);
        assert!(hover.r() >= fill.r());
        assert_ne!(hover, fill);
    }

    #[test]
    fn ghost_has_no_fill_until_hover() {
        assert_eq!(
            button_colors(Tone::Ghost, true, false, false).0,
            Color32::TRANSPARENT
        );
        assert_eq!(button_colors(Tone::Ghost, true, true, false).0, DESK_HI);
        assert_eq!(
            button_colors(Tone::Danger, true, false, false),
            (MUTE, Color32::WHITE)
        );
    }
}
