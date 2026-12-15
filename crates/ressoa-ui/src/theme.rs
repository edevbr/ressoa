//! Tokens visuais do Ressoa: superfícies de grafite, tinta de giz, uma cor por canal (como as tampas de fader de uma
//! mesa de som), tipografia Barlow embutida e ícones Phosphor.

use crate::audio::Slot;
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText,
    Stroke, Style, TextStyle,
};
use ressoa_config::ChannelId;
use std::collections::BTreeMap;
use std::sync::Arc;

// Superfícies.
pub const BASE: Color32 = Color32::from_rgb(0x1F, 0x22, 0x26);
pub const DESK: Color32 = Color32::from_rgb(0x28, 0x2C, 0x31);
pub const DESK_HI: Color32 = Color32::from_rgb(0x31, 0x36, 0x3C);
pub const DESK_HOVER: Color32 = Color32::from_rgb(0x3A, 0x40, 0x47);
pub const SLOT: Color32 = Color32::from_rgb(0x14, 0x16, 0x19);
pub const RULE: Color32 = Color32::from_rgb(0x3B, 0x40, 0x47);
pub const RULE_SOFT: Color32 = Color32::from_rgb(0x30, 0x34, 0x3A);
// Tinta.
pub const INK: Color32 = Color32::from_rgb(0xEC, 0xE8, 0xE0);
pub const INK_DIM: Color32 = Color32::from_rgb(0xA5, 0xA8, 0xAD);
pub const INK_OFF: Color32 = Color32::from_rgb(0x6C, 0x71, 0x78);

// Cor de cada canal. O Fone (mestre) usa o giz.
pub const GAME: Color32 = Color32::from_rgb(0x66, 0xC5, 0x9E);
pub const CHAT: Color32 = Color32::from_rgb(0x74, 0xA8, 0xE8);
pub const MEDIA: Color32 = Color32::from_rgb(0xB4, 0x97, 0xE8);
pub const AUX: Color32 = Color32::from_rgb(0xE3, 0xB8, 0x5C);
pub const MIC: Color32 = Color32::from_rgb(0xE6, 0x9C, 0xC2);

// Semânticas.
pub const MUTE: Color32 = Color32::from_rgb(0xE5, 0x48, 0x4D);
pub const LIVE: Color32 = Color32::from_rgb(0x4F, 0xBF, 0x85);
pub const WARN: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x4B);
/// Cabo sem sinal (motor parado ou canal desligado).
pub const CABLE_OFF: Color32 = Color32::from_rgb(0x34, 0x39, 0x40);
/// Cor de alerta do cabo da transmissão de tela e do aviso de proteção.
pub const ALERT: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x6B);

// Raios: mesa e painel, controles, tampa do fader.
pub const R_DESK: u8 = 10;
pub const R_CONTROL: u8 = 6;
pub const R_CAP: u8 = 3;

// Famílias de fonte (além da Proporcional, que é a Barlow Regular).
const MEDIUM: &str = "barlow-medium";
const SEMIBOLD: &str = "barlow-semibold";
const COND_MEDIUM: &str = "barlow-cond-medium";
const COND_SEMIBOLD: &str = "barlow-cond-semibold";

pub fn color_of_channel(ch: ChannelId) -> Color32 {
    match ch {
        ChannelId::Game => GAME,
        ChannelId::Chat => CHAT,
        ChannelId::Media => MEDIA,
        ChannelId::Aux => AUX,
    }
}

pub fn color_of_slot(slot: Slot) -> Color32 {
    match slot {
        Slot::Game => GAME,
        Slot::Chat => CHAT,
        Slot::Media => MEDIA,
        Slot::Aux => AUX,
        Slot::Mic => MIC,
        Slot::Master => INK,
    }
}

/// A cor com opacidade `a` (0..1), sem alterar os canais de cor.
pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Mistura linear de `a` para `b`, com `t` de 0 a 1.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

pub fn lighten(c: Color32, t: f32) -> Color32 {
    mix(c, Color32::WHITE, t)
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

fn font_data(bytes: &'static [u8]) -> Arc<FontData> {
    Arc::new(FontData::from_static(bytes))
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    let faces: [(&str, &'static [u8]); 5] = [
        (
            "barlow-regular",
            include_bytes!("../fonts/Barlow-Regular.ttf"),
        ),
        (MEDIUM, include_bytes!("../fonts/Barlow-Medium.ttf")),
        (SEMIBOLD, include_bytes!("../fonts/Barlow-SemiBold.ttf")),
        (
            COND_MEDIUM,
            include_bytes!("../fonts/BarlowSemiCondensed-Medium.ttf"),
        ),
        (
            COND_SEMIBOLD,
            include_bytes!("../fonts/BarlowSemiCondensed-SemiBold.ttf"),
        ),
    ];
    for (name, bytes) in faces {
        fonts.font_data.insert(name.into(), font_data(bytes));
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, vec!["barlow-regular".into()]);
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for name in [MEDIUM, SEMIBOLD, COND_MEDIUM, COND_SEMIBOLD] {
        let mut stack = fallback.clone();
        stack[0] = name.into();
        fonts.families.insert(family(name), stack);
    }
    fonts
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    BTreeMap::from([
        (TextStyle::Heading, FontId::new(16.0, family(SEMIBOLD))),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::new(14.0, family(MEDIUM))),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ])
}

fn widget_colors(v: &mut egui::Visuals) {
    let radius = CornerRadius::same(R_CONTROL);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = DESK;
    w.noninteractive.weak_bg_fill = DESK;
    w.noninteractive.bg_stroke = Stroke::new(1.0, RULE_SOFT);
    w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    w.inactive.bg_fill = DESK_HI;
    w.inactive.weak_bg_fill = DESK_HI;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, INK);
    w.hovered.bg_fill = DESK_HOVER;
    w.hovered.weak_bg_fill = DESK_HOVER;
    w.hovered.bg_stroke = Stroke::new(1.0, RULE);
    w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.active.bg_fill = DESK_HOVER;
    w.active.weak_bg_fill = DESK_HOVER;
    w.active.bg_stroke = Stroke::new(1.0, INK_DIM);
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
    v.panel_fill = BASE;
    v.window_fill = DESK;
    v.window_stroke = Stroke::new(1.0, RULE);
    v.window_corner_radius = CornerRadius::same(R_DESK);
    v.menu_corner_radius = CornerRadius::same(R_CONTROL);
    v.extreme_bg_color = SLOT;
    v.faint_bg_color = alpha(Color32::WHITE, 0.025);
    v.hyperlink_color = INK;
    v.warn_fg_color = WARN;
    v.error_fg_color = MUTE;
    v.selection.bg_fill = alpha(INK, 0.22);
    v.selection.stroke = Stroke::new(1.0, INK);
    // Sombra só em pop-ups (menus, combos); janelas e painéis não têm.
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    v.slider_trailing_fill = false;
    widget_colors(&mut v);
    v
}

fn apply_style(style: &mut Style) {
    style.visuals = visuals();
    style.text_styles = text_styles();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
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

// Fontes por papel, no formato `FontId` (para pintar direto) e `RichText` (para widgets).

pub fn f_title() -> FontId {
    FontId::new(16.0, family(SEMIBOLD))
}

pub fn f_body() -> FontId {
    FontId::proportional(14.0)
}

pub fn f_button() -> FontId {
    FontId::new(14.0, family(MEDIUM))
}

pub fn f_small() -> FontId {
    FontId::proportional(12.0)
}

/// Nome de preset ou de dispositivo na faixa.
pub fn f_lane_item() -> FontId {
    FontId::new(13.0, family(COND_MEDIUM))
}

/// Escala do fader.
pub fn f_scale() -> FontId {
    FontId::new(11.0, family(COND_MEDIUM))
}

/// Texto de selos e chips clicáveis.
pub fn f_chip() -> FontId {
    FontId::new(13.0, family(MEDIUM))
}

/// Texto da barra de estado.
pub fn f_status() -> FontId {
    FontId::proportional(13.0)
}

pub fn f_card_name() -> FontId {
    FontId::new(14.0, family(MEDIUM))
}

pub fn f_card_initials() -> FontId {
    FontId::new(40.0, family(SEMIBOLD))
}

/// Nome de canal ou de bloco no diagrama.
pub fn f_node() -> FontId {
    FontId::new(14.5, family(SEMIBOLD))
}

/// Leitura do volume de um canal no diagrama.
pub fn f_value() -> FontId {
    FontId::new(18.0, family(SEMIBOLD))
}

/// Leitura grande do volume do Fone.
pub fn f_big() -> FontId {
    FontId::new(26.0, family(SEMIBOLD))
}

/// Linhas de apoio dos blocos (dispositivo, apps, texto de ajuda).
pub fn f_note() -> FontId {
    FontId::new(12.0, family(COND_MEDIUM))
}

/// Etiquetas minúsculas: selos, escalas, plaquinhas da cadeia de voz.
pub fn f_micro() -> FontId {
    FontId::new(10.5, family(COND_MEDIUM))
}

/// Palavra de destaque minúscula (o "ChatMix" da pílula).
pub fn f_tag() -> FontId {
    FontId::new(11.0, family(COND_SEMIBOLD))
}

/// Título pequeno dentro de um bloco do diagrama (13 px, seminegrito).
pub fn f_label() -> FontId {
    FontId::new(13.0, family(SEMIBOLD))
}

fn rich(text: impl Into<String>, font: FontId, color: Color32) -> RichText {
    RichText::new(text).font(font).color(color)
}

/// Título de painel.
pub fn title(text: impl Into<String>) -> RichText {
    rich(text, f_title(), INK)
}

/// Texto de corpo na tinta principal.
pub fn body(text: impl Into<String>) -> RichText {
    rich(text, f_body(), INK)
}

/// Texto secundário.
pub fn dim(text: impl Into<String>) -> RichText {
    rich(text, f_body(), INK_DIM)
}

/// Texto pequeno de apoio (dicas, cabeçalhos de tabela).
pub fn caption(text: impl Into<String>) -> RichText {
    rich(text, f_small(), INK_OFF)
}

/// Texto de corpo em seminegrito.
pub fn strong(text: impl Into<String>) -> RichText {
    rich(text, FontId::new(14.0, family(SEMIBOLD)), INK)
}

/// Ícone Phosphor com tamanho e cor próprios.
pub fn icon(glyph: &str, size: f32, color: Color32) -> RichText {
    RichText::new(glyph).size(size).color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_and_alpha_behave() {
        assert_eq!(
            mix(Color32::BLACK, Color32::WHITE, 0.5),
            Color32::from_rgb(128, 128, 128)
        );
        assert_eq!(mix(INK, MUTE, 0.0), INK);
        assert_eq!(alpha(GAME, 0.0).a(), 0);
        assert_eq!(alpha(GAME, 1.0).a(), 255);
        assert!(lighten(GAME, 0.3).g() > GAME.g());
    }

    #[test]
    fn every_slot_has_a_color() {
        assert_eq!(color_of_slot(Slot::Master), INK);
        assert_eq!(color_of_slot(Slot::Mic), MIC);
        assert_eq!(
            color_of_channel(ChannelId::Media),
            color_of_slot(Slot::Media)
        );
    }
}
