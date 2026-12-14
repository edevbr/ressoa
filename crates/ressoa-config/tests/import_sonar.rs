use std::collections::HashMap;

use ressoa_config::import::{from_sonar_json, ImportReport, MAX_ENTRIES, MAX_JSON_BYTES};
use ressoa_config::presets::MAX_NAME_CHARS;
use ressoa_config::validate::validate_sound;
use ressoa_config::{ChannelId, FilterKind};
use serde_json::{json, Value};

const CONFIGS: &str = include_str!("../../../tests/data/configs.json");

fn import(json: &str) -> ImportReport {
    from_sonar_json(json, &HashMap::new()).expect("import")
}

fn count(report: &ImportReport, ch: ChannelId) -> usize {
    report.presets.iter().filter(|p| p.channel == ch).count()
}

/// A minimal valid `game` preset entry; tests tweak it.
fn entry(name: &str) -> Value {
    let filter = |f: f64| json!({"enabled": true, "type": "peakingEQ", "frequency": f, "gain": 1.5, "qFactor": 1.0});
    json!({
        "name": name, "virtualAudioDevice": "game", "isPreset": true,
        "data": {
            "generalGain": 2.0,
            "bassBoostState": {"enabled": true, "value": 3.0},
            "voiceClarityState": {"enabled": true, "value": -1.0},
            "trebleBoostState": {"enabled": true, "value": 4.5},
            "parametricEQ": {"enabled": true,
                "filter1": filter(31.0), "filter2": filter(62.0), "filter3": filter(125.0), "filter4": filter(250.0),
                "filter5": filter(500.0), "filter6": filter(1000.0), "filter7": filter(2000.0), "filter8": filter(4000.0),
                "filter9": filter(8000.0), "filter10": filter(16000.0)}
        }
    })
}

fn import_one(e: &Value) -> ImportReport {
    import(&Value::Array(vec![e.clone()]).to_string())
}

#[test]
fn real_sonar_data_imports_with_the_expected_counts() {
    let report = import(CONFIGS);
    // 413 entries: 395 presets + 13 microphone presets + 5 user entries named "Custom" (isPreset false, one per device type).
    // The task text expected 360 game / 22 media / 9 aux / 8 chat / 14 mic, which counts those 5 "Custom" entries too;
    // they are excluded by the isPreset rule, so the data gives one less per channel and 13 mic.
    assert_eq!(count(&report, ChannelId::Game), 359);
    assert_eq!(count(&report, ChannelId::Media), 21);
    assert_eq!(count(&report, ChannelId::Aux), 8);
    assert_eq!(count(&report, ChannelId::Chat), 7);
    assert_eq!(report.presets.len(), 395);
    assert_eq!(report.skipped_mic, 13);
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    assert!(report.presets.iter().all(|p| p.name != "Custom"));

    let raw: Vec<Value> = serde_json::from_str(CONFIGS).expect("json");
    let non_presets: Vec<&str> = raw
        .iter()
        .filter(|e| e["isPreset"] != Value::Bool(true))
        .map(|e| e["name"].as_str().expect("name"))
        .collect();
    assert_eq!(raw.len(), 413);
    assert_eq!(non_presets, vec!["Custom"; 5]);
}

#[test]
fn every_imported_preset_is_valid_and_has_a_sane_name() {
    for p in import(CONFIGS).presets {
        assert!(validate_sound(&p.sound).is_ok(), "{}", p.name);
        assert!(
            (1..=MAX_NAME_CHARS).contains(&p.name.chars().count()),
            "{}",
            p.name
        );
        assert_eq!(p.sound.eq.len(), 10, "{}", p.name);
        assert!(p.game_ids.is_empty(), "o JSON da API não traz game_ids");
    }
}

#[test]
fn spot_check_against_the_json() {
    let report = import(CONFIGS);
    let raw: Vec<Value> = serde_json::from_str(CONFIGS).expect("json");
    let valorant = raw
        .iter()
        .find(|e| e["name"] == "Valorant Pro Preset")
        .expect("raw");
    let p = report
        .presets
        .iter()
        .find(|p| p.name == "Valorant Pro Preset" && p.channel == ChannelId::Game)
        .expect("imported");
    let f1 = &valorant["data"]["parametricEQ"]["filter1"];
    assert_eq!(p.sound.eq[0].kind, FilterKind::HighPass);
    assert_eq!(
        p.sound.eq[0].freq_hz,
        f1["frequency"].as_f64().expect("freq")
    );
    assert_eq!(p.sound.eq[0].q, f1["qFactor"].as_f64().expect("q"));
    assert_eq!(p.sound.eq[1].gain_db, 6.0);
    assert_eq!(p.sound.eq[1].q, 2.0);
    assert_eq!(p.sound.eq[3].q, 10.0);

    // Every band of every preset, compared field by field with its source entry.
    for e in raw
        .iter()
        .filter(|e| e["isPreset"] == Value::Bool(true) && e["virtualAudioDevice"] != "chatCapture")
    {
        let channel = match e["virtualAudioDevice"].as_str().expect("device") {
            "game" => ChannelId::Game,
            "media" => ChannelId::Media,
            "aux" => ChannelId::Aux,
            _ => ChannelId::Chat,
        };
        let name = e["name"].as_str().expect("name");
        let got = report
            .presets
            .iter()
            .find(|p| p.name == name && p.channel == channel)
            .expect("imported");
        let pe = &e["data"]["parametricEQ"];
        assert_eq!(
            got.sound.eq_enabled,
            pe["enabled"].as_bool().expect("enabled"),
            "{name}"
        );
        for (i, band) in got.sound.eq.iter().enumerate() {
            let f = &pe[format!("filter{}", i + 1)];
            assert_eq!(
                band.enabled,
                f["enabled"].as_bool().expect("enabled"),
                "{name} {i}"
            );
            assert_eq!(
                band.freq_hz,
                f["frequency"].as_f64().expect("freq"),
                "{name} {i}"
            );
            assert_eq!(
                band.gain_db,
                f["gain"].as_f64().expect("gain"),
                "{name} {i}"
            );
            assert_eq!(band.q, f["qFactor"].as_f64().expect("q"), "{name} {i}");
        }
    }
}

#[test]
fn boosts_and_gain_follow_enabled_state() {
    let mut e = entry("Com boosts");
    let p = &import_one(&e).presets[0];
    assert_eq!(
        (
            p.sound.gain_db,
            p.sound.bass_db,
            p.sound.voice_db,
            p.sound.treble_db
        ),
        (2.0, 3.0, -1.0, 4.5)
    );

    e["data"]["bassBoostState"]["enabled"] = json!(false);
    e["data"]["voiceClarityState"] = Value::Null;
    e["data"]
        .as_object_mut()
        .expect("data")
        .remove("trebleBoostState");
    e["data"]["generalGain"] = Value::Null;
    let p = &import_one(&e).presets[0];
    assert_eq!(
        (
            p.sound.gain_db,
            p.sound.bass_db,
            p.sound.voice_db,
            p.sound.treble_db
        ),
        (0.0, 0.0, 0.0, 0.0)
    );

    e["data"]
        .as_object_mut()
        .expect("data")
        .remove("generalGain");
    e["data"]["bassBoostState"] = json!({"enabled": true, "value": null});
    let p = &import_one(&e).presets[0];
    assert_eq!((p.sound.gain_db, p.sound.bass_db), (0.0, 0.0));
}

#[test]
fn devices_map_to_channels_and_microphone_is_counted() {
    let mut list = Vec::new();
    for device in [
        "game",
        "media",
        "aux",
        "chatRender",
        "chatCapture",
        "chatCapture",
        "alien",
    ] {
        let mut e = entry(&format!("preset {device} {}", list.len()));
        e["virtualAudioDevice"] = json!(device);
        list.push(e);
    }
    let mut custom = entry("Custom");
    custom["isPreset"] = json!(false);
    list.push(custom);
    let report = import(&Value::Array(list).to_string());
    let channels: Vec<ChannelId> = report.presets.iter().map(|p| p.channel).collect();
    assert_eq!(
        channels,
        vec![
            ChannelId::Game,
            ChannelId::Media,
            ChannelId::Aux,
            ChannelId::Chat
        ]
    );
    assert_eq!(report.skipped_mic, 2);
    assert_eq!(report.rejected.len(), 1);
    assert!(
        report.rejected[0].1.contains("alien"),
        "{:?}",
        report.rejected
    );
}

#[test]
fn images_come_from_the_map_by_preset_name() {
    let json = Value::Array(vec![entry("Com imagem"), entry("Sem imagem")]).to_string();
    let images = HashMap::from([("Com imagem".to_string(), "games/x.jpg".to_string())]);
    let report = from_sonar_json(&json, &images).expect("import");
    assert_eq!(report.presets[0].image, "games/x.jpg");
    assert_eq!(report.presets[1].image, "");
}

#[test]
fn name_limit_counts_characters_and_rejects_instead_of_truncating() {
    let ok = "é".repeat(MAX_NAME_CHARS);
    let long = "n".repeat(MAX_NAME_CHARS + 1);
    let report = import(&Value::Array(vec![entry(&ok), entry(&long), entry("")]).to_string());
    assert_eq!(report.presets.len(), 1);
    assert_eq!(report.presets[0].name, ok);
    let rejected: Vec<&str> = report.rejected.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(rejected, vec![long.as_str(), ""]);
    assert!(
        report.rejected[0].1.contains("65 caracteres"),
        "{:?}",
        report.rejected[0]
    );
}

#[test]
fn invalid_presets_are_rejected_with_a_reason_and_the_others_kept() {
    let mut q = entry("Q alto");
    q["data"]["parametricEQ"]["filter4"]["qFactor"] = json!(12.0);
    let mut gain = entry("Ganho alto");
    gain["data"]["generalGain"] = json!(20.0);
    let mut kind = entry("Tipo novo");
    kind["data"]["parametricEQ"]["filter2"]["type"] = json!("allPass");
    let mut missing = entry("Sem filtro");
    missing["data"]["parametricEQ"]
        .as_object_mut()
        .expect("eq")
        .remove("filter7");
    let mut no_eq = entry("Sem EQ");
    no_eq["data"]
        .as_object_mut()
        .expect("data")
        .remove("parametricEQ");
    let mut text = entry("Texto");
    text["data"]["parametricEQ"]["filter1"]["frequency"] = json!("100");
    let mut shape = entry("Estado torto");
    shape["data"]["bassBoostState"] = json!(3);
    let no_data = json!({"name": "Sem data", "virtualAudioDevice": "game", "isPreset": true});

    let report = import(
        &Value::Array(vec![
            q,
            gain,
            kind,
            missing,
            no_eq,
            text,
            shape,
            no_data,
            entry("Bom"),
        ])
        .to_string(),
    );
    assert_eq!(report.presets.len(), 1);
    assert_eq!(report.presets[0].name, "Bom");
    let reasons: HashMap<&str, &str> = report
        .rejected
        .iter()
        .map(|(n, r)| (n.as_str(), r.as_str()))
        .collect();
    assert_eq!(reasons.len(), 8, "{reasons:?}");
    assert!(reasons["Q alto"].contains("sound.eq[3].q: 12 fora de 0,5..10"));
    assert!(reasons["Ganho alto"].contains("sound.gain_db: 20 fora de 0..12"));
    assert!(reasons["Tipo novo"].contains("filter2.type desconhecido"));
    assert!(reasons["Sem filtro"].contains("filter7 ausente"));
    assert!(reasons["Sem EQ"].contains("parametricEQ ausente"));
    assert!(reasons["Texto"].contains("filter1.frequency"));
    assert!(reasons["Estado torto"].contains("bassBoostState"));
    assert!(reasons["Sem data"].contains("parametricEQ ausente"));
}

#[test]
fn input_limits_and_shapes() {
    assert!(from_sonar_json("", &HashMap::new()).is_err());
    assert!(from_sonar_json("{\"a\": 1}", &HashMap::new()).is_err());
    assert!(from_sonar_json("[1, \"x\", null, {}]", &HashMap::new())
        .expect("ignored")
        .presets
        .is_empty());
    assert!(from_sonar_json("[]", &HashMap::new())
        .expect("empty")
        .presets
        .is_empty());

    let big = format!("[{}]", " ".repeat(MAX_JSON_BYTES));
    assert!(from_sonar_json(&big, &HashMap::new())
        .expect_err("size")
        .contains("8 MiB"));

    let many = Value::Array(vec![json!({"isPreset": false}); MAX_ENTRIES + 1]).to_string();
    assert!(from_sonar_json(&many, &HashMap::new())
        .expect_err("count")
        .contains("1024"));
    let exactly = Value::Array(vec![json!({"isPreset": false}); MAX_ENTRIES]).to_string();
    assert!(from_sonar_json(&exactly, &HashMap::new()).is_ok());

    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert!(
        from_sonar_json(&deep, &HashMap::new()).is_err(),
        "aninhamento profundo deve falhar sem estourar a pilha"
    );
}
