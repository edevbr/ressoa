//! Volume horizontal do diagrama: trilho com a zona de reforço (0 a 400%, o Fone 0 a 100%), escala e medidor de LEDs.
//! A escala e os passos vêm de `fader`; aqui só o desenho e o ponteiro, na horizontal.

use crate::fader::{self, Scale};
use crate::theme::{self, alpha, lighten, mix, INK, INK_OFF, MUTE, RULE, SLOT, WARN};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, Key, Mesh, Modifiers, Painter, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};

const CAP: Vec2 = Vec2::new(10.0, 18.0);
const WHEEL_NOTCH: f32 = 50.0;
const PAGE_NOTCHES: i32 = 10;
/// Opacidade da cor do canal no trilho acima de 100%.
const BOOST_ZONE_ALPHA: f32 = 0.22;

pub const BOOST_TIP: &str =
    "Acima de 100% o Ressoa reforça o som deste canal. O limitador segura os picos para não distorcer.";

pub struct Spec<'a> {
    pub scale: Scale,
    pub value: f32,
    pub color: Color32,
    pub muted: bool,
    pub label: &'a str,
}

pub struct Out {
    pub value: f32,
    pub changed: bool,
    /// O ponteiro está segurando o volume.
    pub held: bool,
}

/// Extremos do curso do centro da tampa dentro do trilho.
fn travel(track: Rect) -> (f32, f32) {
    (track.left() + CAP.x / 2.0, track.right() - CAP.x / 2.0)
}

/// Posição horizontal do centro da tampa para `value`.
pub fn x_of(track: Rect, scale: Scale, value: f32) -> f32 {
    let (left, right) = travel(track);
    left + scale.pos(value) * (right - left)
}

/// Valor para o ponteiro em `x` (com a trava magnética em 100%).
pub fn value_at(track: Rect, scale: Scale, x: f32) -> f32 {
    let (left, right) = travel(track);
    scale.value(scale.magnet((x - left) / (right - left)))
}

fn paint_track(painter: &Painter, track: Rect, spec: &Spec<'_>) {
    let round = CornerRadius::same(3);
    painter.rect_filled(track, round, SLOT);
    let unity = x_of(track, spec.scale, 1.0);
    let boostable = spec.scale == Scale::Boost;
    if boostable {
        let zone = Rect::from_min_max(pos2(unity, track.top()), track.max);
        let corner = CornerRadius {
            nw: 0,
            sw: 0,
            ne: 3,
            se: 3,
        };
        painter.rect_filled(zone, corner, alpha(spec.color, BOOST_ZONE_ALPHA));
    }
    let end = x_of(track, spec.scale, spec.value);
    let fill_to = if boostable { end.min(unity) } else { end };
    let base = Rect::from_min_max(track.min, pos2(fill_to, track.bottom()));
    painter.rect_filled(base, round, tone(spec.color, spec.muted));
    if boostable && spec.value > 1.0 {
        let extra = Rect::from_min_max(pos2(unity, track.top()), pos2(end, track.bottom()));
        painter.rect_filled(
            extra,
            CornerRadius::ZERO,
            tone(lighten(spec.color, 0.35), spec.muted),
        );
    }
    if boostable {
        painter.vline(
            unity,
            track.center().y - 6.0..=track.center().y + 6.0,
            Stroke::new(2.0, alpha(INK, 0.75)),
        );
    }
}

/// Cor de uma parte acesa: apagada quando o canal está no mudo.
fn tone(color: Color32, muted: bool) -> Color32 {
    if muted {
        mix(color, SLOT, 0.6)
    } else {
        color
    }
}

fn paint_cap(painter: &Painter, cap: Rect, spec: &Spec<'_>, hot: bool) {
    let fill = if hot { INK } else { mix(INK, SLOT, 0.06) };
    painter.rect_filled(cap, CornerRadius::same(theme::R_CAP), fill);
    painter.rect_stroke(
        cap,
        CornerRadius::same(theme::R_CAP),
        Stroke::new(1.0, SLOT),
        StrokeKind::Outside,
    );
    painter.hline(
        cap.left() + 2.0..=cap.right() - 2.0,
        cap.center().y.round(),
        Stroke::new(2.0, tone(spec.color, spec.muted)),
    );
}

/// Marcas da escala abaixo do trilho (0, 100, 200 e 400% no reforço); as pontas se encostam nas bordas do trilho.
pub fn paint_scale(painter: &Painter, track: Rect, scale: Scale, y: f32) {
    if scale != Scale::Boost {
        return;
    }
    for &mark in scale.marks().iter().filter(|m| **m != 0.5) {
        let (at, align) = if mark <= 0.0 {
            (track.left(), Align2::LEFT_CENTER)
        } else if mark >= scale.max() {
            (track.right(), Align2::RIGHT_CENTER)
        } else {
            (x_of(track, scale, mark), Align2::CENTER_CENTER)
        };
        let ink = if (mark - 1.0).abs() < f32::EPSILON {
            INK
        } else {
            INK_OFF
        };
        painter.text(
            pos2(at, y),
            align,
            fader::percent(mark).to_string(),
            theme::f_micro(),
            ink,
        );
    }
}

/// Soma da roda do mouse em passos inteiros; o resto fica guardado para o próximo quadro.
fn wheel_notches(ui: &Ui, response: &Response) -> i32 {
    if !response.hovered() {
        return 0;
    }
    let delta = ui.input(|i| i.smooth_scroll_delta.y);
    if delta == 0.0 {
        return 0;
    }
    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    let key = response.id.with("wheel");
    let total = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0) + delta;
    let notches = (total / WHEEL_NOTCH).trunc();
    ui.data_mut(|d| d.insert_temp(key, total - notches * WHEEL_NOTCH));
    notches as i32
}

/// Novo valor depois das teclas de seta, Page e Home/End (só com foco).
fn key_value(ui: &Ui, scale: Scale, value: f32) -> f32 {
    let mut v = value;
    ui.input_mut(|i| {
        let steps = [
            (Key::ArrowUp, 1),
            (Key::ArrowRight, 1),
            (Key::ArrowDown, -1),
            (Key::ArrowLeft, -1),
            (Key::PageUp, PAGE_NOTCHES),
            (Key::PageDown, -PAGE_NOTCHES),
        ];
        for (key, notches) in steps {
            if i.consume_key(Modifiers::NONE, key) {
                v = scale.nudge(v, notches);
            }
        }
        if i.consume_key(Modifiers::NONE, Key::Home) {
            v = 0.0;
        }
        if i.consume_key(Modifiers::NONE, Key::End) {
            v = scale.max();
        }
    });
    v
}

/// Valor pedido pelo ponteiro, mantendo a distância em que a tampa foi pega.
fn pointer_value(ui: &Ui, response: &Response, track: Rect, spec: &Spec<'_>) -> Option<f32> {
    let key = response.id.with("grab");
    let cap_x = x_of(track, spec.scale, spec.value);
    if ui.input(|i| i.pointer.primary_pressed()) && response.hovered() {
        let pos = response.interact_pointer_pos()?;
        let on_cap = (pos.x - cap_x).abs() <= CAP.x / 2.0 + 2.0;
        let offset = if on_cap { cap_x - pos.x } else { 0.0 };
        ui.data_mut(|d| d.insert_temp(key, offset));
    }
    if !response.is_pointer_button_down_on() {
        return None;
    }
    let pos = response.interact_pointer_pos()?;
    let offset = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    Some(value_at(track, spec.scale, pos.x + offset))
}

/// Desenha o volume no trilho `track` (6 px de altura) e processa o ponteiro, a roda e as setas.
pub fn show(ui: &mut Ui, track: Rect, spec: &Spec<'_>) -> Out {
    let hit = Rect::from_center_size(track.center(), vec2(track.width(), CAP.y + 8.0));
    let id = ui.scope_id().with(("volume", spec.label));
    let response = ui.interact(hit, id, Sense::click_and_drag());
    let mut value = spec.value;
    if response.double_clicked() {
        value = 1.0;
    } else if let Some(v) = pointer_value(ui, &response, track, spec) {
        value = v;
    }
    value = spec.scale.nudge(value, wheel_notches(ui, &response));
    if response.has_focus() {
        value = key_value(ui, spec.scale, value);
    }
    let held = response.is_pointer_button_down_on();
    let shown = Spec { value, ..*spec };
    let painter = ui.painter();
    paint_track(painter, track, &shown);
    let cap = Rect::from_center_size(pos2(x_of(track, spec.scale, value), track.center().y), CAP);
    paint_cap(painter, cap, &shown, response.hovered() || held);
    if response.has_focus() {
        painter.rect_stroke(
            track.expand(4.0),
            CornerRadius::same(5),
            Stroke::new(1.0, INK),
            StrokeKind::Outside,
        );
    }
    let name = spec.label.to_owned();
    response.widget_info(|| WidgetInfo::slider(true, f64::from(value), &name));
    if spec.scale == Scale::Boost && boost_hovered(ui, &response, track, spec.scale) {
        response.clone().on_hover_text(BOOST_TIP);
    }
    Out {
        value,
        changed: (value - spec.value).abs() > f32::EPSILON,
        held,
    }
}

fn boost_hovered(ui: &Ui, response: &Response, track: Rect, scale: Scale) -> bool {
    response.hovered()
        && ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| p.x > x_of(track, scale, 1.0))
}

/// Cor de cada segmento: o último em vermelho, os dois antes em aviso, os demais na cor do canal.
fn segment_color(index: usize, count: usize, channel: Color32) -> Color32 {
    match count - 1 - index {
        0 => MUTE,
        1 => WARN,
        _ => channel,
    }
}

/// Segmentos de 3 px com vão de 2 px que cabem em `width`.
pub fn meter_segments(width: f32) -> usize {
    ((width + 2.0) / 5.0).floor().max(1.0) as usize
}

/// Medidor de LEDs na horizontal: `level` e `hold` em 0..1. Sem `active` todos os segmentos ficam apagados.
/// Todos os segmentos vão numa só malha: são dezenas por medidor, a cada quadro.
pub fn led_meter(
    painter: &Painter,
    rect: Rect,
    (level, hold): (f32, f32),
    active: bool,
    channel: Color32,
) {
    let count = meter_segments(rect.width());
    let lit = (level.clamp(0.0, 1.0) * count as f32).round() as usize;
    let held = (hold.clamp(0.0, 1.0) * count as f32).round() as usize;
    let off = mix(SLOT, RULE, 0.35);
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(count * 4);
    mesh.reserve_triangles(count * 2);
    for i in 0..count {
        let x = rect.left() + i as f32 * 5.0;
        let seg = Rect::from_min_size(pos2(x, rect.top()), vec2(3.0, rect.height()));
        let on = active && (i < lit || i + 1 == held);
        let color = if on {
            segment_color(i, count, channel)
        } else {
            off
        };
        mesh.add_colored_rect(seg, color);
    }
    painter.add(Shape::mesh(mesh));
}

/// Ganho em dB quando o valor mostrado não é 100%; no zero não há dB a mostrar.
pub fn readout_db(value: f32) -> Option<String> {
    let shown = fader::percent(value);
    (shown != 100 && value > 0.0).then(|| crate::fmt::db(f64::from(fader::gain_db(value))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(200.0, 6.0))
    }

    #[test]
    fn the_ends_and_the_unity_mark_map_to_the_scale() {
        let t = track();
        assert_eq!(value_at(t, Scale::Boost, t.left() - 30.0), 0.0);
        assert_eq!(value_at(t, Scale::Boost, t.right() + 30.0), 4.0);
        assert_eq!(value_at(t, Scale::Boost, x_of(t, Scale::Boost, 1.0)), 1.0);
        assert_eq!(value_at(t, Scale::Unity, t.right() + 30.0), 1.0);
    }

    #[test]
    fn cap_position_round_trips_in_whole_percent() {
        let t = track();
        for pct in [0, 37, 100, 150, 272, 400] {
            let v = pct as f32 / 100.0;
            let back = value_at(t, Scale::Boost, x_of(t, Scale::Boost, v));
            assert!((back - v).abs() <= 0.03, "{pct}% -> {back}");
        }
    }

    #[test]
    fn the_meter_lights_from_the_left_and_keeps_the_hold_mark() {
        assert_eq!(meter_segments(100.0), 20);
        assert_eq!(meter_segments(1.0), 1);
        assert_eq!(segment_color(19, 20, INK), MUTE);
        assert_eq!(segment_color(18, 20, INK), WARN);
        assert_eq!(segment_color(0, 20, INK), INK);
    }

    #[test]
    fn db_readout_shows_whenever_the_volume_is_not_100_percent() {
        assert_eq!(readout_db(1.0), None);
        assert_eq!(readout_db(2.0).as_deref(), Some("+6,0 dB"));
        assert_eq!(readout_db(0.5).as_deref(), Some("\u{2212}6,0 dB"));
        assert_eq!(readout_db(0.0), None);
    }
}
