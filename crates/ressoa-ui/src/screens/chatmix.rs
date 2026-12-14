//! ChatMix: o crossfader entre Jogo e Chat, no rodapé da mesa de reprodução, com a largura exata das duas faixas.

use crate::app::App;
use crate::fader;
use crate::theme::{self, alpha, BASE, CHAT, GAME, INK, INK_DIM, INK_OFF, RULE_SOFT, R_CAP, SLOT};
use egui::{
    pos2, vec2, Align2, CornerRadius, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo,
};

const PAD: f32 = 12.0;
/// Largura reservada para "Jogo 100%" e "Chat 100%" nas pontas.
const END_W: f32 = 76.0;
const CAP: egui::Vec2 = egui::Vec2::new(18.0, 28.0);
const TRACK_H: f32 = 6.0;
/// Distância ao centro (em balanço, de -1 a 1) dentro da qual o arraste gruda no meio.
const MAGNET: f32 = 0.03;
const KEY_STEP: f64 = 0.01;

/// Trilho e curso da tampa dentro do rodapé.
#[derive(Clone, Copy, Debug)]
pub struct Rail {
    pub track: Rect,
    left: f32,
    right: f32,
}

impl Rail {
    pub fn new(footer: Rect) -> Rail {
        let y = footer.bottom() - PAD - CAP.y / 2.0;
        let x0 = footer.left() + PAD + END_W + 8.0;
        let x1 = footer.right() - PAD - END_W - 8.0;
        let track = Rect::from_min_max(pos2(x0, y - TRACK_H / 2.0), pos2(x1, y + TRACK_H / 2.0));
        Rail {
            track,
            left: x0 + CAP.x / 2.0,
            right: x1 - CAP.x / 2.0,
        }
    }

    pub fn x_of(&self, balance: f64) -> f32 {
        let t = ((balance as f32 + 1.0) / 2.0).clamp(0.0, 1.0);
        self.left + t * (self.right - self.left)
    }

    /// Balanço (-1..1) de uma posição horizontal, com trava magnética no centro e passo de 1%.
    pub fn balance_of(&self, x: f32) -> f64 {
        let t = ((x - self.left) / (self.right - self.left)).clamp(0.0, 1.0);
        let b = t * 2.0 - 1.0;
        if b.abs() <= MAGNET {
            0.0
        } else {
            (f64::from(b) * 100.0).round() / 100.0
        }
    }

    fn hit(&self) -> Rect {
        Rect::from_center_size(
            self.track.center(),
            vec2(self.track.width() + CAP.x, CAP.y + 4.0),
        )
    }

    fn cap(&self, balance: f64) -> Rect {
        Rect::from_center_size(pos2(self.x_of(balance), self.track.center().y), CAP)
    }
}

fn paint_track(ui: &Ui, rail: &Rail, balance: f64) {
    let painter = ui.painter();
    let track = rail.track;
    let round = CornerRadius::same(3);
    painter.rect_filled(track, round, SLOT);
    let mid = track.center().x;
    let half_left = Rect::from_min_max(track.min, pos2(mid, track.bottom()));
    let half_right = Rect::from_min_max(pos2(mid, track.top()), track.max);
    painter.rect_filled(
        half_left,
        CornerRadius {
            nw: 3,
            sw: 3,
            ne: 0,
            se: 0,
        },
        alpha(GAME, 0.18),
    );
    painter.rect_filled(
        half_right,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 3,
            se: 3,
        },
        alpha(CHAT, 0.18),
    );
    let x = rail.x_of(balance);
    let (fill, color) = if balance < 0.0 {
        (
            Rect::from_min_max(pos2(x, track.top()), pos2(mid, track.bottom())),
            GAME,
        )
    } else {
        (
            Rect::from_min_max(pos2(mid, track.top()), pos2(x, track.bottom())),
            CHAT,
        )
    };
    painter.rect_filled(fill, CornerRadius::ZERO, color);
    painter.vline(
        mid,
        track.top() - 5.0..=track.top() - 1.0,
        Stroke::new(1.0, INK_OFF),
    );
}

fn paint_cap(ui: &Ui, rail: &Rail, balance: f64, response: &Response) {
    let cap = rail.cap(balance);
    let fill = if response.hovered() || response.is_pointer_button_down_on() {
        INK
    } else {
        theme::mix(INK, BASE, 0.06)
    };
    ui.painter()
        .rect_filled(cap, CornerRadius::same(R_CAP), fill);
    ui.painter().hline(
        cap.left() + 4.0..=cap.right() - 4.0,
        cap.center().y.round(),
        Stroke::new(1.0, SLOT),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            cap.expand(2.0),
            CornerRadius::same(R_CAP + 1),
            Stroke::new(1.0, INK),
            StrokeKind::Outside,
        );
    }
}

fn paint_labels(ui: &Ui, footer: Rect, rail: &Rail, balance: f64) {
    let (game, chat) = ressoa_dsp::mix::chatmix_gains(balance);
    let y = rail.track.center().y;
    let font = theme::f_lane_item();
    let painter = ui.painter();
    let left = format!("Jogo {}%", fader::percent(game as f32));
    let right = format!("Chat {}%", fader::percent(chat as f32));
    painter.text(
        pos2(footer.left() + PAD, y),
        Align2::LEFT_CENTER,
        left,
        font.clone(),
        INK_DIM,
    );
    painter.text(
        pos2(footer.right() - PAD, y),
        Align2::RIGHT_CENTER,
        right,
        font,
        INK_DIM,
    );
    let title_y = footer.top() + 18.0;
    painter.text(
        pos2(rail.track.center().x, title_y),
        Align2::CENTER_CENTER,
        "ChatMix",
        theme::f_small(),
        INK_OFF,
    );
}

fn key_balance(ui: &Ui, balance: f64) -> f64 {
    let mut b = balance;
    ui.input_mut(|i| {
        for (key, step) in [
            (Key::ArrowLeft, -KEY_STEP),
            (Key::ArrowDown, -KEY_STEP),
            (Key::ArrowRight, KEY_STEP),
            (Key::ArrowUp, KEY_STEP),
        ] {
            if i.consume_key(Modifiers::NONE, key) {
                b += step;
            }
        }
        if i.consume_key(Modifiers::NONE, Key::Home) {
            b = 0.0;
        }
    });
    ((b.clamp(-1.0, 1.0)) * 100.0).round() / 100.0
}

/// Balanço depois da interação deste quadro.
fn interact(ui: &Ui, response: &Response, rail: &Rail, balance: f64) -> f64 {
    if response.double_clicked() {
        return 0.0;
    }
    if response.is_pointer_button_down_on() {
        if let Some(pos) = response.interact_pointer_pos() {
            return rail.balance_of(pos.x);
        }
    }
    if response.has_focus() {
        return key_balance(ui, balance);
    }
    balance
}

pub fn show(app: &mut App, ui: &mut Ui, footer: Rect) {
    let rail = Rail::new(footer);
    let line_y = footer.top() + 0.5;
    ui.painter().hline(
        footer.left() + PAD..=footer.right() - PAD,
        line_y,
        Stroke::new(1.0, RULE_SOFT),
    );
    let id = ui.scope_id().with("chatmix");
    let response = ui.interact(rail.hit(), id, Sense::click_and_drag());
    let current = app.cfg.chatmix.balance;
    let balance = interact(ui, &response, &rail, current);
    if (balance - current).abs() > f64::EPSILON {
        app.cfg.chatmix.balance = balance;
        app.touch();
    }
    paint_track(ui, &rail, balance);
    paint_cap(ui, &rail, balance, &response);
    paint_labels(ui, footer, &rail, balance);
    response.widget_info(|| WidgetInfo::slider(true, balance, "ChatMix"));
    response.on_hover_text("Equilibra o volume entre Jogo e Chat. Duplo clique centraliza.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rail() -> Rail {
        Rail::new(Rect::from_min_size(pos2(16.0, 500.0), vec2(500.0, FOOTER)))
    }

    const FOOTER: f32 = 72.0;

    #[test]
    fn center_maps_to_zero_and_edges_to_extremes() {
        let r = rail();
        let mid = (r.left + r.right) / 2.0;
        assert_eq!(r.balance_of(mid), 0.0);
        assert_eq!(r.balance_of(r.left - 50.0), -1.0);
        assert_eq!(r.balance_of(r.right + 50.0), 1.0);
        assert!((r.x_of(0.0) - mid).abs() < 1e-3);
    }

    #[test]
    fn center_magnet_grabs_small_offsets_only() {
        let r = rail();
        let mid = (r.left + r.right) / 2.0;
        let span = r.right - r.left;
        assert_eq!(r.balance_of(mid + 0.01 * span), 0.0);
        assert!(r.balance_of(mid + 0.10 * span) > 0.1);
    }

    #[test]
    fn position_round_trips() {
        let r = rail();
        for b in [-1.0, -0.5, -0.25, 0.25, 0.5, 1.0] {
            assert!((r.balance_of(r.x_of(b)) - b).abs() < 0.011, "{b}");
        }
    }

    #[test]
    fn rail_leaves_room_for_both_end_labels() {
        let footer = Rect::from_min_size(pos2(16.0, 500.0), vec2(400.0, FOOTER));
        let r = Rail::new(footer);
        assert!(r.track.left() >= footer.left() + PAD + END_W);
        assert!(r.track.right() <= footer.right() - PAD - END_W);
        assert!(r.track.bottom() < footer.bottom());
    }
}
