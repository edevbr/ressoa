//! Presets: grade virtualizada de cartões com imagem do jogo, busca, filtro por canal e destaque do preset aplicado.

use crate::app::App;
use crate::cards;
use crate::theme::{self, ACCENT, LINE, LINE_SOFT, ON_ACCENT, PANEL, TEXT, TEXT_DIM};
use crate::widgets;
use egui::load::TexturePoll;
use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align2, Color32, Context, CornerRadius, FontId, Margin, Rect, Response, ScrollArea,
    Sense, Sides, SizeHint, Stroke, StrokeKind, TextEdit, TextureOptions, Ui,
};
use egui_phosphor::regular as ph;
use ressoa_config::presets::Library;
use ressoa_config::{paths, ChannelId, Preset};
use std::collections::HashMap;
use std::path::Path;

const MIN_CARD_WIDTH: f32 = 200.0;
const TEXT_AREA_HEIGHT: f32 = 52.0;
/// Imagens mantidas na memória além das visíveis; as mais antigas são descartadas.
const MAX_LOADED_IMAGES: usize = 48;

/// Dados de apresentação de um preset da biblioteca (mesmo índice de `Library::presets`).
pub struct CardInfo {
    pub name: String,
    pub uri: Option<String>,
    pub initials: String,
    pub fill: Color32,
    pub ink: Color32,
    pub folded: String,
}

pub struct PresetsState {
    pub library: Option<Library>,
    pub cards: Vec<CardInfo>,
    pub channel: ChannelId,
    pub query: String,
    filtered: Vec<usize>,
    filter_key: Option<(ChannelId, String)>,
    shown: HashMap<String, u64>,
    frame: u64,
}

impl Default for PresetsState {
    fn default() -> Self {
        PresetsState {
            library: None,
            cards: Vec::new(),
            channel: ChannelId::Game,
            query: String::new(),
            filtered: Vec::new(),
            filter_key: None,
            shown: HashMap::new(),
            frame: 0,
        }
    }
}

fn image_uri(assets: &Path, preset: &Preset) -> Option<String> {
    if preset.image.is_empty() {
        return None;
    }
    let path = assets.join(&preset.image);
    path.is_file()
        .then(|| format!("file:///{}", path.to_string_lossy().replace('\\', "/")))
}

fn card_info(assets: &Path, preset: &Preset) -> CardInfo {
    CardInfo {
        name: preset.name.clone(),
        uri: image_uri(assets, preset),
        initials: cards::initials(&preset.name),
        fill: cards::card_fill(&preset.name),
        ink: cards::card_ink(&preset.name),
        folded: cards::fold(&preset.name),
    }
}

/// Endereços para descartar: os fora de uso neste quadro, do mais antigo para o mais novo, até caber em `max`.
pub fn eviction_list(shown: &HashMap<String, u64>, frame: u64, max: usize) -> Vec<String> {
    let excess = shown.len().saturating_sub(max);
    let mut idle: Vec<(&String, u64)> = shown
        .iter()
        .filter(|(_, &f)| f != frame)
        .map(|(u, &f)| (u, f))
        .collect();
    idle.sort_by_key(|&(_, f)| f);
    idle.into_iter()
        .take(excess)
        .map(|(u, _)| u.clone())
        .collect()
}

impl PresetsState {
    pub fn reload(&mut self) {
        let assets = paths::assets_dir();
        let library = Library::load(&assets, &paths::user_presets_file());
        self.cards = library
            .presets
            .iter()
            .map(|p| card_info(&assets, p))
            .collect();
        self.library = Some(library);
        self.filter_key = None;
    }

    fn refilter(&mut self) {
        let key = (self.channel, self.query.clone());
        if self.filter_key.as_ref() == Some(&key) {
            return;
        }
        let query = cards::fold(&self.query);
        let Some(library) = &self.library else { return };
        self.filtered = library
            .presets
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                p.channel == self.channel && cards::matches_query(&self.cards[*i].folded, &query)
            })
            .map(|(i, _)| i)
            .collect();
        self.filter_key = Some(key);
    }

    /// Solta as imagens carregadas (ao sair da aba), para devolver memória.
    pub fn release_images(&mut self, ctx: &Context) {
        for uri in self.shown.keys() {
            ctx.forget_image(uri);
        }
        self.shown.clear();
    }

    pub fn has_images(&self) -> bool {
        !self.shown.is_empty()
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    app.ensure_library();
    toolbar(app, ui);
    app.presets.refilter();
    ui.add_space(4.0);
    if app.presets.filtered.is_empty() {
        empty_state(app, ui);
        return;
    }
    grid(app, ui);
}

fn channel_items() -> [(&'static str, &'static str); 4] {
    [
        (ph::GAME_CONTROLLER, ChannelId::Game.label()),
        (ph::CHATS_CIRCLE, ChannelId::Chat.label()),
        (ph::MUSIC_NOTES, ChannelId::Media.label()),
        (ph::PLUGS, ChannelId::Aux.label()),
    ]
}

fn toolbar(app: &mut App, ui: &mut Ui) {
    let current = app.presets.channel;
    let total = app.presets.filtered.len();
    let query = &mut app.presets.query;
    let mut pick = None;
    Sides::new().height(40.0).show(
        ui,
        |ui| {
            pick = widgets::segmented(ui, &channel_items(), current as usize)
                .map(|i| ChannelId::ALL[i])
        },
        |ui| {
            ui.add(
                TextEdit::singleline(query)
                    .hint_text("Buscar preset")
                    .desired_width(240.0)
                    .margin(Margin::symmetric(10, 8)),
            );
            ui.label(theme::icon(ph::MAGNIFYING_GLASS, 16.0).color(TEXT_DIM));
            let word = if total == 1 { "preset" } else { "presets" };
            ui.label(theme::caption(format!("{total} {word}")));
        },
    );
    if let Some(channel) = pick {
        app.presets.channel = channel;
    }
}

fn empty_state(app: &App, ui: &mut Ui) {
    let searching = !app.presets.query.trim().is_empty();
    ui.add_space(64.0);
    ui.vertical_centered(|ui| {
        ui.label(theme::icon(ph::MAGNIFYING_GLASS, 32.0).color(TEXT_DIM));
        if searching {
            ui.label(theme::strong(format!(
                "Nenhum preset encontrado para \"{}\"",
                app.presets.query.trim()
            )));
            ui.label(theme::dim("Apague parte da busca ou escolha outro canal."));
        } else {
            ui.label(theme::strong(format!(
                "O canal {} ainda não tem presets",
                app.presets.channel.label()
            )));
            ui.label(theme::dim(
                "Ajuste o equalizador e use Salvar como preset para criar o primeiro.",
            ));
        }
    });
}

fn grid(app: &mut App, ui: &mut Ui) {
    let gap = 16.0;
    let width = ui.available_width() - ui.spacing().scroll.allocated_width();
    let cols = (((width + gap) / (MIN_CARD_WIDTH + gap)).floor() as usize).max(1);
    let card_w = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
    let img_h = (card_w * 9.0 / 16.0).floor();
    let size = vec2(card_w, img_h + TEXT_AREA_HEIGHT);
    let channel = app.presets.channel;
    let applied = app.cfg.channels.get(channel).preset.clone();
    let ctx = ui.ctx().clone();
    let PresetsState {
        cards,
        filtered,
        shown,
        frame,
        ..
    } = &mut app.presets;
    *frame += 1;
    let current = *frame;
    let rows = filtered.len().div_ceil(cols);
    let mut clicked = None;
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, size.y, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    for &index in filtered.iter().skip(row * cols).take(cols) {
                        let info = &cards[index];
                        let view = CardView {
                            info,
                            size,
                            img_h,
                            applied: info.name == applied,
                            channel,
                        };
                        let response = paint_card(ui, &ctx, &view, shown, current);
                        if response.clicked() {
                            clicked = Some(index);
                        }
                    }
                });
            }
        });
    for uri in eviction_list(shown, current, MAX_LOADED_IMAGES) {
        ctx.forget_image(&uri);
        shown.remove(&uri);
    }
    if let Some(index) = clicked {
        app.apply_preset(index);
    }
}

struct CardView<'a> {
    info: &'a CardInfo,
    size: egui::Vec2,
    img_h: f32,
    applied: bool,
    channel: ChannelId,
}

fn top_corners() -> CornerRadius {
    CornerRadius {
        nw: theme::RADIUS,
        ne: theme::RADIUS,
        sw: 0,
        se: 0,
    }
}

/// Retângulo de textura (0..1) que preenche `target` cortando o excesso, centralizado.
pub fn cover_uv(image: egui::Vec2, target: egui::Vec2) -> Rect {
    let (ia, ta) = (image.x / image.y, target.x / target.y);
    let (fx, fy) = if ia > ta {
        (ta / ia, 1.0)
    } else {
        (1.0, ia / ta)
    };
    Rect::from_min_max(
        pos2((1.0 - fx) / 2.0, (1.0 - fy) / 2.0),
        pos2((1.0 + fx) / 2.0, (1.0 + fy) / 2.0),
    )
}

fn paint_image(
    ui: &Ui,
    ctx: &Context,
    info: &CardInfo,
    rect: Rect,
    shown: &mut HashMap<String, u64>,
    frame: u64,
) -> bool {
    let Some(uri) = info.uri.as_deref() else {
        return false;
    };
    shown.insert(uri.to_owned(), frame);
    match ctx.try_load_texture(uri, TextureOptions::LINEAR, SizeHint::default()) {
        Ok(TexturePoll::Ready { texture }) => {
            let uv = cover_uv(texture.size, rect.size());
            egui::Image::from_texture(texture)
                .uv(uv)
                .corner_radius(top_corners())
                .paint_at(ui, rect);
            true
        }
        Ok(TexturePoll::Pending { .. }) => {
            ui.painter()
                .rect_filled(rect, top_corners(), PANEL.gamma_multiply(0.6));
            true
        }
        Err(_) => false,
    }
}

fn paint_placeholder(ui: &Ui, info: &CardInfo, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, top_corners(), info.fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        &info.initials,
        FontId::proportional((rect.height() * 0.38).clamp(20.0, 44.0)),
        info.ink,
    );
}

fn paint_applied_chip(ui: &Ui, rect: Rect) {
    let galley = ui.painter().layout_no_wrap(
        format!("{}  Aplicado", ph::CHECK),
        FontId::proportional(12.0),
        ON_ACCENT,
    );
    let chip = Rect::from_min_size(rect.min + vec2(8.0, 8.0), galley.size() + vec2(16.0, 6.0));
    ui.painter()
        .rect_filled(chip, CornerRadius::same(10), ACCENT);
    ui.painter()
        .galley(chip.min + vec2(8.0, 3.0), galley, ON_ACCENT);
}

fn paint_name(ui: &Ui, text: &str, rect: Rect) {
    let mut job = LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(13.0),
        TEXT,
        rect.width(),
    );
    job.wrap.max_rows = 2;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(rect.left(), y), galley, TEXT);
}

fn paint_card(
    ui: &mut Ui,
    ctx: &Context,
    view: &CardView<'_>,
    shown: &mut HashMap<String, u64>,
    frame: u64,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(view.size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = CornerRadius::same(theme::RADIUS);
    let border = match (view.applied, response.hovered() || response.has_focus()) {
        (true, _) => Stroke::new(2.0, ACCENT),
        (false, true) => Stroke::new(1.0, LINE),
        (false, false) => Stroke::new(1.0, LINE_SOFT),
    };
    ui.painter().rect_filled(rect, radius, PANEL);
    let image_rect = Rect::from_min_size(rect.min, vec2(rect.width(), view.img_h));
    if !paint_image(ui, ctx, view.info, image_rect, shown, frame) {
        paint_placeholder(ui, view.info, image_rect);
    }
    if view.applied {
        paint_applied_chip(ui, image_rect);
    }
    let text_rect = Rect::from_min_max(
        pos2(rect.left() + 12.0, image_rect.bottom() + 4.0),
        pos2(rect.right() - 12.0, rect.bottom() - 4.0),
    );
    paint_name(ui, &view.info.name, text_rect);
    ui.painter()
        .rect_stroke(rect, radius, border, StrokeKind::Inside);
    let tip = format!(
        "{}\nClique para aplicar ao canal {}",
        view.info.name,
        view.channel.label()
    );
    response
        .on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_uv_crops_the_longer_axis() {
        let wide = cover_uv(vec2(200.0, 100.0), vec2(100.0, 100.0));
        assert!((wide.width() - 0.5).abs() < 1e-5 && (wide.height() - 1.0).abs() < 1e-5);
        let tall = cover_uv(vec2(100.0, 200.0), vec2(100.0, 100.0));
        assert!((tall.height() - 0.5).abs() < 1e-5 && (tall.width() - 1.0).abs() < 1e-5);
        let same = cover_uv(vec2(160.0, 90.0), vec2(320.0, 180.0));
        assert!((same.width() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn eviction_keeps_visible_and_newest() {
        let shown: HashMap<String, u64> = [("a", 1), ("b", 2), ("c", 3), ("d", 9)]
            .iter()
            .map(|(u, f)| (u.to_string(), *f))
            .collect();
        let mut out = eviction_list(&shown, 9, 2);
        out.sort();
        assert_eq!(out, ["a", "b"]);
        assert!(eviction_list(&shown, 9, 4).is_empty());
        assert!(!eviction_list(&shown, 9, 0).contains(&"d".to_owned()));
    }

    #[test]
    fn card_info_without_image_has_no_uri() {
        let preset = Preset {
            name: "Valorant Pro".into(),
            channel: ChannelId::Game,
            image: String::new(),
            game_ids: Vec::new(),
            sound: ressoa_config::Sound::flat(),
        };
        let info = card_info(Path::new("."), &preset);
        assert!(info.uri.is_none());
        assert_eq!(info.initials, "VP");
        assert_eq!(info.folded, "valorant pro");
    }
}
