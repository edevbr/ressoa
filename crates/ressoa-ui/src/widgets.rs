//! Controles próprios: fader vertical, medidor de LEDs, interruptor, controle segmentado, botões e selos.

use crate::theme::{
    self, ACCENT, ACCENT_DIM, DANGER, INPUT, LINE, LINE_SOFT, ON_ACCENT, RAISED, RAISED_HOVER,
    TEXT, TEXT_DIM,
};
use egui::{
    pos2, vec2, Button, Color32, CornerRadius, Frame, Key, Margin, Modifiers, Painter, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};

pub const FADER_PAD: f32 = 12.0;
const CAP_SIZE: egui::Vec2 = egui::Vec2::new(32.0, 16.0);

/// Posição vertical da alça do fader para um valor 0..1.
pub fn fader_y(rect: Rect, value: f32) -> f32 {
    rect.bottom() - FADER_PAD - value.clamp(0.0, 1.0) * (rect.height() - 2.0 * FADER_PAD)
}

/// Valor 0..1 que corresponde a uma posição vertical.
pub fn fader_value(rect: Rect, y: f32) -> f32 {
    ((rect.bottom() - FADER_PAD - y) / (rect.height() - 2.0 * FADER_PAD)).clamp(0.0, 1.0)
}

fn fader_keys(ui: &Ui, value: f32) -> f32 {
    let steps = [
        (Key::ArrowUp, 0.01),
        (Key::ArrowRight, 0.01),
        (Key::ArrowDown, -0.01),
        (Key::ArrowLeft, -0.01),
        (Key::PageUp, 0.1),
        (Key::PageDown, -0.1),
    ];
    let mut v = value;
    ui.input_mut(|i| {
        for (key, step) in steps {
            if i.consume_key(Modifiers::NONE, key) {
                v += step;
            }
        }
        if i.consume_key(Modifiers::NONE, Key::Home) {
            v = 1.0;
        }
        if i.consume_key(Modifiers::NONE, Key::End) {
            v = 0.0;
        }
    });
    v
}

fn fader_input(ui: &Ui, response: &Response, rect: Rect, value: f32) -> f32 {
    if response.double_clicked() {
        return 1.0;
    }
    let mut v = value;
    if response.is_pointer_button_down_on() {
        if let Some(pos) = response.interact_pointer_pos() {
            v = fader_value(rect, pos.y);
        }
    }
    if response.hovered() {
        v += ui.input(|i| i.smooth_scroll_delta.y) / 50.0 * 0.01;
    }
    if response.has_focus() {
        v = fader_keys(ui, v);
    }
    v.clamp(0.0, 1.0)
}

fn paint_fader(ui: &Ui, response: &Response, rect: Rect, value: f32, active: bool) {
    let painter = ui.painter_at(rect);
    let cx = rect.center().x;
    let groove = Rect::from_min_max(
        pos2(cx - 3.0, rect.top() + FADER_PAD),
        pos2(cx + 3.0, rect.bottom() - FADER_PAD),
    );
    painter.rect_filled(groove, CornerRadius::same(3), INPUT);
    for step in 0..=4 {
        let y = fader_y(rect, step as f32 / 4.0);
        painter.hline(cx - 14.0..=cx - 8.0, y, Stroke::new(1.0, LINE));
        painter.hline(cx + 8.0..=cx + 14.0, y, Stroke::new(1.0, LINE));
    }
    let cap_y = fader_y(rect, value);
    let fill = if active { ACCENT } else { ACCENT_DIM };
    painter.rect_filled(
        Rect::from_min_max(pos2(groove.left(), cap_y), groove.max),
        CornerRadius::same(3),
        fill,
    );
    let cap = Rect::from_center_size(pos2(cx, cap_y), CAP_SIZE);
    let cap_fill = if response.hovered() || response.is_pointer_button_down_on() {
        RAISED_HOVER
    } else {
        RAISED
    };
    painter.rect(
        cap,
        CornerRadius::same(4),
        cap_fill,
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    painter.hline(
        cap.left() + 6.0..=cap.right() - 6.0,
        cap_y,
        Stroke::new(2.0, fill),
    );
    if response.has_focus() {
        painter.rect_stroke(
            cap.expand(3.0),
            CornerRadius::same(6),
            Stroke::new(1.5, ACCENT),
            StrokeKind::Outside,
        );
    }
}

/// Fader vertical 0..1, linear como o do Sonar. Duplo clique volta a 100%, a roda do mouse e as setas ajustam em 1%.
pub fn fader(
    ui: &mut Ui,
    value: &mut f32,
    size: egui::Vec2,
    enabled: bool,
    label: &str,
) -> Response {
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(size, sense);
    if enabled {
        let next = fader_input(ui, &response, rect, *value);
        if (next - *value).abs() > f32::EPSILON {
            *value = next;
            response.mark_changed();
        }
    }
    if ui.is_rect_visible(rect) {
        paint_fader(ui, &response, rect, *value, enabled);
    }
    let v = f64::from(*value);
    response.widget_info(|| WidgetInfo::slider(enabled, v, label));
    response
}

/// Medidor de LEDs: `level` e `hold` em 0..1. Os dois segmentos de cima acendem em vermelho.
pub fn led_meter(painter: &Painter, rect: Rect, level: f32, hold: f32, active: bool) {
    const SEG: f32 = 4.0;
    const GAP: f32 = 2.0;
    let count = ((rect.height() + GAP) / (SEG + GAP)).floor().max(1.0) as usize;
    let lit = (level.clamp(0.0, 1.0) * count as f32).round() as usize;
    let held = ((hold.clamp(0.0, 1.0) * count as f32).round() as usize).min(count);
    for i in 0..count {
        let y = rect.bottom() - (i as f32 + 1.0) * (SEG + GAP) + GAP;
        let seg = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), SEG));
        let hot = i + 2 >= count;
        let on = active && (i < lit || i + 1 == held);
        let color = match (on, hot) {
            (true, true) => DANGER,
            (true, false) => ACCENT,
            (false, _) => LINE_SOFT,
        };
        painter.rect_filled(seg, CornerRadius::same(1), color);
    }
}

fn paint_switch(ui: &Ui, rect: Rect, response: &Response, on: bool) {
    let t = ui.ctx().animate_bool_with_time(response.id, on, 0.12);
    let fill = if on { ACCENT } else { RAISED_HOVER };
    let radius = rect.height() / 2.0;
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(radius as u8),
        fill,
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    let knob = if on { ON_ACCENT } else { TEXT };
    painter.circle_filled(pos2(x, rect.center().y), radius - 4.0, knob);
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(radius as u8 + 2),
            Stroke::new(1.5, ACCENT),
            StrokeKind::Outside,
        );
    }
}

/// Interruptor liga/desliga de 40x22.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let value = *on;
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, value, label));
    paint_switch(ui, rect, &response, value);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Controle segmentado (uma opção ativa). Retorna o índice escolhido neste quadro.
pub fn segmented(ui: &mut Ui, items: &[(&str, &str)], current: usize) -> Option<usize> {
    let mut picked = None;
    Frame::new()
        .fill(INPUT)
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (index, (glyph, label)) in items.iter().enumerate() {
                    if segment_button(ui, glyph, label, index == current).clicked() {
                        picked = Some(index);
                    }
                }
            });
        });
    picked
}

fn segment_button(ui: &mut Ui, glyph: &str, label: &str, selected: bool) -> Response {
    let (fill, ink) = if selected {
        (ACCENT, ON_ACCENT)
    } else {
        (Color32::TRANSPARENT, TEXT_DIM)
    };
    let text = RichText::new(format!("{glyph}  {label}")).color(ink);
    let text = if selected {
        text.family(egui::FontFamily::Name(theme::BOLD.into()))
    } else {
        text
    };
    ui.add(
        Button::new(text)
            .fill(fill)
            .min_size(vec2(0.0, 32.0))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
    )
}

/// Botão quadrado só com ícone e dica.
pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    ui.add(Button::new(theme::icon(glyph, 16.0)).min_size(vec2(32.0, 32.0)))
        .on_hover_text(tip)
}

/// Botão de ação principal, em destaque.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: impl Into<String>) -> Response {
    let label = RichText::new(text)
        .color(ON_ACCENT)
        .family(egui::FontFamily::Name(theme::BOLD.into()));
    ui.add_enabled(
        enabled,
        Button::new(label).fill(ACCENT).min_size(vec2(0.0, 32.0)),
    )
}

/// Botão comum com altura padrão.
pub fn button(ui: &mut Ui, enabled: bool, text: impl Into<String>) -> Response {
    ui.add_enabled(enabled, Button::new(text.into()).min_size(vec2(0.0, 32.0)))
}

/// Selo arredondado de uma linha.
pub fn pill(ui: &mut Ui, text: &str, ink: Color32, fill: Color32) {
    Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(ink));
        });
}

/// Ponto de estado de 10 px.
pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fader_mapping_round_trips() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(60.0, 240.0));
        for v in [0.0, 0.25, 0.5, 1.0] {
            assert!((fader_value(rect, fader_y(rect, v)) - v).abs() < 1e-5);
        }
        assert!(fader_y(rect, 1.0) < fader_y(rect, 0.0));
    }
}
