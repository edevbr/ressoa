//! Voice chain of the mic relay: turns the `[input.voice]` settings (the G HUB Blue VO!CE model, in its
//! units) into the DSP chain. The G HUB's sections map one to one; the EQ bands are peaking filters.

use ressoa_config::voice::{BandDucker, VoiceSettings};
use ressoa_dsp::voice::{self as dsp, Params, VoiceChain};
use ressoa_dsp::{Band, Kind};

/// The chain for the mic at `fs` Hz. `None` when the voice chain is off or has nothing enabled, so the
/// relay then runs exactly as without it (no cost).
pub fn chain(v: &VoiceSettings, fs: f64) -> Option<VoiceChain> {
    if !v.enabled {
        return None;
    }
    VoiceChain::new(fs, &params(v))
}

/// The `engine.log` line for a mic relay that starts with a voice chain, saying why it is on.
pub fn started_line(preset: Option<&str>, chain: &VoiceChain, fs: f64) -> String {
    format!(
        "mic: cadeia de voz ligada porque input.voice.enabled = true (preset {}; atraso {:.2} ms)",
        preset.unwrap_or("manual"),
        chain.latency_frames() as f64 * 1000.0 / fs
    )
}

fn params(v: &VoiceSettings) -> Params {
    let g = &v.gating_compressor;
    let n = &v.noise_reduction;
    Params {
        input_gain: v.input_gain,
        high_pass_hz: v
            .high_pass_filter
            .enabled
            .then_some(v.high_pass_filter.frequency),
        de_popper: v.de_popper.enabled.then(|| ducker(&v.de_popper)),
        noise_reduction: n.enabled.then_some(dsp::NoiseReduction {
            sensitivity_db: n.sensitivity,
            bias: n.bias,
            max_attenuation_db: n.max_attenuation,
            release_ms: n.release,
        }),
        gate: g.noise_gate_enabled.then_some(dsp::Gate {
            threshold_db: g.noise_gate_threshold,
            max_attenuation_db: g.noise_gate_max_attenuation,
            attack_ms: g.noise_gate_attack,
            hold_ms: g.noise_gate_hold_time,
            release_ms: g.noise_gate_release,
        }),
        compressor: g.compressor_enabled.then_some(dsp::Compressor {
            threshold_db: g.compressor_threshold,
            ratio: g.compressor_ratio,
            pre_gain_db: g.compressor_pre_gain,
            post_gain_db: g.compressor_post_gain,
            attack_ms: g.compressor_attack,
            release_ms: g.compressor_release,
        }),
        eq: v.multi_band_eq.enabled.then(|| eq(v)),
        de_esser: v.de_esser.enabled.then(|| ducker(&v.de_esser)),
        limiter: v.hard_limiter.enabled.then_some(dsp::HardLimiter {
            boost_db: v.hard_limiter.boost,
            attack_ms: v.hard_limiter.attack,
            release_ms: v.hard_limiter.release,
        }),
    }
}

fn ducker<K>(d: &BandDucker<K>) -> dsp::Ducker {
    dsp::Ducker {
        frequency_hz: d.frequency,
        width_q: d.width,
        threshold_db: d.threshold,
        max_attenuation_db: d.max_attenuation,
        attack_ms: d.attack,
        release_ms: d.release,
    }
}

fn eq(v: &VoiceSettings) -> [Band; 3] {
    let e = &v.multi_band_eq;
    [&e.low_band_filter, &e.mid_band_filter, &e.high_band_filter].map(|b| Band {
        kind: Kind::Peaking,
        f0: b.frequency,
        gain_db: b.gain,
        q: b.q,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ressoa_config::mic_presets;

    const FS: f64 = 48_000.0;

    /// Two seconds of speech-like signal: a pulsed 150 Hz voice with harmonics over steady hiss, with a
    /// plosive burst and a sibilant burst.
    fn speech() -> Vec<f32> {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        (0..2 * FS as usize)
            .map(|i| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let hiss = ((seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.004;
                let t = i as f64 / FS;
                let on = f64::from((t * 3.0).fract() < 0.6);
                let voice: f64 = (1..=6)
                    .map(|h| {
                        (2.0 * std::f64::consts::PI * 150.0 * f64::from(h) * t).sin() / f64::from(h)
                    })
                    .sum();
                let sibilant = if (0.9..1.0).contains(&t) {
                    0.2 * (2.0 * std::f64::consts::PI * 5200.0 * t).sin()
                } else {
                    0.0
                };
                (on * 0.25 * voice + sibilant + hiss) as f32
            })
            .collect()
    }

    #[test]
    fn the_log_line_says_why_the_chain_is_on_and_what_it_costs_in_delay() {
        let mut v = VoiceSettings {
            enabled: true,
            ..VoiceSettings::default()
        };
        v.noise_reduction.enabled = true;
        let c = chain(&v, FS).unwrap();
        let line = started_line(Some("AM"), &c, FS);
        assert_eq!(
            line,
            "mic: cadeia de voz ligada porque input.voice.enabled = true (preset AM; atraso 2.67 ms)"
        );
        assert!(started_line(None, &c, FS).contains("preset manual"));
    }

    #[test]
    fn disabled_or_empty_settings_build_no_chain() {
        let mut v = VoiceSettings::default();
        v.hard_limiter.enabled = true;
        assert!(chain(&v, FS).is_none(), "master switch off");
        v.enabled = true;
        assert!(chain(&v, FS).is_some());
        v.hard_limiter.enabled = false;
        assert!(chain(&v, FS).is_none(), "nothing enabled");
    }

    #[test]
    fn every_embedded_preset_builds_runs_clean_and_stays_within_the_latency_budget() {
        let input = speech();
        for p in mic_presets::library().unwrap() {
            let mut settings = p.settings.clone();
            settings.enabled = true;
            let Some(mut c) = chain(&settings, FS) else {
                panic!("{}: sem etapas ligadas", p.name);
            };
            assert!(
                c.latency_frames() as f64 / FS * 1000.0 <= 3.0,
                "{}: {} quadros",
                p.name,
                c.latency_frames()
            );
            let mut out = input.clone();
            out.chunks_mut(480).for_each(|b| c.process(b));
            assert!(out.iter().all(|v| v.is_finite()), "{}", p.name);
            let peak = out.iter().fold(0f32, |m, v| m.max(v.abs()));
            let ceiling = if settings.hard_limiter.enabled {
                0.8913
            } else {
                40.0
            };
            assert!(peak <= ceiling, "{}: pico {peak}", p.name);
            assert!(peak > 1e-3, "{}: saída muda", p.name);
        }
    }
}
