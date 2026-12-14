//! Dispositivos: ordem de prioridade das saídas e entradas físicas, proteção para compartilhamento de tela e latência.

use crate::app::App;
use crate::audio::pick;
use crate::theme::{self, OK, TEXT, TEXT_DIM, TEXT_OFF};
use crate::{fmt, widgets};
use egui::{vec2, Margin, RichText, ScrollArea, Sides, Slider, Ui};
use egui_phosphor::regular as ph;
use ressoa_win::Endpoint;

pub fn show(app: &mut App, ui: &mut Ui) {
    let gap = 16.0;
    let right_w = (ui.available_width() * 0.4).clamp(340.0, 440.0);
    let left_w = ui.available_width() - right_w - gap;
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    output_card(app, ui);
                    input_card(app, ui);
                });
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    settings_card(app, ui);
                });
            });
        });
}

fn output_card(app: &mut App, ui: &mut Ui) {
    let devices = app.audio.state.devices.outputs.clone();
    let mut priority = std::mem::take(&mut app.cfg.output.priority);
    let changed = priority_card(
        ui,
        &CardSpec {
            glyph: ph::HEADPHONES,
            title: "Saída",
            subtitle: "O motor toca no primeiro fone ativo da lista.",
        },
        &devices,
        &mut priority,
    );
    app.cfg.output.priority = priority;
    if changed {
        app.touch();
        app.audio
            .set_priority(&app.cfg.output.priority, &app.cfg.input.priority);
    }
}

fn input_card(app: &mut App, ui: &mut Ui) {
    let devices = app.audio.state.devices.inputs.clone();
    let mut priority = std::mem::take(&mut app.cfg.input.priority);
    let changed = priority_card(
        ui,
        &CardSpec {
            glyph: ph::MICROPHONE,
            title: "Entrada do microfone",
            subtitle: "O motor repassa o primeiro microfone ativo da lista.",
        },
        &devices,
        &mut priority,
    );
    app.cfg.input.priority = priority;
    if changed {
        app.touch();
        app.audio
            .set_priority(&app.cfg.output.priority, &app.cfg.input.priority);
    }
}

struct CardSpec {
    glyph: &'static str,
    title: &'static str,
    subtitle: &'static str,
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

fn priority_card(
    ui: &mut Ui,
    spec: &CardSpec,
    active: &[Endpoint],
    priority: &mut Vec<String>,
) -> bool {
    let mut changed = false;
    theme::card().inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title(format!("{}  {}", spec.glyph, spec.title)));
        ui.label(theme::dim(spec.subtitle));
        ui.add_space(4.0);
        let in_use = pick(active, priority).map(|e| e.id.clone());
        changed |= ordered_rows(ui, active, priority, in_use.as_deref());
        changed |= available_rows(ui, active, priority);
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
        if let Some(a) = ordered_row(
            ui,
            position,
            priority.len(),
            name,
            endpoint.is_some(),
            in_use == Some(id.as_str()),
        ) {
            action = Some((position, a));
        }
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

fn ordered_row(
    ui: &mut Ui,
    position: usize,
    count: usize,
    name: &str,
    connected: bool,
    in_use: bool,
) -> Option<RowAction> {
    let mut action = None;
    Sides::new().height(32.0).shrink_left().truncate().show(
        ui,
        |ui| {
            ui.label(RichText::new((position + 1).to_string()).color(TEXT_DIM));
            let ink = if connected { TEXT } else { TEXT_OFF };
            ui.label(RichText::new(name).color(ink));
            if in_use {
                widgets::pill(ui, "Em uso", OK, theme::RAISED);
            }
        },
        |ui| {
            if widgets::icon_button(ui, ph::X, "Tirar da lista").clicked() {
                action = Some(RowAction::Remove);
            }
            if ui
                .add_enabled(
                    position + 1 < count,
                    egui::Button::new(theme::icon(ph::CARET_DOWN, 16.0)).min_size(vec2(32.0, 32.0)),
                )
                .on_hover_text("Descer na ordem")
                .clicked()
            {
                action = Some(RowAction::Down);
            }
            if ui
                .add_enabled(
                    position > 0,
                    egui::Button::new(theme::icon(ph::CARET_UP, 16.0)).min_size(vec2(32.0, 32.0)),
                )
                .on_hover_text("Subir na ordem")
                .clicked()
            {
                action = Some(RowAction::Up);
            }
        },
    );
    action
}

fn available_rows(ui: &mut Ui, active: &[Endpoint], priority: &mut Vec<String>) -> bool {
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
        Sides::new().height(32.0).shrink_left().truncate().show(
            ui,
            |ui| {
                ui.label(&endpoint.name);
            },
            |ui| {
                if widgets::button(ui, true, format!("{}  Adicionar", ph::PLUS))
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

fn settings_card(app: &mut App, ui: &mut Ui) {
    theme::card().inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(theme::title(format!("{}  Opções", ph::SLIDERS_HORIZONTAL)));
        let mut protect = app.cfg.output.exclusive && app.cfg.input.exclusive;
        let text = "Usa o fone em modo exclusivo para que o Discord e outros apps não transmitam as vozes da chamada quando você compartilha a tela.";
        if switch_row(ui, "Proteção para compartilhamento de tela", text, &mut protect) {
            app.cfg.output.exclusive = protect;
            app.cfg.input.exclusive = protect;
            app.touch();
        }
        ui.separator();
        let mut passthrough = app.cfg.input.enabled;
        let text = "Envia o seu microfone físico para o microfone virtual do Ressoa, que os apps usam como entrada.";
        if switch_row(ui, "Microfone de passagem", text, &mut passthrough) {
            app.cfg.input.enabled = passthrough;
            app.touch();
        }
        ui.separator();
        latency_row(app, ui);
    });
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
        |ui| changed = widgets::switch(ui, on, title).changed(),
    );
    changed
}

fn latency_row(app: &mut App, ui: &mut Ui) {
    ui.label(theme::strong("Latência alvo"));
    ui.label(theme::dim(
        "Menor latência responde mais rápido. Aumente se ouvir estalos.",
    ));
    let mut value = app.cfg.output.latency_ms;
    ui.spacing_mut().slider_width = (ui.available_width() - 96.0).max(120.0);
    let slider = Slider::new(&mut value, 3.0..=40.0)
        .step_by(1.0)
        .custom_formatter(|v, _| format!("{} ms", v as i32))
        .custom_parser(fmt::parse_q);
    if ui.add(slider).changed() {
        app.cfg.output.latency_ms = value;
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
