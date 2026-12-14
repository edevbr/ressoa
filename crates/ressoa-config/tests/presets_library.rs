mod common;

use std::fs;

use common::{bad_path, preset, TempDir};
use ressoa_config::presets::{apply, save_user_preset, Library, MAX_NAME_CHARS};
use ressoa_config::{ChannelId, Config, Preset};

fn write_library(dir: &TempDir, file: &str, presets: &[Preset]) -> std::path::PathBuf {
    let text = toml::to_string_pretty(&ressoa_config::PresetLibrary {
        preset: presets.to_vec(),
    })
    .expect("serialize");
    let path = dir.join(file);
    fs::write(&path, text).expect("write");
    path
}

#[test]
fn missing_files_give_an_empty_library() {
    let dir = TempDir::new("lib-empty");
    let lib = Library::load(&dir.0, &dir.join("presets.toml"));
    assert!(lib.presets.is_empty());
    assert!(lib.find(ChannelId::Game, "x").is_none());
    assert_eq!(lib.for_channel(ChannelId::Chat).count(), 0);
}

#[test]
fn library_then_user_with_user_overriding_by_channel_and_name() {
    let dir = TempDir::new("lib-merge");
    let assets = TempDir::new("lib-merge-assets");
    write_library(
        &assets,
        "presets.toml",
        &[
            preset("A", ChannelId::Game, 1.0),
            preset("B", ChannelId::Game, 2.0),
            preset("A", ChannelId::Chat, 3.0),
        ],
    );
    let user = write_library(
        &dir,
        "presets.toml",
        &[
            preset("B", ChannelId::Game, 9.0),
            preset("C", ChannelId::Media, 4.0),
        ],
    );

    let lib = Library::load(&assets.0, &user);
    let order: Vec<(ChannelId, &str)> = lib
        .presets
        .iter()
        .map(|p| (p.channel, p.name.as_str()))
        .collect();
    assert_eq!(
        order,
        vec![
            (ChannelId::Game, "A"),
            (ChannelId::Chat, "A"),
            (ChannelId::Game, "B"),
            (ChannelId::Media, "C")
        ],
        "biblioteca primeiro, usuário por último, sem duplicatas"
    );
    assert_eq!(
        lib.find(ChannelId::Game, "B").expect("B").sound.gain_db,
        9.0,
        "o preset do usuário vence"
    );
    assert_eq!(
        lib.find(ChannelId::Chat, "A")
            .expect("A chat")
            .sound
            .gain_db,
        3.0,
        "mesmo nome em outro canal não conflita"
    );
    assert_eq!(lib.for_channel(ChannelId::Game).count(), 2);
    assert!(lib.find(ChannelId::Aux, "A").is_none());
}

#[test]
fn invalid_entries_are_ignored_and_the_rest_kept() {
    let assets = TempDir::new("lib-invalid");
    let good = preset("Bom", ChannelId::Game, 1.0);
    let mut out_of_range = preset("Fora de faixa", ChannelId::Game, 1.0);
    out_of_range.sound.eq[2].q = 12.0;
    let mut short = preset("Curto", ChannelId::Game, 1.0);
    short.sound.eq.pop();
    let mut nan = preset("NaN", ChannelId::Game, 1.0);
    nan.sound.gain_db = f64::NAN;
    let empty_name = preset("", ChannelId::Game, 1.0);
    let long_name = preset(&"n".repeat(MAX_NAME_CHARS + 1), ChannelId::Game, 1.0);
    write_library(
        &assets,
        "presets.toml",
        &[
            out_of_range,
            short,
            nan,
            empty_name,
            long_name,
            good.clone(),
        ],
    );
    // Entries that do not even match the schema, appended by hand.
    let path = assets.join("presets.toml");
    let mut text = fs::read_to_string(&path).expect("read");
    text.push_str("\n[[preset]]\nname = \"Sem som\"\nchannel = \"game\"\n\n[[preset]]\nname = \"Canal ruim\"\nchannel = \"mic\"\n");
    fs::write(&path, text).expect("write");

    let lib = Library::load(&assets.0, &assets.join("nao-existe.toml"));
    assert_eq!(lib.presets, vec![good]);
}

#[test]
fn unparsable_or_oversized_files_are_ignored() {
    let assets = TempDir::new("lib-garbage");
    fs::write(assets.join("presets.toml"), b"\xff\xfe nope").expect("write");
    let user = assets.join("user.toml");
    let mut big = b"# x\n".to_vec();
    big.resize(9 * 1024 * 1024, b'#');
    fs::write(&user, big).expect("write");
    assert!(Library::load(&assets.0, &user).presets.is_empty());
}

#[test]
fn apply_copies_sound_and_records_the_name() {
    let mut cfg = Config::default();
    let mut p = preset("Valorant Pro Preset", ChannelId::Game, 5.0);
    p.sound.bass_db = 2.5;
    p.sound.eq[1].gain_db = 6.0;
    p.sound.eq_enabled = false;
    apply(&p, &mut cfg.channels.game);
    assert_eq!(cfg.channels.game.sound, p.sound);
    assert_eq!(cfg.channels.game.preset, "Valorant Pro Preset");
    assert_eq!(cfg.channels.game.role, 2, "o papel do canal não muda");
    assert_eq!(cfg.channels.chat.preset, "");
}

#[test]
fn save_user_preset_appends_replaces_and_creates_the_file() {
    let dir = TempDir::new("user-save");
    let file = dir.join("sub").join("presets.toml");
    save_user_preset(&file, preset("Meu", ChannelId::Game, 1.0)).expect("first");
    save_user_preset(&file, preset("Outro", ChannelId::Game, 2.0)).expect("second");
    save_user_preset(&file, preset("Meu", ChannelId::Chat, 3.0)).expect("same name, other channel");
    save_user_preset(&file, preset("Meu", ChannelId::Game, 7.0)).expect("replace");

    let lib = Library::load(&dir.0, &file);
    assert_eq!(lib.presets.len(), 3);
    assert_eq!(
        lib.find(ChannelId::Game, "Meu").expect("meu").sound.gain_db,
        7.0
    );
    assert_eq!(
        lib.find(ChannelId::Game, "Outro")
            .expect("outro")
            .sound
            .gain_db,
        2.0
    );
    assert_eq!(
        lib.find(ChannelId::Chat, "Meu")
            .expect("chat")
            .sound
            .gain_db,
        3.0
    );
    assert_eq!(
        fs::read_dir(file.parent().expect("parent"))
            .expect("dir")
            .count(),
        1,
        "sem temporários"
    );
}

#[test]
fn save_user_preset_round_trips_every_field() {
    let dir = TempDir::new("user-roundtrip");
    let file = dir.join("presets.toml");
    let mut p = preset("Completo", ChannelId::Media, 4.0);
    p.image = "games/x.jpg".into();
    p.game_ids = vec!["7_x".into(), "20_X".into()];
    p.sound.treble_db = -3.0;
    p.sound.eq[9].q = 9.5;
    save_user_preset(&file, p.clone()).expect("save");
    assert_eq!(Library::load(&dir.0, &file).presets, vec![p]);
}

#[test]
fn save_user_preset_refuses_invalid_presets_and_writes_nothing() {
    let dir = TempDir::new("user-refuse");
    let file = dir.join("presets.toml");
    let mut bad_q = preset("Q ruim", ChannelId::Game, 0.0);
    bad_q.sound.eq[3].q = 12.0;
    let err = save_user_preset(&file, bad_q).expect_err("q");
    assert!(
        err.to_string()
            .contains("sound.eq[3].q: 12 fora de 0,5..10"),
        "{err}"
    );
    assert!(save_user_preset(&file, preset("", ChannelId::Game, 0.0)).is_err());
    assert!(save_user_preset(&file, preset(&"n".repeat(65), ChannelId::Game, 0.0)).is_err());
    assert!(
        save_user_preset(&file, preset(&"é".repeat(64), ChannelId::Game, 0.0)).is_ok(),
        "o limite conta caracteres"
    );
}

#[test]
fn save_user_preset_keeps_entries_it_does_not_understand() {
    let dir = TempDir::new("user-keep");
    let file = dir.join("presets.toml");
    fs::write(
        &file,
        "versao_futura = 2\n\n[[preset]]\nname = \"Futuro\"\nchannel = \"game\"\nextra = true\n",
    )
    .expect("write");
    save_user_preset(&file, preset("Novo", ChannelId::Game, 1.0)).expect("save");
    let text = fs::read_to_string(&file).expect("read");
    assert!(
        text.contains("versao_futura") && text.contains("Futuro") && text.contains("extra"),
        "{text}"
    );
    assert!(Library::load(&dir.0, &file)
        .find(ChannelId::Game, "Novo")
        .is_some());
}

#[test]
fn save_user_preset_moves_a_corrupt_file_aside() {
    let dir = TempDir::new("user-corrupt");
    let file = dir.join("presets.toml");
    fs::write(&file, "[[preset]\nname = ").expect("write");
    save_user_preset(&file, preset("Novo", ChannelId::Aux, 1.0)).expect("save");
    assert_eq!(
        fs::read_to_string(bad_path(&file)).expect("bad"),
        "[[preset]\nname = "
    );
    assert_eq!(Library::load(&dir.0, &file).presets.len(), 1);
}

#[test]
fn deeply_nested_preset_files_are_rejected_without_overflowing_the_stack() {
    common::on_small_stack(|| {
        let dir = TempDir::new("lib-deep");
        let deep = format!("a = {}{}\n", "[".repeat(200_000), "]".repeat(200_000));
        fs::write(dir.join("presets.toml"), &deep).expect("write");
        let user = dir.join("user.toml");
        fs::write(&user, &deep).expect("write");
        assert!(Library::load(&dir.0, &user).presets.is_empty());

        save_user_preset(&user, preset("Novo", ChannelId::Game, 1.0)).expect("save");
        assert_eq!(fs::read_to_string(bad_path(&user)).expect("bad"), deep);
        assert_eq!(Library::load(&dir.0, &user).presets.len(), 1);
    });
}

#[test]
fn generated_library_loads_through_the_public_api() {
    // `assets_dir()` finds the repo's assets from the crate's source dir when no assets sit next to the test exe.
    let assets = ressoa_config::paths::assets_dir();
    assert!(
        assets.join("presets.toml").is_file(),
        "{} sem presets.toml",
        assets.display()
    );
    let lib = Library::load(&assets, &assets.join("sem-usuario.toml"));
    assert_eq!(
        lib.presets.len(),
        395,
        "rode o exemplo gen_presets de novo?"
    );
    let counts: Vec<usize> = ChannelId::ALL
        .iter()
        .map(|&ch| lib.for_channel(ch).count())
        .collect();
    assert_eq!(counts, vec![359, 7, 21, 8]);

    let valorant = lib
        .find(ChannelId::Game, "Valorant Pro Preset")
        .expect("Valorant");
    assert!(valorant.game_ids.iter().any(|id| id == "7_valorant"));
    assert_eq!(valorant.sound.eq.len(), 10);
    let mut cfg = Config::default();
    apply(valorant, &mut cfg.channels.game);
    assert!(ressoa_config::validate::validate(&cfg).is_ok());
    assert_eq!(cfg.channels.game.preset, "Valorant Pro Preset");
}
