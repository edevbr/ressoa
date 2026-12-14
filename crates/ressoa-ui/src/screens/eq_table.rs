//! Tabela das 10 bandas do equalizador. Cada célula é posicionada num retângulo calculado em `cells`, o mesmo para o
//! cabeçalho e para as linhas, então as colunas ficam sempre alinhadas (mesmo topo, mesma altura, mesmo espaçamento).

use crate::theme::{self, DESK_HI, INK_DIM, INK_OFF, R_CONTROL};
use crate::{eqmath, fmt, hslider, widgets};
use egui::{
    pos2, vec2, Align, Align2, Color32, ComboBox, CornerRadius, DragValue, FontId, Layout, Rect,
    ScrollArea, Sense, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;
use ressoa_config::{EqBand, Sound};

pub const ROW_H: f32 = 25.0;
const ROW_GAP: f32 = 0.0;
/// Altura das caixas (campos numéricos e seletor de tipo).
const CELL_H: f32 = 23.0;
const INSET: f32 = 6.0;
const INDEX_W: f32 = 20.0;
const CHECK_W: f32 = 18.0;
/// Espaço entre o índice, a caixa de seleção e o seletor de tipo.
const BLOCK_GAP: f32 = 8.0;
const COL_GAP: f32 = 4.0;
pub const KIND_MIN: f32 = 124.0;
const KIND_MAX: f32 = 200.0;
pub const NUMBER_W: f32 = 60.0;
pub const Q_W: f32 = 42.0;
const HEADER_H: f32 = 18.0;

/// Largura de tudo que não é a coluna Tipo, numa linha.
const FIXED: f32 =
    2.0 * INSET + INDEX_W + BLOCK_GAP + CHECK_W + BLOCK_GAP + 3.0 * COL_GAP + 2.0 * NUMBER_W + Q_W;

/// Largura mínima de uma linha inteira.
#[cfg(test)]
pub const MIN_ROW: f32 = FIXED + KIND_MIN;

/// Retângulos das células de uma linha (ou do cabeçalho).
#[derive(Clone, Copy, Debug)]
pub struct Cells {
    pub index: Rect,
    pub check: Rect,
    pub kind: Rect,
    pub freq: Rect,
    pub gain: Rect,
    pub q: Rect,
}

/// Largura da coluna Tipo para uma linha de `row_w` pixels: o que sobra depois das outras colunas.
pub fn kind_width(row_w: f32) -> f32 {
    (row_w - FIXED).clamp(KIND_MIN, KIND_MAX)
}

pub fn cells(row: Rect, kind: f32) -> Cells {
    let top = row.center().y - CELL_H / 2.0;
    let cell = |x: f32, w: f32| Rect::from_min_size(pos2(x, top), vec2(w, CELL_H));
    let mut x = row.left() + INSET;
    let index = cell(x, INDEX_W);
    x += INDEX_W + BLOCK_GAP;
    let check = cell(x, CHECK_W);
    x += CHECK_W + BLOCK_GAP;
    let kind_rect = cell(x, kind);
    x += kind + COL_GAP;
    let freq = cell(x, NUMBER_W);
    x += NUMBER_W + COL_GAP;
    let gain = cell(x, NUMBER_W);
    x += NUMBER_W + COL_GAP;
    let q = cell(x, Q_W);
    Cells {
        index,
        check,
        kind: kind_rect,
        freq,
        gain,
        q,
    }
}

/// Estado de uma linha: o índice da banda, se o equalizador está ligado e a largura da coluna Tipo.
#[derive(Clone, Copy)]
struct RowCtx {
    index: usize,
    eq_on: bool,
    kind: f32,
    color: Color32,
}

/// Mostra a tabela. Retorna `true` se alguma banda mudou. `selected` é a banda destacada.
pub fn show(ui: &mut Ui, sound: &mut Sound, selected: &mut usize, color: Color32) -> bool {
    let kind = kind_width(ui.available_width());
    header(ui, kind);
    let mut changed = false;
    let eq_on = sound.eq_enabled;
    ScrollArea::vertical()
        .id_salt("eq-bands")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            for (index, band) in sound.eq.iter_mut().enumerate() {
                let ctx = RowCtx {
                    index,
                    eq_on,
                    kind,
                    color,
                };
                let (c, touched) = row(ui, band, ctx, *selected == index);
                changed |= c;
                if touched {
                    *selected = index;
                }
            }
        });
    changed
}

fn header(ui: &mut Ui, kind: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER_H), Sense::hover());
    let c = cells(rect, kind);
    let painter = ui.painter();
    let font = theme::f_small();
    painter.text(
        pos2(c.kind.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Tipo",
        font.clone(),
        INK_OFF,
    );
    for (cell, text) in [(c.freq, "Freq."), (c.gain, "Ganho"), (c.q, "Q")] {
        painter.text(
            pos2(cell.center().x, rect.center().y),
            Align2::CENTER_CENTER,
            text,
            font.clone(),
            INK_OFF,
        );
    }
}

/// Ui filho preso a uma célula: não aloca espaço no pai, então a linha não cresce nem se desalinha.
fn child(ui: &mut Ui, rect: Rect, enabled: bool) -> Ui {
    let mut builder = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::left_to_right(Align::Center));
    if !enabled {
        builder = builder.disabled();
    }
    let mut cell = ui.new_child(builder);
    let spacing = cell.spacing_mut();
    spacing.button_padding = vec2(4.0, 3.0);
    spacing.interact_size.y = CELL_H;
    hslider::field_style(&mut cell);
    cell
}

fn caret(ui: &Ui, rect: Rect, _visuals: &egui::style::WidgetVisuals, _open: bool) {
    let font = FontId::proportional(12.0);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        ph::CARET_DOWN,
        font,
        INK_DIM,
    );
}

fn kind_combo(ui: &mut Ui, rect: Rect, band: &mut EqBand, ctx: RowCtx) -> bool {
    let mut cell = child(ui, rect, band.enabled && ctx.eq_on);
    let mut changed = false;
    ComboBox::from_id_salt(("eq-kind", ctx.index))
        .width(rect.width() - 8.0)
        .icon(caret)
        .selected_text(theme::body(eqmath::kind_label(band.kind)))
        .show_ui(&mut cell, |ui| {
            for kind in eqmath::KINDS {
                changed |= ui
                    .selectable_value(&mut band.kind, kind, eqmath::kind_label(kind))
                    .changed();
            }
        });
    changed
}

/// Campo numérico exatamente do tamanho da célula. Retorna a resposta.
pub fn number_cell(ui: &mut Ui, rect: Rect, drag: DragValue<'_>, enabled: bool) -> egui::Response {
    let mut cell = child(ui, rect, enabled);
    cell.add_sized(rect.size(), drag)
}

fn numbers(ui: &mut Ui, c: &Cells, band: &mut EqBand, active: bool) -> bool {
    let speed = band.freq_hz * 0.01;
    let freq = DragValue::new(&mut band.freq_hz)
        .range(eqmath::F_MIN..=eqmath::F_MAX)
        .speed(speed)
        .custom_formatter(|v, _| fmt::freq(v))
        .custom_parser(fmt::parse_freq);
    let mut touched = number_cell(ui, c.freq, freq, active)
        .on_hover_text("De 20 Hz a 20 kHz")
        .changed();
    let gain = DragValue::new(&mut band.gain_db)
        .range(-eqmath::GAIN_MAX..=eqmath::GAIN_MAX)
        .speed(0.1)
        .custom_formatter(|v, _| fmt::db(v))
        .custom_parser(fmt::parse_db);
    let gain_on = active && !eqmath::is_gainless(band.kind);
    touched |= number_cell(ui, c.gain, gain, gain_on)
        .on_hover_text("De -12 a +12 dB")
        .changed();
    let q = DragValue::new(&mut band.q)
        .range(eqmath::Q_MIN..=eqmath::Q_MAX)
        .speed(0.01)
        .custom_formatter(|v, _| fmt::dec(v, 2))
        .custom_parser(fmt::parse_q);
    let tip = "Q de 0,5 a 10: quanto maior, mais estreita a banda";
    touched |= number_cell(ui, c.q, q, active).on_hover_text(tip).changed();
    touched
}

/// Desenha uma linha. Retorna (alguma banda mudou, o usuário mexeu nesta linha).
fn row(ui: &mut Ui, band: &mut EqBand, ctx: RowCtx, is_selected: bool) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let c = cells(rect, ctx.kind);
    if is_selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(R_CONTROL), DESK_HI);
    }
    let ink = if is_selected { ctx.color } else { INK_DIM };
    let number = (ctx.index + 1).to_string();
    ui.painter().text(
        c.index.right_center(),
        Align2::RIGHT_CENTER,
        number,
        theme::f_body(),
        ink,
    );
    let mut check = child(ui, c.check, true);
    let toggled =
        widgets::check(&mut check, &mut band.enabled, ctx.color, "Banda ligada").changed();
    let combo_changed = kind_combo(ui, c.kind, band, ctx);
    let numbers_changed = numbers(ui, &c, band, band.enabled && ctx.eq_on);
    let changed = toggled || combo_changed || numbers_changed;
    let focused = ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.any_pressed());
    (changed, changed || focused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_rect(w: f32) -> Rect {
        Rect::from_min_size(pos2(40.0, 100.0), vec2(w, ROW_H))
    }

    #[test]
    fn all_cells_share_top_and_height_and_are_vertically_centered() {
        for w in [MIN_ROW, 386.0, 520.0] {
            let row = row_rect(w);
            let c = cells(row, kind_width(w));
            for cell in [c.index, c.check, c.kind, c.freq, c.gain, c.q] {
                assert_eq!(cell.top(), c.freq.top());
                assert_eq!(cell.height(), CELL_H);
                assert!((cell.center().y - row.center().y).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn numeric_columns_are_evenly_spaced() {
        let c = cells(row_rect(400.0), kind_width(400.0));
        assert_eq!(c.freq.left() - c.kind.right(), COL_GAP);
        assert_eq!(c.gain.left() - c.freq.right(), COL_GAP);
        assert_eq!(c.q.left() - c.gain.right(), COL_GAP);
        assert_eq!(
            (c.freq.width(), c.gain.width(), c.q.width()),
            (NUMBER_W, NUMBER_W, Q_W)
        );
    }

    #[test]
    fn the_row_fits_inside_its_width() {
        for w in [MIN_ROW, 386.0, 600.0] {
            let row = row_rect(w);
            let c = cells(row, kind_width(w));
            assert!(c.q.right() + INSET <= row.right() + 1e-3, "{w}");
            assert!(c.index.left() >= row.left());
        }
        assert_eq!(kind_width(10.0), KIND_MIN);
        assert_eq!(kind_width(10_000.0), KIND_MAX);
    }

    #[test]
    fn the_kind_column_takes_the_leftover_width() {
        let wide = kind_width(MIN_ROW + 30.0);
        assert_eq!(wide, KIND_MIN + 30.0);
    }

    /// As caixas numéricas ocupam exatamente a célula, com as fontes e o estilo reais.
    #[test]
    fn number_cells_fill_their_rects_exactly_and_align() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut band = Sound::flat().eq[2];
        let mut rects = Vec::new();
        for _ in 0..3 {
            rects.clear();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 300.0))),
                ..egui::RawInput::default()
            };
            let full = ctx.run_ui(input, |ui| {
                let c = cells(
                    Rect::from_min_size(pos2(10.0, 10.0), vec2(400.0, ROW_H)),
                    kind_width(400.0),
                );
                for (cell, kind) in [(c.freq, "freq"), (c.gain, "gain"), (c.q, "q")] {
                    let drag = match kind {
                        "freq" => {
                            DragValue::new(&mut band.freq_hz).custom_formatter(|v, _| fmt::freq(v))
                        }
                        "gain" => {
                            DragValue::new(&mut band.gain_db).custom_formatter(|v, _| fmt::db(v))
                        }
                        _ => DragValue::new(&mut band.q).custom_formatter(|v, _| fmt::dec(v, 2)),
                    };
                    rects.push((cell, number_cell(ui, cell, drag, true).rect));
                }
            });
            full.drop_without_applying_deltas();
        }
        for (cell, got) in &rects {
            assert_eq!(got.min, cell.min, "topo e esquerda da caixa");
            assert_eq!(got.size(), cell.size());
        }
    }
}
