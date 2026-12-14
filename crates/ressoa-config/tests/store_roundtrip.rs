mod common;

use std::fs;

use common::{bad_path, bak_path, custom_config, toml_of, TempDir};
use ressoa_config::store::{backup, load, save};
use ressoa_config::Config;

#[test]
fn round_trip_save_then_load() {
    let dir = TempDir::new("rt");
    let path = dir.join("config.toml");
    let cfg = custom_config();
    save(&path, &cfg).expect("save");
    let loaded = load(&path);
    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.config, cfg);
}

#[test]
fn default_config_round_trips_exactly() {
    let dir = TempDir::new("rt-default");
    let path = dir.join("config.toml");
    save(&path, &Config::default()).expect("save");
    assert_eq!(load(&path).config, Config::default());
}

#[test]
fn save_creates_missing_parent_directories() {
    let dir = TempDir::new("rt-mkdir");
    let path = dir.0.join("a").join("b").join("config.toml");
    save(&path, &Config::default()).expect("save");
    assert!(path.is_file());
}

#[test]
fn missing_file_is_the_default_without_warning() {
    let dir = TempDir::new("missing");
    let loaded = load(&dir.join("config.toml"));
    assert_eq!(loaded.config, Config::default());
    assert_eq!(loaded.warning, None);
    assert!(
        dir.list().is_empty(),
        "load must not create files for a missing config"
    );
}

#[test]
fn save_replaces_the_file_and_leaves_no_temporary_files() {
    let dir = TempDir::new("replace");
    let path = dir.join("config.toml");
    save(&path, &Config::default()).expect("first save");
    save(&path, &custom_config()).expect("second save");
    assert_eq!(dir.list(), vec!["config.toml".to_string()]);
    assert_eq!(load(&path).config, custom_config());
}

#[test]
fn save_refuses_invalid_config_and_keeps_the_old_file() {
    let dir = TempDir::new("refuse");
    let path = dir.join("config.toml");
    save(&path, &custom_config()).expect("save");
    let before = fs::read(&path).expect("read");

    let mut bad = custom_config();
    bad.channels.game.sound.eq[3].q = 12.0;
    let err = save(&path, &bad).expect_err("must refuse");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert!(
        err.to_string()
            .contains("channels.game.sound.eq[3].q: 12 fora de 0,5..10"),
        "{err}"
    );

    assert_eq!(fs::read(&path).expect("read"), before);
    assert_eq!(dir.list(), vec!["config.toml".to_string()]);
}

#[test]
fn save_into_a_directory_path_fails_cleanly() {
    let dir = TempDir::new("save-dir");
    let target = dir.join("config.toml");
    fs::create_dir(&target).expect("mkdir");
    assert!(save(&target, &Config::default()).is_err());
    assert_eq!(
        dir.list(),
        vec!["config.toml".to_string()],
        "failed save must remove its temporary file"
    );
}

#[test]
fn backup_copies_a_valid_config() {
    let dir = TempDir::new("bak");
    let path = dir.join("config.toml");
    save(&path, &custom_config()).expect("save");
    backup(&path).expect("backup");
    assert_eq!(
        fs::read(bak_path(&path)).expect("bak"),
        fs::read(&path).expect("config")
    );
}

#[test]
fn backup_refuses_a_missing_or_invalid_file_and_keeps_the_old_bak() {
    let dir = TempDir::new("bak-refuse");
    let path = dir.join("config.toml");
    assert_eq!(
        backup(&path).expect_err("missing").kind(),
        std::io::ErrorKind::NotFound
    );

    save(&path, &custom_config()).expect("save");
    backup(&path).expect("backup");
    let good_bak = fs::read(bak_path(&path)).expect("bak");

    fs::write(&path, "version = 1\nlatency = [").expect("corrupt");
    assert!(backup(&path).is_err());
    assert_eq!(
        fs::read(bak_path(&path)).expect("bak"),
        good_bak,
        "a bad file must not overwrite a good .bak"
    );
}

#[test]
fn corrupt_config_falls_back_to_bak_and_restores_it() {
    let dir = TempDir::new("bak-restore");
    let path = dir.join("config.toml");
    save(&path, &custom_config()).expect("save");
    backup(&path).expect("backup");
    fs::write(&path, b"\xff\xfe not toml").expect("corrupt");

    let first = load(&path);
    assert_eq!(first.config, custom_config());
    let warning = first.warning.expect("warning");
    assert!(
        warning.contains("config.toml.bad") && warning.contains("config.toml.bak"),
        "{warning}"
    );
    assert_eq!(
        fs::read(bad_path(&path)).expect("bad"),
        b"\xff\xfe not toml"
    );

    // The restored config.toml makes the next load (e.g. by the engine) agree with the first one.
    let second = load(&path);
    assert_eq!(second.config, custom_config());
    assert_eq!(second.warning, None);
}

#[test]
fn corrupt_config_without_bak_falls_back_to_default() {
    let dir = TempDir::new("no-bak");
    let path = dir.join("config.toml");
    fs::write(&path, "not = [valid").expect("corrupt");
    let loaded = load(&path);
    assert_eq!(loaded.config, Config::default());
    assert!(loaded
        .warning
        .expect("warning")
        .contains("configuração padrão"));
    assert!(bad_path(&path).is_file());
    assert!(!path.exists());
}

#[test]
fn corrupt_bak_is_ignored() {
    let dir = TempDir::new("bad-bak");
    let path = dir.join("config.toml");
    fs::write(&path, toml_of(&custom_config()).replace("12.5", "999.0")).expect("config");
    fs::write(bak_path(&path), "garbage = ").expect("bak");
    let loaded = load(&path);
    assert_eq!(loaded.config, Config::default());
    assert!(loaded.warning.is_some());
}

#[test]
fn previous_bad_file_is_overwritten() {
    let dir = TempDir::new("bad-overwrite");
    let path = dir.join("config.toml");
    fs::write(bad_path(&path), "old garbage").expect("old bad");
    fs::write(&path, "new garbage = ").expect("config");
    load(&path);
    assert_eq!(
        fs::read_to_string(bad_path(&path)).expect("bad"),
        "new garbage = "
    );
}

#[test]
fn unreadable_path_returns_default_without_touching_anything() {
    let dir = TempDir::new("unreadable");
    let path = dir.join("config.toml");
    fs::create_dir(&path).expect("mkdir"); // opening a directory as a file fails
    let loaded = load(&path);
    assert_eq!(loaded.config, Config::default());
    assert!(loaded
        .warning
        .expect("warning")
        .contains("não foi possível ler"));
    assert!(path.is_dir());
    assert!(!bad_path(&path).exists());
}
