// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Walk styles for you and a selected person (the Director's selection, else the nearest person
//! within 15 m). GTA VI's movement clip sets are not named yet, so a style is the game's own pace
//! controls (move rate, walk-only) plus its drunk and loco-motion-type commands. Experimental.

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

pub const BASE: usize = 4040;
pub const YOU: usize = BASE;
pub const THEM: usize = BASE + 1;
pub const END: usize = BASE + 2;
pub const IDS: [usize; 2] = [YOU, THEM];

const N: usize = 7;
const GAME: usize = 0;
const STROLL: usize = 1;
const BRISK: usize = 2;
const HURRIED: usize = 3;
const WALK_ONLY: usize = 4;
const DRUNK: usize = 5;
const INJURED: usize = 6;
/// Loco motion type names, passed as C strings (harmless if the command wants a hash instead).
static LOCO_INJURED: &[u8] = b"injured\0";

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
        tr("Left / Right: game, slow stroll, brisk, hurried, walk only, drunk, injured (experimental)")
    } else {
        tr("Same styles for the Director's selected person, else the nearest person within 15 m")
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    Some((Some(if i == YOU { MINE.load(Ordering::Relaxed) } else { THEIRS.load(Ordering::Relaxed) }), N))
}

/// Once, on the script thread: clear everything, then the commands that stick.
fn apply_once(h: [u64; 2], k: usize) {
    for id in [CLEAR_PED_MOVE_RATE_OVERRIDE, CLEAR_PED_MAX_MOVE_BLEND_RATIO, CLEAR_PED_DESIRED_LOCO_MOTION_TYPE, CLEAR_PED_WALK_STYLE, RESET_PED_DRUNKNESS] {
        native(id, &h);
    }
    match k {
        DRUNK => {
            native(SET_PED_DRUNKNESS, &[h[0], h[1], 1, f(0.8)]);
        }
        INJURED => {
            native(SET_PED_DESIRED_LOCO_MOTION_TYPE, &[h[0], h[1], LOCO_INJURED.as_ptr() as u64]);
        }
        _ => {}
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

/// Reset everything / unload: you and the selected person walk the game's way again.
pub fn reset() {
    let mine = MINE.swap(GAME, Ordering::Relaxed);
    THEIRS.store(GAME, Ordering::Relaxed);
    let other = OTHER.lock().unwrap().take();
    if mine == GAME && other.is_none() {
        return;
    }
    crate::scriptthread::call(move || {
        if mine != GAME
            && let Some(r) = native(PLAYER_PED_ID, &[])
        {
            apply_once([r[0], r[1]], GAME);
        }
        if let Some((h, _)) = other.filter(|o| exists(o.0)) {
            apply_once(h, GAME);
        }
    });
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
