//! Coluna Tratamento: o preset de cada canal (com a capa) e a mini curva do equalizador; no Microfone, as nove etapas da
//! cadeia de voz acesas pelo que está ligado. Clicar abre a gaveta do assunto.

use super::flow_kit::{self as kit, channel_of, glyph_of, node, place};
use super::flow_layout::FlowLayout;
use super::{presets, voice};
use crate::app::{App, Drawer};
use crate::eqmath::{self, Axes};
use crate::theme::{
    self, alpha, color_of_channel, BASE, DESK_HI, INK, INK_DIM, INK_OFF, MIC, RULE,
};
use crate::widgets;
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, Layout, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, Ui,
};
use egui_phosphor::regular as ph;
use ressoa_config::{ChannelId, Sound};

const INSET_RADIUS: u8 = 7;
/// Abaixo desta largura as nove etapas viram bolinhas numeradas.
const CHIPS_MIN_WIDTH: f32 = 230.0;

pub fn show(app: &mut App, ui: &mut Ui, lay: &FlowLayout) {
    for (i, &rect) in lay.treat.iter().take(4).enumerate() {
        channel(app, ui, i, rect, lay.dense);
    }
    chain(app, ui, lay.treat[4], lay.dense);
}

/// Faixa do preset e faixa do equalizador dentro do bloco.
fn parts(r: Rect, dense: bool) -> (Rect, Rect) {
    let (pad_y, gap, h) = if dense {
        (8.0, 5.0, 26.0)
    } else {
        (10.0, 8.0, 36.0)
    };
    let (x0, x1) = (r.left() + 12.0, r.right() - 12.0);
    let preset = Rect::from_min_max(pos2(x0, r.top() + pad_y), pos2(x1, r.top() + pad_y + h));
    let eq = Rect::from_min_max(
        pos2(x0, preset.bottom() + gap),
        pos2(x1, r.bottom() - pad_y),
    );
    (preset, eq)
}

/// Fundo rebaixado de uma faixa; com `selected`, o contorno na cor do canal.
fn inset(painter: &Painter, rect: Rect, hover: bool, selected: Option<Color32>) {
    let round = CornerRadius::same(INSET_RADIUS);
    painter.rect_filled(rect, round, if hover { DESK_HI } else { BASE });
    if let Some(color) = selected {
        painter.rect_stroke(
            rect.expand(1.0),
            CornerRadius::same(INSET_RADIUS + 1),
            Stroke::new(2.0, color),
            StrokeKind::Outside,
        );
    }
}

fn channel(app: &mut App, ui: &mut Ui, i: usize, r: Rect, dense: bool) {
    let ch = channel_of(i);
    node(ui.painter(), r, None);
    let (preset, eq) = parts(r, dense);
    preset_row(app, ui, (i, ch), preset, dense);
    eq_row(app, ui, (i, ch), eq);
}

fn preset_row(app: &mut App, ui: &mut Ui, (i, ch): (usize, ChannelId), rect: Rect, dense: bool) {
    let color = color_of_channel(ch);
    let name = app.cfg.channels.get(ch).preset.clone();
    let tip = if name.is_empty() {
        format!("Escolher um preset para {}", ch.label())
    } else {
        format!("{name}\nClique para ver os presets de {}", ch.label())
    };
    let selected = app.drawer == Some(Drawer::Presets) && app.presets.channel == ch;
    let response = kit::hit(ui, rect, ("preset", i), &tip);
    inset(
        ui.painter(),
        rect,
        response.hovered(),
        selected.then_some(color),
    );
    let (cw, ch_h) = if dense { (42.0, 20.0) } else { (56.0, 27.0) };
    let cover = Rect::from_min_size(
        pos2(rect.left() + 4.0, rect.center().y - ch_h / 2.0),
        vec2(cw, ch_h),
    );
    paint_cover(app, ui, (i, ch), &name, cover);
    let (label, ink) = if name.is_empty() {
        ("Personalizado", INK_DIM)
    } else {
        (name.as_str(), INK)
    };
    let p = ui.painter();
    let x = cover.right() + 8.0;
    kit::text_fit(
        p,
        pos2(x, rect.center().y),
        label,
        theme::f_button(),
        ink,
        rect.right() - 30.0 - x,
    );
    p.text(
        pos2(rect.right() - 14.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        ph::CARET_UP,
        egui::FontId::proportional(12.0),
        INK_DIM,
    );
    if response.clicked() {
        app.presets.channel = ch;
        app.open(Drawer::Presets);
    }
}

/// Capa do preset aplicado; sem imagem, um quadradinho com o ícone do canal.
fn paint_cover(app: &mut App, ui: &Ui, (i, ch): (usize, ChannelId), name: &str, rect: Rect) {
    let round = CornerRadius::same(3);
    if let Some(uri) = app.presets.cover(ui.ctx(), ch, name) {
        if presets::paint_cover(ui, uri, rect, round) {
            return;
        }
    }
    let color = color_of_channel(ch);
    let p = ui.painter();
    p.rect_filled(rect, round, alpha(color, 0.16));
    p.rect_stroke(rect, round, Stroke::new(1.0, RULE), StrokeKind::Inside);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph_of(i),
        egui::FontId::proportional(13.0),
        color,
    );
}

fn eq_row(app: &mut App, ui: &mut Ui, (i, ch): (usize, ChannelId), rect: Rect) {
    let color = color_of_channel(ch);
    let selected = app.drawer == Some(Drawer::Equalizer) && app.eq.channel == ch;
    let response = kit::hit(ui, rect, ("eq", i), "Abrir o equalizador");
    inset(
        ui.painter(),
        rect,
        response.hovered(),
        selected.then_some(color),
    );
    let sound = &app.cfg.channels.get(ch).sound;
    let on = sound.eq_enabled;
    let clip = ui.painter().with_clip_rect(rect);
    let points = curve_points(ui, ui.scope_id().with(("curve", i)), rect, sound);
    let line = if on { color } else { alpha(color, 0.4) };
    clip.add(Shape::line(points, Stroke::new(1.5, line)));
    let label = if on { "EQ" } else { "EQ desligado" };
    clip.text(
        pos2(rect.left() + 9.0, rect.top() + 3.0),
        egui::Align2::LEFT_TOP,
        label,
        theme::f_micro(),
        INK_DIM,
    );
    let slot = Rect::from_min_size(
        pos2(rect.right() - 8.0 - 26.0, rect.top() + 4.0),
        vec2(26.0, 15.0),
    );
    let mut now = on;
    let toggled = place(ui, slot, Layout::left_to_right(Align::Center), |ui| {
        widgets::mini_switch(ui, &mut now, color, "Equalizador ligado").changed()
    });
    if toggled {
        app.cfg.channels.get_mut(ch).sound.eq_enabled = now;
        app.touch_sound(ch);
    } else if response.clicked() {
        app.eq.channel = ch;
        app.open(Drawer::Equalizer);
    }
}

/// A curva já calculada para este som e este tamanho. Calcular os pontos desenha uma resposta de filtro por banda e por
/// pixel; só refaz quando o som ou o retângulo mudam.
#[derive(Clone)]
struct CurveCache {
    sound: Sound,
    size: egui::Vec2,
    /// Pontos relativos ao canto de cima do retângulo.
    points: Vec<Pos2>,
}

impl CurveCache {
    fn build(sound: &Sound, size: egui::Vec2) -> CurveCache {
        let axes = Axes {
            rect: Rect::from_min_size(pos2(6.0, 6.0), size - vec2(12.0, 12.0)),
        };
        CurveCache {
            sound: sound.clone(),
            size,
            points: axes.curve_points(&eqmath::curve_bands(sound)),
        }
    }
}

fn curve_points(ui: &Ui, id: egui::Id, rect: Rect, sound: &Sound) -> Vec<Pos2> {
    ui.data_mut(|data| {
        let cache = data.get_temp_mut_or_insert_with(id, || CurveCache::build(sound, rect.size()));
        if cache.sound != *sound || cache.size != rect.size() {
            *cache = CurveCache::build(sound, rect.size());
        }
        let origin = rect.min.to_vec2();
        cache.points.iter().map(|p| *p + origin).collect()
    })
}

// Microfone: a cadeia de voz.

fn chain(app: &mut App, ui: &mut Ui, r: Rect, dense: bool) {
    node(ui.painter(), r, None);
    let response = kit::hit(ui, r, "chain", "Abrir a cadeia de voz do microfone");
    if app.drawer == Some(Drawer::Voice) {
        ui.painter().rect_stroke(
            r.expand(2.0),
            CornerRadius::same(kit::NODE_RADIUS + 2),
            Stroke::new(2.0, MIC),
            StrokeKind::Outside,
        );
    }
    let voice = &app.cfg.input.voice;
    let on = voice.enabled;
    let lit: [bool; 9] = std::array::from_fn(|n| on && voice::stage_on(voice, n));
    let narrow = r.width() < CHIPS_MIN_WIDTH;
    let slot = if narrow {
        dots(ui.painter(), r, &lit)
    } else {
        chips(ui.painter(), r, dense, &lit)
    };
    let mut now = on;
    let changed = switch_with_label(ui, slot, &mut now, narrow);
    if changed {
        app.cfg.input.voice.enabled = now;
        app.touch();
    } else if response.clicked() {
        app.open(Drawer::Voice);
    }
}

/// Interruptor da cadeia: em `at` (borda esquerda, meio da altura) o interruptor e, se couber, o texto.
fn switch_with_label(ui: &mut Ui, at: Rect, on: &mut bool, narrow: bool) -> bool {
    let text = match (narrow, *on) {
        (true, true) => "Cadeia de voz ligada",
        (true, false) => "Cadeia de voz desligada",
        (false, true) => "Ligada",
        (false, false) => "Desligada",
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::f_micro(), INK_DIM);
    let fits = at.width() >= 26.0 + 5.0 + galley.size().x;
    let sw = Rect::from_min_size(pos2(at.left(), at.center().y - 7.5), vec2(26.0, 15.0));
    let changed = place(ui, sw, Layout::left_to_right(Align::Center), |ui| {
        widgets::mini_switch(ui, on, MIC, "Cadeia de voz").changed()
    });
    if fits {
        let pos = pos2(sw.right() + 5.0, at.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, INK_DIM);
    }
    changed
}

/// Plaquinha de uma etapa: número e nome; acesa com a cor do microfone. Devolve a largura.
fn chip(painter: &Painter, at: Pos2, (n, name): (usize, &str), lit: bool, h: f32) -> f32 {
    let (num_ink, name_ink) = if lit { (MIC, INK) } else { (INK_OFF, INK_DIM) };
    let num = painter.layout_no_wrap((n + 1).to_string(), theme::f_micro(), num_ink);
    let text = painter.layout_no_wrap(name.to_owned(), theme::f_micro(), name_ink);
    let width = 4.0 + num.size().x + 2.0 + text.size().x + 4.0;
    let rect = Rect::from_min_size(pos2(at.x, at.y - h / 2.0), vec2(width, h));
    let round = CornerRadius::same((h / 2.0) as u8);
    if lit {
        painter.rect_filled(rect, round, alpha(MIC, 0.14));
    }
    let edge = if lit { MIC } else { RULE };
    painter.rect_stroke(rect, round, Stroke::new(1.0, edge), StrokeKind::Inside);
    let x = rect.left() + 4.0;
    painter.galley(pos2(x, at.y - num.size().y / 2.0), num.clone(), num_ink);
    painter.galley(
        pos2(x + num.size().x + 2.0, at.y - text.size().y / 2.0),
        text,
        name_ink,
    );
    width
}

/// Três fileiras de três plaquinhas. Devolve o espaço que sobra no fim da última, para o interruptor.
fn chips(painter: &Painter, r: Rect, dense: bool, lit: &[bool; 9]) -> Rect {
    let (h, gap) = if dense { (17.0, 3.0) } else { (20.0, 7.0) };
    let top = r.center().y - (3.0 * h + 2.0 * gap) / 2.0;
    let mut end = r.left() + 8.0;
    let mut cy = top;
    for (n, name) in voice::STAGES.iter().enumerate() {
        if n % 3 == 0 {
            end = r.left() + 8.0;
            cy = top + h / 2.0 + (n / 3) as f32 * (h + gap);
        }
        end += chip(painter, pos2(end, cy), (n, name), lit[n], h) + 2.0;
    }
    Rect::from_min_max(
        pos2(end + 4.0, cy - h / 2.0),
        pos2(r.right() - 8.0, cy + h / 2.0),
    )
}

/// Nove bolinhas numeradas (janela estreita). Devolve o espaço da fileira de baixo, para o interruptor.
fn dots(painter: &Painter, r: Rect, lit: &[bool; 9]) -> Rect {
    let top = r.center().y - 23.0;
    let x0 = r.center().x - (9.0 * 18.0 + 8.0 * 3.0) / 2.0;
    for (n, &on) in lit.iter().enumerate() {
        let center = pos2(x0 + 9.0 + n as f32 * 21.0, top + 9.0);
        let (fill, ink) = if on { (MIC, BASE) } else { (BASE, INK_OFF) };
        painter.circle_filled(center, 9.0, fill);
        painter.circle_stroke(center, 9.0, Stroke::new(1.0, if on { MIC } else { RULE }));
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            (n + 1).to_string(),
            theme::f_micro(),
            ink,
        );
    }
    Rect::from_min_max(pos2(x0, top + 26.0), pos2(r.right() - 8.0, top + 46.0))
}
