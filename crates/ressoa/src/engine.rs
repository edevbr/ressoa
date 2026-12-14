//! Engine control thread (T0): preflight, graph build, config hot reload, channel mute, mic gating,
//! Windows defaults, coexistence watch and rebuild on device failure. The audio itself runs in `rt`.
use crate::rt::{self, Lane, Mic, MicShared, Output, Shared, Source, ToRt, FS, MAX_FRAMES};
use crate::{checks, defaults, guard, log, names, voice};
use ressoa_config::{paths, store, ChannelId, Config, FilterKind, Input, Sound, Spatial};
use ressoa_dsp::chain::Chain;
use ressoa_dsp::limiter::Limiter;
use ressoa_dsp::xfade::Ramp;
use ressoa_dsp::{boosts, mix::chatmix_gains, Band, Kind};
use ressoa_win::devices::{find_virtual, pick_physical, Flow, ROLE_MIC};
use ressoa_win::notify::DefaultWatcher;
use ressoa_win::sessions;
use ressoa_win::status::{flags, Created, State, StatusWriter};
use ressoa_win::stream::{self, Capture, KeepAlive, Mode, Render};
use ressoa_win::volume::{self, Volume};
use rtrb::RingBuffer;
use std::sync::atomic::Ordering;
use std::thread::{Scope, ScopedJoinHandle};
use std::time::{Duration, Instant, SystemTime};

const TICK_MS: u32 = 250;
const LOOPBACK_BUFFER_HNS: i64 = 500_000;
const MIC_BUFFER_HNS: i64 = 200_000;
/// Ticks without anyone recording from "Sonar - Microphone" before the physical mic is closed.
const MIC_IDLE_TICKS: u32 = 20;

fn kind(k: FilterKind) -> Kind {
    match k {
        FilterKind::PeakingEQ => Kind::Peaking,
        FilterKind::LowShelving => Kind::LowShelf,
        FilterKind::HighShelving => Kind::HighShelf,
        FilterKind::LowPass => Kind::LowPass,
        FilterKind::HighPass => Kind::HighPass,
        FilterKind::NotchFilter => Kind::Notch,
    }
}

/// EQ chain of one channel: enabled bands (when the EQ is on) plus the non-zero tone boosts.
pub fn chain(s: &Sound) -> Box<Chain> {
    let eq = s.eq.iter().filter(|b| s.eq_enabled && b.enabled);
    let mut bands: Vec<Band> = eq
        .map(|b| Band {
            kind: kind(b.kind),
            f0: b.freq_hz,
            gain_db: b.gain_db,
            q: b.q,
        })
        .collect();
    bands.extend(
        boosts(s.bass_db, s.voice_db, s.treble_db)
            .into_iter()
            .filter(|b| b.gain_db != 0.0),
    );
    Box::new(Chain::new(2, FS, &bands, s.gain_db))
}

/// Som espacial de uma faixa: o 7.1 virtual vale só no Jogo (único canal 7.1); o Super Stereo, em todas.
pub fn lane_spatial(id: ChannelId, cfg: &Config) -> Spatial {
    Spatial {
        surround: cfg.output.spatial.surround && id == ChannelId::Game,
        super_stereo: cfg.output.spatial.super_stereo,
    }
}

/// Registra a mudança de `output.spatial` com a causa (a configuração salva).
fn log_spatial(old: &Spatial, new: &Spatial) {
    let state = |on: bool| if on { "ligado" } else { "desligado" };
    if old.surround != new.surround {
        let msg = format!(
            "configuração salva: 7.1 virtual {} (output.spatial.surround)",
            state(new.surround)
        );
        log::warn(&msg);
    }
    if old.super_stereo != new.super_stereo {
        let msg = format!(
            "configuração salva: Super Stereo {} (output.spatial.super_stereo)",
            state(new.super_stereo)
        );
        log::warn(&msg);
    }
}

/// Linear gain of a channel: mute, the ChatMix balance (Game and Chat only) and the channel boost.
pub fn lane_gain(id: ChannelId, muted: bool, cfg: &Config) -> f32 {
    let (game, chat) = chatmix_gains(cfg.chatmix.balance);
    let mix = match id {
        ChannelId::Game => game,
        ChannelId::Chat => chat,
        _ => 1.0,
    };
    if muted {
        0.0
    } else {
        (mix * cfg.channels.get(id).boost) as f32
    }
}

/// One active virtual channel as seen by the control thread.
struct LaneInfo {
    id: ChannelId,
    volume: Volume,
    muted: bool,
    _keep: KeepAlive,
}

/// Opened devices of one graph, before the output thread takes them.
struct Graph {
    output: Output,
    output_id: String,
    output_name: String,
    lanes: Vec<LaneInfo>,
    /// Output volume to follow in software (exclusive mode on a device without hardware volume).
    master: Option<Volume>,
}

fn open_render(id: &str, cfg: &Config, period_hns: i64) -> Result<Render, String> {
    if cfg.output.exclusive {
        let opened = stream::exclusive_format(id)
            .map_err(|e| e.to_string())
            .and_then(|f| f.ok_or_else(|| "formato exclusivo recusado".to_string()))
            .and_then(|f| Render::open_exclusive(id, f, period_hns).map_err(|e| e.to_string()));
        match opened {
            Ok(r) => return Ok(r),
            Err(e) => log::warn(&format!(
                "saída exclusiva recusada ({e}); usando modo compartilhado"
            )),
        }
    }
    Render::open_shared(id, cfg.output.raw, period_hns * 2).map_err(|e| e.to_string())
}

fn open_lane(
    id: ChannelId,
    cfg: &Config,
    target: usize,
) -> Result<Option<(Lane, LaneInfo)>, String> {
    let ch = cfg.channels.get(id);
    let found = find_virtual(Flow::Render, id.vad_role()).map_err(|e| e.to_string())?;
    let Some(ep) = found.filter(|_| ch.enabled) else {
        return Ok(None);
    };
    let keep = KeepAlive::open(&ep.id).map_err(|e| format!("{}: {e}", id.label()))?;
    let cap = Capture::open_loopback_native(&ep.id, FS as u32, LOOPBACK_BUFFER_HNS)
        .map_err(|e| format!("{}: {e}", id.label()))?;
    let volume = Volume::open(&ep.id).map_err(|e| format!("{}: {e}", id.label()))?;
    let muted = volume.get().map(|v| v.1).unwrap_or(false);
    let src = Source::new(cap, id == ChannelId::Game);
    let fx = lane_spatial(id, cfg);
    let lane = Lane::new(src, chain(&ch.sound), lane_gain(id, muted, cfg), target, fx);
    Ok(Some((
        lane,
        LaneInfo {
            id,
            volume,
            muted,
            _keep: keep,
        },
    )))
}

impl Graph {
    fn build(cfg: &Config) -> Result<Graph, String> {
        let out = pick_physical(Flow::Render, &cfg.output.priority).map_err(|e| e.to_string())?;
        let out = out.ok_or("nenhuma saída de áudio física ativa")?;
        let period_hns = (cfg.output.latency_ms * 10_000.0) as i64;
        let render = open_render(&out.id, cfg, period_hns)?;
        if render.buffer_frames as usize > MAX_FRAMES || render.format.rate != FS as u32 {
            return Err(format!(
                "formato de saída não suportado: {:?}",
                render.format
            ));
        }
        let target = rt::fifo_target(480, render.buffer_frames as usize);
        let (mut lanes, mut infos) = (Vec::new(), Vec::new());
        for id in ChannelId::ALL {
            if let Some((lane, info)) = open_lane(id, cfg, target)? {
                lanes.push(lane);
                infos.push(info);
            }
        }
        let soft_master =
            render.mode == Mode::Exclusive && !volume::has_hardware_volume(&out.id).unwrap_or(true);
        let master_volume = soft_master.then(|| Volume::open(&out.id).ok()).flatten();
        let master = master_volume.as_ref().map(|v| {
            let mut r = Ramp::new(FS, 10.0);
            r.set(v.get().map(|v| master_gain(v.0, v.1)).unwrap_or(1.0));
            r
        });
        let output = Output {
            render,
            lanes,
            limiter: Limiter::new(FS, 2),
            master,
            quiet: 0,
        };
        Ok(Graph {
            output,
            output_id: out.id,
            output_name: out.name,
            lanes: infos,
            master: master_volume,
        })
    }
}

/// Software master gain for devices without hardware volume. The Windows scalar is already a perceptual
/// (audio-taper) position; squaring it is close to the Windows curve for the useful range.
pub fn master_gain(scalar: f32, muted: bool) -> f32 {
    if muted {
        0.0
    } else {
        scalar * scalar
    }
}

/// Why a graph ended.
enum Exit {
    Stop(i32),
    Rebuild,
}

/// Mic relay thread handle plus the flags it shares with the control thread.
struct MicRun<'s> {
    handle: ScopedJoinHandle<'s, ()>,
    shared: &'s MicShared,
}

struct Control<'w> {
    w: &'w StatusWriter,
    cfg: Config,
    mtime: Option<SystemTime>,
    pending: Option<SystemTime>,
    pointed: bool,
    tick: u32,
    mic_idle: u32,
    /// Mic ticks to wait before trying the mic relay again after it failed or could not open.
    mic_hold: u32,
    /// Told by Windows when a default device changes (`None`: not available, polled instead).
    watch: Option<DefaultWatcher>,
    /// Headset and microphone (friendly names) the virtual endpoint names were last set for in this graph.
    named: Option<(String, Option<String>)>,
}

fn mtime() -> Option<SystemTime> {
    std::fs::metadata(paths::config_file())
        .and_then(|m| m.modified())
        .ok()
}

/// The default-device watcher; without it (registration failed) the defaults are checked every 5 s.
fn watcher() -> Option<DefaultWatcher> {
    DefaultWatcher::start()
        .inspect_err(|e| {
            log::warn(&format!(
                "aviso de troca do padrão do Windows indisponível ({e}); verificando a cada 5 s"
            ));
        })
        .ok()
}

/// Same devices and channel set (a change here needs a rebuild; anything else is hot).
fn same_graph(a: &Config, b: &Config) -> bool {
    let enabled = |c: &Config| ChannelId::ALL.map(|id| c.channels.get(id).enabled);
    // `output.spatial` é aplicado a quente (`ToRt::Spatial`), o resto da saída exige reconstruir.
    let cold = |c: &Config| ressoa_config::Output {
        spatial: Spatial::default(),
        ..c.output.clone()
    };
    cold(a) == cold(b) && enabled(a) == enabled(b)
}

fn open_mic(cfg: &Config) -> Result<Option<Mic>, String> {
    let render = find_virtual(Flow::Render, ROLE_MIC).map_err(|e| e.to_string())?;
    let phys = pick_physical(Flow::Capture, &cfg.input.priority).map_err(|e| e.to_string())?;
    let (Some(render), Some(phys)) = (render, phys) else {
        return Ok(None);
    };
    let r = match stream::exclusive_format(&render.id)
        .ok()
        .flatten()
        .filter(|_| cfg.input.exclusive)
    {
        Some(f) => Render::open_exclusive(&render.id, f, 100_000),
        None => Render::open_shared(&render.id, false, 200_000),
    }
    .map_err(|e| e.to_string())?;
    let cap = Capture::open_input(&phys.id, r.format.rate, 1, MIC_BUFFER_HNS, true)
        .map_err(|e| e.to_string())?;
    let rate = f64::from(r.format.rate);
    let chain = voice::chain(&cfg.input.voice, rate);
    if let Some(c) = &chain {
        let preset = cfg.input.voice_preset.as_deref();
        log::warn(&voice::started_line(preset, c, rate));
    }
    Ok(Some(Mic::new(cap, r, chain)))
}

/// Someone records from "Sonar - Microphone" (capture id looked up once per graph).
fn recording_from_virtual_mic(capture_id: Option<&str>) -> bool {
    capture_id.is_some_and(|id| sessions::active_sessions(id).unwrap_or(0) > 0)
}

impl<'w> Control<'w> {
    fn new(w: &'w StatusWriter) -> Control<'w> {
        let mut c = Control {
            w,
            cfg: Config::default(),
            mtime: None,
            pending: None,
            pointed: false,
            tick: 0,
            mic_idle: 0,
            mic_hold: 0,
            watch: watcher(),
            named: None,
        };
        c.load();
        c
    }

    fn load(&mut self) {
        self.mtime = mtime();
        let loaded = store::load(&paths::config_file());
        if let Some(warning) = loaded.warning {
            log::warn(&warning);
            self.w.set_message(&warning);
        }
        self.cfg = loaded.config;
    }

    /// Debounced reload: a new mtime must be seen unchanged on two consecutive ticks.
    fn config_changed(&mut self) -> bool {
        let now = mtime();
        if now == self.mtime {
            self.pending = None;
            return false;
        }
        if self.pending != now {
            self.pending = now;
            return false;
        }
        self.pending = None;
        true
    }

    /// Hot-apply a config change; returns false when the graph must be rebuilt.
    fn reload(&mut self, lanes: &[LaneInfo], tx: &mut rtrb::Producer<ToRt>) -> bool {
        let old = self.cfg.clone();
        self.load();
        log_spatial(&old.output.spatial, &self.cfg.output.spatial);
        if !same_graph(&old, &self.cfg) {
            return false;
        }
        for (i, l) in lanes.iter().enumerate() {
            let (a, b) = (
                &old.channels.get(l.id).sound,
                &self.cfg.channels.get(l.id).sound,
            );
            if a != b {
                let _ = tx.push(ToRt::Chain(i, chain(b)));
            }
            let _ = tx.push(ToRt::Gain(i, lane_gain(l.id, l.muted, &self.cfg)));
            let (fa, fb) = (lane_spatial(l.id, &old), lane_spatial(l.id, &self.cfg));
            if fa != fb {
                let _ = tx.push(ToRt::Spatial(i, fb));
            }
        }
        true
    }

    fn poll_mutes(&self, lanes: &mut [LaneInfo], tx: &mut rtrb::Producer<ToRt>) {
        for (i, l) in lanes.iter_mut().enumerate() {
            let muted = l.volume.get().map(|v| v.1).unwrap_or(l.muted);
            if muted != l.muted {
                l.muted = muted;
                let _ = tx.push(ToRt::Gain(i, lane_gain(l.id, muted, &self.cfg)));
            }
        }
    }

    fn poll_master(&self, g: &GraphInfo, tx: &mut rtrb::Producer<ToRt>) {
        if let Some(Ok((v, m))) = g.master.as_ref().map(Volume::get) {
            let _ = tx.push(ToRt::Master(master_gain(v, m)));
        }
    }

    /// Exit code when Sonar or its stream redirection came back while running (checked every 10 s: the
    /// APO check walks every store in the registry and the Sonar check lists every process).
    fn coexistence(&self) -> Option<i32> {
        if self.tick.is_multiple_of(40) && checks::apo_redirecting() {
            return Some(6);
        }
        if self.tick % 40 == 20 && checks::sonar_running() {
            return Some(3);
        }
        None
    }

    /// The preferred output came back (or appeared): rebuild to move to it. Checked every 5 s.
    fn better_output(&self, g: &GraphInfo) -> bool {
        self.tick.is_multiple_of(20)
            && pick_physical(Flow::Render, &self.cfg.output.priority)
                .ok()
                .flatten()
                .is_some_and(|e| e.id != g.output_id)
    }

    /// Once the current graph has rendered and received audio: point the Windows defaults (every graph, so a
    /// channel switched on or off by a rebuild is followed) and mark the engine as running (every graph, so a
    /// rebuild leaves "reconfigurando").
    fn after_start(&mut self, sh: &Shared) {
        let running = self.w.status().state.load(Ordering::Acquire) == State::Running as u32;
        if running || !sh.started.load(Ordering::Acquire) {
            return;
        }
        let first = !self.pointed;
        match defaults::point_to_virtual(&self.cfg) {
            Ok(()) => self.pointed = true,
            Err(e) => log::warn(&format!("padrões do Windows: {e}")),
        }
        // The defaults just moved (or did not): check them against what this graph holds.
        if let Some(watch) = &self.watch {
            watch.raise();
        }
        if first {
            let _ = store::backup(&paths::config_file());
        }
        self.w.set_state(State::Running);
    }

    /// A default device changed, or the defaults were just pointed for a new graph. Without the notification the
    /// defaults are checked every 5 s.
    fn defaults_changed(&self) -> bool {
        self.watch
            .as_ref()
            .map_or_else(|| self.tick.is_multiple_of(20), DefaultWatcher::take)
    }

    /// Send a default that Windows pointed at a device the engine holds back to the virtual endpoint (CA1).
    /// Only once the defaults are pointed: the first pass saves the physical ones.
    fn guard_defaults(&self, g: &GraphInfo) {
        if !self.pointed || !self.defaults_changed() {
            return;
        }
        let held = g.output_exclusive.then_some(g.output_id.as_str());
        if let Err(e) = guard::enforce(&self.cfg, held) {
            log::warn(&format!("padrões do Windows: {e}"));
        }
    }

    /// Name the virtual endpoints after the headset and the microphone in use (CA2): on the first tick of each
    /// graph, then whenever either changes (checked every 5 s).
    fn sync_names(&mut self, g: &GraphInfo) {
        if !self.pointed || (self.named.is_some() && !self.tick.is_multiple_of(20)) {
            return;
        }
        let mic = self
            .cfg
            .input
            .enabled
            .then(|| pick_physical(Flow::Capture, &self.cfg.input.priority).ok())
            .flatten()
            .flatten()
            .map(|e| e.name);
        let first = self.named.is_none();
        let now = (g.output_name.clone(), mic);
        if self.named.as_ref() == Some(&now) {
            return;
        }
        match names::sync(&now.0, now.1.as_deref()) {
            Ok(0) => {}
            Ok(n) => log::warn(&format!(
                "{n} endpoints virtuais renomeados para o fone \"{}\" e o microfone \"{}\" ({})",
                names::short_name(&now.0),
                now.1.as_deref().map_or("", names::short_name),
                if first {
                    "início do grafo de áudio"
                } else {
                    "o fone ou o microfone ativo mudou"
                }
            )),
            Err(e) => log::warn(&format!("nomes dos endpoints virtuais: {e}")),
        }
        self.named = Some(now);
    }
}

/// What the control loop keeps about the running graph.
struct GraphInfo {
    output_id: String,
    /// Friendly name of the output, the base of the virtual endpoint names.
    output_name: String,
    /// The output is open in exclusive mode: Windows must not keep it as a default device.
    output_exclusive: bool,
    master: Option<Volume>,
    /// "Sonar - Microphone" capture endpoint, whose sessions gate the mic relay.
    mic_capture: Option<String>,
}

/// Graph-scoped state threaded through one control loop.
struct Run<'s> {
    tx: rtrb::Producer<ToRt>,
    retired: rtrb::Consumer<Box<Chain>>,
    lanes: Vec<LaneInfo>,
    info: GraphInfo,
    mic: Option<MicRun<'s>>,
    mic_shared: &'s MicShared,
}

impl<'w> Control<'w> {
    /// Stop a failed mic relay, log why and hold off retries for 5 s.
    fn reap_failed_mic(&mut self, run: &mut Run<'_>) {
        let code = run
            .mic
            .as_ref()
            .map_or(0, |m| m.shared.failed.load(Ordering::Acquire));
        if code != 0 {
            stop_mic(run.mic.take());
            self.w
                .set_flag(flags::MIC_ACTIVE | flags::MIC_EXCLUSIVE, false);
            log::warn(&format!(
                "mic de passagem parou (0x{:08X}); nova tentativa em 5 s",
                code as u32
            ));
            self.mic_hold = 5;
        }
    }

    fn mic_tick<'s, 'e>(&mut self, scope: &'s Scope<'s, 'e>, run: &mut Run<'s>)
    where
        'w: 'e,
    {
        self.reap_failed_mic(run);
        if self.mic_hold > 0 {
            self.mic_hold -= 1;
            return;
        }
        let wanted =
            self.cfg.input.enabled && recording_from_virtual_mic(run.info.mic_capture.as_deref());
        self.mic_idle = if wanted { 0 } else { self.mic_idle + 1 };
        if run.mic.is_some() && self.mic_idle >= MIC_IDLE_TICKS / 4 {
            stop_mic(run.mic.take());
            self.w
                .set_flag(flags::MIC_ACTIVE | flags::MIC_EXCLUSIVE, false);
        }
        if wanted && run.mic.is_none() {
            run.mic = self.start_mic(scope, run.mic_shared);
            self.mic_hold = if run.mic.is_none() { 5 } else { 0 };
        }
    }

    fn start_mic<'s, 'e>(&self, scope: &'s Scope<'s, 'e>, sh: &'s MicShared) -> Option<MicRun<'s>>
    where
        'w: 'e,
    {
        let mic = match open_mic(&self.cfg) {
            Ok(m) => m?,
            Err(e) => {
                log::warn(&format!("mic: {e}"));
                return None;
            }
        };
        sh.stop.store(false, Ordering::Release);
        sh.failed.store(0, Ordering::Release);
        sh.set_gain(self.cfg.input.boost as f32);
        self.w.set_flag(flags::MIC_ACTIVE, true);
        self.w
            .set_flag(flags::MIC_EXCLUSIVE, mic.render.mode == Mode::Exclusive);
        let st = self.w.status();
        let handle = scope.spawn(move || rt::run_mic(mic, st, sh));
        Some(MicRun { handle, shared: sh })
    }

    /// Apply a changed config file: false when the graph must be rebuilt. A change in `[input]` other than
    /// the boost restarts the mic relay (the next mic tick reopens it); the boost is applied live.
    fn apply_config(&mut self, run: &mut Run<'_>) -> bool {
        let (input, routing) = (self.cfg.input.clone(), defaults::routing(&self.cfg));
        if !self.reload(&run.lanes, &mut run.tx) {
            return false;
        }
        if self.pointed && defaults::routing(&self.cfg) != routing {
            if let Err(e) = defaults::point_to_virtual(&self.cfg) {
                log::warn(&format!("padrões do Windows: {e}"));
            }
        }
        run.mic_shared.set_gain(self.cfg.input.boost as f32);
        let same_device = Input {
            boost: input.boost,
            ..self.cfg.input.clone()
        } == input;
        if !same_device {
            stop_mic(run.mic.take());
            self.w
                .set_flag(flags::MIC_ACTIVE | flags::MIC_EXCLUSIVE, false);
        }
        true
    }

    /// One control tick. `Some` ends the graph.
    fn step<'s, 'e>(
        &mut self,
        scope: &'s Scope<'s, 'e>,
        run: &mut Run<'s>,
        sh: &Shared,
    ) -> Option<Exit>
    where
        'w: 'e,
    {
        if self.w.wait_stop(TICK_MS) {
            return Some(Exit::Stop(0));
        }
        self.tick = self.tick.wrapping_add(1);
        while run.retired.pop().is_ok() {}
        if sh.failed.load(Ordering::Acquire) != 0 {
            log::warn(&format!(
                "saída falhou (0x{:08X}); remontando",
                sh.failed.load(Ordering::Acquire) as u32
            ));
            return Some(Exit::Rebuild);
        }
        if let Some(code) = self.coexistence() {
            return Some(Exit::Stop(code));
        }
        self.after_start(sh);
        if self.config_changed() && !self.apply_config(run) {
            return Some(Exit::Rebuild);
        }
        if self.better_output(&run.info) {
            return Some(Exit::Rebuild);
        }
        self.guard_defaults(&run.info);
        self.sync_names(&run.info);
        self.poll_mutes(&mut run.lanes, &mut run.tx);
        self.poll_master(&run.info, &mut run.tx);
        if self.tick.is_multiple_of(4) {
            self.mic_tick(scope, run);
        }
        None
    }

    fn run_graph(&mut self, g: Graph) -> Exit {
        let Graph {
            output,
            output_id,
            output_name,
            lanes,
            master,
        } = g;
        let output_exclusive = output.render.mode == Mode::Exclusive;
        self.w.set_flag(flags::OUTPUT_EXCLUSIVE, output_exclusive);
        let (tx, mut rx) = RingBuffer::<ToRt>::new(64);
        let (mut rtx, retired) = RingBuffer::<Box<Chain>>::new(64);
        let shared = Shared::default();
        let mic_shared = MicShared::default();
        let st = self.w.status();
        std::thread::scope(|scope| {
            let sh = &shared;
            let out = scope.spawn(move || rt::run_output(output, st, sh, &mut rx, &mut rtx));
            let mic_capture = find_virtual(Flow::Capture, ROLE_MIC)
                .ok()
                .flatten()
                .map(|e| e.id);
            let info = GraphInfo {
                output_id,
                output_name,
                output_exclusive,
                master,
                mic_capture,
            };
            let mut run = Run {
                tx,
                retired,
                lanes,
                info,
                mic: None,
                mic_shared: &mic_shared,
            };
            let exit = loop {
                if let Some(e) = self.step(scope, &mut run, sh) {
                    break e;
                }
            };
            shared.stop.store(true, Ordering::Release);
            stop_mic(run.mic.take());
            self.w
                .set_flag(flags::MIC_ACTIVE | flags::MIC_EXCLUSIVE, false);
            let _ = out.join();
            exit
        })
    }
}

fn stop_mic(m: Option<MicRun<'_>>) {
    if let Some(m) = m {
        m.shared.stop.store(true, Ordering::Release);
        let _ = m.handle.join();
    }
}

/// Sonar hides its virtual endpoints when it exits cleanly. Show the ones `cfg` uses and hide Media and Aux
/// while their channels are off, like Sonar (called at start and before every graph build, so toggling a
/// channel in the UI takes effect without a restart).
fn sync_virtual_endpoints(cfg: &Config) {
    let (on, off): (Vec<ChannelId>, Vec<ChannelId>) = ChannelId::ALL
        .into_iter()
        .partition(|id| cfg.channels.get(*id).enabled);
    let mut show: Vec<u32> = on.iter().map(|id| id.vad_role()).collect();
    show.extend([
        ChannelId::Chat.vad_role(),
        ChannelId::Game.vad_role(),
        ROLE_MIC,
    ]);
    // Game and Chat stay visible even when off: apps keep them as their device.
    let hide: Vec<u32> = off
        .iter()
        .filter(|id| matches!(id, ChannelId::Media | ChannelId::Aux))
        .map(|id| id.vad_role())
        .collect();
    for (roles, visible) in [(show, true), (hide, false)] {
        match ressoa_win::policy::set_virtual_visible(&roles, visible) {
            Ok(0) => {}
            Ok(n) => log::warn(&format!(
                "{n} endpoints virtuais {}",
                if visible { "ativados" } else { "ocultados" }
            )),
            Err(e) => log::warn(&format!("visibilidade dos endpoints virtuais: {e}")),
        }
    }
}

/// Exit code when the engine must not start.
fn preflight() -> Option<i32> {
    if ressoa_win::security::is_elevated().unwrap_or(false) {
        return Some(4);
    }
    if checks::sonar_running() {
        return Some(3);
    }
    sync_virtual_endpoints(&store::load(&paths::config_file()).config);
    if !matches!(
        find_virtual(Flow::Render, ChannelId::Game.vad_role()),
        Ok(Some(_))
    ) {
        return Some(5);
    }
    checks::apo_redirecting().then_some(6)
}

fn control(w: &StatusWriter) -> i32 {
    let mut c = Control::new(w);
    let mut backoff = 0usize;
    loop {
        w.set_state(State::Starting);
        c.named = None;
        sync_virtual_endpoints(&c.cfg);
        match Graph::build(&c.cfg) {
            Ok(g) => {
                w.set_output_name(&g.output_name);
                w.set_message("");
                let ran = Instant::now();
                match c.run_graph(g) {
                    Exit::Stop(code) => return finish(&c, code),
                    Exit::Rebuild => w.set_state(State::Reconfiguring),
                }
                // A graph that fails right after it opens must not rebuild in a tight loop.
                if ran.elapsed() >= Duration::from_secs(10) {
                    backoff = 0;
                }
            }
            Err(e) => {
                log::warn(&e);
                w.set_state(State::Degraded);
                w.set_message(&e);
            }
        }
        let wait = [100u32, 1000, 2000, 5000][backoff.min(3)];
        backoff += 1;
        if w.wait_stop(wait) {
            return finish(&c, 0);
        }
        c.load();
    }
}

fn finish(c: &Control, code: i32) -> i32 {
    c.w.set_state(State::Stopping);
    if c.pointed || defaults::marker_present() {
        if let Err(e) = defaults::restore() {
            log::warn(&format!("restaurar padrões: {e}"));
        }
    }
    code
}

/// `ressoa engine`: exit codes 0 ok, 3 Sonar running, 4 elevated, 5 driver missing, 6 APO redirecting,
/// 7 already running, 1 failure.
pub fn run() -> i32 {
    if ressoa_win::com::init_mta().is_err() {
        return 1;
    }
    if let Some(code) = preflight() {
        return code;
    }
    match StatusWriter::create() {
        Ok(Created::Ok(w)) => control(&w),
        Ok(Created::AlreadyRunning) => 7,
        Err(e) => {
            log::warn(&format!("status: {e}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chatmix_boost_and_mute_shape_lane_gains() {
        let mut c = Config::default();
        assert_eq!(lane_gain(ChannelId::Game, false, &c), 1.0);
        assert_eq!(lane_gain(ChannelId::Chat, true, &c), 0.0);
        c.channels.media.boost = 4.0;
        assert_eq!(lane_gain(ChannelId::Media, false, &c), 4.0);
        assert_eq!(lane_gain(ChannelId::Media, true, &c), 0.0);
        c.chatmix.balance = 1.0;
        c.channels.game.boost = 4.0;
        assert!(lane_gain(ChannelId::Game, false, &c) < 0.04);
        assert_eq!(lane_gain(ChannelId::Media, false, &c), 4.0);
    }

    #[test]
    fn output_or_channel_set_change_needs_rebuild_but_eq_does_not() {
        let a = Config::default();
        let mut b = a.clone();
        b.channels.game.sound.bass_db = 3.0;
        b.chatmix.balance = 0.5;
        assert!(same_graph(&a, &b));
        b.output.exclusive = !a.output.exclusive;
        assert!(!same_graph(&a, &b));
        let mut c = a.clone();
        c.channels.media.enabled = !a.channels.media.enabled;
        assert!(!same_graph(&a, &c));
    }

    #[test]
    fn spatial_is_applied_hot_and_the_surround_only_reaches_the_game_lane() {
        let a = Config::default();
        assert_eq!(lane_spatial(ChannelId::Game, &a), Spatial::default());
        let mut b = a.clone();
        b.output.spatial.surround = true;
        b.output.spatial.super_stereo = true;
        assert!(
            same_graph(&a, &b),
            "ligar o som espacial não reconstrói o grafo"
        );
        let game = lane_spatial(ChannelId::Game, &b);
        assert!(game.surround && game.super_stereo);
        for id in [ChannelId::Chat, ChannelId::Media, ChannelId::Aux] {
            let fx = lane_spatial(id, &b);
            assert!(!fx.surround && fx.super_stereo, "{id:?}");
        }
        b.output.latency_ms += 1.0;
        assert!(
            !same_graph(&a, &b),
            "mas o resto da saída continua exigindo"
        );
    }
}
