//! Well-formed TOML with hostile values: NaN, infinity, huge numbers, out-of-range settings, oversized lists.
//! `load` must reject them (keeping the file as `.bad`) and `save` must refuse to write them.

mod common;

use common::{assert_rejected, bad_path, on_small_stack, toml_of, TempDir};
use ressoa_config::store::{load, save};
use ressoa_config::{ChannelId, Config, FilterKind};

type Mutation = fn(&mut Config);

fn hostile_mutations() -> Vec<(&'static str, Mutation)> {
    vec![
        ("latência NaN", |c| c.output.latency_ms = f64::NAN),
        ("latência inf", |c| c.output.latency_ms = f64::INFINITY),
        ("balance -inf", |c| c.chatmix.balance = f64::NEG_INFINITY),
        ("ganho NaN", |c| c.channels.game.sound.gain_db = f64::NAN),
        ("bass inf", |c| {
            c.channels.chat.sound.bass_db = f64::INFINITY
        }),
        ("freq NaN", |c| {
            c.channels.media.sound.eq[4].freq_hz = f64::NAN
        }),
        ("ganho de banda -inf", |c| {
            c.channels.aux.sound.eq[9].gain_db = f64::NEG_INFINITY
        }),
        ("q NaN", |c| c.channels.game.sound.eq[0].q = f64::NAN),
        ("q zero", |c| c.channels.game.sound.eq[0].q = 0.0),
        ("q negativo", |c| c.channels.game.sound.eq[7].q = -1.0),
        ("q 12", |c| c.channels.game.sound.eq[3].q = 12.0),
        ("freq zero", |c| c.channels.game.sound.eq[2].freq_hz = 0.0),
        ("freq acima de Nyquist", |c| {
            c.channels.game.sound.eq[2].freq_hz = 96_000.0
        }),
        ("ganho de canal 13", |c| {
            c.channels.game.sound.gain_db = 13.0
        }),
        ("ganho de canal negativo", |c| {
            c.channels.game.sound.gain_db = -3.0
        }),
        ("treble 12,5", |c| c.channels.game.sound.treble_db = 12.5),
        ("latência 0", |c| c.output.latency_ms = 0.0),
        ("latência 500", |c| c.output.latency_ms = 500.0),
        ("balance 1,1", |c| c.chatmix.balance = 1.1),
        ("reforço NaN", |c| c.channels.game.boost = f64::NAN),
        ("reforço 500%", |c| c.channels.chat.boost = 5.0),
        ("reforço abaixo de 100%", |c| c.channels.media.boost = 0.5),
        ("reforço do mic inf", |c| c.input.boost = f64::INFINITY),
        ("papel 3", |c| c.channels.game.role = 3),
        ("papel trocado", |c| c.channels.chat.role = 2),
        ("papel enorme", |c| c.channels.aux.role = u32::MAX),
        ("nove bandas", |c| {
            c.channels.game.sound.eq.pop();
        }),
        ("onze bandas", |c| {
            let b = c.channels.game.sound.eq[0];
            c.channels.game.sound.eq.push(b);
        }),
        ("sem bandas", |c| c.channels.media.sound.eq.clear()),
        ("17 ids de saída", |c| {
            c.output.priority = vec!["{0.0.0.00000000}.{x}".into(); 17]
        }),
        ("100 mil ids de entrada", |c| {
            c.input.priority = vec!["a".into(); 100_000]
        }),
        ("id com 257 caracteres", |c| {
            c.output.priority = vec!["x".repeat(257)]
        }),
        ("id de 500 KB", |c| {
            c.input.priority = vec!["y".repeat(500_000)]
        }),
        ("5 mil bandas", |c| {
            let b = c.channels.game.sound.eq[0];
            c.channels.game.sound.eq = vec![b; 5_000];
        }),
    ]
}

#[test]
fn config_hostile_inputs() {
    on_small_stack(|| {
        for (label, mutate) in hostile_mutations() {
            let mut c = Config::default();
            mutate(&mut c);
            let bytes = toml_of(&c).into_bytes();
            assert_rejected(label, &bytes);
        }
    });
}

#[test]
fn hostile_text_values_are_rejected() {
    let valid = toml_of(&Config::default());
    let swap = |from: &str, to: &str| -> Vec<u8> {
        assert!(valid.contains(from), "base sem {from:?}");
        valid.replacen(from, to, 1).into_bytes()
    };
    let cases = vec![
        ("papel negativo", swap("role = 2", "role = -1")),
        ("papel acima de u32", swap("role = 2", "role = 4294967296")),
        ("papel decimal", swap("role = 2", "role = 2.5")),
        (
            "inteiro gigante",
            swap("latency_ms = 10.0", "latency_ms = 99999999999999999999"),
        ),
        (
            "expoente absurdo",
            swap("latency_ms = 10.0", "latency_ms = 1e999"),
        ),
        (
            "nan escrito à mão",
            swap("latency_ms = 10.0", "latency_ms = nan"),
        ),
        (
            "+inf escrito à mão",
            swap("latency_ms = 10.0", "latency_ms = +inf"),
        ),
        (
            "-nan escrito à mão",
            swap("balance = 0.0", "balance = -nan"),
        ),
        (
            "booleano como número",
            swap("exclusive = true", "exclusive = 1"),
        ),
        (
            "data no lugar de número",
            swap("latency_ms = 10.0", "latency_ms = 1979-05-27"),
        ),
        (
            "lista no lugar de número",
            swap("latency_ms = 10.0", "latency_ms = [10.0]"),
        ),
        (
            "tabela no lugar de lista",
            swap("priority = []", "priority = { a = 1 }"),
        ),
        (
            "NUL numa string",
            swap("preset = \"\"", "preset = \"a\\u0000b\\uD800\""),
        ),
    ];
    for (label, bytes) in cases {
        assert_rejected(label, &bytes);
    }
}

#[test]
fn save_refuses_every_hostile_value_and_writes_nothing() {
    for (label, mutate) in hostile_mutations() {
        let dir = TempDir::new("save-hostile");
        let path = dir.join("config.toml");
        let mut c = Config::default();
        mutate(&mut c);
        let err = save(&path, &c).expect_err(label);
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{label}");
        assert!(
            dir.list().is_empty(),
            "{label}: save recusado não pode deixar arquivo ({:?})",
            dir.list()
        );
    }
}

#[test]
fn edge_values_survive_a_save_load_cycle() {
    // Edge values that are legal must survive a save/load cycle bit for bit.
    let mut c = Config::default();
    c.output.latency_ms = 40.0;
    c.chatmix.balance = 1.0;
    c.channels.chat.sound.gain_db = 12.0;
    c.channels.game.boost = 4.0;
    c.input.boost = 4.0;
    c.channels.game.sound.eq[0] = ressoa_config::EqBand {
        enabled: false,
        kind: FilterKind::NotchFilter,
        freq_hz: 20_000.0,
        gain_db: -12.0,
        q: 10.0,
    };
    c.channels.media.role = ChannelId::Media.vad_role();
    let dir = TempDir::new("edges");
    let path = dir.join("config.toml");
    save(&path, &c).expect("save");
    let loaded = load(&path);
    assert_eq!((loaded.config, loaded.warning), (c, None));
    assert!(!bad_path(&path).exists());
}

#[test]
fn config_saved_before_boost_existed_loads_at_normal_volume() {
    let dir = TempDir::new("sem-reforco");
    let path = dir.join("config.toml");
    let old: String = toml_of(&Config::default())
        .lines()
        .filter(|l| !l.starts_with("boost"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(!old.contains("boost"));
    std::fs::write(&path, old).expect("write");
    let loaded = load(&path);
    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.config.channels.game.boost, 1.0);
    assert_eq!(loaded.config.input.boost, 1.0);
}
