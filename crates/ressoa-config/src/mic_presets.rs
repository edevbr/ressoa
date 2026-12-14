//! Microphone presets (G HUB Blue VO!CE voice chains): the ones embedded in the binary from
//! `assets/mic-presets/`, the user's own in the `[[mic_preset]]` list of `presets.toml` (filled by
//! `ressoa mic-preset importar-ghub`), and the conversion of the G HUB's own `settings.db` document.
//!
//! Each embedded file is a JSON list of `{ nome, autor, fonte, origem, confirmado, settings }`; `settings` is
//! the G HUB preset object. Only entries marked `confirmado: true` (values read from the G HUB itself or
//! from a public source that states them) enter the library.

use crate::model::Input;
use crate::presets::{read_list, save_entries, MAX_NAME_CHARS};
use crate::validate::validate_voice;
use crate::voice::VoiceSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::io;
use std::path::Path;

const FILES: [(&str, &str); 2] = [
    (
        "ghub-locais.json",
        include_str!("../../../assets/mic-presets/ghub-locais.json"),
    ),
    (
        "ghub-comunidade.json",
        include_str!("../../../assets/mic-presets/ghub-comunidade.json"),
    ),
];

/// The array of `presets.toml` that holds the user's microphone presets.
const USER_LIST: &str = "mic_preset";

/// G HUB documents bigger than this are not read.
pub const MAX_GHUB_DOCUMENT_BYTES: usize = 16 * 1024 * 1024;

/// Keys of a G HUB preset that are not part of the voice chain: the device volume and the id of the sound
/// card the preset was saved on (one preset spells it `innputGainCardId`).
const DEVICE_KEYS: [&str; 3] = ["volume", "inputGainCardId", "innputGainCardId"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MicPreset {
    pub name: String,
    pub author: String,
    /// Where the values were read from (URL, file, video).
    pub source: String,
    /// What kind of source it is: factory preset, community values, imported from the user's G HUB.
    pub origin: String,
    pub settings: VoiceSettings,
}

#[derive(Deserialize)]
struct Entry {
    nome: String,
    autor: String,
    fonte: String,
    #[serde(default)]
    origem: String,
    confirmado: bool,
    settings: Value,
}

/// The confirmed presets of one JSON list; the error names the preset that does not load.
pub fn parse(json: &str) -> Result<Vec<MicPreset>, String> {
    let entries: Vec<Entry> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    entries
        .into_iter()
        .filter(|e| e.confirmado)
        .map(preset)
        .collect()
}

fn preset(e: Entry) -> Result<MicPreset, String> {
    let Entry {
        nome,
        autor,
        fonte,
        origem,
        mut settings,
        ..
    } = e;
    let fail = |why: String| format!("preset \"{nome}\": {why}");
    check_name(&nome).map_err(&fail)?;
    if let Some(map) = settings.as_object_mut() {
        DEVICE_KEYS.iter().for_each(|k| {
            map.remove(*k);
        });
    }
    let settings: VoiceSettings =
        serde_json::from_value(settings).map_err(|x| fail(x.to_string()))?;
    validate_voice(&settings).map_err(|errs| fail(errs.join("; ")))?;
    Ok(MicPreset {
        name: nome,
        author: autor,
        source: fonte,
        origin: origem,
        settings,
    })
}

fn check_name(name: &str) -> Result<(), String> {
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(format!(
            "nome com {chars} caracteres, esperado 1..{MAX_NAME_CHARS}"
        ));
    }
    Ok(())
}

/// Every embedded preset, local files first. Names are unique ignoring case.
pub fn library() -> Result<Vec<MicPreset>, String> {
    let mut all = Vec::new();
    let mut names = HashSet::new();
    for (file, json) in FILES {
        for p in parse(json).map_err(|e| format!("{file}: {e}"))? {
            if !names.insert(p.name.to_lowercase()) {
                return Err(format!("{file}: preset repetido \"{}\"", p.name));
            }
            all.push(p);
        }
    }
    Ok(all)
}

/// The embedded presets plus the user's; a user preset replaces the embedded one with the same name.
pub fn library_with_user(user_file: &Path) -> Result<Vec<MicPreset>, String> {
    let mut all = library()?;
    for u in load_user(user_file) {
        let same = all
            .iter()
            .position(|p| p.name.to_lowercase() == u.name.to_lowercase());
        match same {
            Some(i) => all[i] = u,
            None => all.push(u),
        }
    }
    Ok(all)
}

/// The valid microphone presets of the user's `presets.toml`; broken entries are ignored.
pub fn load_user(user_file: &Path) -> Vec<MicPreset> {
    read_list(user_file, USER_LIST)
        .into_iter()
        .filter_map(|v| v.try_into::<MicPreset>().ok())
        .filter(|p| check_name(&p.name).is_ok() && validate_voice(&p.settings).is_ok())
        .collect()
}

/// Adds the presets to the user's `presets.toml` in one write, replacing those with the same name. The
/// channel presets and everything else in the file are kept.
pub fn save_user(user_file: &Path, presets: &[MicPreset]) -> io::Result<()> {
    let entries = presets
        .iter()
        .map(|p| {
            toml::Value::try_from(p).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("preset \"{}\": {e}", p.name),
                )
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    save_entries(user_file, USER_LIST, entries)
}

/// The preset called `name`: the exact name ignoring case, otherwise the one that contains it. The error
/// says what is wrong in Portuguese.
pub fn find<'a>(library: &'a [MicPreset], name: &str) -> Result<&'a MicPreset, String> {
    let wanted = name.trim().to_lowercase();
    if let Some(p) = library.iter().find(|p| p.name.to_lowercase() == wanted) {
        return Ok(p);
    }
    let hits: Vec<&MicPreset> = library
        .iter()
        .filter(|p| !wanted.is_empty() && p.name.to_lowercase().contains(&wanted))
        .collect();
    match hits.as_slice() {
        [one] => Ok(one),
        [] => Err(format!(
            "preset de microfone \"{name}\" não encontrado (`ressoa mic-preset` lista os disponíveis)"
        )),
        many => Err(format!(
            "\"{name}\" combina com vários presets: {}",
            many.iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        )),
    }
}

/// Copies the preset's chain into the input, switches the chain on and remembers the name.
pub fn apply(p: &MicPreset, input: &mut Input) {
    input.voice = VoiceSettings {
        enabled: true,
        ..p.settings.clone()
    };
    input.voice_preset = Some(p.name.clone());
}

/// The Blue VO!CE presets in a G HUB `settings.db` document (the JSON of a `data.file` row): the cards of
/// `cards.cards[]` whose `attribute` is `BLUE_VOICE_2_SETTINGS`, with the name in `name` and the chain in
/// `blueVoice2Settings.settings`. A document without that list has no presets; a card that does not load is
/// an `Err` that names it.
pub fn from_ghub_document(json: &str) -> Result<Vec<Result<MicPreset, String>>, String> {
    let doc: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let cards = doc["cards"]["cards"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    Ok(cards
        .iter()
        .filter(|c| c["attribute"] == "BLUE_VOICE_2_SETTINGS")
        .map(ghub_card)
        .collect())
}

fn ghub_card(card: &Value) -> Result<MicPreset, String> {
    let name = card["name"].as_str().unwrap_or_default().to_string();
    let factory = card["readOnly"] == true;
    preset(Entry {
        autor: "Logitech G HUB (settings.db instalado)".to_string(),
        fonte: format!(
            "settings.db do G HUB, cards.cards[], id {}",
            card["id"].as_str().unwrap_or("?")
        ),
        origem: if factory {
            "G HUB de fábrica (importado do settings.db)".to_string()
        } else {
            "G HUB do usuário (importado do settings.db)".to_string()
        },
        confirmado: true,
        settings: card["blueVoice2Settings"]["settings"].clone(),
        nome: name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{validate, Config};

    #[test]
    fn every_embedded_preset_loads_validates_and_applies() {
        let lib = library().expect("biblioteca embutida carrega");
        let origins = |prefix: &str| lib.iter().filter(|p| p.origin.starts_with(prefix)).count();
        assert_eq!(lib.len(), 26, "13 do G HUB local e 13 da comunidade");
        assert_eq!(origins("G HUB de fábrica"), 12);
        assert_eq!(origins("G HUB local"), 1);
        assert_eq!(origins("comunidade"), 13);
        for p in &lib {
            let mut cfg = Config::default();
            apply(p, &mut cfg.input);
            assert!(cfg.input.voice.enabled);
            assert_eq!(cfg.input.voice_preset.as_deref(), Some(p.name.as_str()));
            assert!(validate::validate(&cfg).is_ok(), "{}", p.name);
            assert!(!p.author.is_empty() && !p.source.is_empty(), "{}", p.name);
            assert!(!p.origin.is_empty(), "{}: sem origem", p.name);
        }
    }

    #[test]
    fn find_takes_the_exact_name_then_a_unique_fragment() {
        let lib = library().unwrap();
        assert_eq!(find(&lib, " bass boost ").unwrap().name, "Bass Boost");
        assert_eq!(find(&lib, "classic").unwrap().name, "Classic Radio");
        assert!(find(&lib, "não existe")
            .unwrap_err()
            .contains("não encontrado"));
        assert!(find(&lib, "voice").unwrap_err().contains("vários"));
        assert!(find(&lib, "").is_err());
    }

    #[test]
    fn unconfirmed_entries_are_left_out_and_bad_ones_name_the_preset() {
        let json = |confirmado: bool, settings: &str| {
            format!(
                r#"[{{"nome":"X","autor":"a","fonte":"f","confirmado":{confirmado},"settings":{settings}}}]"#
            )
        };
        assert!(parse(&json(false, "{\"bogus\":1}")).unwrap().is_empty());
        let err = parse(&json(true, "{\"bogus\":1}")).unwrap_err();
        assert!(err.contains("preset \"X\""), "{err}");
        let err = parse(&json(true, r#"{"deEsser":{"frequency":1}}"#)).unwrap_err();
        assert!(err.contains("deEsser.frequency"), "{err}");
    }

    #[test]
    fn a_partial_g_hub_preset_takes_the_defaults_for_what_it_leaves_out() {
        let p = &parse(
            r#"[{"nome":"P","autor":"a","fonte":"f","confirmado":true,
                 "settings":{"volume":0,"inputGainCardId":"x","hardLimiter":{"enabled":true,"boost":4}}}]"#,
        )
        .unwrap()[0];
        assert!(p.settings.hard_limiter.enabled && p.settings.hard_limiter.boost == 4.0);
        assert_eq!(p.settings.hard_limiter.release, 200.0);
        assert!(!p.settings.enabled && !p.settings.noise_reduction.enabled);
    }

    #[test]
    fn de_popper_and_de_esser_each_keep_their_own_defaults() {
        let p = &parse(
            r#"[{"nome":"P","autor":"a","fonte":"f","confirmado":true,
                 "settings":{"dePopper":{"enabled":true},"deEsser":{"enabled":true}}}]"#,
        )
        .unwrap()[0];
        let (pop, ess) = (&p.settings.de_popper, &p.settings.de_esser);
        assert_eq!(
            (pop.frequency, pop.attack, pop.threshold),
            (150.0, 0.0, -30.0)
        );
        assert_eq!(
            (ess.frequency, ess.attack, ess.threshold),
            (5000.0, 5.0, -24.0)
        );
    }

    const GHUB_DOCUMENT: &str = r#"{"cards":{"cards":[
        {"attribute":"OTHER","name":"Not a voice card"},
        {"attribute":"BLUE_VOICE_2_SETTINGS","id":"a1","name":"Mine","blueVoice2Settings":
            {"description":{"name":"Mine"},"settings":{"inputGain":1,"hardLimiter":{"enabled":true,"boost":7}}}},
        {"attribute":"BLUE_VOICE_2_SETTINGS","id":"b2","name":"AM","readOnly":true,"blueVoice2Settings":
            {"settings":{"highPassFilter":{"enabled":true,"frequency":100}}}},
        {"attribute":"BLUE_VOICE_2_SETTINGS","id":"c3","name":"Broken","blueVoice2Settings":
            {"settings":{"highPassFilter":{"frequency":-5}}}}
    ]}}"#;

    #[test]
    fn g_hub_document_yields_its_voice_cards_and_names_the_broken_one() {
        let got = from_ghub_document(GHUB_DOCUMENT).unwrap();
        assert_eq!(got.len(), 3);
        let mine = got[0].as_ref().unwrap();
        assert_eq!(mine.name, "Mine");
        assert_eq!(mine.settings.hard_limiter.boost, 7.0);
        assert!(mine.origin.starts_with("G HUB do usuário"));
        assert!(got[1]
            .as_ref()
            .unwrap()
            .origin
            .starts_with("G HUB de fábrica"));
        let err = got[2].as_ref().unwrap_err();
        assert!(
            err.contains("Broken") && err.contains("highPassFilter.frequency"),
            "{err}"
        );
        assert!(from_ghub_document("{}").unwrap().is_empty());
        assert!(from_ghub_document("não é json").is_err());
    }

    #[test]
    fn user_presets_round_trip_through_presets_toml_next_to_the_channel_presets() {
        let dir = std::env::temp_dir().join(format!("ressoa-mic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("presets.toml");
        std::fs::write(&file, "[[preset]]\nname = \"keep\"\n").unwrap();
        let mine = from_ghub_document(GHUB_DOCUMENT)
            .unwrap()
            .remove(0)
            .unwrap();
        save_user(&file, std::slice::from_ref(&mine)).unwrap();
        save_user(&file, std::slice::from_ref(&mine)).unwrap();
        assert_eq!(load_user(&file), vec![mine.clone()]);
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("name = \"keep\""));
        let all = library_with_user(&file).unwrap();
        assert_eq!(find(&all, "Mine").unwrap(), &mine);
        std::fs::remove_dir_all(&dir).ok();
    }
}
