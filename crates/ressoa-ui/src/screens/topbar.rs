//! Barra superior: marca e abas.

use crate::app::{App, Tab};
use crate::theme::{self, ACCENT, TEXT, TEXT_DIM};
use egui::{pos2, vec2, Align, Layout, Rect, Response, Sense, Shape, Stroke, Ui};

const BAR_HEIGHT: f32 = 56.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        logo(ui);
        ui.add_space(12.0);
        ui.label(theme::strong("Ressoa").size(18.0));
        ui.add_space(32.0);
        for tab in Tab::ALL {
            if tab_button(ui, tab, app.tab == tab).clicked() {
                app.go(tab);
            }
        }
    });
}

/// Marca: um ponto e três arcos que se abrem para a direita.
fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let painter = ui.painter();
    let center = pos2(rect.left() + 6.0, rect.center().y);
    painter.circle_filled(center, 3.0, ACCENT);
    for (radius, alpha) in [(7.0_f32, 255_u8), (12.0, 190), (17.0, 120)] {
        let points: Vec<_> = (-6..=6)
            .map(|i| {
                let angle = i as f32 * 0.13;
                center + vec2(angle.cos(), angle.sin()) * radius
            })
            .collect();
        painter.add(Shape::line(
            points,
            Stroke::new(2.0, ACCENT.gamma_multiply(f32::from(alpha) / 255.0)),
        ));
    }
}

fn tab_button(ui: &mut Ui, tab: Tab, selected: bool) -> Response {
    let ink = if selected { TEXT } else { TEXT_DIM };
    let text = format!("{}  {}", tab.icon(), tab.label());
    let galley = ui
        .painter()
        .layout_no_wrap(text, egui::FontId::proportional(14.0), ink);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 32.0, BAR_HEIGHT), Sense::click());
    let response = response.on_hover_text(format!("{} (Ctrl+{})", tab.label(), tab as usize + 1));
    let ink = if selected || response.hovered() {
        TEXT
    } else {
        TEXT_DIM
    };
    let painter = ui.painter();
    painter.galley(
        pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    if selected {
        let underline = Rect::from_min_max(
            pos2(rect.left() + 12.0, rect.bottom() - 3.0),
            pos2(rect.right() - 12.0, rect.bottom()),
        );
        painter.rect_filled(underline, egui::CornerRadius::same(1), ACCENT);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(4.0),
            egui::CornerRadius::same(theme::RADIUS_SM),
            Stroke::new(1.5, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
