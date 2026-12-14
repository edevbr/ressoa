//! Listas de dispositivos físicos em ordem de prioridade: os fones de saída (Destino e gaveta Fones) e os microfones de
//! entrada (gaveta Cadeia de voz). Cada lista tem a parte ordenada (subir, descer, tirar) e a dos disponíveis (adicionar).

use crate::app::App;
use crate::audio::pick;
use crate::theme::{self, INK, INK_DIM, INK_OFF, LIVE, RULE_SOFT};
use crate::widgets::{self, Tone};
use egui::text::LayoutJob;
use egui::{pos2, vec2, Align, Color32, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use ressoa_win::Endpoint;
use std::collections::HashMap;

const ROW_MIN: f32 = 38.0;
const CTL_BUTTON: f32 = 20.0;
const CTL_W: f32 = 3.0 * CTL_BUTTON + 4.0;

/// Qual parte da lista desenhar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Both,
    /// Só os dispositivos da ordem de prioridade.
    Ordered,
    /// Só os que ainda não estão na ordem.
    Available,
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

/// Nome mostrado de um item da ordem: o do dispositivo ativo, o último nome visto nesta sessão ou o texto genérico.
pub fn name_of<'a>(
    id: &str,
    active: &'a [Endpoint],
    known: &'a HashMap<String, String>,
) -> &'a str {
    active
        .iter()
        .find(|e| e.id == id)
        .map(|e| e.name.as_str())
        .or_else(|| known.get(id).map(String::as_str))
        .unwrap_or("Dispositivo desconectado")
}

/// Lista dos fones de saída. Retorna `true` se a ordem mudou (já avisa o motor e grava).
pub fn outputs(app: &mut App, ui: &mut Ui, part: Part) -> bool {
    let changed = lists(
        ui,
        &app.audio.state.devices.outputs,
        &mut app.cfg.output.priority,
        &app.known,
        part,
    );
    if changed {
        app.priority_changed();
    }
    changed
}

/// Lista dos microfones de entrada. Retorna `true` se a ordem mudou (já avisa o motor e grava).
pub fn inputs(app: &mut App, ui: &mut Ui, part: Part) -> bool {
    let changed = lists(
        ui,
        &app.audio.state.devices.inputs,
        &mut app.cfg.input.priority,
        &app.known,
        part,
    );
    if changed {
        app.priority_changed();
    }
    changed
}

fn lists(
    ui: &mut Ui,
    active: &[Endpoint],
    priority: &mut Vec<String>,
    known: &HashMap<String, String>,
    part: Part,
) -> bool {
    let in_use = pick(active, priority).map(|e| e.id.as_str());
    let mut changed = false;
    if part != Part::Available {
        changed |= ordered(ui, (active, known), priority, in_use);
    }
    if part != Part::Ordered {
        changed |= available(ui, active, priority, in_use);
    }
    changed
}

#[derive(Clone, Copy)]
enum RowAction {
    Up,
    Down,
    Remove,
}

struct RowFlags {
    connected: bool,
    in_use: bool,
}

fn ordered(
    ui: &mut Ui,
    (active, known): (&[Endpoint], &HashMap<String, String>),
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
        let flags = RowFlags {
            connected: active.iter().any(|e| &e.id == id),
            in_use: in_use == Some(id.as_str()),
        };
        let name = name_of(id, active, known);
        if position > 0 {
            separator(ui);
        }
        if let Some(a) = ordered_row(ui, (position, priority.len()), name, &flags) {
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

fn separator(ui: &mut Ui) {
    let y = ui.cursor().top() - ui.spacing().item_spacing.y / 2.0;
    ui.painter()
        .hline(ui.max_rect().x_range(), y, Stroke::new(1.0, RULE_SOFT));
}

/// Texto do nome em até duas linhas dentro de `width`.
fn name_galley(ui: &Ui, text: &str, ink: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), theme::f_note(), ink, width.max(1.0));
    job.wrap.max_rows = 2;
    ui.painter().layout_job(job)
}

fn ordered_row(
    ui: &mut Ui,
    (position, count): (usize, usize),
    name: &str,
    flags: &RowFlags,
) -> Option<RowAction> {
    let width = ui.available_width();
    let name_x = 18.0;
    let ink = if flags.connected { INK } else { INK_OFF };
    let galley = name_galley(ui, name, ink, width - name_x - CTL_W - 8.0);
    let badge = flags.in_use || !flags.connected;
    let content = galley.size().y + if badge { 18.0 } else { 0.0 };
    let height = (content + 14.0).max(ROW_MIN);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let top = rect.center().y - content / 2.0;
    ui.painter().text(
        pos2(rect.left() + 5.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        (position + 1).to_string(),
        theme::f_small(),
        INK_OFF,
    );
    let name_h = galley.size().y;
    ui.painter()
        .galley(pos2(rect.left() + name_x, top), galley, ink);
    if flags.in_use {
        badge_at(
            ui,
            pos2(rect.left() + name_x, top + name_h + 10.0),
            "Em uso",
            LIVE,
        );
    } else if !flags.connected {
        badge_at(
            ui,
            pos2(rect.left() + name_x, top + name_h + 10.0),
            "Desconectado",
            INK_DIM,
        );
    }
    let ctl = Rect::from_min_size(
        pos2(rect.right() - CTL_W, rect.center().y - CTL_BUTTON / 2.0),
        vec2(CTL_W, CTL_BUTTON),
    );
    controls(ui, ctl, (position, count))
}

fn badge_at(ui: &Ui, at: egui::Pos2, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::f_micro(), color);
    let rect = Rect::from_min_size(pos2(at.x, at.y - 7.5), vec2(galley.size().x + 14.0, 15.0));
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, theme::alpha(color, 0.6)),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.left() + 7.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

fn controls(ui: &mut Ui, rect: Rect, (position, count): (usize, usize)) -> Option<RowAction> {
    let mut action = None;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let up = ui.add_enabled_ui(position > 0, |ui| {
                widgets::icon_button(ui, ph::CARET_UP, "Subir na ordem", CTL_BUTTON)
            });
            let down = ui.add_enabled_ui(position + 1 < count, |ui| {
                widgets::icon_button(ui, ph::CARET_DOWN, "Descer na ordem", CTL_BUTTON)
            });
            let remove = widgets::icon_button(ui, ph::X, "Tirar da lista", CTL_BUTTON);
            if up.inner.clicked() {
                action = Some(RowAction::Up);
            } else if down.inner.clicked() {
                action = Some(RowAction::Down);
            } else if remove.clicked() {
                action = Some(RowAction::Remove);
            }
        },
    );
    action
}

fn available(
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
        if active.is_empty() {
            ui.label(theme::caption("Nenhum dispositivo físico ativo."));
        }
        return false;
    }
    ui.add_space(4.0);
    ui.label(theme::caption("Disponível"));
    let mut added = None;
    for endpoint in others {
        let width = ui.available_width();
        let button = 96.0;
        let ink = INK;
        let galley = name_galley(ui, &endpoint.name, ink, width - button - 8.0);
        let height = (galley.size().y + 10.0).max(ROW_MIN - 6.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let note = if in_use == Some(endpoint.id.as_str()) {
            INK_DIM
        } else {
            ink
        };
        let y = rect.center().y - galley.size().y / 2.0;
        ui.painter().galley(pos2(rect.left(), y), galley, note);
        let slot = Rect::from_min_size(
            pos2(rect.right() - button, rect.center().y - 13.0),
            vec2(button, 26.0),
        );
        let clicked = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(slot)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| widgets::button_small(ui, Tone::Normal, Some(ph::PLUS), "Adicionar").clicked(),
            )
            .inner;
        if clicked {
            added = Some(endpoint.id.clone());
        }
    }
    added.map(|id| priority.push(id)).is_some()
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

    #[test]
    fn a_disconnected_item_keeps_the_name_seen_in_this_session() {
        let active = [Endpoint {
            id: "a".into(),
            name: "Fone A".into(),
            flow: ressoa_win::Flow::Render,
            vad_role: None,
        }];
        let mut known = HashMap::new();
        known.insert("b".to_owned(), "Fone B".to_owned());
        assert_eq!(name_of("a", &active, &known), "Fone A");
        assert_eq!(name_of("b", &active, &known), "Fone B");
        assert_eq!(name_of("z", &active, &known), "Dispositivo desconectado");
    }
}
