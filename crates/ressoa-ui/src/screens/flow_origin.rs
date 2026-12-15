//! Coluna Origem: de onde vem o som de cada canal (o endpoint virtual e os apps que tocam nele) e, no Microfone, o
//! microfone físico em uso.

use super::flow_kit::{self as kit, glyph_of, node};
use super::flow_layout::FlowLayout;
use crate::app::{App, Drawer};
use crate::audio::{pick, Slot};
use crate::theme::{self, color_of_slot, INK, INK_DIM, INK_OFF, LIVE, SLOT, WARN};
use egui::{pos2, vec2, Rect, Ui};

const LEFT_PAD: f32 = 17.0;
const RIGHT_PAD: f32 = 10.0;

pub fn show(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    for (i, &rect) in lay.origin.iter().take(4).enumerate() {
        channel(app, ui, i, rect);
    }
    microphone(app, ui, lay.origin[4]);
}

/// Linha "Tocando: A, B", ou o aviso de que nenhum app toca.
pub fn apps_text(apps: &[String]) -> String {
    if apps.is_empty() {
        "Nenhum app tocando".to_owned()
    } else {
        format!("Tocando: {}", apps.join(", "))
    }
}

/// Quantos microfones além do que está em uso.
pub fn others_text(others: usize) -> String {
    match others {
        0 => "Nenhum outro disponível".to_owned(),
        1 => "1 outro disponível".to_owned(),
        n => format!("{n} outros disponíveis"),
    }
}

/// Topo do conteúdo de três linhas (22 + 3 + 15 + 3 + 15 de altura), centrado no bloco.
fn content_top(r: Rect) -> f32 {
    r.center().y - 29.0
}

/// Linha do nome: quadradinho do ícone, nome e, à direita, o selo.
fn heading(ui: &Ui, r: Rect, slot: Slot, name: &str, tag: Option<&str>) {
    let p = ui.painter();
    let top = content_top(r);
    let color = color_of_slot(slot);
    let tile = Rect::from_min_size(pos2(r.left() + LEFT_PAD, top), vec2(22.0, 22.0));
    kit::tile(p, tile, glyph_of(slot.index()), color);
    let cy = top + 11.0;
    let right = r.right() - RIGHT_PAD;
    let limit = match tag {
        Some(text) => kit::tag_right(p, pos2(right, cy), text, INK_DIM, SLOT) - 6.0,
        None => right,
    };
    let x = tile.right() + 7.0;
    kit::text_fit(p, pos2(x, cy), name, theme::f_node(), INK, limit - x);
}

fn channel(app: &mut App, ui: &mut Ui, i: usize, r: Rect) {
    let slot = Slot::ALL[i];
    let state = &app.audio.state.slots[i];
    node(ui.painter(), r, Some(color_of_slot(slot)));
    let tag = (slot == Slot::Game).then_some("padrão do Windows");
    heading(ui, r, slot, slot.label(), tag);
    let p = ui.painter();
    let x = r.left() + LEFT_PAD;
    let width = r.right() - RIGHT_PAD - x;
    let top = content_top(r);
    let (device, ink) = if state.available {
        (kit::virtual_name(&state.name), INK)
    } else {
        ("Dispositivo virtual não encontrado", WARN)
    };
    kit::text_fit(p, pos2(x, top + 32.5), device, theme::f_note(), ink, width);
    let apps = apps_text(&state.apps);
    kit::text_fit(
        p,
        pos2(x, top + 50.5),
        &apps,
        theme::f_note(),
        INK_DIM,
        width,
    );
    let line = Rect::from_min_size(pos2(x, top + 41.5), vec2(width, 18.0));
    if kit::hit(ui, line, ("origin-apps", i), "Abrir Apps por canal").clicked() {
        app.open(Drawer::Apps);
    }
}

fn microphone(app: &mut App, ui: &mut Ui, r: Rect) {
    node(ui.painter(), r, Some(color_of_slot(Slot::Mic)));
    heading(ui, r, Slot::Mic, Slot::Mic.label(), Some("entrada física"));
    let inputs = &app.audio.state.devices.inputs;
    let picked = pick(inputs, &app.cfg.input.priority);
    let p = ui.painter();
    let x = r.left() + LEFT_PAD;
    let width = r.right() - RIGHT_PAD - x;
    let top = content_top(r);
    let (device, ink) = match picked {
        Some(e) => (e.name.as_str(), INK),
        None => ("Nenhum microfone ativo", WARN),
    };
    kit::text_fit(p, pos2(x, top + 32.5), device, theme::f_note(), ink, width);
    let cy = top + 50.5;
    let mut at = x;
    if picked.is_some() {
        at += kit::tag_dot(p, pos2(x, cy), "Em uso", LIVE) + 6.0;
    }
    let others = inputs.len().saturating_sub(usize::from(picked.is_some()));
    let text = others_text(others);
    kit::text_fit(
        p,
        pos2(at, cy),
        &text,
        theme::f_note(),
        INK_OFF,
        r.right() - RIGHT_PAD - at,
    );
    if kit::hit(
        ui,
        r,
        "origin-mic",
        "Abrir a cadeia de voz e a lista de microfones",
    )
    .clicked()
    {
        app.open(Drawer::Voice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_line_lists_every_app_or_says_none() {
        assert_eq!(apps_text(&[]), "Nenhum app tocando");
        let two = ["Discord".to_owned(), "Spotify".to_owned()];
        assert_eq!(apps_text(&two), "Tocando: Discord, Spotify");
    }

    #[test]
    fn other_microphones_are_counted_in_portuguese() {
        assert_eq!(others_text(0), "Nenhum outro disponível");
        assert_eq!(others_text(1), "1 outro disponível");
        assert_eq!(others_text(3), "3 outros disponíveis");
    }
}
