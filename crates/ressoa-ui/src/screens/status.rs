//! Barra de estado de 30 px (motor, saída, atraso, falhas e botão de ligar) e o aviso discreto de confirmação.

use crate::app::{App, ToastKind};
use crate::engine::{Counters, EngineView, STATE_DEGRADED, STATE_RUNNING};
use crate::theme::{self, alpha, INK, INK_DIM, INK_OFF, LIVE, MUTE, RULE, RULE_SOFT, WARN};
use crate::{fmt, widgets};
use egui::{
    vec2, Align2, Area, Color32, Context, Frame, Id, Margin, Order, Popup, PopupCloseBehavior,
    RichText, Sides, Stroke, Ui,
};
use egui_phosphor::regular as ph;

const BAR_HEIGHT: f32 = 30.0;
const PAD: f32 = 16.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let bar = ui.max_rect();
    ui.painter()
        .hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0, RULE_SOFT));
    let inner = bar.shrink2(vec2(PAD, 0.0));
    let mut toggle = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        Sides::new()
            .height(BAR_HEIGHT)
            .shrink_left()
            .truncate()
            .show(
                ui,
                |ui| left(app.engine.as_ref(), ui),
                |ui| toggle = right(app, ui),
            );
    });
    if toggle {
        match &app.engine {
            Some(_) => app.stop_engine(),
            None => app.start_engine(),
        }
    }
}

/// Itens da direita: botão de ligar e, só com falhas, o selo de falhas. Retorna `true` se o botão foi clicado.
fn right(app: &App, ui: &mut Ui) -> bool {
    let busy = app.engine.as_ref().is_some_and(EngineView::in_transition);
    let tip = if app.engine.is_some() {
        "Desligar motor"
    } else {
        "Ligar motor"
    };
    let clicked = ui
        .add_enabled_ui(!busy, |ui| widgets::icon_button(ui, ph::POWER, tip, 24.0))
        .inner
        .clicked();
    if let Some(view) = app.engine.as_ref().filter(|v| v.counters.total() > 0) {
        counters_chip(ui, &view.counters);
    }
    clicked && !busy
}

fn state_color(view: Option<&EngineView>) -> Color32 {
    match view.map(|v| v.state) {
        None => INK_OFF,
        Some(STATE_DEGRADED) => WARN,
        Some(_) => LIVE,
    }
}

fn state_text(view: Option<&EngineView>) -> &'static str {
    match view {
        None => "Motor parado",
        Some(v) if v.state == STATE_DEGRADED => "Motor com problema",
        Some(v) => v.headline(),
    }
}

fn status_text(text: &str, color: Color32) -> RichText {
    RichText::new(text).font(theme::f_status()).color(color)
}

fn left(view: Option<&EngineView>, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 8.0;
    widgets::status_dot(ui, state_color(view));
    let running = view.is_some_and(|v| v.state == STATE_RUNNING || v.state == STATE_DEGRADED);
    let ink = if running || view.is_none() {
        INK
    } else {
        INK_DIM
    };
    ui.label(status_text(state_text(view), ink));
    let Some(view) = view else { return };
    ui.add_space(8.0);
    if !view.output.is_empty() {
        ui.label(status_text(&view.output, INK_DIM));
        ui.add_space(8.0);
    }
    if view.latency_ms > 0.0 {
        let text = format!(
            "Atraso interno de {} ms",
            fmt::dec(f64::from(view.latency_ms), 1)
        );
        ui.label(status_text(&text, INK_OFF));
    }
    if !view.message.is_empty() {
        ui.add_space(8.0);
        ui.label(status_text(&view.message, WARN));
    }
}

/// Selo com o total de falhas; só aparece quando há alguma. Abre a tabela completa de contadores.
fn counters_chip(ui: &mut Ui, counters: &Counters) {
    let total = counters.total();
    let word = if total == 1 { "falha" } else { "falhas" };
    let text = format!("{total} {word}");
    let response = widgets::chip_button(ui, (ph::WARNING, &text), WARN, alpha(WARN, 0.14), 22.0);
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
                ui.label(theme::body(row.label)).on_hover_text(row.hint);
                let ink = if row.value == 0 || !row.failure {
                    INK_DIM
                } else {
                    WARN
                };
                ui.label(
                    RichText::new(row.value.to_string())
                        .font(theme::f_body())
                        .color(ink),
                );
                ui.end_row();
            }
        });
}

/// Confirmação ou erro discreto, no centro de baixo, acima da barra de estado.
pub fn toast(app: &App, ctx: &Context) {
    let Some(toast) = &app.toast else { return };
    let (glyph, ink) = match toast.kind {
        ToastKind::Ok => (ph::CHECK_CIRCLE, LIVE),
        ToastKind::Error => (ph::WARNING_CIRCLE, MUTE),
    };
    Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -(BAR_HEIGHT + 16.0)))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::DESK_HI)
                .stroke(Stroke::new(1.0, RULE))
                .corner_radius(egui::CornerRadius::same(theme::R_CONTROL))
                .inner_margin(Margin::symmetric(16, 10))
                .shadow(ctx.global_style().visuals.popup_shadow)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(theme::icon(glyph, 18.0, ink));
                        ui.label(theme::body(&toast.text));
                    });
                });
        });
}
