//! Preset library: the generated `assets/presets.toml` plus the user's own `presets.toml`.
//!
//! Both files use `[[preset]]` entries (`model::Preset`). Entries are read one by one, so a broken entry
//! is skipped without losing the rest. A user preset replaces a library preset with the same channel and name.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use toml::{Table, Value};

use crate::model::{Channel, ChannelId, Preset};
use crate::store::{check_nesting, invalid, quarantine, read_limited, write_atomic, ReadFail};
use crate::validate::{summary, validate_sound};

/// Name of the library file inside `assets/`.
pub const LIBRARY_FILE: &str = "presets.toml";
pub const MAX_NAME_CHARS: usize = 64;
/// Library and user files above this size are ignored (library) or refused (user).
pub const MAX_LIBRARY_BYTES: u64 = 8 * 1024 * 1024;

type Key = (ChannelId, String);

/// Library presets followed by the user's.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub presets: Vec<Preset>,
}

impl Library {
    /// Reads `<assets_dir>/presets.toml` and `user_file`. Missing or unreadable files count as empty,
    /// invalid entries are ignored.
    pub fn load(assets_dir: &Path, user_file: &Path) -> Library {
        let mut presets = dedupe(read_entries(&assets_dir.join(LIBRARY_FILE)));
        let user = dedupe(read_entries(user_file));
        let overridden: HashSet<Key> = user.iter().map(key).collect();
        presets.retain(|p| !overridden.contains(&key(p)));
        presets.extend(user);
        Library { presets }
    }

    pub fn for_channel(&self, ch: ChannelId) -> impl Iterator<Item = &Preset> {
        self.presets.iter().filter(move |p| p.channel == ch)
    }

    pub fn find(&self, ch: ChannelId, name: &str) -> Option<&Preset> {
        self.for_channel(ch).find(|p| p.name == name)
    }
}

/// Copies the preset's sound into the channel and records its name.
pub fn apply(p: &Preset, ch: &mut Channel) {
    ch.sound = p.sound.clone();
    ch.preset = p.name.clone();
}

/// Adds the preset to the user's file, or replaces the one with the same channel and name.
/// Other entries are kept as they are. A user file that is not valid TOML is moved to `.bad` first.
pub fn save_user_preset(user_file: &Path, p: Preset) -> io::Result<()> {
    check_preset(&p).map_err(invalid)?;
    let entry =
        Value::try_from(&p).map_err(|e| invalid(format!("falha ao serializar o preset: {e}")))?;
    save_entries(user_file, "preset", [entry])
}

/// Adds each entry to the array `list` of the user's file (one atomic write), replacing the one with the
/// same name (and channel, when it has one). Everything else in the file is kept.
pub(crate) fn save_entries(
    user_file: &Path,
    list: &str,
    entries: impl IntoIterator<Item = Value>,
) -> io::Result<()> {
    let mut table = user_table(user_file)?;
    for entry in entries {
        upsert(&mut table, list, entry);
    }
    let text = render_user_table(&table)?;
    write_atomic(user_file, text.as_bytes())
}

/// The user's file as a table; a missing file is empty and an unusable one is moved to `.bad` first.
fn user_table(user_file: &Path) -> io::Result<Table> {
    match read_table(user_file)? {
        Source::Table(table) => Ok(table),
        Source::Missing => Ok(Table::new()),
        Source::Corrupt => quarantine(user_file).map(|()| Table::new()),
    }
}

fn render_user_table(table: &Table) -> io::Result<String> {
    let text = toml::to_string_pretty(table)
        .map_err(|e| invalid(format!("falha ao serializar os presets: {e}")))?;
    if text.len() as u64 > MAX_LIBRARY_BYTES {
        return Err(invalid(format!(
            "presets do usuário passam de {} MiB",
            MAX_LIBRARY_BYTES >> 20
        )));
    }
    Ok(text)
}

enum Source {
    Missing,
    Corrupt,
    Table(Table),
}

fn read_table(path: &Path) -> io::Result<Source> {
    let bytes = match read_limited(path, MAX_LIBRARY_BYTES) {
        Ok(bytes) => bytes,
        Err(ReadFail::Missing) => return Ok(Source::Missing),
        Err(ReadFail::TooBig) => return Ok(Source::Corrupt),
        Err(ReadFail::Io(e)) => return Err(e),
    };
    let table = String::from_utf8(bytes)
        .ok()
        .filter(|text| check_nesting(text).is_ok())
        .and_then(|text| text.parse::<Table>().ok());
    Ok(table.map_or(Source::Corrupt, Source::Table))
}

fn read_entries(path: &Path) -> Vec<Preset> {
    read_list(path, "preset")
        .into_iter()
        .filter_map(|v| v.try_into::<Preset>().ok())
        .filter(|p| check_preset(p).is_ok())
        .collect()
}

/// The raw entries of the array `list` in a TOML file; a missing or unusable file has none.
pub(crate) fn read_list(path: &Path, list: &str) -> Vec<Value> {
    match read_table(path) {
        Ok(Source::Table(table)) => table
            .get(list)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn check_preset(p: &Preset) -> Result<(), String> {
    let chars = p.name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(format!(
            "nome do preset com {chars} caracteres, esperado 1..{MAX_NAME_CHARS}"
        ));
    }
    validate_sound(&p.sound).map_err(|errs| format!("preset \"{}\": {}", p.name, summary(&errs)))
}

fn key(p: &Preset) -> Key {
    (p.channel, p.name.clone())
}

/// Keeps one entry per (channel, name); the last one wins.
fn dedupe(list: Vec<Preset>) -> Vec<Preset> {
    let mut out: Vec<Preset> = Vec::with_capacity(list.len());
    let mut index: HashMap<Key, usize> = HashMap::new();
    for p in list {
        match index.get(&key(&p)) {
            Some(&i) => out[i] = p,
            None => {
                index.insert(key(&p), out.len());
                out.push(p);
            }
        }
    }
    out
}

fn upsert(table: &mut Table, list: &str, entry: Value) {
    let slot = table
        .entry(list)
        .or_insert_with(|| Value::Array(Vec::new()));
    if !slot.is_array() {
        *slot = Value::Array(Vec::new());
    }
    if let Value::Array(list) = slot {
        match list.iter().position(|e| same_entry(e, &entry)) {
            Some(i) => list[i] = entry,
            None => list.push(entry),
        }
    }
}

fn same_entry(a: &Value, b: &Value) -> bool {
    let field = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    field(a, "name").is_some()
        && field(a, "name") == field(b, "name")
        && field(a, "channel") == field(b, "channel")
}
