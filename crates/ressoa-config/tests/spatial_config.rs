//! `output.spatial`: padrões desligados, arquivos antigos sem a tabela, valores parciais, rejeição de chaves
//! e tipos errados, e ida e volta pelo disco.

mod common;

use common::{bad_path, toml_of, TempDir};
use ressoa_config::store::{load, save};
use ressoa_config::validate::validate;
use ressoa_config::{Config, Spatial};

#[test]
fn both_effects_are_off_by_default_and_the_default_validates() {
    let c = Config::default();
    assert_eq!(c.output.spatial, Spatial::default());
    assert!(!c.output.spatial.surround && !c.output.spatial.super_stereo);
    assert!(validate(&c).is_ok());
}

#[test]
fn an_old_file_without_the_table_loads_with_both_off() {
    let text = toml_of(&Config::default());
    assert!(
        text.contains("[output.spatial]"),
        "o arquivo gravado traz a tabela:\n{text}"
    );
    let old: String = text
        .lines()
        .filter(|l| {
            !l.starts_with("[output.spatial]")
                && !l.starts_with("surround")
                && !l.starts_with("super_stereo")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let parsed: Config = toml::from_str(&old).expect("config anterior ao som espacial");
    assert_eq!(parsed, Config::default());
}

#[test]
fn a_partial_table_keeps_the_other_effect_off() {
    let text = toml_of(&Config::default()).replace("surround = false", "surround = true");
    let c: Config = toml::from_str(&text).unwrap();
    assert!(c.output.spatial.surround && !c.output.spatial.super_stereo);
    let c: Config = toml::from_str(
        &toml_of(&Config::default()).replace("super_stereo = false", "super_stereo = true"),
    )
    .unwrap();
    assert!(!c.output.spatial.surround && c.output.spatial.super_stereo);
}

#[test]
fn unknown_keys_and_wrong_types_are_rejected() {
    let base = toml_of(&Config::default());
    let unknown = base.replace("[output.spatial]", "[output.spatial]\nhrtf = \"outro\"");
    assert!(toml::from_str::<Config>(&unknown).is_err());
    let wrong = base.replace("surround = false", "surround = \"sim\"");
    assert!(toml::from_str::<Config>(&wrong).is_err());
}

#[test]
fn a_bad_spatial_value_on_disk_falls_back_instead_of_breaking_the_engine() {
    let dir = TempDir::new("spatial-bad");
    let path = dir.join("config.toml");
    let text = toml_of(&Config::default()).replace("surround = false", "surround = 3");
    std::fs::write(&path, text).unwrap();
    let loaded = load(&path);
    assert_eq!(loaded.config, Config::default());
    assert!(loaded.warning.is_some());
    assert!(
        bad_path(&path).is_file(),
        "o arquivo ruim foi guardado como .bad"
    );
}

#[test]
fn both_flags_survive_the_disk_round_trip() {
    let dir = TempDir::new("spatial-rt");
    let path = dir.join("config.toml");
    let mut c = Config::default();
    c.output.spatial.surround = true;
    c.output.spatial.super_stereo = true;
    save(&path, &c).unwrap();
    assert_eq!(load(&path).config, c);
}
