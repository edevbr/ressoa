//! Controle deslizante horizontal no estilo do fader: trilho em SLOT, preenchimento na cor do canal a partir da origem
//! e tampa pequena. Duplo clique volta ao valor padrão; a roda e as setas andam um passo.

use crate::theme::{self, lighten, INK, R_CAP, SLOT};
use egui::{
    pos2, vec2, CornerRadius, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo,
};
use std::ops::RangeInclusive;

const CAP: egui::Vec2 = egui::Vec2::new(12.0, 22.0);
const TRACK_H: f32 = 6.0;
const WHEEL_NOTCH: f32 = 50.0;

pub struct HSlider<'a> {
    pub range: RangeInclusive<f64>,
    pub step: f64,
    /// Valor para onde o duplo clique volta.
    pub default: f64,
    /// Valor em que o preenchimento começa (zero nos controles de -12 a +12 dB).
    pub origin: f64,
    pub color: egui::Color32,
    pub label: &'a str,
}

/// Curso da tampa: de `left` a `right`, já descontada a metade da tampa nas pontas.
#[derive(Clone, Copy, Debug)]
pub struct Travel {
    pub left: f32,
    pub right: f32,
}

impl Travel {
    pub fn new(rect: Rect) -> Travel {
        Travel {
            left: rect.left() + CAP.x / 2.0,
            right: rect.right() - CAP.x / 2.0,
        }
    }

    pub fn x_of(&self, value: f64, range: &RangeInclusive<f64>) -> f32 {
        let span = range.end() - range.start();
        let t = ((value - range.start()) / span).clamp(0.0, 1.0) as f32;
        self.left + t * (self.right - self.left)
    }

    /// Valor de uma posição horizontal, alinhado ao passo e preso à faixa.
    pub fn value_of(&self, x: f32, range: &RangeInclusive<f64>, step: f64) -> f64 {
        let t = f64::from(((x - self.left) / (self.right - self.left)).clamp(0.0, 1.0));
        let raw = range.start() + t * (range.end() - range.start());
        snap(raw, range, step)
    }
}

/// Alinha `value` ao passo (a partir do início da faixa) e prende na faixa.
pub fn snap(value: f64, range: &RangeInclusive<f64>, step: f64) -> f64 {
    let snapped = range.start() + ((value - range.start()) / step).round() * step;
    let clean = (snapped * 1e6).round() / 1e6;
    clean.clamp(*range.start(), *range.end())
}

fn paint(ui: &Ui, rect: Rect, value: f64, spec: &HSlider<'_>, response: &Response) {
    let travel = Travel::new(rect);
    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - CAP.x + 6.0, TRACK_H));
    painter.rect_filled(track, CornerRadius::same(3), SLOT);
    let x = travel.x_of(value, &spec.range);
    let x0 = travel.x_of(spec.origin, &spec.range);
    let fill = Rect::from_min_max(
        pos2(x.min(x0), track.top()),
        pos2(x.max(x0), track.bottom()),
    );
    painter.rect_filled(fill, CornerRadius::ZERO, spec.color);
    let cap = Rect::from_center_size(pos2(x, rect.center().y), CAP);
    let hot = response.hovered() || response.is_pointer_button_down_on();
    let fill = if hot {
        lighten(spec.color, 0.08)
    } else {
        spec.color
    };
    painter.rect_filled(cap, CornerRadius::same(R_CAP), fill);
    painter.vline(
        cap.center().x.round(),
        cap.top() + 5.0..=cap.bottom() - 5.0,
        Stroke::new(1.0, SLOT),
    );
    if response.is_pointer_button_down_on() {
        painter.rect_stroke(
            cap,
            CornerRadius::same(R_CAP),
            Stroke::new(1.0, INK),
            StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            cap.expand(2.0),
            CornerRadius::same(R_CAP + 1),
            Stroke::new(1.0, INK),
            StrokeKind::Outside,
        );
    }
}

fn wheel_steps(ui: &Ui, response: &Response) -> i32 {
    if !response.hovered() {
        return 0;
    }
    let delta = ui.input(|i| i.smooth_scroll_delta.y);
    if delta == 0.0 {
        return 0;
    }
    ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    let key = response.id.with("wheel");
    let total = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0) + delta;
    let notches = (total / WHEEL_NOTCH).trunc();
    ui.data_mut(|d| d.insert_temp(key, total - notches * WHEEL_NOTCH));
    notches as i32
}

fn key_steps(ui: &Ui) -> i32 {
    let mut steps = 0;
    ui.input_mut(|i| {
        for (key, delta) in [
            (Key::ArrowRight, 1),
            (Key::ArrowUp, 1),
            (Key::ArrowLeft, -1),
            (Key::ArrowDown, -1),
        ] {
            if i.consume_key(Modifiers::NONE, key) {
                steps += delta;
            }
        }
    });
    steps
}

/// Desenha o controle em um retângulo de `width` x 24 e altera `value`. Retorna a resposta (use `.changed()`).
pub fn show(ui: &mut Ui, value: &mut f64, spec: &HSlider<'_>, width: f32) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    let travel = Travel::new(rect);
    let before = *value;
    let mut v = before;
    if response.double_clicked() {
        v = spec.default;
    } else if response.is_pointer_button_down_on() {
        if let Some(pos) = response.interact_pointer_pos() {
            v = travel.value_of(pos.x, &spec.range, spec.step);
        }
    }
    let steps = wheel_steps(ui, &response)
        + if response.has_focus() {
            key_steps(ui)
        } else {
            0
        };
    v = snap(v + f64::from(steps) * spec.step, &spec.range, spec.step);
    if (v - before).abs() > f64::EPSILON {
        *value = v;
        response.mark_changed();
    }
    paint(ui, rect, *value, spec, &response);
    let name = spec.label.to_owned();
    let shown = *value;
    response.widget_info(|| WidgetInfo::slider(true, shown, &name));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Estilo de campo numérico ou seletor: fundo SLOT em vez do cinza de botão.
pub fn field_style(ui: &mut Ui) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = SLOT;
    w.inactive.bg_fill = SLOT;
    w.hovered.weak_bg_fill = theme::mix(SLOT, INK, 0.08);
    w.hovered.bg_fill = theme::mix(SLOT, INK, 0.08);
    w.active.weak_bg_fill = theme::mix(SLOT, INK, 0.12);
    w.active.bg_fill = theme::mix(SLOT, INK, 0.12);
    w.open.weak_bg_fill = SLOT;
    w.open.bg_fill = SLOT;
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGE: RangeInclusive<f64> = -12.0..=12.0;

    fn travel() -> Travel {
        Travel::new(Rect::from_min_size(pos2(10.0, 0.0), vec2(212.0, 24.0)))
    }

    #[test]
    fn ends_of_travel_map_to_the_range_ends() {
        let t = travel();
        assert_eq!(t.value_of(t.left - 40.0, &RANGE, 0.1), -12.0);
        assert_eq!(t.value_of(t.right + 40.0, &RANGE, 0.1), 12.0);
        assert_eq!(t.value_of((t.left + t.right) / 2.0, &RANGE, 0.1), 0.0);
    }

    #[test]
    fn position_round_trips_within_a_step() {
        let t = travel();
        for v in [-12.0, -6.3, 0.0, 4.5, 12.0] {
            let back = t.value_of(t.x_of(v, &RANGE), &RANGE, 0.1);
            assert!((back - v).abs() <= 0.1 + 1e-9, "{v} -> {back}");
        }
    }

    #[test]
    fn snap_follows_the_step_and_the_range() {
        assert_eq!(snap(0.04, &RANGE, 0.1), 0.0);
        assert_eq!(snap(0.06, &RANGE, 0.1), 0.1);
        assert_eq!(snap(99.0, &RANGE, 0.1), 12.0);
        assert_eq!(snap(-99.0, &RANGE, 0.1), -12.0);
        assert_eq!(snap(3.3, &(0.0..=12.0), 0.1), 3.3);
    }
}
