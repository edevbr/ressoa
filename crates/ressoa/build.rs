//! Embute o VERSIONINFO no ressoa.exe (ver `versioninfo.rs`); sem `rc.exe` o build segue sem ele.

mod versioninfo;

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=versioninfo.rs");
    let rc = PathBuf::from(std::env::var("OUT_DIR")?).join("ressoa.rc");
    std::fs::write(&rc, versioninfo::rc("ressoa.exe", "Ressoa")?)?;
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional()?;
    Ok(())
}
