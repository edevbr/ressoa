//! Embute o ícone do Ressoa no executável (recurso de ícone 1 do Windows), com o mesmo desenho da janela, e o VERSIONINFO
//! (ver `../ressoa/versioninfo.rs`). O .ico é gerado a cada build a partir de `src/icon_pixels.rs`; sem `rc.exe` o build
//! segue sem os recursos.

#[path = "src/icon_pixels.rs"]
mod icon_pixels;
#[path = "../ressoa/versioninfo.rs"]
mod versioninfo;

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_pixels.rs");
    println!("cargo:rerun-if-changed=../ressoa/versioninfo.rs");
    let out = PathBuf::from(std::env::var("OUT_DIR")?);
    let ico = out.join("ressoa.ico");
    std::fs::write(&ico, icon_pixels::ico(&[16, 24, 32, 48, 64, 256]))?;
    let rc = out.join("ressoa.rc");
    let ico_path = ico.to_string_lossy().replace('\\', "/");
    let version = versioninfo::rc("ressoa-ui.exe", "Ressoa interface")?;
    std::fs::write(&rc, format!("1 ICON \"{ico_path}\"\n{version}"))?;
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional()?;
    Ok(())
}
