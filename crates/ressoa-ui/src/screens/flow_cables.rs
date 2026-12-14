//! Cabos do diagrama: um tubo na cor do canal com conectores nas pontas, o barramento do Fone, o cabo grosso da saída
//! exclusiva com o cadeado e o cabo tracejado da transmissão de tela. Os tubos vão por baixo dos blocos e os conectores
//! por cima (`pipes` e `plugs`). A decisão da cor de cada cabo é `cable_state` e `cable_color`, funções puras.

use super::flow_layout::{FlowLayout, Seg, ROWS};
use crate::theme::{alpha, mix, ALERT, CABLE_OFF, INK, INK_DIM, MIC, SLOT};
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};
use egui_phosphor::regular as ph;

const PIPE: f32 = 6.5;
const THICK: f32 = 15.0;

/// O que cada cabo está levando.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CableState {
    Lit,
    ChannelOff,
    EngineStopped,
}

/// Estado de um cabo: motor parado apaga tudo; canal desligado apaga só o seu.
pub fn cable_state(engine_running: bool, channel_on: bool) -> CableState {
    match (engine_running, channel_on) {
        (false, _) => CableState::EngineStopped,
        (true, false) => CableState::ChannelOff,
        (true, true) => CableState::Lit,
    }
}

/// Cor do tubo: a do canal quando ligado; apagado, cinza (com um resto da cor do canal se só ele foi desligado).
pub fn cable_color(state: CableState, channel: Color32) -> Color32 {
    match state {
        CableState::Lit => channel,
        CableState::ChannelOff => mix(CABLE_OFF, channel, 0.2),
        CableState::EngineStopped => CABLE_OFF,
    }
}

/// O que o desenho precisa saber do aplicativo.
pub struct Wiring {
    pub running: bool,
    pub channel_on: [bool; 4],
    pub pass_on: bool,
    /// A proteção da transmissão de tela está valendo.
    pub protected: bool,
    pub colors: [Color32; ROWS],
}

impl Wiring {
    fn lane(&self, i: usize) -> Color32 {
        let on = self.channel_on.get(i).copied().unwrap_or(true);
        cable_color(cable_state(self.running, on), self.colors[i])
    }

    fn bus(&self) -> Color32 {
        cable_color(cable_state(self.running, true), INK)
    }

    fn mic_out(&self) -> Color32 {
        cable_color(cable_state(self.running, self.pass_on), MIC)
    }
}

fn pipe(painter: &Painter, a: Pos2, b: Pos2, color: Color32, width: f32) {
    painter.line_segment([a, b], Stroke::new(width + 3.0, SLOT));
    painter.line_segment([a, b], Stroke::new(width, color));
    let lift = vec2(0.0, -width * 0.2);
    painter.line_segment(
        [a + lift, b + lift],
        Stroke::new(1.2, alpha(Color32::WHITE, 0.28)),
    );
}

fn hpipe(painter: &Painter, seg: Seg, color: Color32) {
    pipe(
        painter,
        pos2(seg.x0, seg.y),
        pos2(seg.x1, seg.y),
        color,
        PIPE,
    );
}

/// Tubos que ficam por baixo dos blocos.
pub fn pipes(painter: &Painter, lay: &FlowLayout, wiring: &Wiring) {
    let c = &lay.cables;
    for (i, lane) in c.lanes.iter().enumerate() {
        let color = wiring.lane(i);
        hpipe(painter, lane.origin_treat, color);
        hpipe(painter, lane.treat_mix, color);
        if i < 4 {
            hpipe(painter, lane.mix_out, color);
        } else {
            hpipe(painter, lane.mix_out, wiring.mic_out());
        }
    }
    hpipe(painter, c.voices, wiring.mic_out());
    let bus = wiring.bus();
    pipe(
        painter,
        pos2(c.bus_x, c.bus_y.0),
        pos2(c.bus_x, c.bus_y.1),
        bus,
        PIPE,
    );
    pipe(
        painter,
        pos2(c.tap.x0, c.tap.y),
        pos2(c.tap.x1, c.tap.y),
        bus,
        PIPE + 0.5,
    );
    let pipe_seg = c.pipe;
    pipe(
        painter,
        pos2(pipe_seg.x0, pipe_seg.y),
        pos2(pipe_seg.x1, pipe_seg.y),
        bus,
        THICK - 6.0,
    );
    capture(painter, lay, wiring);
}

/// Cabo tracejado da transmissão de tela: para antes do fone com a proteção; sem ela, encosta no cabo do fone.
fn capture(painter: &Painter, lay: &FlowLayout, wiring: &Wiring) {
    let (start, x) = lay.cables.capture;
    let pipe_y = lay.cables.pipe.y;
    let top = if wiring.protected {
        pipe_y + 26.0
    } else {
        pipe_y + THICK / 2.0
    };
    let color = if wiring.protected { INK_DIM } else { ALERT };
    let path = [start, pos2(x, start.y), pos2(x, top)];
    super::flow_kit::dashed(painter, &path, 2.0, color);
    if wiring.protected {
        painter.hline(x - 11.0..=x + 11.0, top, Stroke::new(3.5, ALERT));
    }
}

/// Conector de 8 x 14 px com a cor do cabo.
fn plug(painter: &Painter, at: Pos2, color: Color32) {
    let body = Rect::from_center_size(at, vec2(8.0, 14.0));
    painter.rect_filled(body, 3.0, SLOT);
    painter.rect_stroke(body, 3.0, Stroke::new(1.6, color), egui::StrokeKind::Inside);
    painter.rect_filled(Rect::from_center_size(at, vec2(3.6, 7.0)), 1.0, color);
}

fn chevron(painter: &Painter, at: Pos2) {
    let stroke = Stroke::new(1.8, SLOT);
    let points = vec![
        pos2(at.x - 2.6, at.y - 3.6),
        pos2(at.x + 2.6, at.y),
        pos2(at.x - 2.6, at.y + 3.6),
    ];
    painter.add(Shape::line(points, stroke));
}

fn plugs_of(painter: &Painter, seg: Seg, color: Color32) {
    plug(painter, pos2(seg.x0, seg.y), color);
    plug(painter, pos2(seg.x1, seg.y), color);
}

fn junction(painter: &Painter, at: Pos2, color: Color32) {
    painter.circle(at, 6.5, SLOT, Stroke::new(2.0, color));
    painter.circle_filled(at, 1.9, color);
}

/// Cadeado no meio do cabo grosso: fechado com a proteção, aberto e em alerta sem ela.
fn lock(painter: &Painter, lay: &FlowLayout, wiring: &Wiring) {
    let at = lay.cables.pipe.mid();
    let color = if !wiring.running {
        CABLE_OFF
    } else if wiring.protected {
        INK
    } else {
        ALERT
    };
    painter.circle(at, 13.0, SLOT, Stroke::new(2.0, color));
    let glyph = if wiring.protected {
        ph::LOCK
    } else {
        ph::LOCK_OPEN
    };
    painter.text(
        at,
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(14.0),
        color,
    );
}

/// Nó do Microfone de passagem no cabo do microfone: ligado, os dois pontos se tocam.
fn pass_node(painter: &Painter, at: Pos2, color: Color32, on: bool) {
    painter.circle(at, 11.5, SLOT, Stroke::new(2.0, color));
    let (left, right) = (pos2(at.x - 5.0, at.y), pos2(at.x + 5.0, at.y));
    painter.circle_filled(left, 1.9, color);
    painter.circle_filled(right, 1.9, color);
    if on {
        painter.line_segment([left, right], Stroke::new(2.0, color));
    }
}

/// Conectores, junções e o cadeado: por cima dos blocos.
pub fn plugs(painter: &Painter, lay: &FlowLayout, wiring: &Wiring) {
    let c = &lay.cables;
    for (i, lane) in c.lanes.iter().enumerate() {
        let color = wiring.lane(i);
        plugs_of(painter, lane.origin_treat, color);
        plugs_of(painter, lane.treat_mix, color);
        chevron(painter, lane.origin_treat.mid());
        chevron(painter, lane.treat_mix.mid());
        if i < 4 {
            plug(painter, pos2(lane.mix_out.x0, lane.mix_out.y), color);
            junction(painter, pos2(c.bus_x, lane.mix_out.y), wiring.bus());
        } else {
            plugs_of(painter, lane.mix_out, wiring.mic_out());
            pass_node(
                painter,
                lane.mix_out.mid(),
                wiring.mic_out(),
                wiring.pass_on,
            );
        }
    }
    plugs_of(painter, c.voices, wiring.mic_out());
    plug(painter, pos2(c.tap.x1, c.tap.y), wiring.bus());
    plugs_of(painter, c.pipe, wiring.bus());
    lock(painter, lay, wiring);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::GAME;

    #[test]
    fn a_stopped_engine_wins_over_every_channel_state() {
        assert_eq!(cable_state(false, true), CableState::EngineStopped);
        assert_eq!(cable_state(false, false), CableState::EngineStopped);
        assert_eq!(cable_state(true, false), CableState::ChannelOff);
        assert_eq!(cable_state(true, true), CableState::Lit);
    }

    #[test]
    fn only_a_lit_cable_carries_the_channel_color() {
        assert_eq!(cable_color(CableState::Lit, GAME), GAME);
        assert_eq!(cable_color(CableState::EngineStopped, GAME), CABLE_OFF);
        let off = cable_color(CableState::ChannelOff, GAME);
        assert_ne!(off, GAME);
        assert_ne!(off, CABLE_OFF);
        assert!(off.g() < GAME.g());
    }
}
