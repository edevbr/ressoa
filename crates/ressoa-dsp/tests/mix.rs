//! `mix`: ganhos do ChatMix nos extremos, no centro e em pontos intermediários.

use ressoa_dsp::chatmix_gains;

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12
}

#[test]
fn extremes() {
    assert_eq!(chatmix_gains(-1.0), (1.0, 0.0));
    assert_eq!(chatmix_gains(1.0), (0.0, 1.0));
}

#[test]
fn center_is_unity_on_both() {
    assert_eq!(chatmix_gains(0.0), (1.0, 1.0));
}

#[test]
fn intermediate_points_follow_the_formula() {
    // b = 0,5: s = 2*0,5/1,5 = 2/3: game = 1/3, chat = min(1, 5/3) = 1
    assert!(close(chatmix_gains(0.5), (1.0 / 3.0, 1.0)));
    assert!(close(chatmix_gains(-0.5), (1.0, 1.0 / 3.0)));
    // b = 0,2: s = 0,4/1,2 = 1/3: game = 2/3
    assert!(close(chatmix_gains(0.2), (2.0 / 3.0, 1.0)));
}

#[test]
fn symmetric_and_monotonic() {
    let mut prev_game = f64::MAX;
    let mut prev_chat = f64::MIN;
    for i in 0..=200 {
        let b = -1.0 + i as f64 / 100.0;
        let (game, chat) = chatmix_gains(b);
        let (mirror_game, mirror_chat) = chatmix_gains(-b);
        assert!((game - mirror_chat).abs() < 1e-12 && (chat - mirror_game).abs() < 1e-12);
        assert!(game <= prev_game + 1e-15 && chat >= prev_chat - 1e-15);
        assert!((0.0..=1.0).contains(&game) && (0.0..=1.0).contains(&chat));
        (prev_game, prev_chat) = (game, chat);
    }
}

#[test]
fn out_of_range_and_non_finite_are_sane() {
    assert_eq!(chatmix_gains(7.0), (0.0, 1.0));
    assert_eq!(chatmix_gains(-7.0), (1.0, 0.0));
    assert_eq!(chatmix_gains(f64::NAN), (1.0, 1.0));
    assert_eq!(chatmix_gains(f64::INFINITY), (1.0, 1.0));
}
