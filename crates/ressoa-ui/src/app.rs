//! Estado da aplicação, ciclo de cada quadro (leituras, gravação da configuração, repintura) e moldura das telas.

use crate::audio::{Audio, Slot, Watch, SLOTS};
use crate::cli::Args;
use crate::engine::{self, EngineView};
use crate::fader;
use crate::meter::Ballistic;
use crate::screens::{eq::EqState, presets::PresetsState, status, topbar};
use crate::sync::ConfigSync;
use crate::theme;
use egui::{Frame, Margin, TextureHandle};
use ressoa_config::{paths, presets, store, ChannelId, Config, Preset};
use std::time::{Duration, Instant};

const ENGINE_POLL: Duration = Duration::from_millis(1000);
const ENGINE_POLL_FAST: Duration = Duration::from_millis(150);
const FAST_POLL_WINDOW: Duration = Duration::from_secs(8);
const FRAME_ANIMATION: Duration = Duration::from_millis(33);
const TOAST_TIME: Duration = Duration::from_millis(3200);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Mixer,
    Equalizer,
    Presets,
    Devices,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Mixer, Tab::Equalizer, Tab::Presets, Tab::Devices];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Mixer => "Mixer",
            Tab::Equalizer => "Equalizador",
            Tab::Presets => "Presets",
            Tab::Devices => "Dispositivos",
        }
    }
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
    pub tab: Tab,
    pub brand: TextureHandle,
    pub dragging: Option<Slot>,
    pub toast: Option<Toast>,
    pub eq: EqState,
    pub presets: PresetsState,
    /// Preset de base de cada canal: o que "Restaurar" reaplica depois de edições.
    pub base_preset: [String; 4],
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> App {
        theme::install(&cc.egui_ctx);
        let path = paths::config_file();
        let loaded = store::load(&path);
        let cfg = loaded.config;
        let audio = Audio::spawn(cc.egui_ctx.clone());
        audio.set_priority(&cfg.output.priority, &cfg.input.priority);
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
            tab: args.tab.unwrap_or(Tab::Mixer),
            brand: topbar::brand_texture(&cc.egui_ctx),
            dragging: None,
            toast: None,
            eq: EqState::default(),
            presets: PresetsState::default(),
            base_preset,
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

    pub fn go(&mut self, tab: Tab) {
        self.tab = tab;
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

    /// Valor mostrado no fader: volume do endpoint vezes o reforço.
    pub fn level_of(&self, slot: Slot) -> f32 {
        let endpoint = self.audio.state.slots[slot.index()].volume;
        fader::combine(endpoint, self.boost_of(slot))
    }

    /// Aplica o valor do fader: até 100% muda só o volume do endpoint do Windows; acima, deixa o endpoint em 1,0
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
            ". O canal está desativado: ative no Mixer para ouvir."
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
        }
        self.audio.sync(self.dragging);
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
        if self.tab != Tab::Mixer {
            self.balls.iter_mut().for_each(Ballistic::clear);
            return false;
        }
        let mut moving = false;
        let mix_peak = self.channels_peak();
        for slot in Slot::ALL {
            let state = &self.audio.state.slots[slot.index()];
            let mut peak = if state.muted || !state.available {
                0.0
            } else {
                self.audio.peak(slot)
            };
            if slot == Slot::Master && !state.muted {
                // Com a saída exclusiva o Windows pode não medir o fone: usa também a soma dos canais.
                peak = peak.max(mix_peak * state.volume);
            }
            moving |= self.balls[slot.index()].update(peak, dt);
        }
        moving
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

    fn begin_frame(&mut self, ctx: &egui::Context) {
        self.pump_background();
        self.poll_engine();
        self.shortcuts(ctx);
        self.audio.set_watch(Watch {
            mixer: self.tab == Tab::Mixer,
            devices: self.tab == Tab::Devices,
        });
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
        for (tab, key) in Tab::ALL.into_iter().zip(keys) {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                self.tab = tab;
            }
        }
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
        if self.tab != Tab::Presets && self.presets.has_images() {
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
        self.begin_frame(&ctx);
        egui::Panel::top("topbar")
            .exact_size(52.0)
            .frame(Frame::new().fill(theme::BASE))
            .show(ui, |ui| topbar::show(self, ui));
        egui::Panel::bottom("status")
            .exact_size(30.0)
            .frame(Frame::new().fill(theme::BASE))
            .show(ui, |ui| status::show(self, ui));
        egui::CentralPanel::no_frame()
            .frame(
                Frame::new()
                    .fill(theme::BASE)
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| crate::screens::show_tab(self, ui));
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
