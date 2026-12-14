//! `dspbench`: CPU cost of each DSP block on 10 s of 48 kHz stereo, in milliseconds of CPU per second of
//! audio (1 ms/s = 0.1 % of a core), processed in 480-frame periods like the engine.
use ressoa_dsp::chain::Chain;
use ressoa_dsp::limiter::{barrier, Limiter};
use ressoa_dsp::resample::Resampler;
use ressoa_dsp::spatial::{layout, Spatial, BLOCK};
use ressoa_dsp::voice::{
    Compressor, Ducker, Gate, HardLimiter, NoiseReduction, Params, VoiceChain,
};
use ressoa_dsp::{Band, Kind, Spatializer};
use std::time::Instant;

const FS: f64 = 48_000.0;
const N: usize = 480;
const PERIODS: usize = 1000;

fn report(label: &str, t: Instant) {
    println!(
        "{label:<28} {:7.2} ms/s",
        t.elapsed().as_secs_f64() * 1e3 / (PERIODS as f64 * N as f64 / FS)
    );
}

fn signal() -> Vec<f32> {
    (0..N * 2)
        .map(|i| ((i as f32) * 0.01).sin() * 0.25)
        .collect()
}

/// Ruído branco de ±0,25 (xorshift), para o pior caso: todos os canais com sinal.
fn noise(n: usize) -> Vec<f32> {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    (0..n)
        .map(|_| {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            ((s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 23) as f32 - 1.0)
                * 0.25
        })
        .collect()
}

/// Melhor de 5 execuções de `PERIODS` períodos: o PC está sempre ocupado com outras coisas e o mínimo é a
/// medida que mais se aproxima do custo real.
fn best(label: &str, mut period: impl FnMut()) {
    let mut least = f64::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..PERIODS {
            period();
        }
        least = least.min(t.elapsed().as_secs_f64());
    }
    println!(
        "{label:<28} {:7.2} ms/s (melhor de 5)",
        least * 1e3 / (PERIODS as f64 * N as f64 / FS)
    );
}

/// Custo do som espacial (CA3, CA4, CA6): 7.1 virtual com todos os canais, 7.1 só com a frente (jogo
/// estéreo), Super Stereo e desligado, e o atraso adicional.
fn spatial() {
    let mask = 0x63F;
    let loud8 = noise(N * 8);
    let mut front8 = vec![0.0f32; N * 8];
    let (front, _) = front8.as_chunks_mut::<8>();
    for (f, n) in front.iter_mut().zip(noise(N * 2).as_chunks::<2>().0) {
        f[..2].copy_from_slice(n);
    }
    let mut dry = vec![0.0f32; N * 2];
    let mut sp = Spatializer::surround(8, mask, FS).expect("HRTF de 48 kHz");
    sp.set(true);
    best("7.1 virtual (8 canais)", || {
        sp.run(&loud8, &mut dry, false);
    });
    best("7.1 virtual (jogo estéreo)", || {
        sp.run(&front8, &mut dry, false);
    });
    let mut ss = Spatializer::stereo(FS).expect("HRTF de 48 kHz");
    let stereo = noise(N * 2);
    let mut buf = stereo.clone();
    ss.set(true);
    best("Super Stereo (estéreo)", || {
        buf.copy_from_slice(&stereo);
        ss.run_inplace(&mut buf);
    });
    ss.set(false);
    for _ in 0..4 {
        ss.run_inplace(&mut buf);
    }
    best("Super Stereo desligado", || {
        if ss.active() {
            ss.run_inplace(&mut buf);
        }
    });
    latency();
}

/// Atraso adicional: do impulso de entrada ao primeiro quadro com 10 % do pico, e o atraso do bloco.
fn latency() {
    let feeds = layout(8, 0x63F).expect("máscara 7.1");
    let mut core = Spatial::new(&feeds, FS, true).expect("HRTF de 48 kHz");
    let frames = 1024;
    let ms = |f: usize| f as f64 * 1e3 / FS;
    let mut worst = 0usize;
    for c in [0usize, 1, 2, 4, 5, 6, 7] {
        let mut input = vec![0.0f32; frames * 8];
        input[c] = 1.0;
        let mut out = vec![0.0f32; frames * 2];
        core.reset();
        core.process(&input, &mut out);
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let first = out
            .as_chunks::<2>()
            .0
            .iter()
            .position(|f| f[0].abs().max(f[1].abs()) >= 0.1 * peak)
            .unwrap_or(frames);
        worst = worst.max(first);
    }
    println!(
        "{:<28} {:7.2} ms (bloco {:.2} ms, limite 3 ms)",
        "atraso adicional (7.1)",
        ms(worst),
        ms(BLOCK)
    );
}

/// Parâmetros do preset "Broadcaster 1" do G HUB, a cadeia de voz completa.
fn broadcaster_1() -> Params {
    let eq = |f0, gain_db, q| Band {
        kind: Kind::Peaking,
        f0,
        gain_db,
        q,
    };
    let duck = |frequency_hz, width_q, threshold_db, attack_ms, release_ms| Ducker {
        frequency_hz,
        width_q,
        threshold_db,
        max_attenuation_db: -20.0,
        attack_ms,
        release_ms,
    };
    Params {
        input_gain: 1.0,
        high_pass_hz: Some(70.0),
        de_popper: Some(duck(170.0, 1.5, -15.0, 0.0, 120.0)),
        noise_reduction: Some(NoiseReduction {
            sensitivity_db: 5.0,
            bias: 2.0,
            max_attenuation_db: -10.0,
            release_ms: 270.0,
        }),
        gate: Some(Gate {
            threshold_db: -50.0,
            max_attenuation_db: -20.0,
            attack_ms: 5.0,
            hold_ms: 50.0,
            release_ms: 200.0,
        }),
        compressor: Some(Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            pre_gain_db: 8.0,
            post_gain_db: 2.0,
            attack_ms: 100.0,
            release_ms: 290.0,
        }),
        eq: Some([
            eq(150.0, 11.0, 0.5),
            eq(400.0, -12.0, 1.0),
            eq(6200.0, 8.0, 5.0),
        ]),
        de_esser: Some(duck(5500.0, 4.0, -17.0, 5.0, 250.0)),
        limiter: Some(HardLimiter {
            boost_db: 10.0,
            attack_ms: 5.0,
            release_ms: 250.0,
        }),
    }
}

/// Custo da cadeia de voz do microfone (CA5, CA6): mono, ruído branco de ±0,25 (todas as etapas ativas) em
/// períodos de 480 quadros. Desligada não há cadeia (`None` no motor): custo zero.
fn voice() {
    let full = broadcaster_1();
    let only = |f: fn(&mut Params, &Params)| {
        let mut p = Params::default();
        f(&mut p, &full);
        p
    };
    let cases: [(&str, Params); 5] = [
        ("voz: EQ 3 bandas", only(|p, f| p.eq = f.eq)),
        (
            "voz: gate + compressor",
            only(|p, f| {
                p.gate = f.gate.clone();
                p.compressor = f.compressor.clone();
            }),
        ),
        (
            "voz: de-esser + de-popper",
            only(|p, f| {
                p.de_esser = f.de_esser.clone();
                p.de_popper = f.de_popper.clone();
            }),
        ),
        (
            "voz: redução de ruído",
            only(|p, f| p.noise_reduction = f.noise_reduction.clone()),
        ),
        ("voz: cadeia completa", full.clone()),
    ];
    let input = noise(N);
    let mut buf = input.clone();
    for (label, params) in cases {
        let mut chain = VoiceChain::new(FS, &params).expect("etapas ligadas");
        best(label, || {
            buf.copy_from_slice(&input);
            chain.process(&mut buf);
        });
    }
    voice_latency(&full);
}

/// Atraso adicional da cadeia de voz: o do impulso medido na redução de ruído sem atenuação (o único
/// bloco que atrasa) e o declarado pela cadeia completa.
fn voice_latency(full: &Params) {
    let delayed = Params {
        noise_reduction: Some(NoiseReduction {
            sensitivity_db: 5.0,
            bias: 1.0,
            max_attenuation_db: 0.0,
            release_ms: 0.0,
        }),
        ..Params::default()
    };
    let mut chain = VoiceChain::new(FS, &delayed).expect("redução de ruído");
    let mut impulse = vec![0.0f32; 1024];
    impulse[0] = 1.0;
    chain.process(&mut impulse);
    let at = impulse
        .iter()
        .enumerate()
        .fold(
            (0, 0.0f32),
            |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m },
        )
        .0;
    let declared = VoiceChain::new(FS, full).expect("cadeia").latency_frames();
    println!(
        "{:<28} {:7.2} ms (declarado {:.2} ms, limite 3 ms)",
        "atraso adicional (voz)",
        at as f64 * 1e3 / FS,
        declared as f64 * 1e3 / FS
    );
}

pub fn run() -> i32 {
    let input = signal();
    let mut buf = vec![0f32; N * 2];
    let bands: Vec<Band> = (0..10)
        .map(|i| Band {
            kind: Kind::Peaking,
            f0: 31.0 * 2f64.powi(i),
            gain_db: 3.0,
            q: 0.707,
        })
        .collect();
    let mut chain = Chain::new(2, FS, &bands, 0.0);
    let t = Instant::now();
    for _ in 0..PERIODS {
        buf.copy_from_slice(&input);
        chain.process(&mut buf);
    }
    report("EQ 10 bandas (estéreo)", t);

    let mut rs = Resampler::new(2);
    let fifo: Vec<f32> = (0..N * 4)
        .map(|i| ((i as f32) * 0.01).sin() * 0.25)
        .collect();
    let t = Instant::now();
    for _ in 0..PERIODS {
        let _ = rs.process(&fifo, 1.000_05, &mut buf);
    }
    report("reamostrador (estéreo)", t);

    let mut lim = Limiter::new(FS, 2);
    let t = Instant::now();
    for _ in 0..PERIODS {
        buf.copy_from_slice(&input);
        lim.process(&mut buf);
        barrier(&mut buf);
    }
    report("limitador + barreira", t);
    spatial();
    voice();
    0
}
