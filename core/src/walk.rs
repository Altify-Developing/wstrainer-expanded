// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Walk styles for you and a selected person (the Director's selection, else the nearest person
//! within 15 m). GTA VI has no V-style movement clip set command: its scripts pick a walk with a
//! loco motion type (a joaat name such as "injured" or "scared") or an emotional loco preset
//! ("default_tired"), both found by matching the hashes its scripts pass. Plus pace and drunk.
//! Experimental.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const SET_PED_MOVE_RATE_OVERRIDE: u64 = 0x5AF5_C62E_F7A4_07F0;
const CLEAR_PED_MOVE_RATE_OVERRIDE: u64 = 0xA61F_8F08_4BE6_748A;
const SET_PED_MAX_MOVE_BLEND_RATIO: u64 = 0xBD88_2D14_6BFE_0D2D;
const CLEAR_PED_MAX_MOVE_BLEND_RATIO: u64 = 0x213B_0A1D_34B2_79B2;
const SET_PED_DESIRED_LOCO_MOTION_TYPE: u64 = 0x1333_4B63_760A_1852;
const CLEAR_PED_DESIRED_LOCO_MOTION_TYPE: u64 = 0x2705_DD77_A708_24A4;
const CLEAR_PED_WALK_STYLE: u64 = 0xBA5F_D42B_D017_8906;
const SET_PED_DRUNKNESS: u64 = 0xA4FB_052C_BF93_30AA;
const RESET_PED_DRUNKNESS: u64 = 0x11F9_F41C_1A1C_8E20;
/// The scripts call it as (hash, ped) before setting a loco type; 3 cells.
const REQUEST_PED_VIA_MOTION_TYPE_ASSET: u64 = 0x656E_61FC_0815_DAF4;
/// (ped, preset hash, other ped or 0, duration -1, 4): 7 cells, the scripts' only form.
const PED_EMOTIONAL_PRESET_LOCO_MOTION: u64 = 0xB74A_8687_554F_AF25;
const PED_CLEAR_LOCO_MOTION: u64 = 0xD450_80B2_6CA3_091B;

pub const BASE: usize = 4040;
pub const YOU: usize = BASE;
pub const THEM: usize = BASE + 1;
pub const END: usize = BASE + 2;
pub const IDS: [usize; 2] = [YOU, THEM];

const N: usize = 19;
const GAME: usize = 0;
const STROLL: usize = 1;
const BRISK: usize = 2;
const HURRIED: usize = 3;
const WALK_ONLY: usize = 4;
const DRUNK: usize = 5;
const INJURED: usize = 6;
/// Loco motion types the game's scripts set (hashes matched at the call sites).
const LOCO: [(usize, &str); 7] = [(7, "normal"), (8, "relaxed"), (9, "slow"), (10, "sad"), (11, "nervous"), (12, "scared"), (13, "angry")];
const DAZED: usize = 14;
/// Emotional loco presets the scripts play (`default_*`).
const PRESET: [(usize, &str); 4] = [(15, "default_tired"), (16, "default_exhausted"), (17, "default_brave"), (18, "default_cautious")];

fn loco_hash(k: usize) -> Option<u32> {
    match k {
        INJURED => Some(crate::actions::joaat("injured")),
        DAZED => Some(crate::actions::joaat("dazed")),
        _ => LOCO.iter().find(|e| e.0 == k).map(|e| crate::actions::joaat(e.1)),
    }
}

fn preset_hash(k: usize) -> Option<u32> {
    PRESET.iter().find(|e| e.0 == k).map(|e| crate::actions::joaat(e.1))
}

static MINE: AtomicUsize = AtomicUsize::new(GAME);
static THEIRS: AtomicUsize = AtomicUsize::new(GAME);
/// The other person: (handle, style).
static OTHER: Mutex<Option<([u64; 2], usize)>> = Mutex::new(None);

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn name(k: usize) -> &'static str {
    match k {
        STROLL => tr("Slow stroll"),
        BRISK => tr("Brisk"),
        HURRIED => tr("Hurried"),
        WALK_ONLY => tr("Walk only"),
        DRUNK => tr("Drunk"),
        INJURED => tr("Injured"),
        7 => tr("Normal"),
        8 => tr("Relaxed"),
        9 => tr("Slow"),
        10 => tr("Sad"),
        11 => tr("Nervous"),
        12 => tr("Scared"),
        13 => tr("Angry"),
        DAZED => tr("Dazed"),
        15 => tr("Tired"),
        16 => tr("Exhausted"),
        17 => tr("Brave"),
        18 => tr("Cautious"),
        _ => tr("game"),
    }
}

pub fn label(i: usize) -> String {
    if i == YOU {
        format!("{}: {}", tr("Walk style (you)"), name(MINE.load(Ordering::Relaxed)))
    } else {
        format!("{}: {}", tr("Walk style (selected person)"), name(THEIRS.load(Ordering::Relaxed)))
    }
}

pub fn help(i: usize) -> &'static str {
    if i == YOU {
        tr("Left / Right: game, pace styles, drunk, then the game's own walks: injured, normal, relaxed, slow, sad, nervous, scared, angry, dazed, tired, exhausted, brave, cautious (experimental)")
    } else {
        tr("Same styles for the Director's selected person, else the nearest person within 15 m")
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    Some((Some(if i == YOU { MINE.load(Ordering::Relaxed) } else { THEIRS.load(Ordering::Relaxed) }), N))
}

/// Once, on the script thread: clear everything, then the commands that stick.
fn apply_once(h: [u64; 2], k: usize) {
    for id in [CLEAR_PED_MOVE_RATE_OVERRIDE, CLEAR_PED_MAX_MOVE_BLEND_RATIO, CLEAR_PED_DESIRED_LOCO_MOTION_TYPE, PED_CLEAR_LOCO_MOTION, CLEAR_PED_WALK_STYLE, RESET_PED_DRUNKNESS] {
        native(id, &h);
    }
    match k {
        DRUNK => {
            native(SET_PED_DRUNKNESS, &[h[0], h[1], 1, f(0.8)]);
        }
        _ => {
            if let Some(m) = loco_hash(k) {
                native(REQUEST_PED_VIA_MOTION_TYPE_ASSET, &[u64::from(m), h[0], h[1]]);
                native(SET_PED_DESIRED_LOCO_MOTION_TYPE, &[h[0], h[1], u64::from(m)]);
            } else if let Some(m) = preset_hash(k) {
                native(PED_EMOTIONAL_PRESET_LOCO_MOTION, &[h[0], h[1], u64::from(m), 0, 0, u64::MAX, 4]);
            }
        }
    }
}

/// Every frame, on the script thread: the pace overrides the game only honours per frame.
fn apply_frame(h: [u64; 2], k: usize) {
    match k {
        STROLL => {
            native(SET_PED_MAX_MOVE_BLEND_RATIO, &[h[0], h[1], f(1.0)]);
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], f(0.75)]);
        }
        BRISK => {
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], f(1.2)]);
        }
        HURRIED => {
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], f(1.45)]);
        }
        WALK_ONLY => {
            native(SET_PED_MAX_MOVE_BLEND_RATIO, &[h[0], h[1], f(1.0)]);
        }
        _ => {}
    }
}

fn exists(h: [u64; 2]) -> bool {
    native(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0)
}

fn target(g: &Game) -> Option<u64> {
    if let Some(p) = crate::director::selected_ped() {
        return Some(p);
    }
    let me = crate::game::player_ped(g).ok()?;
    let at = crate::game::world_position(me)?;
    let d = |e: &u64| crate::game::world_position(*e).map_or(f32::MAX, |q| (q[0] - at[0]).hypot(q[1] - at[1]));
    crate::people::peds_near(g, me, at, 15.0).into_iter().filter(|e| d(e) < 15.0).min_by(|a, b| d(a).total_cmp(&d(b)))
}

pub fn step(g: &Game, i: usize, fwd: bool) -> String {
    let cell = if i == YOU { &MINE } else { &THEIRS };
    let k = (cell.load(Ordering::Relaxed) + if fwd { 1 } else { N - 1 }) % N;
    if i == YOU {
        cell.store(k, Ordering::Relaxed);
        crate::scriptthread::call(move || {
            if let Some(r) = native(PLAYER_PED_ID, &[]) {
                apply_once([r[0], r[1]], k);
            }
        });
        return label(i);
    }
    let Some(e) = target(g) else { return tr("no person selected or within 15 m").into() };
    cell.store(k, Ordering::Relaxed);
    let (base, old) = (g.base, OTHER.lock().unwrap().take());
    let h = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, e);
        if let Some((o, _)) = old.filter(|o| o.0 != h && exists(o.0)) {
            apply_once(o, GAME);
        }
        apply_once(h, k);
        h
    });
    if let Some(h) = h.filter(|_| k != GAME) {
        *OTHER.lock().unwrap() = Some((h, k));
    }
    label(i)
}

/// Script-thread frame.
pub fn frame() {
    let mine = MINE.load(Ordering::Relaxed);
    if mine != GAME
        && let Some(r) = native(PLAYER_PED_ID, &[])
    {
        apply_frame([r[0], r[1]], mine);
    }
    let other = *OTHER.lock().unwrap();
    if let Some((h, k)) = other {
        if exists(h) {
            apply_frame(h, k);
        } else {
            *OTHER.lock().unwrap() = None;
            THEIRS.store(GAME, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_the_game_scripts() {
        assert_eq!(loco_hash(INJURED), Some(0xE04A_F11C));
        assert_eq!(loco_hash(12), Some(0x7A53_1C31));
        assert_eq!(loco_hash(7), Some(0x4F48_5502));
        assert_eq!(loco_hash(DAZED), Some(0x40F8_9D7F));
        assert_eq!(preset_hash(15), Some(0xAEFD_1EE5));
        assert_eq!(preset_hash(18), Some(0xAC96_F5CC));
        assert!((1..N).all(|k| name(k) != "game"));
    }
}
