//! Transições suaves de parâmetros: troca de cadeia de EQ por crossfade e rampa de ganho.

use crate::chain::Chain;

/// Duração do crossfade entre cadeias, em segundos.
const FADE_SECONDS: f64 = 0.020;

/// Tamanho do buffer de trabalho pré-alocado, em quadros. Blocos maiores são processados em fatias.
pub const MAX_BLOCK_FRAMES: usize = 4096;

/// Troca de cadeia de EQ sem cliques: durante 20 ms roda a cadeia velha e a nova sobre o mesmo bloco e
/// mistura com a curva `3t² - 2t³`. A cadeia nova entra aquecida: antes do fade ela processa (e descarta)
/// os últimos `MAX_BLOCK_FRAMES` quadros de entrada, para que seus estados já reflitam o sinal em curso
/// (filtros graves partindo de estado zero soltam um transiente de baixa frequência).
///
/// Fluxo: `start` coloca a nova cadeia; o fade começa no próximo `process`. Se já houver um fade ou uma
/// cadeia aposentada esperando `take_retired`, a nova cadeia fica pendente (uma só; a pendente anterior é
/// devolvida por `start`) e o fade dela começa assim que o chamador recolher a aposentada. As cadeias
/// devolvidas por `start` e `take_retired` devem ser liberadas fora da thread de áudio.
///
/// O buffer de trabalho e o histórico de entrada (`MAX_BLOCK_FRAMES` quadros por canal cada) são alocados
/// em `new`; `process` não aloca.
pub struct Crossfade {
    channels: usize,
    fade_frames: usize,
    cur: Box<Chain>,
    /// Destino do fade em andamento.
    fading: Option<Box<Chain>>,
    pending: Option<Box<Chain>>,
    retired: Option<Box<Chain>>,
    /// Quadros já cobertos pelo fade em andamento.
    pos: usize,
    work: Vec<f32>,
    /// Histórico circular da entrada (antes do EQ), em amostras intercaladas.
    recent: Vec<f32>,
    recent_pos: usize,
    recent_len: usize,
}

impl Crossfade {
    /// `cur` é a cadeia ativa; `fs` define a duração do fade (20 ms).
    pub fn new(cur: Box<Chain>, fs: f64) -> Crossfade {
        let channels = cur.channels();
        let fade_frames = ((fs * FADE_SECONDS).round() as usize).max(1);
        Crossfade {
            channels,
            fade_frames,
            cur,
            fading: None,
            pending: None,
            retired: None,
            pos: 0,
            work: vec![0.0; MAX_BLOCK_FRAMES * channels],
            recent: vec![0.0; MAX_BLOCK_FRAMES * channels],
            recent_pos: 0,
            recent_len: 0,
        }
    }

    /// Agenda a troca para `next`. Devolve uma cadeia que não será usada: a pendente que `next`
    /// substituiu, ou o próprio `next` se o número de canais não bate.
    pub fn start(&mut self, next: Box<Chain>) -> Option<Box<Chain>> {
        if next.channels() != self.channels {
            return Some(next);
        }
        let dropped = self.pending.replace(next);
        self.promote();
        dropped
    }

    /// Cadeia velha de um fade concluído, para o chamador liberar fora da thread de áudio.
    pub fn take_retired(&mut self) -> Option<Box<Chain>> {
        let old = self.retired.take();
        self.promote();
        old
    }

    /// Processa `buf` no lugar (quadros inteiros). Devolve a soma dos contadores da guarda numérica das
    /// cadeias envolvidas (0 quando tudo está finito).
    pub fn process(&mut self, buf: &mut [f32]) -> u32 {
        let whole = buf.len() - buf.len() % self.channels;
        let slice = MAX_BLOCK_FRAMES * self.channels;
        let mut events = 0;
        for chunk in buf[..whole].chunks_mut(slice) {
            events += self.process_slice(chunk);
        }
        events
    }

    fn process_slice(&mut self, chunk: &mut [f32]) -> u32 {
        self.remember(chunk);
        let Some(next) = self.fading.as_mut() else {
            return self.cur.process(chunk);
        };
        let work = &mut self.work[..chunk.len()];
        work.copy_from_slice(chunk);
        let events = self.cur.process(chunk) + next.process(work);
        mix_fade(chunk, work, self.channels, self.pos, self.fade_frames);
        self.pos += chunk.len() / self.channels;
        if self.pos >= self.fade_frames {
            self.finish();
        }
        events
    }

    /// Conclui o fade: a nova vira ativa e a velha vai para `retired`.
    fn finish(&mut self) {
        if let Some(next) = self.fading.take() {
            self.retired = Some(std::mem::replace(&mut self.cur, next));
        }
        self.pos = 0;
        self.promote();
    }

    /// Começa o fade da pendente quando nada estiver em andamento nem esperando ser recolhido.
    fn promote(&mut self) {
        if self.fading.is_none() && self.retired.is_none() {
            self.fading = self.pending.take().map(|mut next| {
                self.warm_up(&mut next);
                next
            });
            self.pos = 0;
        }
    }

    /// Guarda a entrada do bloco no histórico circular.
    fn remember(&mut self, chunk: &[f32]) {
        let cap = self.recent.len();
        let first = (cap - self.recent_pos).min(chunk.len());
        self.recent[self.recent_pos..self.recent_pos + first].copy_from_slice(&chunk[..first]);
        self.recent[..chunk.len() - first].copy_from_slice(&chunk[first..]);
        self.recent_pos = (self.recent_pos + chunk.len()) % cap;
        self.recent_len = (self.recent_len + chunk.len()).min(cap);
    }

    /// Passa o histórico de entrada (em ordem cronológica) pela cadeia, descartando a saída.
    fn warm_up(&mut self, chain: &mut Chain) {
        let (cap, len) = (self.recent.len(), self.recent_len);
        let start = (self.recent_pos + cap - len) % cap;
        let first = (cap - start).min(len);
        self.work[..first].copy_from_slice(&self.recent[start..start + first]);
        self.work[first..len].copy_from_slice(&self.recent[..len - first]);
        chain.process(&mut self.work[..len]);
    }
}

/// `out = (1 - g) * out + g * next` com `g = 3t² - 2t³`, `t = (pos + i) / len` limitado a 1.
fn mix_fade(out: &mut [f32], next: &[f32], channels: usize, pos: usize, len: usize) {
    let frames = out
        .chunks_exact_mut(channels)
        .zip(next.chunks_exact(channels));
    for (i, (o, n)) in frames.enumerate() {
        let t = ((pos + i) as f32 / len as f32).min(1.0);
        let g = t * t * (3.0 - 2.0 * t);
        for (a, b) in o.iter_mut().zip(n) {
            *a += g * (*b - *a);
        }
    }
}

/// Rampa linear de ganho (volume ou mudo sem cliques). Começa em ganho 1.
pub struct Ramp {
    ramp_frames: usize,
    gain: f32,
    target: f32,
    step: f32,
    remaining: usize,
}

impl Ramp {
    /// `ms` é a duração da rampa de qualquer mudança de alvo; `fs` a taxa de amostragem.
    pub fn new(fs: f64, ms: f64) -> Ramp {
        let ramp_frames = (fs * ms / 1000.0).round().max(0.0) as usize;
        Ramp {
            ramp_frames,
            gain: 1.0,
            target: 1.0,
            step: 0.0,
            remaining: 0,
        }
    }

    /// Novo alvo de ganho linear, alcançado linearmente a partir do ganho atual. Valor não finito é
    /// ignorado.
    pub fn set(&mut self, target: f32) {
        if !target.is_finite() {
            return;
        }
        self.target = target;
        self.remaining = self.ramp_frames;
        if self.remaining == 0 {
            self.gain = target;
        } else {
            self.step = (target - self.gain) / self.remaining as f32;
        }
    }

    /// Aplica o ganho a `buf` (`channels` canais intercalados).
    pub fn apply(&mut self, buf: &mut [f32], channels: usize) {
        for frame in buf.chunks_exact_mut(channels.max(1)) {
            self.advance();
            for s in frame {
                *s *= self.gain;
            }
        }
    }

    fn advance(&mut self) {
        if self.remaining == 0 {
            return;
        }
        self.remaining -= 1;
        self.gain = if self.remaining == 0 {
            self.target
        } else {
            self.gain + self.step
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biquad::{Band, Kind};

    fn chain(gain_db: f64) -> Box<Chain> {
        Box::new(Chain::new(1, 48_000.0, &[], gain_db))
    }

    fn eq_chain(gain_db: f64) -> Box<Chain> {
        let b = Band {
            kind: Kind::Peaking,
            f0: 1000.0,
            gain_db,
            q: 1.0,
        };
        Box::new(Chain::new(1, 48_000.0, &[b], 0.0))
    }

    #[test]
    fn ramp_reaches_target_and_stays() {
        let mut r = Ramp::new(1000.0, 10.0);
        r.set(0.0);
        let mut buf = [1.0f32; 20];
        r.apply(&mut buf, 1);
        assert!(buf[0] < 1.0 && buf[0] > 0.8);
        assert!(buf[9] < 0.05);
        assert_eq!(&buf[10..], &[0.0; 10]);
    }

    #[test]
    fn ramp_with_zero_ms_is_immediate_and_ignores_nan() {
        let mut r = Ramp::new(48_000.0, 0.0);
        r.set(0.5);
        r.set(f32::NAN);
        let mut buf = [1.0f32; 4];
        r.apply(&mut buf, 2);
        assert_eq!(buf, [0.5; 4]);
    }

    #[test]
    fn fade_runs_20ms_then_retires_old_chain() {
        let mut xf = Crossfade::new(chain(0.0), 48_000.0);
        assert!(xf.start(chain(-6.0)).is_none());
        let mut buf = vec![1.0f32; 960];
        xf.process(&mut buf);
        assert!((buf[0] - 1.0).abs() < 1e-6);
        assert!(buf.windows(2).all(|w| w[1] <= w[0] + 1e-7));
        assert!(xf.take_retired().is_some());
        let mut buf = [1.0f32; 4];
        xf.process(&mut buf);
        assert!((buf[0] - 0.501_187_2).abs() < 1e-6);
        assert!(xf.take_retired().is_none());
    }

    #[test]
    fn second_start_during_fade_becomes_pending_and_runs_after() {
        let mut xf = Crossfade::new(chain(0.0), 48_000.0);
        assert!(xf.start(chain(-6.0)).is_none());
        assert!(xf.start(chain(-12.0)).is_none());
        // a pendente é substituída e devolvida
        assert!(xf.start(chain(-3.0)).is_some());
        let mut buf = vec![1.0f32; 960];
        xf.process(&mut buf);
        // a velha aguarda ser recolhida; só então a pendente começa
        assert!(xf.take_retired().is_some());
        let mut buf = vec![1.0f32; 960];
        xf.process(&mut buf);
        assert!(xf.take_retired().is_some());
        let mut buf = [1.0f32; 2];
        xf.process(&mut buf);
        assert!((buf[0] - 0.707_945_8).abs() < 1e-6);
    }

    #[test]
    fn channel_mismatch_is_handed_back() {
        let mut xf = Crossfade::new(chain(0.0), 48_000.0);
        let stereo = Box::new(Chain::new(2, 48_000.0, &[], 0.0));
        assert!(xf.start(stereo).is_some());
    }

    #[test]
    fn blocks_larger_than_the_work_buffer_are_sliced() {
        let mut xf = Crossfade::new(eq_chain(0.0), 48_000.0);
        xf.start(eq_chain(6.0));
        let mut buf = vec![0.1f32; MAX_BLOCK_FRAMES * 2 + 100];
        assert_eq!(xf.process(&mut buf), 0);
        assert!(buf.iter().all(|v| v.is_finite()));
    }
}
