//! Mixer: uma coluna por canal (Jogo, Chat, Mídia, Aux, Microfone, Fone) e o ChatMix no rodapé.

use crate::app::{App, Tab};
use crate::audio::Slot;
use crate::fmt;
use crate::theme::{self, ACCENT, DANGER, TEXT, TEXT_DIM, TEXT_OFF};
use crate::widgets::{self, FADER_PAD};
use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align, Button, Color32, FontId, Layout, Margin, Rect, RichText, Sense, Slider,
    Stroke, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;
use ressoa_config::ChannelId;

const FOOTER_HEIGHT: f32 = 64.0;
const FADER_WIDTH: f32 = 56.0;
const METER_WIDTH: f32 = 10.0;
const CARD_MARGIN: i8 = 12;
/// Largura reservada para "Jogo 100%" e "Chat 100%" nas pontas do slider do ChatMix.
const CHATMIX_END_WIDTH: f32 = 124.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Channel(ChannelId),
    Mic,
    Master,
}

const COLUMNS: [Column; 6] = [
    Column::Channel(ChannelId::Game),
    Column::Channel(ChannelId::Chat),
    Column::Channel(ChannelId::Media),
    Column::Channel(ChannelId::Aux),
    Column::Mic,
    Column::Master,
];

impl Column {
    fn slot(self) -> Slot {
        match self {
            Column::Channel(ch) => Slot::of_channel(ch),
            Column::Mic => Slot::Mic,
            Column::Master => Slot::Master,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Column::Channel(ch) => ch.label(),
            Column::Mic => "Microfone",
            Column::Master => "Fone",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Column::Channel(ChannelId::Game) => ph::GAME_CONTROLLER,
            Column::Channel(ChannelId::Chat) => ph::CHATS_CIRCLE,
            Column::Channel(ChannelId::Media) => ph::MUSIC_NOTES,
            Column::Channel(ChannelId::Aux) => ph::PLUGS,
            Column::Mic => ph::MICROPHONE,
            Column::Master => ph::HEADPHONES,
        }
    }

    fn mute_glyph(self, muted: bool) -> &'static str {
        match (self, muted) {
            (Column::Mic, true) => ph::MICROPHONE_SLASH,
            (Column::Mic, false) => ph::MICROPHONE,
            (_, true) => ph::SPEAKER_SLASH,
            (_, false) => ph::SPEAKER_HIGH,
        }
    }

    fn missing_text(self) -> &'static str {
        match self {
            Column::Mic => "Não encontrei o microfone virtual.",
            Column::Master => "Não encontrei um fone ativo.",
            Column::Channel(_) => "Não encontrei o dispositivo virtual deste canal.",
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    app.dragging = None;
    let gap = theme::GRID;
    let avail = ui.available_size();
    let col_w = ((avail.x - gap * 5.0) / 6.0).floor();
    let strip_h = (avail.y - FOOTER_HEIGHT - gap).floor();
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    ui.horizontal_top(|ui| {
        for column in COLUMNS {
            ui.allocate_ui_with_layout(
                vec2(col_w, strip_h),
                Layout::top_down(Align::Center),
                |ui| {
                    strip(app, ui, column, vec2(col_w, strip_h));
                },
            );
        }
    });
    chatmix(app, ui);
}

fn strip(app: &mut App, ui: &mut Ui, column: Column, size: egui::Vec2) {
    let inner = vec2(
        size.x - 2.0 * f32::from(CARD_MARGIN) - 2.0,
        size.y - 2.0 * f32::from(CARD_MARGIN) - 2.0,
    );
    theme::card()
        .inner_margin(Margin::same(CARD_MARGIN))
        .show(ui, |ui| {
            ui.set_min_size(inner);
            ui.set_max_size(inner);
            ui.spacing_mut().item_spacing.y = 8.0;
            let channel_off =
                matches!(column, Column::Channel(ch) if !app.cfg.channels.get(ch).enabled);
            header(ui, column, !channel_off);
            match column {
                Column::Channel(ch) if channel_off => disabled_body(app, ui, ch),
                Column::Channel(ch) => {
                    preset_block(app, ui, ch);
                    fader_block(app, ui, column);
                }
                Column::Mic | Column::Master => {
                    device_caption(app, ui, column);
                    fader_block(app, ui, column);
                }
            }
        });
}

fn header(ui: &mut Ui, column: Column, active: bool) {
    let ink = if active { TEXT } else { TEXT_OFF };
    ui.label(
        theme::strong(format!("{}  {}", column.glyph(), column.name()))
            .size(15.0)
            .color(ink),
    );
}

/// Texto de até duas linhas, com reticências.
fn two_lines(ui: &mut Ui, text: &str, color: Color32, width: f32) {
    let mut job = LayoutJob::simple(text.to_owned(), FontId::proportional(13.0), color, width);
    job.wrap.max_rows = 2;
    job.halign = Align::Center;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    ui.painter()
        .galley(pos2(rect.center().x, rect.top()), galley, color);
}

fn preset_block(app: &mut App, ui: &mut Ui, ch: ChannelId) {
    let name = app.cfg.channels.get(ch).preset.clone();
    let (text, color) = if name.is_empty() {
        ("Personalizado", TEXT_DIM)
    } else {
        (name.as_str(), TEXT)
    };
    let width = ui.available_width();
    two_lines(ui, text, color, width);
    let half = ((width - ui.spacing().item_spacing.x) / 2.0).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding.x = 6.0;
        if ui
            .add(Button::new("Trocar").min_size(vec2(half, 32.0)))
            .on_hover_text("Escolher outro preset para este canal")
            .clicked()
        {
            app.presets.channel = ch;
            app.go(Tab::Presets);
        }
        if ui
            .add(Button::new("Editar").min_size(vec2(half, 32.0)))
            .on_hover_text("Abrir o equalizador deste canal")
            .clicked()
        {
            app.eq.channel = ch;
            app.go(Tab::Equalizer);
        }
    });
}

fn device_caption(app: &App, ui: &mut Ui, column: Column) {
    let width = ui.available_width();
    let text = match column {
        Column::Mic if !app.cfg.input.enabled => "Passagem do microfone desligada".to_owned(),
        Column::Mic => pick_name(&app.audio.state.devices.inputs, &app.cfg.input.priority),
        _ => app.audio.state.slots[Slot::Master.index()].name.clone(),
    };
    two_lines(ui, &text, TEXT_DIM, width);
    ui.add_space(40.0);
}

fn pick_name(list: &[ressoa_win::Endpoint], priority: &[String]) -> String {
    crate::audio::pick(list, priority)
        .map_or_else(|| "Nenhum microfone ativo".to_owned(), |e| e.name.clone())
}

fn disabled_body(app: &mut App, ui: &mut Ui, ch: ChannelId) {
    ui.add_space(24.0);
    ui.label(theme::dim("Canal desativado"));
    ui.label(theme::caption("Ative para usar este canal no mixer."));
    ui.add_space(8.0);
    let width = ui.available_width();
    if ui
        .add(
            Button::new(RichText::new("Ativar canal").color(theme::ON_ACCENT))
                .fill(ACCENT)
                .min_size(vec2(width, 32.0)),
        )
        .clicked()
    {
        app.cfg.channels.get_mut(ch).enabled = true;
        app.touch();
    }
}

fn fader_block(app: &mut App, ui: &mut Ui, column: Column) {
    let slot = column.slot();
    let state = app.audio.state.slots[slot.index()].clone();
    if !state.available {
        ui.add_space(24.0);
        ui.label(theme::caption(column.missing_text()));
        return;
    }
    let mute_h = 32.0 + ui.spacing().item_spacing.y;
    let readout = if state.muted {
        RichText::new("Mudo").color(DANGER)
    } else {
        RichText::new(fmt::percent(state.volume))
    };
    ui.label(
        readout
            .size(22.0)
            .family(egui::FontFamily::Name(theme::BOLD.into())),
    );
    let height = (ui.available_height() - mute_h).max(96.0);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let fader_rect = Rect::from_center_size(
        pos2(
            area.center().x - (FADER_WIDTH / 2.0 + 8.0 + METER_WIDTH - 3.0) / 2.0,
            area.center().y,
        ),
        vec2(FADER_WIDTH, height),
    );
    let meter_rect = Rect::from_min_size(
        pos2(fader_rect.right() + 8.0, area.top() + FADER_PAD),
        vec2(METER_WIDTH, height - 2.0 * FADER_PAD),
    );
    let label = format!("Volume de {}", column.name());
    let mut volume = state.volume;
    let response = ui
        .scope_builder(UiBuilder::new().max_rect(fader_rect), |ui| {
            widgets::fader(ui, &mut volume, fader_rect.size(), true, &label)
        })
        .inner;
    if response.changed() {
        app.audio.set_volume(slot, volume);
    }
    if response.is_pointer_button_down_on() || response.dragged() {
        app.dragging = Some(slot);
    }
    response.on_hover_text(format!(
        "{}. Duplo clique volta a 100%.",
        fmt::percent(volume)
    ));
    let ball = app.balls[slot.index()];
    widgets::led_meter(
        ui.painter(),
        meter_rect,
        ball.level,
        ball.hold,
        !state.muted,
    );
    mute_button(app, ui, column, state.muted);
}

fn mute_button(app: &mut App, ui: &mut Ui, column: Column, muted: bool) {
    let (fill, ink) = if muted {
        (DANGER, Color32::WHITE)
    } else {
        (theme::RAISED, TEXT)
    };
    let label = RichText::new(format!("{}  Mudo", column.mute_glyph(muted))).color(ink);
    let width = ui.available_width();
    let tip = if muted { "Tirar do mudo" } else { "Silenciar" };
    if ui
        .add(Button::new(label).fill(fill).min_size(vec2(width, 32.0)))
        .on_hover_text(tip)
        .clicked()
    {
        app.audio.set_mute(column.slot(), !muted);
    }
}

/// Rótulo de largura fixa nas pontas do slider, para ele não andar quando o número muda.
fn end_label(ui: &mut Ui, text: String, layout: Layout) {
    ui.allocate_ui_with_layout(vec2(CHATMIX_END_WIDTH, 32.0), layout, |ui| {
        ui.set_min_width(CHATMIX_END_WIDTH);
        ui.label(RichText::new(text).color(TEXT_DIM));
    });
}

fn chatmix(app: &mut App, ui: &mut Ui) {
    let (game, chat) = ressoa_dsp::mix::chatmix_gains(app.cfg.chatmix.balance);
    theme::card()
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_size(vec2(ui.available_width(), FOOTER_HEIGHT - 26.0));
            ui.horizontal_centered(|ui| {
                ui.label(theme::strong("ChatMix"));
                let left = format!(
                    "{}  Jogo {}",
                    ph::GAME_CONTROLLER,
                    fmt::percent(game as f32)
                );
                end_label(ui, left, Layout::left_to_right(Align::Center));
                let slider_w =
                    ui.available_width() - CHATMIX_END_WIDTH - 2.0 * ui.spacing().item_spacing.x;
                ui.spacing_mut().slider_width = slider_w.max(160.0);
                ui.visuals_mut().slider_trailing_fill = false;
                let mut balance = app.cfg.chatmix.balance;
                let response = ui.add(
                    Slider::new(&mut balance, -1.0..=1.0)
                        .show_value(false)
                        .step_by(0.01),
                );
                let center = response.rect.center();
                ui.painter().vline(
                    center.x,
                    center.y - 10.0..=center.y - 6.0,
                    Stroke::new(1.0, theme::LINE),
                );
                let right = format!("Chat {}  {}", fmt::percent(chat as f32), ph::CHATS_CIRCLE);
                end_label(ui, right, Layout::right_to_left(Align::Center));
                if response.double_clicked() {
                    balance = 0.0;
                }
                if (balance - app.cfg.chatmix.balance).abs() > f64::EPSILON {
                    app.cfg.chatmix.balance = balance;
                    app.touch();
                }
                response.on_hover_text(
                    "Equilibra o volume entre Jogo e Chat. Duplo clique centraliza.",
                );
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_follow_the_documented_order() {
        let names: Vec<_> = COLUMNS.iter().map(|c| c.name()).collect();
        assert_eq!(names, ["Jogo", "Chat", "Mídia", "Aux", "Microfone", "Fone"]);
    }
}
