//! Microphone voice chain settings, in the model of the Logitech G HUB "Blue VO!CE" panel: same section
//! names (`noiseReduction`, `gatingCompressor`, ...), same field names and same units (dB, Hz, ms), so a
//! G HUB preset's `settings` object deserializes straight into [`VoiceSettings`] and a number typed in the
//! G HUB means the same here. Fields a preset leaves out take the defaults below (G HUB saves a user preset
//! as the difference from its own defaults, so partial objects are normal).

use crate::validate::{check_range, Range};
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

/// Spectral noise reduction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct NoiseReduction {
    pub enabled: bool,
    /// SNR in dB a frequency bin needs to pass untouched; below it the bin is attenuated, down to zero SNR
    /// (bigger means more reduction).
    pub sensitivity: f64,
    /// Over-subtraction: how many times the estimated noise floor a bin must exceed to count as signal.
    pub bias: f64,
    /// Deepest attenuation, dB (negative).
    pub max_attenuation: f64,
    /// Time ms the attenuation takes to settle after the signal stops.
    pub release: f64,
}

impl Default for NoiseReduction {
    fn default() -> Self {
        NoiseReduction {
            enabled: false,
            sensitivity: 10.0,
            bias: 1.5,
            max_attenuation: -20.0,
            release: 200.0,
        }
    }
}

/// Noise gate and compressor (G HUB keeps both in one section).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct GatingCompressor {
    pub noise_gate_enabled: bool,
    /// Level in dBFS under which the gate closes.
    pub noise_gate_threshold: f64,
    /// Attenuation of the closed gate, dB (negative).
    pub noise_gate_max_attenuation: f64,
    /// ms the gate takes to open.
    pub noise_gate_attack: f64,
    /// ms the gate takes to close.
    pub noise_gate_release: f64,
    /// ms the gate stays open after the level falls under the threshold.
    pub noise_gate_hold_time: f64,
    pub compressor_enabled: bool,
    /// Level in dBFS above which the compressor acts.
    pub compressor_threshold: f64,
    /// Ratio `n` of `n:1`.
    pub compressor_ratio: f64,
    /// Gain in dB before the compressor.
    pub compressor_pre_gain: f64,
    /// Make-up gain in dB after the compressor.
    pub compressor_post_gain: f64,
    pub compressor_attack: f64,
    pub compressor_release: f64,
}

impl Default for GatingCompressor {
    fn default() -> Self {
        GatingCompressor {
            noise_gate_enabled: false,
            noise_gate_threshold: -50.0,
            noise_gate_max_attenuation: -20.0,
            noise_gate_attack: 5.0,
            noise_gate_release: 200.0,
            noise_gate_hold_time: 50.0,
            compressor_enabled: false,
            compressor_threshold: -20.0,
            compressor_ratio: 4.0,
            compressor_pre_gain: 0.0,
            compressor_post_gain: 0.0,
            compressor_attack: 0.0,
            compressor_release: 200.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct HighPassFilter {
    pub enabled: bool,
    /// Cut-off in Hz.
    pub frequency: f64,
}

impl Default for HighPassFilter {
    fn default() -> Self {
        HighPassFilter {
            enabled: false,
            frequency: 80.0,
        }
    }
}

/// One of the three EQ bands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct VoiceEqBand {
    pub frequency: f64,
    pub gain: f64,
    pub q: f64,
}

impl VoiceEqBand {
    fn at(frequency: f64) -> VoiceEqBand {
        VoiceEqBand {
            frequency,
            gain: 0.0,
            q: 1.0,
        }
    }
}

impl Default for VoiceEqBand {
    fn default() -> Self {
        VoiceEqBand::at(1000.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct MultiBandEq {
    pub enabled: bool,
    pub low_band_filter: VoiceEqBand,
    pub mid_band_filter: VoiceEqBand,
    pub high_band_filter: VoiceEqBand,
}

impl Default for MultiBandEq {
    fn default() -> Self {
        MultiBandEq {
            enabled: false,
            low_band_filter: VoiceEqBand::at(200.0),
            mid_band_filter: VoiceEqBand::at(1000.0),
            high_band_filter: VoiceEqBand::at(5000.0),
        }
    }
}

/// Which band attenuator a [`BandDucker`] is. Only the defaults of the fields a preset leaves out differ.
pub trait DuckerKind {
    const FREQUENCY: f64;
    const WIDTH: f64;
    const THRESHOLD: f64;
    const ATTACK: f64;
    const RELEASE: f64;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Popper;

#[derive(Debug, Clone, PartialEq)]
pub struct Esser;

impl DuckerKind for Popper {
    const FREQUENCY: f64 = 150.0;
    const WIDTH: f64 = 1.5;
    const THRESHOLD: f64 = -30.0;
    const ATTACK: f64 = 0.0;
    const RELEASE: f64 = 120.0;
}

impl DuckerKind for Esser {
    const FREQUENCY: f64 = 5000.0;
    const WIDTH: f64 = 4.0;
    const THRESHOLD: f64 = -24.0;
    const ATTACK: f64 = 5.0;
    const RELEASE: f64 = 250.0;
}

pub type DePopper = BandDucker<Popper>;
pub type DeEsser = BandDucker<Esser>;

/// Band attenuator: the de-popper (low plosives) and the de-esser (high sibilance) share these fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    default,
    bound = "K: DuckerKind"
)]
pub struct BandDucker<K> {
    pub enabled: bool,
    /// Centre of the band in Hz.
    pub frequency: f64,
    /// Width of the band, as the Q of its band-pass.
    pub width: f64,
    /// Band level in dBFS above which the band is attenuated.
    pub threshold: f64,
    /// Deepest attenuation, dB (negative).
    pub max_attenuation: f64,
    pub attack: f64,
    pub release: f64,
    #[serde(skip)]
    kind: PhantomData<K>,
}

impl<K: DuckerKind> Default for BandDucker<K> {
    fn default() -> Self {
        BandDucker {
            enabled: false,
            frequency: K::FREQUENCY,
            width: K::WIDTH,
            threshold: K::THRESHOLD,
            max_attenuation: -20.0,
            attack: K::ATTACK,
            release: K::RELEASE,
            kind: PhantomData,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct HardLimiter {
    pub enabled: bool,
    pub attack: f64,
    pub release: f64,
    /// Gain in dB pushed into the limiter.
    pub boost: f64,
}

impl Default for HardLimiter {
    fn default() -> Self {
        HardLimiter {
            enabled: false,
            attack: 0.0,
            release: 200.0,
            boost: 6.0,
        }
    }
}

/// The whole chain. `enabled` is the master switch; each stage has its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct VoiceSettings {
    pub enabled: bool,
    pub noise_reduction: NoiseReduction,
    pub gating_compressor: GatingCompressor,
    pub high_pass_filter: HighPassFilter,
    pub multi_band_eq: MultiBandEq,
    pub de_popper: DePopper,
    pub de_esser: DeEsser,
    pub hard_limiter: HardLimiter,
    /// Linear gain at the chain's input, 1 = unchanged.
    pub input_gain: f64,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings {
            enabled: false,
            noise_reduction: NoiseReduction::default(),
            gating_compressor: GatingCompressor::default(),
            high_pass_filter: HighPassFilter::default(),
            multi_band_eq: MultiBandEq::default(),
            de_popper: DePopper::default(),
            de_esser: DeEsser::default(),
            hard_limiter: HardLimiter::default(),
            input_gain: 1.0,
        }
    }
}

const TIME_MS: Range = (0.0, 5000.0);
const ATTENUATION_DB: Range = (-100.0, 0.0);
const LEVEL_DB: Range = (-100.0, 0.0);
const HZ: Range = (20.0, 20_000.0);
const EQ_GAIN_DB: Range = (-24.0, 24.0);
const Q: Range = (0.1, 30.0);
const STAGE_GAIN_DB: Range = (-24.0, 36.0);
const RATIO: Range = (1.0, 100.0);
const SENSITIVITY_DB: Range = (0.0, 60.0);
const BIAS: Range = (0.5, 4.0);
const INPUT_GAIN: Range = (0.0, 8.0);

/// Range checks of every number in the chain, enabled or not; errors are appended to `errs` with paths
/// under `path` (e.g. `input.voice`).
pub fn validate(errs: &mut Vec<String>, path: &str, v: &VoiceSettings) {
    let mut check = |name: &str, value: f64, range: Range| {
        check_range(errs, &format!("{path}.{name}"), value, range);
    };
    check("inputGain", v.input_gain, INPUT_GAIN);
    let n = &v.noise_reduction;
    check("noiseReduction.sensitivity", n.sensitivity, SENSITIVITY_DB);
    check("noiseReduction.bias", n.bias, BIAS);
    check(
        "noiseReduction.maxAttenuation",
        n.max_attenuation,
        ATTENUATION_DB,
    );
    check("noiseReduction.release", n.release, TIME_MS);
    check("highPassFilter.frequency", v.high_pass_filter.frequency, HZ);
    let g = &v.gating_compressor;
    check(
        "gatingCompressor.noiseGateThreshold",
        g.noise_gate_threshold,
        LEVEL_DB,
    );
    check(
        "gatingCompressor.noiseGateMaxAttenuation",
        g.noise_gate_max_attenuation,
        ATTENUATION_DB,
    );
    check(
        "gatingCompressor.noiseGateAttack",
        g.noise_gate_attack,
        TIME_MS,
    );
    check(
        "gatingCompressor.noiseGateRelease",
        g.noise_gate_release,
        TIME_MS,
    );
    check(
        "gatingCompressor.noiseGateHoldTime",
        g.noise_gate_hold_time,
        TIME_MS,
    );
    check(
        "gatingCompressor.compressorThreshold",
        g.compressor_threshold,
        LEVEL_DB,
    );
    check(
        "gatingCompressor.compressorRatio",
        g.compressor_ratio,
        RATIO,
    );
    check(
        "gatingCompressor.compressorPreGain",
        g.compressor_pre_gain,
        STAGE_GAIN_DB,
    );
    check(
        "gatingCompressor.compressorPostGain",
        g.compressor_post_gain,
        STAGE_GAIN_DB,
    );
    check(
        "gatingCompressor.compressorAttack",
        g.compressor_attack,
        TIME_MS,
    );
    check(
        "gatingCompressor.compressorRelease",
        g.compressor_release,
        TIME_MS,
    );
    validate_eq(errs, path, &v.multi_band_eq);
    validate_ducker(errs, &format!("{path}.dePopper"), &v.de_popper);
    validate_ducker(errs, &format!("{path}.deEsser"), &v.de_esser);
    let l = &v.hard_limiter;
    check_range(
        errs,
        &format!("{path}.hardLimiter.attack"),
        l.attack,
        TIME_MS,
    );
    check_range(
        errs,
        &format!("{path}.hardLimiter.release"),
        l.release,
        TIME_MS,
    );
    check_range(
        errs,
        &format!("{path}.hardLimiter.boost"),
        l.boost,
        STAGE_GAIN_DB,
    );
}

fn validate_eq(errs: &mut Vec<String>, path: &str, eq: &MultiBandEq) {
    let bands = [
        ("lowBandFilter", &eq.low_band_filter),
        ("midBandFilter", &eq.mid_band_filter),
        ("highBandFilter", &eq.high_band_filter),
    ];
    for (name, b) in bands {
        let p = format!("{path}.multiBandEq.{name}");
        check_range(errs, &format!("{p}.frequency"), b.frequency, HZ);
        check_range(errs, &format!("{p}.gain"), b.gain, EQ_GAIN_DB);
        check_range(errs, &format!("{p}.q"), b.q, Q);
    }
}

fn validate_ducker<K>(errs: &mut Vec<String>, path: &str, d: &BandDucker<K>) {
    check_range(errs, &format!("{path}.frequency"), d.frequency, HZ);
    check_range(errs, &format!("{path}.width"), d.width, Q);
    check_range(errs, &format!("{path}.threshold"), d.threshold, LEVEL_DB);
    check_range(
        errs,
        &format!("{path}.maxAttenuation"),
        d.max_attenuation,
        ATTENUATION_DB,
    );
    check_range(errs, &format!("{path}.attack"), d.attack, TIME_MS);
    check_range(errs, &format!("{path}.release"), d.release, TIME_MS);
}
