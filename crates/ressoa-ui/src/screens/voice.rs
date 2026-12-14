//! Cadeia de voz do microfone: as 9 etapas na ordem do motor e os presets do G HUB e da comunidade.
//!
//! A gaveta desenha o cabeçalho (título, preset em uso, interruptor geral) e a lista de microfones; aqui ficam
//! os nove cartões, cada um com o parâmetro principal da etapa, e as fileiras de presets embaixo.

use crate::hslider::{self, HSlider};
use crate::theme::{
    self, alpha, BASE, DESK_HI, DESK_HOVER, INK, INK_DIM, INK_OFF, MIC, RULE, RULE_SOFT, R_CAP,
    R_DESK, SLOT,
};
use crate::{fmt, widgets};
use egui::{
    pos2, vec2, Align2, CornerRadius, DragValue, FontId, Frame, Label, Margin, Painter, Rect,
    Response, ScrollArea, Sense, Shape, Sides, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use egui_phosphor::regular as ph;
use ressoa_config::mic_presets::{self, MicPreset};
use ressoa_config::voice::{VoiceEqBand, VoiceSettings};
use ressoa_config::{paths, Input};
use std::ops::RangeInclusive;

/// Nome curto de cada etapa, na ordem real do motor (`VoiceChain::new`).
pub const STAGES: [&str; 9] = [
    "Ganho",
    "Passa-altas",
    "Anti-estalo",
    "Ruído",
    "Porta",
    "Compressor",
    "EQ de voz",
    "Sibilância",
    "Limitador",
];

/// Nome por extenso no cartão.
const TITLES: [&str; 9] = [
    "Ganho de entrada",
    "Passa-altas",
    "Anti-estalo",
    "Redução de ruído",
    "Porta de ruído",
    "Compressor",
    "EQ de voz",
    "Redutor de sibilância",
    "Limitador",
];

// Faixas de cada parâmetro: as da validação de `ressoa-config/src/voice.rs`; o ganho de entrada segue o G HUB.
const GAIN_DB: RangeInclusive<f64> = -12.0..=12.0;
const LEVEL_DB: RangeInclusive<f64> = -100.0..=0.0;
const DEPTH_DB: RangeInclusive<f64> = 0.0..=100.0;
const HZ: RangeInclusive<f64> = 20.0..=20_000.0;
const EQ_DB: RangeInclusive<f64> = -24.0..=24.0;
const RATIO: RangeInclusive<f64> = 1.0..=100.0;
const BOOST_DB: RangeInclusive<f64> = -24.0..=36.0;

// Medidas do cartão. O desenho fica sempre a `ART_TOP` do topo, para os cabos entre os cartões o encontrarem.
const GAP: f32 = 6.0;
const PAD: i8 = 6;
const MIN_W: f32 = 92.0;
const MAX_W: f32 = 116.0;
const ROW_H: f32 = 20.0;
const NAME_H: f32 = 32.0;
const ART_H: f32 = 26.0;
const FIELD_H: f32 = 26.0;
const EQ_ROW_H: f32 = 22.0;
const CARD_H: f32 = 140.0;
/// Moldura de 1 px, margem do cartão, linha do número, nome e dois espaços.
const ART_TOP: f32 = 1.0 + PAD as f32 + ROW_H + NAME_H + 8.0;
/// Opacidade dos cartões com a cadeia desligada e do corpo de uma etapa desligada (somam quando as duas valem).
const CHAIN_OFF_OPACITY: f32 = 0.6;
const STAGE_OFF_OPACITY: f32 = 0.8;
const CHIP_H: f32 = 26.0;
/// Quantos presets da comunidade aparecem antes do "Ver todos".
const PEEK: usize = 3;

/// A biblioteca de presets, lida uma vez, com os de fábrica do G HUB antes dos da comunidade.
struct Loaded {
    presets: Vec<MicPreset>,
    /// Primeiro índice da comunidade.
    split: usize,
}

#[derive(Default)]
pub struct VoiceState {
    library: Option<Result<Loaded, String>>,
    /// A fileira da comunidade mostra todos os presets em vez de só os primeiros.
    all_community: bool,
}

/// Quais etapas estão ligadas, na ordem de `STAGES`. O ganho de entrada conta como ligado fora de 1.
fn flags(v: &VoiceSettings) -> [bool; 9] {
    let g = &v.gating_compressor;
    [
        v.input_gain != 1.0,
        v.high_pass_filter.enabled,
        v.de_popper.enabled,
        v.noise_reduction.enabled,
        g.noise_gate_enabled,
        g.compressor_enabled,
        v.multi_band_eq.enabled,
        v.de_esser.enabled,
        v.hard_limiter.enabled,
    ]
}

/// Etapa `i` ligada (0 = ganho: ligado quando `input_gain` não é 1).
pub fn stage_on(v: &VoiceSettings, i: usize) -> bool {
    flags(v).get(i).copied().unwrap_or(false)
}

/// Os interruptores das etapas 1 a 8; o ganho (etapa 0) não tem.
fn switches(v: &mut VoiceSettings) -> [&mut bool; 8] {
    let g = &mut v.gating_compressor;
    [
        &mut v.high_pass_filter.enabled,
        &mut v.de_popper.enabled,
        &mut v.noise_reduction.enabled,
        &mut g.noise_gate_enabled,
        &mut g.compressor_enabled,
        &mut v.multi_band_eq.enabled,
        &mut v.de_esser.enabled,
        &mut v.hard_limiter.enabled,
    ]
}

fn gain_to_db(gain: f64) -> f64 {
    20.0 * gain.max(1e-6).log10()
}

fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Desenha os 9 cartões e as fileiras de presets ocupando `ui`; devolve `true` quando `input` mudou.
pub fn show(ui: &mut Ui, state: &mut VoiceState, input: &mut Input) -> bool {
    ui.vertical(|ui| {
        let edited = ui
            .scope(|ui| {
                if !input.voice.enabled {
                    ui.multiply_opacity(CHAIN_OFF_OPACITY);
                }
                cards(ui, &mut input.voice)
            })
            .inner;
        ui.add_space(8.0);
        let picked = presets(ui, state, input.voice_preset.as_deref());
        commit(input, edited, picked)
    })
    .inner
}

/// Editar à mão solta o nome do preset; escolher um preset grava a mesma cadeia que `ressoa mic-preset`.
fn commit(input: &mut Input, edited: bool, picked: Option<&MicPreset>) -> bool {
    if edited {
        input.voice_preset = None;
    }
    if let Some(p) = picked {
        mic_presets::apply(p, input);
    }
    edited || picked.is_some()
}

fn cards(ui: &mut Ui, v: &mut VoiceSettings) -> bool {
    let w = ((ui.available_width() - GAP * 8.0) / 9.0)
        .floor()
        .clamp(MIN_W, MAX_W);
    ScrollArea::horizontal()
        .id_salt("voz-cartoes")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let mut changed = false;
                for i in 0..STAGES.len() {
                    let (edited, rect) = card(ui, w, i, v);
                    changed |= edited;
                    if i > 0 {
                        cable(ui, rect);
                    }
                }
                changed
            })
            .inner
        })
        .inner
}

/// Cabo entre o cartão e o da esquerda, na altura do desenho.
fn cable(ui: &Ui, card: Rect) {
    let at = pos2(card.left() - GAP, card.top() + ART_TOP + ART_H / 2.0 - 3.0);
    let rect = Rect::from_min_size(at, vec2(GAP, 6.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, alpha(MIC, 0.85));
}

type Body = fn(&mut Ui, &mut VoiceSettings, bool) -> bool;

const BODIES: [Body; 9] = [
    gain_body,
    high_pass_body,
    popper_body,
    noise_body,
    gate_body,
    compressor_body,
    eq_body,
    esser_body,
    limiter_body,
];

fn card(ui: &mut Ui, w: f32, i: usize, v: &mut VoiceSettings) -> (bool, Rect) {
    let lit = i == 0 || stage_on(v, i);
    let out = Frame::new()
        .fill(DESK_HI)
        .stroke(Stroke::new(1.0, RULE_SOFT))
        .corner_radius(CornerRadius::same(R_DESK))
        .inner_margin(Margin::same(PAD))
        .show(ui, |ui| {
            ui.set_width(w - f32::from(PAD) * 2.0 - 2.0);
            ui.set_min_height(CARD_H);
            ui.vertical(|ui| {
                let spacing = ui.spacing_mut();
                spacing.item_spacing = vec2(4.0, 4.0);
                spacing.button_padding = vec2(2.0, 2.0);
                spacing.interact_size = vec2(16.0, 16.0);
                let switched = head(ui, i, v, lit);
                if !lit {
                    ui.multiply_opacity(STAGE_OFF_OPACITY);
                }
                BODIES[i](ui, v, lit) || switched
            })
            .inner
        });
    (out.inner, out.response.rect)
}

/// Número, interruptor e nome do cartão.
fn head(ui: &mut Ui, i: usize, v: &mut VoiceSettings, lit: bool) -> bool {
    let mut changed = false;
    Sides::new().height(ROW_H).show(
        ui,
        |ui| badge(ui, i + 1, lit),
        |ui| {
            let flag = i
                .checked_sub(1)
                .and_then(|k| switches(v).into_iter().nth(k));
            if let Some(flag) = flag {
                changed = widgets::switch(ui, flag, MIC, TITLES[i]).changed();
            }
        },
    );
    let width = ui.available_width();
    let ink = if lit { INK } else { INK_DIM };
    let galley = ui
        .painter()
        .layout(TITLES[i].to_owned(), theme::f_lane_item(), ink, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, NAME_H), Sense::hover());
    ui.painter().galley(rect.min, galley, ink);
    changed
}

fn badge(ui: &mut Ui, n: usize, lit: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let (fill, ink) = if lit { (MIC, BASE) } else { (RULE, INK_DIM) };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 9.0, fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        n.to_string(),
        theme::f_small(),
        ink,
    );
}

// ---- Campos ----------------------------------------------------------------------------------------------

/// Campo arrastável na faixa da validação. Não recorta o valor que veio de um preset enquanto ninguém mexe.
fn drag(value: &mut f64, range: RangeInclusive<f64>, speed: f64) -> DragValue<'_> {
    DragValue::new(value)
        .range(range)
        .speed(speed)
        .clamp_existing_to_range(false)
}

/// `+10,0` vira `+10`, `−17,5` fica: sem casa decimal inútil.
fn trimmed(v: f64) -> String {
    let text = fmt::signed(v, 1);
    text.trim_end_matches('0').trim_end_matches(',').to_owned()
}

/// Razão do compressor: `4:1`, `2,5:1`.
fn ratio_text(ratio: f64) -> String {
    let n = fmt::dec(ratio, 1);
    format!("{}:1", n.trim_end_matches('0').trim_end_matches(','))
}

fn parse_ratio(text: &str) -> Option<f64> {
    fmt::parse_q(text.trim().trim_end_matches(":1"))
}

/// Campo em dB: `−15 dB`, `+10 dB`.
fn db_drag(value: &mut f64, range: RangeInclusive<f64>, speed: f64) -> DragValue<'_> {
    drag(value, range, speed)
        .custom_formatter(|n, _| format!("{} dB", trimmed(n)))
        .custom_parser(fmt::parse_db)
}

fn field(ui: &mut Ui, drag: DragValue<'_>, size: Vec2) -> bool {
    hslider::field_style(ui);
    ui.add_sized(size, drag).changed()
}

/// Rótulo pequeno, em tinta suave, que se corta em vez de quebrar.
fn small(text: impl Into<String>) -> Label {
    Label::new(theme::dim(text).font(theme::f_scale())).truncate()
}

/// Rótulo pequeno e o campo na largura toda do cartão.
fn labeled(ui: &mut Ui, label: &str, drag: DragValue<'_>) -> bool {
    ui.add(small(label));
    let width = ui.available_width();
    field(ui, drag, vec2(width, FIELD_H))
}

/// Coluna de `width` com rótulo e campo.
fn column(ui: &mut Ui, width: f32, label: &str, drag: DragValue<'_>) -> bool {
    ui.vertical(|ui| {
        ui.set_width(width);
        labeled(ui, label, drag)
    })
    .inner
}

// ---- Desenhos --------------------------------------------------------------------------------------------

/// Quadro escuro do cartão, com o traço na cor do microfone (apagado com a etapa desligada).
fn art(ui: &mut Ui, lit: bool, draw: impl FnOnce(&Painter, Rect, Stroke)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ART_H), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(R_CAP), SLOT);
    let ink = if lit { MIC } else { INK_OFF };
    draw(painter, rect.shrink(5.0), Stroke::new(1.5, ink));
}

/// Linha por pontos de 0 a 1 (y para cima) dentro de `rect`.
fn plot(painter: &Painter, rect: Rect, stroke: Stroke, points: &[(f32, f32)]) {
    let at = |&(x, y): &(f32, f32)| {
        pos2(
            rect.left() + x * rect.width(),
            rect.bottom() - y * rect.height(),
        )
    };
    painter.add(Shape::line(points.iter().map(at).collect(), stroke));
}

const CURVE_POINTS: usize = 24;

/// `f` amostrada de 0 a 1, com o resultado preso entre 0 e 1.
fn sample(f: impl Fn(f32) -> f32) -> Vec<(f32, f32)> {
    (0..=CURVE_POINTS)
        .map(|k| {
            let x = k as f32 / CURVE_POINTS as f32;
            (x, f(x).clamp(0.0, 1.0))
        })
        .collect()
}

/// Resposta do passa-altas de 2ª ordem de `cutoff` Hz, de 20 Hz a 2 kHz (eixo em log), de -30 a 0 dB.
fn high_pass_response(cutoff: f64) -> impl Fn(f32) -> f32 {
    let cutoff = cutoff as f32;
    move |x| {
        let hz = 20.0 * 100f32.powf(x);
        1.0 - 10.0 * (1.0 + (cutoff / hz).powi(4)).log10() / 30.0
    }
}

/// Entrada x saída do compressor, de -60 a 0 dB.
fn compressor_response(threshold: f64, ratio: f64) -> impl Fn(f32) -> f32 {
    let (threshold, ratio) = (threshold as f32, ratio.max(1.0) as f32);
    move |x| {
        let input = -60.0 + 60.0 * x;
        let out = if input > threshold {
            threshold + (input - threshold) / ratio
        } else {
            input
        };
        (out + 60.0) / 60.0
    }
}

/// Entrada x saída do limitador (teto de -1 dBFS) com o reforço, de -24 a 0 dB.
fn limiter_response(boost: f64) -> impl Fn(f32) -> f32 {
    let boost = boost as f32;
    move |x| {
        let input = -24.0 + 24.0 * x;
        ((input + boost).min(-1.0) + 24.0) / 24.0
    }
}

const POP_SHAPE: [(f32, f32); 6] = [
    (0.0, 0.5),
    (0.28, 0.5),
    (0.36, 0.95),
    (0.44, 0.05),
    (0.52, 0.5),
    (1.0, 0.5),
];

const ESS_SHAPE: [(f32, f32); 6] = [
    (0.0, 0.5),
    (0.56, 0.5),
    (0.64, 0.95),
    (0.72, 0.05),
    (0.8, 0.5),
    (1.0, 0.5),
];

const NOISE_SHAPE: [(f32, f32); 7] = [
    (0.0, 0.35),
    (0.12, 0.7),
    (0.24, 0.25),
    (0.38, 0.65),
    (0.5, 0.4),
    (0.75, 0.5),
    (1.0, 0.6),
];

/// Porta: bloco até o limiar na escala de -100 a 0 dB.
fn gate_shape(painter: &Painter, rect: Rect, stroke: Stroke, threshold: f64) {
    let t = ((threshold + 100.0) / 100.0).clamp(0.0, 1.0) as f32;
    let x = rect.left() + rect.width() * t;
    let block = Rect::from_min_max(rect.min, pos2(x, rect.bottom()));
    painter.rect_filled(block, CornerRadius::same(2), alpha(stroke.color, 0.3));
    painter.vline(x, rect.y_range(), stroke);
}

// ---- Corpo de cada etapa ---------------------------------------------------------------------------------

fn gain_body(ui: &mut Ui, v: &mut VoiceSettings, _lit: bool) -> bool {
    let mut db = gain_to_db(v.input_gain);
    let spec = HSlider {
        range: GAIN_DB,
        step: 0.1,
        default: 0.0,
        origin: 0.0,
        color: MIC,
        label: "Ganho de entrada",
    };
    let width = ui.available_width();
    let mut changed = hslider::show(ui, &mut db, &spec, width).changed();
    ui.add(small("Ganho"));
    let field_db = drag(&mut db, GAIN_DB, 0.1)
        .custom_formatter(|n, _| fmt::db(n))
        .custom_parser(fmt::parse_db);
    changed |= field(ui, field_db, vec2(width, FIELD_H));
    if changed {
        v.input_gain = db_to_gain(hslider::snap(db, &GAIN_DB, 0.1));
    }
    changed
}

fn high_pass_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    let h = &mut v.high_pass_filter;
    art(ui, lit, |p, r, s| {
        plot(p, r, s, &sample(high_pass_response(h.frequency)));
    });
    let speed = h.frequency * 0.01;
    let freq = drag(&mut h.frequency, HZ, speed)
        .custom_formatter(|n, _| fmt::freq(n))
        .custom_parser(fmt::parse_freq);
    labeled(ui, "Corte", freq)
}

fn popper_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    art(ui, lit, |p, r, s| plot(p, r, s, &POP_SHAPE));
    labeled(
        ui,
        "Limiar",
        db_drag(&mut v.de_popper.threshold, LEVEL_DB, 0.2),
    )
}

fn noise_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    art(ui, lit, |p, r, s| plot(p, r, s, &NOISE_SHAPE));
    let n = &mut v.noise_reduction;
    let mut depth = -n.max_attenuation;
    let field_depth = drag(&mut depth, DEPTH_DB, 0.2)
        .custom_formatter(|d, _| format!("{} dB", trimmed(d).trim_start_matches('+')))
        .custom_parser(fmt::parse_db);
    let changed = labeled(ui, "Redução máxima", field_depth);
    if changed {
        n.max_attenuation = -depth;
    }
    changed
}

fn gate_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    let g = &mut v.gating_compressor;
    art(ui, lit, |p, r, s| {
        gate_shape(p, r, s, g.noise_gate_threshold)
    });
    labeled(
        ui,
        "Limiar",
        db_drag(&mut g.noise_gate_threshold, LEVEL_DB, 0.2),
    )
}

fn compressor_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    let g = &mut v.gating_compressor;
    art(ui, lit, |p, r, s| {
        let curve = sample(compressor_response(
            g.compressor_threshold,
            g.compressor_ratio,
        ));
        plot(p, r, s, &curve);
    });
    let width = ui.available_width() - 4.0;
    let ratio = drag(&mut g.compressor_ratio, RATIO, 0.05)
        .custom_formatter(|n, _| ratio_text(n))
        .custom_parser(parse_ratio);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let limiar = db_drag(&mut g.compressor_threshold, LEVEL_DB, 0.2);
        let a = column(ui, width * 0.58, "Limiar", limiar);
        let b = column(ui, width * 0.42, "Razão", ratio);
        a || b
    })
    .inner
}

fn eq_body(ui: &mut Ui, v: &mut VoiceSettings, _lit: bool) -> bool {
    let eq = &mut v.multi_band_eq;
    let mut changed = false;
    for band in [
        &mut eq.low_band_filter,
        &mut eq.mid_band_filter,
        &mut eq.high_band_filter,
    ] {
        changed |= eq_row(ui, band);
    }
    changed
}

/// Frequência da banda como rótulo e o ganho editável.
fn eq_row(ui: &mut Ui, band: &mut VoiceEqBand) -> bool {
    let mut changed = false;
    Sides::new().height(EQ_ROW_H).show(
        ui,
        |ui| {
            ui.add(small(fmt::freq(band.frequency)));
        },
        |ui| {
            let gain = db_drag(&mut band.gain, EQ_DB, 0.1);
            changed = field(ui, gain, vec2(48.0, EQ_ROW_H));
        },
    );
    changed
}

fn esser_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    art(ui, lit, |p, r, s| plot(p, r, s, &ESS_SHAPE));
    labeled(
        ui,
        "Limiar",
        db_drag(&mut v.de_esser.threshold, LEVEL_DB, 0.2),
    )
}

fn limiter_body(ui: &mut Ui, v: &mut VoiceSettings, lit: bool) -> bool {
    let l = &mut v.hard_limiter;
    art(ui, lit, |p, r, s| {
        plot(p, r, s, &sample(limiter_response(l.boost)));
    });
    labeled(ui, "Reforço", db_drag(&mut l.boost, BOOST_DB, 0.2))
}

// ---- Presets ---------------------------------------------------------------------------------------------

fn is_community(p: &MicPreset) -> bool {
    p.origin.starts_with("comunidade")
}

/// Fábrica e importados do G HUB primeiro, comunidade depois, cada grupo na ordem da biblioteca.
fn arrange(mut presets: Vec<MicPreset>) -> Loaded {
    presets.sort_by_key(is_community);
    let split = presets.partition_point(|p| !is_community(p));
    Loaded { presets, split }
}

fn load() -> Result<Loaded, String> {
    mic_presets::library_with_user(&paths::user_presets_file()).map(arrange)
}

/// As fileiras de chips; devolve o preset clicado.
fn presets<'a>(
    ui: &mut Ui,
    state: &'a mut VoiceState,
    current: Option<&str>,
) -> Option<&'a MicPreset> {
    let VoiceState {
        library,
        all_community,
    } = state;
    match library.get_or_insert_with(load) {
        Err(why) => {
            let text = theme::dim(format!("Presets de voz indisponíveis: {why}"));
            ui.add(Label::new(text).truncate());
            None
        }
        Ok(Loaded { presets, split }) => {
            let (ghub, community) = presets.split_at(*split);
            let mut picked = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                picked = chips(ui, ghub, current);
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                picked = picked.or(community_row(ui, community, all_community, current));
            });
            picked
        }
    }
}

/// "Da comunidade", os primeiros presets e o "Ver todos (N)" que abre a lista inteira no lugar.
fn community_row<'a>(
    ui: &mut Ui,
    community: &'a [MicPreset],
    all: &mut bool,
    current: Option<&str>,
) -> Option<&'a MicPreset> {
    if community.is_empty() {
        return None;
    }
    ui.label(theme::dim("Da comunidade"));
    let shown = if *all {
        community
    } else {
        &community[..community.len().min(PEEK)]
    };
    let picked = chips(ui, shown, current);
    if community.len() > PEEK {
        let text = if *all {
            "Ver menos".to_owned()
        } else {
            format!("Ver todos ({})", community.len())
        };
        if pill(ui, &text, false).clicked() {
            *all = !*all;
        }
    }
    picked
}

fn chips<'a>(ui: &mut Ui, list: &'a [MicPreset], current: Option<&str>) -> Option<&'a MicPreset> {
    let mut picked = None;
    for p in list {
        let on = current == Some(p.name.as_str());
        if pill(ui, &p.name, on).on_hover_text(&p.author).clicked() {
            picked = Some(p);
        }
    }
    picked
}

/// Chip de preset: o escolhido fica na cor do microfone, com o visto.
fn pill(ui: &mut Ui, text: &str, picked: bool) -> Response {
    let ink = if picked { BASE } else { INK_DIM };
    let painter = ui.painter();
    let check = picked
        .then(|| painter.layout_no_wrap(ph::CHECK.to_owned(), FontId::proportional(14.0), ink));
    let label = painter.layout_no_wrap(text.to_owned(), theme::f_chip(), ink);
    let lead = check.as_ref().map_or(0.0, |g| g.size().x + 6.0);
    let size = vec2(24.0 + lead + label.size().x, CHIP_H);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = match (picked, response.hovered()) {
        (true, _) => MIC,
        (false, true) => DESK_HOVER,
        (false, false) => DESK_HI,
    };
    let round = CornerRadius::same((CHIP_H / 2.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, round, fill);
    if !picked {
        painter.rect_stroke(rect, round, Stroke::new(1.0, RULE), StrokeKind::Inside);
    }
    let mut x = rect.left() + 12.0;
    if let Some(glyph) = check {
        let (w, y) = (glyph.size().x, rect.center().y - glyph.size().y / 2.0);
        painter.galley(pos2(x, y), glyph, ink);
        x += w + 6.0;
    }
    let y = rect.center().y - label.size().y / 2.0;
    painter.galley(pos2(x, y), label, ink);
    let name = text.to_owned();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ressoa_config::Config;

    fn on(v: &VoiceSettings) -> Vec<usize> {
        (0..STAGES.len()).filter(|&i| stage_on(v, i)).collect()
    }

    #[test]
    fn each_stage_reads_its_own_field() {
        let setters: [fn(&mut VoiceSettings); 9] = [
            |v| v.input_gain = 2.0,
            |v| v.high_pass_filter.enabled = true,
            |v| v.de_popper.enabled = true,
            |v| v.noise_reduction.enabled = true,
            |v| v.gating_compressor.noise_gate_enabled = true,
            |v| v.gating_compressor.compressor_enabled = true,
            |v| v.multi_band_eq.enabled = true,
            |v| v.de_esser.enabled = true,
            |v| v.hard_limiter.enabled = true,
        ];
        assert!(on(&VoiceSettings::default()).is_empty());
        for (i, set) in setters.iter().enumerate() {
            let mut v = VoiceSettings::default();
            set(&mut v);
            assert_eq!(on(&v), vec![i], "etapa {i}, {}", STAGES[i]);
        }
    }

    #[test]
    fn card_switch_turns_on_the_stage_the_plate_shows() {
        for (i, name) in STAGES.iter().enumerate().skip(1) {
            let mut v = VoiceSettings::default();
            *switches(&mut v)[i - 1] = true;
            assert_eq!(on(&v), vec![i], "interruptor do cartão {i}, {name}");
        }
    }

    #[test]
    fn input_gain_in_db_round_trips_with_the_linear_gain() {
        assert_eq!(db_to_gain(0.0), 1.0);
        assert_eq!(gain_to_db(1.0), 0.0);
        for k in -120..=120 {
            let db = f64::from(k) / 10.0;
            let back = gain_to_db(db_to_gain(db));
            assert!((back - db).abs() < 1e-9, "{db} dB voltou como {back}");
        }
        assert!((db_to_gain(6.0) - 1.995_262).abs() < 1e-6);
    }

    #[test]
    fn a_muted_input_gain_does_not_become_infinite_decibels() {
        assert!(gain_to_db(0.0).is_finite());
    }

    #[test]
    fn compressor_ratio_reads_and_shows_as_n_to_one() {
        assert_eq!(ratio_text(4.0), "4:1");
        assert_eq!(ratio_text(2.5), "2,5:1");
        assert_eq!(parse_ratio("4:1"), Some(4.0));
        assert_eq!(parse_ratio("2,5"), Some(2.5));
        assert_eq!(parse_ratio("abc"), None);
    }

    #[test]
    fn picking_a_preset_writes_what_the_cli_writes() {
        let library = mic_presets::library().unwrap();
        let preset = mic_presets::find(&library, "Broadcaster 1").unwrap();
        let mut by_cli = Config::default().input;
        mic_presets::apply(preset, &mut by_cli);
        let mut by_panel = Config::default().input;
        assert!(commit(&mut by_panel, false, Some(preset)));
        assert_eq!(by_panel, by_cli);
        assert_eq!(by_panel.voice_preset.as_deref(), Some("Broadcaster 1"));
        assert!(by_panel.voice.enabled);
    }

    #[test]
    fn a_manual_edit_drops_the_preset_name_and_nothing_else_does() {
        let library = mic_presets::library().unwrap();
        let mut input = Config::default().input;
        mic_presets::apply(&library[0], &mut input);
        let untouched = input.clone();
        assert!(!commit(&mut input, false, None));
        assert_eq!(input, untouched);
        assert!(commit(&mut input, true, None));
        assert_eq!(input.voice_preset, None);
        assert_eq!(input.voice, untouched.voice);
    }

    #[test]
    fn factory_presets_come_before_the_community_ones() {
        let loaded = arrange(mic_presets::library().unwrap());
        let (ghub, community) = loaded.presets.split_at(loaded.split);
        assert!(!ghub.is_empty() && !community.is_empty());
        assert!(ghub.iter().all(|p| !is_community(p)));
        assert!(community.iter().all(is_community));
        assert!(ghub.iter().any(|p| p.name == "Broadcaster 1"));
    }
}
