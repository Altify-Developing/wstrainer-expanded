// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Player extras (ids 4240..4245, worldx.rs dispatch): super jump, fast swim, invisible, player
//! alpha, explosive melee, low gravity (gaps7). The game's native table has no super-jump, swim-multiplier or
//! explosive-melee command, so those three are built from commands it does have (jump state plus
//! velocity, swim state plus move rate, melee hit plus an owned explosion). Every command used here
//! is in natives-gta6-merged.json and most are already used elsewhere in worldsmith.
//! Experimental: not tested in game. Off, Reset everything and unload put back what was changed.

use crate::lang::tr;
use crate::scriptthread::{PLAYER_PED_ID, native, to_v3, v3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// natives (natives-gta6-merged.json, cells = entity 2 + the rest)
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_ON_FOOT: u64 = 0x4C80_A64D_FE01_1982;
const IS_PED_JUMPING: u64 = 0xFF5F_4068_3125_43A6;
const GET_ENTITY_VELOCITY: u64 = 0x2730_6B56_B7FA_2D4E;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
const IS_PED_SWIMMING: u64 = 0xED6A_4B3D_621C_D89C;
const IS_PED_SWIMMING_UNDER_WATER: u64 = 0xAC66_D0CB_3FDB_7965;
const SET_PED_MOVE_RATE_OVERRIDE: u64 = 0x5AF5_C62E_F7A4_07F0;
const CLEAR_PED_MOVE_RATE_OVERRIDE: u64 = 0xA61F_8F08_4BE6_748A;
const IS_ENTITY_VISIBLE: u64 = 0x805B_FB35_0036_9134;
const SET_ENTITY_VISIBLE: u64 = 0x37B2_7ED0_E86B_4B03;
const GET_ENTITY_ALPHA: u64 = 0xB050_D415_E44A_FE9D;
const SET_ENTITY_ALPHA: u64 = 0xE261_8458_F208_96D4;
const RESET_ENTITY_ALPHA: u64 = 0xB886_2654_8BB4_610B;
const GET_MELEE_TARGET_FOR_PED: u64 = 0xED68_02C6_E75C_1611;
const GET_ENTITY_HEALTH: u64 = 0x158C_3F08_7DC9_7878;
const HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY: u64 = 0xEEBC_5379_8491_8413;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const ADD_OWNED_EXPLOSION: u64 = 0x9B2B_2FE9_27B5_6E85;
const IS_ENTITY_IN_AIR: u64 = 0xB68D_FF49_7791_C813;
const SET_ENTITY_PROOFS: u64 = 0x9076_F447_0511_F663;
const EXPLOSION_PROOF: u64 = 4;
/// The explosion type Nuke the waypoint uses (world.rs); the game's type list is not known.
const BLAST_TYPE: u64 = 55;
const BLAST_SCALE: f32 = 0.5;
/// You are explosion-proof this long after your own melee blast.
const SHIELD: Duration = Duration::from_millis(1500);
const BLAST_GAP: Duration = Duration::from_millis(700);

pub const BASE: usize = 4240;
pub const SUPER_JUMP: usize = BASE;
pub const FAST_SWIM: usize = BASE + 1;
pub const INVISIBLE: usize = BASE + 2;
pub const ALPHA: usize = BASE + 3;
pub const MELEE_BLAST: usize = BASE + 4;
/// Low gravity (slider): game, half, Mars, Moon. Built from velocity (no gravity-scale native).
pub const MOON: usize = BASE + 5;
pub const END: usize = BASE + 6;
pub const IDS: [usize; 6] = [SUPER_JUMP, FAST_SWIM, INVISIBLE, ALPHA, MELEE_BLAST, MOON];

/// Gravity factors for the Low gravity slider; index 0 leaves the game's own.
const GRAVS: [(f32, &str); 4] = [(1.0, ""), (0.5, "half"), (0.38, "Mars"), (0.17, "Moon")];
const G: f32 = 9.81;
/// Longer than this in the air with low gravity on looks wrong (stuck floating): switch off.
const MAX_AIR: Duration = Duration::from_secs(20);
/// Any velocity part above this (m/s) is an odd read: switch off.
const MAX_SPEED: f32 = 150.0;

/// Upward speed (m/s) a super jump starts with: about 5 m up.
const JUMP_UP: f32 = 10.0;
/// Frames after take-off that keep pushing (the jump animation sets its own speed at first).
const JUMP_FRAMES: u32 = 4;
/// Alpha steps; index 0 leaves the game's own.
const ALPHAS: [(u64, &str); 5] = [(255, ""), (204, "80%"), (153, "60%"), (102, "40%"), (51, "20%")];

/// Switch bits (bit = row - BASE), for the toggles; ALPHA has its own index.
static ON: AtomicU32 = AtomicU32::new(0);
static ALPHA_K: AtomicUsize = AtomicUsize::new(0);
static MOON_K: AtomicUsize = AtomicUsize::new(0);
/// Low gravity switched itself off after an odd result (until the slider is moved again).
static MOON_OFF: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct State {
    /// ped we made invisible
    hidden: Option<[u64; 2]>,
    /// ped we set alpha on, and the alpha set
    faded: Option<([u64; 2], u64)>,
    /// ped whose move rate we override while swimming
    swam: Option<[u64; 2]>,
    was_jumping: bool,
    jump_left: u32,
    /// explosive melee: last target and its health
    struck: ([u64; 2], u32),
    last_blast: Option<Instant>,
    /// explosion-proof until, and on which ped
    shield: Option<([u64; 2], Instant)>,
    /// low gravity: last frame time and since when you are in the air
    moon_at: Option<Instant>,
    air_since: Option<Instant>,
}
static STATE: Mutex<State> = Mutex::new(State { hidden: None, faded: None, swam: None, was_jumping: false, jump_left: 0, struck: ([0; 2], 0), last_blast: None, shield: None, moon_at: None, air_since: None });

fn on(row: usize) -> bool {
    ON.load(Ordering::Relaxed) >> (row - BASE) & 1 == 1
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn yes(id: u64, a: &[u64]) -> bool {
    native(id, a).is_some_and(|r| r[0] & 0xff != 0)
}

fn ent(id: u64, h: [u64; 2], rest: &[u64]) {
    native(id, &[&h[..], rest].concat());
}

fn exists(h: [u64; 2]) -> bool {
    h[0] != 0 && yes(DOES_ENTITY_EXIST, &h)
}

/// Upward speed after one frame of low gravity: the game pulls down by G*dt, we give back (1-k) of it.
fn lifted(vz: f32, dt: f32, k: f32) -> f32 {
    vz + G * (1.0 - k) * dt.clamp(0.0, 0.1)
}

/// A velocity read that should switch low gravity off.
fn odd(v: [f32; 3]) -> bool {
    v.iter().any(|c| !c.is_finite() || c.abs() > MAX_SPEED)
}

fn moon_name(k: usize) -> &'static str {
    if MOON_OFF.load(Ordering::Relaxed) {
        return tr("off (see log)");
    }
    match k {
        1 => tr("half"),
        2 => tr("Mars"),
        3 => tr("Moon"),
        _ => tr("game"),
    }
}

fn alpha_name(k: usize) -> &'static str {
    match k {
        1..=4 => ALPHAS[k].1,
        _ => tr("game"),
    }
}

pub fn label(i: usize) -> String {
    let sw = |name: &str| format!("{}: {}", name, crate::worldx::on_off(on(i)));
    match i {
        SUPER_JUMP => sw(tr("Super jump")),
        FAST_SWIM => sw(tr("Fast swim")),
        INVISIBLE => sw(tr("Invisible")),
        ALPHA => format!("{}: {}", tr("Player opacity"), alpha_name(ALPHA_K.load(Ordering::Relaxed))),
        MELEE_BLAST => sw(tr("Explosive melee")),
        MOON => format!("{}: {}", tr("Low gravity"), moon_name(MOON_K.load(Ordering::Relaxed))),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        SUPER_JUMP => tr("Jumps go about 5 m high (pair it with No fall damage; experimental)"),
        FAST_SWIM => tr("You swim much faster, on and under the water (experimental)"),
        INVISIBLE => tr("Your body is not drawn; off shows you again (experimental)"),
        ALPHA => tr("Left / Right: how solid you look, game to 20% (See-through me turns off; experimental)"),
        MELEE_BLAST => tr("Your punches and kicks explode; you are blast-proof for a moment (experimental)"),
        MOON => tr("Left / Right: game, half, Mars, Moon; on foot you fall slower and jump higher (switches off on odd reads; experimental)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        ALPHA => Some((Some(ALPHA_K.load(Ordering::Relaxed)), ALPHAS.len())),
        MOON => Some((Some(MOON_K.load(Ordering::Relaxed)), GRAVS.len())),
        _ => None,
    }
}

pub fn activate(i: usize, fwd: bool) -> String {
    if i == ALPHA {
        let n = ALPHAS.len();
        let k = (ALPHA_K.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
        ALPHA_K.store(k, Ordering::Relaxed);
        // one owner for the alpha: the slider takes over from See-through me
        if k != 0 && crate::toggles::is_on(crate::toggles::SEE_THROUGH) {
            crate::toggles::toggle(crate::toggles::SEE_THROUGH);
        }
        return label(i);
    }
    if i == MOON {
        let n = GRAVS.len();
        let k = (MOON_K.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
        MOON_K.store(k, Ordering::Relaxed);
        MOON_OFF.store(false, Ordering::Relaxed);
        return label(i);
    }
    if !fwd || !(BASE..END).contains(&i) {
        return String::new();
    }
    ON.fetch_xor(1 << (i - BASE), Ordering::Relaxed);
    label(i)
}

/// Menu > Reset everything: all off; the next script frame puts back what was changed.
pub fn reset() {
    ON.store(0, Ordering::Relaxed);
    ALPHA_K.store(0, Ordering::Relaxed);
    MOON_K.store(0, Ordering::Relaxed);
    MOON_OFF.store(false, Ordering::Relaxed);
}

/// Low gravity found something odd: off for the session (until the slider moves), logged.
fn moon_fail(why: &str) {
    MOON_K.store(0, Ordering::Relaxed);
    MOON_OFF.store(true, Ordering::Relaxed);
    crate::log::line(&format!("playerx: low gravity switched off: {why}"));
}

/// Unload (script thread still open, frames may already have stopped): put everything back now.
pub fn shutdown() {
    reset();
    let s = *STATE.lock().unwrap();
    if s.hidden.is_none() && s.faded.is_none() && s.swam.is_none() && s.shield.is_none() {
        return;
    }
    crate::scriptthread::call(undo_all);
}

/// Script thread: undo every change this module made.
fn undo_all() {
    let mut s = STATE.lock().unwrap();
    if let Some(h) = s.hidden.take().filter(|&h| exists(h)) {
        ent(SET_ENTITY_VISIBLE, h, &[1]);
    }
    if let Some((h, _)) = s.faded.take().filter(|f| exists(f.0)) {
        unfade(h);
    }
    if let Some(h) = s.swam.take().filter(|&h| exists(h)) {
        ent(CLEAR_PED_MOVE_RATE_OVERRIDE, h, &[]);
    }
    if let Some((h, _)) = s.shield.take().filter(|x| exists(x.0)) {
        ent(SET_ENTITY_PROOFS, h, &[crate::toggles::proof_bits(), 0]);
    }
}

/// Back to the game's alpha, unless See-through me now owns it (it sets its own every second).
fn unfade(h: [u64; 2]) {
    if !crate::toggles::is_on(crate::toggles::SEE_THROUGH) {
        ent(RESET_ENTITY_ALPHA, h, &[]);
    }
}

/// Every script frame (worldx::frame).
pub fn frame() {
    let bits = ON.load(Ordering::Relaxed);
    let alpha_k = ALPHA_K.load(Ordering::Relaxed);
    let idle = {
        let s = STATE.lock().unwrap();
        s.hidden.is_none() && s.faded.is_none() && s.swam.is_none() && s.shield.is_none()
    };
    let moon_k = MOON_K.load(Ordering::Relaxed);
    if bits == 0 && alpha_k == 0 && moon_k == 0 && idle {
        return;
    }
    let Some(me) = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0) else { return };
    let mut s = STATE.lock().unwrap();

    // invisible: a character switch gives a new ped; show the old one again
    if let Some(h) = s.hidden.filter(|&h| h != me || !on(INVISIBLE)) {
        if exists(h) {
            ent(SET_ENTITY_VISIBLE, h, &[1]);
        }
        s.hidden = None;
    }
    if on(INVISIBLE) {
        if yes(IS_ENTITY_VISIBLE, &me) {
            ent(SET_ENTITY_VISIBLE, me, &[0]);
        }
        s.hidden = Some(me);
    }

    // player alpha
    let want = (alpha_k != 0 && !crate::toggles::is_on(crate::toggles::SEE_THROUGH)).then(|| ALPHAS[alpha_k % ALPHAS.len()].0);
    if let Some((h, _)) = s.faded.filter(|x| x.0 != me || want.is_none()) {
        if exists(h) {
            unfade(h);
        }
        s.faded = None;
    }
    if let Some(a) = want {
        if s.faded != Some((me, a)) || native(GET_ENTITY_ALPHA, &me).is_none_or(|r| r[0] as u32 as u64 != a) {
            ent(SET_ENTITY_ALPHA, me, &[a, 0]);
        }
        s.faded = Some((me, a));
    }

    let on_foot = yes(IS_PED_ON_FOOT, &me);
    let flying = crate::toggles::is_on(crate::toggles::NOCLIP) || crate::toggles::is_on(crate::toggles::JETPACK);

    // super jump: push up for a few frames after take-off
    let jumping = on(SUPER_JUMP) && on_foot && !flying && yes(IS_PED_JUMPING, &me);
    if jumping && !s.was_jumping {
        s.jump_left = JUMP_FRAMES;
    }
    s.was_jumping = jumping;
    if !jumping {
        s.jump_left = 0;
    } else if s.jump_left > 0 {
        s.jump_left -= 1;
        if let Some(r) = native(GET_ENTITY_VELOCITY, &[me[0], me[1], 0]) {
            let v = to_v3(&r);
            if v.iter().all(|c| c.is_finite()) && v[2] < JUMP_UP {
                ent(SET_ENTITY_VELOCITY, me, &v3([v[0] * 1.3, v[1] * 1.3, JUMP_UP]));
            }
        }
    }

    // low gravity: while on foot in the air, give back part of the frame's fall speed
    let now = Instant::now();
    let dt = s.moon_at.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
    s.moon_at = Some(now);
    let floating = moon_k != 0 && on_foot && !flying && yes(IS_ENTITY_IN_AIR, &me);
    if !floating {
        s.air_since = None;
    } else {
        let since = *s.air_since.get_or_insert(now);
        if now.duration_since(since) > MAX_AIR {
            s.air_since = None;
            moon_fail("in the air for over 20 s");
        } else if let Some(r) = native(GET_ENTITY_VELOCITY, &[me[0], me[1], 0]) {
            let v = to_v3(&r);
            if odd(v) {
                moon_fail(&format!("velocity read {v:?}"));
            } else {
                ent(SET_ENTITY_VELOCITY, me, &v3([v[0], v[1], lifted(v[2], dt, GRAVS[moon_k % GRAVS.len()].0)]));
            }
        }
    }

    // fast swim: the move rate only holds for the frame it is set in
    let swimming = on(FAST_SWIM) && (yes(IS_PED_SWIMMING, &me) || yes(IS_PED_SWIMMING_UNDER_WATER, &me));
    if let Some(h) = s.swam.filter(|&h| h != me || !swimming) {
        if exists(h) {
            ent(CLEAR_PED_MOVE_RATE_OVERRIDE, h, &[]);
        }
        s.swam = None;
    }
    if swimming {
        // the rate is the Fast swim speed slider's (trainerq.rs)
        ent(SET_PED_MOVE_RATE_OVERRIDE, me, &[f(crate::trainerq::swim_rate())]);
        s.swam = Some(me);
    }

    // explosive melee
    if on(MELEE_BLAST) && on_foot {
        blast(&mut s, me);
    }
    match s.shield {
        Some((h, until)) if Instant::now() >= until || h != me => {
            if exists(h) {
                ent(SET_ENTITY_PROOFS, h, &[crate::toggles::proof_bits(), 0]);
            }
            s.shield = None;
        }
        // held every frame: the proofs toggles re-set theirs once a second
        Some((h, _)) => ent(SET_ENTITY_PROOFS, h, &[crate::toggles::proof_bits() | EXPLOSION_PROOF, 0]),
        None => {}
    }
}

/// A landed punch or kick (the melee target lost health to you, as Super strength detects it)
/// sets off an explosion at the target, owned by you.
fn blast(s: &mut State, me: [u64; 2]) {
    let Some(t) = native(GET_MELEE_TARGET_FOR_PED, &me).map(|r| [r[0], r[1]]).filter(|t| t[0] != 0 && *t != me) else { return };
    let hp = native(GET_ENTITY_HEALTH, &t).map_or(0, |r| r[0] as u32);
    let hit = s.struck.0 == t && hp < s.struck.1;
    s.struck = (t, hp);
    if !hit || s.last_blast.is_some_and(|b| b.elapsed() < BLAST_GAP) || yes(IS_PED_DEAD_OR_DYING, &[t[0], t[1], 1]) {
        return;
    }
    if !yes(HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY, &[t[0], t[1], me[0], me[1], 1, 1]) {
        return;
    }
    let Some(at) = native(GET_ENTITY_COORDS, &[t[0], t[1], 0]).map(|r| to_v3(&r)).filter(|p| p.iter().all(|c| c.is_finite())) else { return };
    ent(SET_ENTITY_PROOFS, me, &[crate::toggles::proof_bits() | EXPLOSION_PROOF, 0]);
    s.shield = Some((me, Instant::now() + SHIELD));
    let p = v3(at);
    // ped, coords, type, damage scale, audible, invisible, camera shake (9 cells)
    native(ADD_OWNED_EXPLOSION, &[me[0], me[1], p[0], p[1], BLAST_TYPE, f(BLAST_SCALE), 1, 0, f(0.3)]);
    s.last_blast = Some(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_and_alpha_reset() {
        assert!(activate(SUPER_JUMP, true).ends_with(crate::worldx::on_off(true)));
        assert!(on(SUPER_JUMP) && !on(FAST_SWIM));
        assert!(activate(SUPER_JUMP, false).is_empty(), "Left does not flip a switch");
        activate(ALPHA, false);
        assert_eq!(ALPHA_K.load(Ordering::Relaxed), ALPHAS.len() - 1);
        assert_eq!(slider(ALPHA), Some((Some(ALPHAS.len() - 1), ALPHAS.len())));
        assert_eq!(slider(INVISIBLE), None);
        activate(MOON, false);
        assert_eq!(slider(MOON), Some((Some(GRAVS.len() - 1), GRAVS.len())));
        moon_fail("test");
        assert_eq!(MOON_K.load(Ordering::Relaxed), 0);
        assert!(label(MOON).ends_with(tr("off (see log)")));
        activate(MOON, true);
        assert!(!MOON_OFF.load(Ordering::Relaxed) && label(MOON).ends_with(tr("half")));
        reset();
        assert_eq!(ON.load(Ordering::Relaxed), 0);
        assert_eq!(ALPHA_K.load(Ordering::Relaxed), 0);
        assert_eq!(MOON_K.load(Ordering::Relaxed), 0);
        assert!(IDS.iter().all(|&i| !label(i).is_empty() && !help(i).is_empty()));
    }

    #[test]
    fn low_gravity_math() {
        // game gravity: nothing given back; Moon: 83% of the frame's pull given back
        assert_eq!(lifted(-3.0, 0.016, 1.0), -3.0);
        let m = lifted(-3.0, 0.1, 0.17);
        assert!((m - (-3.0 + 9.81 * 0.83 * 0.1)).abs() < 1e-4);
        // a long hitch is clamped to 0.1 s, a clock going back to 0
        assert_eq!(lifted(0.0, 5.0, 0.17), lifted(0.0, 0.1, 0.17));
        assert_eq!(lifted(0.0, -1.0, 0.17), 0.0);
        assert!(odd([0.0, f32::NAN, 0.0]) && odd([0.0, 0.0, -200.0]) && !odd([10.0, -5.0, -40.0]));
    }
}
