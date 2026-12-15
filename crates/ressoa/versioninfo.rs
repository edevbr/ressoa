//! Recurso VERSIONINFO do ressoa.exe e do ressoa-ui.exe, incluído pelos dois `build.rs` (no ressoa-ui com `#[path]`).
//! Versão: `RESSOA_VERSION` (A.B.C.D, quatro números de 0 a 65535, a mesma do instalador) ou `CARGO_PKG_VERSION` + ".0".

/// Texto `.rc` do bloco VERSIONINFO de `exe`, com `description` em FileDescription.
pub fn rc(exe: &str, description: &str) -> Result<String, String> {
    println!("cargo:rerun-if-env-changed=RESSOA_VERSION");
    let version = std::env::var("RESSOA_VERSION")
        .unwrap_or_else(|_| format!("{}.0", env!("CARGO_PKG_VERSION")));
    let [a, b, c, d] = numbers(&version).ok_or_else(|| {
        format!("RESSOA_VERSION={version} fora do formato A.B.C.D (quatro números de 0 a 65535)")
    })?;
    Ok(format!(
        r#"1 VERSIONINFO
FILEVERSION {a},{b},{c},{d}
PRODUCTVERSION {a},{b},{c},{d}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Evandro Fonseca Junior"
            VALUE "FileDescription", "{description}"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "{exe}"
            VALUE "LegalCopyright", "Copyright 2026 Evandro Fonseca Junior. Apache-2.0"
            VALUE "OriginalFilename", "{exe}"
            VALUE "ProductName", "Ressoa"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    ))
}

/// Os quatro números de "A.B.C.D"; `None` se faltar ou sobrar parte, ou se alguma não for número de 0 a 65535.
fn numbers(version: &str) -> Option<[u16; 4]> {
    let parts: Option<Vec<u16>> = version
        .split('.')
        .map(|p| {
            p.parse()
                .ok()
                .filter(|_| p.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    parts?.try_into().ok()
}
