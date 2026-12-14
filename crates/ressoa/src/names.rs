//! Names of the virtual endpoints (spec CA2): Windows shows them as `Ressoa: <fone>` (Jogo), `Ressoa Chat: <fone>`,
//! `Ressoa Mídia: <fone>`, `Ressoa Aux: <fone>` and `Ressoa: <microfone>`, following the headset and the microphone
//! in use. The original `PKEY_Device_DeviceDesc` of each endpoint is written to `state.toml` before its first
//! rename; `defaults::restore` (restore-defaults, uninstall, engine exit) puts it back.
use crate::defaults;
use ressoa_config::ChannelId;
use ressoa_win::devices::{self, Flow, ROLE_MIC};
use ressoa_win::policy;
use std::collections::BTreeMap;

const BRAND: &str = "Ressoa";

/// The name an endpoint (SteelSeries role on a flow) must have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub flow: Flow,
    pub role: u32,
    pub name: String,
}

/// An active virtual endpoint and the name Windows gives it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub id: String,
    pub flow: Flow,
    pub role: u32,
    pub desc: String,
}

/// What `sync` must do: originals to keep (before anything else) and endpoints to rename.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub remember: Vec<(String, String)>,
    pub rename: Vec<(String, String)>,
}

/// The device part of a friendly name: the text inside the outermost parentheses when there is one
/// ("Speakers (PRO X 2 LIGHTSPEED)" is "PRO X 2 LIGHTSPEED"), else the whole name.
pub fn short_name(friendly: &str) -> &str {
    let inner = friendly
        .find('(')
        .zip(friendly.rfind(')'))
        .filter(|(open, close)| open < close)
        .map(|(open, close)| friendly[open + 1..close].trim())
        .filter(|inner| !inner.is_empty());
    inner.unwrap_or(friendly.trim())
}

/// The names the virtual endpoints must have for the headset and the microphone in use (friendly names, as
/// Windows lists them). Without a microphone the microphone endpoint keeps its name.
pub fn virtual_names(fone: &str, mic: Option<&str>) -> Vec<Named> {
    let fone = short_name(fone);
    let channels = ChannelId::ALL.map(|id| {
        let brand = match id {
            ChannelId::Game => BRAND.to_string(),
            _ => format!("{BRAND} {}", id.label()),
        };
        (Flow::Render, id.vad_role(), brand, fone)
    });
    let mic = mic.map(|m| (Flow::Capture, ROLE_MIC, BRAND.to_string(), short_name(m)));
    channels
        .into_iter()
        .chain(mic)
        .filter(|(.., device)| !device.is_empty())
        .map(|(flow, role, brand, device)| Named {
            flow,
            role,
            name: format!("{brand}: {device}"),
        })
        .collect()
}

/// A name Ressoa gave ("Ressoa: ...", "Ressoa Chat: ...").
fn is_ours(desc: &str) -> bool {
    desc.strip_prefix(BRAND)
        .is_some_and(|rest| rest.starts_with([':', ' ']))
}

/// The SteelSeries driver's own name for a role: the original of an endpoint that is already renamed when the
/// state with its real original is gone.
fn driver_name(role: u32) -> &'static str {
    match role {
        1 => "SteelSeries Sonar - Chat",
        2 => "SteelSeries Sonar - Gaming",
        3 => "SteelSeries Sonar - Microphone",
        5 => "SteelSeries Sonar - Media",
        _ => "SteelSeries Sonar - Aux",
    }
}

/// Renames to make so the active endpoints match `wanted`, and the originals to save first: every endpoint
/// that has none saved yet, even one that already has its wanted name.
pub fn plan(wanted: &[Named], current: &[Current], saved: &BTreeMap<String, String>) -> Plan {
    let mut plan = Plan::default();
    for c in current {
        let Some(w) = wanted.iter().find(|w| w.flow == c.flow && w.role == c.role) else {
            continue;
        };
        if !saved.contains_key(&c.id) {
            let own = c.desc.is_empty() || is_ours(&c.desc);
            let original = if own { driver_name(c.role) } else { &c.desc };
            plan.remember.push((c.id.clone(), original.to_string()));
        }
        if c.desc != w.name {
            plan.rename.push((c.id.clone(), w.name.clone()));
        }
    }
    plan
}

/// The name to put back on an endpoint whose original is `original`. Only a name Ressoa gave is replaced, so a
/// name the user chose meanwhile is kept.
fn restore_target<'a>(current: &str, original: &'a str) -> Option<&'a str> {
    (is_ours(current) && current != original).then_some(original)
}

fn err(e: windows::core::Error) -> String {
    e.to_string()
}

fn read_current() -> Result<Vec<Current>, String> {
    let mut out = Vec::new();
    for flow in [Flow::Render, Flow::Capture] {
        for e in devices::list(flow).map_err(err)? {
            if let Some(role) = e.vad_role {
                let desc = devices::device_desc(&e.id).map_err(err)?;
                out.push(Current {
                    id: e.id,
                    flow,
                    role,
                    desc,
                });
            }
        }
    }
    Ok(out)
}

/// Rename the active virtual endpoints for the headset `fone` and the microphone `mic` (friendly names). The
/// originals reach `state.toml` before the first rename. Returns how many endpoints were renamed; a rename that
/// fails does not stop the others and the first failure is reported.
pub fn sync(fone: &str, mic: Option<&str>) -> Result<usize, String> {
    let mut state = defaults::load_state();
    let plan = plan(&virtual_names(fone, mic), &read_current()?, &state.names);
    if !plan.remember.is_empty() {
        state.names.extend(plan.remember);
        defaults::save_state(&state)?;
    }
    let mut failure = None;
    for (id, name) in &plan.rename {
        if let Err(e) = policy::set_device_desc(id, name) {
            failure.get_or_insert(format!("renomear o endpoint virtual para \"{name}\": {e}"));
        }
    }
    failure.map_or(Ok(plan.rename.len()), Err)
}

/// Give every renamed endpoint its original name back. Returns the ones that could not be restored (an endpoint
/// that no longer exists has nothing to restore).
pub fn restore(saved: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    saved
        .iter()
        .filter(|(id, original)| put_back(id, original).is_err())
        .map(|(id, original)| (id.clone(), original.clone()))
        .collect()
}

fn put_back(id: &str, original: &str) -> Result<(), String> {
    let Ok(current) = devices::device_desc(id) else {
        return Ok(());
    };
    match restore_target(&current, original) {
        Some(name) => policy::set_device_desc(id, name).map_err(err),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const GAME: &str = "{0.0.0.00000000}.{game}";
    const CHAT: &str = "{0.0.0.00000000}.{chat}";
    const MEDIA: &str = "{0.0.0.00000000}.{media}";
    const MIC: &str = "{0.0.1.00000000}.{mic}";
    const FONE: &str = "Speakers (PRO X 2 LIGHTSPEED)";
    const MIC_NAME: &str = "Microphone (PRO X 2 LIGHTSPEED)";

    fn name_of(wanted: &[Named], flow: Flow, role: u32) -> Option<&str> {
        wanted
            .iter()
            .find(|w| w.flow == flow && w.role == role)
            .map(|w| w.name.as_str())
    }

    #[test]
    fn the_device_part_is_the_text_in_parentheses() {
        assert_eq!(
            short_name("Speakers (PRO X 2 LIGHTSPEED)"),
            "PRO X 2 LIGHTSPEED"
        );
        assert_eq!(
            short_name("Speakers (Realtek(R) Audio)"),
            "Realtek(R) Audio"
        );
        assert_eq!(short_name("  Headphones  "), "Headphones");
        assert_eq!(short_name("Fone ( )"), "Fone ( )");
        assert_eq!(short_name("Fone )x("), "Fone )x(");
        assert_eq!(short_name(""), "");
    }

    #[test]
    fn names_follow_the_pattern_of_the_spec() {
        let w = virtual_names(FONE, Some(MIC_NAME));
        assert_eq!(w.len(), 5);
        assert_eq!(
            name_of(&w, Flow::Render, 2),
            Some("Ressoa: PRO X 2 LIGHTSPEED")
        );
        assert_eq!(
            name_of(&w, Flow::Render, 1),
            Some("Ressoa Chat: PRO X 2 LIGHTSPEED")
        );
        assert_eq!(
            name_of(&w, Flow::Render, 5),
            Some("Ressoa Mídia: PRO X 2 LIGHTSPEED")
        );
        assert_eq!(
            name_of(&w, Flow::Render, 6),
            Some("Ressoa Aux: PRO X 2 LIGHTSPEED")
        );
        assert_eq!(
            name_of(&w, Flow::Capture, 3),
            Some("Ressoa: PRO X 2 LIGHTSPEED")
        );
        // The render side of the microphone loop is never named: two "Ressoa: ..." in one list would confuse.
        assert_eq!(name_of(&w, Flow::Render, 3), None);
    }

    #[test]
    fn without_a_microphone_or_a_name_those_endpoints_are_left_alone() {
        let w = virtual_names("Headphones", None);
        assert_eq!(w.len(), 4);
        assert_eq!(name_of(&w, Flow::Render, 2), Some("Ressoa: Headphones"));
        assert!(virtual_names("", Some("")).is_empty());
    }

    fn current(id: &str, flow: Flow, role: u32, desc: &str) -> Current {
        Current {
            id: id.to_string(),
            flow,
            role,
            desc: desc.to_string(),
        }
    }

    /// The system as the driver installed it.
    fn system() -> Vec<Current> {
        vec![
            current(GAME, Flow::Render, 2, "SteelSeries Sonar - Gaming"),
            current(CHAT, Flow::Render, 1, "SteelSeries Sonar - Chat"),
            current(MEDIA, Flow::Render, 5, "SteelSeries Sonar - Media"),
            current(MIC, Flow::Capture, 3, "SteelSeries Sonar - Microphone"),
            current(
                "{0.0.0.00000000}.{stream}",
                Flow::Render,
                4,
                "SteelSeries Sonar - Stream",
            ),
        ]
    }

    /// What Windows holds, by endpoint id, after the plan is carried out (as `sync` does).
    struct Fake {
        descs: HashMap<String, String>,
        state: BTreeMap<String, String>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                descs: system().into_iter().map(|c| (c.id, c.desc)).collect(),
                state: BTreeMap::new(),
            }
        }

        fn seen(&self) -> Vec<Current> {
            system()
                .into_iter()
                .map(|c| Current {
                    desc: self.descs[&c.id].clone(),
                    ..c
                })
                .collect()
        }

        fn sync(&mut self, fone: &str, mic: Option<&str>) -> Plan {
            let plan = plan(&virtual_names(fone, mic), &self.seen(), &self.state);
            self.state.extend(plan.remember.clone());
            for (id, name) in &plan.rename {
                self.descs.insert(id.clone(), name.clone());
            }
            plan
        }

        fn restore(&mut self) {
            for (id, original) in &self.state {
                let now = self.descs[id].clone();
                if let Some(name) = restore_target(&now, original) {
                    self.descs.insert(id.clone(), name.to_string());
                }
            }
        }
    }

    #[test]
    fn the_first_sync_keeps_every_original_and_renames_what_the_pattern_covers() {
        let mut sys = Fake::new();
        let first = sys.sync(FONE, Some(MIC_NAME));
        assert_eq!(
            first.remember.len(),
            4,
            "Stream is not named, so it is not remembered"
        );
        assert_eq!(sys.state[GAME], "SteelSeries Sonar - Gaming");
        assert_eq!(sys.state[MIC], "SteelSeries Sonar - Microphone");
        assert_eq!(sys.descs[GAME], "Ressoa: PRO X 2 LIGHTSPEED");
        assert_eq!(sys.descs[CHAT], "Ressoa Chat: PRO X 2 LIGHTSPEED");
        assert_eq!(sys.descs[MIC], "Ressoa: PRO X 2 LIGHTSPEED");
        assert_eq!(
            sys.descs["{0.0.0.00000000}.{stream}"],
            "SteelSeries Sonar - Stream"
        );
        assert_eq!(
            sys.sync(FONE, Some(MIC_NAME)),
            Plan::default(),
            "a second pass changes nothing"
        );
    }

    #[test]
    fn a_new_headset_renames_again_and_keeps_the_first_originals() {
        let mut sys = Fake::new();
        sys.sync(FONE, Some(MIC_NAME));
        let kept = sys.state.clone();
        let plan = sys.sync("Headphones (HyperX Cloud)", Some(MIC_NAME));
        assert!(plan.remember.is_empty());
        assert_eq!(plan.rename.len(), 3, "the microphone name did not change");
        assert_eq!(sys.descs[GAME], "Ressoa: HyperX Cloud");
        assert_eq!(
            sys.state, kept,
            "an original is never overwritten by one of our names"
        );
    }

    #[test]
    fn restore_gives_the_original_names_back() {
        let mut sys = Fake::new();
        sys.sync(FONE, Some(MIC_NAME));
        sys.sync("Headphones (HyperX Cloud)", Some("Mic (HyperX Cloud)"));
        sys.restore();
        let after: Vec<Current> = sys.seen();
        assert_eq!(after, system());
    }

    #[test]
    fn a_name_the_user_chose_meanwhile_survives_the_restore() {
        let mut sys = Fake::new();
        sys.sync(FONE, None);
        sys.descs.insert(GAME.to_string(), "Meu jogo".to_string());
        sys.restore();
        assert_eq!(sys.descs[GAME], "Meu jogo");
        assert_eq!(sys.descs[CHAT], "SteelSeries Sonar - Chat");
        assert_eq!(restore_target("Ressoa: X", "Original"), Some("Original"));
        assert_eq!(restore_target("Original", "Original"), None);
    }

    #[test]
    fn a_lost_state_never_turns_our_name_into_an_original() {
        let mut sys = Fake::new();
        sys.sync(FONE, Some(MIC_NAME));
        sys.state.clear();
        // Already renamed, nothing saved: the driver's own names are remembered, even for a name that is right.
        let plan = sys.sync(FONE, Some(MIC_NAME));
        assert!(plan.rename.is_empty());
        assert_eq!(sys.state[GAME], "SteelSeries Sonar - Gaming");
        assert_eq!(sys.state[MEDIA], "SteelSeries Sonar - Media");
        sys.restore();
        assert_eq!(sys.seen(), system());
    }

    #[test]
    fn a_name_that_is_ours_is_told_apart_from_the_user_s() {
        assert!(is_ours("Ressoa: PRO X"));
        assert!(is_ours("Ressoa Chat: PRO X"));
        assert!(!is_ours("Ressoar"));
        assert!(!is_ours("SteelSeries Sonar - Gaming"));
        assert!(!is_ours(""));
    }
}
