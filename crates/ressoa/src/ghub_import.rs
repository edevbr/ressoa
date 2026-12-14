//! `ressoa mic-preset importar-ghub`: copies the Blue VO!CE presets of the installed G HUB (the ones the
//! user saved or downloaded from the G HUB catalogue) into the user's `presets.toml`. The G HUB keeps them in
//! `%LOCALAPPDATA%\LGHUB\settings.db`, a SQLite file whose table `data` has the settings as JSON in the
//! column `file`; the file is opened read only and never changed.

use ressoa_config::mic_presets::{self, from_ghub_document, MicPreset, MAX_GHUB_DOCUMENT_BYTES};
use ressoa_config::paths;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

/// `%LOCALAPPDATA%\LGHUB\settings.db`.
fn settings_db() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("LGHUB").join("settings.db"))
}

/// The JSON documents of `data.file`, oldest row first. Documents over the size limit are skipped.
fn read_documents(db_file: &Path) -> Result<Vec<String>, String> {
    let db =
        Connection::open_with_flags(db_file, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| {
            format!(
                "não foi possível abrir {} só para leitura: {e}",
                db_file.display()
            )
        })?;
    let mut query = db
        .prepare("SELECT file FROM data ORDER BY _id")
        .map_err(|e| format!("o settings.db do G HUB não tem a tabela data: {e}"))?;
    let rows = query
        .query_map([], |row| {
            Ok(match row.get_ref(0)? {
                ValueRef::Blob(b) | ValueRef::Text(b) => Some(b.to_vec()),
                _ => None,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut docs = Vec::new();
    for row in rows {
        let bytes = row.map_err(|e| e.to_string())?;
        let text = bytes
            .filter(|b| b.len() <= MAX_GHUB_DOCUMENT_BYTES)
            .and_then(|b| String::from_utf8(b).ok());
        docs.extend(text);
    }
    Ok(docs)
}

/// What the G HUB document holds, sorted against the library.
#[derive(Debug, Default, PartialEq)]
struct Report {
    /// Not in the library (or different from the library's preset of the same name): to be saved.
    fresh: Vec<MicPreset>,
    /// Same name and same chain as a preset already in the library.
    known: usize,
    /// Cards that do not load, with the reason.
    rejected: Vec<String>,
}

fn sort_out(library: &[MicPreset], found: Vec<Result<MicPreset, String>>) -> Report {
    let mut report = Report::default();
    for item in found {
        match item {
            Err(why) => report.rejected.push(why),
            Ok(p) if same_as_library(library, &p) => report.known += 1,
            Ok(p) => match report.fresh.iter().position(|f| f.name == p.name) {
                Some(i) => report.fresh[i] = p,
                None => report.fresh.push(p),
            },
        }
    }
    report
}

fn same_as_library(library: &[MicPreset], p: &MicPreset) -> bool {
    library
        .iter()
        .any(|l| l.name.to_lowercase() == p.name.to_lowercase() && l.settings == p.settings)
}

pub fn run() -> Result<(), String> {
    let db_file = settings_db().ok_or("a variável LOCALAPPDATA não está definida")?;
    if !db_file.is_file() {
        return Err(format!(
            "G HUB não encontrado: {} não existe",
            db_file.display()
        ));
    }
    let user_file = paths::user_presets_file();
    let library = mic_presets::library_with_user(&user_file)?;
    let mut found = Vec::new();
    for doc in read_documents(&db_file)? {
        found.extend(from_ghub_document(&doc)?);
    }
    let total = found.len();
    let report = sort_out(&library, found);
    if !report.fresh.is_empty() {
        mic_presets::save_user(&user_file, &report.fresh)
            .map_err(|e| format!("presets não gravados: {e}"))?;
    }
    print_report(total, &report);
    Ok(())
}

fn print_report(total: usize, report: &Report) {
    println!("Presets de Blue VO!CE no G HUB: {total}");
    println!("Importados: {}", report.fresh.len());
    for p in &report.fresh {
        println!("  {} ({})", p.name, p.origin);
    }
    println!("Já iguais aos da biblioteca: {}", report.known);
    println!("Rejeitados: {}", report.rejected.len());
    for why in &report.rejected {
        println!("  {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(name: &str, boost: f64) -> MicPreset {
        let mut p = mic_presets::library().unwrap().remove(0);
        p.name = name.to_string();
        p.settings.hard_limiter.boost = boost;
        p
    }

    #[test]
    fn identical_presets_are_known_and_changed_or_new_ones_are_fresh() {
        let lib = vec![preset("AM", 14.0)];
        let found = vec![
            Ok(preset("am", 14.0)),
            Ok(preset("AM", 9.0)),
            Ok(preset("Novo", 3.0)),
            Ok(preset("Novo", 4.0)),
            Err("preset \"X\": quebrado".to_string()),
        ];
        let r = sort_out(&lib, found);
        assert_eq!(r.known, 1);
        let fresh: Vec<_> = r
            .fresh
            .iter()
            .map(|p| (p.name.as_str(), p.settings.hard_limiter.boost))
            .collect();
        assert_eq!(
            fresh,
            [("AM", 9.0), ("Novo", 4.0)],
            "o último de mesmo nome vale"
        );
        assert_eq!(r.rejected, ["preset \"X\": quebrado"]);
    }

    #[test]
    fn reads_the_data_table_without_changing_the_file() {
        let dir = std::env::temp_dir().join(format!("ressoa-ghub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.db");
        let doc = r#"{"cards":{"cards":[{"attribute":"BLUE_VOICE_2_SETTINGS","id":"i","name":"Meu",
            "blueVoice2Settings":{"settings":{"hardLimiter":{"enabled":true,"boost":5}}}}]}}"#;
        {
            let db = Connection::open(&file).unwrap();
            db.execute(
                "CREATE TABLE data(_id INTEGER PRIMARY KEY, file BLOB NOT NULL)",
                [],
            )
            .unwrap();
            db.execute("INSERT INTO data(file) VALUES (?1)", [doc.as_bytes()])
                .unwrap();
            db.execute("INSERT INTO data(file) VALUES (?1)", [doc])
                .unwrap();
        }
        let before = std::fs::read(&file).unwrap();
        let docs = read_documents(&file).unwrap();
        assert_eq!(docs, [doc, doc]);
        let found = from_ghub_document(&docs[0]).unwrap();
        assert_eq!(found[0].as_ref().unwrap().name, "Meu");
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(read_documents(&dir.join("não-existe.db")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
