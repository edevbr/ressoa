//! Equalizador por canal: gráfico, lista das 10 bandas, Graves, Voz, Agudos, Ganho geral, restaurar e salvar preset.

use crate::app::App;
use crate::screens::eq_graph;
use crate::theme::{self, ACCENT, TEXT_DIM};
use crate::{eqmath, fmt, widgets};
use egui::{
    vec2, Align, Checkbox, ComboBox, DragValue, Frame, Label, Layout, Margin, Popup,
    PopupCloseBehavior, RichText, ScrollArea, Sides, Slider, TextEdit, Ui,
};
use egui_phosphor::regular as ph;
use ressoa_config::{paths, presets, ChannelId, EqBand, Preset, Sound};

const BOOST_CARD_HEIGHT: f32 = 108.0;
const HINT_ONE_LINE: f32 = 18.0;
const HINT_TWO_LINES: f32 = 34.0;
/// Largura da coluna do gráfico a partir da qual o texto de ajuda cabe em uma linha.
const HINT_WIDE: f32 = 700.0;
const NAME_WIDTH: f32 = 20.0;
const CHECK_WIDTH: f32 = 22.0;
const KIND_WIDTH: f32 = 140.0;
const NUMBER_WIDTH: f32 = 58.0;
const Q_WIDTH: f32 = 40.0;
const ROW_HEIGHT: f32 = 32.0;
const HEADER_INSET: f32 = 8.0;
/// Recuo do texto dentro do seletor de tipo.
const KIND_TEXT_INSET: f32 = 8.0;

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
    ui.add_space(4.0);
    let gap = 16.0;
    let right_w = (ui.available_width() * 0.42).clamp(400.0, 460.0);
    let left_w = ui.available_width() - right_w - gap;
    let height = ui.available_height();
    ui.spacing_mut().item_spacing.x = gap;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(left_w, height), Layout::top_down(Align::Min), |ui| {
            left_column(app, ui)
        });
        ui.allocate_ui_with_layout(vec2(right_w, height), Layout::top_down(Align::Min), |ui| {
            band_panel(app, ui)
        });
    });
}

fn channel_items() -> [(&'static str, &'static str); 4] {
    [
        (ph::GAME_CONTROLLER, ChannelId::Game.label()),
        (ph::CHATS_CIRCLE, ChannelId::Chat.label()),
        (ph::MUSIC_NOTES, ChannelId::Media.label()),
        (ph::PLUGS, ChannelId::Aux.label()),
    ]
}

fn header(app: &mut App, ui: &mut Ui) -> HeaderOut {
    let mut out = HeaderOut::default();
    let ch = app.eq.channel;
    let mut eq_on = app.cfg.channels.get(ch).sound.eq_enabled;
    let channel_enabled = app.cfg.channels.get(ch).enabled;
    let save_name = &mut app.eq.save_name;
    let preset_exists = app
        .presets
        .library
        .as_ref()
        .is_some_and(|l| l.find(ch, save_name.trim()).is_some());
    Sides::new().height(40.0).show(
        ui,
        |ui| {
            out.pick =
                widgets::segmented(ui, &channel_items(), ch as usize).map(|i| ChannelId::ALL[i]);
        },
        |ui| {
            out.save = save_popup(ui, save_name, preset_exists);
            out.restore = widgets::button(
                ui,
                true,
                format!("{}  Restaurar", ph::ARROW_COUNTER_CLOCKWISE),
            )
            .on_hover_text("Volta ao preset aplicado ou, sem preset, à curva plana")
            .clicked();
            if widgets::switch(ui, &mut eq_on, "Equalizador ligado").changed() {
                out.eq_on = Some(eq_on);
            }
            ui.label(theme::dim("Equalizador"));
            if !channel_enabled {
                widgets::pill(ui, "Canal desativado", ACCENT, theme::RAISED);
            }
        },
    );
    out
}

/// Botão que abre o formulário de nome. Retorna o nome confirmado.
fn save_popup(ui: &mut Ui, name: &mut String, exists: bool) -> Option<String> {
    let button = widgets::button(ui, true, format!("{}  Salvar como preset", ph::FLOPPY_DISK));
    let mut confirmed = None;
    Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(280.0);
            ui.label(theme::strong("Nome do preset"));
            let edit = ui.add(
                TextEdit::singleline(name)
                    .hint_text("Ex.: Meu jogo")
                    .char_limit(presets::MAX_NAME_CHARS)
                    .desired_width(260.0),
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
            if widgets::primary_button(ui, valid, label).clicked() || (valid && submit) {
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

fn left_column(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let hint_h = if ui.available_width() > HINT_WIDE {
        HINT_ONE_LINE
    } else {
        HINT_TWO_LINES
    };
    let graph_h =
        (ui.available_height() - BOOST_CARD_HEIGHT - hint_h - 2.0 * theme::GRID).max(180.0);
    let selected = &mut app.eq.selected;
    let sound = &mut app.cfg.channels.get_mut(ch).sound;
    let mut changed = eq_graph::show(ui, sound, selected, graph_h);
    ui.label(theme::caption("Arraste uma alça para ajustar frequência e ganho. A roda do mouse sobre ela muda o Q. Duplo clique liga uma banda."));
    changed |= boosts(ui, sound);
    if changed {
        app.touch_sound(ch);
    }
}

fn boosts(ui: &mut Ui, sound: &mut Sound) -> bool {
    let mut changed = false;
    theme::card()
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_height(BOOST_CARD_HEIGHT - 26.0);
            ui.columns(2, |cols| {
                changed |= boost_slider(
                    &mut cols[0],
                    "Graves",
                    "Realça ou reduz os graves, centrados em 80 Hz",
                    &mut sound.bass_db,
                    -12.0..=12.0,
                );
                changed |= boost_slider(
                    &mut cols[1],
                    "Voz",
                    "Realça ou reduz a faixa da voz, centrada em 2 kHz",
                    &mut sound.voice_db,
                    -12.0..=12.0,
                );
                changed |= boost_slider(
                    &mut cols[0],
                    "Agudos",
                    "Realça ou reduz os agudos, centrados em 8 kHz",
                    &mut sound.treble_db,
                    -12.0..=12.0,
                );
                changed |= boost_slider(
                    &mut cols[1],
                    "Ganho geral",
                    "Aumenta o volume antes do processamento",
                    &mut sound.gain_db,
                    0.0..=12.0,
                );
            });
        });
    changed
}

fn boost_slider(
    ui: &mut Ui,
    label: &str,
    tip: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([84.0, 32.0], Label::new(label).truncate())
            .on_hover_text(tip);
        ui.spacing_mut().slider_width = (ui.available_width() - 84.0).max(48.0);
        let slider = Slider::new(value, range)
            .step_by(0.1)
            .custom_formatter(|v, _| fmt::db(v))
            .custom_parser(fmt::parse_db);
        let response = ui.add(slider);
        if response.double_clicked() && *value != 0.0 {
            *value = 0.0;
            changed = true;
        }
        changed |= response.changed();
    });
    changed
}

fn band_panel(app: &mut App, ui: &mut Ui) {
    let ch = app.eq.channel;
    let mut selected = app.eq.selected;
    let mut changed = false;
    let sound = &mut app.cfg.channels.get_mut(ch).sound;
    let eq_on = sound.eq_enabled;
    theme::card().inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title("Bandas"));
        band_header(ui);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for i in 0..sound.eq.len() {
                    changed |= band_row(ui, &mut sound.eq[i], i, &mut selected, eq_on);
                }
            });
    });
    app.eq.selected = selected;
    if changed {
        app.touch_sound(ch);
    }
}

fn band_header(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // A área de rolagem recua o conteúdo das linhas; o cabeçalho recua o mesmo tanto para ficar alinhado.
        ui.add_space(NAME_WIDTH + CHECK_WIDTH + 12.0 + HEADER_INSET);
        ui.scope(|ui| {
            ui.set_min_width(KIND_WIDTH);
            ui.add_space(KIND_TEXT_INSET);
            ui.label(theme::caption("Tipo"));
        });
        for (text, width) in [
            ("Freq.", NUMBER_WIDTH),
            ("Ganho", NUMBER_WIDTH),
            ("Q", Q_WIDTH),
        ] {
            ui.add_sized([width, 16.0], Label::new(theme::caption(text)));
        }
    });
}

fn band_row(
    ui: &mut Ui,
    band: &mut EqBand,
    index: usize,
    selected: &mut usize,
    eq_on: bool,
) -> bool {
    let is_selected = *selected == index;
    let fill = if is_selected {
        theme::RAISED
    } else {
        egui::Color32::TRANSPARENT
    };
    let mut changed = false;
    let mut touched = false;
    Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding.x = 4.0;
                let ink = if is_selected { ACCENT } else { TEXT_DIM };
                // Coluna do índice com largura fixa e alinhada à direita: "10" não empurra a linha.
                ui.allocate_ui_with_layout(
                    vec2(NAME_WIDTH, ROW_HEIGHT),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.set_min_width(NAME_WIDTH);
                        ui.label(RichText::new((index + 1).to_string()).color(ink));
                    },
                );
                let check = ui.add_sized(
                    [CHECK_WIDTH, ROW_HEIGHT],
                    Checkbox::without_text(&mut band.enabled),
                );
                changed |= check.changed();
                touched |= check.changed();
                ui.add_enabled_ui(band.enabled && eq_on, |ui| {
                    let (c, t) = band_cells(ui, band, index);
                    changed |= c;
                    touched |= t;
                });
            });
        });
    if touched {
        *selected = index;
    }
    changed
}

fn band_cells(ui: &mut Ui, band: &mut EqBand, index: usize) -> (bool, bool) {
    let mut changed = false;
    let mut touched = false;
    let combo = ui
        .scope(|ui| {
            // O seletor ocupa a largura do texto mais comprido mais o ícone: o padding menor mantém a linha dentro do painel.
            ui.set_min_width(KIND_WIDTH);
            ui.spacing_mut().button_padding.x = 6.0;
            ComboBox::from_id_salt(("eq-kind", index))
                .width(KIND_WIDTH - 8.0)
                .selected_text(eqmath::kind_label(band.kind))
                .show_ui(ui, |ui| {
                    for kind in eqmath::KINDS {
                        changed |= ui
                            .selectable_value(&mut band.kind, kind, eqmath::kind_label(kind))
                            .changed();
                    }
                })
        })
        .inner;
    touched |= combo.response.clicked() || changed;
    let speed = band.freq_hz * 0.01;
    let freq = DragValue::new(&mut band.freq_hz)
        .range(eqmath::F_MIN..=eqmath::F_MAX)
        .speed(speed)
        .custom_formatter(|v, _| fmt::freq(v))
        .custom_parser(fmt::parse_freq);
    let r = ui
        .add_sized([NUMBER_WIDTH, ROW_HEIGHT], freq)
        .on_hover_text("De 20 Hz a 20 kHz");
    changed |= r.changed();
    touched |= r.has_focus() || r.dragged();
    let gainless = eqmath::is_gainless(band.kind);
    let gain = DragValue::new(&mut band.gain_db)
        .range(-eqmath::GAIN_MAX..=eqmath::GAIN_MAX)
        .speed(0.1)
        .custom_formatter(|v, _| fmt::db(v))
        .custom_parser(fmt::parse_db);
    let r = ui
        .add_enabled_ui(!gainless, |ui| {
            ui.add_sized([NUMBER_WIDTH, ROW_HEIGHT], gain)
        })
        .inner
        .on_hover_text("De -12 a +12 dB");
    changed |= r.changed();
    touched |= r.has_focus() || r.dragged();
    let q = DragValue::new(&mut band.q)
        .range(eqmath::Q_MIN..=eqmath::Q_MAX)
        .speed(0.01)
        .custom_formatter(|v, _| fmt::dec(v, 2))
        .custom_parser(fmt::parse_q);
    let r = ui
        .add_sized([Q_WIDTH, ROW_HEIGHT], q)
        .on_hover_text("Q de 0,5 a 10: quanto maior, mais estreita a banda");
    changed |= r.changed();
    touched |= r.has_focus() || r.dragged();
    (changed, touched)
}
