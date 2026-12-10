// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Vehicle extras (ids 4260..4269, worldx.rs dispatch): drift (low grip), seat belt, drive on
//! water, horn boost, rainbow paint, saved vehicle presets. The game's native table has no
//! seat-belt, drive-on-water, horn-boost or plate-text command; seat belt, water and horn boost
//! are built from commands it does have (see FEATURE-GAPS.md, gaps2). Rainbow paint and presets
//! use worldsmith's own paint and catalog-item code (spawn.rs, garage.rs). Plate text is skipped.
//! Experimental: not tested in game. Off, Reset everything and unload put back what was changed.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native, to_v3, v3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// natives (natives-gta6-merged.json, cells = entity 2 + the rest)
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const GET_PED_IN_VEHICLE_SEAT: u64 = 0x8F49_AC99_44BF_22DD;
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;
const IS_PED_RAGDOLL: u64 = 0xA7E3_A4AA_B81B_1688;
const SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE: u64 = 0xE4B8_83B7_859A_CA96;
const SET_VEHICLE_REDUCE_GRIP: u64 = 0x1196_3553_6CC8_6D8E;
const IS_PED_PRESSING_HORN: u64 = 0x379E_C409_C764_E2E7;
const IS_CONTROL_PRESSED: u64 = 0x6A8D_A5B5_0C5D_E432;
const GET_CONTROL_NORMAL: u64 = 0xACD8_4A9C_13C3_6472;
const GET_ENTITY_SPEED: u64 = 0x5ACC_207E_0494_5AEF;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const GET_ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
const IS_THIS_MODEL_A_BOAT: u64 = 0xA48B_C4EA_8663_0383;
const GET_MODEL_DIMENSIONS: u64 = 0x2FAB_5818_2347_222A;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const GET_ENTITY_VELOCITY: u64 = 0x2730_6B56_B7FA_2D4E;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
const GET_ENTITY_FORWARD_VECTOR: u64 = 0xA44F_6468_DBED_263F;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
const GET_WATER_HEIGHT_NO_WAVES: u64 = 0x5D9D_3FC0_230C_96F5;

/// Control ids are joaat of the input names (names-text.tsv, hash-slot), as combat.rs INPUT_ATTACK.
const INPUT_VEH_HORN: u64 = crate::actions::joaat("INPUT_VEH_HORN") as u64;
const INPUT_VEH_ACCELERATE: u64 = crate::actions::joaat("INPUT_VEH_ACCELERATE") as u64;
const INPUT_VEH_BRAKE: u64 = crate::actions::joaat("INPUT_VEH_BRAKE") as u64;
const INPUT_VEH_MOVE_LR: u64 = crate::actions::joaat("INPUT_VEH_MOVE_LR") as u64;
const DRIVER: u64 = 0xffff_ffff;
const KNOCKOFF_DEFAULT: u64 = 0;
const KNOCKOFF_NEVER: u64 = 1;

pub const BASE: usize = 4260;
pub const DRIFT: usize = BASE;
pub const BELT: usize = BASE + 1;
pub const WATER: usize = BASE + 2;
pub const HORN: usize = BASE + 3;
pub const RAINBOW: usize = BASE + 4;
pub const SLOT: usize = BASE + 5;
pub const SAVE: usize = BASE + 6;
pub const LOAD: usize = BASE + 7;
pub const CALLBACK: usize = BASE + 8;
pub const END: usize = BASE + 9;
pub const IDS: [usize; 9] = [DRIFT, BELT, WATER, HORN, RAINBOW, SLOT, SAVE, LOAD, CALLBACK];

/// Horn boost: speed added per frame while the horn is held, and the cap (m/s).
const HORN_STEP: f32 = 0.6;
const HORN_MAX: f32 = 70.0;
/// Seat belt: back in the driver's seat if thrown out within this long at this speed or more.
const BELT_WINDOW: Duration = Duration::from_millis(1500);
const BELT_SPEED: f32 = 8.0;
/// Drive on water: top speed, throttle per frame, turn per frame (degrees), drag per frame.
const WATER_MAX: f32 = 35.0;
const WATER_THROTTLE: f32 = 0.35;
const WATER_TURN: f32 = 1.6;
const WATER_DRAG: f32 = 0.995;
const RAINBOW_GAP: u64 = 500;
pub const SLOTS: usize = 5;
const FILE: &str = "saved-vehicles.txt";

/// Switch bits (bit = row - BASE) for DRIFT..RAINBOW.
static ON: AtomicU32 = AtomicU32::new(0);
static SLOT_K: AtomicUsize = AtomicUsize::new(0);
static NEXT_PAINT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct State {
    /// car we lowered the grip of
    gripless: Option<[u64; 2]>,
    /// ped we set "never knocked off" on
    belted: Option<[u64; 2]>,
    /// the car we last drove, our speed in it, and when
    drove: Option<([u64; 2], f32, Instant)>,
}
static STATE: Mutex<State> = Mutex::new(State { gripless: None, belted: None, drove: None });
/// Rainbow paint (worker thread): the car being painted, the paint it had and its model. The
/// paint jobs run on the game thread and paint only if the pointer is still a car of that model
/// (spawn::set_paint_on), so a car deleted since, or its reused slot, is left alone.
static PAINTED: Mutex<Option<(u64, u32, Option<u64>)>> = Mutex::new(None);
/// The game, from the worker tick, for the paint put-back at unload.
static GAME: Mutex<Option<Game>> = Mutex::new(None);
/// (slot, name) of the saved cars, for the slot label, which is drawn every menu frame: read from
/// the file once, then again only after a save or a slot change (None = read it next time).
static NAMES: Mutex<Option<Vec<(usize, String)>>> = Mutex::new(None);

fn on(row: usize) -> bool {
    (DRIFT..=RAINBOW).contains(&row) && ON.load(Ordering::Relaxed) >> (row - BASE) & 1 == 1
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn fl(r: u64) -> f32 {
    f32::from_bits(r as u32)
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

pub fn label(i: usize) -> String {
    let sw = |name: &str| format!("{}: {}", name, crate::worldx::on_off(on(i)));
    match i {
        DRIFT => sw(tr("Drift mode")),
        BELT => sw(tr("Seat belt")),
        WATER => sw(tr("Drive on water")),
        HORN => sw(tr("Horn boost")),
        RAINBOW => sw(tr("Rainbow paint")),
        SLOT => format!("{}: {}", tr("Vehicle preset slot"), slot_name(SLOT_K.load(Ordering::Relaxed))),
        SAVE => tr("Save this car to the slot").into(),
        LOAD => tr("Spawn the car in the slot").into(),
        CALLBACK => tr("Call back my spawned car").into(),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        DRIFT => tr("Your car's tyres lose grip so it slides through corners (experimental)"),
        BELT => tr("You stay in the car in a crash; thrown out at speed puts you back (experimental)"),
        WATER => tr("Your car floats on water: accelerate, brake and steer as usual (experimental)"),
        HORN => tr("Hold the horn to speed up (experimental)"),
        RAINBOW => tr("Your car's paint cycles through the colours; off puts the old paint back (experimental)"),
        SLOT => tr("Left / Right: which of the 5 saved vehicle slots Save and Spawn use"),
        SAVE => tr("Saves the model, paint, finish and parts of the car you are in or next to (experimental)"),
        LOAD => tr("Spawns the saved car in front of you with its paint and parts (experimental)"),
        CALLBACK => tr("Your newest spawned car comes to the nearest road out of sight (/callcar list for the others)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    (i == SLOT).then(|| (Some(SLOT_K.load(Ordering::Relaxed)), SLOTS))
}

fn slot_name(k: usize) -> String {
    let n = k % SLOTS + 1;
    let name = {
        let mut c = NAMES.lock().unwrap();
        let all = c.get_or_insert_with(|| crate::log::beside(FILE).and_then(|p| read_text(&p).ok()).map_or_else(Vec::new, |t| names_of(&t)));
        all.iter().find(|x| x.0 == k).map(|x| x.1.clone())
    };
    match name {
        Some(name) => format!("{n} ({name})"),
        None => format!("{n} ({})", tr("empty")),
    }
}

/// (slot, name) of each saved car in the file's text.
fn names_of(text: &str) -> Vec<(usize, String)> {
    text.lines().filter_map(from_line).map(|(k, p)| (k, p.name)).collect()
}

/// The slot label reads the file again next time (after a save; a slot change also picks up
/// edits made to the file by hand).
fn forget_names() {
    *NAMES.lock().unwrap() = None;
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        SLOT => {
            let k = (SLOT_K.load(Ordering::Relaxed) + if fwd { 1 } else { SLOTS - 1 }) % SLOTS;
            SLOT_K.store(k, Ordering::Relaxed);
            forget_names();
            label(i)
        }
        SAVE if fwd => save(g, SLOT_K.load(Ordering::Relaxed)),
        LOAD if fwd => load(g, SLOT_K.load(Ordering::Relaxed)),
        CALLBACK if fwd => crate::pegasus::call_back(g, ""),
        DRIFT..=RAINBOW if fwd => {
            ON.fetch_xor(1 << (i - BASE), Ordering::Relaxed);
            label(i)
        }
        _ => String::new(),
    }
}

/// Menu > Reset everything: all off; the next script frame / worker tick puts back what was changed.
pub fn reset() {
    ON.store(0, Ordering::Relaxed);
}

/// Unload (script thread still open, frames may already have stopped): put everything back now.
pub fn shutdown() {
    reset();
    if let Some(g) = *GAME.lock().unwrap() {
        unpaint(&g);
    }
    let s = *STATE.lock().unwrap();
    if s.gripless.is_some() || s.belted.is_some() {
        crate::scriptthread::call(undo_all);
    }
}

/// Script thread: undo every native change this module made.
fn undo_all() {
    let mut s = STATE.lock().unwrap();
    if let Some(v) = s.gripless.take().filter(|&v| exists(v)) {
        ent(SET_VEHICLE_REDUCE_GRIP, v, &[0]);
    }
    if let Some(p) = s.belted.take().filter(|&p| exists(p)) {
        ent(SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE, p, &[KNOCKOFF_DEFAULT]);
    }
    s.drove = None;
}

/// Every script frame (worldx::frame).
pub fn frame() {
    let bits = ON.load(Ordering::Relaxed) & 0xf;
    let idle = {
        let s = STATE.lock().unwrap();
        s.gripless.is_none() && s.belted.is_none() && s.drove.is_none()
    };
    if bits == 0 && idle {
        return;
    }
    let Some(me) = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0) else { return };
    let veh = native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0);
    let driving = veh.filter(|&v| native(GET_PED_IN_VEHICLE_SEAT, &[v[0], v[1], DRIVER]).is_some_and(|r| [r[0], r[1]] == me));
    let mut s = STATE.lock().unwrap();

    // drift: low grip on the car you drive; put back when you leave it or turn it off
    let want = driving.filter(|_| on(DRIFT));
    if let Some(v) = s.gripless.filter(|&v| Some(v) != want) {
        if exists(v) {
            ent(SET_VEHICLE_REDUCE_GRIP, v, &[0]);
        }
        s.gripless = None;
    }
    if let Some(v) = want.filter(|&v| s.gripless != Some(v)) {
        ent(SET_VEHICLE_REDUCE_GRIP, v, &[1]);
        s.gripless = Some(v);
    }

    belt(&mut s, me, driving);

    if let Some(v) = driving {
        if on(HORN)
            && (yes(IS_PED_PRESSING_HORN, &me) || yes(IS_CONTROL_PRESSED, &[0, INPUT_VEH_HORN]))
            && let Some(to) = horn_speed(forward_speed(v))
        {
            ent(SET_VEHICLE_FORWARD_SPEED, v, &[f(to), 0]);
        }
        if on(WATER) {
            on_water(v);
        }
    }
}

/// Speed along the car's nose (negative when reversing), from its velocity; NaN if unreadable.
fn forward_speed(v: [u64; 2]) -> f32 {
    let Some(vel) = native(GET_ENTITY_VELOCITY, &[v[0], v[1], 0]).map(|r| to_v3(&r)) else { return f32::NAN };
    let Some(fw) = native(GET_ENTITY_FORWARD_VECTOR, &v).map(|r| to_v3(&r)) else { return f32::NAN };
    vel[0] * fw[0] + vel[1] * fw[1] + vel[2] * fw[2]
}

/// Horn boost: the new forward speed for the speed along the nose, or None. Only forward: a car
/// reversing (faster than a creep) is left alone instead of being flipped to a forward speed.
fn horn_speed(fwd: f32) -> Option<f32> {
    if !fwd.is_finite() || fwd < -0.5 || fwd >= HORN_MAX {
        return None;
    }
    Some((fwd.max(0.0) + HORN_STEP).min(HORN_MAX))
}

/// Seat belt: never knocked off, and put back in the driver's seat if thrown out at speed.
fn belt(s: &mut State, me: [u64; 2], driving: Option<[u64; 2]>) {
    let want = on(BELT).then_some(me);
    if let Some(p) = s.belted.filter(|&p| Some(p) != want) {
        if exists(p) {
            ent(SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE, p, &[KNOCKOFF_DEFAULT]);
        }
        s.belted = None;
    }
    let Some(me) = want else {
        s.drove = None;
        return;
    };
    if s.belted != Some(me) {
        ent(SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE, me, &[KNOCKOFF_NEVER]);
        s.belted = Some(me);
    }
    if let Some(v) = driving {
        let speed = native(GET_ENTITY_SPEED, &v).map_or(0.0, |r| fl(r[0]));
        s.drove = Some((v, if speed.is_finite() { speed } else { 0.0 }, Instant::now()));
        return;
    }
    let Some((v, speed, at)) = s.drove else { return };
    if at.elapsed() > BELT_WINDOW {
        s.drove = None;
    } else if speed >= BELT_SPEED && yes(IS_PED_RAGDOLL, &me) && exists(v) {
        ent(SET_PED_INTO_VEHICLE, me, &[v[0], v[1], DRIVER]);
        crate::log!("vehx: seat belt put you back in {:#x}", v[0]);
        s.drove = None;
    }
}

/// Drive on water: hold a land vehicle at the calm water level and drive it by velocity.
fn on_water(v: [u64; 2]) {
    let Some(model) = native(GET_ENTITY_MODEL, &v).map(|r| r[0]) else { return };
    if yes(IS_THIS_MODEL_A_BOAT, &[model]) {
        return;
    }
    let Some(p) = native(GET_ENTITY_COORDS, &[v[0], v[1], 0]).map(|r| to_v3(&r)).filter(|p| p.iter().all(|c| c.is_finite())) else { return };
    let mut h = 0f32;
    let at = v3(p);
    if !yes(GET_WATER_HEIGHT_NO_WAVES, &[at[0], at[1], &mut h as *mut f32 as u64]) || !h.is_finite() {
        return;
    }
    // ride with the wheels just on the surface
    let (mut lo, mut hi) = ([0u64; 2], [0u64; 2]);
    let lift = native(GET_MODEL_DIMENSIONS, &[model, lo.as_mut_ptr() as u64, hi.as_mut_ptr() as u64]).map(|_| -to_v3(&lo)[2]).filter(|x| x.is_finite() && (0.1..3.0).contains(x)).unwrap_or(0.6) + 0.05;
    let target = h + lift;
    // only near the surface: land above the water and deep dives are left alone
    if p[2] > target + 0.4 || p[2] < h - 4.0 {
        return;
    }
    let Some(vel) = native(GET_ENTITY_VELOCITY, &[v[0], v[1], 0]).map(|r| to_v3(&r)) else { return };
    let Some(fw) = native(GET_ENTITY_FORWARD_VECTOR, &v).map(|r| to_v3(&r)) else { return };
    let norm = fw[0].hypot(fw[1]);
    if !norm.is_finite() || norm < 0.1 {
        return;
    }
    let fw = [fw[0] / norm, fw[1] / norm];
    let ctl = |c: u64| native(GET_CONTROL_NORMAL, &[0, c]).map_or(0.0, |r| fl(r[0])).clamp(-1.0, 1.0);
    let (gas, brake, steer) = (ctl(INPUT_VEH_ACCELERATE), ctl(INPUT_VEH_BRAKE), ctl(INPUT_VEH_MOVE_LR));
    let mut speed = (vel[0] * fw[0] + vel[1] * fw[1]) * WATER_DRAG + (gas - brake) * WATER_THROTTLE;
    if !speed.is_finite() {
        speed = 0.0;
    }
    let speed = speed.clamp(-WATER_MAX / 3.0, WATER_MAX);
    if steer.abs() > 0.05 && speed.abs() > 0.5 {
        if let Some(hd) = native(GET_ENTITY_HEADING, &v).map(|r| fl(r[0])).filter(|x| x.is_finite()) {
            let turn = -steer * WATER_TURN * speed.signum();
            ent(SET_ENTITY_HEADING, v, &[f((hd + turn).rem_euclid(360.0))]);
        }
    }
    let up = ((target - p[2]) * 4.0).clamp(-2.0, 6.0);
    ent(SET_ENTITY_VELOCITY, v, &v3([fw[0] * speed, fw[1] * speed, up]));
}

/// Worker tick (worldx::tick): rainbow paint, one colour step every half second.
pub fn tick(g: &Game) {
    *GAME.lock().unwrap() = Some(*g);
    refresh_mine(g);
    let now = now_ms();
    let rainbow = on(RAINBOW);
    if !rainbow {
        unpaint(g);
        return;
    }
    if now < NEXT_PAINT.load(Ordering::Relaxed) {
        return;
    }
    NEXT_PAINT.store(now + RAINBOW_GAP, Ordering::Relaxed);
    // only the car you are in: the nearest car can be one beside you in traffic. refresh_mine
    // above may have just asked: reuse that answer instead of a second script-thread wait
    let car = my_vehicle(g);
    let old = *PAINTED.lock().unwrap();
    if old.is_some_and(|(v, _, _)| Some(v) != car) {
        unpaint(g);
    }
    let Some(v) = car else { return };
    let known = PAINTED.lock().unwrap().and_then(|p| p.2);
    let model = match known {
        Some(m) => m,
        None => {
            let Some(m) = crate::spawn::vehicle_model_hash(v) else { return };
            let Some(was) = crate::spawn::paint_now(g, v, 0x38) else { return };
            *PAINTED.lock().unwrap() = Some((v, was, Some(m)));
            m
        }
    };
    crate::spawn::set_paint_on(g, v, None, Some(model));
}

/// The car the player is in (GET_VEHICLE_PED_IS_USING), as a vehicle pointer: the script handle
/// is matched against the cars within 6 m, nearest first. None on foot. If the script thread
/// does not answer in time, the last answer while it is younger than MINE_FRESH and still a live
/// car (the next tick asks again). A miss used to answer None, and so did every call for
/// MINE_BACKOFF after it: one late script frame made a teleport leave the car behind and the car
/// rows say "not in a vehicle" with the player at the wheel. Also used by handling.rs (the car the
/// editor reads) and menu.rs `carried` (teleport takes your car along), which must not pick the
/// car beside you in traffic.
/// Waits up to MINE_WAIT, and not at all when it answered within MINE_REUSE or did not answer
/// within MINE_BACKOFF (pause menu, loading: no script frames): call it from the worker, never
/// from the menu overlay thread (labels), which also runs the keyboard hook; that uses
/// `my_vehicle_now`.
pub(crate) fn my_vehicle(g: &Game) -> Option<u64> {
    let now = Instant::now();
    let last = *MINE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let missed = *MINE_MISSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match plan_ask(last, missed, now) {
        Ask::Reuse(v) => v.filter(|&v| crate::spawn::is_live_vehicle(g, v)),
        Ask::Skip => after_miss(last, now).filter(|&v| crate::spawn::is_live_vehicle(g, v)),
        Ask::Now => {
            let r = ask_my_vehicle(g);
            match r {
                Some(v) => {
                    *MINE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((v, Instant::now()));
                    *MINE_MISSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                    v
                }
                None => {
                    *MINE_MISSED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
                    after_miss(last, Instant::now()).filter(|&v| crate::spawn::is_live_vehicle(g, v))
                }
            }
        }
    }
}

/// my_vehicle's answer when the script thread did not say: the car of the last answer while that
/// answer is fresh (the worker's `my_vehicle_now` rule), else not known. "On foot" as the last
/// answer stays on foot.
fn after_miss(last: Option<(Option<u64>, Instant)>, now: Instant) -> Option<u64> {
    fresh_answer(last, now)
}

/// What my_vehicle does: reuse a very recent answer, skip asking while the script thread has
/// just failed to answer, or ask.
#[derive(Debug, PartialEq)]
enum Ask {
    Reuse(Option<u64>),
    Skip,
    Now,
}

fn plan_ask(last: Option<(Option<u64>, Instant)>, missed: Option<Instant>, now: Instant) -> Ask {
    if let Some(v) = reuse_answer(last, now) {
        return Ask::Reuse(v);
    }
    if missed.is_some_and(|m| now.saturating_duration_since(m) < MINE_BACKOFF) {
        return Ask::Skip;
    }
    Ask::Now
}

/// review12 (Review 8 #2): how long the worker waits for the script thread to say which car you
/// are in. Scripts run every frame, so an answer takes one frame; scriptthread::POLL (1 s) made
/// every car action, teleport and handling step stall a full second whenever frames stopped.
const MINE_WAIT: Duration = Duration::from_millis(300);
/// After a missed answer, how long my_vehicle answers "not known" without waiting again.
const MINE_BACKOFF: Duration = Duration::from_secs(1);
/// When my_vehicle last got no answer from the script thread.
static MINE_MISSED: Mutex<Option<Instant>> = Mutex::new(None);

/// my_vehicle's answer: Some(None) = on foot or no car near, None = the script thread did not answer.
fn ask_my_vehicle(g: &Game) -> Option<Option<u64>> {
    let near = cars_near_me(g);
    if near.is_empty() {
        return Some(None);
    }
    let base = g.base;
    crate::scriptthread::call_for(MINE_WAIT, move || {
        let me = native(PLAYER_PED_ID, &[])?;
        let v = native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0])?;
        pick_handle(&near, [v[0], v[1]], |e| crate::scriptthread::handle_of(base, e))
    })
}

/// The cars within 6 m of you, nearest first: the candidates a GET_VEHICLE_PED_IS_USING handle
/// is matched against (`pick_handle`). Empty when there is no player.
pub(crate) fn cars_near_me(g: &Game) -> Vec<u64> {
    let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return Vec::new() };
    let dist = |v: u64| crate::game::world_position(v).map_or(f32::MAX, |q| (q[0] - p[0]).hypot(q[1] - p[1]));
    let mut near: Vec<(u64, f32)> = crate::spawn::vehicles_near(g, [p[0], p[1]], 6.0).into_iter().filter(|&v| v != 0).map(|v| (v, dist(v))).collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    near.into_iter().map(|x| x.0).collect()
}

/// my_vehicle's last answer and when it came.
static MINE: Mutex<Option<(Option<u64>, Instant)>> = Mutex::new(None);
/// When `my_vehicle_now` last asked (ms since the epoch); the worker tick refreshes MINE then.
static MINE_WANTED: AtomicU64 = AtomicU64::new(0);
/// How often the worker asks again while someone wants the answer, and how old an answer may be.
const MINE_EVERY: Duration = Duration::from_millis(500);
const MINE_FRESH: Duration = Duration::from_secs(2);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The car you are in, without waiting: the worker's last my_vehicle answer if it is fresh and
/// still a live car, else None. Asks the worker tick to look again. For the handling editor's
/// labels, which are drawn on the menu overlay thread.
pub(crate) fn my_vehicle_now(g: &Game) -> Option<u64> {
    MINE_WANTED.store(now_ms(), Ordering::Relaxed);
    let last = *MINE.lock().unwrap();
    fresh_answer(last, Instant::now()).filter(|&v| crate::spawn::is_live_vehicle(g, v))
}

/// How old a my_vehicle answer may be for the worker to use it again in the same tick.
const MINE_REUSE: Duration = Duration::from_millis(200);

/// Some(answer) when my_vehicle answered within MINE_REUSE (on foot included), else None: ask.
fn reuse_answer(last: Option<(Option<u64>, Instant)>, now: Instant) -> Option<Option<u64>> {
    last.filter(|(_, at)| now.saturating_duration_since(*at) < MINE_REUSE).map(|(v, _)| v)
}

/// The car you are in, or when on foot (or the script thread does not answer) the nearest car
/// within `r` m. For the menu's car actions, which are meant for a car next to you as well but
/// must not pick the car beside you in traffic while you are in your own. Worker only (waits up
/// to MINE_WAIT, see my_vehicle).
pub(crate) fn mine_or_nearest(g: &Game, r: f32) -> Option<u64> {
    my_vehicle(g).or_else(|| crate::spawn::nearest_vehicle(g, r)).filter(|&v| v != 0)
}

/// The cached car if the answer is younger than MINE_FRESH.
fn fresh_answer(last: Option<(Option<u64>, Instant)>, now: Instant) -> Option<u64> {
    last.filter(|(_, at)| now.saturating_duration_since(*at) < MINE_FRESH).and_then(|(v, _)| v)
}

/// Worker tick: refresh MINE while my_vehicle_now has been asked in the last MINE_FRESH.
fn refresh_mine(g: &Game) {
    let wanted = MINE_WANTED.load(Ordering::Relaxed);
    if wanted == 0 || now_ms().saturating_sub(wanted) > MINE_FRESH.as_millis() as u64 {
        return;
    }
    let due = MINE.lock().unwrap().is_none_or(|(_, at)| at.elapsed() >= MINE_EVERY);
    if due {
        my_vehicle(g);
    }
}

/// The first of `near` whose script handle is `want` (none for the null handle).
pub(crate) fn pick_handle(near: &[u64], want: [u64; 2], handle: impl Fn(u64) -> [u64; 2]) -> Option<u64> {
    if want[0] == 0 {
        return None;
    }
    near.iter().copied().find(|&v| handle(v) == want)
}

/// Put back the paint rainbow mode found on the car.
fn unpaint(g: &Game) {
    let Some((v, was, model)) = PAINTED.lock().unwrap().take() else { return };
    // checked again on the game thread, where the write happens
    if crate::spawn::is_live_vehicle(g, v) {
        crate::spawn::set_paint_on(g, v, Some(was), model);
    }
}

/// A saved car: "slot model paint finish name item,item,..." (hex), one line per slot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Preset {
    pub(crate) model: u64,
    pub(crate) paint: u32,
    pub(crate) finish: u32,
    /// the model's name (spawn label)
    pub(crate) name: String,
    /// the catalog items fitted (garage::look_of)
    pub(crate) items: Vec<u32>,
}

fn to_line(k: usize, p: &Preset) -> String {
    let name: String = p.name.chars().map(|c| if c.is_whitespace() { '_' } else { c }).collect();
    let items: Vec<String> = p.items.iter().map(|i| format!("{i:08x}")).collect();
    format!("{k} {:016x} {:08x} {:08x} {} {}", p.model, p.paint, p.finish, if name.is_empty() { "-" } else { &name }, items.join(","))
}

fn from_line(l: &str) -> Option<(usize, Preset)> {
    let w: Vec<&str> = l.split_whitespace().collect();
    if w.len() < 5 {
        return None;
    }
    let items = w.get(5).map_or(Ok(Vec::new()), |s| s.split(',').filter(|x| !x.is_empty()).map(|x| u32::from_str_radix(x, 16)).collect())
        .ok()?;
    Some((
        w[0].parse().ok()?,
        Preset { model: u64::from_str_radix(w[1], 16).ok()?, paint: u32::from_str_radix(w[2], 16).ok()?, finish: u32::from_str_radix(w[3], 16).ok()?, name: w[4].to_string(), items },
    ))
}

/// The file as text: a missing file is empty; bytes that are not UTF-8 (a name edited in another
/// code page) are replaced instead of making the whole file unreadable.
fn read_text(path: &std::path::Path) -> std::io::Result<String> {
    match std::fs::read(path) {
        Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e),
    }
}

fn read_slot(k: usize) -> Option<Preset> {
    let text = read_text(&crate::log::beside(FILE)?).ok()?;
    text.lines().filter_map(from_line).find(|(s, _)| *s == k).map(|x| x.1)
}

/// The file's text with slot k replaced by p; the other slots are kept.
fn with_slot(text: &str, k: usize, p: &Preset) -> String {
    let mut lines: Vec<String> = text.lines().filter(|l| from_line(l).is_some_and(|(s, _)| s != k)).map(str::to_string).collect();
    lines.push(to_line(k, p));
    lines.sort();
    lines.join("\n") + "\n"
}

fn write_slot(k: usize, p: &Preset) -> bool {
    let Some(path) = crate::log::beside(FILE) else { return false };
    // a file that is there but cannot be read is not overwritten (that would lose the other slots)
    let Ok(text) = read_text(&path) else { return false };
    let ok = std::fs::write(path, with_slot(&text, k, p)).is_ok();
    forget_names();
    ok
}

/// The car you are in or within 3 m of, and its model, paint, finish and fitted items.
pub(crate) fn capture(g: &Game) -> Option<(u64, Preset)> {
    let v = crate::spawn::nearest_vehicle(g, 3.0).filter(|&v| v != 0)?;
    let model = crate::spawn::vehicle_model_hash(v)?;
    let p = Preset {
        model,
        paint: crate::spawn::paint_now(g, v, 0x38).unwrap_or(0),
        finish: crate::spawn::paint_now(g, v, 0x20).unwrap_or(0),
        // vehicle-names.txt knows few cars; the menu's catalog knows every one it can spawn
        name: crate::garage::model_name(v).or_else(|| crate::menu::vehicle_name_of(model)).unwrap_or_else(|| format!("{model:016x}")),
        items: crate::garage::look_of(g, v),
    };
    Some((v, p))
}

fn save(g: &Game, k: usize) -> String {
    let Some((_, p)) = capture(g) else { return tr("get in or next to a car first").into() };
    crate::log!("vehx: save slot {k}: {}", to_line(k, &p));
    if write_slot(k, &p) { format!("{} {}: {}", tr("Saved to slot"), k + 1, p.name) } else { tr("could not write the file").into() }
}

fn load(g: &Game, k: usize) -> String {
    let Some(p) = read_slot(k) else { return format!("{} {}: {}", tr("Vehicle preset slot"), k + 1, tr("empty")) };
    spawn_preset(g, &p, &format!("slot {k}")).0
}

/// Spawns a saved car in front of you with its items, paint and finish: the answer, and the new
/// car when the spawn worked (a live vehicle that was not the last spawn before).
pub(crate) fn spawn_preset(g: &Game, p: &Preset, what: &str) -> (String, Option<u64>) {
    let before = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    let r = crate::menu::spawn_entry(g, crate::menu::Kind::Vehicle, &p.name, p.model, 5.0);
    let v = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    if v == 0 || v == before || !crate::spawn::is_live_vehicle(g, v) {
        return (r, None);
    }
    let n = crate::spawn::install_items(g, v, &p.items);
    // a saved look may hold a tracker part: take it off again
    crate::pegasus::adopt(g, v, &p.name);
    let painted = p.paint != 0 && crate::spawn::set_paint(g, v, Some(p.paint)).is_some();
    let finished = p.finish != 0 && crate::spawn::set_finish(g, v, Some(p.finish)).is_some();
    crate::log!("vehx: load {what} on {v:#x}: {n}/{} items, paint {painted}, finish {finished}", p.items.len());
    (format!("{r}: {n} {}", tr("parts")), Some(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_slots_and_reset() {
        assert!(!on(DRIFT));
        ON.fetch_xor(1 << (HORN - BASE), Ordering::Relaxed);
        assert!(on(HORN) && !on(BELT));
        assert!(!on(SLOT), "the slot row is not a switch");
        assert_eq!(slider(SLOT).map(|x| x.1), Some(SLOTS));
        assert_eq!(slider(DRIFT), None);
        reset();
        assert_eq!(ON.load(Ordering::Relaxed), 0);
        assert!(IDS.iter().all(|&i| !help(i).is_empty()));
        assert!(IDS.iter().filter(|&&i| i != SLOT).all(|&i| !label(i).is_empty()));
    }

    #[test]
    fn preset_line_round_trip() {
        let p = Preset { model: 0x1234_5678_9abc_def0, paint: 0xa1b2_c3d4, finish: 7, name: "my car".into(), items: vec![1, 0xffff_ffff] };
        let (k, q) = from_line(&to_line(3, &p)).unwrap();
        assert_eq!(k, 3);
        assert_eq!(q.name, "my_car");
        assert_eq!((q.model, q.paint, q.finish, q.items), (p.model, p.paint, p.finish, p.items));
        let empty = Preset { items: vec![], name: String::new(), ..p };
        assert_eq!(from_line(&to_line(0, &empty)).unwrap().1.items, Vec::<u32>::new());
        assert!(from_line("junk").is_none());
    }

    #[test]
    fn preset_lines_refuse_malformed_fields() {
        let ok = "2 0000000000000001 00000002 00000003 car 00000004,00000005";
        assert_eq!(from_line(ok).map(|x| (x.0, x.1.items)), Some((2, vec![4, 5])));
        for bad in [
            "",
            "2 1 2 3",
            "x 1 2 3 car",
            "-1 1 2 3 car",
            "2 zz 2 3 car",
            "2 1 100000000 3 car",
            "2 1 2 3 car 4,zz",
            "2 10000000000000000 2 3 car",
        ] {
            assert!(from_line(bad).is_none(), "{bad:?}");
        }
        // an empty item list and stray commas are fine; extra fields after the items are ignored
        assert_eq!(from_line("0 1 2 3 car ,,").map(|x| x.1.items), Some(vec![]));
        assert_eq!(from_line("0 1 2 3 car 1 extra").map(|x| x.1.items), Some(vec![1]));
        // a saved name with spaces comes back with underscores, an empty one as "-"
        let p = Preset { model: 1, paint: 0, finish: 0, name: " a\tb ".into(), items: vec![] };
        assert_eq!(from_line(&to_line(4, &p)).unwrap().1.name, "_a_b_");
        let p = Preset { name: String::new(), ..p };
        assert_eq!(from_line(&to_line(4, &p)).unwrap().1.name, "-");
    }

    #[test]
    fn saving_a_slot_keeps_the_others() {
        let p = |name: &str| Preset { model: 1, paint: 2, finish: 3, name: name.into(), items: vec![4] };
        let text = format!("{}\n{}\n", to_line(0, &p("a")), to_line(2, &p("c")));
        let got: Vec<(usize, String)> = with_slot(&text, 2, &p("new")).lines().filter_map(from_line).map(|(k, q)| (k, q.name)).collect();
        assert_eq!(got, [(0, "a".to_string()), (2, "new".to_string())]);
        // a name that is not UTF-8, read lossily, keeps its slot
        let bytes = [to_line(1, &p("x")).as_bytes(), b"\n0 0 0 0 caf\xe9\n"].concat();
        let lossy = String::from_utf8_lossy(&bytes).into_owned();
        assert_eq!(with_slot(&lossy, 3, &p("d")).lines().filter_map(from_line).map(|x| x.0).collect::<Vec<_>>(), [0, 1, 3]);
    }

    #[test]
    fn slot_names_are_cached_until_a_save() {
        let p = |name: &str| Preset { model: 1, paint: 2, finish: 3, name: name.into(), items: vec![] };
        let text = format!("{}
junk
{}
", to_line(0, &p("a")), to_line(3, &p("d e")));
        assert_eq!(names_of(&text), [(0, "a".to_string()), (3, "d_e".to_string())]);
        *NAMES.lock().unwrap() = Some(vec![(1, "cached".into())]);
        assert_eq!(slot_name(1), "2 (cached)", "the label uses the cache, not the file");
        forget_names();
        assert!(NAMES.lock().unwrap().is_none());
    }

    #[test]
    fn rainbow_paints_only_the_car_you_are_in() {
        let handle = |v: u64| [v * 10, 0];
        // the car beside you (nearest) is skipped, the one you are in is picked
        assert_eq!(pick_handle(&[1, 2, 3], [20, 0], handle), Some(2));
        assert_eq!(pick_handle(&[1, 2, 3], [0, 0], handle), None, "on foot: nothing");
        assert_eq!(pick_handle(&[1, 3], [20, 0], handle), None, "your car not found: nothing, not the nearest");
    }

    #[test]
    fn cached_car_only_while_fresh() {
        let t = Instant::now();
        let later = |ms| t + Duration::from_millis(ms);
        assert_eq!(fresh_answer(None, t), None, "never asked: no car");
        assert_eq!(fresh_answer(Some((Some(5), t)), later(100)), Some(5));
        assert_eq!(fresh_answer(Some((None, t)), later(100)), None, "on foot");
        assert_eq!(fresh_answer(Some((Some(5), t)), t + MINE_FRESH), None, "too old: no car");
        // a clock read before the answer (another thread) is not an underflow
        assert_eq!(fresh_answer(Some((Some(5), later(10))), t), Some(5));
    }

    #[test]
    fn rainbow_reuses_only_a_just_made_answer() {
        let t = Instant::now();
        let later = |ms| t + Duration::from_millis(ms);
        assert_eq!(reuse_answer(None, t), None, "never asked: ask");
        assert_eq!(reuse_answer(Some((Some(5), t)), later(50)), Some(Some(5)));
        assert_eq!(reuse_answer(Some((None, t)), later(50)), Some(None), "on foot is an answer too");
        assert_eq!(reuse_answer(Some((Some(5), t)), t + MINE_REUSE), None, "older: ask again");
        assert_eq!(reuse_answer(Some((Some(5), later(10))), t), Some(Some(5)));
    }

    #[test]
    fn my_vehicle_does_not_wait_again_right_after_a_miss() {
        // review12 (Review 8 #2): a stalled script thread costs one MINE_WAIT per MINE_BACKOFF
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        assert_eq!(plan_ask(None, None, t), Ask::Now);
        assert_eq!(plan_ask(Some((Some(5), t)), None, at(50)), Ask::Reuse(Some(5)));
        assert_eq!(plan_ask(Some((None, t)), None, at(50)), Ask::Reuse(None), "on foot is an answer");
        assert_eq!(plan_ask(Some((Some(5), t)), Some(at(300)), at(400)), Ask::Skip, "just missed: no wait");
        assert_eq!(plan_ask(Some((Some(5), t)), Some(at(300)), at(300) + MINE_BACKOFF), Ask::Now, "later: ask again");
        assert_eq!(plan_ask(None, Some(at(10)), t), Ask::Skip, "clock order does not matter");
        assert!(MINE_WAIT < crate::scriptthread::POLL && MINE_WAIT >= Duration::from_millis(100));
    }

    #[test]
    fn a_missed_answer_keeps_the_car_you_were_just_in() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        // in car 5 half a second ago, then the script thread missed: still car 5
        assert_eq!(after_miss(Some((Some(5), t)), at(500)), Some(5));
        // also while my_vehicle is not asking again after the miss
        assert_eq!(plan_ask(Some((Some(5), t)), Some(at(300)), at(400)), Ask::Skip);
        assert_eq!(after_miss(Some((Some(5), t)), at(400)), Some(5));
        // on foot stays on foot, an old answer is not trusted, no answer yet is not known
        assert_eq!(after_miss(Some((None, t)), at(500)), None);
        assert_eq!(after_miss(Some((Some(5), t)), t + MINE_FRESH), None);
        assert_eq!(after_miss(None, t), None);
        assert!(MINE_FRESH > MINE_BACKOFF, "the last answer outlives the time my_vehicle does not ask");
    }

    #[test]
    fn horn_boost_keeps_the_direction() {
        assert_eq!(horn_speed(10.0), Some(10.0 + HORN_STEP));
        assert_eq!(horn_speed(0.0), Some(HORN_STEP), "from a stop: forward");
        assert_eq!(horn_speed(-0.2), Some(HORN_STEP), "a creep backwards counts as a stop");
        assert_eq!(horn_speed(-5.0), None, "reversing: not flipped to forward");
        assert_eq!(horn_speed(HORN_MAX - 0.1), Some(HORN_MAX));
        assert_eq!(horn_speed(HORN_MAX), None);
        assert_eq!(horn_speed(f32::NAN), None);
    }

    #[test]
    fn control_ids_match_names_text() {
        // the hash-slot values names-text.tsv lists for these input names
        assert_eq!([INPUT_VEH_HORN, INPUT_VEH_ACCELERATE, INPUT_VEH_BRAKE, INPUT_VEH_MOVE_LR], [0x63A0_D258, 0x5B9F_D4E2, 0x6E1F_639B, 0xF1E2_852C]);
    }
}
