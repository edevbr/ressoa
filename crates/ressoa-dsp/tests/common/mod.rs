//! Utilidades de medição compartilhadas pelos testes de integração (FFT, geradores, SINAD).
#![allow(dead_code)]

use std::f64::consts::PI;

pub const FS: f64 = 48_000.0;

/// FFT complexa radix-2 no lugar (`re.len()` potência de 2), sinal `e^{-j...}`.
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let twiddle: Vec<(f64, f64)> = (0..n / 2)
        .map(|k| {
            let a = -2.0 * PI * k as f64 / n as f64;
            (a.cos(), a.sin())
        })
        .collect();
    let mut len = 2;
    while len <= n {
        let stride = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = twiddle[k * stride];
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// `n` amostras de `amp * sin(2π f k / fs)`.
pub fn sine(f: f64, amp: f64, fs: f64, n: usize) -> Vec<f32> {
    (0..n)
        .map(|k| (amp * (2.0 * PI * f * k as f64 / fs).sin()) as f32)
        .collect()
}

/// Potência por bin `0..=n/2` de `x` com janela Hann (`x.len()` potência de 2).
pub fn hann_power_spectrum(x: &[f32]) -> Vec<f64> {
    let n = x.len();
    let mut re: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(k, &v)| {
            let w = 0.5 - 0.5 * (2.0 * PI * k as f64 / n as f64).cos();
            f64::from(v) * w
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..=n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

/// Energia fora de `f0 ± half_bw` relativa à energia dentro, em dB (dBc), com janela Hann.
pub fn out_of_band_dbc(x: &[f32], fs: f64, f0: f64, half_bw: f64) -> f64 {
    let p = hann_power_spectrum(x);
    let bin_hz = fs / x.len() as f64;
    let (mut inside, mut outside) = (0.0, 0.0);
    for (k, v) in p.iter().enumerate() {
        if (k as f64 * bin_hz - f0).abs() <= half_bw {
            inside += v;
        } else {
            outside += v;
        }
    }
    10.0 * (outside / inside).log10()
}

/// Ajuste por mínimos quadrados de `a sin + b cos + c` na frequência normalizada `cycles` (ciclos por
/// amostra). Devolve (potência do seno ajustado, potência do resíduo).
pub fn sine_fit(x: &[f32], cycles: f64) -> (f64, f64) {
    let n = x.len() as f64;
    let (mut ss, mut cc, mut sc, mut s1, mut c1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut xs, mut xc, mut x1) = (0.0, 0.0, 0.0);
    for (k, &v) in x.iter().enumerate() {
        let v = f64::from(v);
        let (s, c) = (2.0 * PI * cycles * k as f64).sin_cos();
        ss += s * s;
        cc += c * c;
        sc += s * c;
        s1 += s;
        c1 += c;
        xs += v * s;
        xc += v * c;
        x1 += v;
    }
    let m = [[ss, sc, s1], [sc, cc, c1], [s1, c1, n]];
    let sol = solve3(m, [xs, xc, x1]);
    let (mut fit_pow, mut res_pow) = (0.0, 0.0);
    for (k, &v) in x.iter().enumerate() {
        let (s, c) = (2.0 * PI * cycles * k as f64).sin_cos();
        let tone = sol[0] * s + sol[1] * c;
        fit_pow += tone * tone;
        let r = f64::from(v) - tone - sol[2];
        res_pow += r * r;
    }
    (fit_pow / n, res_pow / n)
}

/// SINAD em dB de um seno de `cycles` ciclos por amostra.
pub fn sinad_db(x: &[f32], cycles: f64) -> f64 {
    let (tone, resid) = sine_fit(x, cycles);
    10.0 * (tone / resid).log10()
}

fn solve3(m: [[f64; 3]; 3], b: [f64; 3]) -> [f64; 3] {
    let det = |a: [[f64; 3]; 3]| {
        a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
            - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
    };
    let d = det(m);
    let mut out = [0.0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        let mut mi = m;
        for r in 0..3 {
            mi[r][i] = b[r];
        }
        *o = det(mi) / d;
    }
    out
}

/// Gerador pseudoaleatório determinístico (xorshift64*), uniforme em `[0, 1)`.
pub struct Rng(pub u64);

impl Rng {
    pub fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 11) as f64 / (1u64 << 53) as f64
    }
}
