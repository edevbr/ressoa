//! Gravação da configuração fora da thread da interface (debounce de 150 ms, espera máxima de 300 ms)
//! e detecção de alterações feitas por outro programa no arquivo.

use egui::Context;
use ressoa_config::{store, Config};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

const DEBOUNCE: Duration = Duration::from_millis(150);
const MAX_WAIT: Duration = Duration::from_millis(300);
const POLL_PERIOD: Duration = Duration::from_secs(1);

struct Ack {
    /// Quantas versões chegaram nesta gravação (as intermediárias são descartadas).
    received: usize,
    result: Result<(), String>,
    mtime: Option<SystemTime>,
}

pub struct ConfigSync {
    path: PathBuf,
    tx: Option<Sender<Config>>,
    acks: Receiver<Ack>,
    saver: Option<JoinHandle<()>>,
    pending: usize,
    known_mtime: Option<SystemTime>,
    last_poll: Instant,
}

fn mtime(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Espera o silêncio do debounce (limitado por `MAX_WAIT`) e devolve a versão mais nova e quantas chegaram.
fn collect_latest(first: Config, rx: &Receiver<Config>) -> (Config, usize, bool) {
    let started = Instant::now();
    let (mut latest, mut count) = (first, 1);
    loop {
        let left = MAX_WAIT.saturating_sub(started.elapsed());
        if left.is_zero() {
            return (latest, count, false);
        }
        match rx.recv_timeout(DEBOUNCE.min(left)) {
            Ok(newer) => {
                latest = newer;
                count += 1;
            }
            Err(RecvTimeoutError::Timeout) => return (latest, count, false),
            Err(RecvTimeoutError::Disconnected) => return (latest, count, true),
        }
    }
}

fn saver_loop(path: PathBuf, rx: Receiver<Config>, acks: Sender<Ack>, ctx: Context) {
    while let Ok(first) = rx.recv() {
        let (cfg, received, closed) = collect_latest(first, &rx);
        let result = store::save(&path, &cfg).map_err(|e| e.to_string());
        let _ = acks.send(Ack {
            received,
            result,
            mtime: mtime(&path),
        });
        ctx.request_repaint();
        if closed {
            return;
        }
    }
}

impl ConfigSync {
    pub fn new(path: PathBuf, ctx: Context) -> ConfigSync {
        let (tx, rx) = channel();
        let (ack_tx, acks) = channel();
        let thread_path = path.clone();
        let saver = thread::Builder::new()
            .name("ressoa-config-save".into())
            .spawn(move || saver_loop(thread_path, rx, ack_tx, ctx))
            .ok();
        let known_mtime = mtime(&path);
        ConfigSync {
            path,
            tx: Some(tx),
            acks,
            saver,
            pending: 0,
            known_mtime,
            last_poll: Instant::now(),
        }
    }

    /// Enfileira a configuração para gravar; versões enviadas em sequência viram uma só gravação.
    pub fn queue(&mut self, config: &Config) {
        if let Some(tx) = &self.tx {
            if tx.send(config.clone()).is_ok() {
                self.pending += 1;
            }
        }
    }

    /// Recolhe as gravações concluídas e devolve as mensagens de erro.
    pub fn poll_saves(&mut self) -> Vec<String> {
        let mut events = Vec::new();
        while let Ok(ack) = self.acks.try_recv() {
            self.pending = self.pending.saturating_sub(ack.received);
            self.known_mtime = ack.mtime;
            if let Err(message) = ack.result {
                events.push(message);
            }
        }
        events
    }

    /// Se outro programa gravou o arquivo (e não há gravação nossa em andamento), lê a versão nova.
    pub fn poll_external(&mut self) -> Option<store::Loaded> {
        if self.pending > 0 || self.last_poll.elapsed() < POLL_PERIOD {
            return None;
        }
        self.last_poll = Instant::now();
        let current = mtime(&self.path);
        if current == self.known_mtime {
            return None;
        }
        self.known_mtime = current;
        Some(store::load(&self.path))
    }
}

impl ConfigSync {
    /// Fecha o canal e espera a última gravação terminar. Pode ser chamado mais de uma vez.
    pub fn finish(&mut self) {
        self.tx = None;
        if let Some(handle) = self.saver.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ConfigSync {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_rapid_versions_into_one() {
        let (tx, rx) = channel();
        let mut c = Config::default();
        c.chatmix.balance = 0.1;
        let first = c.clone();
        c.chatmix.balance = 0.5;
        tx.send(c.clone()).ok();
        c.chatmix.balance = 0.9;
        tx.send(c).ok();
        let (latest, count, closed) = collect_latest(first, &rx);
        assert_eq!(count, 3);
        assert!((latest.chatmix.balance - 0.9).abs() < f64::EPSILON);
        assert!(!closed);
    }

    #[test]
    fn reports_closed_channel() {
        let (tx, rx) = channel::<Config>();
        drop(tx);
        let (_, count, closed) = collect_latest(Config::default(), &rx);
        assert_eq!((count, closed), (1, true));
    }
}
