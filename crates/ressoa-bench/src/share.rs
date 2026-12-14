//! `share-test` (CA15): with Ressoa running, a process playing "call voices" on Sonar - Chat must be absent
//! from a process-loopback capture that EXCLUDES that process tree (what Discord does when sharing the
//! entire screen), while game audio from another process stays present; and nothing Ressoa itself plays
//! (output relay, mic relay) may be visible to process loopback at all.
use crate::sig::{record, rms_db, tone_db};
use ressoa_win::devices::{find_virtual, Flow};
use ressoa_win::status::{flags, StatusReader};
use ressoa_win::stream::Capture;
use std::process::{Child, Command};
use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::Duration;
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

const VOICE_HZ: f64 = 1000.0;
const GAME_HZ: f64 = 700.0;
const ABSENT_DB: f64 = -90.0;
const PRESENT_DB: f64 = -30.0;

/// Process-loopback capture of `pid`'s tree (INCLUDE) or of everything but it (EXCLUDE), channel 0.
fn process_capture(pid: u32, include_tree: bool, secs: f64) -> Result<Vec<f32>, String> {
    let mut ac = AudioClient::new_application_loopback_client(pid, include_tree)
        .map_err(|e| e.to_string())?;
    let fmt = WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None);
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    ac.initialize_client(&fmt, Direction::Capture, mode, None)
        .map_err(|e| e.to_string())?;
    let ev = ac.set_get_eventhandle().map_err(|e| e.to_string())?;
    let cc = ac.get_audiocaptureclient().map_err(|e| e.to_string())?;
    let mut q = std::collections::VecDeque::<u8>::new();
    ac.start_stream().map_err(|e| e.to_string())?;
    let want = (secs * 48000.0) as usize * 8;
    while q.len() < want {
        if ev.wait_for_event(500).is_err() {
            // process loopback delivers no packets while the captured set is silent
            q.extend(std::iter::repeat_n(0u8, 480 * 8));
            continue;
        }
        if cc.get_next_packet_size().ok().flatten().unwrap_or(0) > 0 {
            cc.read_from_device_to_deque(&mut q)
                .map_err(|e| e.to_string())?;
        }
    }
    let _ = ac.stop_stream();
    let bytes: Vec<u8> = q.into_iter().collect();
    Ok(bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|f| f32::from_le_bytes([f[0], f[1], f[2], f[3]]))
        .collect())
}

fn spawn_tone(endpoint_id: &str, hz: f64) -> Option<Child> {
    let exe = std::env::current_exe().ok()?;
    Command::new(exe)
        .args(["tone", endpoint_id, "4", &hz.to_string()])
        .spawn()
        .ok()
}

fn check(label: &str, value: f64, ok: bool) -> bool {
    println!(
        "  [{}] {label}: {value:7.1} dBFS",
        if ok { "ok" } else { "FALHOU" }
    );
    ok
}

pub fn run() -> i32 {
    let Some(reader) = StatusReader::open() else {
        eprintln!("o Ressoa não está rodando");
        return 2;
    };
    let st = reader.status();
    let exclusive = st.flags.load(Ordering::Acquire) & flags::OUTPUT_EXCLUSIVE != 0;
    println!("Ressoa pid {}, saída exclusiva: {exclusive}", st.pid);
    let chat = find_virtual(Flow::Render, 1).ok().flatten();
    let game = find_virtual(Flow::Render, 2).ok().flatten();
    let (Some(chat), Some(game)) = (chat, game) else {
        eprintln!("endpoints virtuais ausentes");
        return 2;
    };
    // Record from "Sonar - Microphone" like Discord does, so the engine opens the mic relay during the test.
    let vmic = find_virtual(Flow::Capture, 3).ok().flatten();
    let mic = vmic.and_then(|m| Capture::open_input(&m.id, 48_000, 2, 200_000, false).ok());
    if let Some(m) = &mic {
        let _ = m.start();
    }
    for _ in 0..30 {
        if st.flags.load(Ordering::Acquire) & flags::MIC_ACTIVE != 0 {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    let f = st.flags.load(Ordering::Acquire);
    println!(
        "mic de passagem ativo: {}, exclusivo: {}",
        f & flags::MIC_ACTIVE != 0,
        f & flags::MIC_EXCLUSIVE != 0
    );
    let (Some(mut voices), Some(mut gameplay)) = (
        spawn_tone(&chat.id, VOICE_HZ),
        spawn_tone(&game.id, GAME_HZ),
    ) else {
        eprintln!("não consegui iniciar os tocadores");
        return 2;
    };
    sleep(Duration::from_millis(700));
    let share = process_capture(voices.id(), false, 1.5);
    let ressoa = process_capture(st.pid, true, 1.5);
    let _ = voices.wait();
    let _ = gameplay.wait();
    if let Some(m) = &mic {
        println!(
            "sinal no 'Sonar - Microphone' (o mic físico chegando): {:.1} dBFS RMS",
            rms_db(&record(m, 1.0))
        );
    }
    let (Ok(share), Ok(ressoa)) = (share, ressoa) else {
        eprintln!("captura por processo falhou");
        return 2;
    };
    println!("Captura 'tela inteira' (tudo menos o processo das vozes):");
    let v = tone_db(&share, VOICE_HZ, 48000.0);
    let g = tone_db(&share, GAME_HZ, 48000.0);
    let mut pass = check("vozes da chamada (deve faltar)", v, v <= ABSENT_DB);
    pass &= check("som do jogo (deve aparecer)", g, g >= PRESENT_DB);
    println!("Captura só do Ressoa (saída e mic de passagem):");
    let r = rms_db(&ressoa);
    pass &= check(
        "tudo que o Ressoa toca (deve ser silêncio)",
        r,
        r <= ABSENT_DB,
    );
    println!("{}", if pass { "CA15: passou" } else { "CA15: falhou" });
    if pass {
        0
    } else {
        1
    }
}
