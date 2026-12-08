// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Activities > Robberies: start a robbery program by name hash, keep N free-roam robberies
//! running, stop what we started. EXPERIMENTAL, not tested live.
//!
//! How the game launches them (gamemodes 0x17CA1D94 and 0x08D17348 func_74470A / func_4B6DD1):
//! an async request (_0xC1D326E309B1F532, hash + cancel token + a type handle, awaited) loads the
//! program, then START_NEW_SCRIPT_WITH_NAME_HASH(hash, args, stack, argc-or-flags) runs it and
//! SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED drops the request. Menu and robcmd starts load the
//! program through events::ensure_loaded (pinned async request); the keep-running tick only
//! restarts resident programs. Cooldowns and unlocks were not found: the robbery programs
//! keep their state in program-local globals, and the only named hook is a `_cooldownId` field
//! (names-fields.tsv), so no "reset cooldowns" / "unlock bank jobs" rows exist yet.

use crate::locate::Game;
use crate::log;
use crate::scriptthread::native;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const START_NEW_SCRIPT_WITH_NAME_HASH: u64 = 0x5ACC_C56D_14E3_983C;
const DOES_SCRIPT_WITH_NAME_HASH_EXIST: u64 = 0x609D_7D7B_5CB1_768B;
const IS_THREAD_ACTIVE: u64 = 0x2705_9BE8_B916_51C9;
const TERMINATE_THREAD: u64 = 0xBF15_E5AD_7812_AD51;
/// GTA V's mission stack size; the VI value the game passes (Cells3 f_8) is unknown.
const DEFAULT_STACK: u64 = 3650;

const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        let c = if b[i] >= b'A' && b[i] <= b'Z' { b[i] + 32 } else { b[i] };
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// (kind, program name). Free-roam kinds come first; the scheduler only uses those.
pub const TARGETS: [(&str, &str); 22] = [
    ("Stickup", "freeroamrobbery"),
    ("Stickup", "emergentrobbery"),
    ("Stickup", "backseatholdup"),
    ("Stickup", "atmrobbery"),
    ("Stickup", "atmmugging"),
    ("Smash and grab", "smashandgrab"),
    ("Smash and grab", "flashrobbery"),
    ("Store robbery", "conveniencestoregator"),
    ("Illegal operation", "compoundpttyillegalgoodsstore"),
    ("Illegal operation", "vanloadrobbery"),
    ("Illegal operation", "armoredcarrobbery"),
    ("Bank job", "bankfleecadowntown"),
    ("Bank job", "bankfleecakeylento"),
    ("Bank job", "bankfleecatequesta"),
    ("Bank job", "bankfleecawashingtonbeach"),
    ("Bank job", "banklombankbayside"),
    ("Bank job", "banklombankdowntown"),
    ("Bank job", "banksinfrontera"),
    ("Bank job", "cubanbankrobberydowntown"),
    ("Big bank job", "cubanvaultrobbery"),
    ("Big bank job", "bankheistsetup"),
    ("Big bank job", "bankheistfinale"),
];
const FREE_ROAM: usize = 9;

pub const BASE: usize = 3200;
pub const CHECK: usize = BASE;
pub const KEEP: usize = BASE + 1;
pub const STOP: usize = BASE + 2;
pub const FIRST: usize = BASE + 3;
pub const END: usize = FIRST + TARGETS.len();
pub const IDS: [usize; 3 + TARGETS.len()] = {
    let mut a = [0; 3 + TARGETS.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

static KEEP_N: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);
/// (target index, thread id) of what we started.
static STARTED: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
/// Our own menu start threads (off the menu thread), joined on unload.
static THREADS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

fn hash(i: usize) -> u64 {
    u64::from(joaat(TARGETS[i].1))
}

/// Runs on the worker (menu, scheduler) and at unload: wait at most 1 s, a job not started by
/// then is dropped (the scheduler retries, the menu says busy) instead of stalling the menu.
fn on_thread<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    crate::scriptthread::call_for(Duration::from_secs(1), f)
}

/// STARTED is only changed on the script thread (start, prune, stop_all run there in order), so
/// a start and a stop never race; tolerate poisoning, the game's thread must not panic here.
fn started() -> std::sync::MutexGuard<'static, Vec<(usize, u64)>> {
    STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn index(name: &str) -> Option<usize> {
    TARGETS.iter().position(|t| t.1.eq_ignore_ascii_case(name))
}

/// With a Game, loads the program first through the events loader (pinned async request);
/// without one (the keep-running tick) it only starts programs that are already resident.
pub fn start(g: Option<&Game>, i: usize, stack: u64) -> String {
    let (kind, name) = TARGETS[i];
    let h = hash(i);
    if crate::stopping() {
        return format!("{kind} {name}: unloading, not started");
    }
    if let Some(g) = g
        && let Err(e) = crate::events::ensure_loaded(g, h)
    {
        return format!("{kind} {name}: {e}");
    }
    let r = on_thread(move || {
        let exists = native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[h]).map(|r| r[0] & 0xff != 0);
        if exists != Some(true) {
            return Err(if exists.is_none() { "command not bound" } else { "program not in the game files" });
        }
        if crate::stopping() {
            return Err("unloading");
        }
        let args = [0u64; 4];
        let t = native(START_NEW_SCRIPT_WITH_NAME_HASH, &[h, args.as_ptr() as u64, stack, 0]).map(|r| r[0] as u32 as u64).ok_or("start command not bound")?;
        if t != 0 {
            started().push((i, t));
        }
        Ok(t)
    });
    match r {
        Some(Ok(0)) => format!("{kind} {name}: not started (program not loaded; go near one first)"),
        Some(Ok(t)) => {
            log!("robbery: started {name} ({h:#x}) thread {t}");
            format!("{kind} {name} started (thread {t})")
        }
        Some(Err(e)) => format!("{kind} {name}: {e}"),
        None => "script thread busy".into(),
    }
}

pub fn check() -> String {
    let r = on_thread(|| (0..TARGETS.len()).filter(|&i| native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[hash(i)]).is_some_and(|r| r[0] & 0xff != 0)).count());
    match r {
        Some(n) => format!("{n} of {} robbery programs found", TARGETS.len()),
        None => "script thread busy".into(),
    }
}

fn prune() -> usize {
    on_thread(|| {
        let mut s = started();
        s.retain(|&(_, t)| native(IS_THREAD_ACTIVE, &[t, 0]).is_some_and(|r| r[0] & 0xff != 0));
        s.len()
    })
    .unwrap_or_else(|| started().len())
}

/// Menu, Reset everything and unload. The list is taken on the script thread, so a start queued
/// before this is stopped too; if the job does not run, the list is kept for the next try.
pub fn stop_all() -> String {
    let r = on_thread(|| {
        let ids = std::mem::take(&mut *started());
        for &(_, t) in &ids {
            native(TERMINATE_THREAD, &[t]);
        }
        ids.len()
    });
    match r {
        Some(n) => format!("stopped {n} started robberies"),
        None => format!("robberies not stopped, script thread busy ({} kept)", started().len()),
    }
}

/// How many started programs are still on the list (not yet stopped).
pub fn pending() -> usize {
    started().len()
}

pub fn keep_label() -> String {
    format!("Keep robberies running: {}", KEEP_N.load(Ordering::Relaxed))
}

pub fn set_keep(n: usize) -> String {
    KEEP_N.store(n.min(5), Ordering::Relaxed);
    keep_label()
}

pub fn label(t: usize) -> String {
    match t {
        CHECK => "Check robbery programs".into(),
        KEEP => keep_label(),
        STOP => "Stop robberies I started".into(),
        t @ FIRST..END => format!("Start {}: {}", TARGETS[t - FIRST].0, TARGETS[t - FIRST].1),
        _ => String::new(),
    }
}

pub fn help(t: usize) -> &'static str {
    match t {
        CHECK => "Counts which robbery programs the game has",
        KEEP => "0 to 5: restarts free-roam stickups, smash and grabs, store and illegal jobs every 30 s (experimental)",
        STOP => "Ends every robbery program worldsmith started",
        _ => "Starts this robbery program now if the game has it loaded (experimental, no teleport: locations unknown)",
    }
}

pub fn activate(g: &Game, t: usize) -> String {
    match t {
        CHECK => check(),
        KEEP => set_keep((KEEP_N.load(Ordering::Relaxed) + 1) % 6),
        STOP => stop_all(),
        t @ FIRST..END => {
            // Loading can take seconds: run off the menu thread (joined in shutdown).
            let g = *g;
            let h = std::thread::spawn(move || log!("robbery: {}", start(Some(&g), t - FIRST, DEFAULT_STACK)));
            let mut v = THREADS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            v.retain(|h| !h.is_finished());
            v.push(h);
            format!("starting {}...", TARGETS[t - FIRST].1)
        }
        _ => String::new(),
    }
}

const SHUTDOWN_WAIT: Duration = Duration::from_secs(10);

/// On unload, after lib's STOP is set and scriptthread::remove has closed the queue (pending
/// calls return at once, ensure_loaded and run_task stop waiting on `stopping`/`nap`): wait up to
/// SHUTDOWN_WAIT for our start threads, the same as events::shutdown. A thread still running
/// when the DLL goes crashes the game.
pub fn shutdown() {
    let v = std::mem::take(&mut *THREADS.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    let end = Instant::now() + SHUTDOWN_WAIT;
    while v.iter().any(|h| !h.is_finished()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut left = 0;
    for h in v {
        if h.is_finished() {
            let _ = h.join();
        } else {
            left += 1;
        }
    }
    if left != 0 {
        log!("robbery: {left} start thread(s) still running at unload");
    }
}

/// Worker tick: the scheduler.
pub fn tick() {
    let want = KEEP_N.load(Ordering::Relaxed);
    if want == 0 || crate::stopping() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 30 {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    let mut have = prune();
    for _ in 0..FREE_ROAM {
        // unload joins this worker: do not queue more starts once it began
        if have >= want || crate::stopping() || KEEP_N.load(Ordering::Relaxed) == 0 {
            break;
        }
        let i = NEXT.fetch_add(1, Ordering::Relaxed) % FREE_ROAM;
        if started().iter().any(|s| s.0 == i) {
            continue;
        }
        if start(None, i, DEFAULT_STACK).contains("started (") {
            have += 1;
        }
    }
}

/// Dev commands from mods\worldsmith\robcmd.txt (one per line, file removed after):
/// `rob list` | `rob check` | `rob start <program> [stack]` | `rob keep <n>` | `rob stop`.
pub fn devcmd_file(g: &Game) {
    let Some(path) = crate::log::beside("robcmd.txt") else { return };
    // moved aside first, so a line written while these run is not removed unread
    let work = path.with_extension("processing");
    if std::fs::rename(&path, &work).is_err() {
        return;
    }
    let text = std::fs::read_to_string(&work).unwrap_or_default();
    let _ = std::fs::remove_file(&work);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let w: Vec<&str> = line.split_whitespace().collect();
        let out = match w.as_slice() {
            ["rob", "list"] => TARGETS.iter().map(|t| format!("{}={}", t.0, t.1)).collect::<Vec<_>>().join(", "),
            ["rob", "check"] => check(),
            ["rob", "stop"] => stop_all(),
            ["rob", "keep", n] => set_keep(n.parse().unwrap_or(0)),
            ["rob", "start", name, rest @ ..] => match index(name) {
                Some(i) => start(Some(g), i, rest.first().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_STACK)),
                None => format!("no robbery program {name}"),
            },
            _ => "usage: rob list|check|stop|keep <n>|start <program> [stack]".into(),
        };
        log!("robcmd: {line} -> {out}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn joaat_matches_names_programs() {
        assert_eq!(super::joaat("smashandgrab"), 0x7A8E_E38D);
        assert_eq!(super::joaat("freeroamrobbery"), 0x315F_9C5F);
        assert_eq!(super::joaat("bankheistfinale"), 0x73E0_C081);
    }

    #[test]
    fn stop_and_prune_keep_the_list_when_the_job_does_not_run() {
        // no script thread in tests: call_for returns None at once
        super::started().push((0, 0xDEAD_0001));
        assert!(super::stop_all().contains("not stopped"));
        assert!(super::started().contains(&(0, 0xDEAD_0001)));
        assert!(super::prune() >= 1);
        assert!(super::started().contains(&(0, 0xDEAD_0001)));
        super::started().retain(|s| s.1 != 0xDEAD_0001);
    }
}
