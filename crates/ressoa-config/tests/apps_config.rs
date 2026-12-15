//! `[apps]`: canal de cada programa. Padrão vazio, arquivos anteriores sem a tabela, ida e volta pelo TOML e pelo
//! disco, canal inválido e nomes fora do limite.

mod common;

use common::{toml_of, TempDir};
use ressoa_config::store::{load, save};
use ressoa_config::validate::{validate, MAX_APPS, MAX_APP_NAME_CHARS};
use ressoa_config::{ChannelId, Config};

fn with_apps() -> Config {
    let mut c = Config::default();
    c.apps.insert("chrome".into(), ChannelId::Media);
    c.apps.insert("Discord".into(), ChannelId::Chat);
    c.apps.insert("Meu Jogo.v2".into(), ChannelId::Game);
    c.apps.insert("ferramenta".into(), ChannelId::Aux);
    c
}

#[test]
fn no_app_is_routed_by_default_and_the_default_validates() {
    let c = Config::default();
    assert!(c.apps.is_empty());
    assert!(validate(&c).is_ok());
}

#[test]
fn an_old_file_without_the_table_loads_with_no_apps() {
    let text = toml_of(&Config::default());
    let old: String = text
        .lines()
        .filter(|l| !l.starts_with("[apps]"))
        .collect::<Vec<_>>()
        .join("\n");
    let parsed: Config = toml::from_str(&old).expect("config anterior aos apps por canal");
    assert_eq!(parsed, Config::default());
}

#[test]
fn apps_round_trip_through_toml_with_lowercase_channel_names() {
    let c = with_apps();
    let text = toml_of(&c);
    assert!(text.contains("[apps]"), "{text}");
    assert!(text.contains("chrome = \"media\""), "{text}");
    assert!(text.contains("Discord = \"chat\""), "{text}");
    assert!(text.contains("\"Meu Jogo.v2\" = \"game\""), "{text}");
    assert!(text.contains("ferramenta = \"aux\""), "{text}");
    assert_eq!(toml::from_str::<Config>(&text).expect("parse"), c);
}

#[test]
fn apps_survive_save_and_load() {
    let dir = TempDir::new("apps");
    let path = dir.join("config.toml");
    save(&path, &with_apps()).expect("save");
    let loaded = load(&path);
    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.config, with_apps());
}

#[test]
fn an_unknown_channel_is_rejected() {
    let base = toml_of(&with_apps());
    for wrong in ["musica", "Media", "", "4"] {
        let text = base.replace("chrome = \"media\"", &format!("chrome = \"{wrong}\""));
        assert!(
            toml::from_str::<Config>(&text).is_err(),
            "canal {wrong:?} devia ser rejeitado"
        );
    }
}

#[test]
fn an_unknown_channel_in_the_file_sends_it_to_bad_and_warns() {
    let dir = TempDir::new("apps-bad");
    let path = dir.join("config.toml");
    let text = toml_of(&with_apps()).replace("chrome = \"media\"", "chrome = \"musica\"");
    std::fs::write(&path, text).expect("write");
    let loaded = load(&path);
    assert_eq!(loaded.config, Config::default());
    let warning = loaded.warning.expect("aviso");
    assert!(warning.contains("config.toml.bad"), "{warning}");
}

#[test]
fn names_outside_the_limits_are_refused() {
    let mut empty = Config::default();
    empty.apps.insert(String::new(), ChannelId::Media);
    let errs = validate(&empty).expect_err("nome vazio");
    assert!(
        errs[0].starts_with("apps: nome de programa com 0 caracteres"),
        "{errs:?}"
    );

    let mut long = Config::default();
    long.apps
        .insert("x".repeat(MAX_APP_NAME_CHARS + 1), ChannelId::Chat);
    assert!(validate(&long).is_err());
    let mut edge = Config::default();
    edge.apps
        .insert("x".repeat(MAX_APP_NAME_CHARS), ChannelId::Chat);
    assert!(validate(&edge).is_ok());
}

#[test]
fn too_many_apps_are_refused_by_validate_and_by_save() {
    let mut c = Config::default();
    for i in 0..=MAX_APPS {
        c.apps.insert(format!("app{i}"), ChannelId::Aux);
    }
    let errs = validate(&c).expect_err("programas demais");
    assert!(
        errs[0].contains(&format!("apps: {} programas", MAX_APPS + 1)),
        "{errs:?}"
    );
    let dir = TempDir::new("apps-many");
    assert!(save(&dir.join("config.toml"), &c).is_err());
}
