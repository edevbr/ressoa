//! Keeps the Windows defaults away from a device the engine holds (spec CA1). A headset open in exclusive mode
//! cannot be opened by any other app, so when Windows (or the user) makes it the default, the default goes back
//! to the virtual endpoint that plays through the engine into that same headset. The same holds for the physical
//! microphone behind the virtual one. Only a default that is exactly a held device is touched.
use crate::{defaults, log};
use ressoa_config::Config;
use ressoa_win::devices::{self, Flow, Role};
use ressoa_win::policy;

/// The virtual endpoints a default can go back to; `None` when that channel is off.
pub struct Virtuals<'a> {
    pub game: Option<&'a str>,
    pub chat: Option<&'a str>,
    pub mic: Option<&'a str>,
}

/// Where the default of `flow`/`role` must go when Windows made `new_default` the default: the virtual
/// endpoint when `new_default` is one of the devices `held` by the engine, else nowhere. Render console and
/// multimedia go to Game, communications to Chat (to Game while Chat is off, so the sound still plays), capture
/// to the virtual microphone.
pub fn redirect_for<'a>(
    flow: Flow,
    role: Role,
    new_default: &str,
    held: &[String],
    virt: &Virtuals<'a>,
) -> Option<&'a str> {
    if !held.iter().any(|id| id == new_default) {
        return None;
    }
    match (flow, role) {
        (Flow::Capture, _) => virt.mic,
        (Flow::Render, Role::Communications) => virt.chat.or(virt.game),
        (Flow::Render, _) => virt.game,
    }
}

/// Devices the engine holds: the output while it is open in exclusive mode (`output`), and the physical
/// microphone the relay reads while `input.exclusive` is on.
fn held_ids(cfg: &Config, output: Option<&str>) -> Result<Vec<String>, String> {
    let mut held: Vec<String> = output.map(str::to_string).into_iter().collect();
    if cfg.input.enabled && cfg.input.exclusive {
        let mic = devices::pick_physical(Flow::Capture, &cfg.input.priority)
            .map_err(|e| e.to_string())?;
        held.extend(mic.map(|m| m.id));
    }
    Ok(held)
}

fn role_text(role: Role) -> &'static str {
    match role {
        Role::Console => "Console",
        Role::Multimedia => "Multimídia",
        Role::Communications => "Comunicações",
    }
}

/// The `engine.log` line for a default that went back to a virtual endpoint, with its cause.
fn describe(flow: Flow, role: Role, from: &str, to: &str) -> String {
    let role = role_text(role);
    match flow {
        Flow::Render => format!("padrão do Windows apontava para {from} em uso exclusivo pelo Ressoa; devolvido para {to} ({role})"),
        Flow::Capture => format!("padrão de gravação do Windows apontava para {from}, que o Ressoa lê no microfone virtual; devolvido para {to} ({role})"),
    }
}

fn name_of(flow: Flow, id: &str) -> String {
    devices::list(flow)
        .ok()
        .and_then(|all| all.into_iter().find(|e| e.id == id))
        .map_or_else(|| id.to_string(), |e| e.name)
}

/// Sends one default back to `to`, logs why, and remembers `from` as the device `restore` gives back.
fn give_back(slot: usize, from: &str, to: &str) -> Result<(), String> {
    let (flow, role) = defaults::SLOTS[slot];
    policy::set_default(to, flow, role)
        .map_err(|e| format!("devolver o padrão do Windows ({}): {e}", role_text(role)))?;
    log::warn(&describe(
        flow,
        role,
        &name_of(flow, from),
        &name_of(flow, to),
    ));
    defaults::remember_choice(slot, from)
}

/// Checks the five defaults and sends back the ones that point at a held device. `output` is the output the
/// engine holds in exclusive mode (`None` when it is shared). A slot that fails does not stop the others and
/// the first failure is reported.
pub fn enforce(cfg: &Config, output: Option<&str>) -> Result<(), String> {
    let held = held_ids(cfg, output)?;
    if held.is_empty() {
        return Ok(());
    }
    let current = defaults::current_slots()?;
    // `virtual_targets` is in slot order: [game, game, chat, mic, mic].
    let wanted = defaults::virtual_targets(cfg)?;
    let virt = Virtuals {
        game: wanted[0].as_deref(),
        chat: wanted[2].as_deref(),
        mic: wanted[3].as_deref(),
    };
    let mut failure = None;
    for (slot, (flow, role)) in defaults::SLOTS.into_iter().enumerate() {
        let Some(to) = redirect_for(flow, role, &current[slot], &held, &virt) else {
            continue;
        };
        if let Err(e) = give_back(slot, &current[slot], to) {
            failure.get_or_insert(e);
        }
    }
    failure.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONE: &str = "{0.0.0.00000000}.{pro-x}";
    const MIC: &str = "{0.0.1.00000000}.{pro-x-mic}";
    const MONITOR: &str = "{0.0.0.00000000}.{monitor}";

    fn virt() -> Virtuals<'static> {
        Virtuals {
            game: Some("game"),
            chat: Some("chat"),
            mic: Some("vmic"),
        }
    }

    fn held() -> Vec<String> {
        vec![FONE.to_string(), MIC.to_string()]
    }

    fn go(
        flow: Flow,
        role: Role,
        new_default: &str,
        v: &Virtuals<'static>,
    ) -> Option<&'static str> {
        redirect_for(flow, role, new_default, &held(), v)
    }

    #[test]
    fn render_console_and_multimedia_go_to_game_and_communications_to_chat() {
        let v = virt();
        assert_eq!(go(Flow::Render, Role::Console, FONE, &v), Some("game"));
        assert_eq!(go(Flow::Render, Role::Multimedia, FONE, &v), Some("game"));
        assert_eq!(
            go(Flow::Render, Role::Communications, FONE, &v),
            Some("chat")
        );
    }

    #[test]
    fn the_held_microphone_goes_back_to_the_virtual_microphone_in_every_role() {
        let v = virt();
        assert_eq!(go(Flow::Capture, Role::Console, MIC, &v), Some("vmic"));
        assert_eq!(
            go(Flow::Capture, Role::Communications, MIC, &v),
            Some("vmic")
        );
        assert_eq!(go(Flow::Capture, Role::Multimedia, MIC, &v), Some("vmic"));
    }

    #[test]
    fn a_device_the_engine_does_not_hold_is_left_alone() {
        let v = virt();
        for role in [Role::Console, Role::Multimedia, Role::Communications] {
            assert_eq!(go(Flow::Render, role, MONITOR, &v), None);
            assert_eq!(go(Flow::Capture, role, "other-mic", &v), None);
            assert_eq!(
                go(Flow::Render, role, "game", &v),
                None,
                "a virtual default is already right"
            );
        }
        assert_eq!(
            redirect_for(Flow::Render, Role::Console, FONE, &[], &v),
            None
        );
    }

    #[test]
    fn the_held_id_is_matched_exactly() {
        let v = virt();
        assert_eq!(
            go(Flow::Render, Role::Console, "{0.0.0.00000000}.{pro-x}2", &v),
            None
        );
        assert_eq!(go(Flow::Render, Role::Console, "", &v), None);
    }

    #[test]
    fn a_channel_that_is_off_has_nowhere_to_go_except_chat_to_game() {
        let no_chat = Virtuals {
            chat: None,
            ..virt()
        };
        assert_eq!(
            go(Flow::Render, Role::Communications, FONE, &no_chat),
            Some("game")
        );
        let no_game = Virtuals {
            game: None,
            ..virt()
        };
        assert_eq!(go(Flow::Render, Role::Console, FONE, &no_game), None);
        assert_eq!(
            go(Flow::Render, Role::Communications, FONE, &no_game),
            Some("chat")
        );
        let none = Virtuals {
            game: None,
            chat: None,
            mic: None,
        };
        assert_eq!(go(Flow::Render, Role::Communications, FONE, &none), None);
        assert_eq!(go(Flow::Capture, Role::Console, MIC, &none), None);
    }

    #[test]
    fn the_log_line_says_what_was_held_and_where_it_went() {
        let line = describe(
            Flow::Render,
            Role::Console,
            "Speakers (PRO X 2 LIGHTSPEED)",
            "Ressoa: PRO X 2 LIGHTSPEED",
        );
        assert_eq!(
            line,
            "padrão do Windows apontava para Speakers (PRO X 2 LIGHTSPEED) em uso exclusivo pelo Ressoa; devolvido para Ressoa: PRO X 2 LIGHTSPEED (Console)"
        );
        let mic = describe(
            Flow::Capture,
            Role::Communications,
            "Microphone (PRO X 2)",
            "Ressoa: PRO X 2",
        );
        assert!(mic.starts_with("padrão de gravação do Windows apontava para Microphone (PRO X 2)"));
        assert!(mic.ends_with("devolvido para Ressoa: PRO X 2 (Comunicações)"));
    }
}
