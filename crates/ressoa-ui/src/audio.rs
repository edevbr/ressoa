//! Acesso ao áudio do Windows fora da thread da interface: volume e mudo dos endpoints, medidores de pico e lista de dispositivos.
//! A thread própria entra no apartamento COM, junta comandos de volume e só consulta o que a tela visível precisa.

use egui::Context;
use ressoa_config::ChannelId;
use ressoa_win::devices::{self, Endpoint, Flow, ROLE_MIC};
use ressoa_win::volume::{self, Meter};
use ressoa_win::{app_route, sessions};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const METER_PERIOD: Duration = Duration::from_millis(33);
const VOLUME_PERIOD: Duration = Duration::from_millis(250);
const SCAN_PERIOD: Duration = Duration::from_secs(3);
const APPS_PERIOD: Duration = Duration::from_secs(2);
/// Depois de gravar um volume, ignora a leitura de volta por este tempo (evita o slider pular durante o arraste).
const WRITE_GRACE: Duration = Duration::from_millis(600);

/// Colunas do mixer que têm volume no Windows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Game,
    Chat,
    Media,
    Aux,
    Mic,
    Master,
}

pub const SLOTS: usize = 6;

impl Slot {
    pub const ALL: [Slot; SLOTS] = [
        Slot::Game,
        Slot::Chat,
        Slot::Media,
        Slot::Aux,
        Slot::Mic,
        Slot::Master,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Canal de reprodução da coluna, se for um.
    pub fn channel(self) -> Option<ChannelId> {
        match self {
            Slot::Game => Some(ChannelId::Game),
            Slot::Chat => Some(ChannelId::Chat),
            Slot::Media => Some(ChannelId::Media),
            Slot::Aux => Some(ChannelId::Aux),
            Slot::Mic | Slot::Master => None,
        }
    }

    /// Coluna de um canal de reprodução.
    pub fn of(channel: ChannelId) -> Slot {
        Slot::ALL[channel as usize]
    }

    /// Nome da coluna como aparece no Mixer.
    pub fn label(self) -> &'static str {
        match self {
            Slot::Mic => "Microfone",
            Slot::Master => "Fone",
            other => other.channel().map_or("", ChannelId::label),
        }
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct SlotState {
    /// Endpoint encontrado e utilizável.
    pub available: bool,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    /// Apps tocando no canal (no microfone: gravando dele); vazio no fone.
    pub apps: Vec<String>,
}

/// Dispositivos físicos ativos.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Devices {
    pub outputs: Vec<Endpoint>,
    pub inputs: Vec<Endpoint>,
}

/// Um processo com sessão num dos canais de reprodução, tocando ou pausado. Logo depois de trocar de canal o mesmo
/// processo tem uma sessão parada no canal antigo e outra tocando no novo.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Program {
    pub name: String,
    pub pid: u32,
    pub channel: ChannelId,
    pub active: bool,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct AudioState {
    pub slots: [SlotState; SLOTS],
    pub devices: Devices,
    /// Primeira leitura concluída.
    pub ready: bool,
    /// Programas com sessão nos quatro canais de reprodução, tocando ou pausados.
    pub programs: Vec<Program>,
}

impl AudioState {
    /// Processos abertos do programa `name`, sem repetir.
    pub fn pids_of(&self, name: &str) -> Vec<u32> {
        let mut pids: Vec<u32> = self
            .programs
            .iter()
            .filter(|p| p.name == name)
            .map(|p| p.pid)
            .collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }
}

/// O que cada tela precisa que a thread acompanhe.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Watch {
    pub mixer: bool,
    pub devices: bool,
}

enum Cmd {
    Volume(Slot, f32),
    Mute(Slot, bool),
    Priority {
        output: Vec<String>,
        input: Vec<String>,
    },
    Watch(Watch),
    Apps(BTreeMap<String, ChannelId>),
    Route {
        program: String,
        pids: Vec<u32>,
        to: Option<ChannelId>,
    },
    Quit,
}

struct Shared {
    state: Mutex<AudioState>,
    version: AtomicU64,
    peaks: [AtomicU32; SLOTS],
    /// Avisos da thread de áudio para a interface (a escolha de canal que o Windows recusou).
    errors: Mutex<Vec<String>>,
}

/// Lado da interface: estado local otimista, envio de comandos e leitura dos picos.
pub struct Audio {
    tx: Sender<Cmd>,
    shared: Arc<Shared>,
    seen: u64,
    watch: Watch,
    pub state: AudioState,
}

impl Audio {
    pub fn spawn(ctx: Context) -> Audio {
        let shared = Arc::new(Shared {
            state: Mutex::new(AudioState::default()),
            version: AtomicU64::new(0),
            peaks: Default::default(),
            errors: Mutex::default(),
        });
        let (tx, rx) = channel();
        let worker_shared = shared.clone();
        // O `Worker` guarda interfaces COM (não são `Send`): ele nasce dentro da própria thread.
        thread::Builder::new()
            .name("ressoa-audio".into())
            .spawn(move || Worker::new(worker_shared, ctx).run(&rx))
            .ok();
        Audio {
            tx,
            shared,
            seen: 0,
            watch: Watch::default(),
            state: AudioState::default(),
        }
    }

    /// Adota o estado novo da thread de áudio, se houver. `dragging` protege o volume que o usuário está mexendo.
    pub fn sync(&mut self, dragging: Option<Slot>) {
        let version = self.shared.version.load(Ordering::Acquire);
        if version == self.seen {
            return;
        }
        self.seen = version;
        let Ok(fresh) = self.shared.state.lock().map(|s| s.clone()) else {
            return;
        };
        let keep = dragging.map(|s| (s, self.state.slots[s.index()].clone()));
        self.state = fresh;
        if let Some((slot, local)) = keep {
            let s = &mut self.state.slots[slot.index()];
            s.volume = local.volume;
            s.muted = local.muted;
        }
    }

    /// Avisos da thread de áudio desde a última chamada.
    pub fn take_errors(&self) -> Vec<String> {
        self.shared
            .errors
            .lock()
            .map(|mut errors| std::mem::take(&mut *errors))
            .unwrap_or_default()
    }

    /// Canal escolhido de cada programa: a thread reaplica a escolha em quem toca em outro canal.
    pub fn set_apps(&self, apps: &BTreeMap<String, ChannelId>) {
        let _ = self.tx.send(Cmd::Apps(apps.clone()));
    }

    /// Aponta os processos do programa para o canal; `None` devolve ao padrão do Windows. Um erro volta por
    /// `take_errors`.
    pub fn route(&self, program: &str, pids: Vec<u32>, to: Option<ChannelId>) {
        let _ = self.tx.send(Cmd::Route {
            program: program.to_owned(),
            pids,
            to,
        });
    }

    /// Pico mais recente (0..1) do endpoint da coluna.
    pub fn peak(&self, slot: Slot) -> f32 {
        f32::from_bits(self.shared.peaks[slot.index()].load(Ordering::Relaxed))
    }

    pub fn set_volume(&mut self, slot: Slot, value: f32) {
        self.state.slots[slot.index()].volume = value;
        let _ = self.tx.send(Cmd::Volume(slot, value));
    }

    pub fn set_mute(&mut self, slot: Slot, muted: bool) {
        self.state.slots[slot.index()].muted = muted;
        let _ = self.tx.send(Cmd::Mute(slot, muted));
    }

    pub fn set_priority(&self, output: &[String], input: &[String]) {
        let _ = self.tx.send(Cmd::Priority {
            output: output.to_vec(),
            input: input.to_vec(),
        });
    }

    pub fn set_watch(&mut self, watch: Watch) {
        if watch != self.watch {
            self.watch = watch;
            let _ = self.tx.send(Cmd::Watch(watch));
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

struct Worker {
    shared: Arc<Shared>,
    ctx: Context,
    watch: Watch,
    output_priority: Vec<String>,
    input_priority: Vec<String>,
    state: AudioState,
    ids: [Option<String>; SLOTS],
    meters: [Option<Meter>; SLOTS],
    grace: [Option<Instant>; SLOTS],
    peaks: [f32; SLOTS],
    last_apps: Instant,
    /// Canal escolhido de cada programa (`[apps]` da configuração).
    wanted: BTreeMap<String, ChannelId>,
    /// Processos que já receberam uma tentativa de canal; a reconciliação não insiste neles.
    tried: HashSet<u32>,
}

/// Primeiro dispositivo físico da lista de prioridade que esteja ativo; senão o primeiro físico.
pub fn pick<'a>(physical: &'a [Endpoint], priority: &[String]) -> Option<&'a Endpoint> {
    priority
        .iter()
        .find_map(|id| physical.iter().find(|e| &e.id == id))
        .or_else(|| physical.first())
}

impl Worker {
    fn new(shared: Arc<Shared>, ctx: Context) -> Worker {
        Worker {
            shared,
            ctx,
            watch: Watch::default(),
            output_priority: Vec::new(),
            input_priority: Vec::new(),
            state: AudioState::default(),
            ids: Default::default(),
            meters: Default::default(),
            grace: Default::default(),
            peaks: [0.0; SLOTS],
            // Já vencido: a primeira volta com o mixer visível lê os apps.
            last_apps: Instant::now()
                .checked_sub(APPS_PERIOD)
                .unwrap_or_else(Instant::now),
            wanted: BTreeMap::new(),
            tried: HashSet::new(),
        }
    }

    fn run(mut self, rx: &Receiver<Cmd>) {
        let _ = ressoa_win::com::init_mta();
        self.rescan();
        let mut last_volume = Instant::now();
        let mut last_scan = Instant::now();
        while let Some(batch) = self.next_batch(rx) {
            if !self.handle(batch) {
                return;
            }
            self.tick(&mut last_volume, &mut last_scan);
        }
    }

    fn wait_time(&self) -> Option<Duration> {
        if self.watch.mixer {
            Some(METER_PERIOD)
        } else if self.watch.devices {
            Some(Duration::from_millis(500))
        } else {
            None
        }
    }

    /// Espera o primeiro comando (ou o próximo ciclo de leitura) e junta os que já chegaram.
    /// `None` quando a interface fechou o canal.
    fn next_batch(&self, rx: &Receiver<Cmd>) -> Option<Vec<Cmd>> {
        let first = match self.wait_time() {
            Some(timeout) => match rx.recv_timeout(timeout) {
                Ok(cmd) => Some(cmd),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return None,
            },
            None => Some(rx.recv().ok()?),
        };
        let mut batch: Vec<Cmd> = first.into_iter().collect();
        batch.extend(rx.try_iter());
        Some(batch)
    }

    /// Aplica os comandos juntos: só o último volume de cada coluna é gravado. Retorna `false` para encerrar.
    fn handle(&mut self, batch: Vec<Cmd>) -> bool {
        let mut volumes: [Option<f32>; SLOTS] = [None; SLOTS];
        let mut rescan = false;
        for cmd in batch {
            match cmd {
                Cmd::Volume(slot, v) => volumes[slot.index()] = Some(v),
                Cmd::Quit => return false,
                other => rescan |= self.apply(other),
            }
        }
        for (slot, value) in Slot::ALL.into_iter().zip(volumes) {
            if let Some(v) = value {
                self.write_volume(slot, v);
            }
        }
        if rescan {
            self.rescan();
        }
        true
    }

    /// Aplica um comando que não é volume. Retorna `true` se os dispositivos precisam ser procurados de novo.
    fn apply(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Mute(slot, muted) => {
                self.write_mute(slot, muted);
                false
            }
            Cmd::Priority { output, input } => {
                let changed = output != self.output_priority || input != self.input_priority;
                self.output_priority = output;
                self.input_priority = input;
                changed
            }
            Cmd::Watch(watch) => {
                let changed = watch != self.watch;
                self.watch = watch;
                changed
            }
            Cmd::Apps(wanted) => {
                self.wanted = wanted;
                false
            }
            Cmd::Route { program, pids, to } => {
                self.route(&program, &pids, to);
                false
            }
            Cmd::Volume(..) | Cmd::Quit => false,
        }
    }

    fn write_volume(&mut self, slot: Slot, value: f32) {
        let i = slot.index();
        self.grace[i] = Some(Instant::now() + WRITE_GRACE);
        if let Some(id) = &self.ids[i] {
            let _ = volume::set(id, value);
            self.state.slots[i].volume = value;
        }
    }

    fn write_mute(&mut self, slot: Slot, muted: bool) {
        let i = slot.index();
        self.grace[i] = Some(Instant::now() + WRITE_GRACE);
        if let Some(id) = &self.ids[i] {
            let _ = volume::set_mute(id, muted);
            self.state.slots[i].muted = muted;
        }
    }

    fn tick(&mut self, last_volume: &mut Instant, last_scan: &mut Instant) {
        let now = Instant::now();
        if self.watch.mixer {
            self.read_peaks();
        }
        if !(self.watch.mixer || self.watch.devices) {
            return;
        }
        if now.duration_since(*last_scan) >= SCAN_PERIOD {
            *last_scan = now;
            self.rescan();
            return;
        }
        if now.duration_since(*last_volume) >= VOLUME_PERIOD {
            *last_volume = now;
            if self.read_volumes(now) {
                self.publish();
            }
        }
        if self.watch.mixer && now.duration_since(self.last_apps) >= APPS_PERIOD {
            self.last_apps = now;
            if self.read_apps() {
                self.publish();
            }
        }
    }

    fn read_peaks(&mut self) {
        let mut active = false;
        for slot in Slot::ALL {
            let i = slot.index();
            let peak = self.meters[i].as_ref().map_or(0.0, Meter::peak);
            active |= peak > 0.0005 || self.peaks[i] > 0.0005;
            self.peaks[i] = peak;
            self.shared.peaks[i].store(peak.to_bits(), Ordering::Relaxed);
        }
        if active {
            self.ctx.request_repaint();
        }
    }

    fn read_volumes(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for slot in Slot::ALL {
            let i = slot.index();
            if self.grace[i].is_some_and(|until| until > now) {
                continue;
            }
            let Some(id) = &self.ids[i] else { continue };
            let Ok((v, muted)) = volume::get(id) else {
                continue;
            };
            let s = &mut self.state.slots[i];
            if (s.volume - v).abs() > 0.0005 || s.muted != muted {
                s.volume = v;
                s.muted = muted;
                changed = true;
            }
        }
        changed
    }

    /// Lê os apps de cada canal e do microfone (o fone fica vazio) e a lista de programas dos canais de reprodução;
    /// depois reaplica a escolha de quem toca fora dela. Retorna `true` se alguma lista mudou.
    fn read_apps(&mut self) -> bool {
        let mut changed = false;
        let mut programs = Vec::new();
        for slot in Slot::ALL.into_iter().filter(|&s| s != Slot::Master) {
            let i = slot.index();
            let Some(id) = &self.ids[i] else { continue };
            let channel = slot.channel();
            let Ok(found) = sessions::apps(id, channel.is_some()) else {
                // Leitura falhou: fica o que já se sabia deste canal.
                programs.extend(self.channel_programs(channel));
                continue;
            };
            let apps = sessions::active_names(&found);
            if self.state.slots[i].apps != apps {
                self.state.slots[i].apps = apps;
                changed = true;
            }
            if let Some(channel) = channel {
                programs.extend(found.into_iter().map(|s| Program {
                    name: s.name,
                    pid: s.pid,
                    channel,
                    active: s.active,
                }));
            }
        }
        if self.state.programs != programs {
            self.state.programs = programs;
            changed = true;
        }
        self.reconcile();
        changed
    }

    fn channel_programs(&self, channel: Option<ChannelId>) -> Vec<Program> {
        let same = |p: &&Program| Some(p.channel) == channel;
        self.state.programs.iter().filter(same).cloned().collect()
    }

    /// Aponta de novo para o canal escolhido os programas que tocam em outro. No máximo uma tentativa por processo
    /// (enquanto ele existe), para não insistir se o Windows recusar.
    fn reconcile(&mut self) {
        let programs = &self.state.programs;
        self.tried
            .retain(|pid| programs.iter().any(|p| p.pid == *pid));
        let todo: Vec<(String, u32, ChannelId)> = misplaced(programs, &self.wanted)
            .into_iter()
            // `insert` só é verdadeiro na primeira vez: um processo com sessões ativas em vários canais conta uma vez.
            .filter(|(_, pid, _)| self.tried.insert(*pid))
            .map(|(name, pid, channel)| (name.to_owned(), pid, channel))
            .collect();
        for (name, pid, channel) in todo {
            self.route(&name, &[pid], Some(channel));
        }
    }

    /// Aponta os processos de `program` para o canal (com `None`, de volta ao padrão do Windows). Um erro vira aviso
    /// para a interface.
    fn route(&mut self, program: &str, pids: &[u32], to: Option<ChannelId>) {
        self.tried.extend(pids);
        if let Err(why) = self.set_outputs(pids, to) {
            let what = match to {
                Some(channel) => format!("mover {program} para {}", channel.label()),
                None => format!("devolver {program} ao padrão do Windows"),
            };
            self.report(format!("Não consegui {what}: {why}"));
        }
    }

    /// Só é erro se o Windows recusou todos os processos (um que acabou de fechar não conta).
    fn set_outputs(&self, pids: &[u32], to: Option<ChannelId>) -> Result<(), String> {
        let id = match to {
            Some(channel) => self.ids[Slot::of(channel).index()]
                .as_deref()
                .ok_or_else(|| format!("o canal {} não está disponível", channel.label()))?,
            None => "",
        };
        let results: Vec<_> = pids
            .iter()
            .map(|&pid| app_route::set_output(pid, id))
            .collect();
        match results.iter().find_map(|r| r.as_ref().err()) {
            Some(first) if results.iter().all(Result::is_err) => Err(first.to_string()),
            _ => Ok(()),
        }
    }

    fn report(&self, message: String) {
        if let Ok(mut errors) = self.shared.errors.lock() {
            if !errors.contains(&message) {
                errors.push(message);
            }
        }
        self.ctx.request_repaint();
    }

    /// Procura de novo os endpoints (canais virtuais, saída e entrada físicas) e reabre os medidores que mudaram.
    fn rescan(&mut self) {
        let render = devices::list(Flow::Render).unwrap_or_default();
        let capture = devices::list(Flow::Capture).unwrap_or_default();
        let physical_out: Vec<Endpoint> =
            render.iter().filter(|e| !e.is_virtual()).cloned().collect();
        let physical_in: Vec<Endpoint> = capture
            .iter()
            .filter(|e| !e.is_virtual())
            .cloned()
            .collect();
        for slot in Slot::ALL {
            let found = match slot {
                Slot::Master => pick(&physical_out, &self.output_priority),
                Slot::Mic => capture.iter().find(|e| e.vad_role == Some(ROLE_MIC)),
                other => render.iter().find(|e| e.vad_role == Some(role_of(other))),
            };
            self.bind(slot, found.cloned());
        }
        self.state.devices = Devices {
            outputs: physical_out,
            inputs: physical_in,
        };
        self.state.ready = true;
        self.publish();
    }

    fn bind(&mut self, slot: Slot, found: Option<Endpoint>) {
        let i = slot.index();
        let id = found.as_ref().map(|e| e.id.clone());
        if id != self.ids[i] {
            self.meters[i] = id.as_deref().and_then(|id| Meter::open(id).ok());
            self.ids[i] = id;
        }
        let state = &mut self.state.slots[i];
        match (&self.ids[i], found) {
            (Some(id), Some(ep)) => {
                let (v, muted) = volume::get(id).unwrap_or((state.volume, state.muted));
                *state = SlotState {
                    available: true,
                    name: ep.name,
                    volume: v,
                    muted,
                    apps: std::mem::take(&mut state.apps),
                };
            }
            _ => *state = SlotState::default(),
        }
    }

    fn publish(&mut self) {
        if let Ok(mut shared) = self.shared.state.lock() {
            if *shared != self.state {
                *shared = self.state.clone();
                self.shared.version.fetch_add(1, Ordering::Release);
                self.ctx.request_repaint();
            }
        }
    }
}

/// Processos ativos de programas escolhidos que tocam em outro canal que o escolhido: (programa, pid, canal escolhido).
fn misplaced<'a>(
    programs: &'a [Program],
    wanted: &BTreeMap<String, ChannelId>,
) -> Vec<(&'a str, u32, ChannelId)> {
    programs
        .iter()
        .filter(|p| p.active)
        .filter_map(|p| {
            let want = *wanted.get(&p.name)?;
            (want != p.channel).then_some((p.name.as_str(), p.pid, want))
        })
        .collect()
}

fn role_of(slot: Slot) -> u32 {
    match slot {
        Slot::Game => ChannelId::Game.vad_role(),
        Slot::Chat => ChannelId::Chat.vad_role(),
        Slot::Media => ChannelId::Media.vad_role(),
        Slot::Aux => ChannelId::Aux.vad_role(),
        Slot::Mic => ROLE_MIC,
        Slot::Master => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(id: &str) -> Endpoint {
        Endpoint {
            id: id.into(),
            name: id.into(),
            flow: Flow::Render,
            vad_role: None,
        }
    }

    #[test]
    fn pick_prefers_priority_then_first() {
        let list = [ep("a"), ep("b"), ep("c")];
        assert_eq!(
            pick(&list, &["c".into(), "a".into()]).map(|e| e.id.as_str()),
            Some("c")
        );
        assert_eq!(
            pick(&list, &["x".into(), "b".into()]).map(|e| e.id.as_str()),
            Some("b")
        );
        assert_eq!(pick(&list, &["x".into()]).map(|e| e.id.as_str()), Some("a"));
        assert!(pick(&[], &["x".into()]).is_none());
    }

    #[test]
    fn slots_map_to_channels() {
        assert_eq!(Slot::Media.channel(), Some(ChannelId::Media));
        assert_eq!(Slot::Mic.channel(), None);
        assert_eq!(Slot::Mic.label(), "Microfone");
        assert_eq!(Slot::Aux.label(), "Aux");
        assert_eq!(role_of(Slot::Game), 2);
        assert_eq!(role_of(Slot::Mic), ROLE_MIC);
        assert_eq!(Slot::ALL[Slot::Master.index()], Slot::Master);
    }

    fn program(name: &str, pid: u32, channel: ChannelId, active: bool) -> Program {
        Program {
            name: name.into(),
            pid,
            channel,
            active,
        }
    }

    #[test]
    fn only_active_processes_on_another_channel_are_misplaced() {
        let wanted = BTreeMap::from([
            ("chrome".to_owned(), ChannelId::Media),
            ("Discord".to_owned(), ChannelId::Chat),
        ]);
        let programs = [
            program("chrome", 10, ChannelId::Game, true),
            program("chrome", 11, ChannelId::Media, true),
            program("chrome", 12, ChannelId::Game, false),
            program("Discord", 20, ChannelId::Chat, true),
            program("steam", 30, ChannelId::Game, true),
        ];
        assert_eq!(
            misplaced(&programs, &wanted),
            [("chrome", 10, ChannelId::Media)]
        );
        assert!(misplaced(&programs, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn pids_of_a_program_come_sorted_without_repeats() {
        let state = AudioState {
            programs: vec![
                program("chrome", 12, ChannelId::Game, false),
                program("chrome", 10, ChannelId::Media, true),
                program("chrome", 12, ChannelId::Media, true),
                program("steam", 3, ChannelId::Game, true),
            ],
            ..AudioState::default()
        };
        assert_eq!(state.pids_of("chrome"), [10, 12]);
        assert!(state.pids_of("nada").is_empty());
    }

    #[test]
    fn a_channel_has_its_own_column() {
        for channel in ChannelId::ALL {
            assert_eq!(Slot::of(channel).channel(), Some(channel));
        }
    }
}
