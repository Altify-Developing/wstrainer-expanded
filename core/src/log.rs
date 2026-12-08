// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

static PATH: OnceLock<PathBuf> = OnceLock::new();
static DEV: OnceLock<bool> = OnceLock::new();

const RELEASE_CAP: u64 = 1 << 20;
/// Dev builds log everything: past this the log moves to worldsmith.log.1 (one old copy kept), so a
/// long session cannot fill the disk.
const DEV_CAP: u64 = 32 << 20;
/// Check the size only every this many lines (a stat per line is cheap, but dev logs are busy).
const DEV_CHECK_EVERY: u32 = 256;
static LINES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static ROTATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn rotate_if_big(path: &std::path::Path, cap: u64) -> bool {
    if !std::fs::metadata(path).is_ok_and(|m| m.len() > cap) {
        return false;
    }
    let _g = ROTATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // another thread may have rotated while this one waited
    if !std::fs::metadata(path).is_ok_and(|m| m.len() > cap) {
        return false;
    }
    let old = path.with_extension("log.1");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(path, &old).is_ok()
}

pub fn dev() -> bool {
    *DEV.get().unwrap_or(&false)
}

pub fn init(dir: PathBuf) {
    let _ = DEV.set(dir.join("worldsmith.dev").exists());
    let path = dir.join("worldsmith.log");
    if !dev() && std::fs::metadata(&path).is_ok_and(|m| m.len() > RELEASE_CAP) {
        let _ = std::fs::remove_file(&path);
    }
    let _ = PATH.set(path);
}

fn worth_keeping(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["error", "fail", "could not", "cannot", "refused", "panic", "timeout", "not found", "unsupported", "unknown build", "game build"].iter().any(|w| t.contains(w))
}

pub fn beside(name: &str) -> Option<PathBuf> {
    Some(PATH.get()?.with_file_name(name))
}

pub fn line(text: &str) {
    let Some(path) = PATH.get() else { return };
    if !dev() && (!worth_keeping(text) || std::fs::metadata(path).is_ok_and(|m| m.len() > RELEASE_CAP)) {
        return;
    }
    if dev() && LINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(DEV_CHECK_EVERY) {
        rotate_if_big(path, DEV_CAP);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let _ = writeln!(f, "[{secs:.3}] {text}");
    }
}

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { $crate::log::line(&format!($($t)*)) };
}

#[cfg(test)]
mod tests {
    use super::rotate_if_big;

    #[test]
    fn a_big_log_moves_to_dot_one_and_replaces_the_old_copy() {
        let dir = std::env::temp_dir().join(format!("ws-log-rotate-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let log = dir.join("worldsmith.log");
        let old = dir.join("worldsmith.log.1");
        std::fs::write(&old, b"older").unwrap();
        std::fs::write(&log, b"0123456789").unwrap();
        assert!(!rotate_if_big(&log, 64), "under the cap stays");
        assert!(rotate_if_big(&log, 4));
        assert!(!log.exists());
        assert_eq!(std::fs::read(&old).unwrap(), b"0123456789");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
