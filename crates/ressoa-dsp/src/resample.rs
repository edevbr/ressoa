//! Reamostrador assíncrono: sinc janelado (Kaiser) polifásico de 32 taps, razão variável por chamada.
//!
//! A tabela (513 fases x 32 taps, cada fase normalizada para ganho DC 1) é calculada uma vez por processo
//! e compartilhada. A razão pode mudar a cada chamada (controle de deriva); a frequência de corte fica
//! fixa na metade da taxa de entrada, então a qualidade garantida é para razões perto de 1 (±0,2 %).

use std::f64::consts::PI;
use std::sync::LazyLock;

/// Taps do filtro.
const TAPS: usize = 32;
/// Quadros anteriores ao quadro `n` que entram no cálculo (e que ficam como histórico entre chamadas).
const BEHIND: usize = TAPS / 2 - 1;
/// Quadros posteriores ao quadro `n` que entram no cálculo.
const AHEAD: usize = TAPS / 2;
/// Fases da tabela; entre duas fases vizinhas os coeficientes são interpolados linearmente.
const PHASES: usize = 512;
/// Parâmetro β da janela Kaiser (cerca de 100 dB de rejeição com 32 taps).
const KAISER_BETA: f64 = 10.0;
/// Razão aceita: fora disto (ou não finita) a razão é presa ou vira 1.
const RATIO_LIMITS: (f64, f64) = (0.5, 2.0);
/// Módulo máximo de uma amostra de entrada; muito acima de qualquer áudio, só protege contra lixo.
const SAMPLE_LIMIT: f32 = 1e6;

struct Table {
    /// `PHASES + 1` kernels; o da fase `p` é o deslocado de `p / PHASES` de quadro.
    rows: Vec<[f32; TAPS]>,
    /// `PHASES` diferenças `rows[p + 1] - rows[p]`, calculadas em `f64`.
    delta: Vec<[f32; TAPS]>,
}

impl Table {
    fn build() -> Table {
        let rows64: Vec<Vec<f64>> = (0..=PHASES)
            .map(|p| phase_row(p as f64 / PHASES as f64))
            .collect();
        let rows = rows64
            .iter()
            .map(|r| std::array::from_fn(|i| r[i] as f32))
            .collect();
        let delta = rows64
            .windows(2)
            .map(|w| std::array::from_fn(|i| (w[1][i] - w[0][i]) as f32))
            .collect();
        Table { rows, delta }
    }

    /// Os dois kernels vizinhos e o peso entre eles para a posição fracionária `frac` em `[0, 1)`.
    #[inline]
    fn phase(&self, frac: f64) -> Phase<'_> {
        let x = frac * PHASES as f64;
        let p = (x as usize).min(PHASES - 1);
        Phase {
            row: &self.rows[p],
            delta: &self.delta[p],
            mu: (x - p as f64) as f32,
        }
    }
}

/// Coeficientes de uma posição fracionária: `row + mu * delta`, calculados na hora dentro do produto
/// interno (materializar os 32 valores custava mais que o próprio produto).
#[derive(Clone, Copy)]
struct Phase<'a> {
    row: &'a [f32; TAPS],
    delta: &'a [f32; TAPS],
    mu: f32,
}

impl Phase<'_> {
    /// Os `TAPS` coeficientes interpolados (caminho genérico, para número de canais sem laço dedicado).
    fn coefs(&self) -> [f32; TAPS] {
        std::array::from_fn(|i| self.row[i] + self.mu * self.delta[i])
    }
}

static TABLE: LazyLock<Table> = LazyLock::new(Table::build);

/// Kernel da fase `frac`: tap `i` pesa o quadro à distância `i - BEHIND - frac` da saída. Soma 1.
fn phase_row(frac: f64) -> Vec<f64> {
    let mut row: Vec<f64> = (0..TAPS)
        .map(|i| kernel(i as f64 - BEHIND as f64 - frac))
        .collect();
    let sum: f64 = row.iter().sum();
    row.iter_mut().for_each(|v| *v /= sum);
    row
}

/// `sinc(t)` com janela Kaiser de meia largura `AHEAD`.
fn kernel(t: f64) -> f64 {
    let r = t / AHEAD as f64;
    if r.abs() >= 1.0 {
        return 0.0;
    }
    let window = bessel_i0(KAISER_BETA * (1.0 - r * r).sqrt()) / bessel_i0(KAISER_BETA);
    sinc(t) * window
}

fn sinc(t: f64) -> f64 {
    if t == 0.0 {
        1.0
    } else {
        (PI * t).sin() / (PI * t)
    }
}

/// Função de Bessel modificada de ordem 0 (série).
fn bessel_i0(x: f64) -> f64 {
    let q = x * x / 4.0;
    let (mut term, mut sum) = (1.0, 1.0);
    for k in 1..64 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Reamostrador de `channels` canais intercalados, `f32`.
///
/// A saída `m` vale a entrada no instante `m * ratio` (em quadros de entrada), sem atraso fixo além de
/// 16 quadros de espera por dados futuros; antes do primeiro quadro, o histórico é silêncio.
///
/// Por quadro de saída: uma interpolação linear de 32 coeficientes entre duas fases da tabela e um
/// produto interno de 32 taps por canal, direto sobre a entrada quando a janela cabe nela (mono e estéreo
/// têm laços com 8 acumuladores independentes, que o compilador vetoriza).
pub struct Resampler {
    channels: usize,
    table: &'static Table,
    /// Últimos `HISTORY` quadros já consumidos, ou silêncio no começo.
    history: Vec<f32>,
    /// Posição da próxima saída no espaço lógico `histórico ++ entrada` (em quadros).
    pos: f64,
    /// Janela de `TAPS` quadros montada quando ela cruza o histórico ou precisa ser saneada.
    window: Vec<f32>,
}

/// Quadros de histórico: a janela inteira menos um. Zerados no começo; depois, os quadros logo antes do
/// primeiro quadro ainda não consumido (garante que o quadro `n >= BEHIND` da próxima saída tenha seus taps).
const HISTORY: usize = TAPS - 1;

impl Resampler {
    pub fn new(channels: usize) -> Resampler {
        let channels = channels.max(1);
        Resampler {
            channels,
            table: &TABLE,
            history: vec![0.0; HISTORY * channels],
            pos: HISTORY as f64,
            window: vec![0.0; TAPS * channels],
        }
    }

    /// Reamostra `input` para `out` (quadros intercalados) com `ratio` = quadros de entrada consumidos por
    /// quadro de saída, perto de 1 (maior que 1 consome mais depressa; não finito ou <= 0 vale 1, e é preso
    /// a 0,5..2). Produz o quanto couber em `out` e
    /// consome o quanto o cálculo dispensou de `input`. Devolve `(quadros_consumidos, quadros_produzidos)`;
    /// o que não foi consumido deve ser reapresentado na chamada seguinte. Não aloca.
    pub fn process(&mut self, input: &[f32], ratio: f64, out: &mut [f32]) -> (usize, usize) {
        let ch = self.channels;
        let in_frames = input.len() / ch;
        let step = sanitize_ratio(ratio);
        let total = HISTORY + in_frames;
        let (mut pos, mut produced) = (self.pos, 0);
        for o in out.chunks_exact_mut(ch) {
            let n = pos as usize;
            if n + AHEAD >= total {
                break;
            }
            self.output_frame(input, n, pos - n as f64, o);
            pos += step;
            produced += 1;
        }
        self.pos = pos;
        let consumed = in_frames.min((self.pos as usize).saturating_sub(BEHIND));
        self.advance(input, consumed);
        (consumed, produced)
    }

    /// Um quadro de saída na posição `n + frac` do espaço lógico.
    fn output_frame(&mut self, input: &[f32], n: usize, frac: f64, out: &mut [f32]) {
        let phase = self.table.phase(frac);
        let first = n - BEHIND;
        let ch = self.channels;
        if first >= HISTORY {
            let start = (first - HISTORY) * ch;
            convolve(&input[start..start + TAPS * ch], &phase, out);
        } else {
            gather(&self.history, input, first, &mut self.window);
            convolve(&self.window, &phase, out);
        }
        if !out.iter().sum::<f32>().is_finite() {
            // entrada com NaN, infinito ou valor absurdo: refaz com a janela saneada
            gather(&self.history, input, first, &mut self.window);
            sanitize(&mut self.window);
            convolve(&self.window, &phase, out);
        }
    }

    /// Descarta `consumed` quadros do começo do espaço lógico: o histórico passa a ser os `HISTORY`
    /// quadros logo antes do primeiro quadro não consumido.
    fn advance(&mut self, input: &[f32], consumed: usize) {
        let ch = self.channels;
        if consumed == 0 {
            return;
        }
        if consumed >= HISTORY {
            let src = &input[(consumed - HISTORY) * ch..consumed * ch];
            self.history.copy_from_slice(src);
        } else {
            self.history.copy_within(consumed * ch.., 0);
            let keep = (HISTORY - consumed) * ch;
            self.history[keep..].copy_from_slice(&input[..consumed * ch]);
        }
        self.pos -= consumed as f64;
    }
}

/// Copia para `dst` (`TAPS` quadros) os quadros lógicos a partir de `first`: histórico, depois entrada.
fn gather(history: &[f32], input: &[f32], first: usize, dst: &mut [f32]) {
    let ch = dst.len() / TAPS;
    let from_history = HISTORY.saturating_sub(first).min(TAPS);
    let (head, tail) = dst.split_at_mut(from_history * ch);
    if from_history > 0 {
        head.copy_from_slice(&history[first * ch..(first + from_history) * ch]);
    }
    let start = (first + from_history - HISTORY) * ch;
    tail.copy_from_slice(&input[start..start + tail.len()]);
}

/// Zera valores não finitos e prende o módulo a `SAMPLE_LIMIT` (a soma do sinc de valores perto de
/// `f32::MAX` estouraria para infinito).
fn sanitize(window: &mut [f32]) {
    for v in window {
        *v = if v.is_finite() {
            v.clamp(-SAMPLE_LIMIT, SAMPLE_LIMIT)
        } else {
            0.0
        };
    }
}

/// Um quadro de saída: produto interno dos `TAPS` quadros de `win` (intercalados) com os coeficientes de
/// `phase`.
#[inline]
fn convolve(win: &[f32], phase: &Phase, out: &mut [f32]) {
    match out.len() {
        1 => out[0] = dot_mono(win, phase),
        2 => out.copy_from_slice(&dot_stereo(win, phase)),
        ch => {
            let coefs = phase.coefs();
            for (c, o) in out.iter_mut().enumerate() {
                *o = coefs
                    .iter()
                    .zip(win.chunks_exact(ch))
                    .map(|(k, f)| k * f[c])
                    .sum();
            }
        }
    }
}

/// Mono: 2 acumuladores de 4 lanes, somados lane a lane no fim.
#[inline]
fn dot_mono(win: &[f32], phase: &Phase) -> f32 {
    let (w8, _) = win.as_chunks::<8>();
    let (r8, _) = phase.row.as_chunks::<8>();
    let (d8, _) = phase.delta.as_chunks::<8>();
    let mut acc = [[0.0f32; 4]; 2];
    for ((w, r), d) in w8.iter().zip(r8).zip(d8) {
        let c: [f32; 8] = std::array::from_fn(|i| r[i] + phase.mu * d[i]);
        for (g, a) in acc.iter_mut().enumerate() {
            for ((a, x), k) in a
                .iter_mut()
                .zip(&w[4 * g..4 * g + 4])
                .zip(&c[4 * g..4 * g + 4])
            {
                *a += x * k;
            }
        }
    }
    let v: [f32; 4] = std::array::from_fn(|i| acc[0][i] + acc[1][i]);
    (v[0] + v[2]) + (v[1] + v[3])
}

/// Estéreo. Em x86_64 usa SSE (parte do conjunto base da arquitetura): o vetorizador automático montava
/// os vetores de amostras com 16 cargas escalares por volta, três vezes mais lento.
#[inline]
fn dot_stereo(win: &[f32], phase: &Phase) -> [f32; 2] {
    #[cfg(target_arch = "x86_64")]
    {
        dot_stereo_sse(win, phase)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        dot_stereo_portable(win, phase)
    }
}

/// Estéreo com SSE: 4 taps por passo (coeficientes interpolados em um registro; as amostras E D E D
/// são separadas por `shufps`), duas cadeias de acumulação por canal.
#[cfg(target_arch = "x86_64")]
#[inline]
fn dot_stereo_sse(win: &[f32], phase: &Phase) -> [f32; 2] {
    use std::arch::x86_64::{
        _mm_add_ps, _mm_add_ss, _mm_cvtss_f32, _mm_loadu_ps, _mm_movehl_ps, _mm_mul_ps,
        _mm_set1_ps, _mm_setzero_ps, _mm_shuffle_ps,
    };
    assert!(win.len() >= 2 * TAPS, "janela curta");
    let (row, delta, win) = (phase.row.as_ptr(), phase.delta.as_ptr(), win.as_ptr());
    // SAFETY: SSE e SSE2 fazem parte do conjunto base de x86_64, então as instruções existem em
    // qualquer CPU alvo. Todas as cargas são não alinhadas e ficam dentro dos blocos lidos: `row` e
    // `delta` têm `TAPS` = 32 floats (passos de 4 até 28) e `win` tem pelo menos `2 * TAPS` = 64 floats
    // (passos de 8 até 56, lendo 8 floats em cada).
    unsafe {
        let mu = _mm_set1_ps(phase.mu);
        let (mut l0, mut l1, mut r0, mut r1) = (
            _mm_setzero_ps(),
            _mm_setzero_ps(),
            _mm_setzero_ps(),
            _mm_setzero_ps(),
        );
        for step in (0..TAPS / 4).step_by(2) {
            let c0 = _mm_add_ps(
                _mm_loadu_ps(row.add(4 * step)),
                _mm_mul_ps(_mm_loadu_ps(delta.add(4 * step)), mu),
            );
            let c1 = _mm_add_ps(
                _mm_loadu_ps(row.add(4 * step + 4)),
                _mm_mul_ps(_mm_loadu_ps(delta.add(4 * step + 4)), mu),
            );
            let (a0, a1) = (
                _mm_loadu_ps(win.add(8 * step)),
                _mm_loadu_ps(win.add(8 * step + 4)),
            );
            let (b0, b1) = (
                _mm_loadu_ps(win.add(8 * step + 8)),
                _mm_loadu_ps(win.add(8 * step + 12)),
            );
            // E E E E / D D D D de cada grupo de 4 quadros: máscaras 0b10_00_10_00 e 0b11_01_11_01
            l0 = _mm_add_ps(l0, _mm_mul_ps(_mm_shuffle_ps::<0x88>(a0, a1), c0));
            r0 = _mm_add_ps(r0, _mm_mul_ps(_mm_shuffle_ps::<0xDD>(a0, a1), c0));
            l1 = _mm_add_ps(l1, _mm_mul_ps(_mm_shuffle_ps::<0x88>(b0, b1), c1));
            r1 = _mm_add_ps(r1, _mm_mul_ps(_mm_shuffle_ps::<0xDD>(b0, b1), c1));
        }
        let hsum = |v| {
            let pairs = _mm_add_ps(v, _mm_movehl_ps(v, v));
            _mm_cvtss_f32(_mm_add_ss(pairs, _mm_shuffle_ps::<0x55>(pairs, pairs)))
        };
        [hsum(_mm_add_ps(l0, l1)), hsum(_mm_add_ps(r0, r1))]
    }
}

/// Estéreo em Rust puro: referência dos testes e caminho das arquiteturas sem a versão SSE.
#[cfg(any(test, not(target_arch = "x86_64")))]
fn dot_stereo_portable(win: &[f32], phase: &Phase) -> [f32; 2] {
    let coefs = phase.coefs();
    let mut sum = [0.0f32; 2];
    for (k, frame) in coefs.iter().zip(win.as_chunks::<2>().0) {
        sum[0] += k * frame[0];
        sum[1] += k * frame[1];
    }
    sum
}

fn sanitize_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() && ratio > 0.0 {
        ratio.clamp(RATIO_LIMITS.0, RATIO_LIMITS.1)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_phase_has_unit_dc_gain() {
        let t: &Table = &TABLE;
        for (p, row) in t.rows.iter().enumerate() {
            let s: f64 = row.iter().map(|&v| f64::from(v)).sum();
            assert!((s - 1.0).abs() < 1e-6, "fase {p}: {s}");
        }
    }

    #[test]
    fn ratio_one_is_the_identity_with_16_frames_of_wait() {
        let mut r = Resampler::new(2);
        let input: Vec<f32> = (0..2 * 100).map(|i| ((i as f32) * 0.1).sin()).collect();
        let mut out = vec![0.0f32; 2 * 100];
        let (c, p) = r.process(&input, 1.0, &mut out);
        assert_eq!(p, 100 - AHEAD);
        assert_eq!(c, 100);
        for m in 0..p {
            for ch in 0..2 {
                assert!((out[2 * m + ch] - input[2 * m + ch]).abs() < 1e-6, "{m}");
            }
        }
    }

    #[test]
    fn chunked_processing_equals_one_shot() {
        let input: Vec<f32> = (0..1000).map(|i| ((i as f32) * 0.05).sin()).collect();
        let mut whole = Resampler::new(1);
        let mut a = vec![0.0f32; 1100];
        let (_, pa) = whole.process(&input, 1.0003, &mut a);
        let mut split = Resampler::new(1);
        let mut b = Vec::new();
        let mut buf = [0.0f32; 7];
        let mut rest: &[f32] = &input;
        while !rest.is_empty() {
            let take = rest.len().min(13);
            let (c, p) = split.process(&rest[..take], 1.0003, &mut buf);
            b.extend_from_slice(&buf[..p]);
            if c == 0 && p == 0 {
                rest = &rest[take.min(rest.len())..];
            } else {
                rest = &rest[c..];
            }
        }
        assert!(pa > 900);
        let n = b.len().min(pa);
        assert!(n > 800);
        for i in 0..n {
            assert!((a[i] - b[i]).abs() < 1e-6, "{i}: {} {}", a[i], b[i]);
        }
    }

    #[test]
    fn non_finite_input_does_not_poison_later_output() {
        let mut r = Resampler::new(1);
        let mut input = vec![0.5f32; 200];
        input[10] = f32::NAN;
        input[11] = f32::INFINITY;
        let mut out = vec![0.0f32; 400];
        let (_, p) = r.process(&input, 1.0, &mut out);
        assert!(out[..p].iter().all(|v| v.is_finite()));
    }

    #[test]
    fn mono_stereo_and_generic_kernels_agree() {
        let frames = 3000;
        let input: Vec<f32> = (0..frames * 3)
            .map(|i| (((i * 7919) % 2003) as f32 / 1001.5) - 1.0)
            .collect();
        let ratio = 1.0004;
        let mut three = Resampler::new(3);
        let mut out3 = vec![0.0f32; 3 * frames];
        let (c3, p3) = three.process(&input, ratio, &mut out3);
        for ch in 0..3 {
            let mono_in: Vec<f32> = input.iter().copied().skip(ch).step_by(3).collect();
            let mut mono = Resampler::new(1);
            let mut out1 = vec![0.0f32; frames];
            let (c1, p1) = mono.process(&mono_in, ratio, &mut out1);
            assert_eq!((c1, p1), (c3, p3));
            for m in 0..p1 {
                assert!(
                    (out1[m] - out3[3 * m + ch]).abs() < 2e-6,
                    "canal {ch} quadro {m}"
                );
            }
        }
        let left: Vec<f32> = input.iter().copied().step_by(3).collect();
        let right: Vec<f32> = input.iter().copied().skip(1).step_by(3).collect();
        let pairs: Vec<f32> = left
            .iter()
            .zip(&right)
            .flat_map(|(&l, &r)| [l, r])
            .collect();
        let mut two = Resampler::new(2);
        let mut out2 = vec![0.0f32; 2 * frames];
        let (c2, p2) = two.process(&pairs, ratio, &mut out2);
        assert_eq!((c2, p2), (c3, p3));
        for m in 0..p2 {
            assert!((out2[2 * m] - out3[3 * m]).abs() < 2e-6, "esquerdo {m}");
            assert!(
                (out2[2 * m + 1] - out3[3 * m + 1]).abs() < 2e-6,
                "direito {m}"
            );
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn sse_stereo_kernel_matches_the_portable_one() {
        let t: &Table = &TABLE;
        let win: Vec<f32> = (0..2 * TAPS)
            .map(|i| (((i * 7919 + 13) % 2003) as f32 / 1001.5) - 1.0)
            .collect();
        for frac in [0.0, 0.1, 0.5, 0.731, 0.999] {
            let phase = t.phase(frac);
            let (a, b) = (
                dot_stereo_sse(&win, &phase),
                dot_stereo_portable(&win, &phase),
            );
            for ch in 0..2 {
                assert!((a[ch] - b[ch]).abs() < 1e-5, "frac {frac}: {a:?} {b:?}");
            }
        }
    }
}
