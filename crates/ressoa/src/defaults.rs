//! Windows default endpoints: point them at the Sonar virtual endpoints and restore the user's physical
//! defaults (state kept in `%LOCALAPPDATA%\Ressoa\state.toml`, together with the original names of the virtual
//! endpoints, see `names`). Owner: supervisor/CLI task.
//!
//! The five default slots are handled as arrays in [`SLOTS`] order. `running` is an empty marker file that exists
//! from the moment the defaults are pointed until they are restored; only the supervisor reads it.

use crate::names;
use ressoa_config::{paths, store, ChannelId, Config};
use ressoa_win::devices::{self, Flow, Role};
use ressoa_win::{com, policy};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;

/// Windows slots in the order of `policy::Defaults`.
pub const SLOTS: [(Flow, Role); 5] = [
    (Flow::Render, Role::Console),
    (Flow::Render, Role::Multimedia),
    (Flow::Render, Role::Communications),
    (Flow::Capture, Role::Console),
    (Flow::Capture, Role::Communications),
];
const STATE_KEYS: [&str; 5] = [
    "render_console",
    "render_multimedia",
    "render_communications",
    "capture_console",
    "capture_communications",
];
/// Table of `state.toml` with the original name of each renamed endpoint, by endpoint id.
const NAMES_KEY: &str = "names";
/// The state file only holds a few ids and names; anything bigger is not ours.
const MAX_STATE_BYTES: u64 = 16 * 1024;

type Slots = [String; 5];
/// Per slot: the virtual endpoint to point at, `None` = the slot belongs to the physical device.
type Wanted = [Option<String>; 5];
/// Slots to change, each with its new id (`None` = nothing physical is available).
type Steps = Vec<(usize, Option<String>)>;

/// Content of `state.toml`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Physical defaults remembered for `restore`, in `SLOTS` order ("" = none).
    pub slots: Slots,
    /// Endpoint id to its `PKEY_Device_DeviceDesc` before Ressoa renamed it.
    pub names: BTreeMap<String, String>,
}

/// What the planner knows about this machine.
struct World {
    current: Slots,
    /// Physical defaults remembered in `state.toml`.
    saved: Slots,
    virtuals: HashSet<String>,
    /// Active physical endpoints.
    usable: HashSet<String>,
    /// `output.priority` / `input.priority` pick, for slots without a usable saved device.
    fallback: [Option<String>; 2],
}

/// The `running` marker exists: the defaults were pointed and not restored yet.
pub fn marker_present() -> bool {
    marker_file().exists()
}

/// Which of Game, Chat and the microphone relay are on. A change here changes where the defaults must point.
pub fn routing(cfg: &Config) -> [bool; 3] {
    [
        cfg.channels.game.enabled,
        cfg.channels.chat.enabled,
        cfg.input.enabled,
    ]
}

/// Save the current physical defaults (never a virtual endpoint) and point the defaults at the virtual
/// endpoints of the channels that are on: Game for console and multimedia render, Chat for communications render,
/// "Sonar - Microphone" capture for both capture roles. A slot whose channel is off goes back to its saved
/// physical device. Idempotent. Writes the `running` marker.
pub fn point_to_virtual(cfg: &Config) -> Result<(), String> {
    let _ = com::init_mta();
    let want = virtual_targets(cfg)?;
    let mut world = read_world(cfg)?;
    world.saved = remember(&world.saved, &world.current, &world.virtuals);
    save_state(&State {
        slots: world.saved.clone(),
        names: load_state().names,
    })?;
    fs::write(marker_file(), "")
        .map_err(|e| format!("falha ao gravar a marca de execução: {e}"))?;
    apply(plan(&world, &want)).map_err(|e| format!("falha ao apontar os padrões do Windows: {e}"))
}

/// Re-apply the saved physical defaults, give the virtual endpoints their original names back and delete the
/// `running` marker. Works with the engine dead.
/// Only slots that currently point at a virtual endpoint change, so a device the user picked meanwhile is kept.
/// The saved id wins when that device is active; otherwise `output.priority` / `input.priority` decide.
pub fn restore() -> Result<(), String> {
    let _ = com::init_mta();
    let cfg = store::load(&paths::config_file()).config;
    let names_left = names::restore(&load_state().names);
    apply(plan(&read_world(&cfg)?, &Wanted::default()))
        .map_err(|e| format!("falha ao restaurar os padrões do Windows: {e}"))?;
    // A name that could not be put back keeps its original in the state, for the next restore.
    if names_left.is_empty() {
        let _ = fs::remove_file(state_file());
    } else {
        let _ = save_state(&State {
            names: names_left,
            ..State::default()
        });
    }
    let _ = fs::remove_file(marker_file());
    Ok(())
}

fn err(e: windows::core::Error) -> String {
    e.to_string()
}

fn state_file() -> PathBuf {
    paths::data_dir().join("state.toml")
}

fn marker_file() -> PathBuf {
    paths::data_dir().join("running")
}

/// Where the five slots point now, in `SLOTS` order.
pub fn current_slots() -> Result<Slots, String> {
    let d = policy::read_defaults().map_err(err)?;
    Ok([
        d.render_console,
        d.render_multimedia,
        d.render_communications,
        d.capture_console,
        d.capture_communications,
    ])
}

fn read_world(cfg: &Config) -> Result<World, String> {
    let current = current_slots()?;
    let (virtuals, usable) = endpoint_ids()?;
    let fallback = [
        devices::pick_physical(Flow::Render, &cfg.output.priority).map_err(err)?,
        devices::pick_physical(Flow::Capture, &cfg.input.priority).map_err(err)?,
    ];
    Ok(World {
        current,
        saved: load_state().slots,
        virtuals,
        usable,
        fallback: fallback.map(|e| e.map(|e| e.id)),
    })
}

fn virtual_id(on: bool, flow: Flow, role: u32, label: &str) -> Result<Option<String>, String> {
    if !on {
        return Ok(None);
    }
    let found = devices::find_virtual(flow, role).map_err(err)?;
    found.map(|e| Some(e.id)).ok_or_else(|| {
        format!("endpoint virtual \"{label}\" não encontrado (driver da SteelSeries ausente?)")
    })
}

/// Virtual endpoint per slot for the channels that are on, in `SLOTS` order.
pub fn virtual_targets(cfg: &Config) -> Result<Wanted, String> {
    let [game, chat, mic] = routing(cfg);
    let game = virtual_id(game, Flow::Render, ChannelId::Game.vad_role(), "Game")?;
    let chat = virtual_id(chat, Flow::Render, ChannelId::Chat.vad_role(), "Chat")?;
    let mic = virtual_id(mic, Flow::Capture, devices::ROLE_MIC, "Microphone")?;
    Ok([game.clone(), game, chat, mic.clone(), mic])
}

/// Ids of the active SteelSeries virtual endpoints and of the active physical ones, both flows.
fn endpoint_ids() -> Result<(HashSet<String>, HashSet<String>), String> {
    let (mut virtuals, mut physical) = (HashSet::new(), HashSet::new());
    for flow in [Flow::Render, Flow::Capture] {
        for e in devices::list(flow).map_err(err)? {
            let bucket = if e.is_virtual() {
                &mut virtuals
            } else {
                &mut physical
            };
            bucket.insert(e.id);
        }
    }
    Ok((virtuals, physical))
}

/// The physical defaults to remember: the current one, or the previously saved one while the current is virtual.
/// A virtual id is never kept, even if an old state file holds one.
fn remember(saved: &Slots, current: &Slots, virtuals: &HashSet<String>) -> Slots {
    std::array::from_fn(|i| {
        let pick = if virtuals.contains(&current[i]) {
            &saved[i]
        } else {
            &current[i]
        };
        if virtuals.contains(pick) {
            String::new()
        } else {
            pick.clone()
        }
    })
}

/// Slots to change. A slot with a virtual target changes when it points elsewhere; a slot without one goes back to
/// a physical device only while it still points at a virtual endpoint (the saved device when it is still active,
/// else the configured fallback), so a device the user picked is kept.
fn plan(w: &World, want: &Wanted) -> Steps {
    (0..SLOTS.len())
        .filter_map(|i| match &want[i] {
            Some(id) => (w.current[i] != *id).then(|| (i, Some(id.clone()))),
            None => w
                .virtuals
                .contains(&w.current[i])
                .then(|| (i, w.physical_for(i))),
        })
        .collect()
}

impl World {
    fn physical_for(&self, slot: usize) -> Option<String> {
        if self.usable.contains(&self.saved[slot]) {
            Some(self.saved[slot].clone())
        } else {
            self.fallback[(slot >= 3) as usize].clone()
        }
    }
}

/// Runs every step (a failed one does not stop the others) and reports the first failure.
fn apply(steps: Steps) -> Result<(), String> {
    let mut failure = None;
    for (i, target) in steps {
        let (flow, role) = SLOTS[i];
        let done = target
            .ok_or_else(|| "nenhum dispositivo de áudio físico disponível".to_string())
            .and_then(|id| policy::set_default(&id, flow, role).map_err(err));
        if let Err(e) = done {
            failure.get_or_insert(e);
        }
    }
    failure.map_or(Ok(()), Err)
}

fn format_state(state: &State) -> String {
    let mut table = toml::Table::new();
    for (key, id) in STATE_KEYS
        .iter()
        .zip(&state.slots)
        .filter(|(_, id)| !id.is_empty())
    {
        table.insert((*key).to_string(), toml::Value::String(id.clone()));
    }
    if !state.names.is_empty() {
        let names = state
            .names
            .iter()
            .map(|(id, name)| (id.clone(), toml::Value::String(name.clone())))
            .collect();
        table.insert(NAMES_KEY.to_string(), toml::Value::Table(names));
    }
    table.to_string()
}

/// A missing, oversized or malformed file counts as empty (the fallback covers it).
pub fn load_state() -> State {
    let mut text = String::new();
    let read = fs::File::open(state_file())
        .and_then(|f| f.take(MAX_STATE_BYTES).read_to_string(&mut text));
    if read.is_err() {
        return State::default();
    }
    parse_state(&text)
}

fn parse_state(text: &str) -> State {
    let Ok(table) = text.parse::<toml::Table>() else {
        return State::default();
    };
    let text_of = |v: &toml::Value| v.as_str().map(str::to_string);
    let names = table.get(NAMES_KEY).and_then(toml::Value::as_table);
    State {
        slots: std::array::from_fn(|i| {
            table
                .get(STATE_KEYS[i])
                .and_then(text_of)
                .unwrap_or_default()
        }),
        names: names
            .into_iter()
            .flatten()
            .filter_map(|(id, name)| Some((id.clone(), text_of(name)?)))
            .collect(),
    }
}

/// Writes through a temporary file: the original endpoint names must not be lost to a torn write.
pub fn save_state(state: &State) -> Result<(), String> {
    let (file, tmp) = (state_file(), state_file().with_extension("toml.tmp"));
    fs::write(&tmp, format_state(state))
        .and_then(|()| fs::rename(&tmp, file))
        .map_err(|e| format!("falha ao gravar o estado dos padrões: {e}"))
}

/// The default the user picked and the engine sent back to a virtual endpoint (the guard, spec CA1) is the one
/// `restore` must give back, so it replaces the one saved for that slot.
pub fn remember_choice(slot: usize, id: &str) -> Result<(), String> {
    let mut state = load_state();
    state.slots[slot] = id.to_string();
    save_state(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: [&str; 5]) -> Slots {
        list.map(String::from)
    }

    fn set(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn current_physical_defaults_replace_the_saved_ones() {
        let saved = ids(["old", "old", "old", "oldmic", "oldmic"]);
        let current = ids(["hp", "hp", "spk", "mic", "mic"]);
        assert_eq!(remember(&saved, &current, &set(&[])), current);
    }

    #[test]
    fn a_virtual_current_default_keeps_the_saved_physical_one() {
        let virtuals = set(&["game", "chat", "vmic"]);
        let saved = ids(["hp", "hp", "spk", "mic", "mic"]);
        let current = ids(["game", "game", "chat", "vmic", "vmic"]);
        assert_eq!(remember(&saved, &current, &virtuals), saved);
    }

    #[test]
    fn the_state_never_holds_a_virtual_id() {
        let virtuals = set(&["game", "chat", "vmic"]);
        // Nothing saved yet and everything virtual: nothing to remember.
        let current = ids(["game", "game", "chat", "vmic", "vmic"]);
        assert_eq!(
            remember(&Slots::default(), &current, &virtuals),
            Slots::default()
        );
        // An old state file that holds a virtual id is cleaned, whatever the current default is.
        let dirty = ids(["game", "hp", "chat", "vmic", "mic"]);
        let clean = remember(&dirty, &current, &virtuals);
        assert!(clean.iter().all(|id| !virtuals.contains(id)));
        assert_eq!(clean[1], "hp");
        let clean = remember(&dirty, &ids(["hp", "hp", "spk", "mic", "mic"]), &virtuals);
        assert!(clean.iter().all(|id| !virtuals.contains(id)));
    }

    fn state_with(slots: [&str; 5], names: &[(&str, &str)]) -> State {
        State {
            slots: ids(slots),
            names: names
                .iter()
                .map(|(id, name)| (id.to_string(), name.to_string()))
                .collect(),
        }
    }

    #[test]
    fn state_file_round_trips_ids_and_original_names() {
        let state = state_with(
            [
                "{0.0.0.00000000}.{a-b}",
                "",
                "x",
                "",
                "{0.0.1.00000000}.{c}",
            ],
            &[
                ("{0.0.0.00000000}.{game}", "SteelSeries Sonar - Gaming"),
                ("{0.0.1.00000000}.{mic}", "Mic \"raro\" \\ com aspas"),
            ],
        );
        let text = format_state(&state);
        assert_eq!(text.lines().filter(|l| l.contains('=')).count(), 5);
        assert_eq!(parse_state(&text), state);
        let ids_only = state_with(["a", "", "", "", ""], &[]);
        assert!(!format_state(&ids_only).contains("names"));
        assert_eq!(parse_state(&format_state(&ids_only)), ids_only);
    }

    #[test]
    fn a_state_file_from_before_the_names_still_loads() {
        let old = "render_console = \"hp\"\ncapture_console = \"mic\"\n";
        assert_eq!(parse_state(old), state_with(["hp", "", "", "mic", ""], &[]));
    }

    #[test]
    fn unknown_keys_and_a_malformed_state_count_as_empty() {
        assert_eq!(
            parse_state("foo = \"x\"\nnames = 3\nrender_console = 7\n"),
            State::default()
        );
        assert_eq!(
            parse_state("lixo\nfoo = \"x\"\n\n= \"y\"\n"),
            State::default()
        );
        assert_eq!(parse_state(""), State::default());
    }

    fn world(current: [&str; 5], saved: [&str; 5]) -> World {
        World {
            current: ids(current),
            saved: ids(saved),
            virtuals: set(&["game", "chat", "vmic"]),
            usable: set(&["hp", "spk", "mic", "mic2"]),
            fallback: [Some("spk".to_string()), Some("mic2".to_string())],
        }
    }

    fn want(list: [Option<&str>; 5]) -> Wanted {
        list.map(|id| id.map(String::from))
    }

    fn step(slot: usize, id: &str) -> (usize, Option<String>) {
        (slot, Some(id.to_string()))
    }

    #[test]
    fn restore_changes_only_virtual_slots_and_prefers_the_saved_device() {
        let w = world(
            ["game", "spk", "chat", "vmic", "vmic"],
            ["hp", "hp", "gone", "mic", ""],
        );
        assert_eq!(
            plan(&w, &Wanted::default()),
            vec![
                step(0, "hp"),
                step(2, "spk"),
                step(3, "mic"),
                step(4, "mic2")
            ]
        );
    }

    #[test]
    fn restore_without_state_or_physical_device_reports_nothing_to_restore_to() {
        let mut w = world(["game", "hp", "hp", "mic", "mic"], ["", "", "", "", ""]);
        w.fallback = [None, None];
        assert_eq!(plan(&w, &Wanted::default()), vec![(0, None)]);
    }

    #[test]
    fn all_channels_on_point_every_slot_and_a_second_run_changes_nothing() {
        let on = want([
            Some("game"),
            Some("game"),
            Some("chat"),
            Some("vmic"),
            Some("vmic"),
        ]);
        let w = world(
            ["hp", "hp", "spk", "mic", "mic"],
            ["hp", "hp", "spk", "mic", "mic"],
        );
        assert_eq!(
            plan(&w, &on),
            vec![
                step(0, "game"),
                step(1, "game"),
                step(2, "chat"),
                step(3, "vmic"),
                step(4, "vmic")
            ]
        );
        let pointed = world(
            ["game", "game", "chat", "vmic", "vmic"],
            ["hp", "hp", "spk", "mic", "mic"],
        );
        assert!(plan(&pointed, &on).is_empty());
    }

    #[test]
    fn a_channel_that_is_off_gives_its_slots_back_to_the_saved_physical_device() {
        let saved = ["hp", "hp", "spk", "mic", "mic"];
        let pointed = world(["game", "game", "chat", "vmic", "vmic"], saved);
        let chat_off = want([Some("game"), Some("game"), None, Some("vmic"), Some("vmic")]);
        assert_eq!(plan(&pointed, &chat_off), vec![step(2, "spk")]);
        let input_off = want([Some("game"), Some("game"), Some("chat"), None, None]);
        assert_eq!(
            plan(&pointed, &input_off),
            vec![step(3, "mic"), step(4, "mic")]
        );
        let game_off = want([None, None, Some("chat"), Some("vmic"), Some("vmic")]);
        assert_eq!(
            plan(&pointed, &game_off),
            vec![step(0, "hp"), step(1, "hp")]
        );
    }

    #[test]
    fn an_off_channel_never_touches_a_physical_default_the_user_chose() {
        let w = world(["hp", "hp", "spk", "mic", "mic"], ["x", "x", "x", "x", "x"]);
        assert!(plan(&w, &Wanted::default()).is_empty());
    }

    #[test]
    fn routing_follows_the_enabled_flags() {
        let mut cfg = Config::default();
        assert_eq!(routing(&cfg), [true, true, true]);
        cfg.channels.chat.enabled = false;
        cfg.input.enabled = false;
        assert_eq!(routing(&cfg), [true, false, false]);
    }
}
