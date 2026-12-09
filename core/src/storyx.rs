// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Story extras: pass the current mission, reveal the map, max skills, block game saves.
//! Every row that can change story progress puts the save guard (nosave.rs) up first and refuses
//! to run when it cannot. See MISSIONS.md for what was found and what was not.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::scriptthread::{self as st, PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const BASE: usize = 3150;
pub const PASS: usize = BASE;
pub const MAP: usize = BASE + 1;
pub const SKILLS: usize = BASE + 2;
pub const BLOCK_SAVES: usize = BASE + 3;
pub const FREEROAM: usize = BASE + 4;
pub const END: usize = BASE + 5;
pub const IDS: [usize; 5] = [PASS, MAP, SKILLS, BLOCK_SAVES, FREEROAM];

/// Seconds the save guard stays up after a pass: the pass screen and the flow controller's
/// autosave come some seconds after the last stage.
const AFTER_PASS: u64 = 300;
/// Skip-checkpoint events sent at most, and the wait between them (stage transitions fade).
const MAX_SKIPS: usize = 30;
const SKIP_GAP: Duration = Duration::from_secs(5);

const SET_MINIMAP_HIDE_FOW: u64 = 0x1B95_E258_670B_3C14;
const SET_STAMINA_DEPLETION_MULTIPLIER: u64 = 0x7A27_6DB4_10A5_C2DD;
const SET_STAMINA_RECHARGE_MULTIPLIER: u64 = 0xC575_4B5B_CBA3_6066;
const SET_PED_ACCURACY: u64 = 0xE2B6_2149_8510_47A3;
const SET_PLAYER_SHOT_INACCURACY_MODIFIER: u64 = 0x0431_9582_B159_6E77;
const SET_DRIVER_ABILITY: u64 = 0xFBD0_3A3C_4E6A_0057;
const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;

static PASSING: AtomicBool = AtomicBool::new(false);

pub fn label(t: usize) -> String {
    match t {
        PASS => tr("Pass current mission").into(),
        MAP => tr("Reveal the whole map").into(),
        SKILLS => tr("Max skills").into(),
        BLOCK_SAVES => format!("{}: {}", tr("Block game saves"), if crate::nosave::held() { tr("on") } else { tr("off") }),
        FREEROAM => format!("{}: {}", tr("Freeroam"), if crate::freeroam::on() { tr("on") } else { tr("off") }),
        _ => String::new(),
    }
}

pub fn help(t: usize) -> &'static str {
    match t {
        PASS => tr("Skips stage after stage to the end (max 30). Game saves are blocked meanwhile and 5 min after; the next save you make keeps it. Back up your save first"),
        MAP => tr("Hides the map fog for this session. Saves are blocked 1 min; scripts may bring the fog back"),
        SKILLS => tr("Stamina never drains, best aim and driving for this session (not saved, reset on death or switch)"),
        BLOCK_SAVES => tr("On: every game save and autosave is refused until you turn it off. Progress is then lost on quit"),
        FREEROAM => tr("Open world only: holds back story missions, their markers and story calls, skips cutscenes. Game saves are blocked while on, so progress is lost on quit"),
        _ => "",
    }
}

pub fn activate(g: &Game, t: usize) -> String {
    match t {
        PASS => pass(g),
        MAP => reveal_map(),
        SKILLS => max_skills(),
        BLOCK_SAVES => crate::nosave::toggle_hold(),
        FREEROAM => crate::freeroam::set(g, !crate::freeroam::on()),
        _ => String::new(),
    }
}

fn player_dead() -> bool {
    st::call(|| {
        let p = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        native(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1]).map(|r| r[0] & 0xff != 0)
    })
    .flatten()
    .unwrap_or(false)
}

/// Sends the game's own skip-checkpoint (mission event 4) until no mission script takes the
/// event any more, the player dies, a skip fails, or MAX_SKIPS. Saves are blocked throughout.
pub fn pass(g: &Game) -> String {
    let _ = g;
    if !crate::mission::running() {
        return tr("no mission running").into();
    }
    if let Err(e) = crate::nosave::guard(AFTER_PASS + MAX_SKIPS as u64 * SKIP_GAP.as_secs()) {
        return e;
    }
    if PASSING.swap(true, Ordering::SeqCst) {
        return tr("already passing the mission").into();
    }
    let started = crate::background(|| {
        // also when a skip panics (the job's panic is caught and logged): without this every
        // later /passmission answered "already passing the mission" until the game was restarted
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                PASSING.store(false, Ordering::SeqCst);
            }
        }
        let _done = Done;
        let mut n = 0;
        let why = loop {
            if crate::stopping() {
                break "unloading";
            }
            if !crate::mission::running() {
                break "mission ended";
            }
            if n >= MAX_SKIPS {
                break "gave up after 30 skips";
            }
            if player_dead() {
                break "player down";
            }
            let r = crate::mission::skip_unguarded();
            if r.contains("failed") {
                break "skip failed";
            }
            n += 1;
            let end = std::time::Instant::now() + SKIP_GAP;
            while std::time::Instant::now() < end && !crate::stopping() {
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        // keep the guard up past the pass screen and the flow controller's save
        let _ = crate::nosave::guard(AFTER_PASS);
        log!("storyx: pass mission: {n} skips, stopped: {why}");
    });
    if !started {
        PASSING.store(false, Ordering::SeqCst);
        return tr("not started").into();
    }
    tr("passing the mission: skipping stages, game saves blocked").into()
}

pub fn reveal_map() -> String {
    if let Err(e) = crate::nosave::guard(60) {
        return e;
    }
    match st::call(|| native(SET_MINIMAP_HIDE_FOW, &[1])) {
        Some(Some(_)) => tr("map fog hidden (this session)").into(),
        _ => tr("map: command not run").into(),
    }
}

pub fn max_skills() -> String {
    let r = st::call(|| {
        let p = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|p| p[0] != 0)?;
        let f = |v: f32| u64::from(v.to_bits());
        let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
        let ok = [
            native(SET_STAMINA_DEPLETION_MULTIPLIER, &[p[0], p[1], f(0.0)]),
            native(SET_STAMINA_RECHARGE_MULTIPLIER, &[p[0], p[1], f(10.0)]),
            native(SET_PED_ACCURACY, &[p[0], p[1], 100]),
            native(SET_PLAYER_SHOT_INACCURACY_MODIFIER, &[player, f(0.0)]),
            native(SET_DRIVER_ABILITY, &[p[0], p[1], f(1.0)]),
        ]
        .iter()
        .filter(|r| r.is_some())
        .count();
        Some(ok)
    });
    match r.flatten() {
        Some(n) => format!("{} ({n}/5)", tr("skills maxed for this session")),
        None => tr("no player").into(),
    }
}

/// Chat: /unlock <what>.
pub fn unlock(g: &Game, what: &str) -> String {
    match what.to_ascii_lowercase().as_str() {
        "map" | "fog" => reveal_map(),
        "skills" | "skill" => max_skills(),
        "weapons" | "vehicles" | "properties" | "collectibles" => {
            let _ = g;
            format!("{what}: {}", tr("not available: no safe setter was found (see MISSIONS.md)"))
        }
        _ => "unlock: map, skills (weapons, vehicles, properties, collectibles: not available)".into(),
    }
}
