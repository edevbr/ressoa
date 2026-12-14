//! ChatMix: o crossfader entre Jogo e Chat, numa pílula no vão entre as linhas Jogo e Chat da coluna Mistura.

use crate::app::App;
use crate::fader;
use crate::theme::{self, BASE, CHAT, GAME, INK, INK_OFF, RULE, R_CAP, SLOT};
use egui::{
    pos2, vec2, Align2, CornerRadius, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, WidgetInfo,
};
use egui_phosphor::regular as ph;

const PAD: f32 = 8.0;
const ICON_W: f32 = 11.0;
const GAP: f32 = 5.0;
/// Largura reservada para a palavra "ChatMix".
const TITLE_W: f32 = 40.0;
/// Largura reservada para "Jogo 100%" e "Chat 100%".
const LABEL_W: f32 = 42.0;
const CAP: egui::Vec2 = egui::Vec2::new(9.0, 15.0);
const TRACK_H: f32 = 4.0;
/// Distância ao centro (em balanço, de -1 a 1) dentro da qual o arraste gruda no meio.
const MAGNET: f32 = 0.03;
const KEY_STEP: f64 = 0.01;

/// Trilho e curso da tampa dentro da pílula.
#[derive(Clone, Copy, Debug)]
pub struct Rail {
    pub track: Rect,
    left: f32,
    right: f32,
}

impl Rail {
    pub fn new(pill: Rect) -> Rail {
        let y = pill.center().y;
        let x0 = pill.left() + PAD + ICON_W + GAP + TITLE_W + GAP + LABEL_W + GAP;
        let x1 = pill.right() - PAD - LABEL_W - GAP;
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
            vec2(self.track.width() + CAP.x, CAP.y + 6.0),
        )
    }

    fn cap(&self, balance: f64) -> Rect {
        Rect::from_center_size(pos2(self.x_of(balance), self.track.center().y), CAP)
    }
}

fn paint_track(ui: &Ui, rail: &Rail, balance: f64) {
    let painter = ui.painter();
    let track = rail.track;
    let round = CornerRadius::same(2);
    painter.rect_filled(track, round, SLOT);
    let mid = track.center().x;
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
        track.top() - 3.0..=track.top() - 1.0,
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
        cap.left() + 2.0..=cap.right() - 2.0,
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

fn paint_labels(ui: &Ui, pill: Rect, balance: f64) {
    let (game, chat) = ressoa_dsp::mix::chatmix_gains(balance);
    let y = pill.center().y;
    let font = theme::f_micro();
    let painter = ui.painter();
    painter.text(
        pos2(pill.left() + PAD, y),
        Align2::LEFT_CENTER,
        ph::LINK_SIMPLE,
        egui::FontId::proportional(ICON_W),
        INK,
    );
    painter.text(
        pos2(pill.left() + PAD + ICON_W + GAP, y),
        Align2::LEFT_CENTER,
        "ChatMix",
        theme::f_tag(),
        INK,
    );
    let left = format!("Jogo {}%", fader::percent(game as f32));
    let right = format!("Chat {}%", fader::percent(chat as f32));
    let game_x = pill.left() + PAD + ICON_W + GAP + TITLE_W + GAP;
    painter.text(
        pos2(game_x, y),
        Align2::LEFT_CENTER,
        left,
        font.clone(),
        GAME,
    );
    painter.text(
        pos2(pill.right() - PAD, y),
        Align2::RIGHT_CENTER,
        right,
        font,
        CHAT,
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

pub fn show(app: &mut App, ui: &mut Ui, pill: Rect) {
    let round = CornerRadius::same((pill.height() / 2.0) as u8);
    ui.painter().rect_filled(pill, round, SLOT);
    ui.painter()
        .rect_stroke(pill, round, Stroke::new(1.0, RULE), StrokeKind::Inside);
    let rail = Rail::new(pill);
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
    paint_labels(ui, pill, balance);
    response.widget_info(|| WidgetInfo::slider(true, balance, "ChatMix"));
    response.on_hover_text("Equilibra o volume entre Jogo e Chat. Duplo clique centraliza.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rail() -> Rail {
        Rail::new(Rect::from_min_size(pos2(570.0, 161.0), vec2(222.0, 26.0)))
    }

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
            assert!((r.balance_of(r.x_of(b)) - b).abs() < 0.03, "{b}");
        }
    }

    #[test]
    fn the_track_is_wide_enough_to_drag_and_leaves_room_for_both_labels() {
        let pill = Rect::from_min_size(pos2(570.0, 161.0), vec2(222.0, 26.0));
        let r = Rail::new(pill);
        assert!(r.track.width() >= 40.0, "trilho curto: {}", r.track.width());
        assert!(r.track.left() >= pill.left() + PAD + ICON_W + TITLE_W + LABEL_W);
        assert!(r.track.right() <= pill.right() - PAD - LABEL_W);
    }
}
