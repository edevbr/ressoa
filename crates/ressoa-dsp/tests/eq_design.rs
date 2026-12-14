//! `eq_design`: o biquad projetado bate com a fórmula da UI do Sonar (protótipo analógico com
//! pré-distorção bilinear, C-ui §4.1) e a Chain real bate com a soma das bandas nos presets do Sonar.

mod common;

use common::{fft, FS};
use ressoa_dsp::{band_response_db, boosts, Band, Chain, Kind};
use std::collections::HashSet;
use std::f64::consts::PI;

const KINDS: [Kind; 6] = [
    Kind::Peaking,
    Kind::LowShelf,
    Kind::HighShelf,
    Kind::LowPass,
    Kind::HighPass,
    Kind::Notch,
];

/// `P0(freqs, fs, f0, gainDb, Q, type)` da UI do Sonar, uma frequência por vez.
fn ui_response_db(kind: Kind, fs: f64, f0: f64, gain_db: f64, q: f64, f: f64) -> f64 {
    let a = 10f64.powf(gain_db / 40.0);
    // [o, H, V, c, L, u]: H(s) = (o + H s + V s^2) / (c + L s + u s^2)
    let [o, h, v, c, l, u] = match kind {
        Kind::LowPass => [1.0, 0.0, 0.0, 1.0, 1.0 / q, 1.0],
        Kind::HighPass => [0.0, 0.0, 1.0, 1.0, 1.0 / q, 1.0],
        Kind::Notch => [1.0, 0.0, 1.0, 1.0, 1.0 / q, 1.0],
        Kind::Peaking => [1.0, a / q, 1.0, 1.0, 1.0 / (a * q), 1.0],
        Kind::LowShelf => [a * a, a * a.sqrt() / q, a, 1.0, a.sqrt() / q, a],
        Kind::HighShelf => [a, a * a.sqrt() / q, a * a, a, a.sqrt() / q, 1.0],
    };
    let s0 = 1.0 / (PI * f0 / fs).tan();
    let w = (PI * f / fs).tan() * s0;
    let num = (o - v * w * w).powi(2) + (h * w).powi(2);
    let den = (c - u * w * w).powi(2) + (l * w).powi(2);
    10.0 * (num / den).log10()
}

#[test]
fn design_matches_the_ui_formula() {
    let f0s: Vec<f64> = (0..12)
        .map(|j| 20.0 * 1000f64.powf(j as f64 / 11.0))
        .collect();
    let freqs: Vec<f64> = (0..64)
        .map(|k| 20.0 * 1000f64.powf((k as f64 + 0.37) / 64.0))
        .collect();
    let (mut worst, mut count) = (0.0f64, 0usize);
    for kind in KINDS {
        for &f0 in &f0s {
            for gain_db in [-12.0, 12.0] {
                for q in [0.5, 0.707, 1.0, 2.0, 5.0, 10.0] {
                    let band = Band {
                        kind,
                        f0,
                        gain_db,
                        q,
                    };
                    for &f in &freqs {
                        let ours = band_response_db(&band, FS, f);
                        let ui = ui_response_db(kind, FS, f0, gain_db, q, f);
                        worst = worst.max((ours - ui).abs());
                        count += 1;
                    }
                }
            }
        }
    }
    assert_eq!(count, 6 * 12 * 2 * 6 * 64);
    eprintln!("pior diferença projeto x UI: {worst:e} dB em {count} pontos");
    assert!(worst < 1e-6, "pior diferença {worst:e} dB");
}

#[test]
fn identity_bands_are_flat() {
    let b = Band {
        kind: Kind::Peaking,
        f0: 1000.0,
        gain_db: 0.0,
        q: 1.0,
    };
    assert_eq!(band_response_db(&b, FS, 1000.0), 0.0);
    // f0 acima de 0,45 fs: identidade
    let b = Band {
        kind: Kind::LowPass,
        f0: 22_000.0,
        gain_db: 0.0,
        q: 0.707,
    };
    assert_eq!(band_response_db(&b, FS, 10_000.0), 0.0);
}

/// Preset do Sonar reduzido ao que a cadeia usa.
struct Preset {
    name: String,
    bands: Vec<Band>,
    gain_db: f64,
}

fn kind_of(name: &str) -> Kind {
    match name {
        "lowShelving" => Kind::LowShelf,
        "highShelving" => Kind::HighShelf,
        "lowPass" => Kind::LowPass,
        "highPass" => Kind::HighPass,
        "notchFilter" => Kind::Notch,
        "peakingEQ" => Kind::Peaking,
        other => panic!("tipo de filtro desconhecido: {other}"),
    }
}

fn boost_value(data: &serde_json::Value, key: &str) -> f64 {
    let s = &data[key];
    if s["enabled"].as_bool().unwrap_or(false) {
        s["value"].as_f64().unwrap_or(0.0)
    } else {
        0.0
    }
}

fn parse_preset(cfg: &serde_json::Value) -> Preset {
    let data = &cfg["data"];
    let mut bands = Vec::new();
    for i in 1..=10 {
        let f = &data["parametricEQ"][format!("filter{i}")];
        if f["enabled"].as_bool() == Some(true) {
            bands.push(Band {
                kind: kind_of(f["type"].as_str().expect("tipo")),
                f0: f["frequency"].as_f64().expect("frequency"),
                gain_db: f["gain"].as_f64().expect("gain"),
                q: f["qFactor"].as_f64().expect("qFactor"),
            });
        }
    }
    let boost = boosts(
        boost_value(data, "bassBoostState"),
        boost_value(data, "voiceClarityState"),
        boost_value(data, "trebleBoostState"),
    );
    bands.extend(boost);
    Preset {
        name: cfg["name"].as_str().unwrap_or("?").to_string(),
        bands,
        gain_db: data["generalGain"].as_f64().unwrap_or(0.0),
    }
}

fn load_presets() -> Vec<Preset> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/configs.json");
    let text = std::fs::read_to_string(path).expect("configs.json");
    let json: serde_json::Value = serde_json::from_str(&text).expect("json válido");
    json.as_array()
        .expect("lista de configs")
        .iter()
        .map(parse_preset)
        .collect()
}

/// Resposta da Chain em dB nos bins de `freqs` (Hz), por impulso e FFT de `len` pontos.
/// Devolve `(frequência exata do bin, dB)`.
fn measured_response(p: &Preset, freqs: &[f64], len: usize) -> Vec<(f64, f64)> {
    let mut chain = Chain::new(1, FS, &p.bands, p.gain_db);
    let mut buf = vec![0.0f32; len];
    buf[0] = 1.0;
    assert_eq!(chain.process(&mut buf), 0);
    let mut re: Vec<f64> = buf.iter().map(|&v| f64::from(v)).collect();
    let mut im = vec![0.0; len];
    fft(&mut re, &mut im);
    freqs
        .iter()
        .map(|&f| {
            let k = (f * len as f64 / FS).round() as usize;
            let db = 10.0 * (re[k] * re[k] + im[k] * im[k]).log10();
            (k as f64 * FS / len as f64, db)
        })
        .collect()
}

/// Maior diferença (dB) entre a Chain e a soma das bandas, e onde ocorreu.
fn check_preset(p: &Preset, freqs: &[f64], len: usize) -> (f64, f64) {
    let (mut worst, mut at) = (0.0f64, 0.0);
    for (f, measured) in measured_response(p, freqs, len) {
        let expected: f64 = p.gain_db
            + p.bands
                .iter()
                .map(|b| band_response_db(b, FS, f))
                .sum::<f64>();
        let err = (measured - expected).abs();
        if err > worst {
            (worst, at) = (err, f);
        }
    }
    (worst, at)
}

#[test]
fn chain_matches_sum_of_band_responses_on_all_sonar_presets() {
    const LEN: usize = 1 << 17;
    let freqs: Vec<f64> = (0..240)
        .map(|k| 20.0 * 1000f64.powf(k as f64 / 239.0))
        .collect();
    let mut seen = HashSet::new();
    let unique: Vec<Preset> = load_presets()
        .into_iter()
        .filter(|p| seen.insert(format!("{:?}{:?}", p.bands, p.gain_db)))
        .collect();
    assert!(
        unique.len() > 50,
        "poucos presets distintos: {}",
        unique.len()
    );
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(16);
    let chunk = unique.len().div_ceil(threads);
    let results: Vec<(f64, f64, String)> = std::thread::scope(|s| {
        let handles: Vec<_> = unique
            .chunks(chunk)
            .map(|part| {
                let freqs = &freqs;
                s.spawn(move || {
                    part.iter()
                        .map(|p| {
                            let (w, at) = check_preset(p, freqs, LEN);
                            (w, at, p.name.clone())
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("thread"))
            .collect()
    });
    let worst = results
        .iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("resultados");
    eprintln!(
        "{} presets distintos, pior erro {:.5} dB em {:.1} Hz ({:?})",
        unique.len(),
        worst.0,
        worst.1,
        worst.2
    );
    assert!(
        worst.0 <= 0.05,
        "pior erro {:.4} dB em {:.1} Hz no preset {:?} ({} presets distintos)",
        worst.0,
        worst.1,
        worst.2,
        unique.len()
    );
}
