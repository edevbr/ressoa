//! Limitador de pico de segurança (lookahead) e a barreira numérica da saída.

/// Teto do limitador em dBFS.
const CEILING_DB: f64 = -0.3;
/// Antecedência de detecção: o sinal é atrasado por este tempo para o ganho cair antes do pico chegar.
const LOOKAHEAD_S: f64 = 0.001;
/// Tempo que a envoltória de pico segura o valor antes de liberar. Sem isto a envoltória cairia entre
/// os picos de um tom grave e o ganho oscilaria (distorção); 20 ms cobre ondas a partir de 25 Hz.
const HOLD_S: f64 = 0.020;
/// Constante de tempo da liberação exponencial da envoltória.
const RELEASE_S: f64 = 0.200;

/// Limitador de pico com ganho ligado entre canais.
///
/// Detecta o maior pico entre os canais, segura-o por 20 ms e deixa-o cair com constante de tempo de
/// 200 ms. O ganho é `teto / envoltória`; o mínimo do ganho na janela de lookahead (1 ms) é suavizado por
/// média móvel da mesma largura, de modo que a redução total já foi alcançada quando o pico chega à
/// saída (ataque sem ultrapassagem, em rampa de 1 ms). O sinal sai atrasado por [`Limiter::latency_frames`].
/// Amostras não finitas entram como 0.
///
/// Custo: O(1) por quadro (mínimo por fila monotônica, média por soma corrente). Enquanto não há redução
/// de ganho, blocos inteiros abaixo do teto passam só pela linha de atraso (troca de segmentos), sem
/// cálculo por quadro; o resultado é idêntico ao do caminho por quadro.
pub struct Limiter {
    channels: usize,
    ceiling: f32,
    release: f64,
    hold_frames: usize,
    env: f64,
    hold_left: usize,
    /// Atraso do sinal e largura do lookahead, em quadros.
    lookahead: usize,
    /// Linha de atraso do sinal: `lookahead` quadros.
    delay: Vec<f32>,
    delay_pos: usize,
    /// Mínimo dos ganhos desejados nos últimos `lookahead + 1` quadros.
    window_min: SlidingMin,
    /// Esses mínimos nos últimos `lookahead + 1` quadros e a soma deles.
    floor: Vec<f32>,
    floor_pos: usize,
    floor_sum: f64,
    /// Quadros seguidos sem redução de ganho (satura).
    quiet: usize,
}

impl Limiter {
    pub fn new(fs: f64, channels: usize) -> Limiter {
        let channels = channels.max(1);
        let lookahead = ((fs * LOOKAHEAD_S).round() as usize).max(1);
        Limiter {
            channels,
            ceiling: ceiling_linear(),
            release: (-1.0 / (fs * RELEASE_S)).exp(),
            hold_frames: (fs * HOLD_S).round() as usize,
            env: 0.0,
            hold_left: 0,
            lookahead,
            delay: vec![0.0; lookahead * channels],
            delay_pos: 0,
            window_min: SlidingMin::new(lookahead + 1),
            floor: vec![1.0; lookahead + 1],
            floor_pos: 0,
            floor_sum: (lookahead + 1) as f64,
            quiet: 2 * (lookahead + 1),
        }
    }

    /// Atraso do sinal em quadros (a antecedência do lookahead).
    pub fn latency_frames(&self) -> usize {
        self.lookahead
    }

    /// Limita `buf` (canais intercalados) no lugar, só quadros inteiros. A saída nunca passa do teto.
    pub fn process(&mut self, buf: &mut [f32]) {
        let channels = self.channels;
        let whole = buf.len() - buf.len() % channels;
        let buf = &mut buf[..whole];
        if self.idle() && all_within(buf, self.ceiling) {
            self.delay_block(buf);
            return;
        }
        for frame in buf.chunks_exact_mut(channels) {
            let peak = sanitized_peak(frame);
            let gain = self.next_gain(peak);
            self.delay_frame(frame, gain);
        }
    }

    /// Verdadeiro quando as janelas de ganho estão cheias de 1: o ganho é 1 e a linha de atraso só
    /// guarda amostras abaixo do teto, até um quadro acima do teto chegar.
    fn idle(&self) -> bool {
        self.quiet >= 2 * self.floor.len()
    }

    /// Atualiza a envoltória com o pico do quadro que entra e devolve o ganho para o quadro que sai.
    fn next_gain(&mut self, peak: f32) -> f32 {
        self.update_envelope(f64::from(peak));
        let ceiling = f64::from(self.ceiling);
        let wanted = if self.env > ceiling {
            (ceiling / self.env) as f32
        } else {
            1.0
        };
        self.quiet = if wanted < 1.0 {
            0
        } else {
            self.quiet.saturating_add(1)
        };
        let floor = self.window_min.push(wanted);
        let old = std::mem::replace(&mut self.floor[self.floor_pos], floor);
        self.floor_sum += f64::from(floor) - f64::from(old);
        self.floor_pos += 1;
        if self.floor_pos == self.floor.len() {
            self.floor_pos = 0;
        }
        if self.quiet == 2 * self.floor.len() {
            // todas as janelas voltaram a 1: refaz a soma exata e não deixa erro acumular
            self.floor_sum = self.floor.len() as f64;
        }
        (self.floor_sum / self.floor.len() as f64) as f32
    }

    fn update_envelope(&mut self, peak: f64) {
        if peak >= self.env {
            self.env = peak;
            self.hold_left = self.hold_frames;
        } else if self.hold_left > 0 {
            self.hold_left -= 1;
        } else {
            self.env = (self.env * self.release).max(peak);
        }
    }

    /// Troca o quadro de entrada pelo atrasado, com ganho, preso ao teto.
    fn delay_frame(&mut self, frame: &mut [f32], gain: f32) {
        let ch = self.channels;
        let slot = &mut self.delay[self.delay_pos * ch..(self.delay_pos + 1) * ch];
        let ceiling = self.ceiling;
        for (s, d) in frame.iter_mut().zip(slot.iter_mut()) {
            let out = *d * gain;
            *d = *s;
            *s = out.clamp(-ceiling, ceiling);
        }
        self.delay_pos += 1;
        if self.delay_pos == self.lookahead {
            self.delay_pos = 0;
        }
    }

    /// Ganho 1 em todo o bloco: a saída é a linha de atraso e a linha de atraso passa a ser a entrada.
    fn delay_block(&mut self, buf: &mut [f32]) {
        let ch = self.channels;
        let mut rest = buf;
        while !rest.is_empty() {
            let frames = (self.lookahead - self.delay_pos).min(rest.len() / ch);
            let (head, tail) = rest.split_at_mut(frames * ch);
            let slot = &mut self.delay[self.delay_pos * ch..(self.delay_pos + frames) * ch];
            head.swap_with_slice(slot);
            self.delay_pos += frames;
            if self.delay_pos == self.lookahead {
                self.delay_pos = 0;
            }
            rest = tail;
        }
    }
}

/// Mínimo de uma janela deslizante de `window` valores em O(1) amortizado (fila monotônica em anel).
struct SlidingMin {
    window: u64,
    values: Vec<f32>,
    stamps: Vec<u64>,
    head: usize,
    len: usize,
    now: u64,
}

impl SlidingMin {
    fn new(window: usize) -> SlidingMin {
        SlidingMin {
            window: window as u64,
            values: vec![1.0; window],
            stamps: vec![0; window],
            head: 0,
            len: 0,
            now: 0,
        }
    }

    /// Entra com `value` e devolve o mínimo dos últimos `window` valores (incluindo este).
    fn push(&mut self, value: f32) -> f32 {
        let cap = self.values.len();
        self.now += 1;
        while self.len > 0 && self.stamps[self.head] + self.window <= self.now {
            self.head = wrap(self.head + 1, cap);
            self.len -= 1;
        }
        while self.len > 0 && self.values[wrap(self.head + self.len - 1, cap)] >= value {
            self.len -= 1;
        }
        let back = wrap(self.head + self.len, cap);
        self.values[back] = value;
        self.stamps[back] = self.now;
        self.len += 1;
        self.values[self.head]
    }
}

/// `i mod cap` para `i < 2 * cap`, sem divisão.
#[inline]
fn wrap(i: usize, cap: usize) -> usize {
    if i >= cap {
        i - cap
    } else {
        i
    }
}

/// Verdadeiro se todas as amostras são finitas e têm módulo até `ceiling`.
fn all_within(buf: &[f32], ceiling: f32) -> bool {
    buf.iter().fold(true, |ok, v| ok & (v.abs() <= ceiling))
}

/// Zera amostras não finitas do quadro e devolve o maior módulo.
fn sanitized_peak(frame: &mut [f32]) -> f32 {
    let mut peak = 0.0f32;
    for s in frame {
        if !s.is_finite() {
            *s = 0.0;
        }
        peak = peak.max(s.abs());
    }
    peak
}

/// Teto linear em `f32`, arredondado para baixo para que `amostra <= teto` valha também em `f64`.
fn ceiling_linear() -> f32 {
    let exact = 10f64.powf(CEILING_DB / 20.0);
    let rounded = exact as f32;
    if f64::from(rounded) > exact {
        f32::from_bits(rounded.to_bits() - 1)
    } else {
        rounded
    }
}

/// Barreira numérica da saída: amostra não finita vira 0 e o resto é presa em ±1.
/// Devolve quantas amostras não eram finitas.
pub fn barrier(buf: &mut [f32]) -> u32 {
    let mut bad = 0;
    for s in buf {
        let v = *s;
        let finite = v.abs() < f32::INFINITY;
        bad += u32::from(!finite);
        *s = if finite { v.clamp(-1.0, 1.0) } else { 0.0 };
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn below_ceiling_is_a_bit_exact_delay() {
        let mut l = Limiter::new(48_000.0, 2);
        let lat = l.latency_frames();
        assert_eq!(lat, 48);
        let input: Vec<f32> = (0..2 * 400)
            .map(|i| ((i as f32) * 0.37).sin() * 0.5)
            .collect();
        let mut out = input.clone();
        l.process(&mut out);
        assert!(out[..2 * lat].iter().all(|&v| v == 0.0));
        assert_eq!(&out[2 * lat..], &input[..input.len() - 2 * lat]);
    }

    #[test]
    fn never_exceeds_ceiling_on_a_burst() {
        let mut l = Limiter::new(48_000.0, 2);
        let mut buf: Vec<f32> = (0..2 * 4800)
            .map(|i| if (i / 2) % 7 < 3 { 8.0 } else { -6.0 })
            .collect();
        l.process(&mut buf);
        let exact = 10f64.powf(CEILING_DB / 20.0);
        assert!(buf.iter().all(|&v| f64::from(v.abs()) <= exact));
    }

    #[test]
    fn gain_is_linked_between_channels() {
        let mut l = Limiter::new(48_000.0, 2);
        let mut buf = vec![0.0f32; 2 * 400];
        for f in 0..400 {
            buf[2 * f] = 4.0;
            buf[2 * f + 1] = 0.1;
        }
        l.process(&mut buf);
        let f = 300;
        let ratio = buf[2 * f + 1] / buf[2 * f];
        assert!((ratio - 0.1 / 4.0).abs() < 1e-3, "{ratio}");
    }

    #[test]
    fn non_finite_input_becomes_silence() {
        let mut l = Limiter::new(48_000.0, 1);
        let mut buf = vec![f32::NAN; 300];
        buf[100] = f32::INFINITY;
        buf[101] = f32::NEG_INFINITY;
        l.process(&mut buf);
        assert!(buf.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn barrier_zeroes_non_finite_and_clamps() {
        let mut b = [0.5, f32::NAN, 2.0, -3.0, f32::INFINITY, f32::NEG_INFINITY];
        assert_eq!(barrier(&mut b), 3);
        assert_eq!(b, [0.5, 0.0, 1.0, -1.0, 0.0, 0.0]);
    }

    #[test]
    fn sliding_min_matches_a_brute_force_window() {
        let mut m = SlidingMin::new(5);
        let mut x: u32 = 12345;
        let mut history: Vec<f32> = Vec::new();
        for _ in 0..2000 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (x >> 16) as f32 / 65_536.0;
            history.push(v);
            let from = history.len().saturating_sub(5);
            let expected = history[from..].iter().copied().fold(f32::MAX, f32::min);
            assert_eq!(m.push(v), expected);
        }
    }

    /// Implementação direta de antes da otimização (varre as janelas a cada quadro): serve de oráculo.
    struct Reference {
        ceiling: f32,
        release: f64,
        hold_frames: usize,
        env: f64,
        hold_left: usize,
        delay: Vec<f32>,
        delay_pos: usize,
        wanted: Vec<f32>,
        floor: Vec<f32>,
        gain_pos: usize,
        channels: usize,
    }

    impl Reference {
        fn new(fs: f64, channels: usize) -> Reference {
            let la = ((fs * LOOKAHEAD_S).round() as usize).max(1);
            Reference {
                ceiling: ceiling_linear(),
                release: (-1.0 / (fs * RELEASE_S)).exp(),
                hold_frames: (fs * HOLD_S).round() as usize,
                env: 0.0,
                hold_left: 0,
                delay: vec![0.0; la * channels],
                delay_pos: 0,
                wanted: vec![1.0; la + 1],
                floor: vec![1.0; la + 1],
                gain_pos: 0,
                channels,
            }
        }

        fn process(&mut self, buf: &mut [f32]) {
            let ch = self.channels;
            for frame in buf.chunks_exact_mut(ch) {
                let mut peak = 0.0f32;
                for s in frame.iter_mut() {
                    if !s.is_finite() {
                        *s = 0.0;
                    }
                    peak = peak.max(s.abs());
                }
                let peak = f64::from(peak);
                if peak >= self.env {
                    self.env = peak;
                    self.hold_left = self.hold_frames;
                } else if self.hold_left > 0 {
                    self.hold_left -= 1;
                } else {
                    self.env = (self.env * self.release).max(peak);
                }
                let c = f64::from(self.ceiling);
                let w = if self.env > c {
                    (c / self.env) as f32
                } else {
                    1.0
                };
                let i = self.gain_pos;
                self.wanted[i] = w;
                self.floor[i] = self.wanted.iter().copied().fold(1.0, f32::min);
                self.gain_pos = (i + 1) % self.wanted.len();
                let gain = self.floor.iter().sum::<f32>() / self.floor.len() as f32;
                let slot = &mut self.delay[self.delay_pos * ch..(self.delay_pos + 1) * ch];
                for (s, d) in frame.iter_mut().zip(slot.iter_mut()) {
                    let out = *d * gain;
                    *d = *s;
                    *s = out.clamp(-self.ceiling, self.ceiling);
                }
                self.delay_pos = (self.delay_pos + 1) % (self.delay.len() / ch);
            }
        }
    }

    #[test]
    fn matches_the_reference_on_bursts_split_in_odd_blocks() {
        let mut x: u32 = 7;
        let mut noise = || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 8) as f32 / 8_388_608.0 - 1.0
        };
        let mut signal = Vec::new();
        for segment in 0..40 {
            let (frames, amp) = match segment % 4 {
                0 => (3000, 0.3),
                1 => (700, 6.0),
                2 => (1200, 0.9),
                _ => (50, 25.0),
            };
            for f in 0..frames {
                let tone = ((f as f32) * 0.07).sin();
                signal.push(amp * (0.7 * tone + 0.3 * noise()));
                signal.push(amp * (0.5 * tone - 0.5 * noise()));
            }
        }
        let sizes = [480usize, 100, 7, 1000, 48, 49, 1, 333];
        let (mut fast, mut reference) = (Limiter::new(48_000.0, 2), Reference::new(48_000.0, 2));
        let (mut a, mut b) = (signal.clone(), signal.clone());
        let (mut at, mut k) = (0, 0);
        while at < a.len() {
            let end = (at + 2 * sizes[k % sizes.len()]).min(a.len());
            fast.process(&mut a[at..end]);
            at = end;
            k += 1;
        }
        reference.process(&mut b);
        let worst = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 2e-6, "diferença máxima {worst:e}");
    }
}
