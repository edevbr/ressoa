//! Generates `assets/presets.toml` from the Sonar data kept in the repo.
//!
//! Inputs (relative to the repo root):
//! - `tests/data/configs.json`: the Sonar API `configs` array (required).
//! - `tests/data/game_ids.json`: `{"Nome do Preset": ["7_valorant", ...]}`, made by `scripts/export_game_ids.py`
//!   from the Sonar database (optional; the API JSON has no game ids).
//! - `tests/data/steam_appids.json`: `{"Nome do Preset": 1921480}`, the Steam appid of the game's cover; the preset gets
//!   `image = "steam:<appid>"` and the UI downloads the cover when it needs it (optional; no entry, no image).
//!
//! Run: `cargo run -p ressoa-config --example gen_presets`

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use ressoa_config::import::{from_sonar_json, ImportReport};
use ressoa_config::{ChannelId, Preset, PresetLibrary};

const HEADER: &str =
    "# Gerado por crates/ressoa-config/examples/gen_presets.rs a partir dos presets do Sonar.\n\
                      # Não edite à mão: rode o exemplo de novo.\n\n";

fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .unwrap_or(manifest)
        .to_path_buf()
}

/// Reads `path` as text; a missing optional file is `None`.
fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Preset name to `steam:<appid>`, from `tests/data/steam_appids.json`.
fn load_images(root: &Path) -> Result<HashMap<String, String>, String> {
    let path = root.join("tests").join("data").join("steam_appids.json");
    let Some(text) = read_optional(&path)? else {
        return Ok(HashMap::new());
    };
    let appids: HashMap<String, u32> =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(appids
        .into_iter()
        .map(|(name, appid)| (name, format!("steam:{appid}")))
        .collect())
}

fn load_game_ids(root: &Path) -> Result<HashMap<String, Vec<String>>, String> {
    let path = root.join("tests").join("data").join("game_ids.json");
    let Some(text) = read_optional(&path)? else {
        return Ok(HashMap::new());
    };
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn sort_key(p: &Preset) -> (ChannelId, String, String) {
    (p.channel, p.name.to_lowercase(), p.name.clone())
}

fn print_counts(presets: &[Preset]) {
    for ch in ChannelId::ALL {
        let of_channel: Vec<&Preset> = presets.iter().filter(|p| p.channel == ch).collect();
        let with_image = of_channel.iter().filter(|p| !p.image.is_empty()).count();
        let with_ids = of_channel.iter().filter(|p| !p.game_ids.is_empty()).count();
        println!(
            "{:?}: {} presets, {with_image} com imagem, {with_ids} com game_ids",
            ch,
            of_channel.len()
        );
    }
    println!("total: {} presets", presets.len());
}

/// Reads the inputs, imports the Sonar presets, fills `game_ids` and sorts by channel and name.
fn build(root: &Path) -> Result<(ImportReport, usize), String> {
    let json_path = root.join("tests").join("data").join("configs.json");
    let json =
        fs::read_to_string(&json_path).map_err(|e| format!("{}: {e}", json_path.display()))?;
    let mut report = from_sonar_json(&json, &load_images(root)?)?;
    let game_ids = load_game_ids(root)?;
    for p in report
        .presets
        .iter_mut()
        .filter(|p| p.channel == ChannelId::Game)
    {
        if let Some(ids) = game_ids.get(&p.name) {
            p.game_ids.clone_from(ids);
        }
    }
    report.presets.sort_by_key(sort_key);
    let unmatched = unmatched_ids(&game_ids, &report.presets);
    Ok((report, unmatched))
}

fn write_library(root: &Path, presets: &[Preset]) -> Result<PathBuf, String> {
    let library = PresetLibrary {
        preset: presets.to_vec(),
    };
    let body = toml::to_string_pretty(&library).map_err(|e| e.to_string())?;
    let out = root.join("assets").join("presets.toml");
    fs::create_dir_all(root.join("assets")).map_err(|e| e.to_string())?;
    fs::write(&out, format!("{HEADER}{body}")).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(out)
}

fn print_report(report: &ImportReport, unmatched: usize) {
    print_counts(&report.presets);
    println!("descartados do microfone: {}", report.skipped_mic);
    println!("rejeitados: {}", report.rejected.len());
    for (name, reason) in &report.rejected {
        println!("  {name}: {reason}");
    }
    println!("game_ids sem preset correspondente: {unmatched}");
}

fn run() -> Result<(), String> {
    let root = repo_root();
    let (report, unmatched) = build(&root)?;
    let out = write_library(&root, &report.presets)?;
    print_report(&report, unmatched);
    println!("gravado em {}", out.display());
    Ok(())
}

fn unmatched_ids(game_ids: &HashMap<String, Vec<String>>, presets: &[Preset]) -> usize {
    game_ids
        .keys()
        .filter(|name| {
            !presets
                .iter()
                .any(|p| p.channel == ChannelId::Game && &p.name == *name)
        })
        .count()
}

fn main() {
    if let Err(e) = run() {
        eprintln!("erro: {e}");
        std::process::exit(1);
    }
}
