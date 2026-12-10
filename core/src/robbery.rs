// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Activities > Robberies: start a robbery program by name hash, keep N free-roam robberies
//! running, stop what we started. EXPERIMENTAL, not tested live.
//!
//! How the game launches them (gamemodes 0x17CA1D94 and 0x08D17348 func_74470A / func_4B6DD1):
//! an async request (_0xC1D326E309B1F532, hash + cancel token + a type handle, awaited) loads the
//! program, then START_NEW_SCRIPT_WITH_NAME_HASH(hash, args, stack, argc-or-flags) runs it and
//! SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED drops the request. Menu and robcmd starts load the
//! program through events::request_and_start (pinned async request, START as its continuation); the keep-running tick only
//! restarts resident programs. The game's own cooldowns and unlocks were not found: the robbery
//! programs keep their state in fields of their own objects (no shared script global, no stat, no
//! named native in the decompiled programs), and the only named hook is a `_cooldownId` field
//! (names-fields.tsv). So the cooldown shown and reset here is worldsmith's own: the scheduler
//! does not start a robbery again until its cooldown has passed since its last start.
//!
//! Scheduler: off, every N real minutes, or once each time the game clock reaches an hour. It
//! starts the next free-roam robbery in turn, a random free-roam one, or one chosen robbery.
//! Availability (in the game files, loaded) is refreshed on the script thread by the status row,
//! Check, and every 30 s while the scheduler or keep-running is on. Settings and last starts are
//! saved in settings.txt (`robbery=` and `robbery_last=`).
//!
//! Save guard: as events do, a robbery we started holds game saves blocked (nosave.rs
//! ROBBERY_PROGRAMS) until it ends, `rob stop`, unload or SAVES_FOR; when the save blocker cannot
//! be installed, no robbery starts.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::scriptthread::native;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

const START_NEW_SCRIPT_WITH_NAME_HASH: u64 = 0x5ACC_C56D_14E3_983C;
const SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED: u64 = 0x9837_C9E1_AF8D_C5EA;
const DOES_SCRIPT_WITH_NAME_HASH_EXIST: u64 = 0x609D_7D7B_5CB1_768B;
const HAS_SCRIPT_WITH_NAME_HASH_LOADED: u64 = 0xBB37_C9E0_E033_A2A5;
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const IS_THREAD_ACTIVE: u64 = 0x2705_9BE8_B916_51C9;
const TERMINATE_THREAD: u64 = 0xBF15_E5AD_7812_AD51;
/// START's third argument is not a stack size: the thread init (rva 0x03DEBBD0) looks it up as the
/// NAME HASH of an entry in the program's entry table (header 0x100, count 0xC8, rows {name, offset,
/// takes-args}) and requires takes-args == (args given). Live, 356 of 377 resident programs have the
/// entry {0, .., 0}: `main` with no args. So 0, with null args. 3650/4096/8192 matched no entry and
/// every START returned 0. (Name kept: the menu/eventcmd value overrides the entry name.)
const DEFAULT_STACK: u64 = 0;

/// Whether `h` is one of the robbery programs (they take the mission event as missions do).
pub(crate) fn is_robbery_program(h: u32) -> bool {
    TARGETS.iter().any(|t| joaat(t.1) == h)
}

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
pub const SCHED: usize = BASE + 3;
pub const EVERY: usize = BASE + 4;
pub const HOUR: usize = BASE + 5;
pub const PICK: usize = BASE + 6;
pub const COOL: usize = BASE + 7;
pub const RESET_CD: usize = BASE + 8;
pub const STATUS: usize = BASE + 9;
pub const FIRST: usize = BASE + 10;
pub const END: usize = FIRST + TARGETS.len();
pub const IDS: [usize; 10 + TARGETS.len()] = {
    let mut a = [0; 10 + TARGETS.len()];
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
/// Scheduler mode: 0 off, 1 every EVERY_MIN real minutes, 2 when the game clock reaches HOUR_AT.
static MODE: AtomicUsize = AtomicUsize::new(0);
static EVERY_MIN: AtomicU64 = AtomicU64::new(15);
static HOUR_AT: AtomicU64 = AtomicU64::new(22);
/// 0 next free-roam in turn, 1 random free-roam, k + 2 always TARGETS[k].
static PICK_I: AtomicUsize = AtomicUsize::new(0);
static COOL_MIN: AtomicU64 = AtomicU64::new(10);
const MODES_N: usize = 3;

fn mode_name(m: usize) -> &'static str {
    match m {
        0 => tr("off"),
        1 => tr("every N minutes"),
        _ => tr("at a game hour"),
    }
}

/// Robbery kind (first column of TARGETS), for display.
fn kind_name(k: &str) -> &'static str {
    match k {
        "Stickup" => tr("Stickup"),
        "Smash and grab" => tr("Smash and grab"),
        "Store robbery" => tr("Store robbery"),
        "Illegal operation" => tr("Illegal operation"),
        "Bank job" => tr("Bank job"),
        _ => tr("Big bank job"),
    }
}
const EVERYS: [u64; 6] = [5, 10, 15, 30, 60, 120];
const COOLS: [u64; 7] = [0, 5, 10, 20, 30, 60, 120];
/// Unix seconds of the scheduler's last fire (interval mode).
static SCHED_LAST: AtomicU64 = AtomicU64::new(0);
/// Game hour seen at the last tick (hour mode fires on the change to HOUR_AT); 99 = not read yet.
static PREV_HOUR: AtomicU64 = AtomicU64::new(99);
/// Unix seconds of the last game-clock read (hour mode): the worker ticks every 50 ms, and a
/// blocking script-thread call each tick for the whole session is not needed to see an hour change.
static HOUR_READ: AtomicU64 = AtomicU64::new(0);
const HOUR_EVERY: u64 = 5;

/// Hour mode: is it time to read the game clock again (and note the read)?
fn hour_read_due(at: u64) -> bool {
    let last = HOUR_READ.load(Ordering::Relaxed);
    if last != 0 && at.saturating_sub(last) < HOUR_EVERY && at >= last {
        return false;
    }
    HOUR_READ.store(at, Ordering::Relaxed);
    true
}
/// Unix seconds of the last availability refresh.
static AVAIL_AT: AtomicU64 = AtomicU64::new(0);
/// Per target: bit 0 checked, bit 1 in the game files, bit 2 loaded.
static AVAIL: [AtomicU8; TARGETS.len()] = [const { AtomicU8::new(0) }; TARGETS.len()];

/// Per target: last successful start (unix s), last try (unix s), last try ok, starts.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Run {
    last_ok: u64,
    last_try: u64,
    ok: bool,
    runs: u32,
}
static RUNS: Mutex<[Run; TARGETS.len()]> = Mutex::new([Run { last_ok: 0, last_try: 0, ok: false, runs: 0 }; TARGETS.len()]);

fn runs() -> std::sync::MutexGuard<'static, [Run; TARGETS.len()]> {
    RUNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn record(i: usize, ok: bool) {
    let t = now();
    let mut r = runs();
    r[i].last_try = t;
    r[i].ok = ok;
    if ok {
        r[i].last_ok = t;
        r[i].runs += 1;
    }
}

/// Seconds of cooldown left for target i (worldsmith's own cooldown, see the module notes).
fn cooldown_left(i: usize, at: u64) -> u64 {
    let last = runs()[i].last_ok;
    if last == 0 {
        return 0;
    }
    (last + COOL_MIN.load(Ordering::Relaxed) * 60).saturating_sub(at)
}

fn running(i: usize) -> bool {
    started().iter().any(|s| s.0 == i)
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h{:02}m", secs / 3600, secs / 60 % 60),
    }
}

/// One-word availability plus cooldown and last-run, for the menu row and `rob status`.
pub fn state(i: usize) -> String {
    let t = now();
    let a = AVAIL[i].load(Ordering::Relaxed);
    let avail = if running(i) {
        tr("running")
    } else if a & 1 == 0 {
        tr("unchecked")
    } else if a & 2 == 0 {
        tr("not in game files")
    } else if a & 4 != 0 {
        tr("loaded")
    } else {
        tr("not loaded")
    };
    let cd = cooldown_left(i, t);
    let r = runs()[i];
    let last = if r.last_try == 0 { tr("never").to_string() } else { format!("{} {}", if r.ok { tr("ok") } else { tr("failed") }, tr("{time} ago").replacen("{time}", &ago(t.saturating_sub(r.last_try)), 1)) };
    if cd > 0 { format!("{avail}, {} {}, {} {last}", tr("cooldown"), ago(cd), tr("last")) } else { format!("{avail}, {}, {} {last}", tr("ready"), tr("last")) }
}

/// Script thread: which robbery programs exist and are loaded; also prunes ended threads.
pub fn refresh() -> String {
    let r = on_thread(|| {
        let v: Vec<u8> = (0..TARGETS.len())
            .map(|i| {
                let e = native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[hash(i)]).is_some_and(|r| r[0] & 0xff != 0);
                let l = e && native(HAS_SCRIPT_WITH_NAME_HASH_LOADED, &[hash(i)]).is_some_and(|r| r[0] & 0xff != 0);
                1 | u8::from(e) << 1 | u8::from(l) << 2
            })
            .collect();
        started().retain(|&(_, t)| native(IS_THREAD_ACTIVE, &[t, 0]).is_some_and(|r| r[0] & 0xff != 0));
        v
    });
    AVAIL_AT.store(now(), Ordering::Relaxed);
    match r {
        Some(v) => {
            for (a, b) in AVAIL.iter().zip(&v) {
                a.store(*b, Ordering::Relaxed);
            }
            let (e, l) = (v.iter().filter(|b| *b & 2 != 0).count(), v.iter().filter(|b| *b & 4 != 0).count());
            tr("{n} of {total} robbery programs in the game files, {loaded} loaded, {running} running").replacen("{n}", &e.to_string(), 1).replacen("{total}", &TARGETS.len().to_string(), 1).replacen("{loaded}", &l.to_string(), 1).replacen("{running}", &started().len().to_string(), 1)
        }
        None => tr("script thread busy").into(),
    }
}

/// Clears worldsmith's cooldown for one target, or every target.
pub fn reset_cooldown(i: Option<usize>) -> String {
    let mut r = runs();
    match i {
        Some(i) => {
            r[i].last_ok = 0;
            format!("{}: {}", tr("cooldown reset"), TARGETS[i].1)
        }
        None => {
            for x in r.iter_mut() {
                x.last_ok = 0;
            }
            tr("robbery cooldowns reset").into()
        }
    }
}

pub fn set_mode(m: usize) -> String {
    MODE.store(m % MODES_N, Ordering::Relaxed);
    SCHED_LAST.store(now(), Ordering::Relaxed);
    PREV_HOUR.store(99, Ordering::Relaxed);
    HOUR_READ.store(0, Ordering::Relaxed);
    label(SCHED)
}

fn pick_name(k: usize) -> String {
    match k {
        0 => tr("next free-roam in turn").into(),
        1 => tr("random free-roam").into(),
        k => TARGETS[(k - 2) % TARGETS.len()].1.into(),
    }
}

fn cycle(v: u64, list: &[u64], up: bool) -> u64 {
    let n = list.len();
    let k = list.iter().position(|&x| x >= v).unwrap_or(0);
    let k = if list.get(k) == Some(&v) { if up { (k + 1) % n } else { (k + n - 1) % n } } else if up { k } else { (k + n - 1) % n };
    list[k]
}

pub fn slider(t: usize) -> Option<(Option<usize>, usize)> {
    let pos = |v: u64, l: &[u64]| l.iter().position(|&x| x == v);
    match t {
        SCHED => Some((Some(MODE.load(Ordering::Relaxed) % MODES_N), MODES_N)),
        EVERY => Some((pos(EVERY_MIN.load(Ordering::Relaxed), &EVERYS), EVERYS.len())),
        HOUR => Some((Some(HOUR_AT.load(Ordering::Relaxed) as usize % 24), 24)),
        PICK => Some((Some(PICK_I.load(Ordering::Relaxed) % (TARGETS.len() + 2)), TARGETS.len() + 2)),
        COOL => Some((pos(COOL_MIN.load(Ordering::Relaxed), &COOLS), COOLS.len())),
        _ => None,
    }
}

pub fn step(t: usize, up: bool) -> String {
    let d = |n: usize, v: usize| if up { (v + 1) % n } else { (v + n - 1) % n };
    match t {
        SCHED => return set_mode(d(MODES_N, MODE.load(Ordering::Relaxed))),
        EVERY => {
            EVERY_MIN.store(cycle(EVERY_MIN.load(Ordering::Relaxed), &EVERYS, up), Ordering::Relaxed);
            SCHED_LAST.store(now(), Ordering::Relaxed);
        }
        HOUR => HOUR_AT.store(d(24, HOUR_AT.load(Ordering::Relaxed) as usize) as u64, Ordering::Relaxed),
        PICK => PICK_I.store(d(TARGETS.len() + 2, PICK_I.load(Ordering::Relaxed)), Ordering::Relaxed),
        COOL => COOL_MIN.store(cycle(COOL_MIN.load(Ordering::Relaxed), &COOLS, up), Ordering::Relaxed),
        _ => return String::new(),
    }
    label(t)
}

pub fn to_settings() -> String {
    let r = runs();
    let last: Vec<String> = r.iter().enumerate().filter(|(_, x)| x.last_try != 0).map(|(i, x)| format!("{}:{}:{}:{}:{}", TARGETS[i].1, x.last_ok, x.last_try, u8::from(x.ok), x.runs)).collect();
    format!(
        "robbery={},{},{},{},{}\nrobbery_last={}\n",
        MODE.load(Ordering::Relaxed),
        EVERY_MIN.load(Ordering::Relaxed),
        HOUR_AT.load(Ordering::Relaxed),
        PICK_I.load(Ordering::Relaxed),
        COOL_MIN.load(Ordering::Relaxed),
        last.join(",")
    )
}

pub fn from_settings(get: &dyn Fn(&str) -> Option<String>) {
    if let Some(v) = get("robbery") {
        let p: Vec<u64> = v.split(',').map(|s| s.trim().parse().unwrap_or(u64::MAX)).collect();
        let at = |k: usize| p.get(k).copied().filter(|&x| x != u64::MAX);
        if let Some(m) = at(0).filter(|&m| (m as usize) < MODES_N) {
            MODE.store(m as usize, Ordering::Relaxed);
        }
        if let Some(m) = at(1).filter(|m| (1..=1440).contains(m)) {
            EVERY_MIN.store(m, Ordering::Relaxed);
        }
        if let Some(h) = at(2).filter(|&h| h < 24) {
            HOUR_AT.store(h, Ordering::Relaxed);
        }
        if let Some(k) = at(3).filter(|&k| (k as usize) < TARGETS.len() + 2) {
            PICK_I.store(k as usize, Ordering::Relaxed);
        }
        if let Some(m) = at(4).filter(|&m| m <= 1440) {
            COOL_MIN.store(m, Ordering::Relaxed);
        }
        SCHED_LAST.store(now(), Ordering::Relaxed);
    }
    if let Some(v) = get("robbery_last") {
        let mut r = runs();
        for e in v.split(',') {
            let f: Vec<&str> = e.split(':').collect();
            if let [name, ok_at, try_at, ok, n] = f.as_slice()
                && let Some(i) = index(name)
            {
                r[i] = Run { last_ok: ok_at.parse().unwrap_or(0), last_try: try_at.parse().unwrap_or(0), ok: *ok == "1", runs: n.parse().unwrap_or(0) };
            }
        }
    }
}

/// Reset everything: scheduler off, keep-running 0 (settings and last starts stay as they are).
pub fn reset_sched() {
    MODE.store(0, Ordering::Relaxed);
    KEEP_N.store(0, Ordering::Relaxed);
}

/// The target the scheduler starts now, if any: not running, not on cooldown, not unavailable.
fn choose(at: u64) -> Option<usize> {
    let free = |i: usize| !running(i) && cooldown_left(i, at) == 0 && AVAIL[i].load(Ordering::Relaxed) & 3 != 1;
    match PICK_I.load(Ordering::Relaxed) {
        0 => (0..FREE_ROAM).map(|_| NEXT.fetch_add(1, Ordering::Relaxed) % FREE_ROAM).find(|&i| free(i)),
        1 => {
            let c: Vec<usize> = (0..FREE_ROAM).filter(|&i| free(i)).collect();
            (!c.is_empty()).then(|| c[(at as usize ^ (at as usize >> 7)) % c.len()])
        }
        k => Some((k - 2) % TARGETS.len()).filter(|&i| free(i)),
    }
}

/// Scheduler fire: loads and starts the chosen robbery off the worker (loading takes seconds).
fn fire(g: &Game, at: u64) -> String {
    if let Err(e) = crate::randevents::mission_guard(tr("scheduler"), false) {
        return e;
    }
    let Some(i) = choose(at) else { return format!("{}: {}", tr("scheduler"), tr("nothing ready (running, on cooldown or missing)")) };
    let Some(c) = crate::randevents::claim(hash(i)) else { return format!("{}: {}", tr("scheduler"), tr("{name} already starting").replacen("{name}", TARGETS[i].1, 1)) };
    let g = *g;
    let queued = crate::background(move || {
        let _c = c;
        log!("robbery: scheduled: {}", start(Some(&g), i, DEFAULT_STACK, false));
    });
    if queued { format!("{}: {}", tr("scheduler"), tr("starting {name}").replacen("{name}", TARGETS[i].1, 1)) } else { format!("{}: {}", tr("scheduler"), tr("unloading")) }
}

fn sched_tick(g: &Game) {
    let at = now();
    match MODE.load(Ordering::Relaxed) {
        1 => {
            if at.saturating_sub(SCHED_LAST.load(Ordering::Relaxed)) < EVERY_MIN.load(Ordering::Relaxed).max(1) * 60 {
                return;
            }
            SCHED_LAST.store(at, Ordering::Relaxed);
        }
        2 => {
            if !hour_read_due(at) {
                return;
            }
            let Some(h) = on_thread(|| native(GET_CLOCK_HOURS, &[]).map(|r| r[0] & 0xffff_ffff)).flatten() else { return };
            let prev = PREV_HOUR.swap(h, Ordering::Relaxed);
            if h != HOUR_AT.load(Ordering::Relaxed) || prev == h || prev == 99 {
                return;
            }
        }
        _ => return,
    }
    if at.saturating_sub(AVAIL_AT.load(Ordering::Relaxed)) >= 30 {
        refresh();
    }
    log!("robbery: {}", fire(g, at));
}

/// (target index, thread id) of what we started.
static STARTED: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());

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
pub fn start(g: Option<&Game>, i: usize, stack: u64, force: bool) -> String {
    let (kind, name) = (kind_name(TARGETS[i].0), TARGETS[i].1);
    // the same mission check as the events: menu rows, scheduler, keep running and rob start
    if let Err(e) = crate::randevents::mission_guard(name, force) {
        return format!("{kind} {e}");
    }
    let h = hash(i);
    if crate::stopping() {
        return format!("{kind} {name}: {}", tr("unloading, not started"));
    }
    // a started robbery blocks game saves while it runs: without the save hooks, no start
    if !crate::nosave::install() {
        return format!("{kind} {name}: {}", tr("not done: the save blocker could not be installed, so nothing was changed"));
    }
    // With a Game: the game's launcher sequence (request, then START as the request's continuation
    // on the requesting script thread while the task is held, then NO_LONGER_NEEDED), shared with
    // events. Starting later from another thread got thread 0 ("not loaded") every time.
    let r = if let Some(g) = g {
        let exists = on_thread(move || native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[h]).map(|r| r[0] & 0xff != 0));
        match exists {
            Some(Some(true)) => Some(crate::randevents::request_and_start(g, h, stack, "robbery", move |t| {
                started().push((i, t));
                hold_saves();
            })),
            Some(Some(false)) => Some(Err(tr("program not in the game files"))),
            Some(None) => Some(Err(tr("command not bound"))),
            None => None,
        }
    } else {
        on_thread(move || {
        let exists = native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[h]).map(|r| r[0] & 0xff != 0);
        if exists != Some(true) {
            return Err(if exists.is_none() { tr("command not bound") } else { tr("program not in the game files") });
        }
        if crate::stopping() {
            return Err(tr("unloading"));
        }
        // The game's sequence (0x08D17348 func_4B6DD1): START with null args (no launch data) and
        // flags 0, then SET_..._AS_NO_LONGER_NEEDED at once. A pointer to a stack array here
        // crashed the game seconds after the start (see events::start).
        let t = native(START_NEW_SCRIPT_WITH_NAME_HASH, &[h, 0, stack, 0]).map(|r| r[0] as u32 as u64).ok_or_else(|| tr("start command not bound"))?;
        native(SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &[h]);
        if t != 0 {
            started().push((i, t));
            hold_saves();
        }
        Ok(t)
    })
    };
    match r {
        Some(Ok(0)) => {
            record(i, false);
            format!("{kind} {name}: {}", tr("not started (program not loaded; go near one first)"))
        }
        Some(Ok(t)) => {
            record(i, true);
            log!("robbery: started {name} ({h:#x}) thread {t}");
            format!("{kind} {name} {}", tr("started (thread {n})").replacen("{n}", &t.to_string(), 1))
        }
        Some(Err(e)) => {
            record(i, false);
            format!("{kind} {name}: {e}")
        }
        None => tr("script thread busy").into(),
    }
}

pub fn check() -> String {
    refresh()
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
    if r.is_some() {
        let_go_of_saves("robbery stop");
    }
    match r {
        Some(n) => tr("stopped {n} started robberies").replacen("{n}", &n.to_string(), 1),
        None => tr("robberies not stopped, script thread busy ({n} kept)").replacen("{n}", &started().len().to_string(), 1),
    }
}

/// When the save hold for the robberies we started went up (None: not held).
static SAVES_SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// The longest the robberies' save hold lasts (a bank job runs longer than an event).
const SAVES_FOR: Duration = Duration::from_secs(30 * 60);

/// A robbery we started runs: game saves blocked until it ends, `rob stop`, unload or SAVES_FOR.
/// Runs on the script thread right after the start (start checked the hooks went in first).
fn hold_saves() {
    match crate::nosave::hold_for_event(crate::nosave::ROBBERY_PROGRAMS, true, 0) {
        Ok(()) => {
            SAVES_SINCE.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(std::time::Instant::now);
        }
        Err(e) => log!("robbery: {e}"),
    }
}

fn let_go_of_saves(why: &str) {
    if SAVES_SINCE.lock().unwrap_or_else(|p| p.into_inner()).take().is_some() || crate::nosave::event_held(crate::nosave::ROBBERY_PROGRAMS) {
        log!("robbery: save hold for started robberies let go: {why}");
    }
    let _ = crate::nosave::hold_for_event(crate::nosave::ROBBERY_PROGRAMS, false, crate::eventlaunch::SAVE_GRACE);
}

/// Why the robberies' save hold should end now (pure): `listed` robberies on the started list,
/// `live` of them still running (None: the threads cannot be read in this build).
fn saves_hold_over(listed: usize, live: Option<usize>, age: Duration) -> Option<&'static str> {
    if listed == 0 {
        Some("no started robbery left")
    } else if live == Some(0) {
        Some("the started robberies ended")
    } else if age >= SAVES_FOR {
        Some("time is up")
    } else {
        None
    }
}

/// Worker tick: ends the robberies' save hold once nothing we started runs (read only).
fn saves_tick(g: &Game) {
    if !crate::nosave::event_held(crate::nosave::ROBBERY_PROGRAMS) {
        return;
    }
    let ids: Vec<u64> = started().iter().map(|s| s.1).collect();
    let live = crate::randevents::all_threads(g).map(|t| ids.iter().filter(|&&id| t.iter().any(|t| u64::from(t.0) == id)).count());
    let age = SAVES_SINCE.lock().unwrap_or_else(|p| p.into_inner()).map_or(Duration::ZERO, |t| t.elapsed());
    if let Some(why) = saves_hold_over(ids.len(), live, age) {
        let_go_of_saves(why);
    }
}

/// How many started programs are still on the list (not yet stopped).
pub fn pending() -> usize {
    started().len()
}

pub fn keep_label() -> String {
    format!("{}: {}", tr("Keep robberies running"), KEEP_N.load(Ordering::Relaxed))
}

pub fn set_keep(n: usize) -> String {
    KEEP_N.store(n.min(5), Ordering::Relaxed);
    keep_label()
}

pub fn label(t: usize) -> String {
    match t {
        CHECK => tr("Check robbery programs").into(),
        KEEP => keep_label(),
        STOP => tr("Stop robberies I started").into(),
        SCHED => format!("{}: {}", tr("Robbery schedule"), mode_name(MODE.load(Ordering::Relaxed) % MODES_N)),
        EVERY => format!("{}: {}", tr("Schedule every"), tr("{n} min").replacen("{n}", &EVERY_MIN.load(Ordering::Relaxed).to_string(), 1)),
        HOUR => format!("{}: {:02}:00", tr("Schedule at game hour"), HOUR_AT.load(Ordering::Relaxed)),
        PICK => format!("{}: {}", tr("Scheduled robbery"), pick_name(PICK_I.load(Ordering::Relaxed))),
        COOL => format!("{}: {}", tr("Robbery cooldown"), tr("{n} min").replacen("{n}", &COOL_MIN.load(Ordering::Relaxed).to_string(), 1)),
        RESET_CD => tr("Reset robbery cooldowns").into(),
        STATUS => tr("Refresh robbery status").into(),
        t @ FIRST..END => format!("{} {}: {} ({})", tr("Start"), kind_name(TARGETS[t - FIRST].0), TARGETS[t - FIRST].1, state(t - FIRST)),
        _ => String::new(),
    }
}

pub fn help(t: usize) -> &'static str {
    match t {
        CHECK => tr("Counts which robbery programs the game has"),
        KEEP => tr("0 to 5: restarts free-roam stickups, smash and grabs, store and illegal jobs every 30 s (experimental)"),
        STOP => tr("Ends every robbery program worldsmith started"),
        SCHED => tr("Left / Right: off, every N real minutes, or when the game clock reaches the hour below (saved)"),
        EVERY => tr("Left / Right: minutes between scheduled robberies (real time, saved)"),
        HOUR => tr("Left / Right: game hour at which the scheduler starts one robbery (saved)"),
        PICK => tr("Left / Right: what the scheduler starts: free-roam in turn, a random one, or one robbery (saved)"),
        COOL => tr("Left / Right: worldsmith's own wait before the scheduler starts the same robbery again (the game's cooldown was not found)"),
        RESET_CD => tr("Clears worldsmith's cooldown on every robbery (the game's own state is untouched)"),
        STATUS => tr("Checks which robbery programs the game has and has loaded; rows show it with cooldown and last start"),
        _ => tr("Starts this robbery program now if the game has it loaded (experimental, no teleport: locations unknown)"),
    }
}

pub fn activate(g: &Game, t: usize) -> String {
    match t {
        CHECK => check(),
        KEEP => set_keep((KEEP_N.load(Ordering::Relaxed) + 1) % 6),
        STOP => stop_all(),
        SCHED | EVERY | HOUR | PICK | COOL => step(t, true),
        RESET_CD => reset_cooldown(None),
        STATUS => refresh(),
        t @ FIRST..END => {
            if let Err(e) = crate::randevents::mission_guard(TARGETS[t - FIRST].1, false) {
                return e;
            }
            let Some(c) = crate::randevents::claim(hash(t - FIRST)) else { return tr("{name} is already starting").replacen("{name}", TARGETS[t - FIRST].1, 1) };
            let g = *g;
            crate::background(move || {
                let _c = c;
                log!("robbery: {}", start(Some(&g), t - FIRST, DEFAULT_STACK, false));
            });
            tr("starting {name}...").replacen("{name}", TARGETS[t - FIRST].1, 1)
        }
        _ => String::new(),
    }
}

/// Worker tick: the save hold, keep-running, then the scheduler.
pub fn tick(g: &Game) {
    saves_tick(g);
    keep_tick();
    if !crate::stopping() {
        sched_tick(g);
    }
}

fn keep_tick() {
    let want = KEEP_N.load(Ordering::Relaxed);
    // nothing is restarted while a mission runs (start would refuse each one anyway)
    if want == 0 || crate::stopping() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 30 {
        return;
    }
    // after the 30 s check: off the script thread the mission check asks the script threads
    // and may wait half a second
    if crate::mission::running() {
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
        if crate::lang::english(|| start(None, i, DEFAULT_STACK, false)).contains("started (") {
            have += 1;
        }
    }
}

/// Dev commands from mods\worldsmith\robcmd.txt (one per line, file removed after):
/// `rob list` | `rob check` | `rob status` | `rob start <program> [stack]` | `rob keep <n>` |
/// `rob stop` | `rob sched off|every <min>|hour <h>|now` | `rob pick rotate|random|<program>` |
/// `rob cooldown <min>` | `rob reset [program]` | `rob tp <program>` (first spot in eventspots.txt).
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
        let out = run_line(g, line);
        log!("robcmd: {line} -> {out}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What follows `rob start <program>`: an optional stack number, then an optional `force`.
/// Anything else is refused (a mistyped stack used to start with the default one).
fn start_args(w: &[&str]) -> Option<(u64, bool)> {
    let (w, force) = match w.split_last() {
        Some((&"force", rest)) => (rest, true),
        _ => (w, false),
    };
    match w {
        [] => Some((DEFAULT_STACK, force)),
        [s] => s.parse().ok().map(|s| (s, force)),
        _ => None,
    }
}

/// What run_line takes (also `/help rob`).
pub(crate) const USAGE: &str = "rob list|check|status|stop|keep <n>|start <program> [stack] [force]|sched off|sched every <min>|sched hour <h>|sched now|pick rotate|random|<program>|cooldown <min>|reset [program]|tp <program> [force]";

/// One command line, as the file channel and the chat box run it.
pub(crate) fn run_line(g: &Game, line: &str) -> String {
    let w: Vec<&str> = line.split_whitespace().collect();
    match w.as_slice() {
        ["rob", "list"] => TARGETS.iter().map(|t| format!("{}={}", t.0, t.1)).collect::<Vec<_>>().join(", "),
        ["rob", "check"] => check(),
        ["rob", "stop"] => stop_all(),
        ["rob", "keep", n] => set_keep(n.parse().unwrap_or(0)),
        ["rob", "status"] => {
            let head = refresh();
            let rows: Vec<String> = (0..TARGETS.len()).map(|i| format!("{}: {}", TARGETS[i].1, state(i))).collect();
            format!("{head}; {}", rows.join("; "))
        }
        ["rob", "sched", "off"] => set_mode(0),
        ["rob", "sched", "every", m] => match m.parse::<u64>() {
            Ok(m) if (1..=1440).contains(&m) => {
                EVERY_MIN.store(m, Ordering::Relaxed);
                set_mode(1);
                format!("{}, {}", label(SCHED), label(EVERY))
            }
            _ => "minutes 1 to 1440".into(),
        },
        ["rob", "sched", "hour", h] => match h.parse::<u64>() {
            Ok(h) if h < 24 => {
                HOUR_AT.store(h, Ordering::Relaxed);
                set_mode(2);
                format!("{}, {}", label(SCHED), label(HOUR))
            }
            _ => "hour 0 to 23".into(),
        },
        ["rob", "sched", "now"] => fire(g, now()),
        ["rob", "pick", which] => {
            let k = match *which {
                "rotate" => Some(0),
                "random" => Some(1),
                n => index(n).map(|i| i + 2),
            };
            match k {
                Some(k) => {
                    PICK_I.store(k, Ordering::Relaxed);
                    label(PICK)
                }
                None => format!("no robbery program {which}"),
            }
        }
        ["rob", "cooldown", m] => match m.parse::<u64>() {
            Ok(m) if m <= 1440 => {
                COOL_MIN.store(m, Ordering::Relaxed);
                label(COOL)
            }
            _ => "minutes 0 to 1440".into(),
        },
        ["rob", "tp", name, f @ ..] if matches!(f, [] | ["force"]) => match index(name) {
            Some(i) => match (crate::randevents::mission_guard(TARGETS[i].1, !f.is_empty()), crate::randevents::spots(TARGETS[i].1).first()) {
                (Err(e), _) => e,
                (Ok(()), Some(&p)) => {
                    crate::randevents::remember_here(g);
                    format!("{}; {}", crate::teleports::to_point(g, p, TARGETS[i].1), crate::randevents::back_note())
                }
                (Ok(()), None) => format!("{}: no spot in eventspots.txt", TARGETS[i].1),
            },
            None => format!("no robbery program {name}"),
        },
        ["rob", "reset"] => reset_cooldown(None),
        ["rob", "reset", name] => match index(name) {
            Some(i) => reset_cooldown(Some(i)),
            None => format!("no robbery program {name}"),
        },
        ["rob", "start", name, rest @ ..] => match (index(name), start_args(rest)) {
            (Some(i), Some((stack, force))) => start(Some(g), i, stack, force),
            (Some(_), None) => "rob start <program> [stack] [force]".into(),
            (None, _) => format!("no robbery program {name}"),
        },
        _ => format!("usage: {USAGE}"),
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
    fn cooldown_settings_round_trip() {
        use super::*;
        record(3, true);
        assert!(cooldown_left(3, now()) > 0 || COOL_MIN.load(Ordering::Relaxed) == 0);
        let s = to_settings();
        let text = s.clone();
        let get = move |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string);
        reset_cooldown(Some(3));
        assert_eq!(cooldown_left(3, now()), 0);
        from_settings(&get);
        assert!(runs()[3].last_ok != 0 && runs()[3].runs >= 1);
        assert!(state(3).contains("last ok"));
        reset_cooldown(None);
        assert_eq!(cooldown_left(3, now()), 0);
    }

    /// Every robbery and event row's help, and the slider values shown, has a translation in every locale.
    #[test]
    fn robbery_and_event_rows_are_translated() {
        use super::*;
        let mut keys: Vec<&str> = IDS.iter().map(|&t| crate::lang::english(|| help(t))).collect();
        keys.extend((1..MODES_N).map(mode_name));
        keys.extend(["next free-roam in turn", "random free-roam", "Stop event", "start here", "teleport to event spot", "teleport, then start"]);
        keys.extend(crate::randevents::IDS.iter().map(|&t| crate::lang::english(|| crate::randevents::help(t))));
        for l in crate::lang::LANGS {
            for k in &keys {
                assert!(l.strings.iter().any(|e| e.0 == *k), "{}: no translation for {k:?}", l.code);
            }
        }
    }

    #[test]
    fn hour_mode_reads_the_clock_at_most_every_few_seconds() {
        use super::*;
        HOUR_READ.store(0, Ordering::Relaxed);
        assert!(hour_read_due(1000));
        assert!(!hour_read_due(1000));
        assert!(!hour_read_due(1000 + HOUR_EVERY - 1));
        assert!(hour_read_due(1000 + HOUR_EVERY));
        // a clock that went back does not stall the reads
        assert!(hour_read_due(10));
    }

    #[test]
    fn cycle_steps_through_and_snaps_odd_values() {
        assert_eq!(super::cycle(15, &super::EVERYS, true), 30);
        assert_eq!(super::cycle(5, &super::EVERYS, false), 120);
        assert_eq!(super::cycle(7, &super::EVERYS, true), 10);
        assert_eq!(super::cycle(7, &super::EVERYS, false), 5);
    }

    #[test]
    fn robberies_have_the_mission_check_and_strict_arguments() {
        use super::start_args;
        assert_eq!(start_args(&[]), Some((super::DEFAULT_STACK, false)));
        assert_eq!(start_args(&["force"]), Some((super::DEFAULT_STACK, true)));
        assert_eq!(start_args(&["7", "force"]), Some((7, true)));
        assert_eq!(start_args(&["7x"]), None, "a typo starts nothing");
        assert_eq!(start_args(&["7", "8"]), None);
        // start (menu rows, scheduler, keep running, rob start), the scheduler and rob tp check
        let src = include_str!("robbery.rs");
        for f in ["pub fn start(", "fn fire(", "pub fn activate("] {
            let at = src.find(f).unwrap();
            let body = &src[at..at + src[at..].find("\n}").unwrap()];
            assert!(body.contains("mission_guard("), "{f}");
        }
        assert!(src.contains("[\"rob\", \"tp\", name, f @ ..]"));
    }

    #[test]
    fn started_robberies_hold_saves_until_they_end() {
        use super::{SAVES_FOR, saves_hold_over};
        use std::time::Duration;
        let s = Duration::from_secs;
        assert_eq!(saves_hold_over(1, Some(1), s(5)), None);
        assert_eq!(saves_hold_over(2, None, s(60)), None, "threads unreadable: kept until stop or timeout");
        assert!(saves_hold_over(0, None, s(5)).is_some(), "rob stop emptied the list");
        assert!(saves_hold_over(2, Some(0), s(5)).is_some(), "they ended by themselves");
        assert!(saves_hold_over(1, Some(1), SAVES_FOR).is_some(), "time is up");
        // both start paths put the hold up once a thread is listed, and stop and the tick let go
        let src = include_str!("robbery.rs");
        let body = |f: &str| {
            let at = src.find(f).unwrap();
            &src[at..at + src[at..].find("\n}").unwrap()]
        };
        let start = body("pub fn start(");
        assert_eq!(start.matches("hold_saves();").count(), 2, "the loaded start and the resident restart");
        assert!(start.find("nosave::install()").unwrap() < start.find("request_and_start(").unwrap(), "no hooks, no start");
        assert!(body("pub fn stop_all(").contains("let_go_of_saves("));
        assert!(body("pub fn tick(").contains("saves_tick(g)"));
        // unload: stop_all at unload, then nosave::remove drops every hold
        assert!(include_str!("lib.rs").contains("(&robbery::pending, &robbery::stop_all)"));
    }

    #[test]
    fn no_robbery_starts_without_the_save_blocker() {
        // no game here, so the save hooks cannot go in: refused before anything is tried or noted
        let i = super::index("bankheistfinale").unwrap();
        let before = super::runs()[i];
        let said = super::start(None, i, super::DEFAULT_STACK, true);
        assert!(said.contains(crate::lang::tr("not done: the save blocker could not be installed, so nothing was changed")), "{said}");
        assert_eq!(super::runs()[i], before, "a refused start is not a failed try");
        assert!(!crate::nosave::event_held(crate::nosave::ROBBERY_PROGRAMS));
        // letting go of a hold that is not on does nothing and never puts the hooks in
        super::let_go_of_saves("test");
        assert!(!crate::nosave::event_held(crate::nosave::ROBBERY_PROGRAMS));
    }

    #[test]
    fn every_row_has_a_label() {
        for &i in &super::IDS {
            assert!(!super::label(i).is_empty(), "{i}");
        }
        assert!(super::END <= crate::randevents::BASE);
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
