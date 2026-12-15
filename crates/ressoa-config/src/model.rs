//! Configuration and preset data model shared by the engine, the UI and the importer.
//! Field names follow `docs/contratos.md`; filter kind names are the ones used by SteelSeries Sonar.

use crate::voice::VoiceSettings;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CONFIG_VERSION: u32 = 1;
pub const EQ_BANDS: usize = 10;

/// Biquad type, spelled exactly like the Sonar JSON (`type` field).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilterKind {
    PeakingEQ,
    LowShelving,
    HighShelving,
    LowPass,
    HighPass,
    NotchFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqBand {
    pub enabled: bool,
    pub kind: FilterKind,
    pub freq_hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

/// Channel sound settings (what a preset stores).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sound {
    pub gain_db: f64,
    pub bass_db: f64,
    pub voice_db: f64,
    pub treble_db: f64,
    pub eq_enabled: bool,
    pub eq: Vec<EqBand>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelId {
    Game,
    Chat,
    Media,
    Aux,
}

impl ChannelId {
    pub const ALL: [ChannelId; 4] = [
        ChannelId::Game,
        ChannelId::Chat,
        ChannelId::Media,
        ChannelId::Aux,
    ];

    /// Value of the role property (`PKEY_Ressoa_Role`) of the virtual endpoint for this channel.
    pub fn role(self) -> u32 {
        match self {
            ChannelId::Chat => 1,
            ChannelId::Game => 2,
            ChannelId::Media => 5,
            ChannelId::Aux => 6,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ChannelId::Game => "Jogo",
            ChannelId::Chat => "Chat",
            ChannelId::Media => "Mídia",
            ChannelId::Aux => "Aux",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub enabled: bool,
    pub role: u32,
    #[serde(default)]
    pub preset: String,
    /// Volume reforçado acima de 100%: ganho linear de 1 (normal) a 4 (400%). Fica fora de `sound` para
    /// trocar de preset não mexer no volume.
    #[serde(default = "unity")]
    pub boost: f64,
    pub sound: Sound,
}

fn unity() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub priority: Vec<String>,
    pub exclusive: bool,
    pub raw: bool,
    pub latency_ms: f64,
    /// Som espacial para fone (HRTF); desligado por padrão.
    #[serde(default)]
    pub spatial: Spatial,
}

/// Som espacial do motor, relido ao salvar. Os dois valem só com o fone: com a saída em alto-falantes o
/// efeito soa estranho.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Spatial {
    /// 7.1 virtual: o canal Jogo sai binaural, com HRTF (MIT KEMAR), oito alto-falantes virtuais e sala curta.
    pub surround: bool,
    /// Super Stereo: o som estéreo (Chat, Mídia, Aux e o Jogo quando não for 7.1) sai em dois alto-falantes
    /// virtuais a ±30°, com a mesma sala.
    pub super_stereo: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub enabled: bool,
    pub priority: Vec<String>,
    pub exclusive: bool,
    /// Reforço do microfone de passagem, ganho linear de 1 a 4 (com limitador no motor).
    #[serde(default = "unity")]
    pub boost: f64,
    /// Cadeia de voz (G HUB Blue VO!CE) aplicada ao microfone de passagem antes do reforço.
    #[serde(default)]
    pub voice: VoiceSettings,
    /// Nome do preset de microfone que gerou `voice` (informativo; `None` = ajuste manual).
    #[serde(default)]
    pub voice_preset: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatMix {
    pub balance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channels {
    pub game: Channel,
    pub chat: Channel,
    pub media: Channel,
    pub aux: Channel,
}

impl Channels {
    pub fn get(&self, id: ChannelId) -> &Channel {
        match id {
            ChannelId::Game => &self.game,
            ChannelId::Chat => &self.chat,
            ChannelId::Media => &self.media,
            ChannelId::Aux => &self.aux,
        }
    }

    pub fn get_mut(&mut self, id: ChannelId) -> &mut Channel {
        match id {
            ChannelId::Game => &mut self.game,
            ChannelId::Chat => &mut self.chat,
            ChannelId::Media => &mut self.media,
            ChannelId::Aux => &mut self.aux,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub output: Output,
    pub input: Input,
    pub chatmix: ChatMix,
    pub channels: Channels,
    /// Canal em que cada programa toca, pelo nome do executável sem `.exe` (o de `active_apps`). Programa fora da
    /// lista toca onde o Windows mandar (o padrão é o Jogo).
    #[serde(default)]
    pub apps: BTreeMap<String, ChannelId>,
}

/// A library entry (`assets/presets.toml` or the user's `presets.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub channel: ChannelId,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub game_ids: Vec<String>,
    pub sound: Sound,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetLibrary {
    #[serde(default)]
    pub preset: Vec<Preset>,
}

impl Sound {
    /// Flat EQ: Sonar's default 10-band layout (low shelf 31 Hz, peaking octaves 62 Hz..8 kHz, high shelf 16 kHz), all at 0 dB.
    pub fn flat() -> Sound {
        const F: [f64; EQ_BANDS] = [
            31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
        ];
        let eq = F
            .iter()
            .enumerate()
            .map(|(i, &f)| EqBand {
                enabled: true,
                kind: match i {
                    0 => FilterKind::LowShelving,
                    9 => FilterKind::HighShelving,
                    _ => FilterKind::PeakingEQ,
                },
                freq_hz: f,
                gain_db: 0.0,
                // Valor padrão do Sonar, 0.7071 exato; FRAC_1_SQRT_2 mudaria a comparação com os presets importados.
                #[allow(clippy::approx_constant)]
                q: 0.7071,
            })
            .collect();
        Sound {
            gain_db: 0.0,
            bass_db: 0.0,
            voice_db: 0.0,
            treble_db: 0.0,
            eq_enabled: true,
            eq,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let ch = |id: ChannelId, enabled: bool| Channel {
            enabled,
            role: id.role(),
            preset: String::new(),
            boost: 1.0,
            sound: Sound::flat(),
        };
        Config {
            version: CONFIG_VERSION,
            output: Output {
                priority: Vec::new(),
                exclusive: true,
                raw: true,
                latency_ms: 10.0,
                spatial: Spatial::default(),
            },
            input: Input {
                enabled: true,
                priority: Vec::new(),
                exclusive: true,
                boost: 1.0,
                voice: VoiceSettings::default(),
                voice_preset: None,
            },
            chatmix: ChatMix { balance: 0.0 },
            channels: Channels {
                game: ch(ChannelId::Game, true),
                chat: ch(ChannelId::Chat, true),
                media: ch(ChannelId::Media, false),
                aux: ch(ChannelId::Aux, false),
            },
            apps: BTreeMap::new(),
        }
    }
}
