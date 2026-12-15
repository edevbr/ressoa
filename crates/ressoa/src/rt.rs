//! Real-time threads. Output (T1): wakes on the headset's render event, drains the loopback of every
//! virtual channel into its FIFO, corrects clock drift, applies the channel EQ and gain, sums, limits and
//! writes. Mic (T2): wakes on the render event of "Ressoa Microfone (entrada do motor)" and relays the physical mic into it.
//! Nothing here allocates, frees or locks after setup; retired EQ chains go back to the control thread.
use crate::fifo::Fifo;
use ressoa_config::Spatial;
use ressoa_dsp::chain::Chain;
use ressoa_dsp::drift::Drift;
use ressoa_dsp::limiter::{barrier, Limiter};
use ressoa_dsp::mix::Downmix;
use ressoa_dsp::resample::Resampler;
use ressoa_dsp::voice::VoiceChain;
use ressoa_dsp::xfade::{Crossfade, Ramp};
use ressoa_dsp::Spatializer;
use ressoa_win::status::{bump, Status};
use ressoa_win::stream::{Capture, Packet, Render, AUDCLNT_E_DEVICE_INVALIDATED};
use rtrb::{Consumer, Producer};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

pub const FS: f64 = 48_000.0;
/// Largest period (frames) the scratch buffers hold; device buffers above this are refused at build time.
pub const MAX_FRAMES: usize = 4096;
/// Largest loopback/capture packet accepted in one read.
const PACKET_MAX: usize = 2048;
const MAX_PPM: f64 = 1000.0;
/// Consecutive 200 ms event timeouts after which the device counts as gone: a removed endpoint in exclusive
/// mode just stops signalling, and no call returns `AUDCLNT_E_DEVICE_INVALIDATED`.
const MAX_TIMEOUTS: u32 = 5;

/// Wait for the next period: `Ok(true)` when signalled, `Ok(false)` on a timeout (counted in `late`), and
/// `Err` with the failure code once the device is presumed gone.
fn next_period(r: &Render, late: &AtomicU32, timeouts: &mut u32) -> Result<bool, i32> {
    if r.wait(200) {
        *timeouts = 0;
        return Ok(true);
    }
    bump(late, 1);
    *timeouts += 1;
    if *timeouts >= MAX_TIMEOUTS {
        Err(AUDCLNT_E_DEVICE_INVALIDATED)
    } else {
        Ok(false)
    }
}

/// Per-thread setup of an audio thread: COM (MTA), MMCSS "Pro Audio", and flush-to-zero plus
/// denormals-are-zero. Without FTZ/DAZ the IIR states (biquads, limiter envelope) decay into subnormal
/// numbers on silence and the thread's CPU climbs from ~1 % to ~4 % of a core within a minute (measured).
fn realtime_thread() {
    let _ = ressoa_win::com::init_mta();
    ressoa_win::sessions::pro_audio_thread();
    #[cfg(target_arch = "x86_64")]
    // SAFETY: only sets the FTZ (bit 15) and DAZ (bit 6) flags of this thread's MXCSR.
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }
}

#[cfg(feature = "rt-check")]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// Runs one real-time step. In `rt-check` builds (`--profile rt-check --features rt-check`) any allocation
/// or free inside it aborts the process (CA9); in normal builds it is a plain call.
#[inline(always)]
fn no_alloc<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(feature = "rt-check")]
    return assert_no_alloc::assert_no_alloc(f);
    #[cfg(not(feature = "rt-check"))]
    f()
}

/// Control thread to output thread.
pub enum ToRt {
    Chain(usize, Box<Chain>),
    Gain(usize, f32),
    Master(f32),
    /// Som espacial da faixa (índice, efeitos ligados), vindo de `output.spatial`.
    Spatial(usize, Spatial),
}

/// Flags shared between the control thread and one output graph.
#[derive(Default)]
pub struct Shared {
    pub stop: AtomicBool,
    /// First render and first loopback packet done (the defaults may be pointed at the virtual endpoints).
    pub started: AtomicBool,
    /// HRESULT of the failure that ended the output thread (0 = none).
    pub failed: AtomicI32,
}

/// FIFO level the drift controller holds: one capture packet (the level saw-tooths by a packet; the slow drift
/// PI keeps the mean within that band for drifts under ~100 ppm), one output period, 2.5 ms of jitter.
pub fn fifo_target(packet_frames: usize, period_frames: usize) -> usize {
    packet_frames + period_frames + 120
}

/// Consecutive silent capture frames (packets Windows flags as silent) after which a lane stops processing:
/// 1 s, longer than the FIFO, so everything queued and every filter state is already silence.
const QUIET_FRAMES: usize = 48_000;

/// Ring of capture data plus its drift-corrected reader.
struct Reader {
    fifo: Fifo,
    rs: Resampler,
    drift: Drift,
    target: usize,
    primed: bool,
    /// Consecutive frames that arrived in packets flagged silent.
    quiet: usize,
}

/// What one `Reader::pull` produced.
struct Pulled {
    underrun: bool,
}

impl Reader {
    fn new(channels: usize, target: usize) -> Reader {
        Reader {
            fifo: Fifo::new(channels, target * 4 + PACKET_MAX),
            rs: Resampler::new(channels),
            drift: Drift::new(target as f64, MAX_PPM),
            target,
            primed: false,
            quiet: 0,
        }
    }

    /// Move every ready packet from `read` (a capture) into the FIFO. Returns (packets, overruns,
    /// discontinuities).
    fn pump(
        &mut self,
        mut read: impl FnMut(&mut [f32]) -> ressoa_win::Result<Option<Packet>>,
    ) -> ressoa_win::Result<(u32, u32, u32)> {
        let (mut packets, mut over, mut disc) = (0, 0, 0);
        loop {
            let (tail, overrun) = self.fifo.tail(PACKET_MAX);
            over += overrun as u32;
            let Some(p) = read(tail)? else { break };
            self.fifo.commit(p.frames as usize);
            self.quiet = if p.silent {
                self.quiet + p.frames as usize
            } else {
                0
            };
            packets += 1;
            disc += p.discontinuity as u32;
        }
        Ok((packets, over, disc))
    }

    /// Fill `out` (whole frames) with drift-corrected audio; zeros while (re)priming. Priming starts exactly
    /// at the target level: packets arrive in 10 ms blocks, so the FIFO can cross the target by up to a whole
    /// packet, and the deliberately slow drift loop would take minutes to drain that extra latency.
    fn pull(&mut self, out: &mut [f32], frames: usize) -> Pulled {
        if !self.primed {
            if self.fifo.frames() < self.target {
                out.fill(0.0);
                return Pulled { underrun: false };
            }
            self.fifo.consume(self.fifo.frames() - self.target);
            self.primed = true;
        }
        let ratio = self
            .drift
            .update(self.fifo.frames() as f64, frames as f64 / FS);
        let (used, made) = self.rs.process(self.fifo.data(), ratio, out);
        self.fifo.consume(used);
        let underrun = made < frames;
        if underrun {
            let ch = out.len() / frames;
            out[made * ch..].fill(0.0);
            self.primed = false;
        }
        Pulled { underrun }
    }

    /// True while the input has been silent for `QUIET_FRAMES`: the queued audio (silence) is dropped down to
    /// the level an active period would leave (target minus this period's frames) instead of being resampled,
    /// which keeps the FIFO bounded without the drift loop and resumes exactly like an active lane.
    fn idle(&mut self, frames: usize) -> bool {
        let idle = self.primed && self.quiet >= QUIET_FRAMES;
        if idle {
            let keep = self.target.saturating_sub(frames);
            self.fifo.consume(self.fifo.frames().saturating_sub(keep));
        }
        idle
    }
}

/// Loopback of a virtual channel, downmixed to stereo when the endpoint has another layout (the Gaming
/// endpoint is 7.1): Windows' own downmix normalizes and would make stereo game audio 13.5 dB quieter.
/// With `output.spatial.surround` the multichannel Gaming loopback is virtualized (HRTF) instead of
/// downmixed; the downmix keeps running underneath as the dry signal of the fade.
pub struct Source {
    cap: Capture,
    down: Option<(Downmix, Vec<f32>)>,
    /// 7.1 virtual, só nas faixas com mais de dois canais que pedem (Jogo); pronto e sem custo enquanto desligado.
    virt: Option<Spatializer>,
    /// Pacotes com sinal inválido que o 7.1 virtual zerou desde a última contagem.
    faults: u32,
}

impl Source {
    pub fn new(cap: Capture, virtualize: bool) -> Source {
        let ch = cap.format.channels as usize;
        let down = (ch != 2).then(|| {
            (
                Downmix::new(ch, cap.format.mask),
                vec![0.0; PACKET_MAX * ch],
            )
        });
        let virt = (virtualize && ch > 2)
            .then(|| Spatializer::surround(ch, cap.format.mask, FS))
            .flatten();
        Source {
            cap,
            down,
            virt,
            faults: 0,
        }
    }

    /// Whether this source has a multichannel layout the virtual 7.1 can take over.
    fn virtualizes(&self) -> bool {
        self.virt.is_some()
    }

    fn set_virtual(&mut self, on: bool) {
        if let Some(v) = self.virt.as_mut() {
            v.set(on);
        }
    }

    /// Next packet as stereo frames in `dst` (room for `PACKET_MAX` frames).
    fn read(&mut self, dst: &mut [f32]) -> ressoa_win::Result<Option<Packet>> {
        let Some((mix, buf)) = self.down.as_mut() else {
            return self.cap.read(dst);
        };
        let Some(mut p) = self.cap.read(buf)? else {
            return Ok(None);
        };
        let input = &buf[..p.frames as usize * mix.channels()];
        p.frames = mix.process(input, dst) as u32;
        if let Some(v) = self.virt.as_mut().filter(|v| v.active()) {
            self.faults += v.run(input, &mut dst[..p.frames as usize * 2], p.silent);
        }
        Ok(Some(p))
    }
}

/// One virtual channel on the output thread.
pub struct Lane {
    src: Source,
    reader: Reader,
    xf: Crossfade,
    gain: Ramp,
    scratch: Vec<f32>,
    /// Super Stereo, depois do downmix e antes do EQ; pronto desde o início e sem custo enquanto desligado.
    stereo: Option<Spatializer>,
}

impl Lane {
    pub fn new(src: Source, chain: Box<Chain>, gain: f32, target: usize, spatial: Spatial) -> Lane {
        let mut ramp = Ramp::new(FS, 10.0);
        ramp.set(gain);
        let mut lane = Lane {
            src,
            reader: Reader::new(2, target),
            xf: Crossfade::new(chain, FS),
            gain: ramp,
            scratch: vec![0.0; MAX_FRAMES * 2],
            stereo: Spatializer::stereo(FS),
        };
        lane.set_spatial(spatial);
        lane
    }

    /// Liga ou desliga o som espacial da faixa. O 7.1 virtual (só em fonte multicanal) já entrega estéreo
    /// binaural, então o Super Stereo fica de fora quando ele está em uso.
    pub fn set_spatial(&mut self, fx: Spatial) {
        let virt = fx.surround && self.src.virtualizes();
        self.src.set_virtual(virt);
        if let Some(s) = self.stereo.as_mut() {
            s.set(fx.super_stereo && !virt);
        }
    }

    /// Add this lane's next `frames` frames into `mix`. Returns false when the lane is idle (silent input):
    /// then it adds nothing and costs no DSP.
    fn mix_into(&mut self, mix: &mut [f32], frames: usize, st: &Status) -> bool {
        if self.reader.idle(frames) {
            return false;
        }
        let buf = &mut self.scratch[..frames * 2];
        let p = self.reader.pull(buf, frames);
        bump(&st.underrun, p.underrun as u32);
        if let Some(s) = self.stereo.as_mut().filter(|s| s.active()) {
            bump(&st.nonfinite, s.run_inplace(buf));
        }
        bump(&st.nonfinite, self.xf.process(buf));
        self.gain.apply(buf, 2);
        for (m, s) in mix.iter_mut().zip(buf.iter()) {
            *m += *s;
        }
        true
    }
}

/// Everything the output thread owns.
pub struct Output {
    pub render: Render,
    pub lanes: Vec<Lane>,
    pub limiter: Limiter,
    /// Software master volume (only when the device has no hardware volume in exclusive mode).
    pub master: Option<Ramp>,
    /// Consecutive periods in which every lane was idle.
    pub quiet: u32,
}

/// Copy `frames` frames of `src` (`src_ch` channels) into `dst` (`dst_ch` channels): mono goes to the first
/// two outputs, stereo to front left/right (average for a mono device), extra outputs stay silent.
pub fn spread(src: &[f32], src_ch: usize, dst: &mut [f32], dst_ch: usize) {
    for (s, d) in src.chunks_exact(src_ch).zip(dst.chunks_exact_mut(dst_ch)) {
        d.fill(0.0);
        match (src_ch, dst_ch) {
            (2, 1) => d[0] = 0.5 * (s[0] + s[1]),
            (1, _) => d[..dst_ch.min(2)].fill(s[0]),
            _ => d[..2].copy_from_slice(&s[..2]),
        }
    }
}

struct OutBufs {
    mix: Vec<f32>,
    dev: Vec<f32>,
}

impl Output {
    fn apply(&mut self, msg: ToRt, retired: &mut Producer<Box<Chain>>) {
        match msg {
            ToRt::Chain(i, c) => {
                if let Some(old) = self.lanes.get_mut(i).and_then(|l| l.xf.start(c)) {
                    let _ = retired.push(old);
                }
            }
            ToRt::Gain(i, g) => {
                if let Some(l) = self.lanes.get_mut(i) {
                    l.gain.set(g);
                }
            }
            ToRt::Master(g) => {
                if let Some(m) = self.master.as_mut() {
                    m.set(g);
                }
            }
            ToRt::Spatial(i, fx) => {
                if let Some(l) = self.lanes.get_mut(i) {
                    l.set_spatial(fx);
                }
            }
        }
    }

    /// One wake-up: pump loopbacks, mix, write. Returns whether any loopback packet arrived.
    fn cycle(&mut self, b: &mut OutBufs, st: &Status) -> ressoa_win::Result<bool> {
        let mut got = false;
        for lane in &mut self.lanes {
            let src = &mut lane.src;
            let (packets, over, disc) = lane.reader.pump(|d| src.read(d))?;
            got |= packets > 0;
            bump(&st.overrun, over);
            bump(&st.discontinuity, disc);
            bump(&st.nonfinite, std::mem::take(&mut lane.src.faults));
        }
        let frames = (self.render.writable()? as usize).min(MAX_FRAMES);
        if frames == 0 {
            return Ok(got);
        }
        let mix = &mut b.mix[..frames * 2];
        mix.fill(0.0);
        let mut active = false;
        for lane in &mut self.lanes {
            active |= lane.mix_into(mix, frames, st);
        }
        self.quiet = if active {
            0
        } else {
            self.quiet.saturating_add(1)
        };
        // Two idle periods (20 ms) flush the limiter's 1 ms delay line: from then on, write silence directly.
        if self.quiet >= 2 {
            self.render.write_silence(frames as u32)?;
        } else {
            self.finish_mix(&mut b.mix[..frames * 2], &mut b.dev, st)?;
        }
        let queued = self.lanes.first().map_or(0, |l| l.reader.fifo.frames());
        st.latency_us.store(
            ((queued + frames) as f64 * 1e6 / FS) as u32,
            Ordering::Relaxed,
        );
        Ok(got)
    }

    /// Master volume, limiter, numeric barrier, channel layout and write.
    fn finish_mix(
        &mut self,
        mix: &mut [f32],
        dev: &mut [f32],
        st: &Status,
    ) -> ressoa_win::Result<()> {
        if let Some(m) = self.master.as_mut() {
            m.apply(mix, 2);
        }
        self.limiter.process(mix);
        bump(&st.nonfinite, barrier(mix));
        let ch = self.render.format.channels as usize;
        let frames = mix.len() / 2;
        spread(mix, 2, &mut dev[..frames * ch], ch);
        self.render.write(&dev[..frames * ch], frames as u32)
    }

    fn retire(&mut self, retired: &mut Producer<Box<Chain>>) {
        for lane in &mut self.lanes {
            if let Some(old) = lane.xf.take_retired() {
                let _ = retired.push(old);
            }
        }
    }
}

fn start_streams(o: &Output) -> ressoa_win::Result<()> {
    o.render.write_silence(o.render.buffer_frames)?;
    for lane in &o.lanes {
        lane.src.cap.start()?;
    }
    o.render.start()
}

/// Output thread body. Returns when `sh.stop` is set or a device fails (code in `sh.failed`).
pub fn run_output(
    mut o: Output,
    st: &Status,
    sh: &Shared,
    rx: &mut Consumer<ToRt>,
    retired: &mut Producer<Box<Chain>>,
) {
    realtime_thread();
    let ch = o.render.format.channels as usize;
    let mut b = OutBufs {
        mix: vec![0.0; MAX_FRAMES * 2],
        dev: vec![0.0; MAX_FRAMES * ch],
    };
    if let Err(e) = start_streams(&o) {
        sh.failed.store(e.code().0, Ordering::Release);
        return;
    }
    let mut timeouts = 0;
    while !sh.stop.load(Ordering::Acquire) {
        match next_period(&o.render, &st.late, &mut timeouts) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(code) => {
                sh.failed.store(code, Ordering::Release);
                break;
            }
        }
        let step = no_alloc(|| {
            while let Ok(msg) = rx.pop() {
                o.apply(msg, retired);
            }
            let r = o.cycle(&mut b, st);
            o.retire(retired);
            r
        });
        match step {
            Ok(got) if got => sh.started.store(true, Ordering::Release),
            Ok(_) => {}
            Err(e) => {
                sh.failed.store(e.code().0, Ordering::Release);
                break;
            }
        }
    }
    o.render.stop();
}

/// Flags shared between the control thread and the mic relay thread.
#[derive(Default)]
pub struct MicShared {
    pub stop: AtomicBool,
    /// HRESULT of the failure that ended the mic thread (0 = none).
    pub failed: AtomicI32,
    /// Boost gain as `f32` bits; set before the thread starts and on every config change.
    gain: AtomicU32,
}

impl MicShared {
    pub fn set_gain(&self, g: f32) {
        self.gain.store(g.to_bits(), Ordering::Relaxed);
    }

    fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }
}

/// Mic relay: physical capture (mono) into the "Ressoa Microfone (entrada do motor)" render endpoint, through the optional
/// voice chain, then the boost gain and a limiter so a boosted voice does not clip.
pub struct Mic {
    pub cap: Capture,
    pub render: Render,
    reader: Reader,
    voice: Option<VoiceChain>,
    gain: Ramp,
    target: f32,
    limiter: Limiter,
}

impl Mic {
    pub fn new(cap: Capture, render: Render, voice: Option<VoiceChain>) -> Mic {
        let target = fifo_target(480, render.buffer_frames as usize);
        Mic {
            cap,
            render,
            reader: Reader::new(1, target),
            voice,
            gain: Ramp::new(FS, 10.0),
            target: f32::NAN,
            limiter: Limiter::new(FS, 1),
        }
    }

    fn cycle(
        &mut self,
        bufs: (&mut [f32], &mut [f32]),
        gain: f32,
        st: &Status,
    ) -> ressoa_win::Result<()> {
        let cap = &self.cap;
        let (_, over, _) = self.reader.pump(|d| cap.read(d))?;
        bump(&st.mic_overrun, over);
        let frames = (self.render.writable()? as usize).min(MAX_FRAMES);
        if frames == 0 {
            return Ok(());
        }
        let m = &mut bufs.0[..frames];
        bump(
            &st.mic_underrun,
            self.reader.pull(m, frames).underrun as u32,
        );
        if gain != self.target {
            self.target = gain;
            self.gain.set(gain);
        }
        if let Some(voice) = &mut self.voice {
            voice.process(m);
        }
        self.gain.apply(m, 1);
        self.limiter.process(m);
        bump(&st.nonfinite, barrier(m));
        let ch = self.render.format.channels as usize;
        let dev = &mut bufs.1[..frames * ch];
        spread(m, 1, dev, ch);
        self.render.write(dev, frames as u32)
    }
}

/// Mic thread body. Returns when `sh.stop` is set or a device fails (code in `sh.failed`).
pub fn run_mic(mut m: Mic, st: &Status, sh: &MicShared) {
    realtime_thread();
    let ch = m.render.format.channels as usize;
    let (mut mono, mut dev) = (vec![0.0; MAX_FRAMES], vec![0.0; MAX_FRAMES * ch]);
    let started = m
        .render
        .write_silence(m.render.buffer_frames)
        .and_then(|_| m.cap.start())
        .and_then(|_| m.render.start());
    if let Err(e) = started {
        sh.failed.store(e.code().0, Ordering::Release);
        return;
    }
    let mut timeouts = 0;
    while !sh.stop.load(Ordering::Acquire) {
        match next_period(&m.render, &st.mic_late, &mut timeouts) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(code) => {
                sh.failed.store(code, Ordering::Release);
                break;
            }
        }
        if let Err(e) = no_alloc(|| m.cycle((&mut mono, &mut dev), sh.gain(), st)) {
            sh.failed.store(e.code().0, Ordering::Release);
            break;
        }
    }
    m.render.stop();
    m.cap.stop();
}

#[cfg(test)]
mod tests {
    use super::spread;

    #[test]
    fn stereo_lands_on_front_pair_and_mono_on_both_sides() {
        let mut dev = [9.0f32; 8];
        spread(&[0.5, -0.5], 2, &mut dev, 8);
        assert_eq!(dev, [0.5, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let mut st = [9.0f32; 4];
        spread(&[0.25, 0.75], 1, &mut st, 2);
        assert_eq!(st, [0.25, 0.25, 0.75, 0.75]);
        let mut mono = [0.0f32; 1];
        spread(&[1.0, 0.0], 2, &mut mono, 1);
        assert_eq!(mono, [0.5]);
    }
}
