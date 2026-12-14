//! Argumentos de linha de comando do `ressoa-ui`: `--aba mixer|equalizador|presets|dispositivos` abre a janela já
//! nessa tela (atalho) e `--sem-foco` abre a janela sem pegar o foco do teclado. Qualquer outro argumento é ignorado.

use crate::app::Tab;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub tab: Option<Tab>,
    pub no_focus: bool,
}

fn parse_tab(text: &str) -> Option<Tab> {
    match text.to_lowercase().as_str() {
        "mixer" => Some(Tab::Mixer),
        "equalizador" => Some(Tab::Equalizer),
        "presets" => Some(Tab::Presets),
        "dispositivos" => Some(Tab::Devices),
        _ => None,
    }
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Args {
    let mut out = Args::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--sem-foco" => out.no_focus = true,
            "--aba" => out.tab = it.next().and_then(|v| parse_tab(&v)).or(out.tab),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Args {
        parse(list.iter().map(ToString::to_string))
    }

    #[test]
    fn every_tab_name_is_accepted_in_any_case() {
        assert_eq!(args(&["--aba", "mixer"]).tab, Some(Tab::Mixer));
        assert_eq!(args(&["--aba", "Equalizador"]).tab, Some(Tab::Equalizer));
        assert_eq!(args(&["--aba", "PRESETS"]).tab, Some(Tab::Presets));
        assert_eq!(args(&["--aba", "dispositivos"]).tab, Some(Tab::Devices));
    }

    #[test]
    fn no_focus_flag_is_read_with_or_without_a_tab() {
        assert!(args(&["--sem-foco"]).no_focus);
        let both = args(&["--sem-foco", "--aba", "presets"]);
        assert!(both.no_focus && both.tab == Some(Tab::Presets));
    }

    #[test]
    fn invalid_and_unknown_arguments_are_ignored() {
        assert_eq!(args(&[]), Args::default());
        assert_eq!(args(&["--aba", "nada", "--qualquer", "x"]), Args::default());
        assert_eq!(args(&["--aba"]), Args::default());
    }
}
