//! Coluna Destino: o Fone (volume, medidor, mudo e som espacial), a lista de fones, a proteção do compartilhamento de
//! tela com a caixa da transmissão, a legenda dos cabos e o microfone virtual com os apps que usam a voz.

use super::devices::{self, Part};
use super::flow_kit::{self as kit, node, place};
use super::flow_layout::FlowLayout;
use crate::app::{App, Drawer};
use crate::audio::Slot;
use crate::fader::Scale;
use crate::theme::{self, alpha, ALERT, CABLE_OFF, GAME, INK, INK_DIM, INK_OFF, MIC, SLOT, WARN};
use crate::volume::{self, Spec};
use crate::widgets::{self, Tone};
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Layout, Painter, Rect, Stroke, StrokeKind, Ui,
    UiBuilder,
};
use egui_phosphor::regular as ph;
use ressoa_win::Endpoint;

const SIDE: f32 = 12.0;
/// Altura do bloco "Som espacial" no pé do Fone.
const SPATIAL_H: f32 = 74.0;

pub fn show(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    phones(app, ui, lay);
    match (lay.list, lay.term) {
        (Some(list), _) => list_box(app, ui, list, lay.dense),
        (None, Some(term)) => term_box(app, ui, term),
        (None, None) => {}
    }
    protect(app, ui, lay.protect, lay.narrow);
    capture(app, ui, lay.capture, lay.narrow);
    if let Some(legend) = lay.legend {
        legend_box(ui, legend, lay.narrow);
    }
    vmic(app, ui, lay.vmic, lay.narrow);
    voices(app, ui, lay.voices, (lay.narrow, lay.dense));
}

/// Há um fone da lista (ou, sem lista, algum fone) ligado ao computador.
pub fn listed_phone_connected(active: &[Endpoint], priority: &[String]) -> bool {
    if priority.is_empty() {
        return !active.is_empty();
    }
    priority.iter().any(|id| active.iter().any(|e| &e.id == id))
}

// Fone.

fn phones(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    let r = lay.phones;
    let dense = lay.dense;
    node(ui.painter(), r, None);
    let i = Slot::Master.index();
    let muted = app.audio.state.slots[i].muted;
    let cy = r.top() + 24.0;
    let p = ui.painter();
    p.text(
        pos2(r.left() + SIDE, cy),
        egui::Align2::LEFT_CENTER,
        ph::HEADPHONES,
        egui::FontId::proportional(16.0),
        INK,
    );
    kit::text_fit(
        p,
        pos2(r.left() + SIDE + 23.0, cy),
        "Fone",
        theme::f_node(),
        INK,
        60.0,
    );
    let mute_rect = Rect::from_min_size(pos2(r.right() - SIDE - 24.0, cy - 12.0), vec2(24.0, 24.0));
    let tone = if muted { Tone::Danger } else { Tone::Normal };
    let tip = if muted { "Tirar do mudo" } else { "Mudo" };
    let clicked = place(ui, mute_rect, Layout::left_to_right(Align::Center), |ui| {
        widgets::icon_button_tone(ui, ph::SPEAKER_SLASH, tip, 24.0, tone).clicked()
    });
    if clicked {
        app.audio.set_mute(Slot::Master, !muted);
    }
    let level = app.level_of(Slot::Master);
    big_value(ui, r, level, muted);
    slider_and_meter(app, ui, r, (dense, muted));
    bottom(app, ui, lay);
    spatial(app, ui, r);
}

fn big_value(ui: &Ui, r: Rect, level: f32, muted: bool) {
    let ink = if muted { INK_OFF } else { INK };
    let text = crate::fader::percent(level).to_string();
    let galley = ui.painter().layout_no_wrap(text, theme::f_big(), ink);
    let pos = pos2(r.left() + SIDE, r.top() + 56.0 - galley.size().y / 2.0);
    let end = pos.x + galley.size().x;
    ui.painter().galley(pos, galley, ink);
    ui.painter().text(
        pos2(end + 1.0, r.top() + 63.0),
        egui::Align2::LEFT_CENTER,
        "%",
        theme::f_button(),
        INK_DIM,
    );
}

fn slider_and_meter(app: &mut App, ui: &mut Ui, r: Rect, (dense, muted): (bool, bool)) {
    let y = r.top() + 80.0;
    let track = Rect::from_min_max(
        pos2(r.left() + SIDE, y - 3.0),
        pos2(r.right() - SIDE, y + 3.0),
    );
    let spec = Spec {
        scale: Scale::Unity,
        value: app.level_of(Slot::Master),
        color: INK,
        muted,
        label: "Volume do Fone",
    };
    let out = volume::show(ui, track, &spec);
    if out.changed {
        app.set_level(Slot::Master, out.value);
    }
    if out.held {
        app.dragging = Some(Slot::Master);
    }
    let meter = Rect::from_min_size(
        pos2(track.left(), r.top() + 91.0),
        vec2(track.width(), if dense { 5.0 } else { 9.0 }),
    );
    let ball = app.balls[Slot::Master.index()];
    let live = app.engine_running() && !muted;
    let connected =
        listed_phone_connected(&app.audio.state.devices.outputs, &app.cfg.output.priority);
    if connected || !app.audio.state.ready {
        volume::led_meter(ui.painter(), meter, (ball.level, ball.hold), live, INK);
    }
}

/// Entre o medidor e o "Som espacial": o aviso de que nenhum fone da lista está ligado e, na janela estreita, o botão
/// que abre a lista de fones na gaveta.
fn bottom(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    let r = lay.phones;
    let state = &app.audio.state;
    let connected = listed_phone_connected(&state.devices.outputs, &app.cfg.output.priority);
    let meter_h = if lay.dense { 5.0 } else { 9.0 };
    let top = r.top() + 91.0;
    let floor = r.bottom() - SIDE + 2.0 - SPATIAL_H - 8.0;
    let mut next = top + meter_h + 8.0;
    if !connected && state.ready {
        let tall = !lay.narrow && !lay.dense;
        let warn = if tall {
            Rect::from_min_max(
                pos2(r.left() + SIDE, top - 2.0),
                pos2(r.right() - SIDE, floor),
            )
        } else {
            Rect::from_min_size(
                pos2(r.left() + SIDE, top - 1.0),
                vec2(r.width() - 2.0 * SIDE, 14.0),
            )
        };
        no_phone(ui, warn, tall);
        next = if tall { floor } else { warn.bottom() + 6.0 };
    }
    if lay.narrow {
        let n = app.cfg.output.priority.len();
        let h = if lay.dense { 24.0 } else { 28.0 };
        let rect =
            Rect::from_min_size(pos2(r.left() + SIDE, next), vec2(r.width() - 2.0 * SIDE, h));
        let text = format!("Fones de saída ({n})");
        let clicked = place(ui, rect, Layout::left_to_right(Align::Center), |ui| {
            widgets::button_wide(
                ui,
                Tone::Normal,
                true,
                (Some(ph::HEADPHONES), &text),
                rect.width(),
            )
            .clicked()
        });
        if clicked {
            app.open(Drawer::Phones);
        }
    }
}

fn no_phone(ui: &Ui, rect: Rect, boxed: bool) {
    let p = ui.painter();
    if !boxed {
        p.text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            ph::WARNING,
            egui::FontId::proportional(11.0),
            WARN,
        );
        kit::text_fit(
            p,
            pos2(rect.left() + 15.0, rect.center().y),
            "Sem fone conectado",
            theme::f_micro(),
            WARN,
            rect.width() - 15.0,
        );
        return;
    }
    let round = CornerRadius::same(7);
    p.rect_filled(rect, round, alpha(WARN, 0.13));
    p.rect_stroke(
        rect,
        round,
        Stroke::new(1.0, alpha(WARN, 0.5)),
        StrokeKind::Inside,
    );
    p.text(
        pos2(rect.left() + 9.0, rect.top() + 10.0),
        egui::Align2::LEFT_CENTER,
        ph::WARNING,
        egui::FontId::proportional(13.0),
        WARN,
    );
    kit::text_wrapped(
        p,
        pos2(rect.left() + 27.0, rect.top() + 4.0),
        "Nenhum fone da lista está conectado",
        theme::f_note(),
        WARN,
        (rect.width() - 34.0, 4),
    );
}

/// "Som espacial": 7.1 virtual e Super Stereo, sempre visíveis.
fn spatial(app: &mut App, ui: &mut Ui, r: Rect) {
    let top = r.bottom() - SIDE + 2.0 - SPATIAL_H;
    let p = ui.painter();
    widgets::hrule(ui, r.left() + SIDE, r.right() - SIDE, top);
    p.text(
        pos2(r.left() + SIDE, top + 15.0),
        egui::Align2::LEFT_CENTER,
        "Som espacial",
        theme::f_label(),
        INK,
    );
    let surround = app.cfg.output.spatial.surround;
    let stereo = app.cfg.output.spatial.super_stereo;
    let (mut s1, mut s2) = (surround, stereo);
    let a = toggle_row(
        ui,
        pos2(r.left() + SIDE, top + 38.0),
        &mut s1,
        "7.1 virtual",
    );
    let b = toggle_row(
        ui,
        pos2(r.left() + SIDE, top + 64.0),
        &mut s2,
        "Super Stereo",
    );
    if a {
        app.cfg.output.spatial.surround = s1;
        app.touch();
    }
    if b {
        app.cfg.output.spatial.super_stereo = s2;
        app.touch();
    }
}

/// Interruptor pequeno com o texto ao lado; `at` é o meio da borda esquerda.
fn toggle_row(ui: &mut Ui, at: egui::Pos2, on: &mut bool, label: &str) -> bool {
    let sw = Rect::from_min_size(pos2(at.x, at.y - 7.5), vec2(26.0, 15.0));
    let changed = place(ui, sw, Layout::left_to_right(Align::Center), |ui| {
        widgets::mini_switch(ui, on, GAME, label).changed()
    });
    ui.painter().text(
        pos2(sw.right() + 8.0, at.y),
        egui::Align2::LEFT_CENTER,
        label,
        theme::f_body(),
        INK,
    );
    changed
}

// Lista de fones (janela larga) e o bloco que a substitui (janela estreita).

fn list_box(app: &mut App, ui: &mut Ui, r: Rect, dense: bool) {
    node(ui.painter(), r, None);
    let p = ui.painter();
    let (title_y, head) = if dense {
        (r.top() + 17.0, 29.0)
    } else {
        (r.top() + 22.0, 59.0)
    };
    kit::text_fit(
        p,
        pos2(r.left() + SIDE, title_y),
        "Fones de saída",
        theme::f_node(),
        INK,
        r.width() - 2.0 * SIDE,
    );
    if !dense {
        kit::text_fit(
            p,
            pos2(r.left() + SIDE, title_y + 18.0),
            "O motor toca no primeiro ativo",
            theme::f_small(),
            INK_DIM,
            r.width() - 2.0 * SIDE,
        );
    }
    let body = Rect::from_min_max(
        pos2(r.left() + SIDE, r.top() + head),
        pos2(r.right() - SIDE, r.bottom() - 8.0),
    );
    scoped(ui, body, |ui| {
        devices::outputs(app, ui, Part::Both);
    });
}

/// Ui com rolagem vertical presa a `rect`.
fn scoped(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt("destination-list")
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(&mut child, add);
}

fn term_box(app: &mut App, ui: &mut Ui, r: Rect) {
    node(ui.painter(), r, None);
    if app.drawer == Some(Drawer::Phones) {
        ui.painter().rect_stroke(
            r.expand(2.0),
            CornerRadius::same(kit::NODE_RADIUS + 2),
            Stroke::new(2.0, INK),
            StrokeKind::Outside,
        );
    }
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        ph::HEADPHONES,
        egui::FontId::proportional(22.0),
        INK,
    );
    if kit::hit(ui, r, "term", "Fones de saída").clicked() {
        app.open(Drawer::Phones);
    }
}

// Proteção e transmissão de tela.

/// Texto da proteção e se ele é um aviso: desligada na configuração ou sem o modo exclusivo no motor.
pub fn protect_text(exclusive: bool, protected: bool) -> (&'static str, bool) {
    match (exclusive, protected) {
        (_, true) => (
            "O fone toca em modo exclusivo: as vozes da chamada não vazam para a transmissão de tela.",
            false,
        ),
        (false, false) => (
            "Proteção desligada: o Discord pode transmitir as vozes da chamada junto com a tela",
            true,
        ),
        (true, false) => (
            "O fone não aceitou o modo exclusivo: o Discord pode transmitir as vozes da chamada junto com a tela",
            true,
        ),
    }
}

fn protect(app: &mut App, ui: &mut Ui, r: Rect, narrow: bool) {
    let (text, bad) = protect_text(app.cfg.output.exclusive, app.protected());
    let sw = Rect::from_min_size(pos2(r.right() - 26.0, r.top() + 2.0), vec2(26.0, 15.0));
    let mut on = app.cfg.output.exclusive;
    let changed = place(ui, sw, Layout::left_to_right(Align::Center), |ui| {
        widgets::mini_switch(ui, &mut on, INK, "Compartilhamento protegido").changed()
    });
    if changed {
        app.cfg.output.exclusive = on;
        app.cfg.input.exclusive = on;
        app.touch();
    }
    let p = ui.painter();
    let title_w = r.width() - 26.0 - 8.0;
    let title_h = kit::text_wrapped(
        p,
        pos2(r.left(), r.top()),
        "Compartilhamento protegido",
        theme::f_label(),
        INK,
        (title_w, 2),
    );
    let ink = if bad { ALERT } else { INK_DIM };
    let font = if narrow {
        theme::f_note()
    } else {
        theme::f_small()
    };
    kit::text_wrapped(
        p,
        pos2(r.left(), r.top() + title_h + 5.0),
        text,
        font,
        ink,
        (r.width(), 6),
    );
}

fn capture(app: &App, ui: &mut Ui, r: Rect, narrow: bool) {
    let bad = !app.protected();
    let color = if bad {
        ALERT
    } else {
        CABLE_OFF.gamma_multiply(1.6)
    };
    dashed_rect(ui.painter(), r, color);
    let p = ui.painter();
    if narrow {
        p.text(
            pos2(r.center().x, r.top() + 14.0),
            egui::Align2::CENTER_CENTER,
            ph::MONITOR,
            egui::FontId::proportional(16.0),
            INK,
        );
        kit::text_wrapped(
            p,
            pos2(r.left() + 4.0, r.top() + 26.0),
            "Transmissão de tela",
            theme::f_micro(),
            INK_DIM,
            (r.width() - 8.0, 2),
        );
        return;
    }
    let tile = Rect::from_min_size(pos2(r.left() + SIDE, r.center().y - 11.0), vec2(22.0, 22.0));
    kit::tile(p, tile, ph::MONITOR, INK);
    let x = tile.right() + 10.0;
    let title_h = kit::text_wrapped(
        p,
        pos2(x, r.top() + 10.0),
        "Transmissão de tela",
        theme::f_label(),
        INK,
        (r.right() - SIDE - x, 1),
    );
    kit::text_wrapped(
        p,
        pos2(x, r.top() + 10.0 + title_h + 2.0),
        "O Discord captura o som do sistema",
        theme::f_small(),
        INK_DIM,
        (r.right() - SIDE - x, 2),
    );
}

fn dashed_rect(painter: &Painter, r: Rect, color: Color32) {
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    kit::dashed(painter, &corners, 1.5, color);
}

fn legend_box(ui: &mut Ui, r: Rect, narrow: bool) {
    node(ui.painter(), r, None);
    let p = ui.painter();
    let (swatch, gap) = if narrow { (20.0, 10.0) } else { (28.0, 22.0) };
    let mut x = r.left() + 14.0;
    let cy = r.center().y;
    for (n, (label, color)) in [
        ("Canal ligado", GAME),
        ("Cabo apagado", CABLE_OFF),
        ("Saída exclusiva", INK),
    ]
    .into_iter()
    .enumerate()
    {
        let h = if n == 2 { 9.0 } else { 6.0 };
        let bar = Rect::from_min_size(pos2(x, cy - h / 2.0), vec2(swatch, h));
        if n == 2 {
            p.rect_filled(bar.expand(1.5), CornerRadius::same(5), SLOT);
        }
        p.rect_filled(bar, CornerRadius::same(3), color);
        let used = kit::text_fit(
            p,
            pos2(x + swatch + 8.0, cy),
            label,
            theme::f_note(),
            INK_DIM,
            120.0,
        );
        x += swatch + 8.0 + used + gap;
    }
}

// Microfone virtual e os apps que usam a voz.

fn vmic(app: &mut App, ui: &mut Ui, r: Rect, narrow: bool) {
    node(ui.painter(), r, Some(MIC));
    let state = &app.audio.state.slots[Slot::Mic.index()];
    let top = r.center().y - 31.5;
    let p = ui.painter();
    let tile = Rect::from_min_size(pos2(r.left() + 17.0, top), vec2(22.0, 22.0));
    kit::tile(p, tile, ph::MICROPHONE, MIC);
    let font = if narrow {
        theme::f_label()
    } else {
        theme::f_node()
    };
    let x = tile.right() + 7.0;
    kit::text_fit(
        p,
        pos2(x, top + 11.0),
        "Microfone virtual",
        font,
        INK,
        r.right() - 6.0 - x,
    );
    let (device, ink) = if state.available {
        (kit::virtual_name(&state.name), INK)
    } else {
        ("Dispositivo virtual não encontrado", WARN)
    };
    kit::text_fit(
        p,
        pos2(r.left() + 17.0, top + 32.5),
        device,
        theme::f_note(),
        ink,
        r.right() - 8.0 - r.left() - 17.0,
    );
    let sw = Rect::from_min_size(pos2(r.left() + 17.0, top + 53.5 - 7.5), vec2(26.0, 15.0));
    let mut on = app.cfg.input.enabled;
    let changed = place(ui, sw, Layout::left_to_right(Align::Center), |ui| {
        widgets::mini_switch(ui, &mut on, MIC, "Microfone de passagem").changed()
    });
    ui.painter().text(
        pos2(sw.right() + 8.0, sw.center().y),
        egui::Align2::LEFT_CENTER,
        "Microfone de passagem",
        theme::f_note(),
        INK,
    );
    if changed {
        app.cfg.input.enabled = on;
        app.touch();
    }
}

/// Linha dos apps que usam o microfone virtual.
pub fn voices_text(apps: &[String]) -> String {
    if apps.is_empty() {
        "Nenhum app usando o microfone virtual".to_owned()
    } else {
        apps.join(", ")
    }
}

fn voices(app: &App, ui: &mut Ui, r: Rect, (narrow, dense): (bool, bool)) {
    node(ui.painter(), r, None);
    let p = ui.painter();
    let pad = if narrow { 11.0 } else { 14.0 };
    let width = r.right() - 10.0 - (r.left() + pad);
    let mut x = r.left() + pad;
    let top = if dense {
        r.top() + 10.0
    } else {
        r.top() + 22.0
    };
    if !narrow {
        let tile = Rect::from_min_size(pos2(x, top), vec2(22.0, 22.0));
        kit::tile(p, tile, ph::USERS, INK);
        x = tile.right() + 8.0;
    }
    let title_w = r.right() - 10.0 - x;
    let font = if narrow {
        theme::f_label()
    } else {
        theme::f_node()
    };
    let rows = if narrow { 2 } else { 1 };
    let title_h = kit::text_wrapped(
        p,
        pos2(x, top + if narrow { 0.0 } else { 3.0 }),
        "Apps usando sua voz",
        font,
        INK,
        (title_w, rows),
    );
    let apps_top = top + title_h.max(if narrow { 0.0 } else { 22.0 }) + 4.0;
    let room = ((r.bottom() - 8.0 - apps_top) / 14.0).floor().max(1.0) as usize;
    let apps = &app.audio.state.slots[Slot::Mic.index()].apps;
    let ink = if apps.is_empty() { INK_OFF } else { INK_DIM };
    kit::text_wrapped(
        p,
        pos2(r.left() + pad, apps_top),
        &voices_text(apps),
        theme::f_note(),
        ink,
        (width, room.min(3)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(id: &str) -> Endpoint {
        Endpoint {
            id: id.into(),
            name: id.into(),
            flow: ressoa_win::Flow::Render,
            vad_role: None,
        }
    }

    #[test]
    fn a_listed_phone_must_be_connected() {
        let active = [ep("a"), ep("b")];
        assert!(listed_phone_connected(&active, &["b".into()]));
        assert!(!listed_phone_connected(&active, &["x".into(), "y".into()]));
        assert!(listed_phone_connected(&active, &[]));
        assert!(!listed_phone_connected(&[], &[]));
        assert!(!listed_phone_connected(&[], &["a".into()]));
    }

    #[test]
    fn protection_text_warns_when_the_screen_share_can_carry_the_voices() {
        let (text, bad) = protect_text(false, false);
        assert!(bad && text.starts_with("Proteção desligada: o Discord pode transmitir"));
        assert!(protect_text(true, false).1);
        assert!(!protect_text(true, true).1);
    }

    #[test]
    fn voices_line_names_the_apps_or_says_none() {
        assert_eq!(voices_text(&[]), "Nenhum app usando o microfone virtual");
        assert_eq!(
            voices_text(&["Discord".into(), "OBS".into()]),
            "Discord, OBS"
        );
    }
}
