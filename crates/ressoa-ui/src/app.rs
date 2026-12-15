//! Estado da aplicação, ciclo de cada quadro (leituras, gravação da configuração, repintura) e moldura da tela única.

use crate::audio::{Audio, Slot, Watch, SLOTS};
use crate::cli::Args;
use crate::engine::{self, EngineView};
use crate::fader;
use crate::meter::Ballistic;
use crate::screens::atualizacao::{self, AtualizacaoState};
use crate::screens::{eq::EqState, flow, presets::PresetsState, status, voice::VoiceState};
use crate::sync::ConfigSync;
use crate::theme;
use egui::{Frame, TextureHandle};
use ressoa_config::{paths, presets, store, ChannelId, Config, Preset};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const ENGINE_POLL: Duration = Duration::from_millis(1000);
const ENGINE_POLL_FAST: Duration = Duration::from_millis(150);
const FAST_POLL_WINDOW: Duration = Duration::from_secs(8);
const FRAME_ANIMATION: Duration = Duration::from_millis(33);
const TOAST_TIME: Duration = Duration::from_millis(3200);
/// Pico a partir do qual a thread de áudio pede um quadro a cada leitura (o mesmo limite dela).
const WORKER_ACTIVE: f32 = 0.0005;

/// Modo da gaveta de detalhe, embaixo do diagrama.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drawer {
    Equalizer,
    Presets,
    Voice,
    /// Lista de fones de saída (na janela estreita ela não cabe no Destino).
    Phones,
    /// Em qual canal cada programa toca.
    Apps,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Error,
}

pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    pub until: Instant,
}

pub struct App {
    pub cfg: Config,
    pub dirty: bool,
    pub sync: ConfigSync,
    pub audio: Audio,
    pub engine: Option<EngineView>,
    engine_checked: Instant,
    fast_poll_until: Option<Instant>,
    pub balls: [Ballistic; SLOTS],
    last_frame: Instant,
    pub drawer: Option<Drawer>,
    pub dragging: Option<Slot>,
    pub toast: Option<Toast>,
    pub eq: EqState,
    pub presets: PresetsState,
    pub voice: VoiceState,
    /// Preset de base de cada canal: o que "Restaurar" reaplica depois de edições.
    pub base_preset: [String; 4],
    /// Último nome visto de cada dispositivo nesta sessão, para mostrar o de um fone que acabou de desconectar.
    pub known: HashMap<String, String>,
    /// Textura de 16 px do fundo pontilhado do diagrama.
    pub dots: TextureHandle,
    /// Versão nova lida do estado gravado pelo supervisor.
    pub atualizacao: AtualizacaoState,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> App {
        theme::install(&cc.egui_ctx);
        let path = paths::config_file();
        let loaded = store::load(&path);
        let cfg = loaded.config;
        let audio = Audio::spawn(cc.egui_ctx.clone());
        audio.set_priority(&cfg.output.priority, &cfg.input.priority);
        audio.set_apps(&cfg.apps);
        let base_preset = ChannelId::ALL.map(|ch| cfg.channels.get(ch).preset.clone());
        let mut app = App {
            sync: ConfigSync::new(path, cc.egui_ctx.clone()),
            audio,
            cfg,
            dirty: false,
            engine: None,
            engine_checked: Instant::now() - ENGINE_POLL,
            fast_poll_until: None,
            balls: [Ballistic::default(); SLOTS],
            last_frame: Instant::now(),
            drawer: args.drawer,
            dragging: None,
            toast: None,
            eq: EqState::default(),
            presets: PresetsState::default(),
            voice: VoiceState::default(),
            base_preset,
            known: HashMap::new(),
            dots: flow::dots_texture(&cc.egui_ctx),
            atualizacao: AtualizacaoState::default(),
        };
        if let Some(warning) = loaded.warning {
            app.toast_error(warning);
        }
        app
    }

    pub fn toast_ok(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            kind: ToastKind::Ok,
            text: text.into(),
            until: Instant::now() + TOAST_TIME,
        });
    }

    pub fn toast_error(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            kind: ToastKind::Error,
            text: text.into(),
            until: Instant::now() + TOAST_TIME * 2,
        });
    }

    pub fn open(&mut self, drawer: Drawer) {
        self.drawer = Some(drawer);
    }

    pub fn close_drawer(&mut self) {
        self.drawer = None;
    }

    /// Reforço gravado na configuração para a coluna (1,0 quando não há reforço, como no Fone).
    pub fn boost_of(&self, slot: Slot) -> f32 {
        match slot {
            Slot::Game => self.cfg.channels.game.boost as f32,
            Slot::Chat => self.cfg.channels.chat.boost as f32,
            Slot::Media => self.cfg.channels.media.boost as f32,
            Slot::Aux => self.cfg.channels.aux.boost as f32,
            Slot::Mic => self.cfg.input.boost as f32,
            Slot::Master => 1.0,
        }
    }

    fn boost_mut(&mut self, slot: Slot) -> Option<&mut f64> {
        match slot {
            Slot::Game => Some(&mut self.cfg.channels.game.boost),
            Slot::Chat => Some(&mut self.cfg.channels.chat.boost),
            Slot::Media => Some(&mut self.cfg.channels.media.boost),
            Slot::Aux => Some(&mut self.cfg.channels.aux.boost),
            Slot::Mic => Some(&mut self.cfg.input.boost),
            Slot::Master => None,
        }
    }

    /// Valor mostrado no volume: volume do endpoint vezes o reforço.
    pub fn level_of(&self, slot: Slot) -> f32 {
        let endpoint = self.audio.state.slots[slot.index()].volume;
        fader::combine(endpoint, self.boost_of(slot))
    }

    /// Aplica o valor do volume: até 100% muda só o volume do endpoint do Windows; acima, deixa o endpoint em 1,0
    /// e grava o reforço na configuração. O Fone não tem reforço.
    pub fn set_level(&mut self, slot: Slot, value: f32) {
        let now = (
            self.audio.state.slots[slot.index()].volume,
            self.boost_of(slot),
        );
        let plan = fader::plan(value, slot != Slot::Master, now);
        if let Some(endpoint) = plan.endpoint {
            self.audio.set_volume(slot, endpoint);
        }
        if let (Some(boost), Some(field)) = (plan.boost, self.boost_mut(slot)) {
            *field = f64::from(boost);
            self.dirty = true;
        }
    }

    /// O motor está subindo ou descendo: o botão de ligar espera assentar.
    pub fn engine_busy(&self) -> bool {
        self.engine.as_ref().is_some_and(EngineView::in_transition)
    }

    /// O motor está ligado e tratando o som (cabos acesos, medidores vivos).
    pub fn engine_running(&self) -> bool {
        self.engine.as_ref().is_some_and(EngineView::is_running)
    }

    pub fn set_channel_enabled(&mut self, ch: ChannelId, on: bool) {
        self.cfg.channels.get_mut(ch).enabled = on;
        self.dirty = true;
    }

    /// A proteção para o compartilhamento de tela está valendo: configurada e, com o motor ligado, em modo exclusivo.
    pub fn protected(&self) -> bool {
        let wanted = self.cfg.output.exclusive;
        wanted
            && self
                .engine
                .as_ref()
                .is_none_or(|v| !v.is_running() || v.exclusive_output())
    }

    /// Marca a configuração como alterada; é gravada ao fim do quadro.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// A ordem dos fones ou dos microfones mudou: grava e avisa a thread de áudio.
    pub fn priority_changed(&mut self) {
        self.dirty = true;
        self.audio
            .set_priority(&self.cfg.output.priority, &self.cfg.input.priority);
    }

    /// O usuário escolheu o canal de um programa (`None`: volta ao padrão do Windows): grava em `[apps]` e aponta
    /// os processos dele que estão abertos. Os que abrirem depois seguem a escolha que o Windows guarda.
    pub fn set_app_channel(&mut self, name: &str, to: Option<ChannelId>) {
        match to {
            Some(channel) => self.cfg.apps.insert(name.to_owned(), channel),
            None => self.cfg.apps.remove(name),
        };
        self.dirty = true;
        self.audio.set_apps(&self.cfg.apps);
        let pids = self.audio.state.pids_of(name);
        self.audio.route(name, pids, to);
    }

    /// Edição manual do som de um canal: deixa de ser o preset aplicado.
    pub fn touch_sound(&mut self, ch: ChannelId) {
        self.cfg.channels.get_mut(ch).preset.clear();
        self.dirty = true;
    }

    pub fn base_preset_of(&self, ch: ChannelId) -> &str {
        &self.base_preset[ch as usize]
    }

    /// Aplica um preset da biblioteca (índice em `presets.library`) ao canal dele.
    pub fn apply_preset(&mut self, index: usize) {
        let Some(preset) = self
            .presets
            .library
            .as_ref()
            .and_then(|l| l.presets.get(index))
            .cloned()
        else {
            return;
        };
        self.apply_preset_value(&preset);
        let off = !self.cfg.channels.get(preset.channel).enabled;
        let hint = if off {
            ". O canal está desativado: ligue-o na coluna Mistura para ouvir."
        } else {
            ""
        };
        self.toast_ok(format!(
            "Preset aplicado ao canal {}: {}{hint}",
            preset.channel.label(),
            preset.name
        ));
    }

    pub fn apply_preset_value(&mut self, preset: &Preset) {
        presets::apply(preset, self.cfg.channels.get_mut(preset.channel));
        self.base_preset[preset.channel as usize] = preset.name.clone();
        self.dirty = true;
    }

    /// Carrega a biblioteca de presets na primeira vez que alguma tela precisa dela.
    pub fn ensure_library(&mut self) {
        if self.presets.library.is_none() {
            self.presets.reload();
        }
    }

    fn pump_background(&mut self) {
        for message in self.sync.poll_saves() {
            self.toast_error(format!("Não consegui gravar a configuração: {message}"));
        }
        if let Some(loaded) = self.sync.poll_external() {
            self.cfg = loaded.config;
            self.audio
                .set_priority(&self.cfg.output.priority, &self.cfg.input.priority);
            self.audio.set_apps(&self.cfg.apps);
        }
        self.audio.sync(self.dragging);
        for message in self.audio.take_errors() {
            self.toast_error(message);
        }
        self.remember_names();
    }

    /// Guarda o nome de cada dispositivo ativo que ainda não foi visto.
    fn remember_names(&mut self) {
        let devices = &self.audio.state.devices;
        for e in devices.outputs.iter().chain(&devices.inputs) {
            if !self.known.contains_key(&e.id) {
                self.known.insert(e.id.clone(), e.name.clone());
            }
        }
    }

    fn poll_engine(&mut self) {
        let fast = self.fast_poll_until.is_some_and(|t| t > Instant::now());
        let period = if fast { ENGINE_POLL_FAST } else { ENGINE_POLL };
        if self.engine_checked.elapsed() < period {
            return;
        }
        self.engine_checked = Instant::now();
        let view = engine::read();
        let settled =
            view.as_ref().is_some_and(|v| !v.in_transition()) || (view.is_none() && !fast);
        self.engine = view;
        if settled {
            self.fast_poll_until = None;
        }
    }

    pub fn start_engine(&mut self) {
        match engine::start() {
            Ok(()) => self.fast_poll_until = Some(Instant::now() + FAST_POLL_WINDOW),
            Err(message) => self.toast_error(message),
        }
    }

    pub fn stop_engine(&mut self) {
        if engine::stop() {
            self.fast_poll_until = Some(Instant::now() + FAST_POLL_WINDOW);
        }
    }

    fn update_meters(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if !self.engine_running() {
            self.balls.iter_mut().for_each(Ballistic::clear);
            return false;
        }
        let mut moving = false;
        let mut driven = false;
        let mix_peak = self.channels_peak();
        for slot in Slot::ALL {
            let state = &self.audio.state.slots[slot.index()];
            let raw = self.audio.peak(slot);
            driven |= raw > WORKER_ACTIVE;
            let mut peak = if state.muted || !state.available {
                0.0
            } else {
                raw
            };
            if slot == Slot::Master && !state.muted {
                // Com a saída exclusiva o Windows pode não medir o fone: usa também a soma dos canais.
                peak = peak.max(mix_peak * state.volume);
            }
            moving |= self.balls[slot.index()].update(peak, dt);
        }
        // Com som, a thread de áudio já pede um quadro a cada 33 ms: o relógio daqui só cobre a queda dos medidores
        // depois do silêncio. Os dois juntos repintavam a até 60 quadros por segundo.
        moving && !driven
    }

    /// Maior pico entre os canais de saída ativos e fora do mudo.
    fn channels_peak(&self) -> f32 {
        [Slot::Game, Slot::Chat, Slot::Media, Slot::Aux]
            .into_iter()
            .filter(|s| {
                let state = &self.audio.state.slots[s.index()];
                state.available && !state.muted
            })
            .map(|s| self.audio.peak(s))
            .fold(0.0, f32::max)
    }

    fn begin_frame(&mut self) {
        self.pump_background();
        self.poll_engine();
        self.atualizacao.reler();
        // Janela visível: medidores e nomes dos apps sempre acompanhados.
        self.audio.set_watch(Watch {
            mixer: true,
            devices: false,
        });
    }

    /// Envia a configuração alterada para a thread que grava (com debounce).
    fn flush_config(&mut self) {
        if self.dirty {
            self.dirty = false;
            self.sync.queue(&self.cfg);
        }
    }

    fn end_frame(&mut self, ctx: &egui::Context) {
        self.flush_config();
        let moving = self.update_meters();
        if self.drawer != Some(Drawer::Presets) && self.presets.has_images() {
            self.presets.release_images(ctx);
        }
        self.schedule_repaints(ctx, moving);
    }

    /// Sem entrada do usuário a interface só repinta quando precisa: sondagem do motor, animação dos medidores, fim do aviso.
    fn schedule_repaints(&mut self, ctx: &egui::Context, moving: bool) {
        let poll = if self.fast_poll_until.is_some() {
            ENGINE_POLL_FAST
        } else {
            ENGINE_POLL
        };
        ctx.request_repaint_after(poll);
        if moving {
            ctx.request_repaint_after(FRAME_ANIMATION);
        }
        let left = self
            .toast
            .as_ref()
            .map(|t| t.until.checked_duration_since(Instant::now()));
        match left {
            Some(Some(left)) => ctx.request_repaint_after(left),
            Some(None) => self.toast = None,
            None => {}
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            self.audio.set_watch(Watch::default());
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.begin_frame();
        egui::Panel::bottom("status")
            .exact_size(status::BAR_HEIGHT)
            .frame(Frame::new().fill(theme::BASE))
            .show(ui, |ui| status::show(self, ui));
        self.topo_atualizacao(ui);
        // Na atualização obrigatória a tela inteira é o aviso: o mixer só volta depois de atualizar.
        let obrigatoria = self.atualizacao.obrigatoria();
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(theme::BASE))
            .show(ui, |ui| {
                if obrigatoria {
                    atualizacao::tela(self, ui);
                } else {
                    flow::show(self, ui);
                }
            });
        status::toast(self, &ctx);
        self.end_frame(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_config();
        self.sync.finish();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BASE.to_normalized_gamma_f32()
    }
}

impl App {
    /// Faixa de versão nova (e a lista de novidades, quando aberta) no topo da janela.
    fn topo_atualizacao(&mut self, ui: &mut egui::Ui) {
        let altura = atualizacao::altura_topo(self);
        if altura == 0.0 || self.atualizacao.obrigatoria() {
            return;
        }
        egui::Panel::top("atualizacao")
            .exact_size(altura)
            .frame(Frame::new().fill(theme::DESK))
            .show(ui, |ui| atualizacao::faixa(self, ui));
        if atualizacao::notas_abertas(self) {
            egui::Panel::top("atualizacao-notas")
                .frame(Frame::new().fill(theme::DESK))
                .show(ui, |ui| atualizacao::notas(self, ui));
        }
    }
}
