//! Calcula a versão do Ressoa pelo git e a expõe como `RESSOA_VERSAO` (veja `ressoa_config::VERSAO`).
//!
//! Formato `aaaa.mm.dd.n`: data do último commit mais o número de commits, a mesma fórmula de
//! `scripts/gerar-instalador.ps1`. Sem git, ou fora de um repositório, vira `0.0.0` (build de desenvolvimento).

use std::path::Path;
use std::process::Command;

/// Saída de `git -C <dir> <args>` sem espaços nas pontas; `None` se o git não existe, falha ou não imprime nada.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn versao(dir: &Path) -> Option<String> {
    let data = git(
        dir,
        &["log", "-1", "--format=%cd", "--date=format:%Y.%m.%d"],
    )?;
    let total = git(dir, &["rev-list", "--count", "HEAD"])?;
    Some(format!("{data}.{total}"))
}

/// Pede ao cargo para recalcular a versão quando o commit muda: troca de branch (`HEAD`) e commit novo (a ref atual).
/// Uma ref só em `packed-refs` não existe como arquivo, e o cargo trata arquivo ausente como alterado, então
/// recalcula sempre (dois comandos git), que é o certo.
fn observar(dir: &Path) {
    let caminho = |nome: &str| {
        git(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-path", nome],
        )
    };
    if let Some(head) = caminho("HEAD") {
        println!("cargo:rerun-if-changed={head}");
    }
    let atual = git(dir, &["symbolic-ref", "-q", "HEAD"]).and_then(|r| caminho(&r));
    if let Some(ref_atual) = atual {
        println!("cargo:rerun-if-changed={ref_atual}");
    }
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    observar(dir);
    let versao = versao(dir).unwrap_or_else(|| "0.0.0".to_string());
    println!("cargo:rustc-env=RESSOA_VERSAO={versao}");
}
