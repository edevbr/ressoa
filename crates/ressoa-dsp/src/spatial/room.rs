//! Sala curta: seis reflexões iniciais leves sobre o par binaural, que ajudam o cérebro a tirar o som de
//! dentro da cabeça. Atrasos entre 5 e 30 ms, cada reflexão volta pelos dois lados (ganho no mesmo ouvido e
//! no outro, com sinais alternados para não formar pente coerente), com passa-baixa de um polo (parede
//! e ar absorvem agudos). O som direto é reduzido o suficiente para a potência total ficar igual à de
//! entrada. Esquerda e direita são tratadas por fórmulas espelhadas: a simetria do HRTF se mantém.

use std::f64::consts::PI;

/// `(atraso em ms, ganho no mesmo ouvido, ganho no ouvido oposto)`.
const TAPS: [(f64, f32, f32); 6] = [
    (5.1, 0.16, 0.10),
    (8.7, 0.13, -0.09),
    (12.3, -0.11, 0.08),
    (17.9, 0.09, -0.06),
    (23.1, -0.07, 0.05),
    (29.3, 0.06, -0.04),
];
/// Corte do passa-baixa das reflexões.
const CUTOFF_HZ: f64 = 6000.0;

pub struct Room {
    left: Vec<f32>,
    right: Vec<f32>,
    mask: usize,
    idx: usize,
    taps: [(usize, f32, f32); 6],
    /// Estados do passa-baixa (esquerda, direita) e seu coeficiente.
    lp: (f32, f32),
    a: f32,
    direct: f32,
}

impl Room {
    pub fn new(fs: f64) -> Room {
        let mut taps = [(0, 0.0, 0.0); 6];
        for (t, &(ms, same, cross)) in taps.iter_mut().zip(&TAPS) {
            *t = ((ms * 1e-3 * fs).round() as usize, same, cross);
        }
        let size = (taps[5].0 + 1).next_power_of_two();
        let energy: f32 = TAPS.iter().map(|&(_, s, c)| s * s + c * c).sum();
        Room {
            left: vec![0.0; size],
            right: vec![0.0; size],
            mask: size - 1,
            idx: 0,
            taps,
            lp: (0.0, 0.0),
            a: (1.0 - (-2.0 * PI * CUTOFF_HZ / fs).exp()) as f32,
            direct: 1.0 / (1.0 + energy).sqrt(),
        }
    }

    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.lp = (0.0, 0.0);
    }

    /// Um quadro binaural direto entra; sai o quadro com as reflexões.
    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.left[self.idx] = l;
        self.right[self.idx] = r;
        let (mut rl, mut rr) = (0.0, 0.0);
        for &(delay, same, cross) in &self.taps {
            let j = self.idx.wrapping_sub(delay) & self.mask;
            let (xl, xr) = (self.left[j], self.right[j]);
            rl += same * xl + cross * xr;
            rr += same * xr + cross * xl;
        }
        self.idx = (self.idx + 1) & self.mask;
        self.lp.0 += self.a * (rl - self.lp.0);
        self.lp.1 += self.a * (rr - self.lp.1);
        (self.direct * l + self.lp.0, self.direct * r + self.lp.1)
    }
}
