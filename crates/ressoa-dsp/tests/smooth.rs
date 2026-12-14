//! `smooth`: um tom de 1 kHz que atravessa uma troca de EQ (Crossfade) ou uma rampa de ganho/mudo (Ramp)
//! não ganha energia fora de ±500 Hz acima de -60 dBc (janela Hann).

mod common;

use common::{out_of_band_dbc, sine, FS};
use ressoa_dsp::{boosts, Band, Chain, Crossfade, Kind, Ramp};

const N: usize = 1 << 16;
const BLOCK: usize = 480;
const SWITCH_AT: usize = 24_000;
const LIMIT_DBC: f64 = -60.0;

fn band(kind: Kind, f0: f64, gain_db: f64, q: f64) -> Band {
    Band {
        kind,
        f0,
        gain_db,
        q,
    }
}

fn chain(bands: &[Band], gain_db: f64) -> Box<Chain> {
    Box::new(Chain::new(1, FS, bands, gain_db))
}

/// Passa o tom por `xf`, pedindo a troca para `next` no bloco que contém `SWITCH_AT`.
fn run_switch(mut xf: Crossfade, next: Box<Chain>) -> Vec<f32> {
    let mut x = sine(1000.0, 0.25, FS, N);
    let mut next = Some(next);
    for (k, block) in x.chunks_mut(BLOCK).enumerate() {
        if k * BLOCK <= SWITCH_AT && SWITCH_AT < (k + 1) * BLOCK {
            if let Some(n) = next.take() {
                assert!(xf.start(n).is_none());
            }
        }
        assert_eq!(xf.process(block), 0);
        drop(xf.take_retired());
    }
    assert!(next.is_none(), "a troca não foi pedida");
    x
}

fn dbc_of_switch(from: &[Band], from_gain: f64, to: &[Band], to_gain: f64) -> f64 {
    let xf = Crossfade::new(chain(from, from_gain), FS);
    out_of_band_dbc(&run_switch(xf, chain(to, to_gain)), FS, 1000.0, 500.0)
}

#[test]
fn eq_switch_flat_to_heavy() {
    let heavy = [
        band(Kind::HighPass, 30.0, 0.0, 0.707),
        band(Kind::LowShelf, 100.0, 9.0, 0.707),
        band(Kind::Peaking, 1000.0, 10.0, 1.5),
        band(Kind::HighShelf, 7000.0, -8.0, 0.707),
    ];
    let dbc = dbc_of_switch(&[], 0.0, &heavy, 0.0);
    eprintln!("plano -> pesado: {dbc:.1} dBc");
    assert!(dbc <= LIMIT_DBC, "{dbc:.1} dBc");
}

#[test]
fn eq_switch_with_large_gain_step() {
    let boost = [band(Kind::Peaking, 1000.0, 12.0, 2.0)];
    let cut = [band(Kind::Peaking, 1000.0, -12.0, 2.0)];
    let dbc = dbc_of_switch(&boost, 6.0, &cut, 0.0);
    eprintln!("+12 -> -12 dB em 1 kHz: {dbc:.1} dBc");
    assert!(dbc <= LIMIT_DBC, "{dbc:.1} dBc");
}

#[test]
fn eq_switch_with_boosts_and_notch() {
    let a = [
        boosts(6.0, -4.0, 5.0).to_vec(),
        vec![band(Kind::Notch, 3000.0, 0.0, 4.0)],
    ]
    .concat();
    let b = [
        boosts(-6.0, 5.0, -3.0).to_vec(),
        vec![
            band(Kind::HighPass, 40.0, 0.0, 1.0),
            band(Kind::LowPass, 15_000.0, 0.0, 0.707),
        ],
    ]
    .concat();
    let dbc = dbc_of_switch(&a, 0.0, &b, -2.0);
    eprintln!("boosts + notch -> boosts + HPF/LPF: {dbc:.1} dBc");
    assert!(dbc <= LIMIT_DBC, "{dbc:.1} dBc");
}

#[test]
fn eq_switch_between_sonar_presets() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/configs.json");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("configs.json")).expect("json");
    let presets: Vec<(String, Vec<Band>)> = json
        .as_array()
        .expect("lista")
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap_or("?").to_string(),
                sonar_bands(&c["data"]),
            )
        })
        .collect();
    let mut worst = (f64::MIN, String::new());
    for i in (0..presets.len()).step_by(7) {
        let (a, b) = (&presets[i], &presets[(i * 5 + 3) % presets.len()]);
        let dbc = dbc_of_switch(&a.1, 0.0, &b.1, 0.0);
        if dbc > worst.0 {
            worst = (dbc, format!("{} -> {}", a.0, b.0));
        }
    }
    eprintln!(
        "pior troca entre presets do Sonar: {:.1} dBc ({})",
        worst.0, worst.1
    );
    assert!(worst.0 <= LIMIT_DBC, "{:.1} dBc em {}", worst.0, worst.1);
}

fn sonar_bands(data: &serde_json::Value) -> Vec<Band> {
    let mut bands = Vec::new();
    for i in 1..=10 {
        let f = &data["parametricEQ"][format!("filter{i}")];
        if f["enabled"].as_bool() != Some(true) {
            continue;
        }
        let kind = match f["type"].as_str().unwrap_or("") {
            "lowShelving" => Kind::LowShelf,
            "highShelving" => Kind::HighShelf,
            "lowPass" => Kind::LowPass,
            "highPass" => Kind::HighPass,
            "notchFilter" => Kind::Notch,
            _ => Kind::Peaking,
        };
        bands.push(band(
            kind,
            f["frequency"].as_f64().unwrap_or(1000.0),
            f["gain"].as_f64().unwrap_or(0.0),
            f["qFactor"].as_f64().unwrap_or(0.707),
        ));
    }
    bands
}

/// Aplica a sequência de alvos `(amostra, alvo)` do Ramp sobre o tom.
fn run_ramp(ms: f64, targets: &[(usize, f32)]) -> Vec<f32> {
    let mut x = sine(1000.0, 0.25, FS, N);
    let mut ramp = Ramp::new(FS, ms);
    for (k, block) in x.chunks_mut(BLOCK).enumerate() {
        for &(at, target) in targets {
            if k * BLOCK <= at && at < (k + 1) * BLOCK {
                ramp.set(target);
            }
        }
        ramp.apply(block, 1);
    }
    x
}

#[test]
fn ramp_mute_and_unmute() {
    let x = run_ramp(10.0, &[(20_000, 0.0), (42_000, 1.0)]);
    let dbc = out_of_band_dbc(&x, FS, 1000.0, 500.0);
    eprintln!("mudo e volta (10 ms): {dbc:.1} dBc");
    assert!(dbc <= LIMIT_DBC, "{dbc:.1} dBc");
    assert!(x[30_000..40_000].iter().all(|&v| v == 0.0));
}

#[test]
fn ramp_gain_steps() {
    let x = run_ramp(10.0, &[(16_000, 0.25), (32_000, 3.0), (48_000, 1.0)]);
    let dbc = out_of_band_dbc(&x, FS, 1000.0, 500.0);
    eprintln!("degraus de ganho 1 -> 0,25 -> 3 -> 1 (10 ms): {dbc:.1} dBc");
    assert!(dbc <= LIMIT_DBC, "{dbc:.1} dBc");
}

#[test]
fn longer_ramps_are_cleaner() {
    let measure = |ms| {
        let x = run_ramp(ms, &[(20_000, 0.0), (42_000, 1.0)]);
        out_of_band_dbc(&x, FS, 1000.0, 500.0)
    };
    let (short, long) = (measure(5.0), measure(20.0));
    eprintln!("mudo e volta: 5 ms {short:.1} dBc, 20 ms {long:.1} dBc");
    // a rampa linear tem o limite de -60 dBc a partir de uns 7 ms; cada dobro de duração ganha ~6 dB
    assert!(
        long < short - 8.0,
        "{short:.1} dBc com 5 ms, {long:.1} dBc com 20 ms"
    );
    assert!(long <= LIMIT_DBC - 6.0, "{long:.1} dBc");
}

#[test]
fn an_abrupt_gain_change_would_fail_the_same_measurement() {
    // controle negativo: sem rampa o mesmo medidor acusa o clique, então o limite de -60 dBc discrimina
    let mut x = sine(1000.0, 0.25, FS, N);
    for v in &mut x[SWITCH_AT..] {
        *v *= 0.0;
    }
    assert!(out_of_band_dbc(&x, FS, 1000.0, 500.0) > LIMIT_DBC + 20.0);
}

#[test]
fn eq_switch_then_ramp_together() {
    let heavy = [
        band(Kind::HighPass, 35.0, 0.0, 0.8),
        band(Kind::Peaking, 1000.0, 7.0, 1.0),
    ];
    let xf = Crossfade::new(chain(&[], 0.0), FS);
    let mut x = run_switch(xf, chain(&heavy, 1.0));
    let mut ramp = Ramp::new(FS, 10.0);
    for (k, block) in x.chunks_mut(BLOCK).enumerate() {
        if k == 90 {
            ramp.set(0.0);
        }
        ramp.apply(block, 1);
    }
    let dbc = out_of_band_dbc(&x, FS, 1000.0, 500.0);
    eprintln!("EQ + mudo: {dbc:.1} dBc");
    assert!(dbc <= LIMIT_DBC, "{dbc:.1} dBc");
}
