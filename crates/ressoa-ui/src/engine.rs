//! Estado do motor (memória compartilhada de `ressoa-win`) e comandos de iniciar e parar.

use ressoa_win::status::{flags, read_text, signal_stop, StatusReader};
use std::sync::atomic::Ordering::Relaxed;

pub const STATE_STARTING: u32 = 1;
pub const STATE_RUNNING: u32 = 2;
pub const STATE_RECONFIGURING: u32 = 3;
pub const STATE_DEGRADED: u32 = 4;
pub const STATE_STOPPING: u32 = 5;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Counters {
    pub underrun: u32,
    pub overrun: u32,
    pub discontinuity: u32,
    pub late: u32,
    pub nonfinite: u32,
    pub mic_underrun: u32,
    pub mic_overrun: u32,
    pub mic_late: u32,
}

/// Uma linha da tabela de contadores. `failure` é falso para o que é normal no funcionamento do motor.
pub struct CounterRow {
    pub label: &'static str,
    pub hint: &'static str,
    pub value: u32,
    pub failure: bool,
}

const fn row(label: &'static str, hint: &'static str, value: u32, failure: bool) -> CounterRow {
    CounterRow {
        label,
        hint,
        value,
        failure,
    }
}

impl Counters {
    pub fn rows(&self) -> [CounterRow; 8] {
        [
            row(
                "Faltas na saída",
                "A saída ficou sem áudio para tocar.",
                self.underrun,
                true,
            ),
            row(
                "Sobras na entrada",
                "Chegou mais áudio do que a saída consegue tocar.",
                self.overrun,
                true,
            ),
            row(
                "Descontinuidades",
                "Normal na partida de cada canal. Não conta como falha.",
                self.discontinuity,
                false,
            ),
            row(
                "Atrasos",
                "O processamento passou do prazo de um ciclo.",
                self.late,
                true,
            ),
            row(
                "Valores inválidos",
                "Amostras corrompidas foram zeradas.",
                self.nonfinite,
                true,
            ),
            row(
                "Microfone: faltas",
                "A saída do microfone ficou sem áudio.",
                self.mic_underrun,
                true,
            ),
            row(
                "Microfone: sobras",
                "A entrada do microfone acumulou áudio demais.",
                self.mic_overrun,
                true,
            ),
            row(
                "Microfone: atrasos",
                "O ciclo do microfone passou do prazo.",
                self.mic_late,
                true,
            ),
        ]
    }

    /// Soma das falhas. Descontinuidades ficam de fora: acontecem na partida de cada loopback.
    pub fn total(&self) -> u64 {
        self.rows()
            .iter()
            .filter(|r| r.failure)
            .map(|r| u64::from(r.value))
            .sum()
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct EngineView {
    pub state: u32,
    pub flags: u32,
    pub counters: Counters,
    pub latency_ms: f32,
    pub output: String,
    pub message: String,
}

impl EngineView {
    pub fn headline(&self) -> &'static str {
        match self.state {
            STATE_STARTING => "Motor iniciando",
            STATE_RUNNING | STATE_RECONFIGURING => "Motor ligado",
            STATE_DEGRADED => "Motor com problema",
            STATE_STOPPING => "Motor parando",
            _ => "Motor parado",
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(
            self.state,
            STATE_RUNNING | STATE_RECONFIGURING | STATE_DEGRADED
        )
    }

    /// Está subindo ou descendo: os botões ficam desligados até assentar.
    pub fn in_transition(&self) -> bool {
        matches!(self.state, STATE_STARTING | STATE_STOPPING)
    }

    pub fn exclusive_output(&self) -> bool {
        self.flags & flags::OUTPUT_EXCLUSIVE != 0
    }

    /// O motor está parado por falta do driver de áudio do Ressoa: a barra oferece instalá-lo.
    pub fn driver_missing(&self) -> bool {
        self.flags & flags::DRIVER_MISSING != 0
    }
}

/// Lê o estado do motor. `None` quando não há motor rodando.
/// Abre e fecha o mapeamento a cada leitura: um motor que morreu sem limpar não fica "rodando" para sempre.
pub fn read() -> Option<EngineView> {
    let reader = StatusReader::open()?;
    let s = reader.status();
    let state = s.state.load(Relaxed);
    if state == 0 {
        return None;
    }
    Some(EngineView {
        state,
        flags: s.flags.load(Relaxed),
        counters: Counters {
            underrun: s.underrun.load(Relaxed),
            overrun: s.overrun.load(Relaxed),
            discontinuity: s.discontinuity.load(Relaxed),
            late: s.late.load(Relaxed),
            nonfinite: s.nonfinite.load(Relaxed),
            mic_underrun: s.mic_underrun.load(Relaxed),
            mic_overrun: s.mic_overrun.load(Relaxed),
            mic_late: s.mic_late.load(Relaxed),
        },
        latency_ms: s.latency_us.load(Relaxed) as f32 / 1000.0,
        output: read_text(&s.output_name),
        message: read_text(&s.message),
    })
}

/// Pede ao motor que pare. `false` quando não havia motor.
pub fn stop() -> bool {
    signal_stop()
}

/// Inicia o `ressoa.exe` que está na mesma pasta da interface, sem janela e sem argumentos.
pub fn start() -> Result<(), String> {
    run_ressoa(&[], "Não consegui iniciar o motor")
}

/// Pede ao `ressoa.exe` que instale o driver de áudio. O Windows mostra o pedido de permissão de administrador;
/// o motor, em espera, passa a rodar sozinho quando os dispositivos do driver aparecem.
pub fn install_driver() -> Result<(), String> {
    run_ressoa(&["driver", "install"], "Não consegui instalar o driver")
}

fn run_ressoa(args: &[&str], failure: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("ressoa.exe");
    if !exe.is_file() {
        return Err("Não encontrei o ressoa.exe na pasta do programa.".to_owned());
    }
    Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{failure}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_sum_and_rows_agree() {
        let c = Counters {
            underrun: 2,
            late: 3,
            mic_late: 1,
            ..Counters::default()
        };
        assert_eq!(c.total(), 6);
        assert_eq!(c.rows().len(), 8);
    }

    #[test]
    fn discontinuities_are_not_failures() {
        let c = Counters {
            discontinuity: 9,
            ..Counters::default()
        };
        assert_eq!(c.total(), 0);
    }

    #[test]
    fn state_labels_and_flags() {
        let v = EngineView {
            state: STATE_RUNNING,
            flags: flags::OUTPUT_EXCLUSIVE,
            ..EngineView::default()
        };
        assert_eq!(v.headline(), "Motor ligado");
        assert!(v.is_running() && v.exclusive_output() && !v.in_transition());
        assert_eq!(EngineView::default().headline(), "Motor parado");
        assert!(EngineView {
            state: STATE_STARTING,
            ..EngineView::default()
        }
        .in_transition());
        let waiting = EngineView {
            state: STATE_DEGRADED,
            flags: flags::DRIVER_MISSING,
            ..EngineView::default()
        };
        assert!(waiting.driver_missing() && waiting.is_running());
        assert!(!v.driver_missing());
    }
}
