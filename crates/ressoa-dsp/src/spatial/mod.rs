//! Som espacial para fone: 7.1 virtual (HRTF) e Super Stereo.
//!
//! Cada canal de entrada vira um alto-falante virtual num azimute fixo (ITU-R BS.775: centro 0°, frente
//! ±30°, laterais ±110°, traseiros ±150°) e é convoluído com a resposta da cabeça KEMAR do MIT daquele
//! ângulo, uma por orelha. A LFE passa por um passa-baixa de 120 Hz (Linkwitz-Riley de 4ª ordem) e entra no
//! centro. Uma sala curta de reflexões iniciais externaliza o som. O Super Stereo é o mesmo motor com dois
//! alto-falantes virtuais em ±30°.
//!
//! Custo: o [`Spatializer`] desligado não gasta nada (quem chama pula a chamada com [`Spatializer::active`]);
//! ligado, soma `BLOCK` quadros de atraso (1,33 ms a 48 kHz). Nada aloca depois de `new`.
//!
//! HRTF: Gardner e Martin, MIT Media Lab, 1994 (uso livre citando os autores; ver `docs/creditos-imagens.md`).

mod conv;
pub mod hrtf;
mod room;

use crate::biquad::{Band, Coefs, Kind};
use conv::Convolver;
pub use conv::BLOCK;
use hrtf::Table;
use room::Room;

/// O que um canal de entrada vira.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    /// Alto-falante virtual no azimute dado, em graus; positivo à direita, 0° à frente.
    Az(i16),
    /// Efeitos de baixa frequência: passa-baixa e soma no centro.
    Lfe,
    /// Canal sem posição conhecida: ignorado.
    Mute,
}

/// Super Stereo: os dois canais viram alto-falantes a ±30°.
pub const STEREO: [Feed; 2] = [Feed::Az(-30), Feed::Az(30)];

/// Posição do Windows (`SPEAKER_*`) por bit da máscara.
const FRONT_LEFT: u32 = 0x1;
const FRONT_RIGHT: u32 = 0x2;
const FRONT_CENTER: u32 = 0x4;
const LFE: u32 = 0x8;
const BACK_LEFT: u32 = 0x10;
const BACK_RIGHT: u32 = 0x20;
const FRONT_LEFT_OF_CENTER: u32 = 0x40;
const FRONT_RIGHT_OF_CENTER: u32 = 0x80;
const BACK_CENTER: u32 = 0x100;
const SIDE_LEFT: u32 = 0x200;
const SIDE_RIGHT: u32 = 0x400;

/// Ganho da LFE somada ao centro (-3 dB).
const LFE_GAIN: f32 = std::f32::consts::FRAC_1_SQRT_2;
const LFE_CUTOFF_HZ: f64 = 120.0;

/// Posições com azimute fixo (os traseiros dependem do resto da máscara: ver [`feed_of`]).
const FIXED: [(u32, Feed); 9] = [
    (FRONT_LEFT, Feed::Az(-30)),
    (FRONT_RIGHT, Feed::Az(30)),
    (FRONT_CENTER, Feed::Az(0)),
    (LFE, Feed::Lfe),
    (FRONT_LEFT_OF_CENTER, Feed::Az(-15)),
    (FRONT_RIGHT_OF_CENTER, Feed::Az(15)),
    (BACK_CENTER, Feed::Az(180)),
    (SIDE_LEFT, Feed::Az(-110)),
    (SIDE_RIGHT, Feed::Az(110)),
];

/// O que o canal da posição `bit` vira; `back` é o azimute dos traseiros.
fn feed_of(bit: u32, back: i16) -> Feed {
    match bit {
        BACK_LEFT => Feed::Az(-back),
        BACK_RIGHT => Feed::Az(back),
        _ => FIXED
            .iter()
            .find(|(b, _)| *b == bit)
            .map_or(Feed::Mute, |&(_, f)| f),
    }
}

/// Alto-falantes virtuais de `channels` canais intercalados na ordem dos bits de `mask`, como no WASAPI.
/// `None` se a máscara não tiver exatamente `channels` bits. Com laterais presentes, os traseiros ficam em
/// ±150°; sem elas (5.1 do Windows) os traseiros fazem o papel de surround e ficam em ±110°.
pub fn layout(channels: usize, mask: u32) -> Option<Vec<Feed>> {
    if mask.count_ones() as usize != channels {
        return None;
    }
    let sides = mask & (SIDE_LEFT | SIDE_RIGHT) != 0;
    let back = if sides { 150 } else { 110 };
    Some(
        (0..32)
            .map(|bit| 1u32 << bit)
            .filter(|bit| mask & bit != 0)
            .map(|bit| feed_of(bit, back))
            .collect(),
    )
}

/// Para onde um canal de entrada vai.
#[derive(Clone, Copy)]
enum Route {
    Slot(usize),
    Lfe(usize),
    Mute,
}

/// Passa-baixa da LFE: dois biquads iguais em cascata.
struct Lowpass {
    c: Coefs,
    z: [[f64; 2]; 2],
}

impl Lowpass {
    fn new(fs: f64) -> Lowpass {
        let band = Band {
            kind: Kind::LowPass,
            f0: LFE_CUTOFF_HZ,
            gain_db: 0.0,
            q: std::f64::consts::FRAC_1_SQRT_2,
        };
        let identity = Coefs {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        };
        Lowpass {
            c: Coefs::design(&band, fs).unwrap_or(identity),
            z: [[0.0; 2]; 2],
        }
    }

    fn step(&mut self, x: f32) -> f32 {
        let c = &self.c;
        let mut v = f64::from(x);
        for z in &mut self.z {
            let y = c.b0 * v + z[0];
            z[0] = c.b1 * v - c.a1 * y + z[1];
            z[1] = c.b2 * v - c.a2 * y;
            v = y;
        }
        v as f32
    }
}

/// Núcleo: roteia os canais, convolui com o HRTF e aplica a sala. Sempre processa; quem liga e desliga
/// (com fade) é o [`Spatializer`].
pub struct Spatial {
    channels: usize,
    route: Vec<Route>,
    conv: Convolver,
    room: Option<Room>,
    lowpass: Lowpass,
    /// Um valor por slot, refeito a cada quadro.
    frame: Vec<f32>,
}

impl Spatial {
    /// `None` se não houver HRTF na taxa `fs` ou algum azimute não tiver medida. `room = false` entrega só
    /// o HRTF (para medir a resposta pura).
    pub fn new(feeds: &[Feed], fs: f64, room: bool) -> Option<Spatial> {
        if feeds.is_empty() {
            return None;
        }
        let table = Table::embedded(fs)?;
        let mut azimuths: Vec<i16> = Vec::new();
        for f in feeds {
            if let Feed::Az(a) = *f {
                if !azimuths.contains(&a) {
                    azimuths.push(a);
                }
            }
        }
        let irs: Option<Vec<_>> = azimuths.iter().map(|&a| table.pair(a)).collect();
        let slot_of = |a: i16| azimuths.iter().position(|&x| x == a);
        let route = feeds
            .iter()
            .map(|f| match *f {
                Feed::Az(a) => slot_of(a).map_or(Route::Mute, Route::Slot),
                Feed::Lfe => slot_of(0).map_or(Route::Mute, Route::Lfe),
                Feed::Mute => Route::Mute,
            })
            .collect();
        Some(Spatial {
            channels: feeds.len(),
            route,
            conv: Convolver::new(&irs?),
            room: room.then(|| Room::new(fs)),
            lowpass: Lowpass::new(fs),
            frame: vec![0.0; azimuths.len()],
        })
    }

    /// Canais intercalados de entrada.
    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn reset(&mut self) {
        self.conv.reset();
        if let Some(r) = self.room.as_mut() {
            r.reset();
        }
        self.lowpass.z = [[0.0; 2]; 2];
    }

    /// Converte `input` (quadros de `channels` valores) em `out` (quadros estéreo). Processa o menor
    /// número de quadros dos dois. A saída tem `BLOCK` quadros de atraso.
    pub fn process(&mut self, input: &[f32], out: &mut [f32]) {
        for (x, o) in input
            .chunks_exact(self.channels)
            .zip(out.as_chunks_mut::<2>().0.iter_mut())
        {
            self.frame.fill(0.0);
            let mut lfe = None;
            for (v, r) in x.iter().zip(&self.route) {
                match *r {
                    Route::Slot(s) => self.frame[s] += *v,
                    Route::Lfe(s) => lfe = Some((s, *v)),
                    Route::Mute => {}
                }
            }
            if let Some((s, v)) = lfe {
                self.frame[s] += LFE_GAIN * self.lowpass.step(v);
            }
            let (mut l, mut r) = self.conv.tick(&self.frame);
            if let Some(room) = self.room.as_mut() {
                (l, r) = room.process(l, r);
            }
            o[0] = l;
            o[1] = r;
        }
    }
}

/// Quadros por pedaço processado de cada vez (limita os buffers internos).
const CHUNK: usize = 512;
/// Duração do fade ao ligar e desligar.
const FADE_MS: f64 = 10.0;
/// Quadros de silêncio da entrada depois dos quais o estado interno (resposta da cabeça, sala, LFE) já é zero.
const TAIL_FRAMES: usize = 8192;

/// Liga e desliga o [`Spatial`] sem estalo e sem custo quando desligado.
pub struct Spatializer {
    core: Spatial,
    /// Saída processada de um pedaço, estéreo.
    wet: Vec<f32>,
    /// Cópia do pedaço de entrada para o modo no lugar (estéreo).
    copy: Vec<f32>,
    fade: Fade,
    /// Quadros seguidos entregues como silêncio pelo sistema.
    quiet: usize,
}

/// Mistura entre o sinal seco (o que o chamador já tinha) e o processado.
struct Fade {
    on: bool,
    amount: f32,
    step: f32,
}

impl Fade {
    /// Avança um quadro e devolve a quantidade de sinal processado.
    #[inline]
    fn next(&mut self) -> f32 {
        self.amount = if self.on {
            (self.amount + self.step).min(1.0)
        } else {
            (self.amount - self.step).max(0.0)
        };
        self.amount
    }
}

impl Spatializer {
    /// Spatializer dos canais `feeds`; `None` se não houver HRTF para `fs`.
    pub fn new(feeds: &[Feed], fs: f64) -> Option<Spatializer> {
        Some(Spatializer {
            core: Spatial::new(feeds, fs, true)?,
            wet: vec![0.0; CHUNK * 2],
            copy: vec![0.0; CHUNK * 2],
            fade: Fade {
                on: false,
                amount: 0.0,
                step: (1.0 / (FADE_MS * 1e-3 * fs)) as f32,
            },
            quiet: 0,
        })
    }

    /// Super Stereo (dois canais).
    pub fn stereo(fs: f64) -> Option<Spatializer> {
        Spatializer::new(&STEREO, fs)
    }

    /// 7.1 virtual (ou 5.1 etc.) para `channels` canais na ordem de `mask`.
    pub fn surround(channels: usize, mask: u32, fs: f64) -> Option<Spatializer> {
        Spatializer::new(&layout(channels, mask)?, fs)
    }

    /// Canais intercalados que a entrada tem.
    pub fn channels(&self) -> usize {
        self.core.channels()
    }

    /// Liga ou desliga (com fade). Ao ligar a partir do zero o estado interno é limpo.
    pub fn set(&mut self, on: bool) {
        if on && !self.fade.on && self.fade.amount == 0.0 {
            self.core.reset();
            self.quiet = 0;
        }
        self.fade.on = on;
    }

    /// Falso quando desligado e sem fade restante: o chamador não precisa chamar `run` nem `run_inplace`.
    pub fn active(&self) -> bool {
        self.fade.on || self.fade.amount > 0.0
    }

    /// `input` (`channels` por quadro) vira estéreo misturado em `dry`, que já traz o sinal seco (o
    /// downmix). `silent` marca um pacote que o sistema entregou como silêncio: depois de `TAIL_FRAMES` deles
    /// não há mais nada a processar e a chamada não custa nada. Devolve 1 se o sinal deixou de ser finito
    /// (o estado foi zerado), senão 0.
    pub fn run(&mut self, input: &[f32], dry: &mut [f32], silent: bool) -> u32 {
        self.quiet = if silent {
            self.quiet.saturating_add(dry.len() / 2)
        } else {
            0
        };
        if self.quiet >= TAIL_FRAMES {
            return 0;
        }
        let ch = self.core.channels;
        let mut faults = 0;
        for (inp, d) in input.chunks(CHUNK * ch).zip(dry.chunks_mut(CHUNK * 2)) {
            faults += chunk(&mut self.core, &mut self.wet, inp, d, &mut self.fade);
        }
        faults
    }

    /// Como `run` para entrada estéreo que já está em `buf` (substitui o conteúdo).
    pub fn run_inplace(&mut self, buf: &mut [f32]) -> u32 {
        let mut faults = 0;
        for d in buf.chunks_mut(CHUNK * 2) {
            self.copy[..d.len()].copy_from_slice(d);
            let inp = &self.copy[..d.len()];
            faults += chunk(&mut self.core, &mut self.wet, inp, d, &mut self.fade);
        }
        faults
    }
}

/// Processa um pedaço e o mistura em `dry`.
fn chunk(
    core: &mut Spatial,
    wet: &mut [f32],
    input: &[f32],
    dry: &mut [f32],
    fade: &mut Fade,
) -> u32 {
    let wet = &mut wet[..dry.len()];
    core.process(input, wet);
    let mut fault = 0;
    if !wet.iter().map(|&v| f64::from(v)).sum::<f64>().is_finite() {
        core.reset();
        wet.fill(0.0);
        fault = 1;
    }
    if fade.on && fade.amount >= 1.0 {
        dry.copy_from_slice(wet);
        return fault;
    }
    let (wet2, dry2) = (wet.as_chunks::<2>().0, dry.as_chunks_mut::<2>().0);
    for (w, d) in wet2.iter().zip(dry2.iter_mut()) {
        let a = fade.next();
        d[0] += a * (w[0] - d[0]);
        d[1] += a * (w[1] - d[1]);
    }
    fault
}
