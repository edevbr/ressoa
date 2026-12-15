//! Barra de estado de 30 px: motor, fone em uso, atraso, "Latência alvo" (abre o ajuste), falhas (abre a tabela de
//! contadores) e o botão de ligar ou desligar o motor; mais o aviso discreto de confirmação.

use crate::app::{App, ToastKind};
use crate::audio::pick;
use crate::engine::{Counters, EngineView, STATE_DEGRADED, STATE_RUNNING};
use crate::fmt;
use crate::hslider::{self, HSlider};
use crate::theme::{self, alpha, DESK_HI, INK, INK_DIM, LIVE, MUTE, RULE, RULE_SOFT, WARN};
use crate::widgets::{self, Tone};
use egui::{
    vec2, Align, Align2, Area, Color32, Context, DragValue, Frame, Id, Layout, Margin, Order,
    Popup, PopupCloseBehavior, RectAlign, RichText, Stroke, Ui, UiBuilder,
};
use egui_phosphor::regular as ph;

pub const BAR_HEIGHT: f32 = 30.0;
const PAD: f32 = 14.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let bar = ui.max_rect();
    ui.painter()
        .hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0, RULE_SOFT));
    let inner = bar.shrink2(vec2(PAD, 0.0));
    let mut toggle = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| toggle = right(app, ui),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| left(app, ui),
    );
    if toggle {
        match &app.engine {
            Some(_) => app.stop_engine(),
            None => app.start_engine(),
        }
    }
}

/// Itens da direita: o botão de ligar ou desligar e, só com falhas, o selo de falhas. Retorna `true` se o botão foi clicado.
fn right(app: &App, ui: &mut Ui) -> bool {
    let busy = app.engine_busy();
    let running = app.engine.is_some();
    let clicked = if running {
        ui.add_enabled_ui(!busy, |ui| {
            widgets::icon_button(ui, ph::POWER, "Desligar motor", 24.0)
        })
        .inner
        .clicked()
    } else {
        widgets::button_small(ui, Tone::Primary, Some(ph::POWER), "Ligar o motor").clicked()
    };
    if let Some(view) = app.engine.as_ref().filter(|v| v.counters.total() > 0) {
        counters_chip(ui, &view.counters);
    }
    clicked && !busy
}

fn state_color(view: Option<&EngineView>) -> Color32 {
    match view.map(|v| v.state) {
        None => MUTE,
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

fn left(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.x = 20.0;
    let view = app.engine.as_ref();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        widgets::status_dot(ui, state_color(view));
        let running = view.is_some_and(|v| v.state == STATE_RUNNING || v.state == STATE_DEGRADED);
        let ink = if running || view.is_none() {
            INK
        } else {
            INK_DIM
        };
        ui.label(
            RichText::new(state_text(view))
                .font(theme::f_button())
                .color(ink),
        );
    });
    let output = output_name(app);
    if !output.is_empty() {
        ui.label(status_text(&output, INK_DIM));
    }
    if let Some(view) = app.engine.as_ref().filter(|v| v.latency_ms > 0.0) {
        let text = format!(
            "Atraso interno agora: {} ms",
            fmt::dec(f64::from(view.latency_ms), 1)
        );
        ui.label(status_text(&text, INK_DIM));
    }
    latency_button(app, ui);
    if let Some(view) = app.engine.as_ref().filter(|v| !v.message.is_empty()) {
        ui.label(status_text(&view.message, WARN));
    }
    let driver_missing = app.engine.as_ref().is_some_and(EngineView::driver_missing);
    if driver_missing
        && widgets::button_small(
            ui,
            Tone::Primary,
            Some(ph::DOWNLOAD_SIMPLE),
            "Instalar o driver do Ressoa",
        )
        .clicked()
    {
        app.install_driver();
    }
}

/// Fone em uso: o que o motor informa; com o motor parado, o primeiro ativo da lista.
fn output_name(app: &App) -> String {
    if let Some(view) = app.engine.as_ref().filter(|v| !v.output.is_empty()) {
        return view.output.clone();
    }
    let outputs = &app.audio.state.devices.outputs;
    pick(outputs, &app.cfg.output.priority).map_or_else(String::new, |e| e.name.clone())
}

/// Botão "Latência alvo: N ms": abre o painel com o ajuste.
fn latency_button(app: &mut App, ui: &mut Ui) {
    let text = format!(
        "Latência alvo: {} ms",
        app.cfg.output.latency_ms.round() as i32
    );
    let response = widgets::chip_button(
        ui,
        (ph::SLIDERS_HORIZONTAL, &text),
        INK_DIM,
        alpha(DESK_HI, 0.8),
        22.0,
    );
    Popup::from_toggle_button_response(&response)
        .align(RectAlign::TOP_START)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| latency_panel(app, ui));
}

fn latency_panel(app: &mut App, ui: &mut Ui) {
    ui.set_width(300.0);
    ui.label(theme::title("Latência alvo"));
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

/// Selo com o total de falhas; só aparece quando há alguma. Abre a tabela completa de contadores.
fn counters_chip(ui: &mut Ui, counters: &Counters) {
    let total = counters.total();
    let word = if total == 1 { "falha" } else { "falhas" };
    let text = format!("{total} {word}");
    let response = widgets::chip_button(ui, (ph::WARNING, &text), WARN, alpha(WARN, 0.14), 22.0);
    let response = response.on_hover_text("Contadores de falhas do motor");
    Popup::from_toggle_button_response(&response)
        .align(RectAlign::TOP_END)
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
