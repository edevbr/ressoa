//! Versão nova: o supervisor consulta o manifesto assinado 60 s depois de ligar e a cada 6 h (1 h com atualização
//! obrigatória pendente), grava o estado para a interface, avisa por notificação do Windows uma vez por versão e, na
//! obrigatória, abre a interface (que só deixa atualizar). Build de desenvolvimento (versão 0.0.0) não consulta nada.

use crate::{log, proc};
use ressoa_config::atualizacao::{self as at, Dados, Decisao, Estado};
use ressoa_config::VERSAO;
use ressoa_win::{atualizacao, notificacao};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PRIMEIRA: Duration = Duration::from_secs(60);
const INTERVALO: Duration = Duration::from_secs(6 * 3600);
const INTERVALO_OBRIGATORIA: Duration = Duration::from_secs(3600);
const UI_EXE: &str = "ressoa-ui.exe";
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Sobe a thread de checagem; `exe` é o `ressoa.exe` (a interface fica ao lado dele).
pub fn iniciar(exe: &Path) {
    if VERSAO == "0.0.0" {
        return;
    }
    let ui = exe.with_file_name(UI_EXE);
    std::thread::spawn(move || laco(&ui));
}

fn laco(ui: &Path) {
    std::thread::sleep(PRIMEIRA);
    loop {
        let pendente = checar(&at::caminho_estado(), ui);
        std::thread::sleep(if pendente {
            INTERVALO_OBRIGATORIA
        } else {
            INTERVALO
        });
    }
}

/// `ressoa atualizacao`: uma checagem agora, igual à do supervisor, com o resultado no console.
pub fn checar_agora() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let decisao = atualizacao::buscar(VERSAO)?;
    let texto = match &decisao {
        Decisao::Nada => format!("O Ressoa {VERSAO} está em dia."),
        Decisao::Normal(d) => format!("Versão {} disponível (instalada: {VERSAO}).", d.versao),
        Decisao::Obrigatoria(d) => {
            format!("Versão {} obrigatória (instalada: {VERSAO}).", d.versao)
        }
    };
    aplicar(
        &at::caminho_estado(),
        &exe.with_file_name(UI_EXE),
        Ok(decisao),
    );
    println!("{texto}");
    Ok(())
}

/// Uma checagem. Retorna `true` com atualização obrigatória pendente.
fn checar(caminho: &Path, ui: &Path) -> bool {
    aplicar(caminho, ui, atualizacao::buscar(VERSAO))
}

fn aplicar(caminho: &Path, ui: &Path, decisao: Result<Decisao, String>) -> bool {
    match decisao {
        Ok(Decisao::Nada) => {
            at::apagar_estado(caminho);
            false
        }
        Ok(Decisao::Normal(dados)) => {
            registrar(caminho, dados, false);
            false
        }
        Ok(Decisao::Obrigatoria(dados)) => {
            registrar(caminho, dados, true);
            abrir_interface(ui);
            true
        }
        // Sem rede ou manifesto recusado: mantém o que já se sabia (uma obrigatória continua obrigatória).
        Err(e) => {
            log::warn(&format!("atualização: {e}"));
            let pendente = at::ler_estado(caminho).is_some_and(|e| e.obrigatoria);
            if pendente {
                abrir_interface(ui);
            }
            pendente
        }
    }
}

fn registrar(caminho: &Path, dados: Dados, obrigatoria: bool) {
    let anterior = at::ler_estado(caminho);
    // A notificação sai uma vez por versão; uma normal que vira obrigatória avisa de novo.
    let ja_avisada = anterior
        .as_ref()
        .is_some_and(|e| e.notificada == dados.versao && e.obrigatoria == obrigatoria);
    if !ja_avisada {
        avisar(&dados, obrigatoria);
    }
    let estado = Estado {
        notificada: dados.versao.clone(),
        dados,
        obrigatoria,
        verificado_em: agora(),
    };
    if let Err(e) = at::gravar_estado(caminho, &estado) {
        log::warn(&format!("atualização: falha ao gravar o estado: {e}"));
    }
}

fn avisar(dados: &Dados, obrigatoria: bool) {
    let (titulo, texto) = if obrigatoria {
        (
            "Atualização obrigatória do Ressoa",
            format!(
                "A versão {} corrige um problema importante. Abra o Ressoa para atualizar.",
                dados.versao
            ),
        )
    } else {
        (
            "Versão nova do Ressoa",
            format!(
                "A versão {} está pronta. Abra o Ressoa para atualizar com um clique.",
                dados.versao
            ),
        )
    };
    if let Err(e) = notificacao::mostrar(titulo, &texto) {
        log::warn(&format!("atualização: notificação: {e}"));
    }
}

/// Abre a interface quando ela não está aberta.
fn abrir_interface(ui: &Path) {
    if !proc::pids(UI_EXE).is_empty() {
        return;
    }
    let aberto = Command::new(ui).creation_flags(DETACHED_PROCESS).spawn();
    if let Err(e) = aberto {
        log::warn(&format!(
            "atualização: falha ao abrir a interface ({}): {e}",
            PathBuf::from(ui).display()
        ));
    }
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
