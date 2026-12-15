//! Design checks that decide engine behaviour on this machine:
//! - `loopvol`: does the loopback of a virtual endpoint already carry its Windows volume / mute?
//! - `miclink`: does an exclusive render into "Ressoa entrada do microfone" come out of the "Ressoa Microfone" capture?
use crate::sig::{find, level, tone};
use ressoa_win::devices::{Flow, ROLE_MIC};
use ressoa_win::stream::{self, Capture};
use ressoa_win::volume;
use std::thread::sleep;
use std::time::Duration;

fn measure_loopback(id: &str, hz: f64) -> f64 {
    let player = tone(id.to_string(), 2.0, hz, None);
    sleep(Duration::from_millis(400));
    let r = Capture::open_loopback(id, 48_000, 2, 500_000).map(|c| level(&c, 1.0, hz).0);
    let _ = player.join();
    r.unwrap_or(f64::NAN)
}

pub fn loopvol(needle: &str) -> i32 {
    let Some(ep) = find(Flow::Render, needle) else {
        eprintln!("endpoint '{needle}' nao encontrado");
        return 2;
    };
    let Ok((vol0, mute0)) = volume::get(&ep.id) else {
        return 2;
    };
    println!("{}: volume original {vol0:.2}, mudo {mute0}", ep.name);
    for (v, m) in [(1.0f32, false), (0.25, false), (1.0, true)] {
        let _ = volume::set(&ep.id, v);
        let _ = volume::set_mute(&ep.id, m);
        println!(
            "  volume {v:.2} mudo {m}: loopback {:7.1} dBFS",
            measure_loopback(&ep.id, 1000.0)
        );
    }
    let _ = volume::set(&ep.id, vol0);
    let _ = volume::set_mute(&ep.id, mute0);
    0
}

pub fn miclink() -> i32 {
    let render = ressoa_win::devices::find_virtual(Flow::Render, ROLE_MIC)
        .ok()
        .flatten();
    let capture = ressoa_win::devices::find_virtual(Flow::Capture, ROLE_MIC)
        .ok()
        .flatten();
    let (Some(r), Some(c)) = (render, capture) else {
        eprintln!("Ressoa Microfone nao encontrado");
        return 2;
    };
    let fmt = match stream::exclusive_format(&r.id) {
        Ok(Some(f)) => f,
        other => {
            eprintln!("exclusivo recusado: {other:?}");
            return 1;
        }
    };
    for (label, ex) in [("exclusivo", Some(fmt)), ("compartilhado", None)] {
        let player = tone(r.id.clone(), 2.0, 800.0, ex);
        sleep(Duration::from_millis(400));
        let got = Capture::open_input(&c.id, 48_000, 2, 200_000, false)
            .map(|cap| level(&cap, 1.0, 800.0));
        let res = player.join();
        println!("render {label} {fmt:?}: captura {got:?}, player {res:?}");
    }
    0
}

/// RMS and packet flags of capture endpoint `needle` over 2 s (is the mic delivering anything?). `raw` opens
/// the stream in RAW mode (no device effects), as the engine does.
pub fn inlevel(needle: &str, raw: bool) -> i32 {
    let Some(ep) = find(Flow::Capture, needle) else {
        eprintln!("entrada '{needle}' nao encontrada");
        return 2;
    };
    println!(
        "{} (raw {raw}): volume/mudo {:?}",
        ep.name,
        volume::get(&ep.id)
    );
    let Ok(cap) = Capture::open_input(&ep.id, 48_000, 1, 200_000, raw) else {
        return 2;
    };
    let _ = cap.start();
    let mut buf = vec![0f32; 48_000];
    let (mut packets, mut silent, mut sum2, mut n) = (0, 0, 0f64, 0usize);
    let t0 = std::time::Instant::now();
    while t0.elapsed().as_secs_f64() < 2.0 {
        while let Ok(Some(p)) = cap.read(&mut buf) {
            packets += 1;
            silent += p.silent as u32;
            sum2 += buf[..p.frames as usize]
                .iter()
                .map(|&x| x as f64 * x as f64)
                .sum::<f64>();
            n += p.frames as usize;
        }
        sleep(Duration::from_millis(5));
    }
    let rms = crate::sig::db((sum2 / n.max(1) as f64).sqrt() * 2f64.sqrt());
    println!("  {packets} pacotes, {silent} silenciosos, {n} quadros, RMS {rms:.1} dBFS");
    0
}

/// Record `secs` of the loopback of render endpoint `needle` (channel 0) to a 32-bit float mono WAV at `path`.
pub fn rec(needle: &str, secs: f64, path: &str) -> i32 {
    let Some(ep) = find(Flow::Render, needle) else {
        return 2;
    };
    let Ok(cap) = Capture::open_loopback(&ep.id, 48_000, 2, 500_000) else {
        return 2;
    };
    let x = crate::sig::record(&cap, secs);
    let data: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut wav = Vec::with_capacity(44 + data.len());
    let len = data.len() as u32;
    for part in [
        &b"RIFF"[..],
        &(36 + len).to_le_bytes(),
        b"WAVEfmt ",
        &16u32.to_le_bytes(),
        &3u16.to_le_bytes(),
        &1u16.to_le_bytes(),
    ] {
        wav.extend_from_slice(part);
    }
    for part in [
        &48_000u32.to_le_bytes()[..],
        &(48_000u32 * 4).to_le_bytes(),
        &4u16.to_le_bytes(),
        &32u16.to_le_bytes(),
        b"data",
        &len.to_le_bytes(),
    ] {
        wav.extend_from_slice(part);
    }
    wav.extend_from_slice(&data);
    i32::from(std::fs::write(path, wav).is_err())
}

/// Volume and mute of every active render endpoint (read-only).
pub fn volumes() -> i32 {
    for e in ressoa_win::devices::list(Flow::Render).unwrap_or_default() {
        println!("{:?}  {}", volume::get(&e.id), e.name);
    }
    0
}

/// Current Windows default endpoints (names), render and capture, every role (read-only).
pub fn defaults() -> i32 {
    use ressoa_win::devices::{default_id, list, Role};
    for flow in [Flow::Render, Flow::Capture] {
        let all = list(flow).unwrap_or_default();
        for role in [Role::Console, Role::Multimedia, Role::Communications] {
            let id = default_id(flow, role).unwrap_or_default();
            let name = all
                .iter()
                .find(|e| e.id == id)
                .map_or("?", |e| e.name.as_str());
            println!("{flow:?} {role:?}: {name}");
        }
    }
    0
}
