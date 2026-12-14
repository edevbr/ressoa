//! Gráfico do equalizador: grade log, curva somada, alças arrastáveis por banda.

use crate::eqmath::{self, Axes, DB_GRID, FREQ_GRID};
use crate::fmt;
use crate::theme::{
    self, ACCENT, ACCENT_DIM, INPUT, LINE, LINE_SOFT, ON_ACCENT, RAISED_HOVER, TEXT, TEXT_OFF,
};
use egui::epaint::Mesh;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Painter, Pos2, Rect, Sense,
    Shape, Stroke, Ui, Vec2,
};
use ressoa_config::{EqBand, Sound};

const LEFT: f32 = 48.0;
const RIGHT: f32 = 16.0;
const TOP: f32 = 12.0;
const BOTTOM: f32 = 28.0;
const HANDLE_RADIUS: f32 = 9.0;
/// Largura em pixels do arco de Q: 150 px em Q 0,5 e 30 px em Q 10, linear (igual ao Sonar).
const Q_WIDTH_WIDE: f32 = 150.0;
const Q_WIDTH_NARROW: f32 = 30.0;

pub fn q_to_width(q: f64) -> f32 {
    let t = ((q - eqmath::Q_MIN) / (eqmath::Q_MAX - eqmath::Q_MIN)).clamp(0.0, 1.0) as f32;
    Q_WIDTH_WIDE + (Q_WIDTH_NARROW - Q_WIDTH_WIDE) * t
}

fn freq_label(f: f64) -> String {
    if f >= 1000.0 {
        format!("{}k", f / 1000.0)
    } else {
        format!("{f}")
    }
}

fn paint_grid(painter: &Painter, frame: Rect, axes: &Axes) {
    let plot = axes.rect;
    let small = FontId::proportional(11.0);
    for db in DB_GRID {
        let y = axes.y_of(db);
        let color = if db == 0.0 { LINE } else { LINE_SOFT };
        painter.hline(plot.x_range(), y, Stroke::new(1.0, color));
        painter.text(
            pos2(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            fmt::signed(db, 0),
            small.clone(),
            TEXT_OFF,
        );
    }
    for f in FREQ_GRID {
        let x = axes.x_of(f);
        painter.vline(x, plot.y_range(), Stroke::new(1.0, LINE_SOFT));
        painter.text(
            pos2(x, plot.bottom() + 6.0),
            Align2::CENTER_TOP,
            freq_label(f),
            small.clone(),
            TEXT_OFF,
        );
    }
    painter.text(
        pos2(frame.left() + 8.0, frame.top() + 4.0),
        Align2::LEFT_TOP,
        "dB",
        small.clone(),
        TEXT_OFF,
    );
    painter.text(
        pos2(frame.left() + 8.0, frame.bottom() - 6.0),
        Align2::LEFT_BOTTOM,
        "Hz",
        small,
        TEXT_OFF,
    );
}

/// Preenchimento em degradê entre a curva e a linha de 0 dB.
fn paint_fill(painter: &Painter, axes: &Axes, points: &[Pos2], on: bool) {
    let zero = axes.y_of(0.0);
    let alpha = if on { 70 } else { 24 };
    let strong = Color32::from_rgba_unmultiplied(0xF5, 0xA5, 0x24, alpha);
    let clear = Color32::from_rgba_unmultiplied(0xF5, 0xA5, 0x24, 0);
    let mut mesh = Mesh::default();
    for (i, p) in points.iter().enumerate() {
        mesh.colored_vertex(*p, strong);
        mesh.colored_vertex(pos2(p.x, zero), clear);
        if i > 0 {
            let base = (i as u32 - 1) * 2;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_curve(painter: &Painter, axes: &Axes, sound: &Sound) {
    let bands = eqmath::curve_bands(sound);
    let points = axes.curve_points(&bands);
    paint_fill(painter, axes, &points, sound.eq_enabled);
    let color = if sound.eq_enabled { ACCENT } else { ACCENT_DIM };
    painter.add(Shape::line(points, Stroke::new(2.0, color)));
}

fn hover_text(i: usize, b: &EqBand) -> String {
    let gain = if eqmath::is_gainless(b.kind) {
        String::new()
    } else {
        format!(", {}", fmt::db(b.gain_db))
    };
    format!(
        "Faixa {}: {}, {}{}, Q {}",
        i + 1,
        eqmath::kind_label(b.kind),
        fmt::freq(b.freq_hz),
        gain,
        fmt::dec(b.q, 2)
    )
}

fn paint_q_bracket(painter: &Painter, center: Pos2, q: f64) {
    let half = q_to_width(q) / 2.0;
    let stroke = Stroke::new(1.5, ACCENT.gamma_multiply(0.55));
    painter.hline(center.x - half..=center.x + half, center.y, stroke);
    for x in [center.x - half, center.x + half] {
        painter.vline(x, center.y - 5.0..=center.y + 5.0, stroke);
    }
}

fn paint_handle(painter: &Painter, center: Pos2, index: usize, selected: bool, live: bool) {
    let (fill, ring, ink) = if selected {
        (ACCENT, Color32::WHITE, ON_ACCENT)
    } else {
        (RAISED_HOVER, ACCENT, TEXT)
    };
    let fade = if live { 1.0 } else { 0.45 };
    painter.circle(
        center,
        HANDLE_RADIUS,
        fill.gamma_multiply(fade),
        Stroke::new(1.5, ring.gamma_multiply(fade)),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        (index + 1).to_string(),
        FontId::proportional(11.0),
        ink.gamma_multiply(fade),
    );
}

/// Interação de uma alça. Retorna `true` se a banda mudou.
fn handle(
    ui: &mut Ui,
    id: Id,
    band: &mut EqBand,
    index: usize,
    axes: &Axes,
    selected: &mut usize,
) -> bool {
    let center = axes.handle_pos(band);
    let rect = Rect::from_center_size(center, Vec2::splat(HANDLE_RADIUS * 2.0 + 8.0));
    let response = ui.interact(rect, id.with(index), Sense::click_and_drag());
    let mut changed = false;
    if response.clicked() || response.drag_started() {
        *selected = index;
    }
    if response.dragged() {
        eqmath::drag_band(band, axes, center + response.drag_delta());
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        changed = true;
    }
    changed |= wheel_q(ui, &response, band);
    response
        .on_hover_cursor(CursorIcon::Grab)
        .on_hover_text(hover_text(index, band));
    changed
}

fn wheel_q(ui: &mut Ui, response: &egui::Response, band: &mut EqBand) -> bool {
    if !response.hovered() {
        return false;
    }
    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if scroll == 0.0 {
        return false;
    }
    ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    band.q = eqmath::q_after_scroll(band.q, scroll);
    true
}

fn paint_handles(painter: &Painter, sound: &Sound, axes: &Axes, selected: usize) {
    for (i, band) in sound.eq.iter().enumerate().filter(|(_, b)| b.enabled) {
        let center = axes.handle_pos(band);
        if i == selected {
            paint_q_bracket(painter, center, band.q);
        }
    }
    for (i, band) in sound.eq.iter().enumerate().filter(|(_, b)| b.enabled) {
        paint_handle(
            painter,
            axes.handle_pos(band),
            i,
            i == selected,
            sound.eq_enabled,
        );
    }
}

fn handles(ui: &mut Ui, sound: &mut Sound, axes: &Axes, selected: &mut usize) -> bool {
    let id = ui.scope_id().with("eq-handles");
    let mut changed = false;
    for i in 0..sound.eq.len() {
        if sound.eq[i].enabled {
            changed |= handle(ui, id, &mut sound.eq[i], i, axes, selected);
        }
    }
    changed
}

/// Duplo clique em área vazia liga a primeira banda livre naquele ponto.
fn add_band_at(sound: &mut Sound, axes: &Axes, pointer: Pos2, selected: &mut usize) -> bool {
    let Some(index) = eqmath::first_free_band(sound) else {
        return false;
    };
    let band = &mut sound.eq[index];
    band.enabled = true;
    band.kind = ressoa_config::FilterKind::PeakingEQ;
    band.q = 1.0;
    band.gain_db = 0.0;
    eqmath::drag_band(band, axes, pointer);
    *selected = index;
    true
}

/// Desenha o gráfico e processa as alças. Retorna `true` se o som foi alterado.
pub fn show(ui: &mut Ui, sound: &mut Sound, selected: &mut usize, height: f32) -> bool {
    let (frame, background) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let plot = Rect::from_min_max(
        pos2(frame.left() + LEFT, frame.top() + TOP),
        pos2(frame.right() - RIGHT, frame.bottom() - BOTTOM),
    );
    let axes = Axes { rect: plot };
    let painter = ui.painter_at(frame);
    painter.rect(
        frame,
        CornerRadius::same(theme::RADIUS),
        INPUT,
        Stroke::new(1.0, LINE_SOFT),
        egui::StrokeKind::Inside,
    );
    let mut changed = handles(ui, sound, &axes, selected);
    if background.double_clicked() {
        if let Some(pointer) = background
            .interact_pointer_pos()
            .filter(|p| plot.contains(*p))
        {
            changed |= add_band_at(sound, &axes, pointer, selected);
        }
    }
    paint_grid(&painter, frame, &axes);
    paint_curve(&ui.painter_at(plot), &axes, sound);
    paint_handles(
        &ui.painter_at(plot.expand(HANDLE_RADIUS + 2.0)),
        sound,
        &axes,
        *selected,
    );
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q_width_matches_sonar_endpoints() {
        assert!((q_to_width(0.5) - 150.0).abs() < 1e-4);
        assert!((q_to_width(10.0) - 30.0).abs() < 1e-4);
        assert!(q_to_width(1.0) > q_to_width(2.0));
    }

    #[test]
    fn frequency_labels_are_compact() {
        assert_eq!(freq_label(20.0), "20");
        assert_eq!(freq_label(1000.0), "1k");
        assert_eq!(freq_label(20_000.0), "20k");
    }
}
