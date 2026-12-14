//! `probe`: what this machine's endpoints accept (formats, periods, exclusive mode, hardware volume) and how
//! the virtual endpoints' loopback delivers packets with and without a keep-alive stream.
use ressoa_win::devices::{list, Endpoint, Flow};
use ressoa_win::stream::{self, Capture, KeepAlive};
use std::time::{Duration, Instant};

fn describe(e: &Endpoint) {
    println!(
        "\n[{}] {} ({})",
        if e.is_virtual() { "VAD" } else { "fisico" },
        e.name,
        e.id
    );
    if let Some(r) = e.vad_role {
        println!("  vad_role={r}");
    }
    match stream::mix_format(&e.id) {
        Ok(f) => println!(
            "  mix: {} Hz, {} ch, {:?}, mask={:#x}",
            f.rate, f.channels, f.sample, f.mask
        ),
        Err(err) => println!("  mix: erro {err}"),
    }
    if let Ok((d, m)) = stream::device_period(&e.id) {
        println!(
            "  device period: default {:.2} ms, min {:.2} ms",
            d as f64 / 1e4,
            m as f64 / 1e4
        );
    }
    if let Ok((d, f, mn, mx)) = stream::shared_engine_period(&e.id) {
        println!(
            "  shared engine period (frames): default {d}, fundamental {f}, min {mn}, max {mx}"
        );
    }
    if e.flow == Flow::Render {
        match stream::exclusive_format(&e.id) {
            Ok(Some(f)) => println!(
                "  exclusivo: {} Hz, {} ch, {:?}",
                f.rate, f.channels, f.sample
            ),
            Ok(None) => println!("  exclusivo: nenhum formato aceito"),
            Err(err) => println!("  exclusivo: erro {err}"),
        }
    }
    if let Ok(hw) = ressoa_win::volume::has_hardware_volume(&e.id) {
        println!("  volume por hardware: {hw}");
    }
}

/// Packet statistics of a loopback capture over `secs` (polled every 1 ms).
fn loopback_stats(id: &str, secs: f64) -> String {
    let cap = match Capture::open_loopback(id, 48_000, 2, 500_000) {
        Ok(c) => c,
        Err(e) => return format!("erro {e}"),
    };
    if let Err(e) = cap.start() {
        return format!("erro start {e}");
    }
    let mut buf = vec![0f32; 48_000 * 2];
    let (mut packets, mut frames, mut silent, mut disc) = (0u32, 0u64, 0u32, 0u32);
    let (mut last, mut gaps) = (None::<Instant>, Vec::new());
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < secs {
        while let Ok(Some(p)) = cap.read(&mut buf) {
            packets += 1;
            frames += p.frames as u64;
            silent += p.silent as u32;
            disc += p.discontinuity as u32;
            let now = Instant::now();
            if let Some(l) = last {
                gaps.push(now.duration_since(l).as_secs_f64() * 1e3);
            }
            last = Some(now);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    gaps.sort_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| {
        gaps.get(((gaps.len() as f64 - 1.0) * p) as usize)
            .copied()
            .unwrap_or(0.0)
    };
    let rate = frames as f64 / t0.elapsed().as_secs_f64();
    format!(
        "{packets} pacotes, {:.1} quadros/pacote, taxa {rate:.1} Hz, silenciosos {silent}, descontinuidade {disc}, intervalo p50 {:.2} ms p99 {:.2} ms",
        frames as f64 / packets.max(1) as f64,
        pct(0.5),
        pct(0.99)
    )
}

pub fn run() -> i32 {
    let mut all = list(Flow::Render).unwrap_or_default();
    all.extend(list(Flow::Capture).unwrap_or_default());
    for e in &all {
        describe(e);
    }
    println!("\n== Loopback dos endpoints virtuais de render");
    for e in all
        .iter()
        .filter(|e| e.flow == Flow::Render && e.is_virtual() && e.vad_role != Some(3))
    {
        println!("{}:", e.name);
        println!("  sem keepalive: {}", loopback_stats(&e.id, 2.0));
        match KeepAlive::open(&e.id) {
            Ok(_k) => println!("  com keepalive: {}", loopback_stats(&e.id, 2.0)),
            Err(err) => println!("  com keepalive: erro {err}"),
        }
    }
    0
}
