//! Dispositivos: ordem de prioridade das saídas e entradas físicas, proteção para compartilhamento de tela e latência.

use crate::app::App;
use crate::audio::pick;
use crate::fmt;
use crate::hslider::{self, HSlider};
use crate::theme::{self, INK, INK_DIM, INK_OFF, LIVE};
use crate::widgets::{self, Tone};
use egui::{vec2, DragValue, RichText, ScrollArea, Sides, Ui};
use egui_phosphor::regular as ph;
use ressoa_win::Endpoint;

const GAP: f32 = 12.0;
const ROW: f32 = 36.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let right_w = (ui.available_width() * 0.4).clamp(340.0, 440.0);
    let left_w = ui.available_width() - right_w - GAP;
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    output_desk(app, ui);
                    input_desk(app, ui);
                });
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    options_desk(app, ui);
                });
            });
        });
}

struct DeskSpec {
    title: &'static str,
    subtitle: &'static str,
}

fn output_desk(app: &mut App, ui: &mut Ui) {
    let devices = app.audio.state.devices.outputs.clone();
    let mut priority = std::mem::take(&mut app.cfg.output.priority);
    let spec = DeskSpec {
        title: "Saída",
        subtitle: "O motor toca no primeiro fone ativo da lista.",
    };
    let changed = priority_desk(ui, &spec, &devices, &mut priority);
    app.cfg.output.priority = priority;
    if changed {
        app.touch();
        app.audio
            .set_priority(&app.cfg.output.priority, &app.cfg.input.priority);
    }
}

fn input_desk(app: &mut App, ui: &mut Ui) {
    let devices = app.audio.state.devices.inputs.clone();
    let mut priority = std::mem::take(&mut app.cfg.input.priority);
    let spec = DeskSpec {
        title: "Entrada do microfone",
        subtitle: "O motor repassa o primeiro microfone ativo da lista.",
    };
    let changed = priority_desk(ui, &spec, &devices, &mut priority);
    app.cfg.input.priority = priority;
    if changed {
        app.touch();
        app.audio
            .set_priority(&app.cfg.output.priority, &app.cfg.input.priority);
    }
}

/// Move o item `from` uma posição para cima (`-1`) ou para baixo (`1`). Retorna `true` se mudou.
pub fn shift(list: &mut [String], from: usize, direction: i32) -> bool {
    let to = from as i64 + i64::from(direction);
    if to < 0 || to as usize >= list.len() || from >= list.len() {
        return false;
    }
    list.swap(from, to as usize);
    true
}

fn priority_desk(
    ui: &mut Ui,
    spec: &DeskSpec,
    active: &[Endpoint],
    priority: &mut Vec<String>,
) -> bool {
    let mut changed = false;
    widgets::desk_frame(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title(spec.title));
        ui.label(theme::dim(spec.subtitle));
        ui.add_space(4.0);
        let in_use = pick(active, priority).map(|e| e.id.clone());
        changed |= ordered_rows(ui, active, priority, in_use.as_deref());
        changed |= available_rows(ui, active, priority, in_use.as_deref());
        if active.is_empty() {
            ui.label(theme::dim("Nenhum dispositivo físico ativo."));
        }
    });
    changed
}

enum RowAction {
    Up,
    Down,
    Remove,
}

fn ordered_rows(
    ui: &mut Ui,
    active: &[Endpoint],
    priority: &mut Vec<String>,
    in_use: Option<&str>,
) -> bool {
    if priority.is_empty() {
        ui.label(theme::caption(
            "Sem ordem definida: o Ressoa usa o primeiro dispositivo ativo.",
        ));
        return false;
    }
    let mut action = None;
    for (position, id) in priority.iter().enumerate() {
        let endpoint = active.iter().find(|e| &e.id == id);
        let name = endpoint.map_or("Dispositivo desconectado", |e| e.name.as_str());
        let flags = RowFlags {
            connected: endpoint.is_some(),
            in_use: in_use == Some(id.as_str()),
        };
        if let Some(a) = ordered_row(ui, (position, priority.len()), name, flags) {
            action = Some((position, a));
        }
        widgets::hrule(
            ui,
            ui.min_rect().left(),
            ui.max_rect().right(),
            ui.cursor().top() - ui.spacing().item_spacing.y / 2.0,
        );
    }
    match action {
        Some((i, RowAction::Up)) => shift(priority, i, -1),
        Some((i, RowAction::Down)) => shift(priority, i, 1),
        Some((i, RowAction::Remove)) => {
            priority.remove(i);
            true
        }
        None => false,
    }
}

struct RowFlags {
    connected: bool,
    in_use: bool,
}

/// Selo "Em uso": só o contorno fino em LIVE, sem preenchimento.
fn in_use_chip(ui: &mut Ui) {
    widgets::chip(ui, "Em uso", LIVE, egui::Color32::TRANSPARENT, Some(LIVE));
}

fn ordered_row(
    ui: &mut Ui,
    place: (usize, usize),
    name: &str,
    flags: RowFlags,
) -> Option<RowAction> {
    let (position, count) = place;
    let mut action = None;
    Sides::new().height(ROW).shrink_left().truncate().show(
        ui,
        |ui| {
            ui.label(
                RichText::new((position + 1).to_string())
                    .font(theme::f_body())
                    .color(INK_OFF),
            );
            let ink = if flags.connected { INK } else { INK_OFF };
            ui.label(RichText::new(name).font(theme::f_body()).color(ink));
            if flags.in_use {
                in_use_chip(ui);
            }
        },
        |ui| {
            if widgets::icon_button(ui, ph::X, "Tirar da lista", 28.0).clicked() {
                action = Some(RowAction::Remove);
            }
            let down = ui.add_enabled_ui(position + 1 < count, |ui| {
                widgets::icon_button(ui, ph::CARET_DOWN, "Descer na ordem", 28.0)
            });
            if down.inner.clicked() {
                action = Some(RowAction::Down);
            }
            let up = ui.add_enabled_ui(position > 0, |ui| {
                widgets::icon_button(ui, ph::CARET_UP, "Subir na ordem", 28.0)
            });
            if up.inner.clicked() {
                action = Some(RowAction::Up);
            }
        },
    );
    action
}

fn available_rows(
    ui: &mut Ui,
    active: &[Endpoint],
    priority: &mut Vec<String>,
    in_use: Option<&str>,
) -> bool {
    let others: Vec<&Endpoint> = active
        .iter()
        .filter(|e| !priority.contains(&e.id))
        .collect();
    if others.is_empty() {
        return false;
    }
    ui.add_space(4.0);
    ui.label(theme::strong("Dispositivos disponíveis"));
    let mut added = None;
    for endpoint in others {
        Sides::new().height(ROW).shrink_left().truncate().show(
            ui,
            |ui| {
                ui.label(theme::body(&endpoint.name));
                if in_use == Some(endpoint.id.as_str()) {
                    in_use_chip(ui);
                }
            },
            |ui| {
                let button = widgets::button(ui, Tone::Normal, true, Some(ph::PLUS), "Adicionar");
                if button
                    .on_hover_text("Colocar no fim da ordem de prioridade")
                    .clicked()
                {
                    added = Some(endpoint.id.clone());
                }
            },
        );
    }
    added.map(|id| priority.push(id)).is_some()
}

fn options_desk(app: &mut App, ui: &mut Ui) {
    widgets::desk_frame(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title("Opções"));
        let mut protect = app.cfg.output.exclusive && app.cfg.input.exclusive;
        let text = "Usa o fone em modo exclusivo para que o Discord e outros apps não transmitam as vozes da chamada quando você compartilha a tela.";
        if switch_row(ui, "Proteção para compartilhamento de tela", text, &mut protect) {
            app.cfg.output.exclusive = protect;
            app.cfg.input.exclusive = protect;
            app.touch();
        }
        divider(ui);
        let mut passthrough = app.cfg.input.enabled;
        let text = "Envia o seu microfone físico para o microfone virtual do Ressoa, que os apps usam como entrada.";
        if switch_row(ui, "Microfone de passagem", text, &mut passthrough) {
            app.cfg.input.enabled = passthrough;
            app.touch();
        }
        divider(ui);
        latency_row(app, ui);
    });
}

fn divider(ui: &mut Ui) {
    ui.add_space(4.0);
    widgets::hrule(
        ui,
        ui.min_rect().left(),
        ui.max_rect().right(),
        ui.cursor().top(),
    );
    ui.add_space(8.0);
}

fn switch_row(ui: &mut Ui, title: &str, text: &str, on: &mut bool) -> bool {
    let mut changed = false;
    Sides::new().height(64.0).shrink_left().wrap().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.label(theme::strong(title));
                ui.label(theme::dim(text));
            });
        },
        |ui| changed = widgets::switch(ui, on, INK, title).changed(),
    );
    changed
}

fn latency_row(app: &mut App, ui: &mut Ui) {
    ui.label(theme::strong("Latência alvo"));
    ui.label(theme::dim(
        "Menor latência responde mais rápido. Aumente se ouvir estalos.",
    ));
    ui.add_space(4.0);
    let mut value = app.cfg.output.latency_ms;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let width = (ui.available_width() - 72.0 - 8.0).max(120.0);
        let spec = HSlider {
            range: 3.0..=40.0,
            step: 1.0,
            default: 10.0,
            origin: 3.0,
            color: INK_DIM,
            label: "Latência alvo",
        };
        changed |= hslider::show(ui, &mut value, &spec, width).changed();
        hslider::field_style(ui);
        let field = DragValue::new(&mut value)
            .range(3.0..=40.0)
            .speed(0.2)
            .custom_formatter(|v, _| format!("{} ms", v.round() as i32))
            .custom_parser(fmt::parse_q);
        changed |= ui.add_sized([72.0, 28.0], field).changed();
    });
    if changed {
        app.cfg.output.latency_ms = value.round();
        app.touch();
    }
    if let Some(view) = app.engine.as_ref().filter(|v| v.latency_ms > 0.0) {
        ui.label(theme::caption(format!(
            "Atraso interno agora: {} ms",
            fmt::dec(f64::from(view.latency_ms), 1)
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<String> {
        ["a", "b", "c"].iter().map(ToString::to_string).collect()
    }

    #[test]
    fn shift_moves_and_respects_bounds() {
        let mut l = list();
        assert!(shift(&mut l, 1, -1));
        assert_eq!(l, ["b", "a", "c"]);
        assert!(!shift(&mut l, 0, -1));
        assert!(shift(&mut l, 1, 1));
        assert_eq!(l, ["b", "c", "a"]);
        assert!(!shift(&mut l, 2, 1));
        assert!(!shift(&mut l, 9, 1));
    }
}
