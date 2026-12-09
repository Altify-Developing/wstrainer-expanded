// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Freeroam mode (Story > Freeroam, chat `/freeroam on|off`, saved as `freeroam=1`).
//!
//! What was looked for first: a native or global that turns the story flow off. None was found:
//! the game's command list has no flow switch (only a flow flag getter, character.rs), and the
//! story flow lives in script programs (`story000` passes the story's program hashes to the
//! shared `gamemodes` program, a registry and gate, not a launcher; see EVENTS-ALL.md). Stopping
//! `story000` or `gamemodes` would stop far more than missions (shops, events, the game mode
//! itself), so they are left alone.
//!
//! What it does instead, while on:
//! - holds back a short list of story programs by name hash: every second, a live script thread
//!   running one of them is terminated (TERMINATE_THREAD, as events.rs's Stop event does).
//!   The list: the story hubs (mission trigger points and their map markers) and the two
//!   story phone-call programs found by name. Read-only checks first (the script thread table,
//!   as events.rs reads it); nothing is written to game memory.
//! - skips cutscenes the moment one plays (the "Skip cutscenes" row's method).
//! - keeps game saves blocked (nosave.rs), so nothing it changes reaches the save file.
//! - refuses to turn on during a mission (finish or quit it first).
//!
//! Off: freeroam stops holding; the game starts its programs again when it next wants them.
//! worldsmith does not start them itself (their start arguments are not known). If missions do
//! not come back, loading the last save does it: nothing was saved while freeroam was on.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::scriptthread::{self as st, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const IS_THREAD_ACTIVE: u64 = 0x2705_9BE8_B916_51C9;
const TERMINATE_THREAD: u64 = 0xBF15_E5AD_7812_AD51;

/// Programs held back while freeroam is on (name, program hash = joaat of the name).
pub const HELD: [(&str, u32); 3] = [
    ("storyhubs", crate::actions::joaat("storyhubs")),
    ("moteldancerphonecall", crate::actions::joaat("moteldancerphonecall")),
    ("motelmanagerphonecall", crate::actions::joaat("motelmanagerphonecall")),
];

/// Seconds the save guard stays up after freeroam goes off (programs coming back may queue a save).
const GRACE: u64 = 120;

static ON: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);
/// Threads stopped per program since freeroam went on.
static STOPPED: Mutex<[u32; HELD.len()]> = Mutex::new([0; HELD.len()]);
static BLIND: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn status() -> String {
    let n: u32 = STOPPED.lock().unwrap().iter().sum();
    if on() {
        format!("{}: {} ({} {n}); {}", tr("Freeroam"), tr("on"), tr("story programs stopped"), crate::nosave::status())
    } else {
        format!("{}: {}", tr("Freeroam"), tr("off"))
    }
}

pub fn set(g: &Game, want: bool) -> String {
    if want == on() {
        return status();
    }
    if want {
        if crate::mission::running() {
            return tr("Freeroam: finish or quit the current mission first").into();
        }
        if let Err(e) = crate::nosave::hold_for_freeroam(true, 0) {
            return e;
        }
        *STOPPED.lock().unwrap() = [0; HELD.len()];
        BLIND.store(false, Ordering::Relaxed);
        ON.store(true, Ordering::SeqCst);
        log!("freeroam: on (saves blocked, holding {})", HELD.iter().map(|h| h.0).collect::<Vec<_>>().join(", "));
        hold(g);
        tr("Freeroam on: story missions, their markers and story calls are held back; game saves are blocked").into()
    } else {
        ON.store(false, Ordering::SeqCst);
        let _ = crate::nosave::hold_for_freeroam(false, GRACE);
        log!("freeroam: off ({} story program thread(s) were stopped)", STOPPED.lock().unwrap().iter().sum::<u32>());
        tr("Freeroam off: the story comes back as the game restarts it; if it does not, load your last save").into()
    }
}

/// Worker tick: once a second while on, stop any held program that is running.
pub fn tick(g: &Game) {
    if !on() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 1000, Ordering::Relaxed);
    hold(g);
}

fn hold(g: &Game) {
    let mut live: Vec<(usize, u32)> = Vec::new();
    for (i, &(_, h)) in HELD.iter().enumerate() {
        match crate::randevents::threads_of(g, u64::from(h)) {
            Some(v) => live.extend(v.into_iter().map(|t| (i, t))),
            None => {
                if !BLIND.swap(true, Ordering::Relaxed) {
                    log!("freeroam: this game build's script thread table is not recognised: nothing is held back");
                }
                return;
            }
        }
    }
    if live.is_empty() {
        return;
    }
    let done = st::call_for(st::POLL, move || {
        live.into_iter()
            .filter(|&(_, t)| native(IS_THREAD_ACTIVE, &[u64::from(t), 0]).is_some_and(|r| r[0] & 0xff != 0))
            .inspect(|&(_, t)| {
                native(TERMINATE_THREAD, &[u64::from(t)]);
            })
            .collect::<Vec<_>>()
    });
    for (i, t) in done.unwrap_or_default() {
        STOPPED.lock().unwrap()[i] += 1;
        log!("freeroam: stopped {} (thread {t})", HELD[i].0);
    }
}

/// Script thread, every frame: cutscenes are skipped while freeroam is on.
pub fn frame() {
    if on() {
        crate::toggles::skip_cutscene();
    }
}

pub fn to_settings() -> String {
    format!("freeroam={}\n", u8::from(on()))
}

pub fn from_settings(g: &Game, v: Option<&str>) {
    if v == Some("1") && !on() {
        let r = set(g, true);
        log!("freeroam: from settings: {r}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn held_hashes_are_the_known_program_hashes() {
        // program hashes as the names list has them (EVENTS-ALL.md's source)
        let want = [0x074C_5C69u32, 0x010A_7B89, 0x4F92_9213];
        for ((name, h), w) in super::HELD.iter().zip(want) {
            assert_eq!(*h, w, "{name}");
        }
    }
}
