mod common;

use common::custom_config;
use ressoa_config::validate::{validate, validate_sound};
use ressoa_config::{ChannelId, Config, FilterKind, Sound};

fn errors(c: &Config) -> Vec<String> {
    validate(c).expect_err("must be rejected")
}

#[test]
fn defaults_and_custom_config_are_valid() {
    assert!(validate(&Config::default()).is_ok());
    assert!(validate(&custom_config()).is_ok());
    assert!(validate_sound(&Sound::flat()).is_ok());
}

#[test]
fn boundary_values_are_accepted() {
    let mut c = Config::default();
    c.output.latency_ms = 3.0;
    c.chatmix.balance = -1.0;
    let s = &mut c.channels.game.sound;
    s.gain_db = 12.0;
    s.bass_db = -12.0;
    s.voice_db = 12.0;
    s.treble_db = -12.0;
    s.eq[0].freq_hz = 20.0;
    s.eq[0].q = 0.5;
    s.eq[0].gain_db = -12.0;
    s.eq[9].freq_hz = 20_000.0;
    s.eq[9].q = 10.0;
    s.eq[9].gain_db = 12.0;
    c.output.priority = (0..16).map(|_| "x".repeat(256)).collect();
    assert!(validate(&c).is_ok());
}

#[test]
fn the_documented_example_message_is_exact() {
    let mut c = Config::default();
    c.channels.game.sound.eq[3].q = 12.0;
    assert_eq!(
        errors(&c),
        vec!["channels.game.sound.eq[3].q: 12 fora de 0,5..10".to_string()]
    );
}

type Mutation = fn(&mut Config);

#[test]
fn every_rule_reports_the_field_path() {
    let cases: Vec<(&str, Mutation, &str)> = vec![
        (
            "gain high",
            |c| c.channels.chat.sound.gain_db = 12.5,
            "channels.chat.sound.gain_db: 12,5 fora de 0..12",
        ),
        (
            "gain negative",
            |c| c.channels.media.sound.gain_db = -0.5,
            "channels.media.sound.gain_db: -0,5 fora de 0..12",
        ),
        (
            "bass",
            |c| c.channels.aux.sound.bass_db = 13.0,
            "channels.aux.sound.bass_db: 13 fora de -12..12",
        ),
        (
            "voice",
            |c| c.channels.game.sound.voice_db = -12.1,
            "channels.game.sound.voice_db: -12,1 fora de -12..12",
        ),
        (
            "treble",
            |c| c.channels.game.sound.treble_db = 99.0,
            "channels.game.sound.treble_db: 99 fora de -12..12",
        ),
        (
            "freq low",
            |c| c.channels.game.sound.eq[0].freq_hz = 19.0,
            "channels.game.sound.eq[0].freq_hz: 19 fora de 20..20000",
        ),
        (
            "freq high",
            |c| c.channels.game.sound.eq[9].freq_hz = 20_001.0,
            "channels.game.sound.eq[9].freq_hz: 20001 fora de 20..20000",
        ),
        (
            "band gain",
            |c| c.channels.game.sound.eq[5].gain_db = 12.01,
            "channels.game.sound.eq[5].gain_db: 12,01 fora de -12..12",
        ),
        (
            "q low",
            |c| c.channels.game.sound.eq[1].q = 0.49,
            "channels.game.sound.eq[1].q: 0,49 fora de 0,5..10",
        ),
        (
            "latency low",
            |c| c.output.latency_ms = 2.9,
            "output.latency_ms: 2,9 fora de 3..40",
        ),
        (
            "latency high",
            |c| c.output.latency_ms = 41.0,
            "output.latency_ms: 41 fora de 3..40",
        ),
        (
            "chatmix",
            |c| c.chatmix.balance = 1.5,
            "chatmix.balance: 1,5 fora de -1..1",
        ),
        (
            "nan",
            |c| c.output.latency_ms = f64::NAN,
            "output.latency_ms: NaN não é um número finito",
        ),
        (
            "inf",
            |c| c.chatmix.balance = f64::INFINITY,
            "chatmix.balance: inf não é um número finito",
        ),
        (
            "neg inf",
            |c| c.channels.game.sound.eq[2].q = f64::NEG_INFINITY,
            "channels.game.sound.eq[2].q: -inf não é um número finito",
        ),
        (
            "eq too short",
            |c| {
                c.channels.game.sound.eq.pop();
            },
            "channels.game.sound.eq: 9 bandas, esperado exatamente 10",
        ),
        (
            "eq too long",
            |c| {
                let b = c.channels.chat.sound.eq[0];
                c.channels.chat.sound.eq.push(b);
            },
            "channels.chat.sound.eq: 11 bandas, esperado exatamente 10",
        ),
        (
            "eq empty",
            |c| c.channels.aux.sound.eq.clear(),
            "channels.aux.sound.eq: 0 bandas, esperado exatamente 10",
        ),
        (
            "role not in set",
            |c| c.channels.game.role = 3,
            "channels.game.role: 3 inválido, esperado 1, 2, 5 ou 6",
        ),
        (
            "role zero",
            |c| c.channels.aux.role = 0,
            "channels.aux.role: 0 inválido, esperado 1, 2, 5 ou 6",
        ),
        (
            "role mismatch",
            |c| c.channels.game.role = 1,
            "channels.game.role: 1 não corresponde ao canal (esperado 2)",
        ),
        (
            "too many output ids",
            |c| c.output.priority = vec!["a".into(); 17],
            "output.priority: 17 ids, máximo 16",
        ),
        (
            "too many input ids",
            |c| c.input.priority = vec!["a".into(); 17],
            "input.priority: 17 ids, máximo 16",
        ),
        (
            "long id",
            |c| c.input.priority = vec!["a".into(), "b".repeat(257)],
            "input.priority[1]: id com 257 caracteres, máximo 256",
        ),
    ];
    for (label, mutate, expected) in cases {
        let mut c = Config::default();
        mutate(&mut c);
        let errs = errors(&c);
        assert!(
            errs.iter().any(|e| e == expected),
            "{label}: esperava {expected:?}, veio {errs:?}"
        );
    }
}

#[test]
fn endpoint_id_length_counts_characters_not_bytes() {
    let mut c = Config::default();
    c.output.priority = vec!["é".repeat(256)]; // 512 bytes, 256 characters
    assert!(validate(&c).is_ok());
    c.output.priority = vec!["é".repeat(257)];
    assert!(validate(&c).is_err());
}

#[test]
fn all_problems_are_listed_together() {
    let mut c = Config::default();
    c.output.latency_ms = 100.0;
    c.chatmix.balance = 7.0;
    c.channels.game.sound.eq[0].q = 0.0;
    assert_eq!(errors(&c).len(), 3);
}

#[test]
fn validate_sound_paths_start_at_sound() {
    let mut s = Sound::flat();
    s.eq[4].q = 11.0;
    s.eq[4].kind = FilterKind::NotchFilter;
    assert_eq!(
        validate_sound(&s).expect_err("q"),
        vec!["sound.eq[4].q: 11 fora de 0,5..10".to_string()]
    );
}

#[test]
fn channel_roles_match_the_contract() {
    for (id, role) in [
        (ChannelId::Chat, 1),
        (ChannelId::Game, 2),
        (ChannelId::Media, 5),
        (ChannelId::Aux, 6),
    ] {
        assert_eq!(Config::default().channels.get(id).role, role);
    }
}
