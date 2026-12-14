//! Rodapé com o estado do motor (iniciar, parar, contadores) e o aviso discreto de confirmação.

use crate::app::{App, ToastKind};
use crate::engine::{Counters, EngineView, STATE_DEGRADED, STATE_RUNNING};
use crate::theme::{self, ACCENT, DANGER, LINE, OK, RAISED, TEXT_DIM, TEXT_OFF};
use crate::{fmt, widgets};
use egui::{
    vec2, Align2, Area, Color32, Context, Frame, Id, Margin, Order, Popup, PopupCloseBehavior,
    Sides, Ui,
};
use egui_phosphor::regular as ph;

pub fn show(app: &mut App, ui: &mut Ui) {
    let running = app.engine.as_ref().is_some_and(EngineView::is_running);
    let transition = app.engine.as_ref().is_some_and(EngineView::in_transition);
    let stopped = app.engine.is_none();
    let (mut start, mut stop) = (false, false);
    Sides::new().height(48.0).shrink_left().truncate().show(
        ui,
        |ui| left(app.engine.as_ref(), ui),
        |ui| {
            stop = widgets::button(
                ui,
                running && !transition,
                format!("{}  Parar motor", ph::STOP),
            )
            .clicked();
            start = widgets::primary_button(ui, stopped, format!("{}  Iniciar motor", ph::PLAY))
                .clicked();
            if let Some(view) = app.engine.as_ref().filter(|v| v.counters.total() > 0) {
                counters_chip(ui, &view.counters);
            }
        },
    );
    if start {
        app.start_engine();
    }
    if stop {
        app.stop_engine();
    }
}

fn state_color(view: Option<&EngineView>) -> Color32 {
    match view.map(|v| v.state) {
        None => TEXT_OFF,
        Some(STATE_RUNNING) => OK,
        Some(STATE_DEGRADED) => DANGER,
        Some(_) => ACCENT,
    }
}

fn left(view: Option<&EngineView>, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 16.0;
    widgets::status_dot(ui, state_color(view));
    ui.label(theme::strong(
        view.map_or("Motor parado", EngineView::headline),
    ));
    let Some(view) = view else {
        ui.label(theme::dim(
            "Você pode editar a configuração com o motor parado.",
        ));
        return;
    };
    if !view.output.is_empty() {
        ui.label(theme::dim(&view.output));
    }
    if view.latency_ms > 0.0 {
        ui.label(theme::dim(format!(
            "Atraso interno de {} ms",
            fmt::dec(f64::from(view.latency_ms), 1)
        )));
    }
    if view.exclusive_output() {
        widgets::pill(ui, "Saída exclusiva", OK, theme::RAISED);
    }
    if !view.message.is_empty() {
        ui.label(egui::RichText::new(&view.message).color(ACCENT));
    }
}

/// Botão com o total de falhas; só aparece quando há alguma. Abre a tabela completa de contadores.
fn counters_chip(ui: &mut Ui, counters: &Counters) {
    let total = counters.total();
    let word = if total == 1 { "falha" } else { "falhas" };
    let label = egui::RichText::new(format!("{}  {total} {word}", ph::WARNING)).color(ACCENT);
    let response = ui.add(egui::Button::new(label).min_size(vec2(0.0, 32.0)));
    let response = response.on_hover_text("Contadores de falhas do motor");
    Popup::from_toggle_button_response(&response)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(320.0);
            ui.label(theme::title("Contadores do motor"));
            ui.add_space(4.0);
            counters_grid(ui, counters);
        });
}

fn counters_grid(ui: &mut Ui, counters: &Counters) {
    egui::Grid::new("counters")
        .num_columns(2)
        .spacing([24.0, 6.0])
        .show(ui, |ui| {
            for row in counters.rows() {
                ui.label(row.label).on_hover_text(row.hint);
                let ink = if row.value == 0 || !row.failure {
                    TEXT_DIM
                } else {
                    ACCENT
                };
                ui.label(egui::RichText::new(row.value.to_string()).color(ink));
                ui.end_row();
            }
        });
}

/// Confirmação ou erro discreto, no centro de baixo, acima do rodapé.
pub fn toast(app: &App, ctx: &Context) {
    let Some(toast) = &app.toast else { return };
    let (glyph, ink) = match toast.kind {
        ToastKind::Ok => (ph::CHECK_CIRCLE, OK),
        ToastKind::Error => (ph::WARNING_CIRCLE, DANGER),
    };
    Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -64.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(RAISED)
                .stroke(egui::Stroke::new(1.0, LINE))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS))
                .inner_margin(Margin::symmetric(16, 10))
                .shadow(ctx.global_style().visuals.popup_shadow)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(glyph).size(18.0).color(ink));
                        ui.label(&toast.text);
                    });
                });
        });
}
