//! ressoa-bench: platform probe, latency, continuity, screen-share leak test, DSP cost and diagnostics for
//! verifying Ressoa. Measurement tool only; not shipped as part of the product.
mod checks;
mod continuity;
mod dspbench;
mod latency;
mod probe;
mod share;
mod sig;

const USAGE: &str = "uso: ressoa-bench <comando>
  medições:     share-test | latency <origem> <destino ou microfone> [s] | continuity <origem> <destino ou microfone> [s] | dspbench
  diagnósticos: probe | vol | defaults | loopvol <saída> | miclink | inlevel <entrada> | rec <saída> <s> <arquivo.wav>
                tone <id> <s> <hz> | hold <quadros> <s> <endpoint>... (período curto do engine, antes de subir o motor)";

/// Acceptance measurements (CA15, P6, continuity, CA1).
fn measure(a: &[&str]) -> Option<i32> {
    Some(match a[0] {
        "share-test" => share::run(),
        "latency" => latency::run(a[1], a[2], a[3].parse().unwrap_or(6.0)),
        "continuity" => continuity::run(a[1], a[2], a[3].parse().unwrap_or(60.0)),
        "hold" => latency::hold(a[1], a[2], &a[3..]),
        "dspbench" => dspbench::run(),
        _ => return None,
    })
}

/// Platform and signal diagnostics.
fn diagnose(a: &[&str]) -> Option<i32> {
    Some(match a[0] {
        "probe" => probe::run(),
        "vol" => checks::volumes(),
        "defaults" => checks::defaults(),
        "loopvol" => checks::loopvol(a[1]),
        "miclink" => checks::miclink(),
        "inlevel" => checks::inlevel(a[1], a[2] != "naoraw"),
        "rec" => checks::rec(a[1], a[2].parse().unwrap_or(5.0), a[3]),
        "tone" => sig::tone(
            a[1].to_string(),
            a[2].parse().unwrap_or(3.0),
            a[3].parse().unwrap_or(1000.0),
            None,
        )
        .join()
        .map_or(1, |r| r.map_or(1, |_| 0)),
        _ => return None,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = ressoa_win::com::init_mta() {
        eprintln!("COM: {e}");
        std::process::exit(2);
    }
    let mut a: Vec<&str> = args.iter().map(String::as_str).collect();
    a.resize(a.len().max(4), "");
    let code = measure(&a).or_else(|| diagnose(&a)).unwrap_or_else(|| {
        eprintln!("{USAGE}");
        2
    });
    std::process::exit(code);
}
