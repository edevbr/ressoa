//! Convolução particionada por FFT: `slots` entradas mono para duas saídas (orelha esquerda e direita).
//!
//! Partições uniformes de `BLOCK` amostras, sobreposição e descarte (janela `[bloco anterior | bloco
//! atual]` de `2·BLOCK`), linha de atraso no domínio da frequência. A saída tem exatamente `BLOCK` quadros
//! de atraso: o bloco só pode ser calculado quando completo. Tudo é alocado em [`Convolver::new`]; `tick`
//! não aloca. Entrada em silêncio exato não custa FFT nem multiplicações depois que a cauda passou.

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Quadros por partição, e atraso da saída: 64 a 48 kHz são 1,33 ms.
pub const BLOCK: usize = 64;
const FFT: usize = 2 * BLOCK;
const BINS: usize = BLOCK + 1;
type C = Complex<f32>;
const ZERO: C = Complex::new(0.0, 0.0);

pub struct Convolver {
    slots: usize,
    parts: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    /// `[slot][orelha][partição][bin]`, já multiplicado por `1/FFT` (a inversa não normaliza).
    filt: Vec<C>,
    /// `[slot][partição][bin]`: espectros das últimas janelas, em anel; `head` é a mais nova.
    hist: Vec<C>,
    head: usize,
    /// `[slot][FFT]`: metade anterior e metade atual da janela.
    win: Vec<f32>,
    /// Blocos consecutivos de silêncio exato, por slot (inclui o atual).
    quiet: Vec<u32>,
    acc: Vec<C>,
    td: Vec<f32>,
    scratch: Vec<C>,
    /// Saída do bloco anterior: `BLOCK` amostras da orelha esquerda e `BLOCK` da direita.
    ready: [f32; 2 * BLOCK],
    pos: usize,
}

impl Convolver {
    /// Um par `(orelha esquerda, orelha direita)` por slot, todas as respostas com o mesmo comprimento.
    pub fn new(irs: &[(&[f32], &[f32])]) -> Convolver {
        let taps = irs.iter().map(|(l, _)| l.len()).max().unwrap_or(1).max(1);
        let parts = taps.div_ceil(BLOCK);
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(FFT);
        let inv = planner.plan_fft_inverse(FFT);
        let mut scratch = vec![ZERO; fwd.get_scratch_len().max(inv.get_scratch_len())];
        let mut filt = vec![ZERO; irs.len() * 2 * parts * BINS];
        let mut td = vec![0.0; FFT];
        for (s, (left, right)) in irs.iter().enumerate() {
            for (e, h) in [left, right].into_iter().enumerate() {
                for p in 0..parts {
                    td.fill(0.0);
                    let seg = h.get(p * BLOCK..).unwrap_or(&[]);
                    let n = seg.len().min(BLOCK);
                    td[..n].copy_from_slice(&seg[..n]);
                    let at = ((s * 2 + e) * parts + p) * BINS;
                    let spec = &mut filt[at..at + BINS];
                    let done = fwd.process_with_scratch(&mut td, spec, &mut scratch);
                    debug_assert!(done.is_ok());
                    spec.iter_mut().for_each(|v| *v *= 1.0 / FFT as f32);
                }
            }
        }
        Convolver {
            slots: irs.len(),
            parts,
            fwd,
            inv,
            filt,
            hist: vec![ZERO; irs.len() * parts * BINS],
            head: 0,
            win: vec![0.0; irs.len() * FFT],
            quiet: vec![u32::MAX; irs.len()],
            acc: vec![ZERO; BINS],
            td,
            scratch,
            ready: [0.0; 2 * BLOCK],
            pos: 0,
        }
    }

    /// Esquece todo o sinal já recebido (silêncio de entrada e de saída).
    pub fn reset(&mut self) {
        self.win.fill(0.0);
        self.hist.fill(ZERO);
        self.quiet.fill(u32::MAX);
        self.ready.fill(0.0);
    }

    /// Recebe um quadro (um valor por slot) e devolve o quadro de saída `BLOCK` quadros atrasado.
    #[inline]
    pub fn tick(&mut self, x: &[f32]) -> (f32, f32) {
        debug_assert_eq!(x.len(), self.slots);
        let at = BLOCK + self.pos;
        for (s, v) in x.iter().enumerate() {
            self.win[s * FFT + at] = *v;
        }
        let out = (self.ready[self.pos], self.ready[BLOCK + self.pos]);
        self.pos += 1;
        if self.pos == BLOCK {
            self.pos = 0;
            self.block();
        }
        out
    }

    /// Fecha o bloco: FFT da janela de cada slot, produto com os filtros, soma e FFT inversa por orelha.
    fn block(&mut self) {
        self.head = if self.head + 1 == self.parts {
            0
        } else {
            self.head + 1
        };
        let mut live = false;
        for s in 0..self.slots {
            let w = &mut self.win[s * FFT..(s + 1) * FFT];
            let at = (s * self.parts + self.head) * BINS;
            let spec = &mut self.hist[at..at + BINS];
            let q = &mut self.quiet[s];
            *q = if w[BLOCK..].iter().any(|v| *v != 0.0) {
                0
            } else {
                q.saturating_add(1)
            };
            if *q >= 2 {
                spec.fill(ZERO);
            } else {
                self.td.copy_from_slice(w);
                let done = self
                    .fwd
                    .process_with_scratch(&mut self.td, spec, &mut self.scratch);
                debug_assert!(done.is_ok());
            }
            live |= (*q as usize) <= self.parts;
            w.copy_within(BLOCK.., 0);
        }
        if live {
            self.mix_ears();
        } else {
            self.ready.fill(0.0);
        }
    }

    /// Soma `Σ slots Σ partições filtro·espectro` e volta ao tempo, uma orelha por vez.
    fn mix_ears(&mut self) {
        for ear in 0..2 {
            self.acc.fill(ZERO);
            for s in 0..self.slots {
                // Com `parts` blocos de silêncio mais o atual, todo o histórico do slot é zero.
                if self.quiet[s] as usize > self.parts {
                    continue;
                }
                for p in 0..self.parts {
                    let idx = (self.head + self.parts - p) % self.parts;
                    let f = ((s * 2 + ear) * self.parts + p) * BINS;
                    let x = (s * self.parts + idx) * BINS;
                    mac(
                        &mut self.acc,
                        &self.filt[f..f + BINS],
                        &self.hist[x..x + BINS],
                    );
                }
            }
            // A inversa real exige DC e Nyquist reais; o produto de espectros reais já os deixa assim.
            self.acc[0].im = 0.0;
            self.acc[BINS - 1].im = 0.0;
            let done =
                self.inv
                    .process_with_scratch(&mut self.acc, &mut self.td, &mut self.scratch);
            debug_assert!(done.is_ok());
            self.ready[ear * BLOCK..(ear + 1) * BLOCK].copy_from_slice(&self.td[BLOCK..]);
        }
    }
}

/// `acc += f · x`, bin a bin.
#[inline]
fn mac(acc: &mut [C], f: &[C], x: &[C]) {
    for ((a, f), x) in acc.iter_mut().zip(f).zip(x) {
        a.re += f.re * x.re - f.im * x.im;
        a.im += f.re * x.im + f.im * x.re;
    }
}
