//! Barra superior de 52 px: marca, abas só com texto e o selo de proteção do compartilhamento de tela.

use crate::app::{App, Tab};
use crate::theme::{self, alpha, DESK_HI, INK, INK_DIM, RULE_SOFT, WARN};
use crate::widgets;
use egui::{
    pos2, vec2, Color32, CornerRadius, Rect, Response, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, WidgetInfo,
};
use egui_phosphor::regular as ph;

const PAD: f32 = 16.0;
const TAB_PAD: f32 = 16.0;
const ICON: f32 = 24.0;
const ICON_PIXELS: u32 = 64;

pub const SHIELD_TIP: &str =
    "Com a proteção, quem assiste ao seu compartilhamento de tela não ouve as vozes da chamada.";

/// Textura do ícone do app para a marca da barra.
pub fn brand_texture(ctx: &egui::Context) -> TextureHandle {
    let rgba = crate::icon_pixels::render(ICON_PIXELS);
    let size = [ICON_PIXELS as usize; 2];
    ctx.load_texture(
        "brand",
        egui::ColorImage::from_rgba_unmultiplied(size, &rgba),
        TextureOptions::LINEAR,
    )
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let bar = ui.max_rect();
    ui.painter().hline(
        bar.x_range(),
        bar.bottom() - 0.5,
        Stroke::new(1.0, RULE_SOFT),
    );
    let after_brand = brand(app, ui, bar);
    tabs(app, ui, bar, after_brand);
    shield(app, ui, bar);
}

/// Desenha o ícone e o nome; devolve o x onde a marca termina.
fn brand(app: &App, ui: &Ui, bar: Rect) -> f32 {
    let icon = Rect::from_min_size(
        pos2(bar.left() + PAD, bar.center().y - ICON / 2.0),
        vec2(ICON, ICON),
    );
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(app.brand.id(), icon, uv, Color32::WHITE);
    let galley = ui
        .painter()
        .layout_no_wrap("Ressoa".to_owned(), theme::f_brand(), INK);
    let x = icon.right() + 10.0;
    let y = bar.center().y - galley.size().y / 2.0 - 1.0;
    let end = x + galley.size().x;
    ui.painter().galley(pos2(x, y), galley, INK);
    end
}

fn tabs(app: &mut App, ui: &mut Ui, bar: Rect, start: f32) {
    let mut x = start + 32.0;
    for tab in Tab::ALL {
        let galley = ui
            .painter()
            .layout_no_wrap(tab.label().to_owned(), theme::f_tab(), INK);
        let width = galley.size().x + 2.0 * TAB_PAD;
        let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        let response = ui.interact(
            rect,
            ui.scope_id().with(("tab", tab as usize)),
            Sense::click(),
        );
        let selected = app.tab == tab;
        let ink = if selected || response.hovered() {
            INK
        } else {
            INK_DIM
        };
        let pos = pos2(
            rect.left() + TAB_PAD,
            rect.center().y - galley.size().y / 2.0 - 1.0,
        );
        ui.painter().galley(pos, galley, ink);
        paint_tab_extras(ui, rect, &response, selected);
        let name = tab.label().to_owned();
        response.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, selected, &name));
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            app.go(tab);
        }
        x += width;
    }
}

fn paint_tab_extras(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    if selected {
        let line = Rect::from_min_max(
            pos2(rect.left() + TAB_PAD, rect.bottom() - 2.0),
            pos2(rect.right() - TAB_PAD, rect.bottom()),
        );
        ui.painter().rect_filled(line, CornerRadius::ZERO, INK);
    }
    if response.has_focus() {
        let ring = rect.shrink2(vec2(4.0, 10.0));
        ui.painter().rect_stroke(
            ring,
            CornerRadius::same(theme::R_CONTROL),
            Stroke::new(1.5, INK),
            egui::StrokeKind::Outside,
        );
    }
}

/// Selo de proteção no canto direito; o clique leva para Dispositivos.
fn shield(app: &mut App, ui: &mut Ui, bar: Rect) {
    let protected = app.protected();
    let (glyph, text, ink, fill) = if protected {
        (ph::SHIELD_CHECK, "Compartilhamento protegido", INK, DESK_HI)
    } else {
        (
            ph::SHIELD_WARNING,
            "Compartilhamento sem proteção",
            WARN,
            alpha(WARN, 0.14),
        )
    };
    let area = Rect::from_min_max(
        pos2(bar.left(), bar.top()),
        pos2(bar.right() - PAD, bar.bottom()),
    );
    let clicked = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                widgets::chip_button(ui, (glyph, text), ink, fill, 28.0)
                    .on_hover_text(SHIELD_TIP)
                    .clicked()
            },
        )
        .inner;
    if clicked {
        app.go(Tab::Devices);
    }
}
