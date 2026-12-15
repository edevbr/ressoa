//! ressoa.exe: supervisor (no arguments), audio engine (`engine`) and command line. Owner: supervisor/CLI task.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod atualizacao;
mod checks;
mod cli;
mod config_cmd;
mod defaults;
mod engine;
mod fifo;
mod ghub_import;
mod guard;
mod install;
mod log;
mod names;
mod proc;
mod reg;
mod rt;
mod sonar;
mod supervisor;
mod voice;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None => supervisor::run(),
        Some("engine") => engine::run(),
        Some(_) => cli::run(&args),
    };
    std::process::exit(code);
}
