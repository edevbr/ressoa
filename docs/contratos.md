# Ressoa: contratos entre módulos

Ressoa substitui o SteelSeries Sonar: os apps tocam nos endpoints virtuais do driver da SteelSeries ("SteelSeries Sonar - Gaming", "- Chat", "- Media", "- Aux"); o motor lê cada um por loopback, aplica o EQ do canal, soma e escreve no fone em **modo exclusivo** (invisível à captura "tela inteira" do Discord, que é process loopback EXCLUDE). O mic físico é repassado ao "SteelSeries Sonar - Microphone" (render, também exclusivo), que o driver devolve como captura.

Spec completa: `C:\Users\Evandro\sonar-re\docs\spec-sonar-rs.md`. Este arquivo fixa o que as crates compartilham. Mudança aqui só pelo dono do motor.

## Crates
| Crate | Tipo | Depende de | Dono |
|---|---|---|---|
| `ressoa-dsp` | lib, sem Windows | nada | agente DSP |
| `ressoa-config` | lib, sem Windows | `serde`, `toml`, `serde_json` (só `import`) | agente Config |
| `ressoa-win` | lib, Windows | `windows` | motor |
| `ressoa` | bin `ressoa.exe` (supervisor, engine, CLI) | as três acima, `rtrb` | motor |
| `ressoa-ui` | bin `ressoa-ui.exe` (egui) | `ressoa-config`, `ressoa-win`, `ressoa-dsp` (curva) | agente UI |
| `ressoa-bench` | bin `ressoa-bench.exe` | `ressoa-win`, `ressoa-dsp` | motor |

Regras: complexidade ciclomática ≤ 10 por função; `cargo clippy -- -D warnings`; `cargo fmt`; nada de `unwrap` fora de testes, exceto invariantes comentados; textos visíveis em português, sem travessão e sem setas de texto (use ícones). Autor: Evandro.

## Caminhos
- Configuração do usuário: `%LOCALAPPDATA%\Ressoa\config.toml` (`ressoa_config::paths::config_file()`).
- Presets do usuário: `%LOCALAPPDATA%\Ressoa\presets.toml`.
- Biblioteca de presets e imagens (instalada ao lado do exe): `<dir do exe>\assets\presets.toml` e `<dir do exe>\assets\games\*.jpg` (`ressoa_config::paths::assets_dir()`); em desenvolvimento, `<repo>\assets`.
- Log: `%LOCALAPPDATA%\Ressoa\engine.log`.

## `config.toml` (ressoa-config, `model.rs`)
```toml
version = 1

[output]
priority = ["{0.0.0.00000000}.{4cc7d24c-...}"]   # ids de render físico, ordem de preferência
exclusive = true                                  # saída em modo exclusivo (correção do compartilhamento de tela)
raw = true                                        # só vale se exclusive = false
latency_ms = 10.0                                 # buffer alvo da saída, 3..40

[input]
enabled = true                                    # mic de passagem para o "Sonar - Microphone"
priority = ["{0.0.1.00000000}.{45455ce1-...}"]   # ids de captura física
exclusive = true                                  # render no mic virtual em modo exclusivo

[chatmix]
balance = 0.0                                     # -1 (só Game) .. 1 (só Chat)

[channels.game]                                   # também chat, media, aux
enabled = true
role = 2                                          # PKEY_SS_VAD_ROLE: chat 1, game 2, media 5, aux 6
preset = "Escape from Tarkov: Arena"              # nome do preset aplicado (informativo; "" = personalizado)
[channels.game.sound]
gain_db = 0.0                                     # 0..12
bass_db = 0.0                                     # -12..12 (idem voice_db, treble_db)
voice_db = 0.0
treble_db = 0.0
eq_enabled = true
[[channels.game.sound.eq]]                        # exatamente 10 entradas
enabled = true
kind = "highPass"   # peakingEQ | lowShelving | highShelving | lowPass | highPass | notchFilter
freq_hz = 30.0      # 20..20000
gain_db = 0.0       # -12..12
q = 0.707           # 0,5..10
```
Volume e mudo de cada canal **não** ficam no TOML: são o volume de endpoint do Windows no endpoint virtual (`ressoa_win::volume`). O volume master é o do fone.

## Biblioteca de presets (`assets/presets.toml`, gerada; e `presets.toml` do usuário)
```toml
[[preset]]
name = "Valorant Pro Preset"
channel = "game"            # game | chat | media | aux
image = "games/valorant.jpg" # relativo a assets/; "" = sem imagem (a UI desenha um cartão com as iniciais)
game_ids = ["7_valorant", "20_VALORANT"]
[preset.sound]              # mesmo formato de [channels.X.sound]
gain_db = 0.0
bass_db = 0.0
voice_db = 0.0
treble_db = 0.0
eq_enabled = true
[[preset.sound.eq]]         # 10 entradas
...
```

## API do `ressoa-config` (usada pelo motor e pela UI)
```rust
pub mod paths { pub fn data_dir() -> PathBuf; pub fn config_file() -> PathBuf; pub fn user_presets_file() -> PathBuf; pub fn assets_dir() -> PathBuf; }
pub mod validate { pub fn validate(c: &Config) -> Result<(), Vec<String>>; pub fn validate_sound(s: &Sound) -> Result<(), Vec<String>>; }
pub mod store {
    pub struct Loaded { pub config: Config, pub warning: Option<String> } // warning: arquivo ruim virou .bad, usado .bak ou padrão
    pub fn load(path: &Path) -> Loaded;                          // nunca falha: último válido, .bak ou Config::default()
    pub fn save(path: &Path, c: &Config) -> std::io::Result<()>; // valida antes; temporário + FlushFileBuffers + rename atômico
    pub fn backup(path: &Path) -> std::io::Result<()>;           // copia para .bak (motor chama após início bem-sucedido)
}
pub mod presets {
    pub struct Library { pub presets: Vec<Preset> }               // biblioteca (assets) + do usuário, usuário por último
    impl Library {
        pub fn load(assets_dir: &Path, user_file: &Path) -> Library;
        pub fn for_channel(&self, ch: ChannelId) -> impl Iterator<Item = &Preset>;
        pub fn find(&self, ch: ChannelId, name: &str) -> Option<&Preset>;
    }
    pub fn apply(p: &Preset, ch: &mut Channel);                   // copia sound e grava preset = nome
    pub fn save_user_preset(user_file: &Path, p: Preset) -> std::io::Result<()>;
}
pub mod import {
    pub struct ImportReport { pub presets: Vec<Preset>, pub skipped_mic: usize, pub rejected: Vec<(String, String)> }
    pub fn from_sonar_json(json: &str, images: &HashMap<String, String>) -> Result<ImportReport, String>; // images: nome do preset -> "games/x.jpg"
}
```

## Status do motor (ressoa-win, `status.rs`)
Mapeamento de arquivo `Local\Ressoa-<SID>-status`, 4096 bytes, DACL só do usuário; layout `#[repr(C)]`:
`magic: u32 = 0x5253534F ('RSSO')`, `version: u32 = 1`, `pid: u32`, `state: AtomicU32` (0 parado, 1 iniciando, 2 rodando, 3 reconfigurando, 4 degradado, 5 parando), `flags: AtomicU32` (bit0 saída exclusiva ativa, bit1 mic ativo, bit2 mic exclusivo, bit3 sonar detectado), contadores `AtomicU32`: `underrun, overrun, discontinuity, late, nonfinite, mic_underrun, mic_overrun, mic_late`, `latency_us: AtomicU32` (atraso medido do caminho de saída), `output_name: [u16; 128]` (UTF-16, terminado em 0), `message: [u16; 256]` (último aviso para a UI).
Parada: evento nomeado `Local\Ressoa-<SID>-stop`.

## DSP (`ressoa-dsp`)
```rust
pub enum Kind { Peaking, LowShelf, HighShelf, LowPass, HighPass, Notch }
pub struct Band { pub kind: Kind, pub f0: f64, pub gain_db: f64, pub q: f64 }
pub struct Coefs { pub b0: f64, pub b1: f64, pub b2: f64, pub a1: f64, pub a2: f64 }
impl Coefs { pub fn design(b: &Band, fs: f64) -> Option<Coefs> }          // None = identidade
pub fn band_response_db(b: &Band, fs: f64, f: f64) -> f64;                 // resposta de uma banda (curva da UI)
pub fn boosts(bass_db: f64, voice_db: f64, treble_db: f64) -> [Band; 3];
pub struct Chain;      // new(channels, fs, bands: &[Band], gain_db) ; process(&mut self, buf: &mut [f32]) -> u32
pub struct Crossfade;  // new(cur: Box<Chain>, fs); start(&mut self, next: Box<Chain>) -> Option<Box<Chain>>; take_retired(&mut self) -> Option<Box<Chain>>; process(&mut self, buf) -> u32 (contador da guarda numérica)
pub struct Ramp;       // new(fs, ms); set(&mut self, target: f32); apply(&mut self, buf: &mut [f32], channels: usize)
pub struct Limiter;    // new(fs, channels); process(&mut self, buf: &mut [f32])
pub struct Resampler;  // new(channels); process(&mut self, input: &[f32], ratio: f64, out: &mut [f32]) -> (consumidos, produzidos); ratio = quadros de entrada por quadro de saída
pub struct Drift;      // new(target_frames: f64, max_ppm: f64); update(&mut self, level_frames: f64, dt_s: f64) -> f64 (ratio > 1 com o FIFO acima do alvo); freeze(&mut self)
pub fn barrier(buf: &mut [f32]) -> u32;
pub fn chatmix_gains(balance: f64) -> (f64, f64); // (game, chat): s = 2b/(1+|b|); game = clamp(1-s), chat = clamp(1+s)
pub struct Downmix;    // new(channels, mask); process(&self, input, out) -> quadros; ITU-R BS.775 sem normalização (frente em 0 dB)
```
Buffers intercalados (frames × canais), f32. Nada aloca depois de `new`.
O loopback abre no layout do próprio endpoint (`Capture::open_loopback_native`) com `AUTOCONVERTPCM`: o Windows só converte a taxa para 48 kHz. O downmix para estéreo é nosso (`Downmix`), porque o do Windows normaliza a matriz e derruba em 13,5 dB o estéreo de um jogo tocando no "Sonar - Gaming" 7.1 (medido). O `Resampler` só corrige a deriva de relógio.
