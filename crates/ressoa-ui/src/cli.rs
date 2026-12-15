//! Argumentos de linha de comando do `ressoa-ui`: `--gaveta equalizador|presets|voz|fones|apps` abre a janela já com essa
//! gaveta aberta (atalho) e `--sem-foco` abre a janela sem pegar o foco do teclado. Qualquer outro argumento é ignorado.

use crate::app::Drawer;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub drawer: Option<Drawer>,
    pub no_focus: bool,
}

fn parse_drawer(text: &str) -> Option<Drawer> {
    match text.to_lowercase().as_str() {
        "equalizador" => Some(Drawer::Equalizer),
        "presets" => Some(Drawer::Presets),
        "voz" => Some(Drawer::Voice),
        "fones" => Some(Drawer::Phones),
        "apps" => Some(Drawer::Apps),
        _ => None,
    }
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Args {
    let mut out = Args::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--sem-foco" => out.no_focus = true,
            "--gaveta" => out.drawer = it.next().and_then(|v| parse_drawer(&v)).or(out.drawer),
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
    fn every_drawer_name_is_accepted_in_any_case() {
        assert_eq!(
            args(&["--gaveta", "equalizador"]).drawer,
            Some(Drawer::Equalizer)
        );
        assert_eq!(args(&["--gaveta", "PRESETS"]).drawer, Some(Drawer::Presets));
        assert_eq!(args(&["--gaveta", "Voz"]).drawer, Some(Drawer::Voice));
        assert_eq!(args(&["--gaveta", "fones"]).drawer, Some(Drawer::Phones));
        assert_eq!(args(&["--gaveta", "Apps"]).drawer, Some(Drawer::Apps));
    }

    #[test]
    fn no_focus_flag_is_read_with_or_without_a_drawer() {
        assert!(args(&["--sem-foco"]).no_focus);
        let both = args(&["--sem-foco", "--gaveta", "presets"]);
        assert!(both.no_focus && both.drawer == Some(Drawer::Presets));
    }

    #[test]
    fn invalid_unknown_and_old_arguments_are_ignored() {
        assert_eq!(args(&[]), Args::default());
        assert_eq!(
            args(&["--gaveta", "nada", "--qualquer", "x"]),
            Args::default()
        );
        assert_eq!(args(&["--gaveta"]), Args::default());
        assert_eq!(args(&["--aba", "mixer"]), Args::default());
    }
}
