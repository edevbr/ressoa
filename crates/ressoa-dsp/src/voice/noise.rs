//! Redução de ruído espectral leve (STFT de 128 pontos, passo de 64, janela raiz de Hann).
//!
//! Por bin: a potência média (suavizada em 16 ms) e um piso de ruído (mínimo dessa média, que só sobe
//! 1 dB/s) dão a relação sinal/ruído; o ganho vai de 1, com SNR igual à sensibilidade ou mais, até a
//! atenuação máxima, com SNR 0 ou menos (linear em dB), e é suavizado no tempo (sobe em 4 ms, desce com o
//! `release`). Atraso fixo de uma janela: 128 quadros, 2,67 ms a 48 kHz.

use super::{follow, pole, NoiseReduction, Stage, DB_PER_NEPER, NEPER_PER_DB};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::Arc;

const N: usize = 128;
const HOP: usize = N / 2;
const BINS: usize = N / 2 + 1;
/// Subida do piso de ruído, em dB de potência por segundo.
const FLOOR_RISE_DB_PER_S: f64 = 1.0;
/// Constantes de tempo, em ms, da potência média e da subida do ganho.
const MEAN_MS: f64 = 16.0;
const GAIN_OPEN_MS: f64 = 4.0;
/// O mínimo de uma média de ruído fica abaixo do valor típico dela; este fator (potência) devolve o piso ao
/// valor típico, de modo que ruído estacionário dê SNR 0 dB e `bias` 1 seja o ponto de equilíbrio.
const FLOOR_BIAS: f32 = 2.0;
/// Janelas só de aprendizado no início (a média parte de zero e a janela inicial tem silêncio de histórico):
/// o ganho fica em 1 e, ao fim, o piso parte da média.
const WARMUP_FRAMES: u32 = 24;
/// Soma que evita 0/0 em silêncio digital.
const EPS: f32 = 1e-12;

pub(super) struct NoiseReducer {
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,
    spec: Vec<Complex32>,
    time: Vec<f32>,
    analysis: Vec<f32>,
    /// Janela de síntese já dividida por `N` (a FFT inversa não normaliza).
    synthesis: Vec<f32>,
    input: Vec<f32>,
    output: Vec<f32>,
    pos: usize,
    count: usize,
    warmup: u32,
    mean: Vec<f32>,
    floor: Vec<f32>,
    gain: Vec<f32>,
    /// `bias` já multiplicado por `FLOOR_BIAS`.
    bias: f32,
    sensitivity_db: f32,
    /// Razão sinal/piso a partir da qual o ganho é 1.
    pass_ratio: f32,
    min_gain_db: f32,
    min_gain: f32,
    floor_rise: f32,
    mean_coef: f32,
    gain_open: f32,
    gain_close: f32,
}

impl NoiseReducer {
    pub(super) fn new(fs: f64, n: &NoiseReduction) -> NoiseReducer {
        let mut planner = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (planner.plan_fft_forward(N), planner.plan_fft_inverse(N));
        let window: Vec<f32> = (0..N).map(|i| (PI * i as f32 / N as f32).sin()).collect();
        let hop_s = HOP as f64 / fs;
        let hop_rate = fs / HOP as f64;
        let sensitivity_db = finite(n.sensitivity_db, 10.0).max(0.1) as f32;
        let min_gain_db = finite(n.max_attenuation_db, 0.0).min(0.0) as f32;
        NoiseReducer {
            scratch_fwd: vec![Complex32::default(); fwd.get_scratch_len()],
            scratch_inv: vec![Complex32::default(); inv.get_scratch_len()],
            spec: fwd.make_output_vec(),
            time: vec![0.0; N],
            synthesis: window.iter().map(|w| w / N as f32).collect(),
            analysis: window,
            input: vec![0.0; N],
            output: vec![0.0; N],
            pos: 0,
            count: 0,
            warmup: WARMUP_FRAMES,
            mean: vec![0.0; BINS],
            floor: vec![0.0; BINS],
            gain: vec![1.0; BINS],
            bias: finite(n.bias, 1.0).max(0.1) as f32 * FLOOR_BIAS,
            sensitivity_db,
            pass_ratio: 10f32.powf(sensitivity_db / 10.0),
            min_gain_db,
            min_gain: (min_gain_db * NEPER_PER_DB).exp(),
            floor_rise: 10f64.powf(FLOOR_RISE_DB_PER_S * hop_s / 10.0) as f32,
            mean_coef: pole(MEAN_MS, hop_rate),
            gain_open: pole(GAIN_OPEN_MS, hop_rate),
            gain_close: pole(n.release_ms, hop_rate),
            fwd,
            inv,
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let out = self.output[self.pos];
        self.output[self.pos] = 0.0;
        self.input[self.pos] = x;
        self.pos = (self.pos + 1) & (N - 1);
        self.count += 1;
        if self.count == HOP {
            self.count = 0;
            self.frame();
        }
        out
    }

    /// Uma janela: o sinal das últimas `N` amostras vira espectro, cada bin recebe seu ganho e o resultado
    /// volta, janelado, para a soma de sobreposição.
    fn frame(&mut self) {
        for (i, t) in self.time.iter_mut().enumerate() {
            *t = self.input[(self.pos + i) & (N - 1)] * self.analysis[i];
        }
        let forward =
            self.fwd
                .process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_fwd);
        if forward.is_err() {
            return;
        }
        self.shape();
        let inverse =
            self.inv
                .process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_inv);
        if inverse.is_err() {
            return;
        }
        for (i, t) in self.time.iter().enumerate() {
            self.output[(self.pos + i) & (N - 1)] += t * self.synthesis[i];
        }
    }

    /// Aplica o ganho de cada bin ao espectro (ou só aprende, nas janelas iniciais).
    fn shape(&mut self) {
        if self.warmup > 0 {
            self.learn();
            return;
        }
        for k in 0..BINS {
            let g = self.bin_gain(k, self.spec[k].norm_sqr());
            self.spec[k] *= g;
        }
    }

    fn learn(&mut self) {
        for k in 0..BINS {
            self.mean[k] = follow(self.mean[k], self.spec[k].norm_sqr(), self.mean_coef);
        }
        self.warmup -= 1;
        if self.warmup == 0 {
            self.floor.copy_from_slice(&self.mean);
        }
    }

    /// Atualiza média, piso e ganho do bin `k` com a potência `p` da janela e devolve o ganho.
    fn bin_gain(&mut self, k: usize, p: f32) -> f32 {
        let mean = follow(self.mean[k], p, self.mean_coef);
        let floor = if mean < self.floor[k] {
            mean
        } else {
            self.floor[k] * self.floor_rise
        };
        let wanted = self.wanted(mean, floor);
        let coef = if wanted > self.gain[k] {
            self.gain_open
        } else {
            self.gain_close
        };
        self.mean[k] = mean;
        self.floor[k] = floor;
        self.gain[k] = follow(self.gain[k], wanted, coef);
        self.gain[k]
    }

    /// Ganho que a relação sinal/piso pede, antes da suavização no tempo.
    fn wanted(&self, mean: f32, floor: f32) -> f32 {
        let ratio = (mean + EPS) / (self.bias * floor + EPS);
        if ratio <= 1.0 {
            return self.min_gain;
        }
        if ratio >= self.pass_ratio {
            return 1.0;
        }
        let snr_db = ratio.ln() * DB_PER_NEPER;
        let attenuation_db = self.min_gain_db * (1.0 - snr_db / self.sensitivity_db);
        (attenuation_db * NEPER_PER_DB).exp()
    }
}

fn finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

impl Stage for NoiseReducer {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.step(*s);
        }
    }

    fn latency(&self) -> usize {
        N
    }
}
