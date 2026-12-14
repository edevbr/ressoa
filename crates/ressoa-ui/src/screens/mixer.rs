//! Mixer: uma mesa de som com três seções (reprodução, entrada, saída). Cada canal é uma faixa com a sua cor.

use super::chatmix;
use super::mixer_layout::{self, MixerLayout, Parts};
use crate::app::{App, Tab};
use crate::audio::Slot;
use crate::fader::{self, Scale};
use crate::faderview::{self, FaderSpec};
use crate::theme::{
    self, alpha, color_of_slot, DESK, DESK_HI, DESK_HOVER, INK, INK_DIM, INK_OFF, MASTER_BED,
    RULE_SOFT, R_CONTROL, R_DESK, WARN,
};
use crate::widgets::{self, Tone};
use egui::epaint::TextShape;
use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind,
    TextFormat, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;
use ressoa_config::ChannelId;
use std::f32::consts::FRAC_PI_2;

const SQUARE: f32 = 28.0;

/// Executa `add` com o cursor no canto de `rect`, itens centralizados na vertical.
fn place<R>(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add)
        .inner
}

pub fn show(app: &mut App, ui: &mut Ui) {
    app.dragging = None;
    let on = ChannelId::ALL.map(|ch| app.cfg.channels.get(ch).enabled);
    let stopped = app.engine.is_none();
    let avail = ui.available_rect_before_wrap();
    ui.allocate_rect(avail, Sense::hover());
    let lay = mixer_layout::compute(avail, on, stopped);
    paint_desks(ui, &lay);
    for slot in Slot::ALL {
        strip(app, ui, slot, &lay);
    }
    if stopped {
        banner(app, ui, lay.banner);
    }
    if let Some(footer) = lay.footer {
        chatmix::show(app, ui, footer);
    }
}

fn paint_desks(ui: &Ui, lay: &MixerLayout) {
    let painter = ui.painter();
    for (i, desk) in lay.desks.iter().enumerate() {
        let fill = if i == 2 { MASTER_BED } else { DESK };
        let round = CornerRadius::same(R_DESK);
        painter.rect_filled(*desk, round, fill);
        painter.rect_stroke(
            *desk,
            round,
            Stroke::new(1.0, RULE_SOFT),
            StrokeKind::Inside,
        );
    }
    for i in [1, 2, 3] {
        let strip = lay.strips[i];
        let bottom = if i == 1 && lay.footer.is_some() {
            strip.bottom()
        } else {
            lay.desks[0].bottom()
        };
        painter.vline(
            strip.left(),
            lay.strips_top..=bottom - 1.0,
            Stroke::new(1.0, RULE_SOFT),
        );
    }
}

/// Aviso de motor parado no topo da mesa de reprodução.
fn banner(app: &mut App, ui: &mut Ui, rect: Rect) {
    let round = CornerRadius {
        nw: R_DESK,
        ne: R_DESK,
        sw: 0,
        se: 0,
    };
    ui.painter()
        .rect_filled(rect.shrink(1.0), round, alpha(WARN, 0.15));
    let inner = rect.shrink2(vec2(12.0, 4.0));
    let mut start = false;
    let busy = app.engine_busy();
    place(ui, inner, Layout::left_to_right(Align::Center), |ui| {
        egui::Sides::new()
            .height(inner.height())
            .shrink_left()
            .truncate()
            .show(
                ui,
                |ui| {
                    let text = "O motor está parado. Os canais não chegam ao fone.";
                    ui.add(egui::Label::new(theme::body(text)).truncate());
                },
                |ui| {
                    start = widgets::button(ui, Tone::Primary, !busy, None, "Ligar motor").clicked()
                },
            );
    });
    if start {
        app.start_engine();
    }
}

fn strip(app: &mut App, ui: &mut Ui, slot: Slot, lay: &MixerLayout) {
    let rect = lay.strips[slot.index()];
    if lay.collapsed[slot.index()] {
        collapsed_strip(app, ui, slot, rect);
        return;
    }
    let parts = mixer_layout::parts(rect);
    header(app, ui, slot, &parts);
    if app.audio.state.slots[slot.index()].available {
        controls(app, ui, slot, &parts);
    } else {
        missing(ui, slot, parts.fader);
    }
}

// Cabeçalho: nome, linha do preset ou do dispositivo.

fn header(app: &mut App, ui: &mut Ui, slot: Slot, parts: &Parts) {
    let name_pos = parts.name.left_center();
    ui.painter().text(
        name_pos,
        Align2::LEFT_CENTER,
        slot.label(),
        theme::f_lane_name(),
        INK,
    );
    match slot.channel() {
        Some(ch) => channel_header(app, ui, ch, parts),
        None => device_row(app, ui, slot, parts.item),
    }
}

fn channel_header(app: &mut App, ui: &mut Ui, ch: ChannelId, parts: &Parts) {
    if matches!(ch, ChannelId::Media | ChannelId::Aux) {
        let tip = format!("Desligar {}", ch.label());
        let off = place(ui, parts.name, Layout::right_to_left(Align::Center), |ui| {
            widgets::icon_button(ui, ph::POWER, &tip, 24.0).clicked()
        });
        if off {
            app.set_channel_enabled(ch, false);
        }
    }
    let eq_rect = Rect::from_min_size(
        pos2(parts.item.right() - SQUARE, parts.item.top()),
        vec2(SQUARE, SQUARE),
    );
    let preset_rect = Rect::from_min_max(
        parts.item.min,
        pos2(eq_rect.left() - 4.0, parts.item.bottom()),
    );
    let name = app.cfg.channels.get(ch).preset.clone();
    let (text, dim) = if name.is_empty() {
        ("Personalizado", true)
    } else {
        (name.as_str(), false)
    };
    let tip = if name.is_empty() {
        format!("Escolher um preset para {}", ch.label())
    } else {
        format!("{name}\nClique para escolher outro preset")
    };
    if item_button(ui, preset_rect, (text, dim), &tip, ("preset", ch as usize)).clicked() {
        app.presets.channel = ch;
        app.go(Tab::Presets);
    }
    let tip = format!("Equalizador do {}", ch.label());
    let open_eq = place(ui, eq_rect, Layout::left_to_right(Align::Center), |ui| {
        widgets::icon_button_tone(ui, ph::EQUALIZER, &tip, SQUARE, Tone::Normal).clicked()
    });
    if open_eq {
        app.eq.channel = ch;
        app.go(Tab::Equalizer);
    }
}

fn device_row(app: &mut App, ui: &mut Ui, slot: Slot, rect: Rect) {
    let (text, dim) = device_text(app, slot);
    if item_button(
        ui,
        rect,
        (&text, dim),
        "Abrir Dispositivos",
        ("device", slot.index()),
    )
    .clicked()
    {
        app.go(Tab::Devices);
    }
}

fn device_text(app: &App, slot: Slot) -> (String, bool) {
    if slot == Slot::Mic && !app.cfg.input.enabled {
        return ("Passagem desligada".to_owned(), true);
    }
    let state = &app.audio.state;
    let (list, priority) = match slot {
        Slot::Mic => (&state.devices.inputs, &app.cfg.input.priority),
        _ => (&state.devices.outputs, &app.cfg.output.priority),
    };
    match crate::audio::pick(list, priority) {
        Some(e) => (e.name.clone(), false),
        None => ("Sem dispositivo".to_owned(), true),
    }
}

/// Botão largo da linha de preset ou de dispositivo: nome com reticências e a seta de abrir.
fn item_button(
    ui: &mut Ui,
    rect: Rect,
    label: (&str, bool),
    tip: &str,
    id: (&str, usize),
) -> egui::Response {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let fill = if response.hovered() {
        DESK_HOVER
    } else {
        DESK_HI
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(R_CONTROL), fill);
    let ink = if label.1 { INK_DIM } else { INK };
    let width = rect.width() - 10.0 - 6.0 - 20.0;
    let mut job = LayoutJob::simple_singleline(label.0.to_owned(), theme::f_lane_item(), ink);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    let caret = pos2(rect.right() - 14.0, rect.center().y);
    ui.painter().text(
        caret,
        Align2::CENTER_CENTER,
        ph::CARET_DOWN,
        egui::FontId::proportional(12.0),
        INK_DIM,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(R_CONTROL),
            Stroke::new(1.0, INK),
            StrokeKind::Inside,
        );
    }
    response
        .on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

// Fader, leitura e mudo.

fn controls(app: &mut App, ui: &mut Ui, slot: Slot, parts: &Parts) {
    let i = slot.index();
    let muted = app.audio.state.slots[i].muted;
    let color = color_of_slot(slot);
    let scale = if slot == Slot::Master {
        Scale::Unity
    } else {
        Scale::Boost
    };
    let ball = app.balls[i];
    let label = format!("Volume de {}", slot.label());
    let spec = FaderSpec {
        scale,
        value: app.level_of(slot),
        color,
        muted,
        meter: (ball.level, ball.hold),
        label: &label,
    };
    let out = faderview::show(ui, parts.fader, &spec);
    if out.changed {
        app.set_level(slot, out.value);
    }
    if out.held {
        app.dragging = Some(slot);
    }
    paint_readout(ui, parts.readout, out.value, color, muted);
    mute_button(app, ui, slot, parts.mute, muted);
}

/// Número grande com "%" menor ao lado; acima de 100% o número vem na cor do canal e abaixo dele o ganho em dB.
fn paint_readout(ui: &Ui, rect: Rect, value: f32, color: Color32, muted: bool) {
    let number_ink = match (muted, value > 1.0) {
        (true, _) => INK_OFF,
        (false, true) => color,
        (false, false) => INK,
    };
    let mut job = LayoutJob::default();
    job.append(
        &fader::percent(value).to_string(),
        0.0,
        TextFormat::simple(theme::f_reading(), number_ink),
    );
    job.append(
        "%",
        1.0,
        TextFormat::simple(theme::f_reading_unit(), INK_DIM),
    );
    let galley = ui.painter().layout_job(job);
    let pos = pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.top() + 14.0 - galley.size().y / 2.0,
    );
    ui.painter().galley(pos, galley, number_ink);
    if let Some(db) = faderview::readout_db(value) {
        ui.painter().text(
            pos2(rect.center().x, rect.bottom() - 8.0),
            Align2::CENTER_CENTER,
            db,
            theme::f_small(),
            INK_DIM,
        );
    }
}

fn mute_button(app: &mut App, ui: &mut Ui, slot: Slot, rect: Rect, muted: bool) {
    let glyph = if slot == Slot::Mic {
        ph::MICROPHONE_SLASH
    } else {
        ph::SPEAKER_SLASH
    };
    let tone = if muted { Tone::Danger } else { Tone::Normal };
    let clicked = place(ui, rect, Layout::left_to_right(Align::Center), |ui| {
        widgets::button_wide(ui, tone, true, (Some(glyph), "Mudo"), rect.width()).clicked()
    });
    if clicked {
        app.audio.set_mute(slot, !muted);
    }
}

fn missing(ui: &Ui, slot: Slot, rect: Rect) {
    let text = if slot == Slot::Master {
        "Não encontrei um fone ativo."
    } else {
        "Não encontrei o dispositivo virtual deste canal."
    };
    let mut job = LayoutJob::simple(text.to_owned(), theme::f_small(), INK_OFF, rect.width());
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.center().x, y), galley, INK_OFF);
}

// Faixa de canal desligado: estreita, com o nome girado.

fn collapsed_strip(app: &mut App, ui: &mut Ui, slot: Slot, rect: Rect) {
    let Some(ch) = slot.channel() else { return };
    let response = ui.interact(
        rect,
        ui.scope_id().with(("off", slot.index())),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            CornerRadius::ZERO,
            alpha(Color32::WHITE, 0.03),
        );
    }
    let ink = if response.hovered() { INK_DIM } else { INK_OFF };
    paint_vertical(ui, rect.center(), slot.label(), ink);
    let button = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 12.0 + 16.0),
        vec2(32.0, 32.0),
    );
    let tip = format!("Ligar {}", ch.label());
    let power = place(ui, button, Layout::left_to_right(Align::Center), |ui| {
        widgets::icon_button_tone(ui, ph::POWER, &tip, 32.0, Tone::Normal).clicked()
    });
    let clicked = response
        .on_hover_text(&tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked();
    if clicked || power {
        app.set_channel_enabled(ch, true);
    }
}

/// Texto girado 90 graus (lê de baixo para cima), centralizado em `center`.
fn paint_vertical(ui: &Ui, center: egui::Pos2, text: &str, ink: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::f_lane_name(), ink);
    let size = galley.size();
    let pos = pos2(center.x - size.y / 2.0, center.y + size.x / 2.0);
    ui.painter()
        .add(TextShape::new(pos, galley, ink).with_angle(-FRAC_PI_2));
}
