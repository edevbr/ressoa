//! Cadeia de voz (CA5): cada etapa isolada, medida por tons e ruído. As expectativas vêm da definição de
//! cada etapa (`voice/*.rs`), não de números colados da saída.

mod common;

use common::{sine, sine_fit, Rng, FS};
use ressoa_dsp::voice::{
    Compressor, Ducker, Gate, HardLimiter, NoiseReduction, Params, VoiceChain,
};
use ressoa_dsp::{band_response_db, Band, Kind};

fn run(params: &Params, input: &[f32], block: usize) -> Vec<f32> {
    let mut chain = VoiceChain::new(FS, params).expect("cadeia com etapas");
    let mut out = input.to_vec();
    for b in out.chunks_mut(block) {
        chain.process(b);
    }
    out
}

fn rms_db(x: &[f32]) -> f64 {
    let p: f64 = x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * p.log10()
}

fn peak_db(x: &[f32]) -> f64 {
    20.0 * x.iter().fold(0f32, |m, v| m.max(v.abs())).log10() as f64
}

fn db(amp: f64) -> f64 {
    20.0 * amp.log10()
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Ganho em dB de um tom `f` de amplitude `a` pela cadeia, medido no último segundo de 3.
fn tone_gain_db(params: &Params, f: f64, a: f64) -> f64 {
    let n = 3 * FS as usize;
    let input = sine(f, a, FS, n);
    let out = run(params, &input, 480);
    let tail = n - FS as usize;
    rms_db(&out[tail..]) - rms_db(&input[tail..])
}

fn with(p: impl FnOnce(&mut Params)) -> Params {
    let mut params = Params::default();
    p(&mut params);
    params
}

fn gate() -> Gate {
    Gate {
        threshold_db: -50.0,
        max_attenuation_db: -20.0,
        attack_ms: 5.0,
        hold_ms: 50.0,
        release_ms: 200.0,
    }
}

#[test]
fn eq_follows_the_response_of_its_three_bands() {
    let band = |f0, gain_db, q| Band {
        kind: Kind::Peaking,
        f0,
        gain_db,
        q,
    };
    let bands = [
        band(275.0, -5.0, 0.5),
        band(1300.0, 6.0, 1.0),
        band(3500.0, -12.0, 1.5),
    ];
    let p = with(|p| p.eq = Some(bands));
    for f in [100.0, 275.0, 700.0, 1300.0, 2400.0, 3500.0, 9000.0] {
        let expected: f64 = bands.iter().map(|b| band_response_db(b, FS, f)).sum();
        let got = tone_gain_db(&p, f, 0.05);
        assert!(
            (got - expected).abs() < 0.05,
            "{f} Hz: {got:.3} dB, esperado {expected:.3}"
        );
    }
}

#[test]
fn high_pass_cuts_below_its_corner_and_leaves_the_voice_alone() {
    let p = with(|p| p.high_pass_hz = Some(100.0));
    assert!(tone_gain_db(&p, 30.0, 0.2) < -20.0);
    assert!(
        (tone_gain_db(&p, 100.0, 0.2) + 3.0).abs() < 0.3,
        "corner is -3 dB"
    );
    assert!(tone_gain_db(&p, 1000.0, 0.2).abs() < 0.05);
}

#[test]
fn gate_closes_below_the_threshold_and_stays_open_above() {
    let p = with(|p| p.gate = Some(gate()));
    // -60 dBFS (pico) com limiar em -50: fechado, -20 dB
    let closed = tone_gain_db(&p, 440.0, amp(-60.0));
    assert!((closed + 20.0).abs() < 0.5, "fechado: {closed:.2} dB");
    // -30 dBFS: aberto, ganho 1
    let open = tone_gain_db(&p, 440.0, amp(-30.0));
    assert!(open.abs() < 0.05, "aberto: {open:.3} dB");
}

#[test]
fn gate_holds_then_releases_after_the_signal_stops() {
    let p = with(|p| p.gate = Some(gate()));
    let n = FS as usize;
    // 0,5 s de tom alto, depois 2 s de tom baixo
    let mut input = sine(440.0, amp(-20.0), FS, n / 2);
    input.extend(sine(440.0, amp(-60.0), FS, 2 * n));
    let out = run(&p, &input, 480);
    let at = |ms: f64| (n / 2) + (ms * FS / 1000.0) as usize;
    let seg = |a: usize, b: usize| rms_db(&out[a..b]) - rms_db(&input[a..b]);
    // dentro dos 50 ms de espera ainda passa
    assert!(seg(at(5.0), at(40.0)) > -3.0);
    // liberação de 200 ms: 1,2 s depois já fechou por inteiro (-20 dB com folga de 0,5)
    assert!((seg(at(1200.0), at(1900.0)) + 20.0).abs() < 0.5);
}

#[test]
fn compressor_reduces_what_is_above_the_threshold() {
    let c = Compressor {
        threshold_db: -20.0,
        ratio: 4.0,
        pre_gain_db: 0.0,
        post_gain_db: 0.0,
        attack_ms: 5.0,
        release_ms: 100.0,
    };
    let p = with(|p| p.compressor = Some(c));
    let input = sine(440.0, amp(-8.0), FS, 3 * FS as usize);
    let out = run(&p, &input, 480);
    // -8 dBFS está 12 dB acima de -20: com 4:1 sobram 3 dB, a saída fica em -17 dBFS
    let level = peak_db(&out[2 * FS as usize..]);
    assert!((level + 17.0).abs() < 0.5, "{level:.2} dBFS");
    // abaixo do limiar não muda nada
    assert!(tone_gain_db(&p, 440.0, amp(-30.0)).abs() < 0.01);
}

#[test]
fn compressor_pre_and_post_gain_are_plain_gains() {
    let c = Compressor {
        threshold_db: 0.0,
        ratio: 4.0,
        pre_gain_db: 6.0,
        post_gain_db: -2.0,
        attack_ms: 5.0,
        release_ms: 100.0,
    };
    let p = with(|p| p.compressor = Some(c));
    assert!((tone_gain_db(&p, 440.0, amp(-40.0)) - 4.0).abs() < 0.01);
}

fn esser() -> Ducker {
    Ducker {
        frequency_hz: 5000.0,
        width_q: 4.0,
        threshold_db: -24.0,
        max_attenuation_db: -20.0,
        attack_ms: 5.0,
        release_ms: 250.0,
    }
}

#[test]
fn de_esser_acts_on_its_band_and_leaves_the_rest() {
    let p = with(|p| p.de_esser = Some(esser()));
    // -10,5 dBFS na banda: 13,5 dB acima do limiar, 4:1 tira cerca de 10 dB
    let band = tone_gain_db(&p, 5000.0, 0.3);
    assert!((-12.0..-8.0).contains(&band), "na banda: {band:.2} dB");
    // fora da banda (voz) e abaixo do limiar (sussurro de sibilância): intactos
    assert!(tone_gain_db(&p, 400.0, 0.3).abs() < 0.3);
    assert!(tone_gain_db(&p, 5000.0, amp(-40.0)).abs() < 0.01);
}

#[test]
fn de_esser_never_goes_deeper_than_its_max_attenuation() {
    let mut d = esser();
    d.max_attenuation_db = -4.0;
    let p = with(|p| p.de_esser = Some(d));
    let band = tone_gain_db(&p, 5000.0, 0.9);
    assert!((band + 4.0).abs() < 0.3, "{band:.2} dB");
}

#[test]
fn de_popper_acts_on_the_low_band() {
    let popper = Ducker {
        frequency_hz: 150.0,
        width_q: 1.5,
        threshold_db: -30.0,
        max_attenuation_db: -20.0,
        attack_ms: 0.0,
        release_ms: 120.0,
    };
    let p = with(|p| p.de_popper = Some(popper));
    let band = tone_gain_db(&p, 150.0, 0.3);
    assert!(band < -6.0, "na banda: {band:.2} dB");
    assert!(tone_gain_db(&p, 3000.0, 0.3).abs() < 0.1);
}

#[test]
fn limiter_boosts_quiet_voice_and_never_passes_the_ceiling() {
    let l = HardLimiter {
        boost_db: 10.0,
        attack_ms: 2.5,
        release_ms: 200.0,
    };
    let p = with(|p| p.limiter = Some(l));
    assert!((tone_gain_db(&p, 440.0, amp(-40.0)) - 10.0).abs() < 0.01);
    let loud = sine(440.0, 0.9, FS, FS as usize);
    let out = run(&p, &loud, 480);
    let ceiling = amp(-1.0) as f32 + 1e-6;
    assert!(out.iter().all(|v| v.abs() <= ceiling), "passou de -1 dBFS");
}

fn noise(rng: &mut Rng, a: f64, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| (a * (2.0 * rng.next_f64() - 1.0)) as f32)
        .collect()
}

fn denoiser(max_attenuation_db: f64) -> NoiseReduction {
    NoiseReduction {
        sensitivity_db: 15.0,
        bias: 1.5,
        max_attenuation_db,
        release_ms: 200.0,
    }
}

#[test]
fn noise_reduction_with_no_attenuation_is_a_pure_delay_of_one_window() {
    let p = with(|p| p.noise_reduction = Some(denoiser(0.0)));
    let mut rng = Rng(7);
    let input = noise(&mut rng, 0.5, 4800);
    let out = run(&p, &input, 480);
    let lat = VoiceChain::new(FS, &p).unwrap().latency_frames();
    assert_eq!(lat, 128);
    let err = (lat..input.len())
        .map(|i| (out[i] - input[i - lat]).abs())
        .fold(0f32, f32::max);
    assert!(err < 1e-5, "erro máximo {err}");
    assert!(out[..lat].iter().all(|v| v.abs() < 1e-5));
}

#[test]
fn noise_reduction_attenuates_steady_noise_and_keeps_a_voice_over_it() {
    let p = with(|p| p.noise_reduction = Some(denoiser(-20.0)));
    let s = FS as usize;
    let mut rng = Rng(11);
    let hiss = noise(&mut rng, amp(-50.0), 4 * s);
    let out = run(&p, &hiss, 480);
    let reduced = rms_db(&out[3 * s..]) - rms_db(&hiss[3 * s..]);
    assert!(
        reduced < -15.0,
        "ruído estacionário reduziu só {reduced:.1} dB"
    );
    assert!(
        reduced > -24.0,
        "passou da atenuação máxima: {reduced:.1} dB"
    );

    // depois de 3 s só de ruído entra uma voz (tom de 1 kHz a -20 dBFS) sobre o mesmo ruído
    let mut mixed = noise(&mut rng, amp(-50.0), 3 * s);
    let voice = sine(1000.0, amp(-20.0), FS, s);
    mixed.extend(
        noise(&mut rng, amp(-50.0), s)
            .iter()
            .zip(&voice)
            .map(|(n, v)| n + v),
    );
    let out = run(&p, &mixed, 480);
    let tail = 3 * s + s / 4..4 * s;
    let (fit, _) = sine_fit(&out[tail], 1000.0 / FS);
    let kept = db(fit.sqrt() / (amp(-20.0) / 2f64.sqrt()));
    eprintln!("ruído estacionário {reduced:.1} dB, voz {kept:+.2} dB");
    assert!(kept > -1.5, "voz perdeu {:.2} dB", -kept);
}

#[test]
fn processing_is_independent_of_the_block_size() {
    let mut rng = Rng(3);
    let input = noise(&mut rng, 0.3, 9600);
    let p = Params {
        input_gain: 1.5,
        high_pass_hz: Some(80.0),
        de_popper: Some(Ducker {
            frequency_hz: 150.0,
            ..esser()
        }),
        noise_reduction: Some(denoiser(-15.0)),
        gate: Some(gate()),
        compressor: Some(Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            pre_gain_db: 2.0,
            post_gain_db: 1.0,
            attack_ms: 5.0,
            release_ms: 100.0,
        }),
        eq: Some([
            Band {
                kind: Kind::Peaking,
                f0: 200.0,
                gain_db: 3.0,
                q: 1.0,
            },
            Band {
                kind: Kind::Peaking,
                f0: 1000.0,
                gain_db: -3.0,
                q: 1.0,
            },
            Band {
                kind: Kind::Peaking,
                f0: 5000.0,
                gain_db: 3.0,
                q: 1.0,
            },
        ]),
        de_esser: Some(esser()),
        limiter: Some(HardLimiter {
            boost_db: 6.0,
            attack_ms: 2.5,
            release_ms: 200.0,
        }),
    };
    let whole = run(&p, &input, 9600);
    for block in [1, 7, 64, 480, 1000] {
        assert_eq!(run(&p, &input, block), whole, "bloco de {block}");
    }
}

#[test]
fn only_the_noise_reduction_delays_and_it_stays_within_three_milliseconds() {
    let all_but_noise = Params {
        high_pass_hz: Some(80.0),
        gate: Some(gate()),
        de_esser: Some(esser()),
        ..Params::default()
    };
    assert_eq!(
        VoiceChain::new(FS, &all_but_noise)
            .unwrap()
            .latency_frames(),
        0
    );
    let p = with(|p| p.noise_reduction = Some(denoiser(-20.0)));
    for fs in [44_100.0, 48_000.0, 96_000.0] {
        let lat = VoiceChain::new(fs, &p).unwrap().latency_frames();
        assert!(lat as f64 / fs * 1000.0 <= 3.0, "{fs} Hz: {lat} quadros");
    }
}

#[test]
fn non_finite_input_never_poisons_the_chain() {
    let p = with(|p| {
        p.compressor = Some(Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            pre_gain_db: 0.0,
            post_gain_db: 0.0,
            attack_ms: 5.0,
            release_ms: 100.0,
        });
        p.noise_reduction = Some(denoiser(-20.0));
        p.de_esser = Some(esser());
    });
    let mut input = sine(440.0, 0.3, FS, 4800);
    input[100] = f32::NAN;
    input[2000] = f32::INFINITY;
    let out = run(&p, &input, 480);
    assert!(out.iter().all(|v| v.is_finite()));
    let tail = peak_db(&out[3000..]);
    assert!(
        tail > -30.0,
        "a cadeia ficou muda depois do NaN: {tail:.1} dBFS"
    );
}

/// Parâmetros que a configuração nunca entrega (a validação os barra), mas que o DSP não pode transformar
/// em ruído estridente nem em silêncio com NaN.
#[test]
fn hostile_parameters_never_make_non_finite_audio() {
    for bad in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e300,
        -1e300,
        0.0,
    ] {
        let duck = Ducker {
            frequency_hz: bad,
            width_q: bad,
            threshold_db: bad,
            max_attenuation_db: bad,
            attack_ms: bad,
            release_ms: bad,
        };
        let p = Params {
            input_gain: bad,
            high_pass_hz: Some(bad),
            de_popper: Some(duck.clone()),
            noise_reduction: Some(NoiseReduction {
                sensitivity_db: bad,
                bias: bad,
                max_attenuation_db: bad,
                release_ms: bad,
            }),
            gate: Some(Gate {
                threshold_db: bad,
                max_attenuation_db: bad,
                attack_ms: bad,
                hold_ms: bad,
                release_ms: bad,
            }),
            compressor: Some(Compressor {
                threshold_db: bad,
                ratio: bad,
                pre_gain_db: bad,
                post_gain_db: bad,
                attack_ms: bad,
                release_ms: bad,
            }),
            eq: Some(
                [Band {
                    kind: Kind::Peaking,
                    f0: bad,
                    gain_db: bad,
                    q: bad,
                }; 3],
            ),
            de_esser: Some(duck),
            limiter: Some(HardLimiter {
                boost_db: bad,
                attack_ms: bad,
                release_ms: bad,
            }),
        };
        let mut rng = Rng(5);
        let input = noise(&mut rng, 0.3, 9600);
        let out = run(&p, &input, 480);
        assert!(out.iter().all(|v| v.is_finite()), "parâmetro {bad}");
    }
}
