// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! World > Random events: start one of the game's ambient / emergent event programs on demand,
//! stop what we started. EXPERIMENTAL. The request returns an async task that must be pinned and
//! polled (see ensure_loaded); dropping it was why no event program ever loaded. See mod-src\EVENTS.md.
//!
//! The game launches every script program through one helper in the shared library
//! (program 0x08D17348, func_74470A then func_4B6DD1 / Method_12 of type_CD10FB42B0891F79):
//!   1. `_0xC1D326E309B1F532(hash, cancelToken, typeof(type_4EA3FF3F5A0CAF96).TypeHandle)`
//!      requests the program and returns an awaitable (we do not await it, we poll instead);
//!   2. `START_NEW_SCRIPT_WITH_NAME_HASH(hash, args, stack, flags)` runs it (kind 0 of the
//!      launch descriptor Cells3 {kind, hash, stack}); kind 1 uses `_START_NEW_SCRIPT_WITH_ARGS`;
//!   3. `SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED`.
//! No event program hash is pushed by any other script: the event programs are chosen from data
//! (world points / script areas in the map data), not from a script table, so we start them by
//! name hash here. Each event script places itself around the player (it reads the player's
//! position at start), so no teleport is offered.

use crate::locate::Game;
use crate::log;
use crate::scriptthread::{self as st, native};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const REQUEST_SCRIPT_ASYNC: u64 = 0xC1D3_26E3_09B1_F532;
const HAS_SCRIPT_WITH_NAME_HASH_LOADED: u64 = 0xBB37_C9E0_E033_A2A5;
const START_NEW_SCRIPT_WITH_NAME_HASH: u64 = 0x5ACC_C56D_14E3_983C;
const SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED: u64 = 0x9837_C9E1_AF8D_C5EA;
const DOES_SCRIPT_WITH_NAME_HASH_EXIST: u64 = 0x609D_7D7B_5CB1_768B;
const IS_THREAD_ACTIVE: u64 = 0x2705_9BE8_B916_51C9;
const TERMINATE_THREAD: u64 = 0xBF15_E5AD_7812_AD51;
/// The type handle the shared launcher passes to the request (type_4EA3FF3F5A0CAF96).
const REQUEST_TYPE: u64 = 0x4EA3_FF3F_5A0C_AF96;
/// GTA V's default; the VI launch descriptor's stack (Cells3 f_8) comes from data and is unknown.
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

/// (friendly name, program). Robberies live in robbery.rs (Story > Robberies) and are left out.
pub const EVENTS: [(&str, &str); 60] = [
    ("Street race challenger (green car, freeway)", "freewaychallenge"),
    ("Street racer meet", "streetracermeet"),
    ("Freeway chase", "freewaychase"),
    ("Street fight challenge", "fightchallenge"),
    ("Basketball challenge (downtown)", "basketballchallengedowntown"),
    ("Drone race", "dronerace"),
    ("Vehicle racing", "vehicleracing"),
    ("Car crash", "carcrash"),
    ("Car bomb", "carbomb"),
    ("Highway heist accident", "highwayheistaccident"),
    ("Emergency landing", "emergencylanding"),
    ("Emergency landing (Kolt)", "emergencylandingkolt"),
    ("Boat disaster", "boatdisaster"),
    ("Stalled watercraft", "stalledwatercraft"),
    ("Stuck vehicle", "stuckvehicle"),
    ("Pilot car", "pilotcar"),
    ("Hunting accident", "huntingaccident"),
    ("Bridge jumpers", "bridgejumpers"),
    ("Runaway cow", "runawaycow"),
    ("Visit the cow", "visitcow"),
    ("Dog thief", "dogthief"),
    ("Watercraft dog", "watercraftdog"),
    ("Feral pet house", "feralpethouse"),
    ("Mugging (mobility scooter)", "muggingmobilityscooter"),
    ("Alley ambush", "alleyambush"),
    ("Drive-by (AI)", "drivebyai"),
    ("Drive-by on you", "drivebyplayer"),
    ("Vehicle hit squad", "vehiclehitsquad"),
    ("Carjacking fight back", "carjackingfightback"),
    ("Carjacking cat", "carjackingcat"),
    ("Your car gets carjacked", "playervehiclecarjacking"),
    ("Gang escape", "gangescape"),
    ("Gang execution", "gangexecution"),
    ("Gang car following you", "gangcarfollow"),
    ("Gang initiation", "ganginitiation"),
    ("Cop pat-down", "coppatdown"),
    ("Cops scatter", "copscatter"),
    ("Rogue deputy", "roguedeputyemergent"),
    ("SWAT raid", "swatraid"),
    ("Sniper target", "emergentsnipertarget"),
    ("Gun owner", "emergentgunowner"),
    ("Senior vigilante", "seniorvigilante"),
    ("Killer Karen confrontation", "killerkarenconfrontation"),
    ("Busybody neighbour", "busybodyneighbournemesis"),
    ("Gas pump confrontation", "gasfillupconfrontation"),
    ("Drive-thru meltdown", "drivethrumeltdown"),
    ("Nervous clerk", "nervousclerk"),
    ("Cashier quits", "cashierquits"),
    ("Cashier selfie", "cashierselfie"),
    ("Busted cheater", "bustedcheater"),
    ("Separated couple", "separatedcouple"),
    ("Naked John", "nakedjohn"),
    ("Tourist photo", "touristphoto"),
    ("Dumpster ped", "dumpsterped"),
    ("Creepy clown (elevator)", "creepyclownelevator"),
    ("Freeway protests", "freewayprotests"),
    ("Yard sale", "yardsale"),
    ("Bulletproof demonstration", "bulletproofdemonstration"),
    ("UFO seeker", "ufoseeker"),
    ("Haunted freeway", "hauntedfreeway"),
];

pub const BASE: usize = 3400;
pub const STOP: usize = BASE;
pub const FIRST: usize = BASE + 1;
pub const END: usize = FIRST + EVENTS.len();
pub const IDS: [usize; 1 + EVENTS.len()] = {
    let mut a = [0; 1 + EVENTS.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

/// (event index, thread id) of what we started.
static STARTED: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
/// Our own start threads (off the menu thread), joined on unload.
static THREADS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

fn hash(i: usize) -> u64 {
    u64::from(joaat(EVENTS[i].1))
}

fn has_request_type() -> bool {
    crate::scriptspawn::owns(REQUEST_TYPE)
}

pub fn index(name: &str) -> Option<usize> {
    let n = name.to_ascii_lowercase();
    EVENTS.iter().position(|e| e.1 == n).or_else(|| EVENTS.iter().position(|e| e.1.contains(&n) || e.0.to_ascii_lowercase().contains(&n)))
}

/// Script-thread wait for our calls (start threads, menu Stop, Reset everything, unload): a job not
/// started within 1 s is dropped, so a stalled script thread cannot hold unload or the menu for 5 s.
const WAIT: Duration = Duration::from_secs(1);

/// STARTED is only changed on the script thread (start and stop_all run there in order), so an
/// event started just before a stop is stopped too; tolerate poisoning on the game's thread.
fn started() -> std::sync::MutexGuard<'static, Vec<(usize, u64)>> {
    STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn loaded(h: u64) -> Option<bool> {
    st::call_for(WAIT, move || native(HAS_SCRIPT_WITH_NAME_HASH_LOADED, &[h]).map(|r| r[0] & 0xff != 0)).flatten()
}

/// Loads program `h` and waits until HAS_SCRIPT_WITH_NAME_HASH_LOADED is true.
///
/// The request (0xC1D326E309B1F532) does not load anything by itself: like the vehicle and outfit
/// requests it creates an async task object (type 0x4EA3FF3F5A0CAF96) and returns it. A task
/// nobody holds is dropped by the game before it is scheduled, so the old code (which called the
/// request and threw the result away) never saw the program load. scriptspawn::run_task makes the
/// same call on a thread that owns the type, pins the returned task the way the game's own
/// `await` does, and polls it to completion on that same script thread.
/// Program hashes with a menu start in flight (events and robberies). One press = one load: a
/// second press while it loads is refused instead of starting another thread and request.
static IN_FLIGHT: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Held by a start job; removes its hash when dropped (also on panic).
pub(crate) struct Claim(u64);

impl Drop for Claim {
    fn drop(&mut self) {
        IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner()).retain(|&x| x != self.0);
    }
}

/// None if a start of program `h` is already in flight.
pub(crate) fn claim(h: u64) -> Option<Claim> {
    let mut v = IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner());
    if v.contains(&h) {
        return None;
    }
    v.push(h);
    Some(Claim(h))
}

pub fn ensure_loaded(g: &Game, h: u64) -> Result<(), &'static str> {
    if loaded(h) == Some(true) {
        return Ok(());
    }
    let r = crate::scriptspawn::run_task(g, has_request_type, REQUEST_TYPE, REQUEST_SCRIPT_ASYNC, move |tok| vec![h, 0, u64::from(tok)]);
    log!("events: request {h:#x} task -> {}", if r.is_some() { "done" } else { "failed or timed out" });
    for _ in 0..50 {
        if crate::stopping() {
            return Err("unloading, not started");
        }
        if loaded(h) == Some(true) {
            return Ok(());
        }
        if !crate::nap(Duration::from_millis(100)) {
            break;
        }
    }
    Err("program did not load (see worldsmith.log scriptspawn lines)")
}

pub fn start(g: &Game, i: usize, stack: u64) -> String {
    let (name, prog) = EVENTS[i];
    let h = hash(i);
    match st::call_for(WAIT, move || native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[h]).map(|r| r[0] & 0xff != 0)).flatten() {
        Some(true) => {}
        Some(false) => return format!("{name}: program {prog} not in the game files"),
        None => return format!("{name}: script thread busy or command not bound"),
    }
    if let Err(e) = ensure_loaded(g, h) {
        return format!("{name}: {e}");
    }
    let r = st::call_for(WAIT, move || {
        // unload has begun (its stop_all may already have run): start nothing new
        if crate::stopping() {
            return None;
        }
        let args = [0u64; 8];
        let t = native(START_NEW_SCRIPT_WITH_NAME_HASH, &[h, args.as_ptr() as u64, stack, 0]).map(|r| r[0] as u32 as u64);
        native(SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &[h]);
        if let Some(t) = t.filter(|&t| t != 0) {
            started().push((i, t));
        }
        t
    })
    .flatten();
    match r {
        Some(0) | None => format!("{name}: start refused"),
        Some(t) => {
            log!("events: started {prog} ({h:#x}) thread {t} stack {stack}");
            format!("{name} started")
        }
    }
}

/// Menu Stop, Reset everything and unload. The list is taken on the script thread; if the job
/// does not run, the list is kept for the next try.
pub fn stop_all() -> String {
    let r = st::call_for(WAIT, || {
        let ids = std::mem::take(&mut *started());
        let mut n = 0;
        for (_, t) in ids {
            if native(IS_THREAD_ACTIVE, &[t, 0]).is_some_and(|r| r[0] & 0xff != 0) {
                native(TERMINATE_THREAD, &[t]);
                n += 1;
            }
        }
        n
    });
    match r {
        Some(n) => format!("stopped {n} event(s)"),
        None => format!("events not stopped, script thread busy ({} kept)", started().len()),
    }
}

/// How many started programs are still on the list (not yet stopped).
pub fn pending() -> usize {
    started().len()
}

pub fn label(t: usize) -> String {
    match t {
        STOP => "Stop event".into(),
        t @ FIRST..END => EVENTS[t - FIRST].0.into(),
        _ => String::new(),
    }
}

pub fn help(t: usize) -> &'static str {
    match t {
        STOP => "Ends every random event worldsmith started",
        _ => "Starts this random event around you now (experimental; some only make sense on a road, freeway or in water)",
    }
}

pub fn activate(g: &Game, t: usize) -> String {
    match t {
        STOP => stop_all(),
        t @ FIRST..END => {
            // Loading can take seconds: run off the menu thread.
            let Some(c) = claim(hash(t - FIRST)) else { return format!("{} is already starting", EVENTS[t - FIRST].0) };
            let g = *g;
            crate::background(move || {
                let _c = c;
                let out = start(&g, t - FIRST, DEFAULT_STACK);
                log!("events: {out}");
            });
            format!("starting {}...", EVENTS[t - FIRST].0)
        }
        _ => String::new(),
    }
}

const SHUTDOWN_WAIT: Duration = Duration::from_secs(10);

/// On unload, after lib's STOP is set (`crate::nap` then returns false) and scriptthread::remove
/// has closed the queue (pending calls return at once): wait up to SHUTDOWN_WAIT for our start
/// threads.
pub fn shutdown() {
    let v = std::mem::take(&mut *THREADS.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    // the script thread is closed by now, so each script call returns at once and a start
    // thread ends within a step; a thread still running when the DLL goes crashes the game,
    // so the wait is generous (it is only long when something is really stuck)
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
        log!("events: {left} start thread(s) still running at unload");
    }
}

/// Dev commands from mods\worldsmith\eventcmd.txt (one per line, file removed after):
/// `event list` | `event stop` | `event <name> [stack]` (program name or part of the friendly name).
pub fn devcmd_file(g: &Game) {
    let Some(path) = crate::log::beside("eventcmd.txt") else { return };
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
            ["event", "list"] => EVENTS.iter().map(|e| e.1).collect::<Vec<_>>().join(", "),
            ["event", "stop"] => stop_all(),
            ["event", name, rest @ ..] => match index(name) {
                Some(i) => start(g, i, rest.first().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_STACK)),
                None => format!("no event {name}"),
            },
            _ => "usage: event list|stop|<name> [stack]".into(),
        };
        log!("eventcmd: {line} -> {out}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn claim_dedupes_until_dropped() {
        let h = 0x5eed_0000_1234;
        let c = super::claim(h).expect("first claim");
        assert!(super::claim(h).is_none());
        drop(c);
        assert!(super::claim(h).is_some());
    }

    #[test]
    fn joaat_matches_names_programs() {
        assert_eq!(super::joaat("freewaychallenge"), 0xE275_26D0);
        assert_eq!(super::joaat("streetracermeet"), 0xED91_2B03);
        assert_eq!(super::joaat("fightchallenge"), 0xD8EA_D8ED);
    }

    #[test]
    fn stop_keeps_the_list_when_the_job_does_not_run() {
        // no script thread in tests: call_for returns None at once
        super::started().push((0, 0xDEAD_0002));
        assert!(super::stop_all().contains("not stopped"));
        assert!(super::started().contains(&(0, 0xDEAD_0002)));
        super::started().retain(|s| s.1 != 0xDEAD_0002);
    }
}
