//! Configuration commands: `set`, `preset`, `mic-preset`, `output` and `import`. Owner: supervisor/CLI task.
//! Every command loads `config.toml`, changes it and saves it through `ressoa_config::store` (validated, atomic);
//! the running engine picks the change up by watching the file.

use crate::cli::io_text;
use crate::ghub_import;
use ressoa_config::import::{self, MAX_JSON_BYTES};
use ressoa_config::mic_presets::{self, MicPreset};
use ressoa_config::presets::{self, Library};
use ressoa_config::{paths, store, ChannelId, Config};
use ressoa_win::devices::{self, Endpoint, Flow};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use toml::Value;

/// Runs the configuration command `cmd`; `None` when `cmd` (or its argument list) is not one of them.
pub fn dispatch(cmd: &str, args: &[&str]) -> Option<Result<(), String>> {
    Some(match (cmd, args) {
        ("set", [path, value]) => set(path, value),
        ("preset", [channel, name @ ..]) if !name.is_empty() => preset(channel, &name.join(" ")),
        ("mic-preset", []) => mic_preset_list(),
        ("mic-preset", ["importar-ghub"]) => ghub_import::run(),
        ("mic-preset", name @ [_, ..]) => mic_preset(&name.join(" ")),
        ("output", query @ [_, ..]) => output(&query.join(" ")),
        ("import", [file]) => import(file),
        _ => return None,
    })
}

/// `set <caminho> <valor>`: `path` is dotted, e.g. `channels.game.sound.bass_db` or `channels.game.sound.eq.0.gain_db`.
fn set(path: &str, raw: &str) -> Result<(), String> {
    let updated = with_value(&load_config(), path, raw)?;
    save_config(&updated)?;
    println!("{path} = {raw}");
    Ok(())
}

/// `preset <canal> <nome>`: copies the preset's sound into the channel.
fn preset(channel: &str, name: &str) -> Result<(), String> {
    let id = parse_channel(channel).ok_or_else(|| {
        format!("canal desconhecido: \"{channel}\" (use game, chat, media ou aux)")
    })?;
    let library = Library::load(&paths::assets_dir(), &paths::user_presets_file());
    let found = library
        .find(id, name)
        .or_else(|| {
            library
                .for_channel(id)
                .find(|p| p.name.eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| format!("preset \"{name}\" não encontrado no canal {}", id.label()))?;
    let mut cfg = load_config();
    presets::apply(found, cfg.channels.get_mut(id));
    save_config(&cfg)?;
    println!(
        "Preset \"{}\" aplicado ao canal {}.",
        found.name,
        id.label()
    );
    Ok(())
}

/// `mic-preset`: lists the microphone presets, marking the one in use.
fn mic_preset_list() -> Result<(), String> {
    let library = mic_presets::library_with_user(&paths::user_presets_file())?;
    let cfg = load_config();
    println!(
        "{}",
        describe_mic_presets(&library, cfg.input.voice_preset.as_deref())
    );
    Ok(())
}

fn describe_mic_presets(library: &[MicPreset], current: Option<&str>) -> String {
    let lines = library.iter().map(|p| {
        let mark = if current == Some(p.name.as_str()) {
            '*'
        } else {
            ' '
        };
        format!("{mark} {}: {} [{}]", p.name, p.author, p.origin)
    });
    let head = format!("Presets de microfone: {} (* = em uso)", library.len());
    std::iter::once(head)
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `mic-preset <nome>`: copies the preset's voice chain into `input.voice` and switches it on.
fn mic_preset(name: &str) -> Result<(), String> {
    let library = mic_presets::library_with_user(&paths::user_presets_file())?;
    let found = mic_presets::find(&library, name)?;
    let mut cfg = load_config();
    mic_presets::apply(found, &mut cfg.input);
    save_config(&cfg)?;
    println!(
        "Preset de microfone \"{}\" aplicado ({}).",
        found.name, found.origin
    );
    if !cfg.input.enabled {
        println!("Aviso: o microfone de passagem está desligado (input.enabled = false); ligue-o para ouvir o efeito.");
    }
    Ok(())
}

/// `output <id ou nome>`: makes that physical render device the first choice of `output.priority`.
fn output(query: &str) -> Result<(), String> {
    let _ = ressoa_win::com::init_mta();
    let physical: Vec<Endpoint> = devices::list(Flow::Render)
        .map_err(|e| format!("falha ao listar os dispositivos de saída: {e}"))?
        .into_iter()
        .filter(|e| !e.is_virtual())
        .collect();
    let chosen = choose_endpoint(&physical, query)?;
    let mut cfg = load_config();
    cfg.output.priority = promote(&cfg.output.priority, &chosen.id);
    save_config(&cfg)?;
    println!("Saída preferida: {}", chosen.name);
    Ok(())
}

/// `import <configs.json>`: Sonar presets into the user's `presets.toml`, with a report.
fn import(file: &str) -> Result<(), String> {
    let mut json = String::new();
    // One byte over the limit is enough for `from_sonar_json` to refuse the file without reading all of it.
    fs::File::open(file)
        .and_then(|f| f.take(MAX_JSON_BYTES as u64 + 1).read_to_string(&mut json))
        .map_err(|e| format!("não foi possível ler {file}: {}", io_text(&e)))?;
    let report = import::from_sonar_json(&json, &load_images())?;
    println!(
        "Importando {} presets, isso leva alguns segundos...",
        report.presets.len()
    );
    let user_file = paths::user_presets_file();
    let mut rejected = report.rejected;
    let mut saved = 0usize;
    for p in report.presets {
        let name = p.name.clone();
        match presets::save_user_preset(&user_file, p) {
            Ok(()) => saved += 1,
            Err(e) => rejected.push((name, e.to_string())),
        }
    }
    println!("Presets importados: {saved}");
    println!("Presets de microfone descartados: {}", report.skipped_mic);
    println!("Presets rejeitados: {}", rejected.len());
    for (name, reason) in &rejected {
        println!("  {name}: {reason}");
    }
    Ok(())
}

fn load_config() -> Config {
    let loaded = store::load(&paths::config_file());
    if let Some(w) = loaded.warning {
        eprintln!("ressoa: {w}");
    }
    loaded.config
}

fn save_config(cfg: &Config) -> Result<(), String> {
    store::save(&paths::config_file(), cfg).map_err(|e| format!("configuração não gravada: {e}"))
}

/// Preset name to image (`steam:<appid>`), from the built-in library; names without an image are left out.
fn load_images() -> HashMap<String, String> {
    images_in(&paths::assets_dir())
}

/// The images of `<assets>/presets.toml` by preset name. No user file is read (an empty path counts as missing),
/// so a user preset that shadows a built-in one does not hide its image.
fn images_in(assets: &Path) -> HashMap<String, String> {
    Library::load(assets, Path::new(""))
        .presets
        .into_iter()
        .filter(|p| !p.image.is_empty())
        .map(|p| (p.name, p.image))
        .collect()
}

fn parse_channel(text: &str) -> Option<ChannelId> {
    ChannelId::ALL.into_iter().find(|c| {
        format!("{c:?}").eq_ignore_ascii_case(text) || c.label().eq_ignore_ascii_case(text)
    })
}

/// Exact id first; otherwise a name that contains `query` (ignoring case) and identifies one device.
fn choose_endpoint<'a>(list: &'a [Endpoint], query: &str) -> Result<&'a Endpoint, String> {
    if let Some(e) = list.iter().find(|e| e.id == query) {
        return Ok(e);
    }
    let needle = query.to_lowercase();
    let hits: Vec<&Endpoint> = list
        .iter()
        .filter(|e| e.name.to_lowercase().contains(&needle))
        .collect();
    match hits.as_slice() {
        [one] => Ok(one),
        [] => Err(format!(
            "nenhum dispositivo de saída com \"{query}\". Disponíveis: {}",
            names(list.iter())
        )),
        many => Err(format!(
            "\"{query}\" combina com vários dispositivos: {}",
            names(many.iter().copied())
        )),
    }
}

fn names<'a>(list: impl Iterator<Item = &'a Endpoint>) -> String {
    list.map(|e| e.name.as_str()).collect::<Vec<_>>().join("; ")
}

/// `id` first, the remaining ids in their old order.
fn promote(priority: &[String], id: &str) -> Vec<String> {
    std::iter::once(id.to_string())
        .chain(priority.iter().filter(|p| *p != id).cloned())
        .collect()
}

/// A copy of `cfg` with the value at the dotted `path` replaced by `raw`, read in the type that value already has.
fn with_value(cfg: &Config, path: &str, raw: &str) -> Result<Config, String> {
    let mut root = Value::try_from(cfg).map_err(|e| e.to_string())?;
    let leaf = path
        .split('.')
        .try_fold(&mut root, |node, key| child(node, key))?;
    *leaf = typed_like(leaf, raw)?;
    root.try_into()
        .map_err(|e| format!("valor inválido para \"{path}\": {e}"))
}

fn child<'a>(node: &'a mut Value, key: &str) -> Result<&'a mut Value, String> {
    let found = match node {
        Value::Table(table) => table.get_mut(key),
        Value::Array(items) => key.parse::<usize>().ok().and_then(|i| items.get_mut(i)),
        _ => None,
    };
    found.ok_or_else(|| format!("caminho inexistente: \"{key}\""))
}

fn typed_like(existing: &Value, raw: &str) -> Result<Value, String> {
    let bad = |what: &str| format!("\"{raw}\" não é {what}");
    Ok(match existing {
        Value::Boolean(_) => Value::Boolean(
            parse_bool(raw).ok_or_else(|| bad("verdadeiro ou falso (true, false, sim, não)"))?,
        ),
        Value::Integer(_) => Value::Integer(raw.parse().map_err(|_| bad("um número inteiro"))?),
        Value::Float(_) => Value::Float(
            raw.replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .ok_or_else(|| bad("um número"))?,
        ),
        Value::String(_) => Value::String(raw.to_string()),
        // Lists of ids (`output.priority`, `input.priority`): comma separated, empty clears the list.
        Value::Array(items) if items.iter().all(Value::is_str) => Value::Array(
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.to_string()))
                .collect(),
        ),
        _ => return Err("o caminho aponta para uma seção, não para um valor".to_string()),
    })
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.to_lowercase().as_str() {
        "true" | "sim" | "1" => Some(true),
        "false" | "nao" | "não" | "0" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ressoa_config::validate::validate;

    fn set_ok(path: &str, raw: &str) -> Config {
        with_value(&Config::default(), path, raw).unwrap()
    }

    #[test]
    fn floats_accept_integers_and_a_decimal_comma() {
        assert_eq!(
            set_ok("channels.game.sound.bass_db", "3")
                .channels
                .game
                .sound
                .bass_db,
            3.0
        );
        assert_eq!(set_ok("chatmix.balance", "-0,5").chatmix.balance, -0.5);
        assert_eq!(set_ok("chatmix.balance", "0.25").chatmix.balance, 0.25);
    }

    #[test]
    fn bools_strings_and_lists_keep_their_type() {
        assert!(!set_ok("output.exclusive", "false").output.exclusive);
        assert!(!set_ok("output.exclusive", "não").output.exclusive);
        assert!(set_ok("output.exclusive", "SIM").output.exclusive);
        assert_eq!(
            set_ok("channels.game.preset", "Valorant")
                .channels
                .game
                .preset,
            "Valorant"
        );
        assert_eq!(
            set_ok("output.priority", "a, b,,c").output.priority,
            ["a", "b", "c"]
        );
        assert!(set_ok("input.priority", "").input.priority.is_empty());
    }

    #[test]
    fn spatial_flags_are_settable_by_path() {
        assert!(
            set_ok("output.spatial.surround", "true")
                .output
                .spatial
                .surround
        );
        assert!(
            set_ok("output.spatial.super_stereo", "sim")
                .output
                .spatial
                .super_stereo
        );
        let off = set_ok("output.spatial.surround", "false");
        assert!(!off.output.spatial.surround && !off.output.spatial.super_stereo);
        assert!(with_value(&Config::default(), "output.spatial.surround", "talvez").is_err());
        assert!(with_value(&Config::default(), "output.spatial.hrtf", "x").is_err());
    }

    #[test]
    fn array_elements_are_reached_by_index() {
        assert_eq!(
            set_ok("channels.chat.sound.eq.2.gain_db", "4.5")
                .channels
                .chat
                .sound
                .eq[2]
                .gain_db,
            4.5
        );
        assert_eq!(
            set_ok("channels.chat.sound.eq.0.kind", "highPass")
                .channels
                .chat
                .sound
                .eq[0]
                .kind,
            ressoa_config::FilterKind::HighPass
        );
    }

    #[test]
    fn bad_paths_and_values_are_refused() {
        let cfg = Config::default();
        for (path, raw) in [
            ("channels.game.sound.nope", "1"),
            ("channels.nope.sound.bass_db", "1"),
            ("channels.game.sound.eq.99.gain_db", "1"),
            ("channels.game.sound.eq.x.gain_db", "1"),
            ("chatmix.balance.deeper", "1"),
            ("chatmix", "1"),
            ("chatmix.balance", "muito"),
            ("chatmix.balance", "nan"),
            ("output.exclusive", "talvez"),
            ("version", "1.5"),
            ("channels.game.sound.eq.0.kind", "bogus"),
        ] {
            assert!(with_value(&cfg, path, raw).is_err(), "{path} = {raw}");
        }
    }

    #[test]
    fn out_of_range_values_pass_here_and_fail_validation() {
        let cfg = set_ok("chatmix.balance", "5");
        assert!(validate(&cfg).is_err());
    }

    #[test]
    fn channel_names_in_english_or_portuguese() {
        assert_eq!(parse_channel("GAME"), Some(ChannelId::Game));
        assert_eq!(parse_channel("jogo"), Some(ChannelId::Game));
        assert_eq!(parse_channel("mídia"), Some(ChannelId::Media));
        assert_eq!(parse_channel("aux"), Some(ChannelId::Aux));
        assert_eq!(parse_channel("mic"), None);
    }

    #[test]
    fn mic_presets_are_listed_with_their_author_and_the_one_in_use_is_marked() {
        let library = mic_presets::library().unwrap();
        let text = describe_mic_presets(&library, Some("Bass Boost"));
        assert!(text.starts_with(&format!("Presets de microfone: {}", library.len())));
        assert!(
            text.contains("* Bass Boost: Logitech G HUB (preset de fábrica) [G HUB de fábrica]")
        );
        assert_eq!(text.lines().filter(|l| l.starts_with('*')).count(), 1);
        assert_eq!(text.lines().count(), library.len() + 1);
    }

    #[test]
    fn voice_settings_are_reachable_by_set_with_the_g_hub_names() {
        let c = set_ok("input.voice.noiseReduction.sensitivity", "12,5");
        assert_eq!(c.input.voice.noise_reduction.sensitivity, 12.5);
        let c = set_ok("input.voice.gatingCompressor.compressorEnabled", "true");
        assert!(c.input.voice.gating_compressor.compressor_enabled);
        assert!(validate(&set_ok("input.voice.deEsser.frequency", "0")).is_err());
    }

    fn endpoint(id: &str, name: &str) -> Endpoint {
        Endpoint {
            id: id.to_string(),
            name: name.to_string(),
            flow: Flow::Render,
            vad_role: None,
        }
    }

    #[test]
    fn output_is_found_by_id_or_by_a_unique_part_of_the_name() {
        let list = [
            endpoint("id1", "Headset (Arctis Nova)"),
            endpoint("id2", "Alto-falantes (Realtek)"),
            endpoint("id3", "Arctis Pro"),
        ];
        assert_eq!(
            choose_endpoint(&list, "id2").unwrap().name,
            "Alto-falantes (Realtek)"
        );
        assert_eq!(choose_endpoint(&list, "realtek").unwrap().id, "id2");
        assert!(choose_endpoint(&list, "arctis")
            .unwrap_err()
            .contains("vários"));
        assert!(choose_endpoint(&list, "hdmi")
            .unwrap_err()
            .contains("Disponíveis"));
    }

    #[test]
    fn the_chosen_output_goes_first_without_duplicates() {
        let old = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(promote(&old, "b"), ["b", "a", "c"]);
        assert_eq!(promote(&old, "z"), ["z", "a", "b", "c"]);
        assert_eq!(promote(&[], "z"), ["z"]);
    }

    #[test]
    fn images_come_from_the_built_in_library_by_preset_name() {
        let dir = std::env::temp_dir().join(format!("ressoa-images-{}", std::process::id()));
        let file = dir.join(presets::LIBRARY_FILE);
        let preset = |name: &str, image: &str| ressoa_config::Preset {
            name: name.into(),
            channel: ChannelId::Game,
            image: image.into(),
            game_ids: Vec::new(),
            sound: ressoa_config::Sound::flat(),
        };
        for p in [preset("Com capa", "steam:1921480"), preset("Sem capa", "")] {
            presets::save_user_preset(&file, p).unwrap();
        }
        let map = images_in(&dir);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(map.len(), 1);
        assert_eq!(map["Com capa"], "steam:1921480");
        assert!(images_in(&dir).is_empty(), "sem biblioteca, sem imagens");
    }
}
