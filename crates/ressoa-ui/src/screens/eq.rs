//! Equalizador por canal, no corpo da gaveta: gráfico da curva, tabela das 10 bandas e, à direita, Graves, Voz, Agudos e
//! Ganho do EQ. O cabeçalho da gaveta (abas de canal) chama `header_controls` para o interruptor, Restaurar e Salvar.
//! A cor do canal pinta a curva e as alças.

use crate::app::App;
use crate::fmt;
use crate::hslider::{self, HSlider};
use crate::screens::{eq_graph, eq_table};
use crate::theme::{self, color_of_channel, INK_OFF};
use crate::widgets::{self, Tone};
use egui::{
    vec2, Align, Color32, DragValue, Label, Layout, Margin, Popup, PopupCloseBehavior, RichText,
    ScrollArea, TextEdit, Ui,
};
use egui_phosphor::regular as ph;
use ressoa_config::{paths, presets, ChannelId, Preset, Sound};

/// Largura da tabela das bandas.
const BANDS_W: f32 = 428.0;
/// Largura da coluna dos ajustes de tom.
const QUICK_W: f32 = 220.0;
const COL_GAP: f32 = 18.0;
const GRAPH_MIN: f32 = 260.0;
const FIELD_WIDTH: f32 = 64.0;

pub struct EqState {
    pub channel: ChannelId,
    pub selected: usize,
    pub save_name: String,
}

impl Default for EqState {
    fn default() -> Self {
        EqState {
            channel: ChannelId::Game,
            selected: 0,
            save_name: String::new(),
        }
    }
}

#[derive(Default)]
struct HeaderOut {
    eq_on: Option<bool>,
    restore: bool,
    save: Option<String>,
}

/// Controles do cabeçalho da gaveta, para um `Ui` da direita para a esquerda: Salvar como preset, Restaurar, o texto
/// "Equalizador" e o interruptor (o primeiro desenhado fica mais à direita).
pub fn header_controls(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let mut eq_on = app.cfg.channels.get(ch).sound.eq_enabled;
    let preset_exists = app
        .presets
        .library
        .as_ref()
        .is_some_and(|l| l.find(ch, app.eq.save_name.trim()).is_some());
    let save = save_popup(ui, &mut app.eq.save_name, preset_exists);
    let restore = widgets::button(
        ui,
        Tone::Normal,
        true,
        Some(ph::ARROW_COUNTER_CLOCKWISE),
        "Restaurar",
    )
    .on_hover_text("Volta ao preset aplicado ou, sem preset, à curva plana")
    .clicked();
    ui.label(theme::dim("Equalizador"));
    let toggled = widgets::switch(ui, &mut eq_on, color_of_channel(ch), "Equalizador ligado")
        .changed()
        .then_some(eq_on);
    let out = HeaderOut {
        eq_on: toggled,
        restore,
        save,
    };
    apply_header(app, out);
}

/// Botão principal que abre o formulário de nome. Retorna o nome confirmado.
fn save_popup(ui: &mut Ui, name: &mut String, exists: bool) -> Option<String> {
    let button = widgets::button(
        ui,
        Tone::Primary,
        true,
        Some(ph::FLOPPY_DISK),
        "Salvar como preset",
    );
    let mut confirmed = None;
    Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(280.0);
            ui.label(theme::strong("Nome do preset"));
            hslider::field_style(ui);
            let edit = ui.add(
                TextEdit::singleline(name)
                    .hint_text(RichText::new("Ex.: Meu jogo").color(INK_OFF))
                    .char_limit(presets::MAX_NAME_CHARS)
                    .desired_width(260.0)
                    .margin(Margin::symmetric(8, 6)),
            );
            if button.clicked() {
                edit.request_focus();
            }
            let valid = !name.trim().is_empty();
            if exists {
                ui.label(theme::caption(
                    "Já existe um preset com esse nome neste canal. Ele será substituído.",
                ));
            }
            let label = if exists {
                "Substituir preset"
            } else {
                "Salvar preset"
            };
            let submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if widgets::button(ui, Tone::Primary, valid, None, label).clicked() || (valid && submit)
            {
                confirmed = Some(name.trim().to_owned());
                ui.close();
            }
        });
    confirmed
}

fn apply_header(app: &mut App, out: HeaderOut) {
    let ch = app.eq.channel;
    if let Some(on) = out.eq_on {
        app.cfg.channels.get_mut(ch).sound.eq_enabled = on;
        app.touch_sound(ch);
    }
    if out.restore {
        restore(app, ch);
    }
    if let Some(name) = out.save {
        save_preset(app, ch, &name);
    }
}

fn restore(app: &mut App, ch: ChannelId) {
    app.ensure_library();
    let base = app.base_preset_of(ch).to_owned();
    let found = app
        .presets
        .library
        .as_ref()
        .and_then(|l| l.find(ch, &base))
        .cloned();
    match found {
        Some(preset) => {
            app.apply_preset_value(&preset);
            app.toast_ok(format!(
                "Equalizador restaurado para o preset {}",
                preset.name
            ));
        }
        None => {
            let channel = app.cfg.channels.get_mut(ch);
            channel.sound = Sound::flat();
            channel.preset.clear();
            app.touch();
            app.toast_ok("Equalizador restaurado para a curva plana");
        }
    }
}

fn save_preset(app: &mut App, ch: ChannelId, name: &str) {
    let preset = Preset {
        name: name.to_owned(),
        channel: ch,
        image: String::new(),
        game_ids: Vec::new(),
        sound: app.cfg.channels.get(ch).sound.clone(),
    };
    match presets::save_user_preset(&paths::user_presets_file(), preset) {
        Ok(()) => {
            app.presets.reload();
            app.cfg.channels.get_mut(ch).preset = name.to_owned();
            app.base_preset[ch as usize] = name.to_owned();
            app.touch();
            app.toast_ok(format!("Preset salvo no canal {}: {name}", ch.label()));
        }
        Err(message) => app.toast_error(format!("Não consegui salvar o preset: {message}")),
    }
}

/// Corpo da gaveta: gráfico, tabela das bandas e ajustes de tom, lado a lado.
pub fn show_body(app: &mut App, ui: &mut Ui) {
    let height = ui.available_height();
    let graph_w = (ui.available_width() - BANDS_W - QUICK_W - 2.0 * COL_GAP).max(GRAPH_MIN);
    ui.spacing_mut().item_spacing.x = COL_GAP;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(graph_w, height), Layout::top_down(Align::Min), |ui| {
            graph(app, ui, height)
        });
        ui.allocate_ui_with_layout(vec2(BANDS_W, height), Layout::top_down(Align::Min), |ui| {
            bands(app, ui)
        });
        ui.allocate_ui_with_layout(vec2(QUICK_W, height), Layout::top_down(Align::Min), |ui| {
            quick(app, ui)
        });
    });
}

fn graph(app: &mut App, ui: &mut Ui, height: f32) {
    let ch = app.eq.channel;
    let color = color_of_channel(ch);
    let selected = &mut app.eq.selected;
    let sound = &mut app.cfg.channels.get_mut(ch).sound;
    if eq_graph::show(ui, sound, selected, height.max(120.0), color) {
        app.touch_sound(ch);
    }
}

fn bands(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let color = color_of_channel(ch);
    let mut selected = app.eq.selected;
    let sound = &mut app.cfg.channels.get_mut(ch).sound;
    let changed = eq_table::show(ui, sound, &mut selected, color);
    app.eq.selected = selected;
    if changed {
        app.touch_sound(ch);
    }
}

/// Graves, Voz, Agudos e Ganho do EQ: o texto e o valor em cima, o controle embaixo.
fn quick(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let color = color_of_channel(ch);
    let sound = &mut app.cfg.channels.get_mut(ch).sound;
    let mut changed = false;
    ScrollArea::vertical()
        .id_salt("eq-quick")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let tone = -12.0..=12.0;
            let rows = [
                (
                    "Graves",
                    tone.clone(),
                    &mut sound.bass_db,
                    "Realça ou reduz os graves, centrados em 80 Hz",
                ),
                (
                    "Voz",
                    tone.clone(),
                    &mut sound.voice_db,
                    "Realça ou reduz a faixa da voz, centrada em 2 kHz",
                ),
                (
                    "Agudos",
                    tone,
                    &mut sound.treble_db,
                    "Realça ou reduz os agudos, centrados em 8 kHz",
                ),
                (
                    "Ganho do EQ",
                    0.0..=12.0,
                    &mut sound.gain_db,
                    "Aumenta o volume antes do processamento do equalizador",
                ),
            ];
            for (label, range, value, tip) in rows {
                changed |= quick_row(ui, (label, tip), value, range, color);
                ui.add_space(6.0);
            }
        });
    if changed {
        app.touch_sound(ch);
    }
}

fn quick_row(
    ui: &mut Ui,
    text: (&str, &str),
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    color: Color32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add(Label::new(theme::body(text.0)).truncate())
            .on_hover_text(text.1);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            hslider::field_style(ui);
            let field = DragValue::new(value)
                .range(range.clone())
                .speed(0.1)
                .custom_formatter(|v, _| fmt::db(v))
                .custom_parser(fmt::parse_db);
            changed |= ui.add_sized([FIELD_WIDTH, 24.0], field).changed();
        });
    });
    let spec = HSlider {
        range: range.clone(),
        step: 0.1,
        default: 0.0,
        origin: 0.0,
        color,
        label: text.0,
    };
    changed |= hslider::show(ui, value, &spec, ui.available_width()).changed();
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_table_fits_its_column() {
        // A tabela ocupa BANDS_W; sobra a margem interna das células.
        const { assert!(eq_table::MIN_ROW <= BANDS_W - 2.0) };
    }
}
