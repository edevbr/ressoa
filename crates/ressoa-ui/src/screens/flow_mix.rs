//! Coluna Mistura: volume horizontal de cada canal (0 a 400%), valor em % e em dB, medidor, mudo, liga e desliga de
//! Mídia e Aux, e a pílula do ChatMix entre Jogo e Chat. Até 100% o volume é o do endpoint do Windows; acima, o reforço.

use super::chatmix;
use super::flow_kit::{self as kit, node, place};
use super::flow_layout::FlowLayout;
use crate::app::App;
use crate::audio::Slot;
use crate::fader::{self, Scale};
use crate::theme::{self, color_of_slot, INK, INK_DIM, INK_OFF, WARN};
use crate::volume::{self, Spec};
use crate::widgets::{self, Tone};
use egui::text::LayoutJob;
use egui::{pos2, vec2, Align, Align2, Color32, Layout, Rect, TextFormat, Ui};
use egui_phosphor::regular as ph;

const SIDE: f32 = 14.0;
const BUTTON: f32 = 24.0;

/// Alturas dos elementos dentro do bloco, contadas do topo.
struct Rows {
    name: f32,
    track: f32,
    scale: Option<f32>,
    meter: (f32, f32),
}

fn rows(r: Rect, dense: bool) -> Rows {
    if dense {
        return Rows {
            name: r.top() + 21.0,
            track: r.top() + 41.0,
            scale: None,
            meter: (r.top() + 51.0, 5.0),
        };
    }
    let slack = (r.height() - 104.0) / 2.0;
    let top = r.top() + slack;
    Rows {
        name: top + 25.0,
        track: top + 49.0,
        scale: Some(top + 67.0),
        meter: (top + 81.0, 9.0),
    }
}

pub fn show(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    for (i, slot) in Slot::ALL.into_iter().take(5).enumerate() {
        channel(app, ui, slot, lay.mix[i], lay.dense);
    }
    chatmix::show(app, ui, lay.chatmix);
}

/// Número grande com "%" menor ao lado, encostado à direita em `right`.
fn paint_value(ui: &Ui, right: f32, cy: f32, value: f32, ink: Color32) {
    let mut job = LayoutJob::default();
    job.append(
        &fader::percent(value).to_string(),
        0.0,
        TextFormat::simple(theme::f_value(), ink),
    );
    job.append("%", 1.0, TextFormat::simple(theme::f_micro(), INK_DIM));
    let galley = ui.painter().layout_job(job);
    let pos = pos2(right - galley.size().x, cy - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, ink);
}

fn icon_button(ui: &mut Ui, rect: Rect, glyph: &str, tip: &str, tone: Tone) -> bool {
    place(ui, rect, Layout::left_to_right(Align::Center), |ui| {
        widgets::icon_button_tone(ui, glyph, tip, BUTTON, tone).clicked()
    })
}

fn channel(app: &mut App, ui: &mut Ui, slot: Slot, r: Rect, dense: bool) {
    let i = slot.index();
    let color = color_of_slot(slot);
    let rows = rows(r, dense);
    node(ui.painter(), r, None);
    let enabled = slot
        .channel()
        .is_none_or(|ch| app.cfg.channels.get(ch).enabled);
    let (available, muted) = {
        let s = &app.audio.state.slots[i];
        (s.available, s.muted)
    };
    paint_name(ui, r, rows.name, (slot, color), enabled);
    let (power, mute) = buttons(app, ui, r, rows.name, (slot, muted));
    if let (true, Some(ch)) = (power, slot.channel()) {
        app.set_channel_enabled(ch, !enabled);
    }
    if mute {
        app.audio.set_mute(slot, !muted);
    }
    if !available {
        missing(ui, r, rows.track);
        return;
    }
    let level = app.level_of(slot);
    readout(ui, r, rows.name, slot, level, (muted, !enabled));
    fader_row(app, ui, r, &rows, (slot, color), (muted, enabled));
}

fn paint_name(ui: &Ui, r: Rect, cy: f32, (slot, color): (Slot, Color32), enabled: bool) {
    let p = ui.painter();
    let x = r.left() + SIDE;
    p.circle_filled(
        pos2(x + 4.5, cy),
        4.5,
        if enabled { color } else { INK_OFF },
    );
    let ink = if enabled { INK } else { INK_DIM };
    let used = kit::text_fit(
        p,
        pos2(x + 16.0, cy),
        slot.label(),
        theme::f_node(),
        ink,
        90.0,
    );
    if !enabled {
        let at = pos2(x + 16.0 + used + 8.0, cy);
        kit::tag_left(p, at, "Desligado", WARN, theme::SLOT);
    }
}

/// Botões de liga e desliga (Mídia e Aux) e de mudo. Devolve quais foram clicados.
fn buttons(app: &App, ui: &mut Ui, r: Rect, cy: f32, (slot, muted): (Slot, bool)) -> (bool, bool) {
    let mut x = r.right() - SIDE - BUTTON;
    let glyph = if slot == Slot::Mic {
        ph::MICROPHONE_SLASH
    } else {
        ph::SPEAKER_SLASH
    };
    let tone = if muted { Tone::Danger } else { Tone::Normal };
    let tip = if muted { "Tirar do mudo" } else { "Mudo" };
    let mute_rect = Rect::from_min_size(pos2(x, cy - BUTTON / 2.0), vec2(BUTTON, BUTTON));
    let mute = icon_button(ui, mute_rect, glyph, tip, tone);
    x -= BUTTON + 6.0;
    let Some(ch) = slot.channel().filter(|c| {
        matches!(
            c,
            ressoa_config::ChannelId::Media | ressoa_config::ChannelId::Aux
        )
    }) else {
        return (false, mute);
    };
    let on = app.cfg.channels.get(ch).enabled;
    let (tip, tone) = if on {
        (format!("Desligar {}", ch.label()), Tone::Normal)
    } else {
        (format!("Ligar {}", ch.label()), Tone::Primary)
    };
    let power_rect = Rect::from_min_size(pos2(x, cy - BUTTON / 2.0), vec2(BUTTON, BUTTON));
    (icon_button(ui, power_rect, ph::POWER, &tip, tone), mute)
}

fn readout(ui: &Ui, r: Rect, cy: f32, slot: Slot, level: f32, (muted, off): (bool, bool)) {
    let channel_buttons = if matches!(
        slot.channel(),
        Some(ressoa_config::ChannelId::Media | ressoa_config::ChannelId::Aux)
    ) {
        BUTTON + 6.0
    } else {
        0.0
    };
    let mut right = r.right() - SIDE - BUTTON - 6.0 - channel_buttons - 2.0;
    if let Some(db) = volume::readout_db(level) {
        ui.painter().text(
            pos2(right - 42.0, cy),
            Align2::LEFT_CENTER,
            db,
            theme::f_note(),
            INK_DIM,
        );
        right -= 48.0;
    }
    let ink = if muted || off { INK_OFF } else { INK };
    paint_value(ui, right, cy, level, ink);
}

fn fader_row(
    app: &mut App,
    ui: &mut Ui,
    r: Rect,
    rows: &Rows,
    (slot, color): (Slot, Color32),
    (muted, enabled): (bool, bool),
) {
    let track = Rect::from_min_max(
        pos2(r.left() + SIDE, rows.track - 3.0),
        pos2(r.right() - SIDE, rows.track + 3.0),
    );
    let label = format!("Volume de {}", slot.label());
    let spec = Spec {
        scale: Scale::Boost,
        value: app.level_of(slot),
        color: if enabled { color } else { INK_OFF },
        muted,
        label: &label,
    };
    let out = volume::show(ui, track, &spec);
    if out.changed {
        app.set_level(slot, out.value);
    }
    if out.held {
        app.dragging = Some(slot);
    }
    if let Some(y) = rows.scale {
        volume::paint_scale(ui.painter(), track, Scale::Boost, y);
    }
    let (top, h) = rows.meter;
    let meter = Rect::from_min_size(pos2(track.left(), top), vec2(track.width(), h));
    let ball = app.balls[slot.index()];
    let live = app.engine_running() && !muted && enabled;
    volume::led_meter(ui.painter(), meter, (ball.level, ball.hold), live, color);
}

fn missing(ui: &Ui, r: Rect, cy: f32) {
    let text = "Dispositivo virtual não encontrado.";
    kit::text_fit(
        ui.painter(),
        pos2(r.left() + SIDE, cy),
        text,
        theme::f_note(),
        WARN,
        r.width() - 2.0 * SIDE,
    );
}
