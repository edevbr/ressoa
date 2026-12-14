//! Durable `config.toml` storage. `load` never fails; `save` never leaves a partial file.
//!
//! A file that cannot be used (bad TOML, too big, rejected by validation) is renamed to `<file>.bad`
//! (replacing an older `.bad`), then `<file>.bak` is tried, then `Config::default()`.
//! When `.bak` wins it is written back to `config.toml`, so the next `load` sees the same configuration.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::model::Config;
use crate::validate::{summary, validate};

/// Larger files are treated as corrupt without being parsed.
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

pub struct Loaded {
    pub config: Config,
    /// Set when the file was bad (moved to `.bad`), `.bak` was used or the default was used.
    pub warning: Option<String>,
}

/// Why a file could not be read at all.
pub(crate) enum ReadFail {
    Missing,
    TooBig,
    Io(io::Error),
}

enum Probe {
    Missing,
    Good(Box<Config>),
    /// The content cannot be used; the reason is a Portuguese sentence fragment.
    Bad(String),
    /// The file may be fine but could not be read (locked, no permission); it is left in place.
    Unreadable(String),
}

/// Last valid configuration: `path`, else `path.bak`, else the default. Never fails.
pub fn load(path: &Path) -> Loaded {
    let label = label(path);
    let (reason, quarantined) = match probe(path) {
        Probe::Good(config) => {
            return Loaded {
                config: *config,
                warning: None,
            }
        }
        Probe::Missing => {
            return Loaded {
                config: Config::default(),
                warning: None,
            }
        }
        Probe::Bad(reason) => (reason, true),
        Probe::Unreadable(reason) => (reason, false),
    };
    let mut notes = vec![format!("{label}: {reason}")];
    if quarantined {
        notes.push(quarantine_note(path, &label));
    }
    let config = match probe(&sibling(path, ".bak")) {
        Probe::Good(bak) => {
            notes.push(restore_note(path, &bak, &label, quarantined));
            *bak
        }
        _ => {
            notes.push("usando a configuração padrão".to_string());
            Config::default()
        }
    };
    Loaded {
        config,
        warning: Some(notes.join(". ") + "."),
    }
}

fn quarantine_note(path: &Path, label: &str) -> String {
    match quarantine(path) {
        Ok(()) => format!("arquivo movido para {label}.bad"),
        Err(e) => format!("não foi possível guardar o arquivo como {label}.bad ({e})"),
    }
}

/// Validates, then writes a temporary file next to `path`, flushes it to disk and renames it over `path`.
pub fn save(path: &Path, c: &Config) -> io::Result<()> {
    validate(c).map_err(|errs| invalid(summary(&errs)))?;
    let text = toml::to_string_pretty(c)
        .map_err(|e| invalid(format!("falha ao serializar a configuração: {e}")))?;
    write_atomic(path, text.as_bytes())
}

/// Copies a valid `path` to `path.bak`. A file that would not load is refused, so a good `.bak` is never replaced by a bad one.
pub fn backup(path: &Path) -> io::Result<()> {
    let bytes = read_limited(path, MAX_CONFIG_BYTES).map_err(ReadFail::into_io)?;
    parse(&bytes).map_err(invalid)?;
    write_atomic(&sibling(path, ".bak"), &bytes)
}

impl ReadFail {
    fn into_io(self) -> io::Error {
        match self {
            ReadFail::Missing => io::Error::from(io::ErrorKind::NotFound),
            ReadFail::TooBig => invalid("o arquivo passa do tamanho máximo".to_string()),
            ReadFail::Io(e) => e,
        }
    }
}

fn probe(path: &Path) -> Probe {
    match read_limited(path, MAX_CONFIG_BYTES) {
        Ok(bytes) => match parse(&bytes) {
            Ok(config) => Probe::Good(Box::new(config)),
            Err(reason) => Probe::Bad(reason),
        },
        Err(ReadFail::Missing) => Probe::Missing,
        Err(ReadFail::TooBig) => {
            Probe::Bad(format!("arquivo maior que {} KB", MAX_CONFIG_BYTES / 1024))
        }
        Err(ReadFail::Io(e)) => Probe::Unreadable(format!("não foi possível ler o arquivo ({e})")),
    }
}

fn parse(bytes: &[u8]) -> Result<Config, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "o arquivo não é texto UTF-8 válido".to_string())?;
    // Notepad (older Windows) saves UTF-8 with a BOM; a hand-edited file must keep working.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    check_nesting(text).map_err(|e| format!("TOML inválido: {e}"))?;
    let config: Config = toml::from_str(text).map_err(|e| describe_toml_error(text, &e))?;
    validate(&config).map_err(|errs| format!("valores inválidos: {}", summary(&errs)))?;
    Ok(config)
}

fn describe_toml_error(text: &str, e: &toml::de::Error) -> String {
    match e.span() {
        Some(span) => {
            let line = text.as_bytes()[..span.start.min(text.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1;
            format!("TOML inválido na linha {line}: {}", e.message())
        }
        None => format!("TOML inválido: {}", e.message()),
    }
}

/// Deepest `[`/`{` nesting accepted before a TOML text reaches the parser.
pub(crate) const MAX_NESTING: usize = 16;

/// The `toml` 0.8 parser recurses once per nesting level with no limit of its own, so a few hundred
/// bytes of `[[[[...` or `{a={a=...` overflow the stack. This scan runs first: it follows strings and comments
/// like the parser does, so brackets inside them neither count nor hide real ones.
pub(crate) fn check_nesting(text: &str) -> Result<(), String> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0, 0usize);
    while i < b.len() {
        i = match b[i] {
            b'#' => b[i..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(b.len(), |n| i + n),
            b'"' | b'\'' => skip_string(b, i),
            b'[' | b'{' => {
                depth += 1;
                if depth > MAX_NESTING {
                    return Err(format!("aninhamento acima de {MAX_NESTING} níveis"));
                }
                i + 1
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i + 1
            }
            _ => i + 1,
        };
    }
    Ok(())
}

/// Index just after the string that starts at `start` (a `"` or `'`, single or triple).
fn skip_string(b: &[u8], start: usize) -> usize {
    let quote = b[start];
    if b[start..].starts_with(&[quote; 3]) {
        skip_multiline(b, start + 3, quote)
    } else {
        skip_single_line(b, start + 1, quote)
    }
}

/// A one-line string ends at its closing quote; an unterminated one ends at the line break (the parser rejects it).
fn skip_single_line(b: &[u8], mut i: usize, quote: u8) -> usize {
    while i < b.len() {
        match b[i] {
            b'\\' if quote == b'"' => i += 2,
            b'\n' => return i,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// A multi-line string ends at the closing triple quote; one or two more quotes right after it belong to the string.
fn skip_multiline(b: &[u8], mut i: usize, quote: u8) -> usize {
    while i < b.len() {
        if b[i] == b'\\' && quote == b'"' {
            i += 2;
        } else if b[i..].starts_with(&[quote; 3]) {
            let extra = (i + 3..i + 5)
                .take_while(|&j| b.get(j) == Some(&quote))
                .count();
            return i + 3 + extra;
        } else {
            i += 1;
        }
    }
    b.len()
}

fn restore_note(path: &Path, bak: &Config, label: &str, quarantined: bool) -> String {
    if !quarantined {
        return format!("usando {label}.bak");
    }
    match save(path, bak) {
        Ok(()) => format!("restaurado de {label}.bak"),
        Err(e) => format!("usando {label}.bak (não foi possível regravar {label}: {e})"),
    }
}

/// Reads at most `max` bytes; one more byte than that means the file is too big.
pub(crate) fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, ReadFail> {
    let file = File::open(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => ReadFail::Missing,
        _ => ReadFail::Io(e),
    })?;
    let mut buf = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut buf)
        .map_err(ReadFail::Io)?;
    if buf.len() as u64 > max {
        return Err(ReadFail::TooBig);
    }
    Ok(buf)
}

/// Moves an unusable file to `<file>.bad`, replacing a previous one.
pub(crate) fn quarantine(path: &Path) -> io::Result<()> {
    fs::rename(path, sibling(path, ".bad"))
}

/// Temporary file in the same directory, `sync_all` (FlushFileBuffers on Windows), then `fs::rename`
/// (MoveFileEx with replace on Windows). Readers see the old or the new file, never a partial one.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_sibling(path)?;
    let result = write_synced(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn temp_sibling(path: &Path) -> io::Result<PathBuf> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let name = path
        .file_name()
        .ok_or_else(|| invalid("caminho sem nome de arquivo".to_string()))?;
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    Ok(path.with_file_name(format!(
        ".{}.{}.{n}.tmp",
        name.to_string_lossy(),
        std::process::id()
    )))
}

/// `path` with `suffix` appended to the whole file name (`config.toml` + `.bak`).
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

pub(crate) fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
