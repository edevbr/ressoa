//! Structurally broken `config.toml` files: whatever is on disk, `load` gives a valid config and keeps the file as `.bad`.

mod common;

use std::fs;

use common::{assert_rejected, bad_path, custom_config, on_small_stack, toml_of, TempDir};
use ressoa_config::store::{load, MAX_CONFIG_BYTES};
use ressoa_config::Config;

fn valid_text() -> String {
    toml_of(&Config::default())
}

/// Valid TOML padded with comment lines up to `total` bytes.
fn padded(total: usize) -> Vec<u8> {
    let mut text = valid_text().into_bytes();
    text.push(b'\n');
    while text.len() < total {
        let line = b"# padding padding padding padding padding padding padding padding\n";
        let take = line.len().min(total - text.len());
        text.extend_from_slice(&line[..take]);
    }
    text
}

fn corruption_matrix() -> Vec<(&'static str, Vec<u8>)> {
    let valid = valid_text();
    let cut = |at: usize| valid.as_bytes()[..at].to_vec();
    let binary: Vec<u8> = (0..16_384u32)
        .map(|i| (i.wrapping_mul(131) % 256) as u8)
        .collect();
    let utf16: Vec<u8> = "version = 1\n"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .chain([0, 0])
        .collect();
    let deep_array = format!("a = {}{}", "[".repeat(200_000), "]".repeat(200_000));
    let deep_inline = format!("a = {}1{}", "{ a = ".repeat(50_000), " }".repeat(50_000));
    let deep_unclosed = format!("a = {}", "[".repeat(500_000));
    let openers = "[".repeat(5_000);
    let hidden = |prefix: &str| format!("{prefix}{openers}{}", "]".repeat(5_000)).into_bytes();
    vec![
        ("vazio", Vec::new()),
        ("só comentário", b"# nada aqui\n".to_vec()),
        ("só espaços e quebras", b"  \r\n\r\n\t\n".to_vec()),
        ("truncado na metade", cut(valid.len() / 2)),
        (
            "truncado no meio de uma linha",
            cut(valid.find("latency_ms").expect("key") + 6),
        ),
        (
            "truncado no meio de uma string",
            format!(
                "{}\npriority = [\"{{0.0.0",
                &valid[..valid.find("[output]").expect("output")]
            )
            .into_bytes(),
        ),
        ("binário pseudoaleatório", binary),
        ("bytes NUL", vec![0; 4096]),
        ("UTF-16 com BOM", [vec![0xFF, 0xFE], utf16].concat()),
        (
            "UTF-8 inválido no meio do texto",
            [valid.as_bytes(), b"\n# \xC3\x28 \xFF\n"].concat(),
        ),
        ("10 MB válido mais comentários", padded(10 * 1024 * 1024)),
        (
            "um byte acima do limite",
            padded(MAX_CONFIG_BYTES as usize + 1),
        ),
        (
            "chave desconhecida na raiz",
            format!("surpresa = 1\n{valid}").into_bytes(),
        ),
        (
            "chave desconhecida em [output]",
            valid
                .replacen("[output]\n", "[output]\nsurpresa = 1\n", 1)
                .into_bytes(),
        ),
        (
            "chave desconhecida em uma banda",
            valid
                .replacen(
                    "[[channels.game.sound.eq]]\n",
                    "[[channels.game.sound.eq]]\nsurpresa = 1\n",
                    1,
                )
                .into_bytes(),
        ),
        (
            "versão como texto",
            valid
                .replacen("version = 1", "version = \"um\"", 1)
                .into_bytes(),
        ),
        (
            "latência como texto",
            valid
                .replacen("latency_ms = 10.0", "latency_ms = \"10\"", 1)
                .into_bytes(),
        ),
        (
            "output no lugar de tabela",
            valid
                .replacen("[output]", "output = 5\n[ignorada]", 1)
                .into_bytes(),
        ),
        (
            "eq no lugar de lista",
            valid
                .replacen("[[channels.game.sound.eq]]", "[channels.game.sound.eq]", 1)
                .into_bytes(),
        ),
        (
            "tipo de filtro inexistente",
            valid
                .replacen("\"lowShelving\"", "\"lowShelf\"", 1)
                .into_bytes(),
        ),
        (
            "chave duplicada",
            format!("version = 1\n{valid}").into_bytes(),
        ),
        (
            "falta a seção channels",
            valid.as_bytes()[..valid.find("[channels").expect("channels")].to_vec(),
        ),
        ("lista profunda fechada", deep_array.into_bytes()),
        ("tabelas inline profundas", deep_inline.into_bytes()),
        ("lista profunda sem fechar", deep_unclosed.into_bytes()),
        (
            "colchetes dentro de string não escondem a profundidade",
            hidden("a = [\"]]]]]]]]]]]]]]]]]]]]]]]]\", "),
        ),
        (
            "string literal com colchetes",
            hidden("a = ['}}}}}}}}}}}}}}}}}}}}', "),
        ),
        (
            "string multilinha com quatro aspas no fim",
            hidden("a = [\"\"\"x\"\"\"\", "),
        ),
        (
            "string multilinha com cinco aspas no fim",
            hidden("a = [\"\"\"x\"\"\"\"\", "),
        ),
        (
            "string literal multilinha com aspas extras",
            hidden("a = ['''x'''', "),
        ),
        ("aspa escapada em string", hidden("a = [\"\\\"\", ")),
        ("aspas dentro de comentário", hidden("# it's a \"test\n")),
        (
            "barra no fim de string multilinha",
            hidden("a = [\"\"\"x\\\n\"\"\", "),
        ),
        (
            "profundidade 17 em tabelas inline",
            format!("a = {}1{}", "{ a = ".repeat(17), " }".repeat(17)).into_bytes(),
        ),
        ("número solto", b"42".to_vec()),
    ]
}

#[test]
fn config_corruption() {
    on_small_stack(|| {
        for (label, bytes) in corruption_matrix() {
            assert_rejected(label, &bytes);
        }
    });
}

#[test]
fn file_at_the_size_limit_is_still_read() {
    let dir = TempDir::new("limit");
    let path = dir.join("config.toml");
    let bytes = padded(MAX_CONFIG_BYTES as usize);
    assert_eq!(bytes.len() as u64, MAX_CONFIG_BYTES);
    fs::write(&path, &bytes).expect("write");
    let loaded = load(&path);
    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.config, Config::default());
    assert!(!bad_path(&path).exists());
}

#[test]
fn a_good_file_is_never_quarantined() {
    let dir = TempDir::new("good");
    let path = dir.join("config.toml");
    fs::write(&path, toml_of(&custom_config())).expect("write");
    let loaded = load(&path);
    assert_eq!((loaded.config, loaded.warning), (custom_config(), None));
    assert_eq!(dir.list(), vec!["config.toml".to_string()]);
}

#[test]
fn utf8_bom_is_accepted() {
    // Notepad on older Windows saves UTF-8 with a BOM; a hand-edited config must keep working.
    let dir = TempDir::new("bom");
    let path = dir.join("config.toml");
    fs::write(
        &path,
        [
            b"\xEF\xBB\xBF".as_slice(),
            toml_of(&custom_config()).as_bytes(),
        ]
        .concat(),
    )
    .expect("write");
    let loaded = load(&path);
    assert_eq!((loaded.config, loaded.warning), (custom_config(), None));
}

#[test]
fn nesting_limit_is_exact_and_explained() {
    let dir = TempDir::new("nesting");
    let path = dir.join("config.toml");
    let deep = |n: usize| format!("a = {}1{}\n", "[".repeat(n), "]".repeat(n));

    fs::write(&path, deep(17)).expect("write");
    let warning = load(&path).warning.expect("warning");
    assert!(
        warning.contains("aninhamento acima de 16 níveis"),
        "{warning}"
    );

    // 16 levels pass the guard and reach the parser, which rejects the unknown key instead.
    fs::write(&path, deep(16)).expect("write");
    let warning = load(&path).warning.expect("warning");
    assert!(warning.contains("a"), "{warning}");
    assert!(!warning.contains("aninhamento"), "{warning}");
}

#[test]
fn brackets_inside_strings_and_comments_do_not_count_as_nesting() {
    let mut cfg = custom_config();
    cfg.output.priority = vec![format!("{}{}", "[".repeat(40), "{".repeat(40))];
    let text = format!("# {}\n{}", "[".repeat(100), toml_of(&cfg));
    let dir = TempDir::new("brackets");
    let path = dir.join("config.toml");
    fs::write(&path, text).expect("write");
    let loaded = load(&path);
    assert_eq!((loaded.config, loaded.warning), (cfg, None));
}

#[test]
fn hand_written_inline_tables_are_accepted() {
    // `toml::Value` prints inline tables: channels = { game = { sound = { eq = [ { ... } ] } } } is 5 levels deep.
    let value = toml::Value::try_from(custom_config()).expect("value");
    let table = value.as_table().expect("table");
    let text: String = table.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
    assert!(text.contains("channels = {"), "{text}");
    let dir = TempDir::new("inline");
    let path = dir.join("config.toml");
    fs::write(&path, text).expect("write");
    let loaded = load(&path);
    assert_eq!((loaded.config, loaded.warning), (custom_config(), None));
}
