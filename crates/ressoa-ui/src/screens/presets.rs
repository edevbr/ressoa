//! Presets: grade virtualizada de cartões com imagem do jogo, busca, filtro por canal e destaque do preset aplicado.
//! A gaveta Presets desenha o cabeçalho (abas de canal com as contagens e a busca) e chama `show_body`.

use crate::app::App;
use crate::capas::{self, Capas};
use crate::cards;
use crate::theme::{self, alpha, color_of_channel, BASE, DESK, INK, INK_OFF, RULE, R_CONTROL};
use egui::load::TexturePoll;
use egui::text::LayoutJob;
use egui::{
    pos2, vec2, Align2, Color32, Context, CornerRadius, FontId, Rect, Response, ScrollArea, Sense,
    SizeHint, Stroke, StrokeKind, TextureOptions, Ui,
};
use egui_phosphor::regular as ph;
use ressoa_config::presets::Library;
use ressoa_config::{paths, ChannelId, Preset};
use std::collections::HashMap;
use std::path::Path;

const MIN_CARD_WIDTH: f32 = 168.0;
const TEXT_AREA_HEIGHT: f32 = 28.0;
/// Altura da imagem em relação à largura do cartão (78 em 168 px).
const IMAGE_RATIO: f32 = 0.46;
/// Imagens mantidas na memória além das visíveis; as mais antigas são descartadas.
const MAX_LOADED_IMAGES: usize = 48;

/// De onde vem a imagem de um preset.
pub enum Cover {
    None,
    /// Arquivo que existe (caminho relativo a `assets/` ou imagem do usuário): o endereço `file:///` dele.
    File(String),
    /// Capa da Steam (`image = "steam:<appid>"`), baixada para o cache quando o cartão precisa dela.
    Steam(u32),
}

impl Cover {
    fn of(assets: &Path, preset: &Preset) -> Cover {
        match capas::steam_appid(&preset.image) {
            Some(appid) => Cover::Steam(appid),
            None => image_uri(assets, preset).map_or(Cover::None, Cover::File),
        }
    }

    /// Endereço da imagem. Uma capa da Steam só tem endereço depois de baixada: até lá é `None` (e o download começa).
    fn uri<'a>(&'a self, capas: &'a mut Capas, ctx: &Context) -> Option<&'a str> {
        match self {
            Cover::None => None,
            Cover::File(uri) => Some(uri),
            Cover::Steam(appid) => capas.uri(ctx, *appid),
        }
    }
}

/// Dados de apresentação de um preset da biblioteca (mesmo índice de `Library::presets`).
pub struct CardInfo {
    pub name: String,
    pub image: Cover,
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
    /// Quantos presets cada canal tem na biblioteca.
    pub counts: [usize; 4],
    filtered: Vec<usize>,
    filter_key: Option<(ChannelId, String)>,
    shown: HashMap<String, u64>,
    /// Capa do preset aplicado em cada canal: o nome procurado e o índice dele na biblioteca, se houver.
    covers: [Option<(String, Option<usize>)>; 4],
    capas: Capas,
    frame: u64,
}

impl Default for PresetsState {
    fn default() -> Self {
        PresetsState {
            library: None,
            cards: Vec::new(),
            channel: ChannelId::Game,
            query: String::new(),
            counts: [0; 4],
            filtered: Vec::new(),
            filter_key: None,
            shown: HashMap::new(),
            covers: Default::default(),
            capas: Capas::default(),
            frame: 0,
        }
    }
}

fn image_uri(assets: &Path, preset: &Preset) -> Option<String> {
    if preset.image.is_empty() {
        return None;
    }
    let path = assets.join(&preset.image);
    path.is_file().then(|| capas::file_uri(&path))
}

fn card_info(assets: &Path, preset: &Preset) -> CardInfo {
    CardInfo {
        name: preset.name.clone(),
        image: Cover::of(assets, preset),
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
        self.counts =
            ChannelId::ALL.map(|ch| library.presets.iter().filter(|p| p.channel == ch).count());
        self.library = Some(library);
        self.filter_key = None;
        self.covers = Default::default();
    }

    /// Endereço da capa do preset `name` do canal, se a biblioteca tem imagem para ele e ela já está disponível.
    pub fn cover(&mut self, ctx: &Context, ch: ChannelId, name: &str) -> Option<&str> {
        let slot = &mut self.covers[ch as usize];
        if slot.as_ref().map(|(n, _)| n.as_str()) != Some(name) {
            let index = self.library.as_ref().and_then(|l| {
                l.presets
                    .iter()
                    .position(|p| p.channel == ch && p.name == name)
            });
            *slot = Some((name.to_owned(), index));
        }
        let index = slot.as_ref().and_then(|(_, index)| *index)?;
        self.cards[index].image.uri(&mut self.capas, ctx)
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

/// Corpo da gaveta: a grade dos presets do canal escolhido, ou o aviso de que não há nenhum.
pub fn show_body(app: &mut App, ui: &mut Ui) {
    app.ensure_library();
    app.presets.refilter();
    if app.presets.filtered.is_empty() {
        empty_state(app, ui);
        return;
    }
    grid(app, ui);
}

fn empty_state(app: &App, ui: &mut Ui) {
    let searching = !app.presets.query.trim().is_empty();
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.label(theme::icon(ph::MAGNIFYING_GLASS, 28.0, INK_OFF));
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
    let gap = 10.0;
    let width = ui.available_width() - ui.spacing().scroll.allocated_width();
    let cols = (((width + gap) / (MIN_CARD_WIDTH + gap)).floor() as usize).max(1);
    let card_w = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
    let img_h = (card_w * IMAGE_RATIO).floor();
    let size = vec2(card_w, img_h + TEXT_AREA_HEIGHT);
    let channel = app.presets.channel;
    let applied = app.cfg.channels.get(channel).preset.clone();
    let ctx = ui.ctx().clone();
    let PresetsState {
        cards,
        filtered,
        shown,
        capas,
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
                        let response = paint_card(ui, &view, shown, capas, current);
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
        nw: R_CONTROL,
        ne: R_CONTROL,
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

/// Pinta a imagem em `rect`, cortando o excesso, com os cantos dados. Devolve `false` quando a imagem não existe
/// (o chamador pinta outra coisa); enquanto carrega, pinta um fundo discreto.
pub fn paint_cover(ui: &Ui, uri: &str, rect: Rect, corners: CornerRadius) -> bool {
    match ui
        .ctx()
        .try_load_texture(uri, TextureOptions::LINEAR, SizeHint::default())
    {
        Ok(TexturePoll::Ready { texture }) => {
            let uv = cover_uv(texture.size, rect.size());
            egui::Image::from_texture(texture)
                .uv(uv)
                .corner_radius(corners)
                .paint_at(ui, rect);
            true
        }
        Ok(TexturePoll::Pending { .. }) => {
            ui.painter().rect_filled(rect, corners, alpha(INK, 0.06));
            true
        }
        Err(_) => false,
    }
}

fn paint_image(
    ui: &Ui,
    info: &CardInfo,
    rect: Rect,
    shown: &mut HashMap<String, u64>,
    capas: &mut Capas,
    frame: u64,
) -> bool {
    let Some(uri) = info.image.uri(capas, ui.ctx()) else {
        return false;
    };
    shown.insert(uri.to_owned(), frame);
    paint_cover(ui, uri, rect, top_corners())
}

fn paint_placeholder(ui: &Ui, info: &CardInfo, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, top_corners(), info.fill);
    let font = FontId {
        size: (rect.height() * 0.42).clamp(22.0, 44.0),
        ..theme::f_card_initials()
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        &info.initials,
        font,
        info.ink,
    );
}

/// Marca de "aplicado": quadradinho com o visto, no canto de cima à direita da imagem.
fn paint_in_use_chip(ui: &Ui, rect: Rect, color: Color32) {
    let mark = Rect::from_min_size(
        pos2(rect.right() - 23.0, rect.top() + 5.0),
        vec2(18.0, 18.0),
    );
    ui.painter().rect_filled(mark, CornerRadius::same(4), color);
    ui.painter().text(
        mark.center(),
        Align2::CENTER_CENTER,
        ph::CHECK,
        FontId::proportional(13.0),
        BASE,
    );
}

fn paint_name(ui: &Ui, text: &str, rect: Rect) {
    let font = FontId {
        size: 12.5,
        ..theme::f_card_name()
    };
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, INK);
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(rect.left(), y), galley, INK);
}

fn paint_card(
    ui: &mut Ui,
    view: &CardView<'_>,
    shown: &mut HashMap<String, u64>,
    capas: &mut Capas,
    frame: u64,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(view.size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = CornerRadius::same(R_CONTROL);
    let color = color_of_channel(view.channel);
    let hot = response.hovered() || response.has_focus();
    let border = match (view.applied, hot) {
        (true, _) => Stroke::new(2.0, color),
        (false, true) => Stroke::new(1.0, RULE),
        (false, false) => Stroke::NONE,
    };
    ui.painter().rect_filled(rect, radius, DESK);
    let image_rect = Rect::from_min_size(rect.min, vec2(rect.width(), view.img_h));
    if !paint_image(ui, view.info, image_rect, shown, capas, frame) {
        paint_placeholder(ui, view.info, image_rect);
    }
    if view.applied {
        paint_in_use_chip(ui, image_rect, color);
    }
    let text_rect = Rect::from_min_max(
        pos2(rect.left() + 8.0, image_rect.bottom()),
        pos2(rect.right() - 8.0, rect.bottom()),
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

    fn preset_with_image(image: &str) -> Preset {
        Preset {
            name: "Valorant Pro".into(),
            channel: ChannelId::Game,
            image: image.into(),
            game_ids: Vec::new(),
            sound: ressoa_config::Sound::flat(),
        }
    }

    #[test]
    fn card_info_without_image_has_no_cover() {
        let info = card_info(Path::new("."), &preset_with_image(""));
        assert!(matches!(info.image, Cover::None));
        assert_eq!(info.initials, "VP");
        assert_eq!(info.folded, "valorant pro");
    }

    #[test]
    fn steam_images_become_covers_to_download_and_bad_ones_have_none() {
        let cover = |image: &str| card_info(Path::new("."), &preset_with_image(image)).image;
        assert!(matches!(cover("steam:1921480"), Cover::Steam(1_921_480)));
        // Não é `steam:<appid>` nem arquivo existente: sem capa, e nada é baixado.
        for bad in [
            "steam:0",
            "steam:abc",
            "steam:99999999999",
            "games/nao-existe.jpg",
        ] {
            assert!(matches!(cover(bad), Cover::None), "{bad}");
        }
    }
}
