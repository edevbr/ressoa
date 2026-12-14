//! Append-only warning log `%LOCALAPPDATA%\Ressoa\engine.log`, rotated at 1 MiB. Owner: supervisor/CLI task.
//! Callers never pass audio data or hardware ids; a write failure is ignored (a log must not stop the engine).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// The log is moved to `engine.log.1` before a line would take it past this size.
const MAX_LOG_BYTES: u64 = 1024 * 1024;

pub fn warn(msg: &str) {
    let _ = append_rotating(
        &ressoa_config::paths::data_dir().join("engine.log"),
        &line(msg),
        MAX_LOG_BYTES,
    );
}

fn line(msg: &str) -> String {
    // SAFETY: plain query of the local clock, no pointers involved.
    let t = unsafe { GetLocalTime() };
    let one_line = msg.replace(['\r', '\n'], " ");
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {one_line}\n",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

fn append_rotating(path: &Path, text: &str, limit: u64) -> std::io::Result<()> {
    let len = fs::metadata(path).map_or(0, |m| m.len());
    if len > 0 && len + text.len() as u64 > limit {
        // `rename` replaces an older `.1` on Windows.
        fs::rename(path, rotated(path))?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(text.as_bytes())
}

fn rotated(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ressoa-log-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rotates_when_the_next_line_would_pass_the_limit() {
        let dir = scratch("rot");
        let log = dir.join("engine.log");
        append_rotating(&log, "aaaa\n", 12).unwrap();
        append_rotating(&log, "bbbb\n", 12).unwrap();
        assert!(!rotated(&log).exists(), "10 bytes still fit in 12");
        append_rotating(&log, "cccc\n", 12).unwrap();
        assert_eq!(fs::read_to_string(rotated(&log)).unwrap(), "aaaa\nbbbb\n");
        assert_eq!(fs::read_to_string(&log).unwrap(), "cccc\n");
        append_rotating(&log, "dddd\n", 12).unwrap();
        append_rotating(&log, "eeee\n", 12).unwrap();
        assert_eq!(
            fs::read_to_string(rotated(&log)).unwrap(),
            "cccc\ndddd\n",
            "an older .1 is replaced"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_longer_than_the_limit_is_still_written() {
        let dir = scratch("big");
        let log = dir.join("engine.log");
        append_rotating(&log, "0123456789\n", 4).unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), "0123456789\n");
        assert!(!rotated(&log).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn messages_stay_on_one_line_with_a_timestamp() {
        let l = line("a\r\nb");
        assert!(l.ends_with(" a  b\n"));
        assert_eq!(l.matches('\n').count(), 1);
        assert_eq!(l.as_bytes()[4], b'-');
    }
}
