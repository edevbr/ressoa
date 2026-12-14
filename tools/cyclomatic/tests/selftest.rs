#![allow(clippy::unwrap_used)] // test-only helper outside #[test] fns
use cyclomatic::{allowed, analyze_source, parse_allow};

fn cc(src: &str) -> Vec<(String, usize)> {
    analyze_source(src)
        .unwrap()
        .into_iter()
        .map(|f| (f.name, f.cc))
        .collect()
}

// S8 acceptance: five hand-counted edition-2024 functions.
#[test]
fn five_hand_counted_functions() {
    let src = r#"
fn straight() -> i32 { 1 }                                    // 1
fn let_chain(a: Option<i32>, b: Option<i32>) -> bool {         // 1 if +1 && +1 = 3
    if let Some(x) = a && let Some(y) = b { x == y } else { false }
}
fn question(s: &str) -> Result<i32, std::num::ParseIntError> { // 1 + 2 ? = 3
    let a: i32 = s.parse()?;
    Ok(a + s.len().to_string().parse::<i32>()?)
}
fn guards(n: i32) -> i32 {                                     // 1 + 3 arms-1 + 2 guards = 6
    match n { x if x < 0 => 0, 0 => 1, y if y > 9 => 2, _ => 3 }
}
fn mixed(v: Vec<i32>) -> i32 {                                 // 1 for +1 if +1 else-if +1 || +1 let-else +1 closure-&& +1 = 7
    let mut t = 0;
    for x in v.iter() {
        if *x > 1 || *x < -1 { t += 1 } else if *x == 0 { t += 2 }
    }
    let Some(f) = v.first() else { return t };
    let c = |a: &i32| *a > 0 && *a < 5;
    t + *f + c(&t) as i32
}
"#;
    let got = cc(src);
    let want = [
        ("straight", 1),
        ("let_chain", 3),
        ("question", 3),
        ("guards", 6),
        ("mixed", 7),
    ];
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.0.as_str(), g.1), w);
    }
    assert_eq!(got.len(), 5);
}

#[test]
fn nested_fn_counted_separately_and_test_code_skipped() {
    let src = r#"
fn outer(a: bool) { fn inner(b: bool) { if b {} } if a {} }
#[cfg(test)] mod t { fn big(a: bool) { if a {} if a {} } }
#[test] fn t1(a: bool) { if a {} }
"#;
    let mut got = cc(src);
    got.sort();
    assert_eq!(got, [("inner".to_string(), 2), ("outer".to_string(), 2)]);
}

#[test]
fn while_let_and_trait_default_and_allow() {
    let src = "trait T { fn d(&self, x: Option<i32>) { while let Some(_) = x {} } fn n(&self); }";
    assert_eq!(cc(src), [("d".to_string(), 2)]);
    let allow = parse_allow("# c\nsrc/a.rs::dispatch  # why\n");
    assert!(allowed(&allow, "crates/x/src/a.rs", "dispatch"));
    assert!(!allowed(&allow, "crates/x/src/a.rs", "other"));
}

#[test]
fn cc11_fixture_is_eleven_and_fails_gate() {
    let src = std::fs::read_to_string("tests/fixtures/over/cc11.rs").unwrap();
    assert_eq!(cc(&src), [("eleven".to_string(), 11)]);
    let st = std::process::Command::new(env!("CARGO_BIN_EXE_cyclomatic"))
        .args(["--max", "10", "tests/fixtures/over"])
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(1));
    let ok = std::process::Command::new(env!("CARGO_BIN_EXE_cyclomatic"))
        .args(["--max", "11", "tests/fixtures/over"])
        .status()
        .unwrap();
    assert_eq!(ok.code(), Some(0));
}
