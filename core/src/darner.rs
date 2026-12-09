// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use std::path::PathBuf;
use std::sync::Mutex;

const ROUTES: [(&str, &str, &str); 2] = [("darner.exe", "DARNER", "darner"), ("victory.exe", "VICTORY", "victory")];
const MODES: [Option<&str>; 3] = [None, Some("1"), Some("all")];

fn name(k: usize) -> &'static str {
    [tr("Off"), tr("Logos and intros"), tr("Every video")][k]
}
static NOW: Mutex<Option<usize>> = Mutex::new(None);

fn route() -> Option<(PathBuf, String)> {
    let exe = std::env::current_exe().ok()?;
    let name = exe.file_name()?.to_string_lossy().to_ascii_lowercase();
    let (_, prefix, folder) = ROUTES.iter().find(|r| r.0 == name)?;
    let home = std::env::var_os(format!("{prefix}_HOME")).filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(folder)))?;
    Some((home.join(format!("{folder}-settings.txt")), format!("{prefix}_SKIP_BINK")))
}

fn mode_of(text: &str, key: &str) -> usize {
    let v = text.lines().filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=')).last().unwrap_or("").trim();
    MODES.iter().position(|m| m.is_some_and(|x| x.eq_ignore_ascii_case(v))).unwrap_or(0)
}

fn with_mode(text: &str, key: &str, k: usize) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = text.lines().filter(|l| l.trim().strip_prefix(key).is_none_or(|r| !r.starts_with('='))).collect();
    let line = MODES[k].map(|v| format!("{key}={v}"));
    if let Some(l) = &line {
        lines.push(l);
    }
    let mut out = lines.join(nl);
    if !out.is_empty() {
        out.push_str(nl);
    }
    out
}

pub fn label() -> String {
    let Some((file, key)) = route() else { return format!("{}: {}", tr("Skip intro movies"), tr("not with this launcher")) };
    let k = *NOW.lock().unwrap().get_or_insert_with(|| mode_of(&std::fs::read_to_string(&file).unwrap_or_default(), &key));
    format!("{}: {}", tr("Skip intro movies"), name(k))
}

pub fn next() -> String {
    let Some((file, key)) = route() else { return format!("{}: {}", tr("Skip intro movies"), tr("not with this launcher")) };
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let k = (mode_of(&text, &key) + 1) % MODES.len();
    if let Err(e) = std::fs::write(&file, with_mode(&text, &key, k)) {
        return format!("{}: {e}", tr("Not done"));
    }
    *NOW.lock().unwrap() = Some(k);
    format!("{}: {} ({})", tr("Skip intro movies"), name(k), tr("from the next start"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_line() {
        let k = "DARNER_SKIP_BINK";
        let t = "# saved\r\nDARNER_MENU_FPS=60\r\nDARNER_SKIP_BINK=1\r\n";
        assert_eq!(super::mode_of(t, k), 1);
        assert_eq!(super::with_mode(t, k, 2), "# saved\r\nDARNER_MENU_FPS=60\r\nDARNER_SKIP_BINK=all\r\n");
        assert_eq!(super::with_mode(t, k, 0), "# saved\r\nDARNER_MENU_FPS=60\r\n");
        assert_eq!(super::mode_of("DARNER_SKIP_BINK_X=1\n", k), 0);
        assert_eq!(super::with_mode("", k, 1), "DARNER_SKIP_BINK=1\n");
    }
}
