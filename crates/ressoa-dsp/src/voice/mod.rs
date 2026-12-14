//! Cadeia de voz do microfone, com os parâmetros e as unidades do "Blue VO!CE" do G HUB (dB, Hz, ms).
//!
//! Ordem das etapas: ganho de entrada, passa-alta, de-popper, redução de ruído, noise gate, compressor,
//! EQ de 3 bandas, de-esser, limitador. Mono, `f32`, no lugar. Tudo é alocado em [`VoiceChain::new`] e
//! `process` não aloca; etapa desligada não entra na lista (custo zero) e, sem nenhuma etapa, `new` devolve
//! `None`. Só a redução de ruído atrasa o sinal ([`VoiceChain::latency_frames`]).
//!
//! Os algoritmos são nossos (o G HUB não publica os dele): o que vale do G HUB são os nomes, as unidades e
//! o sentido de cada número, descritos em cada tipo.

mod compressor;
mod ducker;
mod gate;
mod limiter;
mod noise;

use crate::biquad::{Band, Kind};
use crate::chain::Chain;
use compressor::CompressorStage;
use ducker::DuckerStage;
use gate::GateStage;
use limiter::HardLimiterStage;
use noise::NoiseReducer;

/// Neper por dB (`ln 10 / 20`) e o inverso: conversões de ganho feitas com `exp` e `ln`.
const NEPER_PER_DB: f32 = 0.115_129_25;
const DB_PER_NEPER: f32 = 8.685_889;
/// Q do passa-alta (Butterworth).
const HIGH_PASS_Q: f64 = 0.707;
/// Limites dos ganhos pedidos: ±120 dB por etapa e ganho linear de entrada até 1000.
const MAX_DB: f64 = 120.0;
const MAX_LINEAR_GAIN: f64 = 1000.0;

/// Uma etapa da cadeia: processa um bloco mono no lugar.
trait Stage: Send {
    fn process(&mut self, buf: &mut [f32]);

    /// Atraso que a etapa impõe ao sinal, em quadros.
    fn latency(&self) -> usize {
        0
    }
}

/// Os biquads (passa-alta, EQ) são o `Chain` do EQ dos canais.
impl Stage for Chain {
    fn process(&mut self, buf: &mut [f32]) {
        Chain::process(self, buf);
    }
}

/// Redução de ruído espectral.
#[derive(Clone, Debug, PartialEq)]
pub struct NoiseReduction {
    /// SNR em dB que um bin de frequência precisa ter para passar intacto; abaixo disso ele é atenuado,
    /// até a atenuação máxima em SNR 0 (maior = mais redução).
    pub sensitivity_db: f64,
    /// Sobresubtração: quantas vezes o piso de ruído estimado um bin precisa superar para valer como sinal.
    pub bias: f64,
    /// Atenuação mais funda, em dB (negativa).
    pub max_attenuation_db: f64,
    /// Tempo em ms que a atenuação leva para assentar depois que o sinal some.
    pub release_ms: f64,
}

/// Noise gate.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    /// Nível de pico em dBFS abaixo do qual o gate fecha.
    pub threshold_db: f64,
    /// Atenuação do gate fechado, em dB (negativa).
    pub max_attenuation_db: f64,
    pub attack_ms: f64,
    /// Tempo que o gate segue aberto depois que o nível cai abaixo do limiar.
    pub hold_ms: f64,
    pub release_ms: f64,
}

/// Compressor: ganho antes, compressão acima do limiar e ganho de compensação depois.
#[derive(Clone, Debug, PartialEq)]
pub struct Compressor {
    pub threshold_db: f64,
    /// Razão `n` de `n:1`.
    pub ratio: f64,
    pub pre_gain_db: f64,
    pub post_gain_db: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
}

/// Atenuador de banda: o de-esser (sibilância) e o de-popper (estouros de plosivas) são o mesmo bloco em
/// outra frequência.
#[derive(Clone, Debug, PartialEq)]
pub struct Ducker {
    pub frequency_hz: f64,
    /// Largura da banda, como Q do passa-banda que a isola.
    pub width_q: f64,
    /// Nível da banda em dBFS acima do qual ela é atenuada.
    pub threshold_db: f64,
    /// Atenuação mais funda da banda, em dB (negativa).
    pub max_attenuation_db: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
}

/// Limitador de pico de teto fixo (-1 dBFS), com ganho de entrada.
#[derive(Clone, Debug, PartialEq)]
pub struct HardLimiter {
    pub boost_db: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
}

/// Parâmetros da cadeia; `None` é etapa desligada.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Ganho linear na entrada da cadeia, 1 = intacto.
    pub input_gain: f64,
    /// Frequência de corte do passa-alta, Hz.
    pub high_pass_hz: Option<f64>,
    pub de_popper: Option<Ducker>,
    pub noise_reduction: Option<NoiseReduction>,
    pub gate: Option<Gate>,
    pub compressor: Option<Compressor>,
    /// Três bandas (grave, médio, agudo), em geral `Kind::Peaking`.
    pub eq: Option<[Band; 3]>,
    pub de_esser: Option<Ducker>,
    pub limiter: Option<HardLimiter>,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            input_gain: 1.0,
            high_pass_hz: None,
            de_popper: None,
            noise_reduction: None,
            gate: None,
            compressor: None,
            eq: None,
            de_esser: None,
            limiter: None,
        }
    }
}

/// A cadeia montada para uma taxa de amostragem.
pub struct VoiceChain {
    input_gain: f32,
    stages: Vec<Box<dyn Stage>>,
}

impl VoiceChain {
    /// Monta a cadeia para `fs` Hz. `None` quando não há o que fazer (nenhuma etapa e ganho 1).
    pub fn new(fs: f64, p: &Params) -> Option<VoiceChain> {
        let mut stages: Vec<Box<dyn Stage>> = Vec::new();
        stages.extend(p.high_pass_hz.map(|hz| high_pass(fs, hz)));
        stages.extend(p.de_popper.as_ref().map(|d| boxed(DuckerStage::new(fs, d))));
        stages.extend(
            p.noise_reduction
                .as_ref()
                .map(|n| boxed(NoiseReducer::new(fs, n))),
        );
        stages.extend(p.gate.as_ref().map(|g| boxed(GateStage::new(fs, g))));
        stages.extend(
            p.compressor
                .as_ref()
                .map(|c| boxed(CompressorStage::new(fs, c))),
        );
        stages.extend(
            p.eq.as_ref()
                .map(|bands| boxed(Chain::new(1, fs, bands, 0.0))),
        );
        stages.extend(p.de_esser.as_ref().map(|d| boxed(DuckerStage::new(fs, d))));
        stages.extend(
            p.limiter
                .as_ref()
                .map(|l| boxed(HardLimiterStage::new(fs, l))),
        );
        let input_gain = finite_or(p.input_gain, 1.0).clamp(0.0, MAX_LINEAR_GAIN) as f32;
        (!stages.is_empty() || input_gain != 1.0).then_some(VoiceChain { input_gain, stages })
    }

    /// Atraso total da cadeia em quadros.
    pub fn latency_frames(&self) -> usize {
        self.stages.iter().map(|s| s.latency()).sum()
    }

    /// Processa `buf` (mono) no lugar. Amostras não finitas entram como 0.
    pub fn process(&mut self, buf: &mut [f32]) {
        sanitize(buf, self.input_gain);
        for stage in &mut self.stages {
            stage.process(buf);
        }
    }
}

fn boxed(stage: impl Stage + 'static) -> Box<dyn Stage> {
    Box::new(stage)
}

fn high_pass(fs: f64, hz: f64) -> Box<dyn Stage> {
    let band = Band {
        kind: Kind::HighPass,
        f0: hz,
        gain_db: 0.0,
        q: HIGH_PASS_Q,
    };
    boxed(Chain::new(1, fs, &[band], 0.0))
}

/// Zera o que não é finito e aplica o ganho de entrada.
fn sanitize(buf: &mut [f32], gain: f32) {
    for s in buf {
        *s = if s.is_finite() { *s * gain } else { 0.0 };
    }
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Ganho linear de `db` dB (não finito vale 0 dB; limitado a ±120 dB).
fn lin(db: f64) -> f32 {
    10f64.powf(finite_or(db, 0.0).clamp(-MAX_DB, MAX_DB) / 20.0) as f32
}

/// Coeficiente do filtro de um polo que leva `ms` milissegundos (constante de tempo) a `fs` Hz; 0 ms (ou
/// valor inválido) é instantâneo.
fn pole(ms: f64, fs: f64) -> f32 {
    if ms.is_finite() && ms > 0.0 && fs > 0.0 {
        (-1.0 / (fs * ms / 1000.0)).exp() as f32
    } else {
        0.0
    }
}

/// Um passo do filtro de um polo em direção a `target`.
#[inline]
fn follow(state: f32, target: f32, coef: f32) -> f32 {
    target + (state - target) * coef
}

/// Detector de pico: sobe na hora e desce com o coeficiente `decay`.
#[inline]
fn peak(env: f32, level: f32, decay: f32) -> f32 {
    if level > env {
        level
    } else {
        follow(env, level, decay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_to_do_builds_nothing() {
        assert!(VoiceChain::new(48_000.0, &Params::default()).is_none());
        let louder = Params {
            input_gain: 2.0,
            ..Params::default()
        };
        assert!(VoiceChain::new(48_000.0, &louder).is_some());
    }

    #[test]
    fn input_gain_scales_and_non_finite_samples_become_silence() {
        let p = Params {
            input_gain: 0.5,
            ..Params::default()
        };
        let mut c = VoiceChain::new(48_000.0, &p).unwrap();
        let mut buf = [0.5, f32::NAN, f32::INFINITY, -0.25];
        c.process(&mut buf);
        assert_eq!(buf, [0.25, 0.0, 0.0, -0.125]);
    }

    #[test]
    fn pole_is_instant_at_zero_and_reaches_63_percent_in_one_time_constant() {
        assert_eq!(pole(0.0, 48_000.0), 0.0);
        assert_eq!(pole(f64::NAN, 48_000.0), 0.0);
        let c = pole(10.0, 48_000.0);
        let mut y = 0.0;
        for _ in 0..480 {
            y = follow(y, 1.0, c);
        }
        assert!((y - 0.632).abs() < 0.005, "{y}");
    }
}
