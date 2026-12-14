//! Import of SteelSeries Sonar presets from the local API's `configs` JSON array.
//!
//! Only entries with `isPreset == true` are imported (the user's own "Custom" entries are not).
//! Mapping: `virtualAudioDevice` game/media/aux are kept, `chatRender` becomes `chat`, `chatCapture`
//! (microphone) is dropped and counted. Each preset is checked with `validate_sound`, never clamped.

use std::collections::HashMap;

use serde_json::Value;

use crate::model::{ChannelId, EqBand, FilterKind, Preset, Sound, EQ_BANDS};
use crate::presets::MAX_NAME_CHARS;
use crate::validate::{summary, validate_sound};

pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 1024;

static NULL: Value = Value::Null;

#[derive(Debug, Clone, Default)]
pub struct ImportReport {
    pub presets: Vec<Preset>,
    /// `chatCapture` presets (microphone processing), which Ressoa does not use.
    pub skipped_mic: usize,
    /// (preset name, reason) for entries that could not be imported.
    pub rejected: Vec<(String, String)>,
}

enum Device {
    Channel(ChannelId),
    Mic,
    Unknown,
}

/// `images` maps a preset name to its image path relative to `assets/` (e.g. `games/valorant.jpg`).
/// `game_ids` are not part of the API JSON and stay empty here.
pub fn from_sonar_json(
    json: &str,
    images: &HashMap<String, String>,
) -> Result<ImportReport, String> {
    if json.len() > MAX_JSON_BYTES {
        return Err(format!(
            "o JSON do Sonar passa de {} MiB",
            MAX_JSON_BYTES >> 20
        ));
    }
    let entries: Vec<Value> = serde_json::from_str(json)
        .map_err(|e| format!("o JSON do Sonar não é uma lista de configurações válida: {e}"))?;
    if entries.len() > MAX_ENTRIES {
        return Err(format!(
            "o JSON do Sonar tem {} configurações, máximo {MAX_ENTRIES}",
            entries.len()
        ));
    }
    let mut report = ImportReport::default();
    for entry in &entries {
        import_entry(entry, images, &mut report);
    }
    Ok(report)
}

fn import_entry(entry: &Value, images: &HashMap<String, String>, report: &mut ImportReport) {
    if entry.get("isPreset").and_then(Value::as_bool) != Some(true) {
        return;
    }
    let name = entry
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let device = entry
        .get("virtualAudioDevice")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let channel = match device_of(device) {
        Device::Channel(channel) => channel,
        Device::Mic => {
            report.skipped_mic += 1;
            return;
        }
        Device::Unknown => {
            report.rejected.push((
                name.to_string(),
                format!("virtualAudioDevice desconhecido: \"{device}\""),
            ));
            return;
        }
    };
    match build_preset(entry, name, channel, images) {
        Ok(preset) => report.presets.push(preset),
        Err(reason) => report.rejected.push((name.to_string(), reason)),
    }
}

fn device_of(device: &str) -> Device {
    match device {
        "game" => Device::Channel(ChannelId::Game),
        "media" => Device::Channel(ChannelId::Media),
        "aux" => Device::Channel(ChannelId::Aux),
        "chatRender" => Device::Channel(ChannelId::Chat),
        "chatCapture" => Device::Mic,
        _ => Device::Unknown,
    }
}

fn build_preset(
    entry: &Value,
    name: &str,
    channel: ChannelId,
    images: &HashMap<String, String>,
) -> Result<Preset, String> {
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(format!(
            "nome com {chars} caracteres, esperado 1..{MAX_NAME_CHARS}"
        ));
    }
    let sound = sound_from(entry.get("data").unwrap_or(&NULL))?;
    validate_sound(&sound).map_err(|errs| summary(&errs))?;
    Ok(Preset {
        name: name.to_string(),
        channel,
        image: images.get(name).cloned().unwrap_or_default(),
        game_ids: Vec::new(),
        sound,
    })
}

fn sound_from(data: &Value) -> Result<Sound, String> {
    let eq_node = data
        .get("parametricEQ")
        .filter(|v| v.is_object())
        .ok_or("parametricEQ ausente")?;
    let eq_enabled = eq_node
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or("parametricEQ.enabled ausente ou não é booleano")?;
    let eq = (1..=EQ_BANDS)
        .map(|n| band_from(eq_node, n))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Sound {
        gain_db: number_or_zero(data.get("generalGain"), "generalGain")?,
        bass_db: boost(data, "bassBoostState")?,
        voice_db: boost(data, "voiceClarityState")?,
        treble_db: boost(data, "trebleBoostState")?,
        eq_enabled,
        eq,
    })
}

/// A boost state counts only while enabled; an absent state is 0.
fn boost(data: &Value, key: &str) -> Result<f64, String> {
    let Some(state) = data.get(key).filter(|s| !s.is_null()) else {
        return Ok(0.0);
    };
    if !state.is_object() {
        return Err(format!("{key} não é um objeto"));
    }
    if state.get("enabled").and_then(Value::as_bool) == Some(false) {
        return Ok(0.0);
    }
    number_or_zero(state.get("value"), &format!("{key}.value"))
}

fn band_from(eq_node: &Value, n: usize) -> Result<EqBand, String> {
    let key = format!("filter{n}");
    let f = eq_node
        .get(&key)
        .filter(|v| v.is_object())
        .ok_or_else(|| format!("{key} ausente"))?;
    Ok(EqBand {
        enabled: f
            .get("enabled")
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("{key}.enabled ausente ou não é booleano"))?,
        kind: kind_from(f.get("type"), &key)?,
        freq_hz: number(f.get("frequency"), &format!("{key}.frequency"))?,
        gain_db: number(f.get("gain"), &format!("{key}.gain"))?,
        q: number(f.get("qFactor"), &format!("{key}.qFactor"))?,
    })
}

fn kind_from(v: Option<&Value>, key: &str) -> Result<FilterKind, String> {
    let name = v
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key}.type ausente"))?;
    serde_json::from_value(Value::String(name.to_string()))
        .map_err(|_| format!("{key}.type desconhecido: \"{name}\""))
}

fn number(v: Option<&Value>, what: &str) -> Result<f64, String> {
    v.and_then(Value::as_f64)
        .ok_or_else(|| format!("{what} ausente ou não é número"))
}

fn number_or_zero(v: Option<&Value>, what: &str) -> Result<f64, String> {
    match v {
        None | Some(Value::Null) => Ok(0.0),
        Some(x) => x.as_f64().ok_or_else(|| format!("{what} não é número")),
    }
}
