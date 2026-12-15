//! Range and shape checks. Every error is a Portuguese sentence that starts with the field path,
//! e.g. `channels.game.sound.eq[3].q: 12 fora de 0,5..10`.

use crate::model::{Channel, ChannelId, Config, EqBand, Sound, EQ_BANDS};
use std::collections::BTreeMap;

pub const MAX_ENDPOINT_ID_CHARS: usize = 256;
pub const MAX_ENDPOINT_IDS: usize = 16;
/// Programas na tabela `[apps]` e tamanho do nome de um programa (limite de nome de arquivo do Windows).
pub const MAX_APPS: usize = 256;
pub const MAX_APP_NAME_CHARS: usize = 255;

pub(crate) type Range = (f64, f64);

const GAIN_DB: Range = (0.0, 12.0);
const BOOST_DB: Range = (-12.0, 12.0);
const FREQ_HZ: Range = (20.0, 20_000.0);
const BAND_GAIN_DB: Range = (-12.0, 12.0);
const Q: Range = (0.5, 10.0);
const LATENCY_MS: Range = (3.0, 40.0);
const BALANCE: Range = (-1.0, 1.0);
/// Reforço de volume: 100% a 400%.
pub const VOLUME_BOOST: Range = (1.0, 4.0);

/// Checks the whole configuration; the error lists every problem found.
pub fn validate(c: &Config) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    check_range(
        &mut errs,
        "output.latency_ms",
        c.output.latency_ms,
        LATENCY_MS,
    );
    check_ids(&mut errs, "output.priority", &c.output.priority);
    check_ids(&mut errs, "input.priority", &c.input.priority);
    check_range(&mut errs, "chatmix.balance", c.chatmix.balance, BALANCE);
    check_range(&mut errs, "input.boost", c.input.boost, VOLUME_BOOST);
    crate::voice::validate(&mut errs, "input.voice", &c.input.voice);
    for id in ChannelId::ALL {
        check_channel(&mut errs, id, c.channels.get(id));
    }
    check_apps(&mut errs, &c.apps);
    finish(errs)
}

/// Checks the numbers of a voice chain (a preset's, before it is applied). Paths start at `voice`.
pub fn validate_voice(v: &crate::voice::VoiceSettings) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    crate::voice::validate(&mut errs, "voice", v);
    finish(errs)
}

/// Checks the settings a preset carries. Paths in the messages start at `sound`.
pub fn validate_sound(s: &Sound) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    check_sound(&mut errs, "sound", s);
    finish(errs)
}

/// First few errors on one line, for warnings and `io::Error` messages.
pub(crate) fn summary(errs: &[String]) -> String {
    const SHOWN: usize = 3;
    let head = errs
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("; ");
    match errs.len().saturating_sub(SHOWN) {
        0 => head,
        more => format!("{head}; e mais {more}"),
    }
}

fn finish(errs: Vec<String>) -> Result<(), Vec<String>> {
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

/// Number as written in Portuguese (decimal comma).
fn num(v: f64) -> String {
    v.to_string().replace('.', ",")
}

pub(crate) fn check_range(errs: &mut Vec<String>, path: &str, v: f64, (lo, hi): Range) {
    if !v.is_finite() {
        errs.push(format!("{path}: {v} não é um número finito"));
    } else if v < lo || v > hi {
        errs.push(format!(
            "{path}: {} fora de {}..{}",
            num(v),
            num(lo),
            num(hi)
        ));
    }
}

/// O canal de cada programa já foi checado ao ler o TOML (`game`, `chat`, `media` ou `aux`); aqui ficam o número de
/// programas e o nome de cada um.
fn check_apps(errs: &mut Vec<String>, apps: &BTreeMap<String, ChannelId>) {
    if apps.len() > MAX_APPS {
        errs.push(format!("apps: {} programas, máximo {MAX_APPS}", apps.len()));
    }
    for name in apps.keys().take(MAX_APPS) {
        let chars = name.chars().count();
        if chars == 0 || chars > MAX_APP_NAME_CHARS {
            errs.push(format!(
                "apps: nome de programa com {chars} caracteres, esperado de 1 a {MAX_APP_NAME_CHARS}"
            ));
        }
    }
}

fn check_ids(errs: &mut Vec<String>, path: &str, ids: &[String]) {
    if ids.len() > MAX_ENDPOINT_IDS {
        errs.push(format!(
            "{path}: {} ids, máximo {MAX_ENDPOINT_IDS}",
            ids.len()
        ));
    }
    for (i, id) in ids.iter().enumerate().take(MAX_ENDPOINT_IDS) {
        let chars = id.chars().count();
        if chars > MAX_ENDPOINT_ID_CHARS {
            errs.push(format!(
                "{path}[{i}]: id com {chars} caracteres, máximo {MAX_ENDPOINT_ID_CHARS}"
            ));
        }
    }
}

fn channel_key(id: ChannelId) -> &'static str {
    match id {
        ChannelId::Game => "game",
        ChannelId::Chat => "chat",
        ChannelId::Media => "media",
        ChannelId::Aux => "aux",
    }
}

fn check_channel(errs: &mut Vec<String>, id: ChannelId, ch: &Channel) {
    let path = format!("channels.{}", channel_key(id));
    check_role(errs, &path, id, ch.role);
    check_range(errs, &format!("{path}.boost"), ch.boost, VOLUME_BOOST);
    check_sound(errs, &format!("{path}.sound"), &ch.sound);
}

fn check_role(errs: &mut Vec<String>, path: &str, id: ChannelId, role: u32) {
    if !matches!(role, 1 | 2 | 5 | 6) {
        errs.push(format!(
            "{path}.role: {role} inválido, esperado 1, 2, 5 ou 6"
        ));
    } else if role != id.vad_role() {
        errs.push(format!(
            "{path}.role: {role} não corresponde ao canal (esperado {})",
            id.vad_role()
        ));
    }
}

fn check_sound(errs: &mut Vec<String>, path: &str, s: &Sound) {
    check_range(errs, &format!("{path}.gain_db"), s.gain_db, GAIN_DB);
    check_range(errs, &format!("{path}.bass_db"), s.bass_db, BOOST_DB);
    check_range(errs, &format!("{path}.voice_db"), s.voice_db, BOOST_DB);
    check_range(errs, &format!("{path}.treble_db"), s.treble_db, BOOST_DB);
    if s.eq.len() != EQ_BANDS {
        errs.push(format!(
            "{path}.eq: {} bandas, esperado exatamente {EQ_BANDS}",
            s.eq.len()
        ));
    }
    for (i, band) in s.eq.iter().enumerate().take(EQ_BANDS) {
        check_band(errs, &format!("{path}.eq[{i}]"), band);
    }
}

fn check_band(errs: &mut Vec<String>, path: &str, b: &EqBand) {
    check_range(errs, &format!("{path}.freq_hz"), b.freq_hz, FREQ_HZ);
    check_range(errs, &format!("{path}.gain_db"), b.gain_db, BAND_GAIN_DB);
    check_range(errs, &format!("{path}.q"), b.q, Q);
}
