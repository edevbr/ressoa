//! Fader vertical de mesa de som: escala à esquerda, trilho no centro, tampa colorida, medidor de LEDs à direita.
//! A matemática do curso e do valor está em `fader.rs`; aqui ficam o desenho e a interação (arrasto com trava em 100%,
//! duplo clique, roda do mouse e teclado).

use crate::fader::{self, Scale};
use crate::fmt;
use crate::theme::{self, alpha, lighten, mix, BASE, INK, INK_OFF, MUTE, R_CAP, SLOT, WARN};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, Key, Modifiers, Painter, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo,
};

pub const CAP: egui::Vec2 = egui::Vec2::new(36.0, 18.0);
const TRACK_W: f32 = 6.0;
/// Do centro do trilho até a borda esquerda da coluna de rótulos.
const LEFT_REACH: f32 = 46.0;
/// Do centro do trilho até a borda direita do medidor.
const RIGHT_REACH: f32 = 32.0;
const METER_OFFSET: f32 = 26.0;
const METER_W: f32 = 6.0;
const LABEL_RIGHT: f32 = 20.0;
const WHEEL_NOTCH: f32 = 50.0;
const PAGE_NOTCHES: i32 = 10;

/// Opacidade da cor do canal no trilho acima de 100%.
pub const BOOST_ZONE_ALPHA: f32 = 0.22;

pub const BOOST_TIP: &str =
    "Acima de 100% o Ressoa reforça o som deste canal. O limitador segura os picos para não distorcer.";

/// Dados de um fader para um quadro.
pub struct FaderSpec<'a> {
    pub scale: Scale,
    pub value: f32,
    pub color: Color32,
    pub muted: bool,
    /// Nível e pico segurado do medidor, 0..1.
    pub meter: (f32, f32),
    pub label: &'a str,
}

pub struct FaderOut {
    pub value: f32,
    pub changed: bool,
    /// O ponteiro está segurando o fader.
    pub held: bool,
}

/// Geometria do fader dentro de uma área.
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub cx: f32,
    pub top: f32,
    pub bottom: f32,
    pub area: Rect,
}

impl Geometry {
    pub fn new(area: Rect) -> Geometry {
        let cx = (area.center().x + (LEFT_REACH - RIGHT_REACH) / 2.0).round();
        Geometry {
            cx,
            top: area.top() + CAP.y / 2.0,
            bottom: area.bottom() - CAP.y / 2.0,
            area,
        }
    }

    /// Altura do ponto de curso `pos` (0 embaixo, 1 em cima).
    pub fn y_of(&self, pos: f32) -> f32 {
        self.bottom - pos.clamp(0.0, 1.0) * (self.bottom - self.top)
    }

    /// Curso (0..1) de uma altura.
    pub fn pos_of(&self, y: f32) -> f32 {
        ((self.bottom - y) / (self.bottom - self.top)).clamp(0.0, 1.0)
    }

    fn hit(&self) -> Rect {
        Rect::from_min_max(
            pos2(self.cx - LEFT_REACH, self.area.top()),
            pos2(self.cx + RIGHT_REACH + 2.0, self.area.bottom()),
        )
    }

    fn track(&self) -> Rect {
        Rect::from_min_max(
            pos2(self.cx - TRACK_W / 2.0, self.top),
            pos2(self.cx + TRACK_W / 2.0, self.bottom),
        )
    }

    fn meter(&self) -> Rect {
        Rect::from_min_max(
            pos2(self.cx + METER_OFFSET, self.top),
            pos2(self.cx + METER_OFFSET + METER_W, self.bottom),
        )
    }

    fn cap(&self, pos: f32) -> Rect {
        Rect::from_center_size(pos2(self.cx, self.y_of(pos)), CAP)
    }
}

/// Número de segmentos de 3 px com vão de 1 px que cabem em `height`.
pub fn meter_segments(height: f32) -> usize {
    ((height + 1.0) / 4.0).floor().max(1.0) as usize
}

/// Cor de cada segmento: os três de cima em aviso (o mais alto em vermelho), os demais na cor do canal.
fn segment_color(index: usize, count: usize, channel: Color32) -> Color32 {
    match count - 1 - index {
        0 => MUTE,
        1 | 2 => WARN,
        _ => channel,
    }
}

/// Medidor de LEDs: `level` e `hold` em 0..1. Sem `active` todos os segmentos ficam apagados.
pub fn led_meter(
    painter: &Painter,
    rect: Rect,
    level: f32,
    hold: f32,
    active: bool,
    channel: Color32,
) {
    let count = meter_segments(rect.height());
    let lit = (level.clamp(0.0, 1.0) * count as f32).round() as usize;
    let held = (hold.clamp(0.0, 1.0) * count as f32).round() as usize;
    for i in 0..count {
        let y = rect.bottom() - (i as f32 + 1.0) * 4.0 + 1.0;
        let seg = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 3.0));
        let on = active && (i < lit || i + 1 == held);
        let color = if on {
            segment_color(i, count, channel)
        } else {
            SLOT
        };
        painter.rect_filled(seg, CornerRadius::ZERO, color);
    }
}

/// Cor das marcas da zona de reforço: a do canal, escurecida.
pub fn boost_mark_color(channel: Color32) -> Color32 {
    mix(channel, SLOT, 0.35)
}

fn paint_scale(painter: &Painter, geo: &Geometry, scale: Scale, channel: Color32) {
    for &mark in scale.marks() {
        let y = geo.y_of(scale.pos(mark)).round();
        let unity = (mark - 1.0).abs() < f32::EPSILON;
        let ink = match (unity, mark > 1.0 && scale == Scale::Boost) {
            (true, _) => INK,
            (false, true) => boost_mark_color(channel),
            (false, false) => INK_OFF,
        };
        let (reach, right) = if unity { (14.0, true) } else { (11.0, false) };
        painter.hline(geo.cx - reach..=geo.cx - 5.0, y, Stroke::new(1.0, ink));
        if right {
            painter.hline(geo.cx + 5.0..=geo.cx + reach, y, Stroke::new(1.0, ink));
        }
        let label = fader::percent(mark).to_string();
        painter.text(
            pos2(geo.cx - LABEL_RIGHT, y),
            Align2::RIGHT_CENTER,
            label,
            theme::f_scale(),
            ink,
        );
    }
}

fn paint_track(painter: &Painter, geo: &Geometry, spec: &FaderSpec<'_>) {
    let track = geo.track();
    let round = CornerRadius::same(3);
    painter.rect_filled(track, round, SLOT);
    let unity_y = geo.y_of(spec.scale.pos(1.0));
    if spec.scale == Scale::Boost {
        let zone = Rect::from_min_max(track.min, pos2(track.right(), unity_y));
        painter.rect_filled(
            zone,
            CornerRadius {
                nw: 3,
                ne: 3,
                sw: 0,
                se: 0,
            },
            alpha(spec.color, BOOST_ZONE_ALPHA),
        );
    }
    let top_y = geo.y_of(spec.scale.pos(spec.value));
    if spec.value > 1.0 && spec.scale == Scale::Boost {
        let base = Rect::from_min_max(pos2(track.left(), unity_y), track.max);
        painter.rect_filled(
            base,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 3,
                se: 3,
            },
            spec.color,
        );
        let boost = Rect::from_min_max(pos2(track.left(), top_y), pos2(track.right(), unity_y));
        painter.rect_filled(
            boost,
            CornerRadius {
                nw: 3,
                ne: 3,
                sw: 0,
                se: 0,
            },
            lighten(spec.color, 0.35),
        );
    } else {
        let fill = Rect::from_min_max(pos2(track.left(), top_y), track.max);
        painter.rect_filled(fill, round, spec.color);
    }
}

fn paint_cap(painter: &Painter, cap: Rect, spec: &FaderSpec<'_>, hovered: bool, held: bool) {
    let mut fill = if hovered || held {
        lighten(spec.color, 0.08)
    } else {
        spec.color
    };
    if spec.muted {
        fill = mix(fill, SLOT, 0.6);
    }
    painter.rect_filled(cap, CornerRadius::same(R_CAP), fill);
    painter.hline(
        cap.left() + 5.0..=cap.right() - 5.0,
        cap.center().y.round(),
        Stroke::new(1.0, SLOT),
    );
    if held {
        painter.rect_stroke(
            cap,
            CornerRadius::same(R_CAP),
            Stroke::new(1.0, INK),
            StrokeKind::Inside,
        );
    }
}

fn paint(ui: &Ui, geo: &Geometry, spec: &FaderSpec<'_>, state: (bool, bool, bool)) {
    let (hovered, held, focused) = state;
    let painter = ui.painter_at(geo.area.expand(2.0));
    paint_scale(&painter, geo, spec.scale, spec.color);
    paint_track(&painter, geo, spec);
    led_meter(
        &painter,
        geo.meter(),
        spec.meter.0,
        spec.meter.1,
        !spec.muted,
        spec.color,
    );
    if focused {
        painter.rect_stroke(
            geo.track().expand(3.0),
            CornerRadius::same(5),
            Stroke::new(1.0, INK),
            StrokeKind::Outside,
        );
    }
    paint_cap(
        &painter,
        geo.cap(spec.scale.pos(spec.value)),
        spec,
        hovered,
        held,
    );
    let _ = BASE;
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
    ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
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
            v = scale.max();
        }
        if i.consume_key(Modifiers::NONE, Key::End) {
            v = 0.0;
        }
    });
    v
}

/// Valor para o ponteiro na altura `y` (já com a posição de pegada da tampa).
pub fn value_at(geo: &Geometry, scale: Scale, y: f32) -> f32 {
    scale.value(scale.magnet(geo.pos_of(y)))
}

fn pointer_value(
    ui: &Ui,
    response: &Response,
    geo: &Geometry,
    spec: &FaderSpec<'_>,
) -> Option<f32> {
    let key = response.id.with("grab");
    if ui.input(|i| i.pointer.primary_pressed()) && response.hovered() {
        let pos = response.interact_pointer_pos()?;
        let cap = geo.cap(spec.scale.pos(spec.value));
        let offset = if cap.contains(pos) {
            cap.center().y - pos.y
        } else {
            0.0
        };
        ui.data_mut(|d| d.insert_temp(key, offset));
    }
    if !response.is_pointer_button_down_on() {
        return None;
    }
    let pos = response.interact_pointer_pos()?;
    let offset = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    Some(value_at(geo, spec.scale, pos.y + offset))
}

/// Desenha o fader na `area` e processa a interação. A tampa mostra o valor devolvido já neste quadro.
pub fn show(ui: &mut Ui, area: Rect, spec: &FaderSpec<'_>) -> FaderOut {
    let geo = Geometry::new(area);
    let id = ui.scope_id().with(("fader", spec.label));
    let response = ui.interact(geo.hit(), id, Sense::click_and_drag());
    let mut value = spec.value;
    if response.double_clicked() {
        value = 1.0;
    } else if let Some(v) = pointer_value(ui, &response, &geo, spec) {
        value = v;
    }
    value = spec.scale.nudge(value, wheel_notches(ui, &response));
    if response.has_focus() {
        value = key_value(ui, spec.scale, value);
    }
    let held = response.is_pointer_button_down_on();
    let drawn = FaderSpec {
        value,
        label: spec.label,
        ..*spec
    };
    paint(
        ui,
        &geo,
        &drawn,
        (response.hovered(), held, response.has_focus()),
    );
    let name = spec.label.to_owned();
    response.widget_info(|| WidgetInfo::slider(true, f64::from(value), &name));
    if spec.scale == Scale::Boost
        && response.hovered()
        && ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| p.y < geo.y_of(spec.scale.pos(1.0)))
    {
        response.clone().on_hover_text(BOOST_TIP);
    }
    FaderOut {
        value,
        changed: (value - spec.value).abs() > f32::EPSILON,
        held,
    }
}

/// Texto da leitura: número e "%" separados; acima de 100% inclui o ganho em dB.
pub fn readout_db(value: f32) -> Option<String> {
    (value > 1.0).then(|| fmt::db(f64::from(fader::gain_db(value))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> Geometry {
        Geometry::new(Rect::from_min_size(pos2(100.0, 50.0), vec2(160.0, 300.0)))
    }

    #[test]
    fn travel_maps_both_ways() {
        let g = geo();
        assert_eq!(g.y_of(0.0), g.bottom);
        assert_eq!(g.y_of(1.0), g.top);
        for pos in [0.0, 0.25, 0.75, 1.0] {
            assert!((g.pos_of(g.y_of(pos)) - pos).abs() < 1e-5);
        }
        assert!((g.top - (50.0 + CAP.y / 2.0)).abs() < 1e-5);
    }

    #[test]
    fn composite_is_centered_in_its_area() {
        let g = geo();
        let left = g.cx - LEFT_REACH;
        let right = g.cx + RIGHT_REACH;
        assert!(((left + right) / 2.0 - g.area.center().x).abs() <= 1.0);
    }

    #[test]
    fn pointer_value_snaps_to_unity_and_reaches_the_top() {
        let g = geo();
        let near_unity = g.y_of(fader::UNITY_POS + 0.01);
        assert_eq!(value_at(&g, Scale::Boost, near_unity), 1.0);
        assert_eq!(value_at(&g, Scale::Boost, g.top - 40.0), 4.0);
        assert_eq!(value_at(&g, Scale::Boost, g.bottom + 40.0), 0.0);
        assert_eq!(value_at(&g, Scale::Unity, g.top), 1.0);
    }

    #[test]
    fn meter_segments_and_colors() {
        assert_eq!(meter_segments(3.0), 1);
        assert_eq!(meter_segments(7.0), 2);
        assert_eq!(meter_segments(299.0), 75);
        assert_eq!(segment_color(9, 10, theme::GAME), MUTE);
        assert_eq!(segment_color(8, 10, theme::GAME), WARN);
        assert_eq!(segment_color(7, 10, theme::GAME), WARN);
        assert_eq!(segment_color(6, 10, theme::GAME), theme::GAME);
    }

    #[test]
    fn boost_marks_are_the_channel_color_darkened() {
        let dark = boost_mark_color(theme::GAME);
        assert!(dark.g() < theme::GAME.g() && dark.g() > SLOT.g());
        const { assert!(BOOST_ZONE_ALPHA >= 0.2) };
    }

    #[test]
    fn readout_shows_db_only_above_unity() {
        assert_eq!(readout_db(1.0), None);
        assert_eq!(readout_db(0.5), None);
        assert_eq!(readout_db(2.0).as_deref(), Some("+6,0 dB"));
        assert_eq!(readout_db(4.0).as_deref(), Some("+12,0 dB"));
    }
}

/// Testes de interação sem janela: um `egui::Context` recebe eventos de ponteiro, teclado e roda, quadro a quadro,
/// do mesmo jeito que a aplicação alimenta o fader com o valor devolvido no quadro anterior.
#[cfg(test)]
mod interaction {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput};

    struct Sim {
        ctx: Context,
        time: f64,
        value: f32,
        scale: Scale,
        area: Rect,
    }

    impl Sim {
        fn new(scale: Scale, value: f32) -> Sim {
            let area = Rect::from_min_size(pos2(20.0, 20.0), vec2(160.0, 320.0));
            let mut sim = Sim {
                ctx: Context::default(),
                time: 0.0,
                value,
                scale,
                area,
            };
            sim.frame(Vec::new());
            sim
        }

        fn geo(&self) -> Geometry {
            Geometry::new(self.area)
        }

        fn frame(&mut self, events: Vec<Event>) -> FaderOut {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (scale, value, area) = (self.scale, self.value, self.area);
            let mut out = None;
            let full = self.ctx.run_ui(input, |ui| {
                let spec = FaderSpec {
                    scale,
                    value,
                    color: theme::GAME,
                    muted: false,
                    meter: (0.0, 0.0),
                    label: "teste",
                };
                out = Some(show(ui, area, &spec));
            });
            full.drop_without_applying_deltas();
            let out = out.expect("o fader foi desenhado");
            self.value = out.value;
            out
        }

        fn cap_center(&self) -> egui::Pos2 {
            self.geo().cap(self.scale.pos(self.value)).center()
        }

        fn press(&mut self, at: egui::Pos2) -> FaderOut {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(at, true)])
        }

        fn drag_to(&mut self, at: egui::Pos2) -> FaderOut {
            self.frame(vec![Event::PointerMoved(at)])
        }

        fn release(&mut self, at: egui::Pos2) -> FaderOut {
            self.frame(vec![button(at, false)])
        }
    }

    fn button(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn dragging_the_cap_up_boosts_and_the_top_reaches_400() {
        let mut sim = Sim::new(Scale::Boost, 1.0);
        let start = sim.cap_center();
        sim.press(start);
        let out = sim.drag_to(start - vec2(0.0, 40.0));
        assert!(out.held && out.changed);
        assert!(out.value > 1.0 && out.value < 4.0, "{}", out.value);
        let top = sim.geo().y_of(1.0) - 50.0;
        let out = sim.drag_to(pos2(start.x, top));
        assert_eq!(out.value, 4.0);
        let out = sim.release(pos2(start.x, top));
        assert!(!out.held);
        assert_eq!(out.value, 4.0);
    }

    #[test]
    fn grabbing_the_cap_does_not_make_it_jump() {
        let mut sim = Sim::new(Scale::Boost, 0.5);
        let grab = sim.cap_center() + vec2(0.0, 6.0);
        let out = sim.press(grab);
        assert_eq!(out.value, 0.5, "pegar na tampa não move o valor");
        let out = sim.drag_to(grab - vec2(0.0, 20.0));
        assert!(out.value > 0.5);
    }

    #[test]
    fn clicking_the_track_jumps_there() {
        let mut sim = Sim::new(Scale::Boost, 1.0);
        let target = sim.geo().y_of(sim.scale.pos(0.5));
        let out = sim.press(pos2(sim.geo().cx, target));
        assert!((out.value - 0.5).abs() <= 0.02, "{}", out.value);
    }

    #[test]
    fn dragging_near_100_percent_sticks_to_it() {
        let mut sim = Sim::new(Scale::Boost, 0.5);
        let start = sim.cap_center();
        sim.press(start);
        let near_unity = sim.geo().y_of(fader::UNITY_POS + 0.01);
        let out = sim.drag_to(pos2(start.x, near_unity));
        assert_eq!(out.value, 1.0);
    }

    #[test]
    fn unity_scale_never_exceeds_100_percent() {
        let mut sim = Sim::new(Scale::Unity, 0.5);
        let start = sim.cap_center();
        sim.press(start);
        let out = sim.drag_to(pos2(start.x, sim.geo().top - 80.0));
        assert_eq!(out.value, 1.0);
        let out = sim.drag_to(pos2(start.x, sim.geo().bottom + 80.0));
        assert_eq!(out.value, 0.0);
    }

    #[test]
    fn double_click_returns_to_100_percent() {
        let mut sim = Sim::new(Scale::Boost, 2.5);
        let at = pos2(sim.geo().cx, sim.geo().y_of(0.2));
        sim.frame(vec![Event::PointerMoved(at)]);
        sim.frame(vec![button(at, true)]);
        sim.frame(vec![button(at, false)]);
        sim.frame(vec![button(at, true)]);
        let out = sim.frame(vec![button(at, false)]);
        assert_eq!(
            out.value, 1.0,
            "valor depois do duplo clique: {}",
            out.value
        );
    }

    /// Leva o foco do teclado ao fader com Tab (o egui não dá foco a um clique de mouse em controles que não são de texto).
    fn focused(scale: Scale, value: f32) -> Sim {
        let mut sim = Sim::new(scale, value);
        sim.frame(vec![key(Key::Tab)]);
        sim.frame(Vec::new());
        assert!(
            sim.ctx.memory(|m| m.focused()).is_some(),
            "Tab deve levar o foco ao fader"
        );
        sim
    }

    #[test]
    fn arrow_keys_step_one_point_below_100_percent() {
        let mut sim = focused(Scale::Boost, 0.5);
        assert_eq!(sim.frame(vec![key(Key::ArrowUp)]).value, 0.51);
        assert_eq!(sim.frame(vec![key(Key::ArrowDown)]).value, 0.5);
        assert_eq!(sim.frame(vec![key(Key::PageUp)]).value, 0.6);
    }

    #[test]
    fn arrow_keys_step_five_points_above_100_percent_and_stop_at_100_going_down() {
        let mut sim = focused(Scale::Boost, 1.5);
        assert_eq!(sim.frame(vec![key(Key::ArrowUp)]).value, 1.55);
        assert_eq!(sim.frame(vec![key(Key::ArrowDown)]).value, 1.5);
        let mut near = focused(Scale::Boost, 1.02);
        assert_eq!(near.frame(vec![key(Key::ArrowDown)]).value, 1.0);
        assert_eq!(near.frame(vec![key(Key::ArrowDown)]).value, 0.99);
        assert_eq!(near.frame(vec![key(Key::Home)]).value, 4.0);
        assert_eq!(near.frame(vec![key(Key::End)]).value, 0.0);
    }

    #[test]
    fn mouse_wheel_moves_the_value_after_a_few_frames() {
        let mut sim = Sim::new(Scale::Boost, 1.0);
        let at = sim.cap_center();
        sim.frame(vec![Event::PointerMoved(at)]);
        sim.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 100.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        }]);
        for _ in 0..30 {
            sim.frame(Vec::new());
        }
        assert!(
            sim.value > 1.0,
            "a roda para cima aumenta o valor: {}",
            sim.value
        );
    }
}
