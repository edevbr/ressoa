//! `drift`: 10 minutos com deriva de ±300 ppm entre os relógios e jitter de pacotes de 10 ms: o nível do
//! FIFO fica estável, a razão não oscila com o jitter e nunca há underrun.

mod common;

use common::Rng;
use ressoa_dsp::Drift;

const PACKET_FRAMES: f64 = 480.0;
const PERIOD_S: f64 = 0.010;
const TARGET: f64 = 1440.0;
const MAX_PPM: f64 = 500.0;
const SECONDS: f64 = 600.0;
const JITTER_S: f64 = 0.003;

struct Report {
    underruns: usize,
    max_dev: f64,
    /// Estatísticas do último minuto.
    mean_level: f64,
    ratio_mean_ppm: f64,
    ratio_span_ppm: f64,
    /// Maior variação da razão entre duas atualizações vizinhas (a razão não pode dar saltos).
    max_step_ppm: f64,
    max_ratio_dev_ppm: f64,
}

/// O produtor entrega pacotes de 480 quadros com relógio `producer_ppm` mais rápido que o do consumidor
/// (negativo: mais lento), cada chegada com jitter uniforme de ±3 ms. O consumidor roda a cada 10 ms,
/// na fase `phase_s` em relação aos pacotes, pergunta a razão ao `Drift` e consome `480 * razão` quadros
/// do FIFO. Fase 0 é o pior caso: cada pacote cai ou não antes da leitura conforme o jitter (ruído de
/// ±240 quadros no nível medido).
fn simulate(producer_ppm: f64, initial_level: f64, phase_s: f64, seed: u64) -> Report {
    let ticks = (SECONDS / PERIOD_S) as usize;
    let producer_period = PERIOD_S / (1.0 + producer_ppm * 1e-6);
    let mut rng = Rng(seed);
    let arrivals: Vec<f64> = (0..ticks + 100)
        .map(|k| k as f64 * producer_period + (rng.next_f64() * 2.0 - 1.0) * JITTER_S)
        .collect();
    let mut drift = Drift::new(TARGET, MAX_PPM);
    let (mut arrived, mut consumed) = (0usize, 0.0f64);
    let mut rep = Report {
        underruns: 0,
        max_dev: 0.0,
        mean_level: 0.0,
        ratio_mean_ppm: 0.0,
        ratio_span_ppm: 0.0,
        max_step_ppm: 0.0,
        max_ratio_dev_ppm: 0.0,
    };
    let (mut last_min, mut last_max, mut last_n, mut prev) = (f64::MAX, f64::MIN, 0.0, 1.0);
    for i in 0..ticks {
        let now = (i + 1) as f64 * PERIOD_S + phase_s;
        while arrived < arrivals.len() && arrivals[arrived] <= now {
            arrived += 1;
        }
        if i == 0 {
            consumed = arrived as f64 * PACKET_FRAMES - initial_level;
        }
        let level = arrived as f64 * PACKET_FRAMES - consumed;
        let ratio = drift.update(level, PERIOD_S);
        let need = PACKET_FRAMES * ratio;
        if level < need {
            rep.underruns += 1;
        }
        consumed += need;
        rep.max_dev = rep.max_dev.max((level - TARGET).abs());
        rep.max_ratio_dev_ppm = rep.max_ratio_dev_ppm.max((ratio - 1.0).abs() * 1e6);
        if i > 0 {
            rep.max_step_ppm = rep.max_step_ppm.max((ratio - prev).abs() * 1e6);
        }
        prev = ratio;
        if now > SECONDS - 60.0 {
            last_n += 1.0;
            rep.mean_level += level;
            rep.ratio_mean_ppm += (ratio - 1.0) * 1e6;
            last_min = last_min.min(ratio);
            last_max = last_max.max(ratio);
        }
    }
    rep.mean_level /= last_n;
    rep.ratio_mean_ppm /= last_n;
    rep.ratio_span_ppm = (last_max - last_min) * 1e6;
    rep
}

fn check(producer_ppm: f64, initial_level: f64, phase_s: f64, seed: u64) {
    let r = simulate(producer_ppm, initial_level, phase_s, seed);
    eprintln!(
        "{producer_ppm:+} ppm, fase {phase_s}: desvio máx do nível {:.0}, média final {:.1} (alvo {TARGET}), \
         razão média {:.1} ppm, oscilação {:.1} ppm, maior degrau {:.3} ppm, desvio máx {:.1} ppm, underruns {}",
        r.max_dev, r.mean_level, r.ratio_mean_ppm, r.ratio_span_ppm, r.max_step_ppm, r.max_ratio_dev_ppm, r.underruns
    );
    assert_eq!(r.underruns, 0, "underruns com {producer_ppm} ppm");
    // dente de serra do pacote (480) mais jitter e a convergência; abaixo de 960 de desvio é folga até o
    // underrun (alvo 1440, consumo de 480 por leitura)
    assert!(r.max_dev < 960.0, "desvio máximo do nível {}", r.max_dev);
    assert!(
        (r.mean_level - TARGET).abs() < 40.0,
        "média final {}",
        r.mean_level
    );
    // consumo médio acompanha o produtor (entrada por saída = 1 + deriva)
    assert!(
        (r.ratio_mean_ppm - producer_ppm).abs() < 15.0,
        "razão média {:.1} ppm",
        r.ratio_mean_ppm
    );
    // a razão não acompanha o dente de serra de 10 ms nem o jitter: só um batimento lento e pequeno
    // (o dente de serra amostrado em aliasing); sem degraus
    assert!(
        r.ratio_span_ppm < 100.0,
        "oscilação da razão {} ppm",
        r.ratio_span_ppm
    );
    assert!(
        r.max_step_ppm < 1.0,
        "degrau da razão {} ppm",
        r.max_step_ppm
    );
    assert!(r.max_ratio_dev_ppm <= MAX_PPM + 1e-9);
}

#[test]
fn tracks_plus_300_ppm() {
    check(300.0, TARGET, 0.0, 1);
    check(300.0, TARGET, 0.005, 11);
}

#[test]
fn tracks_minus_300_ppm() {
    check(-300.0, TARGET, 0.0, 2);
    check(-300.0, TARGET, 0.005, 12);
}

#[test]
fn recovers_from_an_initial_offset() {
    check(300.0, TARGET + 480.0, 0.0, 3);
    check(-300.0, TARGET - 240.0, 0.0, 4);
}

#[test]
fn no_drift_stays_put() {
    check(0.0, TARGET, 0.0, 5);
    check(0.0, TARGET, 0.0025, 15);
}
