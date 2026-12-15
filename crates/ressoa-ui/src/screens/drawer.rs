//! Gaveta de detalhe, embaixo do diagrama. Fechada, é a faixa tracejada com os atalhos; aberta, mostra um de cinco
//! modos: Equalizador, Presets, Cadeia de voz (com a lista de microfones), Fones (só na janela estreita) ou Apps por canal.

use super::devices::{self, Part};
use super::flow_kit::{self as kit, place};
use super::flow_layout::FlowLayout;
use super::{apps, eq, presets, voice};
use crate::app::{App, Drawer};
use crate::theme::{self, color_of_channel, DESK, DESK_HI, INK, INK_DIM, INK_OFF, MIC, RULE};
use crate::widgets::{self, Tone};
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Layout, Rect, Stroke, StrokeKind, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;

const HEADER_H: f32 = 38.0;
const TOP_BORDER: f32 = 3.0;
const BODY_PAD: f32 = 20.0;

pub fn show(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    match (lay.drawer, lay.bar) {
        (Some(rect), _) => open(app, ui, rect),
        (None, Some(bar)) => closed(app, ui, bar),
        (None, None) => {}
    }
}

/// Cor de destaque da gaveta: a do canal no Equalizador e nos Presets, a do microfone na voz, o giz nos fones.
fn accent(app: &App, mode: Drawer) -> Color32 {
    match mode {
        Drawer::Equalizer => color_of_channel(app.eq.channel),
        Drawer::Presets => color_of_channel(app.presets.channel),
        Drawer::Voice => MIC,
        Drawer::Phones | Drawer::Apps => INK,
    }
}

// Gaveta fechada.

/// Atalhos da faixa, na ordem em que aparecem da esquerda para a direita. A lista de microfones fica na gaveta da
/// cadeia de voz, que o atalho "Cadeia de voz" já abre.
const SHORTCUTS: [(&str, &str, Drawer); 4] = [
    (
        "Equalizador completo",
        ph::SLIDERS_HORIZONTAL,
        Drawer::Equalizer,
    ),
    ("Presets com capas", ph::IMAGE, Drawer::Presets),
    ("Cadeia de voz", ph::WAVEFORM, Drawer::Voice),
    ("Apps por canal", ph::APP_WINDOW, Drawer::Apps),
];

fn closed(app: &mut App, ui: &mut Ui, bar: Rect) {
    let p = ui.painter();
    let corners = [
        bar.left_top(),
        bar.right_top(),
        bar.right_bottom(),
        bar.left_bottom(),
        bar.left_top(),
    ];
    kit::dashed(p, &corners, 1.5, RULE);
    let grab = Rect::from_center_size(pos2(bar.center().x, bar.top()), vec2(38.0, 4.0));
    p.rect_filled(grab, CornerRadius::same(2), RULE);
    let hint = "Clique num bloco do caminho para abrir o detalhe aqui";
    let used = super::flow_kit::text_fit(
        p,
        pos2(bar.left() + 18.0, bar.center().y),
        hint,
        theme::f_body(),
        INK,
        bar.width() * 0.5,
    );
    let room = bar.width() - 36.0 - used - 16.0;
    let fitting = fitting_shortcuts(ui, room);
    let area = Rect::from_min_max(
        pos2(bar.left() + 18.0, bar.top()),
        pos2(bar.right() - 18.0, bar.bottom()),
    );
    let mut target = None;
    place(ui, area, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for &(label, glyph, mode) in SHORTCUTS.iter().rev().take(fitting) {
            let fill = theme::mix(DESK, INK, 0.08);
            if widgets::chip_button(ui, (glyph, label), INK_DIM, fill, 28.0).clicked() {
                target = Some(mode);
            }
        }
    });
    if let Some(mode) = target {
        app.open(mode);
    }
}

/// Quantos atalhos, a partir do da direita, cabem em `room` pixels.
fn fitting_shortcuts(ui: &Ui, room: f32) -> usize {
    let mut left = room;
    let mut count = 0;
    for &(label, _, _) in SHORTCUTS.iter().rev() {
        let text = ui
            .painter()
            .layout_no_wrap(label.to_owned(), theme::f_chip(), INK);
        let width = 12.0 + 14.0 + 6.0 + text.size().x + 12.0 + 8.0;
        if width > left {
            break;
        }
        left -= width;
        count += 1;
    }
    count
}

// Gaveta aberta.

fn open(app: &mut App, ui: &mut Ui, rect: Rect) {
    let mode = app.drawer.unwrap_or(Drawer::Equalizer);
    let color = accent(app, mode);
    paint_frame(ui, rect, color);
    let header = Rect::from_min_size(
        pos2(rect.left() + BODY_PAD, rect.top() + TOP_BORDER + 5.0),
        vec2(rect.width() - 2.0 * BODY_PAD, HEADER_H),
    );
    header_row(app, ui, header, mode, color);
    let body = Rect::from_min_max(
        pos2(rect.left() + BODY_PAD, header.bottom() + 4.0),
        pos2(rect.right() - BODY_PAD, rect.bottom() - 8.0),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    match mode {
        Drawer::Equalizer => eq::show_body(app, &mut child),
        Drawer::Presets => presets::show_body(app, &mut child),
        Drawer::Voice => voice_body(app, &mut child),
        Drawer::Phones => phones_body(app, &mut child),
        Drawer::Apps => apps::show_body(app, &mut child),
    }
}

fn paint_frame(ui: &Ui, rect: Rect, color: Color32) {
    let p = ui.painter();
    let round = CornerRadius {
        nw: 16,
        ne: 16,
        sw: 0,
        se: 0,
    };
    let shadow = egui::epaint::Shadow {
        offset: [0, -8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    p.add(shadow.as_shape(rect, round));
    p.rect_filled(rect, round, DESK);
    let edge = Rect::from_min_size(rect.min, vec2(rect.width(), TOP_BORDER));
    p.rect_filled(
        edge,
        CornerRadius {
            nw: 16,
            ne: 16,
            sw: 0,
            se: 0,
        },
        color,
    );
    let inner = Rect::from_min_max(pos2(rect.left(), rect.top() + TOP_BORDER), rect.max);
    p.rect_filled(inner, CornerRadius::ZERO, DESK);
    let grab = Rect::from_center_size(pos2(rect.center().x, rect.top() + 8.0), vec2(38.0, 4.0));
    p.rect_filled(grab, CornerRadius::same(2), RULE);
}

fn header_row(app: &mut App, ui: &mut Ui, header: Rect, mode: Drawer, color: Color32) {
    place(ui, header, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if widgets::icon_button_tone(ui, ph::CARET_DOWN, "Recolher a gaveta", 30.0, Tone::Normal)
            .clicked()
        {
            app.close_drawer();
        }
        match mode {
            Drawer::Equalizer => eq::header_controls(app, ui),
            Drawer::Presets => {
                widgets::search_field(ui, &mut app.presets.query, "Buscar preset", 230.0);
            }
            Drawer::Voice => voice_switch(app, ui),
            Drawer::Phones | Drawer::Apps => {}
        }
    });
    place(ui, header, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (dot, _) = ui.allocate_exact_size(vec2(11.0, 11.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 5.5, color);
        title(app, ui, mode);
    });
}

fn voice_switch(app: &mut App, ui: &mut Ui) {
    ui.label(theme::dim("Cadeia de voz"));
    let mut on = app.cfg.input.voice.enabled;
    if widgets::switch(ui, &mut on, MIC, "Cadeia de voz ligada").changed() {
        app.cfg.input.voice.enabled = on;
        app.touch();
    }
}

fn name(mode: Drawer) -> &'static str {
    match mode {
        Drawer::Equalizer => "Equalizador",
        Drawer::Presets => "Presets",
        Drawer::Voice => "Cadeia de voz do Microfone",
        Drawer::Phones => "Fones de saída",
        Drawer::Apps => "Apps por canal",
    }
}

fn title(app: &mut App, ui: &mut Ui, mode: Drawer) {
    ui.label(theme::title(name(mode)));
    match mode {
        Drawer::Equalizer => eq_subtitle(app, ui),
        Drawer::Presets => {
            app.ensure_library();
            let counts = Some(app.presets.counts);
            if let Some(next) = widgets::channel_pills(ui, app.presets.channel, counts) {
                app.presets.channel = next;
            }
        }
        Drawer::Voice => {
            let label = match &app.cfg.input.voice_preset {
                Some(name) => format!("Preset {name}"),
                None => "Ajuste manual".to_owned(),
            };
            ui.label(theme::dim(label));
        }
        Drawer::Phones => {
            ui.label(theme::dim("O motor toca no primeiro ativo"));
        }
        Drawer::Apps => {}
    }
}

/// Abas de canal e o preset em uso no cabeçalho do equalizador.
fn eq_subtitle(app: &mut App, ui: &mut Ui) {
    if let Some(next) = widgets::channel_pills(ui, app.eq.channel, None) {
        app.eq.channel = next;
        app.eq.selected = 0;
    }
    let preset = &app.cfg.channels.get(app.eq.channel).preset;
    let (label, ink) = if preset.is_empty() {
        ("Personalizado", INK_OFF)
    } else {
        (preset.as_str(), INK_DIM)
    };
    ui.add(
        egui::Label::new(egui::RichText::new(label).font(theme::f_body()).color(ink)).truncate(),
    );
}

// Corpos que não são do equalizador nem dos presets.

/// Largura da lista de microfones à direita da cadeia de voz.
const MICS_W: f32 = 328.0;

fn voice_body(app: &mut App, ui: &mut Ui) {
    let height = ui.available_height();
    let width = ui.available_width();
    let left_w = (width - MICS_W - 16.0).max(300.0);
    let mics_w = (width - left_w - 16.0).max(240.0);
    ui.spacing_mut().item_spacing.x = 16.0;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(left_w, height), Layout::top_down(Align::Min), |ui| {
            let changed = egui::ScrollArea::vertical()
                .id_salt("voice-chain")
                .auto_shrink([false, false])
                .show(ui, |ui| voice::show(ui, &mut app.voice, &mut app.cfg.input))
                .inner;
            if changed {
                app.touch();
            }
        });
        ui.allocate_ui_with_layout(vec2(mics_w, height), Layout::top_down(Align::Min), |ui| {
            mics_box(app, ui, height);
        });
    });
}

fn mics_box(app: &mut App, ui: &mut Ui, height: f32) {
    let outer = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
    ui.painter()
        .rect_filled(outer, CornerRadius::same(9), DESK_HI);
    ui.painter().rect_stroke(
        outer,
        CornerRadius::same(9),
        Stroke::new(1.0, RULE),
        StrokeKind::Inside,
    );
    let inner = outer.shrink2(vec2(12.0, 8.0));
    let foot_h = 40.0;
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), 38.0));
    let p = ui.painter();
    super::flow_kit::text_fit(
        p,
        pos2(head.left(), head.top() + 11.0),
        "Microfones de entrada",
        theme::f_node(),
        INK,
        head.width(),
    );
    super::flow_kit::text_fit(
        p,
        pos2(head.left(), head.top() + 29.0),
        "O motor repassa o primeiro ativo",
        theme::f_small(),
        INK_DIM,
        head.width(),
    );
    let list = Rect::from_min_max(
        pos2(inner.left(), head.bottom() + 4.0),
        pos2(inner.right(), inner.bottom() - foot_h),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(list)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt("mics-list")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            devices::inputs(app, ui, Part::Both);
        });
    let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - foot_h + 6.0), inner.max);
    widgets::hrule(ui, foot.left(), foot.right(), foot.top());
    let mut on = app.cfg.input.enabled;
    let sw = Rect::from_min_size(
        pos2(foot.left(), foot.center().y - 7.5 + 4.0),
        vec2(36.0, 20.0),
    );
    let changed = place(ui, sw, Layout::left_to_right(Align::Center), |ui| {
        widgets::switch(ui, &mut on, MIC, "Microfone de passagem").changed()
    });
    ui.painter().text(
        pos2(sw.right() + 8.0, sw.center().y),
        egui::Align2::LEFT_CENTER,
        "Microfone de passagem",
        theme::f_body(),
        INK,
    );
    if changed {
        app.cfg.input.enabled = on;
        app.touch();
    }
    ui.advance_cursor_after_rect(outer);
}

fn phones_body(app: &mut App, ui: &mut Ui) {
    let height = ui.available_height();
    let width = ui.available_width();
    let left_w = (width * 0.6).min(520.0);
    ui.spacing_mut().item_spacing.x = 28.0;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(left_w, height), Layout::top_down(Align::Min), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("phones-ordered")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    devices::outputs(app, ui, Part::Ordered);
                });
        });
        ui.allocate_ui_with_layout(
            vec2(width - left_w - 28.0, height),
            Layout::top_down(Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("phones-available")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        devices::outputs(app, ui, Part::Available);
                    });
            },
        );
    });
}
