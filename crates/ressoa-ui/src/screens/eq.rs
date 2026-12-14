//! Equalizador por canal: abas de canal, gráfico da curva, lista das 10 bandas, Graves, Voz, Agudos, Ganho do EQ,
//! restaurar e salvar como preset. A cor do canal pinta a curva, as alças e a aba.

use crate::app::App;
use crate::fmt;
use crate::hslider::{self, HSlider};
use crate::screens::{eq_graph, eq_table};
use crate::theme::{self, color_of_channel, INK_DIM, INK_OFF};
use crate::widgets::{self, Tone};
use egui::{
    vec2, Align, Color32, CornerRadius, DragValue, Label, Layout, Margin, Popup,
    PopupCloseBehavior, RichText, Sides, TextEdit, Ui,
};
use egui_phosphor::regular as ph;
use ressoa_config::{paths, presets, ChannelId, Preset, Sound};

const ROW_HEIGHT: f32 = 30.0;
/// Largura mínima da mesa das bandas (a janela mínima dá 412 a ela).
const RIGHT_MIN: f32 = 412.0;
const HINT_ONE_LINE: f32 = 18.0;
const HINT_TWO_LINES: f32 = 34.0;
/// Largura da coluna do gráfico a partir da qual a dica cabe em uma linha.
const HINT_WIDE: f32 = 660.0;
const SLIDERS_HEIGHT: f32 = 2.0 * ROW_HEIGHT + 8.0;
const FIELD_WIDTH: f32 = 64.0;
const SLIDER_LABEL: f32 = 76.0;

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
    pick: Option<ChannelId>,
    eq_on: Option<bool>,
    restore: bool,
    save: Option<String>,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let out = header(app, ui);
    apply_header(app, out);
    ui.add_space(12.0);
    let gap = 12.0;
    let right_w = (ui.available_width() * 0.42).clamp(RIGHT_MIN, 460.0);
    let left_w = ui.available_width() - right_w - gap;
    let height = ui.available_height();
    ui.spacing_mut().item_spacing.x = gap;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(left_w, height), Layout::top_down(Align::Min), |ui| {
            left_desk(app, ui)
        });
        ui.allocate_ui_with_layout(vec2(right_w, height), Layout::top_down(Align::Min), |ui| {
            band_desk(app, ui)
        });
    });
}

/// Linha de cima, numa mesa: abas de canal, nome do preset e as ações.
fn header(app: &mut App, ui: &mut Ui) -> HeaderOut {
    let mut out = HeaderOut::default();
    let ch = app.eq.channel;
    let mut eq_on = app.cfg.channels.get(ch).sound.eq_enabled;
    let preset = app.cfg.channels.get(ch).preset.clone();
    let preset_exists = app
        .presets
        .library
        .as_ref()
        .is_some_and(|l| l.find(ch, app.eq.save_name.trim()).is_some());
    let save_name = &mut app.eq.save_name;
    widgets::desk_frame(12)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            Sides::new().height(36.0).shrink_left().truncate().show(
                ui,
                |ui| {
                    out.pick = widgets::channel_tabs(ui, ch);
                    ui.add_space(8.0);
                    let (rule, _) = ui.allocate_exact_size(vec2(1.0, 20.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rule, CornerRadius::ZERO, theme::RULE);
                    ui.add_space(8.0);
                    let (text, ink) = if preset.is_empty() {
                        ("Personalizado", INK_OFF)
                    } else {
                        (preset.as_str(), INK_DIM)
                    };
                    ui.add(
                        Label::new(RichText::new(text).font(theme::f_body()).color(ink)).truncate(),
                    );
                },
                |ui| {
                    out.save = save_popup(ui, save_name, preset_exists);
                    out.restore = widgets::button(
                        ui,
                        Tone::Normal,
                        true,
                        Some(ph::ARROW_COUNTER_CLOCKWISE),
                        "Restaurar",
                    )
                    .on_hover_text("Volta ao preset aplicado ou, sem preset, à curva plana")
                    .clicked();
                    if widgets::switch(ui, &mut eq_on, color_of_channel(ch), "Equalizador ligado")
                        .changed()
                    {
                        out.eq_on = Some(eq_on);
                    }
                    ui.label(theme::dim("Equalizador"));
                },
            );
        });
    out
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
    if let Some(next) = out.pick {
        app.eq.channel = next;
        app.eq.selected = 0;
    }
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

/// Mesa da esquerda: gráfico, dica e os quatro ajustes de tom.
fn left_desk(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let color = color_of_channel(ch);
    widgets::desk_frame(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(ui.available_height());
        let hint_h = if ui.available_width() > HINT_WIDE { HINT_ONE_LINE } else { HINT_TWO_LINES };
        let graph_h = (ui.available_height() - hint_h - SLIDERS_HEIGHT - 3.0 * 12.0 - 1.0).max(160.0);
        let selected = &mut app.eq.selected;
        let sound = &mut app.cfg.channels.get_mut(ch).sound;
        let mut changed = eq_graph::show(ui, sound, selected, graph_h, color);
        ui.add_space(4.0);
        ui.label(theme::caption(
            "Arraste uma alça para ajustar frequência e ganho. A roda do mouse sobre ela muda o Q. Duplo clique liga uma banda.",
        ));
        ui.add_space(4.0);
        widgets::hrule(ui, ui.min_rect().left(), ui.max_rect().right(), ui.cursor().top());
        ui.add_space(8.0);
        changed |= tone_sliders(ui, sound, color);
        if changed {
            app.touch_sound(ch);
        }
    });
}

fn tone_sliders(ui: &mut Ui, sound: &mut Sound, color: Color32) -> bool {
    let mut changed = false;
    let spec = |label: &'static str, range: std::ops::RangeInclusive<f64>, origin: f64| {
        (label, range, origin)
    };
    let tone = (-12.0..=12.0, 0.0);
    let gain = (0.0..=12.0, 0.0);
    ui.columns(2, |cols| {
        let rows = [
            (
                0,
                spec("Graves", tone.0.clone(), tone.1),
                &mut sound.bass_db,
                "Realça ou reduz os graves, centrados em 80 Hz",
            ),
            (
                1,
                spec("Voz", tone.0.clone(), tone.1),
                &mut sound.voice_db,
                "Realça ou reduz a faixa da voz, centrada em 2 kHz",
            ),
            (
                0,
                spec("Agudos", tone.0, tone.1),
                &mut sound.treble_db,
                "Realça ou reduz os agudos, centrados em 8 kHz",
            ),
            (
                1,
                spec("Ganho do EQ", gain.0, gain.1),
                &mut sound.gain_db,
                "Aumenta o volume antes do processamento do equalizador",
            ),
        ];
        for (col, (label, range, origin), value, tip) in rows {
            changed |= slider_row(&mut cols[col], (label, tip), value, range, origin, color);
        }
    });
    changed
}

fn slider_row(
    ui: &mut Ui,
    text: (&str, &str),
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    origin: f64,
    color: Color32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_sized(
            [SLIDER_LABEL, ROW_HEIGHT],
            Label::new(theme::body(text.0)).truncate(),
        )
        .on_hover_text(text.1);
        let width = (ui.available_width() - FIELD_WIDTH - 8.0).max(60.0);
        let spec = HSlider {
            range: range.clone(),
            step: 0.1,
            default: 0.0,
            origin,
            color,
            label: text.0,
        };
        changed |= hslider::show(ui, value, &spec, width).changed();
        hslider::field_style(ui);
        let field = DragValue::new(value)
            .range(range)
            .speed(0.1)
            .custom_formatter(|v, _| fmt::db(v))
            .custom_parser(fmt::parse_db);
        changed |= ui.add_sized([FIELD_WIDTH, 28.0], field).changed();
    });
    changed
}

/// Mesa da direita: a tabela das 10 bandas.
fn band_desk(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let color = color_of_channel(ch);
    let mut selected = app.eq.selected;
    let mut changed = false;
    let sound = &mut app.cfg.channels.get_mut(ch).sound;
    widgets::desk_frame(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(ui.available_height());
        ui.label(theme::title("Bandas"));
        changed = eq_table::show(ui, sound, &mut selected, color);
    });
    app.eq.selected = selected;
    if changed {
        app.touch_sound(ch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_table_fits_the_narrowest_desk() {
        // A janela mínima dá RIGHT_MIN à mesa; sobram 24 de margem interna e 2 de contorno.
        const { assert!(eq_table::MIN_ROW <= RIGHT_MIN - 24.0 - 2.0) };
    }
}
