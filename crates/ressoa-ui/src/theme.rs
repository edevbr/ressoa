//! Tema escuro sóbrio com uma cor de destaque (âmbar, a luz de um VU), tipografia Segoe UI do sistema e ícones Phosphor.

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText,
    Stroke, Style, TextStyle,
};
use std::collections::BTreeMap;

/// Grade de espaçamento em pixels lógicos.
pub const GRID: f32 = 8.0;
pub const RADIUS: u8 = 8;
pub const RADIUS_SM: u8 = 6;

pub const BG: Color32 = Color32::from_rgb(0x1A, 0x1D, 0x22);
pub const PANEL: Color32 = Color32::from_rgb(0x23, 0x27, 0x2E);
pub const RAISED: Color32 = Color32::from_rgb(0x2C, 0x32, 0x3B);
pub const RAISED_HOVER: Color32 = Color32::from_rgb(0x36, 0x3D, 0x48);
pub const INPUT: Color32 = Color32::from_rgb(0x15, 0x18, 0x1C);
pub const LINE: Color32 = Color32::from_rgb(0x3A, 0x41, 0x4C);
pub const LINE_SOFT: Color32 = Color32::from_rgb(0x2E, 0x34, 0x3D);
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xEA, 0xED);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0xA0, 0xA8, 0xB3);
pub const TEXT_OFF: Color32 = Color32::from_rgb(0x6F, 0x78, 0x85);
pub const ACCENT: Color32 = Color32::from_rgb(0xF5, 0xA5, 0x24);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x8A, 0x5F, 0x16);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x1A, 0x1D, 0x22);
pub const DANGER: Color32 = Color32::from_rgb(0xE5, 0x58, 0x4F);
pub const OK: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);

pub const BOLD: &str = "bold";

fn system_font(file: &str) -> Option<Vec<u8>> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::fs::read(std::path::Path::new(&windir).join("Fonts").join(file)).ok()
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    if let Some(bytes) = system_font("segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".into(), FontData::from_owned(bytes).into());
        if let Some(stack) = fonts.families.get_mut(&FontFamily::Proportional) {
            stack.insert(0, "segoe".into());
        }
    }
    let mut bold: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(bytes) = system_font("segoeuib.ttf") {
        fonts
            .font_data
            .insert("segoe-bold".into(), FontData::from_owned(bytes).into());
        bold.insert(0, "segoe-bold".into());
    }
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    fonts
}

fn bold_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    BTreeMap::from([
        (TextStyle::Heading, bold_id(20.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ])
}

fn widget_colors(v: &mut egui::Visuals) {
    let radius = CornerRadius::same(RADIUS_SM);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE_SOFT);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.bg_fill = RAISED;
    w.inactive.weak_bg_fill = RAISED;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.bg_fill = RAISED_HOVER;
    w.hovered.weak_bg_fill = RAISED_HOVER;
    w.hovered.bg_stroke = Stroke::new(1.0, LINE);
    w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.active.bg_fill = ACCENT_DIM;
    w.active.weak_bg_fill = ACCENT_DIM;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.open = w.hovered;
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
}

fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(RADIUS);
    v.menu_corner_radius = CornerRadius::same(RADIUS_SM);
    v.extreme_bg_color = INPUT;
    v.faint_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 6);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = ACCENT;
    v.error_fg_color = DANGER;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(0xF5, 0xA5, 0x24, 70);
    v.selection.stroke = Stroke::new(1.5, ACCENT);
    v.window_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    v.popup_shadow = v.window_shadow;
    v.slider_trailing_fill = true;
    widget_colors(&mut v);
    v
}

fn apply_style(style: &mut Style) {
    style.visuals = visuals();
    style.text_styles = text_styles();
    style.spacing.item_spacing = egui::vec2(GRID, GRID);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(32.0, 32.0);
    style.spacing.slider_width = 160.0;
    style.spacing.slider_rail_height = 6.0;
    style.spacing.combo_width = 120.0;
    style.spacing.menu_margin = egui::Margin::same(8);
    style.animation_time = 0.12;
}

/// Fontes, estilo e carregadores de imagem. Chamar uma vez na criação da janela.
pub fn install(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(apply_style);
    egui_extras::install_image_loaders(ctx);
}

/// Texto em negrito.
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(BOLD.into()))
}

/// Título de seção.
pub fn title(text: impl Into<String>) -> RichText {
    strong(text).size(16.0)
}

/// Texto secundário.
pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text).color(TEXT_DIM)
}

/// Texto pequeno e secundário.
pub fn caption(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.0).color(TEXT_DIM)
}

/// Ícone Phosphor com tamanho próprio.
pub fn icon(glyph: &str, size: f32) -> RichText {
    RichText::new(glyph).size(size)
}

/// Quadro de painel com fundo e borda discreta.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE_SOFT))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(16))
}
