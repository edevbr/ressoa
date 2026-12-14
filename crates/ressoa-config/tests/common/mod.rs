//! Helpers shared by the integration tests (each test file includes this with `mod common;`).
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ressoa_config::{validate, Config, Preset, Sound};

/// Temporary directory removed on drop. Lives under the OS temp dir (C:), never in the repo.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ressoa-cfg-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        TempDir(dir)
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Names of the files in the directory, sorted.
    pub fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .expect("read dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn bad_path(config: &Path) -> PathBuf {
    with_suffix(config, ".bad")
}

pub fn bak_path(config: &Path) -> PathBuf {
    with_suffix(config, ".bak")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// A valid config that differs from the default in every section, so a fallback to the default is visible.
pub fn custom_config() -> Config {
    let mut c = Config::default();
    c.output.priority = vec![
        "{0.0.0.00000000}.{aaaa}".into(),
        "{0.0.0.00000000}.{bbbb}".into(),
    ];
    c.output.latency_ms = 12.5;
    c.input.priority = vec!["{0.0.1.00000000}.{cccc}".into()];
    c.chatmix.balance = -0.25;
    c.channels.game.preset = "Valorant Pro Preset".into();
    c.channels.game.sound.gain_db = 3.5;
    c.channels.game.sound.bass_db = -2.0;
    c.channels.game.sound.eq[3].q = 4.25;
    c.channels.media.enabled = true;
    assert!(validate::validate(&c).is_ok());
    c
}

pub fn toml_of(c: &Config) -> String {
    toml::to_string_pretty(c).expect("serialize")
}

pub fn preset(name: &str, channel: ressoa_config::ChannelId, gain_db: f64) -> Preset {
    let mut sound = Sound::flat();
    sound.gain_db = gain_db;
    Preset {
        name: name.to_string(),
        channel,
        image: String::new(),
        game_ids: Vec::new(),
        sound,
    }
}

/// Runs `f` on a thread with a 1 MiB stack (a typical main-thread budget), so a parser recursing on
/// hostile nesting would overflow here instead of passing by luck on the roomier test thread.
pub fn on_small_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(f)
        .expect("spawn");
    if let Err(panic) = handle.join() {
        std::panic::resume_unwind(panic);
    }
}

/// `load` on a file with these bytes must always give a valid config and quarantine the file as `.bad`:
/// - with no `.bak` the config is the default;
/// - with a good `.bak` the config is the one in the `.bak`, and `config.toml` is restored from it.
pub fn assert_rejected(label: &str, bytes: &[u8]) {
    use ressoa_config::store::{backup, load, save};

    let dir = TempDir::new("rejected");
    let path = dir.join("config.toml");
    fs::write(&path, bytes).expect("write");
    let loaded = load(&path);
    assert_eq!(
        loaded.config,
        Config::default(),
        "{label}: sem .bak deve virar o padrão"
    );
    assert!(validate::validate(&loaded.config).is_ok(), "{label}");
    let warning = loaded
        .warning
        .unwrap_or_else(|| panic!("{label}: faltou o aviso"));
    assert!(warning.contains("config.toml.bad"), "{label}: {warning}");
    assert_same_file(&bad_path(&path), bytes, label);
    assert!(
        !path.exists(),
        "{label}: o arquivo ruim deveria ter saído do lugar"
    );

    let dir = TempDir::new("rejected-bak");
    let path = dir.join("config.toml");
    save(&path, &custom_config()).expect("save");
    backup(&path).expect("backup");
    fs::write(&path, bytes).expect("write");
    let loaded = load(&path);
    assert_eq!(
        loaded.config,
        custom_config(),
        "{label}: com .bak deve usar o .bak"
    );
    let warning = loaded
        .warning
        .unwrap_or_else(|| panic!("{label}: faltou o aviso com .bak"));
    assert!(warning.contains("config.toml.bak"), "{label}: {warning}");
    assert_same_file(&bad_path(&path), bytes, label);
    let again = load(&path);
    assert_eq!(
        (again.config, again.warning),
        (custom_config(), None),
        "{label}: segunda leitura deve concordar"
    );
}

fn assert_same_file(path: &Path, expected: &[u8], label: &str) {
    let len = fs::metadata(path)
        .unwrap_or_else(|e| panic!("{label}: {} ausente ({e})", path.display()))
        .len();
    assert_eq!(len, expected.len() as u64, "{label}: tamanho do .bad");
    if expected.len() <= 64 * 1024 {
        assert_eq!(
            fs::read(path).expect("read bad"),
            expected,
            "{label}: conteúdo do .bad"
        );
    }
}
