//! Corpo da gaveta "Apps por canal": uma linha por programa com as pílulas dos quatro canais e o "Padrão", que tira o
//! programa da lista `[apps]` (ele volta ao padrão do Windows, o Jogo).

use super::flow_kit::{self as kit, place};
use crate::app::App;
use crate::audio::Program;
use crate::theme::{self, INK, INK_DIM, INK_OFF, LIVE};
use crate::widgets::{self, Tone};
use egui::{pos2, vec2, Align, Layout, Rect, Sense, Ui};
use ressoa_config::ChannelId;
use std::collections::BTreeMap;

const ROW_H: f32 = 40.0;
const STATUS_W: f32 = 80.0;
const DEFAULT_W: f32 = 78.0;
/// A coluna do nome ocupa esta fração da linha, entre estes limites.
const NAME_SHARE: f32 = 0.34;
const NAME_MIN: f32 = 160.0;
const NAME_MAX: f32 = 320.0;
const GAP: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Playing,
    Paused,
    Closed,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Playing => "Tocando",
            Status::Paused => "Pausado",
            Status::Closed => "Fechado",
        }
    }
}

/// Uma linha da lista.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Row {
    pub name: String,
    pub status: Status,
    /// Canal marcado: o escolhido; sem escolha, o em que o programa toca agora.
    pub channel: ChannelId,
    /// Está em `[apps]`.
    pub chosen: bool,
}

/// Programas com sessão em algum canal (tocando ou pausados) mais os de `[apps]` mesmo fechados, sem repetir.
/// Tocando primeiro, depois por nome.
pub fn rows(programs: &[Program], chosen: &BTreeMap<String, ChannelId>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for p in programs {
        match rows.iter_mut().find(|r| r.name == p.name) {
            // Depois de trocar de canal sobra uma sessão parada no canal antigo: vale a que toca.
            Some(row) => {
                if p.active && row.status != Status::Playing {
                    row.status = Status::Playing;
                    row.channel = p.channel;
                }
            }
            None => rows.push(Row {
                name: p.name.clone(),
                status: if p.active {
                    Status::Playing
                } else {
                    Status::Paused
                },
                channel: p.channel,
                chosen: false,
            }),
        }
    }
    for (name, &channel) in chosen {
        match rows.iter_mut().find(|r| &r.name == name) {
            Some(row) => {
                row.channel = channel;
                row.chosen = true;
            }
            None => rows.push(Row {
                name: name.clone(),
                status: Status::Closed,
                channel,
                chosen: true,
            }),
        }
    }
    rows.sort_by_cached_key(|r| (r.status != Status::Playing, r.name.to_lowercase()));
    rows
}

/// O que o usuário pediu numa linha: o programa e o canal (`None`: o padrão do Windows).
type Pick = (String, Option<ChannelId>);

pub fn show_body(app: &mut App, ui: &mut Ui) {
    ui.label(theme::dim(
        "Escolha em qual canal cada programa toca. O equalizador do canal vale para ele.",
    ));
    ui.add_space(6.0);
    let list = rows(&app.audio.state.programs, &app.cfg.apps);
    if list.is_empty() {
        ui.label(theme::caption(
            "Nenhum programa com som no Ressoa agora. Quando um app tocar, ele aparece aqui.",
        ));
        return;
    }
    let mut picked: Option<Pick> = None;
    egui::ScrollArea::vertical()
        .id_salt("apps-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (at, row) in list.iter().enumerate() {
                if let Some(pick) = row_ui(ui, row, at + 1 < list.len()) {
                    picked = Some(pick);
                }
            }
        });
    if let Some((name, to)) = picked {
        app.set_app_channel(&name, to);
    }
}

/// Desenha a linha em colunas: nome, estado, pílulas dos canais e "Padrão".
fn row_ui(ui: &mut Ui, row: &Row, separator: bool) -> Option<Pick> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let name_w = (rect.width() * NAME_SHARE).clamp(NAME_MIN, NAME_MAX);
    let cy = rect.center().y;
    let status_x = rect.left() + name_w;
    kit::text_fit(
        ui.painter(),
        pos2(rect.left(), cy),
        &row.name,
        theme::f_body(),
        INK,
        name_w - GAP,
    );
    status(ui, pos2(status_x, cy), row.status);
    let controls = Rect::from_min_max(
        pos2(status_x + STATUS_W + GAP, rect.top()),
        rect.right_bottom(),
    );
    let pick = place(ui, controls, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let mut pick = None;
        if let Some(next) = widgets::channel_pills(ui, row.channel, None) {
            if !(row.chosen && next == row.channel) {
                pick = Some((row.name.clone(), Some(next)));
            }
        }
        let tone = if row.chosen {
            Tone::Normal
        } else {
            Tone::Ghost
        };
        if widgets::button_wide(ui, tone, row.chosen, (None, "Padrão"), DEFAULT_W).clicked() {
            pick = Some((row.name.clone(), None));
        }
        pick
    });
    if separator {
        widgets::hrule(ui, rect.left(), rect.right(), rect.bottom());
    }
    pick
}

fn status(ui: &Ui, at: egui::Pos2, status: Status) {
    let p = ui.painter();
    match status {
        Status::Playing => {
            kit::tag_dot(p, at, status.label(), LIVE);
        }
        Status::Paused => {
            kit::text_fit(p, at, status.label(), theme::f_note(), INK_DIM, STATUS_W);
        }
        Status::Closed => {
            kit::text_fit(p, at, status.label(), theme::f_note(), INK_OFF, STATUS_W);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, channel: ChannelId, active: bool) -> Program {
        Program {
            name: name.into(),
            pid: 1,
            channel,
            active,
        }
    }

    fn summary(rows: &[Row]) -> Vec<(&str, Status, ChannelId, bool)> {
        rows.iter()
            .map(|r| (r.name.as_str(), r.status, r.channel, r.chosen))
            .collect()
    }

    #[test]
    fn playing_paused_closed_and_chosen_programs_appear_once_in_order() {
        let programs = [
            program("chrome", ChannelId::Game, false),
            program("chrome", ChannelId::Media, true),
            program("chrome", ChannelId::Media, true),
            program("steam", ChannelId::Game, false),
            program("Discord", ChannelId::Chat, true),
        ];
        let chosen = BTreeMap::from([
            ("chrome".to_owned(), ChannelId::Media),
            ("Discord".to_owned(), ChannelId::Aux),
            ("Fechado App".to_owned(), ChannelId::Chat),
        ]);
        assert_eq!(
            summary(&rows(&programs, &chosen)),
            [
                ("chrome", Status::Playing, ChannelId::Media, true),
                ("Discord", Status::Playing, ChannelId::Aux, true),
                ("Fechado App", Status::Closed, ChannelId::Chat, true),
                ("steam", Status::Paused, ChannelId::Game, false),
            ]
        );
    }

    #[test]
    fn a_stale_session_on_the_old_channel_does_not_hide_the_new_one() {
        let programs = [
            program("chrome", ChannelId::Game, false),
            program("chrome", ChannelId::Media, true),
        ];
        let list = rows(&programs, &BTreeMap::new());
        assert_eq!(
            summary(&list),
            [("chrome", Status::Playing, ChannelId::Media, false)]
        );
    }

    #[test]
    fn nothing_open_and_nothing_chosen_is_an_empty_list() {
        assert!(rows(&[], &BTreeMap::new()).is_empty());
    }
}
