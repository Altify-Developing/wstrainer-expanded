// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Per-car performance (ids 4360..4368, worldx.rs dispatch, Menu > Handling): engine power, top
//! speed boost, speed limit, gravity, top gear limit and livery for the car you are in, through the
//! game's own per-vehicle commands (natives-gta6-merged.json), plus a read-only gearbox and drive
//! summary from the handling parts (handling_vi::gearbox). The commands act on one car, not on
//! the handling parts every car of the model shares, so nothing here edits shared data, except the
//! handling file load row, which goes through handling_lab's validated-only write path.
//! Untested in game: every row says so. Reset everything and unload put back what was changed.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

// natives (natives-gta6-merged.json; a vehicle is 2 cells). Confidence from the table.
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
/// (veh, float multiplier) -> vehicle control settings +0x78 (exe-ghidra-consensus)
const SET_VEHICLE_CHEAT_POWER_INCREASE: u64 = 0xAD41_E5E7_3182_066B;
/// (veh, float percent) (listing; 200 script calls)
const MODIFY_VEHICLE_TOP_SPEED: u64 = 0x8B35_3295_CA52_6C73;
/// (veh, float m/s) (model-verified)
const SET_VEHICLE_MAX_SPEED: u64 = 0xD264_EE6C_3356_2751;
/// (veh, bool) (model-verified-medium)
const SET_VEHICLE_GRAVITY: u64 = 0x588A_DBCC_60B3_3179;
/// (veh) -> int, gearbox +0xD4 (exe-ghidra-consensus-3)
const GET_NUM_AVAILABLE_VEHICLE_GEARS: u64 = 0x5480_F51B_CA4D_D119;
/// (veh, int max, int min) -> gearbox +0xD8 / +0xDC, -1 = all (exe-behaviour-medium)
const SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR: u64 = 0xAD16_95F6_26AD_9EE8;
/// (veh) -> float m/s (listing; 30 calls)
const GET_VEHICLE_ESTIMATED_MAX_SPEED: u64 = 0x6EAD_60F4_01AD_0CBB;
/// (veh, int) (model-verified-medium); the table has no getter and no count
const SET_VEHICLE_LIVERY: u64 = 0xED60_C59F_F0F9_6510;

pub const BASE: usize = 4360;
pub const POWER: usize = BASE;
pub const TOP: usize = BASE + 1;
pub const LIMIT: usize = BASE + 2;
pub const GRAVITY: usize = BASE + 3;
pub const GEAR: usize = BASE + 4;
pub const LIVERY: usize = BASE + 5;
pub const INFO: usize = BASE + 6;
/// Save / load the model's handling file (handling_file.rs; load writes validated fields only).
pub const SAVE: usize = BASE + 7;
pub const LOAD: usize = BASE + 8;
pub const END: usize = BASE + 9;
pub const IDS: [usize; 9] = [POWER, TOP, LIMIT, GRAVITY, GEAR, LIVERY, INFO, SAVE, LOAD];

/// Engine power multipliers; [0] is stock.
pub const POWERS: [f32; 7] = [1.0, 1.25, 1.5, 2.0, 3.0, 5.0, 10.0];
/// Top speed boost in percent (the game clamps its own top-speed modifier to -99..100); [0] is stock.
pub const TOPS: [f32; 6] = [0.0, 10.0, 25.0, 50.0, 75.0, 100.0];
/// Speed limits in km/h; [0] is off.
pub const LIMITS: [f32; 7] = [0.0, 30.0, 50.0, 80.0, 120.0, 160.0, 200.0];
/// Livery slider: 0 = not touched, k = livery k - 1.
pub const LIVERIES: usize = 17;
/// Top gear slider: 0 = all gears, k = top gear k.
pub const GEARS: usize = 11;
/// "off" for SET_VEHICLE_MAX_SPEED (the handling file's own fSpeedLimiter uses -1 for off).
const NO_LIMIT: f32 = -1.0;

/// Slider positions shown for the car in SHOWN: POWER, TOP, LIMIT, GRAVITY (0 on, 1 off), GEAR,
/// LIVERY. Each car's own positions live in its TOUCHED entry (review12: per car, not global).
static AT: [AtomicUsize; 6] = [const { AtomicUsize::new(0) }; 6];
/// Gear count of the shown car, for the label (0 = not asked yet).
static GEAR_COUNT: AtomicUsize = AtomicUsize::new(0);
/// The car (script handle) AT and GEAR_COUNT describe; None on foot or not seen yet.
static SHOWN: Mutex<Option<[u64; 2]>> = Mutex::new(None);

/// What was changed on which car, so reset can put it back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Touched {
    car: [u64; 2],
    /// bit k = row BASE + k was changed from stock
    bits: u32,
    /// gear count when the top gear was first limited
    gears: u64,
    /// slider position of each row on this car
    at: [usize; 6],
}
static TOUCHED: Mutex<Vec<Touched>> = Mutex::new(Vec::new());
/// Reset everything asked for the touched cars to be put back (done by `tick`).
static UNDO: AtomicBool = AtomicBool::new(false);

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn sliders(i: usize) -> usize {
    match i {
        POWER => POWERS.len(),
        TOP => TOPS.len(),
        LIMIT => LIMITS.len(),
        GRAVITY => 2,
        GEAR => GEARS,
        LIVERY => LIVERIES,
        _ => 0,
    }
}

/// Next slider position, wrapping.
fn next(k: usize, n: usize, fwd: bool) -> usize {
    if n == 0 {
        0
    } else if fwd {
        (k + 1) % n
    } else {
        (k + n - 1) % n
    }
}

/// The native call for row `i` at slider position `k`, with `gears` the car's gear count:
/// (native, args after the vehicle). None when the position means "leave it" (livery 0).
fn command(i: usize, k: usize, gears: u64) -> Option<(u64, Vec<u64>)> {
    match i {
        POWER => Some((SET_VEHICLE_CHEAT_POWER_INCREASE, vec![f(POWERS[k % POWERS.len()])])),
        TOP => Some((MODIFY_VEHICLE_TOP_SPEED, vec![f(TOPS[k % TOPS.len()])])),
        LIMIT => {
            let kmh = LIMITS[k % LIMITS.len()];
            Some((SET_VEHICLE_MAX_SPEED, vec![f(if kmh > 0.0 { kmh / 3.6 } else { NO_LIMIT })]))
        }
        GRAVITY => Some((SET_VEHICLE_GRAVITY, vec![u64::from(k % 2 == 0)])),
        // all gears: (count, 1), as the game's only script call puts it back; else top gear k.
        // An unknown or nonsense gear count (0, or -1 read as 0xffffffff) sends nothing: "all
        // gears" would then be top gear 0 or a garbage number.
        GEAR if !gears_known(gears) => None,
        GEAR => Some((SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR, vec![if k == 0 || k as u64 > gears { gears } else { k as u64 }, 1])),
        LIVERY => (k > 0).then(|| (SET_VEHICLE_LIVERY, vec![(k - 1) as u64])),
        _ => None,
    }
}

/// A gear count the gear row can use: 1 up to the slider's highest gear.
fn gears_known(gears: u64) -> bool {
    (1..GEARS as u64).contains(&gears)
}

/// The commands that put a touched car back to stock (livery has no getter: left as it is).
fn undo_commands(t: &Touched) -> Vec<(u64, Vec<u64>)> {
    (0..6).filter(|&k| t.bits >> k & 1 == 1).filter_map(|k| command(BASE + k, 0, t.gears)).collect()
}

/// Remember that row `i` changed `car`; position 0 (stock) on a car clears its bit.
fn note(list: &mut Vec<Touched>, car: [u64; 2], i: usize, k: usize, gears: u64) {
    let bit = 1u32 << (i - BASE);
    let at = list.iter().position(|t| t.car == car);
    if k == 0 {
        if let Some(p) = at {
            list[p].bits &= !bit;
            list[p].at[i - BASE] = 0;
            if list[p].bits == 0 {
                list.remove(p);
            }
        }
        return;
    }
    let p = at.unwrap_or_else(|| {
        list.push(Touched { car, ..Touched::default() });
        list.len() - 1
    });
    list[p].bits |= bit;
    list[p].at[i - BASE] = k;
    if i == GEAR && list[p].gears == 0 {
        list[p].gears = gears;
    }
}

/// The slider positions and noted gear count of `car`: all stock (0) for a car not touched.
fn positions(list: &[Touched], car: [u64; 2]) -> ([usize; 6], u64) {
    list.iter().find(|t| t.car == car).map_or(([0; 6], 0), |t| (t.at, t.gears))
}

/// Drop the entries of cars that are gone, so a script handle the game hands to a new car does
/// not inherit the old car's positions (or its gear count at undo).
fn prune(list: &mut Vec<Touched>, exists: impl Fn([u64; 2]) -> bool) {
    list.retain(|t| exists(t.car));
}

fn touched() -> std::sync::MutexGuard<'static, Vec<Touched>> {
    TOUCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Show `car`'s own positions on the sliders.
fn show(car: Option<[u64; 2]>, at: [usize; 6], gears: u64) {
    for (a, k) in AT.iter().zip(at) {
        a.store(k, Ordering::Relaxed);
    }
    GEAR_COUNT.store(gears as usize, Ordering::Relaxed);
    *SHOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = car;
}

fn exists(car: [u64; 2]) -> bool {
    native(DOES_ENTITY_EXIST, &car).is_some_and(|r| r[0] & 0xff != 0)
}

/// Script thread (menu.rs `sense`, every 1-2 s): the car you are in (None on foot). When it is
/// not the car the sliders show, they switch to that car's own positions (stock for a car not
/// changed here), so a step never starts from the last car's position.
pub fn seen_car(car: Option<[u64; 2]>) {
    if *SHOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) == car {
        return;
    }
    let mut list = touched();
    prune(&mut list, exists);
    let (at, gears) = car.map_or(([0; 6], 0), |c| positions(&list, c));
    drop(list);
    show(car, at, gears);
}

fn row_name(i: usize) -> &'static str {
    match i {
        POWER => tr("Engine power"),
        TOP => tr("Top speed boost"),
        LIMIT => tr("Speed limit"),
        GRAVITY => tr("Car gravity"),
        GEAR => tr("Top gear"),
        LIVERY => tr("Livery"),
        SAVE => tr("Save handling to file"),
        LOAD => tr("Load handling file"),
        _ => tr("Gearbox and drive info"),
    }
}

pub fn label(i: usize) -> String {
    let k = |i: usize| AT[i - BASE].load(Ordering::Relaxed);
    let untested = tr("untested");
    let v = match i {
        POWER => format!("x{}", POWERS[k(i) % POWERS.len()]),
        TOP => format!("+{}%", TOPS[k(i) % TOPS.len()]),
        LIMIT => {
            let l = LIMITS[k(i) % LIMITS.len()];
            if l > 0.0 { format!("{l} km/h") } else { tr("off").into() }
        }
        GRAVITY => crate::worldx::on_off(k(i) % 2 == 0).to_string(),
        GEAR => match (k(i), GEAR_COUNT.load(Ordering::Relaxed)) {
            (0, 0) => tr("all").into(),
            (0, n) => format!("{} ({n})", tr("all")),
            (g, _) => format!("{g}"),
        },
        LIVERY => match k(i) {
            0 => tr("game").into(),
            n => format!("{}", n - 1),
        },
        _ => return format!("{} ({untested})", row_name(i)),
    };
    format!("{}: {v} ({untested})", row_name(i))
}

pub fn help(i: usize) -> &'static str {
    match i {
        POWER => tr("Left / Right: engine power of the car you are in, this car only (untested)"),
        TOP => tr("Left / Right: raise the top speed of the car you are in, this car only (untested)"),
        LIMIT => tr("Left / Right: cap the speed of the car you are in; off removes the cap (untested)"),
        GRAVITY => tr("Turn gravity off for the car you are in, this car only (untested)"),
        GEAR => tr("Left / Right: highest gear the car you are in may use; all puts it back (untested)"),
        LIVERY => tr("Left / Right: livery of the car you are in, if the model has any; cannot be put back (untested)"),
        INFO => tr("Shows gears, ratios, top speed, drive (front / rear) and torque of the car you are in; changes nothing"),
        SAVE => tr("Saves every handling number of the car you are in to a file named after the model, beside the log; changes nothing"),
        LOAD => tr("Loads the model's handling file; writes only fields a live test has confirmed, skips the rest (see log; untested)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        POWER..=LIVERY => Some((Some(AT[i - BASE].load(Ordering::Relaxed)), sliders(i))),
        _ => None,
    }
}

/// Script thread: the car the player is in, if it exists.
fn my_car() -> Option<[u64; 2]> {
    let me = native(PLAYER_PED_ID, &[])?;
    let v = native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0)?;
    native(DOES_ENTITY_EXIST, &v).filter(|r| r[0] & 0xff != 0).map(|_| v)
}

fn run(id: u64, car: [u64; 2], args: &[u64]) -> Option<[u64; 4]> {
    native(id, &[&car[..], args].concat())
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    if i == INFO {
        return if fwd { info(g) } else { String::new() };
    }
    if i == SAVE || i == LOAD {
        return if fwd { file(g, i == LOAD) } else { String::new() };
    }
    if !(POWER..=LIVERY).contains(&i) {
        return String::new();
    }
    let done = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        let car = my_car()?;
        // the step starts from this car's own position (review12), not the last car's
        let (at, mut noted) = positions(&touched(), car);
        let k = next(at[i - BASE], sliders(i), fwd);
        let gears = if i == GEAR { run(GET_NUM_AVAILABLE_VEHICLE_GEARS, car, &[]).map_or(0, |r| r[0] & 0xffff_ffff) } else { 0 };
        if i == GEAR && !gears_known(gears) {
            // nothing sent, nothing noted: the slider stays where it was
            return Some((car, at, noted, Err(gears)));
        }
        if let Some((id, args)) = command(i, k, gears) {
            run(id, car, &args);
        }
        let mut list = touched();
        note(&mut list, car, i, k, gears);
        let at;
        (at, noted) = positions(&list, car);
        drop(list);
        if i == GEAR {
            // the label shows the count the car reports now
            noted = gears;
        }
        Some((car, at, noted, Ok(())))
    });
    match done {
        Some(Some((car, at, gears, Err(n)))) => {
            show(Some(car), at, gears);
            crate::log!("vehtune: top gear not changed, the car reports {n} gears");
            // an existing menu string: no new translation needed
            format!("{}: {}", row_name(GEAR), tr("this model has none"))
        }
        Some(Some((car, at, gears, Ok(())))) => {
            show(Some(car), at, gears);
            label(i)
        }
        Some(None) => tr("get in a car first").into(),
        None => tr("the game did not answer; try again").into(),
    }
}

/// Read-only: gearbox summary from the handling parts, plus the game's own gear count and
/// estimated top speed for the car. Logged too.
fn info(g: &Game) -> String {
    let Some(v) = crate::vehx::my_vehicle(g) else { return tr("get in a car first").into() };
    let parts = match crate::handling_vi::car_gearbox(g.base, v) {
        Ok((name, line)) => format!("{name:08x}: {line}"),
        Err(e) => format!("handling: {e}"),
    };
    let game = crate::scriptthread::call_for(crate::scriptthread::POLL, || {
        let car = my_car()?;
        let n = run(GET_NUM_AVAILABLE_VEHICLE_GEARS, car, &[])?[0] & 0xffff_ffff;
        let top = f32::from_bits(run(GET_VEHICLE_ESTIMATED_MAX_SPEED, car, &[])?[0] as u32);
        Some((n, top))
    })
    .flatten();
    let game = game.map_or_else(|| "game: ?".to_string(), |(n, top)| format!("game: gearbox count {n}, est. max {top} m/s"));
    crate::log!("vehtune info: {parts} | {game}");
    format!("{parts} | {game}")
}

/// Save or load the handling file of the car you are in (handling_file.rs). A load writes only
/// validated fields (none in this build) through handling_lab::commit, so Reset everything and unload
/// put them back. Details go to the log.
fn file(g: &Game, load: bool) -> String {
    if crate::vehx::my_vehicle(g).is_none() {
        return tr("get in a car first").into();
    }
    if !load {
        return match crate::handling_file::save(g, None) {
            Ok((_, n)) => format!("{}: {n}", tr("Saved, values")),
            Err(e) => e,
        };
    }
    match crate::handling_file::load(g, None, false) {
        Ok((w, s, _)) => format!("{}: {w} / {s}", tr("Written / skipped (see log)")),
        Err(e) if e.starts_with("no file") => tr("No handling file for this model yet").into(),
        Err(e) => e,
    }
}

/// Menu > Reset everything: sliders back to stock; the next worker tick puts the touched cars back
/// (reset can run on the menu thread, which must not wait for the script thread).
pub fn reset() {
    for a in &AT {
        a.store(0, Ordering::Relaxed);
    }
    UNDO.store(true, Ordering::Relaxed);
}

/// Worker tick: run a pending reset. If the script thread does not answer, the list is kept and
/// the next tick tries again (undo_all takes it only when it runs).
// both branches clear the flag, for different reasons (nothing to undo, undone)
#[allow(clippy::if_same_then_else)]
pub fn tick() {
    if UNDO.load(Ordering::Relaxed) {
        if touched().is_empty() {
            UNDO.store(false, Ordering::Relaxed);
        } else if crate::scriptthread::call_for(crate::scriptthread::POLL, undo_all).is_some() {
            UNDO.store(false, Ordering::Relaxed);
        }
    }
}

/// Unload: put every touched car back now.
pub fn shutdown() {
    UNDO.store(false, Ordering::Relaxed);
    for a in &AT {
        a.store(0, Ordering::Relaxed);
    }
    if !touched().is_empty() {
        crate::scriptthread::call(undo_all);
    }
}

/// Script thread: stock values back on every car still there.
fn undo_all() {
    let list = std::mem::take(&mut *touched());
    for t in list {
        if exists(t.car) {
            for (id, args) in undo_commands(&t) {
                run(id, t.car, &args);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_match_the_sliders() {
        assert_eq!(command(POWER, 0, 0), Some((SET_VEHICLE_CHEAT_POWER_INCREASE, vec![f(1.0)])));
        assert_eq!(command(POWER, 3, 0), Some((SET_VEHICLE_CHEAT_POWER_INCREASE, vec![f(2.0)])));
        assert_eq!(command(TOP, 5, 0), Some((MODIFY_VEHICLE_TOP_SPEED, vec![f(100.0)])));
        assert_eq!(command(LIMIT, 0, 0), Some((SET_VEHICLE_MAX_SPEED, vec![f(-1.0)])));
        assert_eq!(command(LIMIT, 3, 0), Some((SET_VEHICLE_MAX_SPEED, vec![f(80.0 / 3.6)])));
        assert_eq!(command(GRAVITY, 0, 0), Some((SET_VEHICLE_GRAVITY, vec![1])));
        assert_eq!(command(GRAVITY, 1, 0), Some((SET_VEHICLE_GRAVITY, vec![0])));
        assert_eq!(command(GEAR, 0, 7), Some((SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR, vec![7, 1])));
        assert_eq!(command(GEAR, 3, 7), Some((SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR, vec![3, 1])));
        // above the car's gear count: all gears
        assert_eq!(command(GEAR, 9, 7), Some((SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR, vec![7, 1])));
        // review11: unknown gear count (0, or -1 as u32): no command, not "top gear 0"
        assert_eq!(command(GEAR, 0, 0), None);
        assert_eq!(command(GEAR, 3, 0), None);
        assert_eq!(command(GEAR, 0, 0xffff_ffff), None);
        assert_eq!(command(GEAR, 0, 10), Some((SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR, vec![10, 1])));
        assert_eq!(command(GEAR, 0, 11), None);
        assert_eq!(command(LIVERY, 0, 0), None);
        assert_eq!(command(LIVERY, 1, 0), Some((SET_VEHICLE_LIVERY, vec![0])));
        assert_eq!(command(INFO, 1, 0), None);
    }

    #[test]
    fn sliders_wrap_both_ways() {
        assert_eq!(next(0, 7, false), 6);
        assert_eq!(next(6, 7, true), 0);
        assert_eq!(next(2, 7, true), 3);
        assert_eq!(next(0, 0, true), 0);
        for i in IDS {
            let s = slider(i);
            // info, save and load are plain actions
            assert_eq!(s.is_some(), i < INFO, "{i}");
            if let Some((Some(k), n)) = s {
                assert!(k < n && n >= 2);
            }
        }
    }

    #[test]
    fn touched_cars_are_tracked_and_put_back() {
        let (a, b) = ([1, 0], [2, 0]);
        let mut l = Vec::new();
        note(&mut l, a, POWER, 3, 0);
        note(&mut l, a, GEAR, 2, 6);
        note(&mut l, a, GEAR, 4, 9); // the first count is kept
        note(&mut l, b, LIVERY, 2, 0);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], Touched { car: a, bits: 1 | 1 << 4, gears: 6, at: [3, 0, 0, 0, 4, 0] });
        let undo = undo_commands(&l[0]);
        assert_eq!(undo, vec![(SET_VEHICLE_CHEAT_POWER_INCREASE, vec![f(1.0)]), (SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR, vec![6, 1])]);
        // livery has nothing to put back
        assert!(undo_commands(&l[1]).is_empty());
        // back to stock by hand: the bit goes, then the car
        note(&mut l, a, POWER, 0, 0);
        note(&mut l, a, GEAR, 0, 0);
        assert_eq!(l, vec![Touched { car: b, bits: 1 << 5, gears: 0, at: [0, 0, 0, 0, 0, 2] }]);
    }

    #[test]
    fn sliders_are_per_car() {
        // review12 (Review 11 open #4): each car keeps its own positions; a car not changed here
        // starts from stock, not from the last car's position
        let (a, b) = ([1, 0], [2, 0]);
        let mut l = Vec::new();
        note(&mut l, a, POWER, 4, 0);
        note(&mut l, a, GEAR, 3, 6);
        assert_eq!(positions(&l, a), ([4, 0, 0, 0, 3, 0], 6));
        assert_eq!(positions(&l, b), ([0; 6], 0), "another car: stock");
        assert_eq!(next(positions(&l, b).0[0], sliders(POWER), true), 1, "first step on b");
        note(&mut l, b, POWER, 1, 0);
        assert_eq!(positions(&l, a).0[0], 4, "a keeps its own");
        assert_eq!(positions(&l, b).0[0], 1);
        // back to stock clears the position too
        note(&mut l, a, GEAR, 0, 0);
        assert_eq!(positions(&l, a), ([4, 0, 0, 0, 0, 0], 6));
        // a car that is gone is dropped, so a reused handle starts from stock
        prune(&mut l, |c| c != a);
        assert_eq!(positions(&l, a), ([0; 6], 0));
        assert_eq!(l.len(), 1);
    }

    #[test]
    fn rows_have_labels_and_help() {
        for i in IDS {
            assert!(label(i).contains("untested"), "{i}");
            assert!(!help(i).is_empty(), "{i}");
        }
        assert_eq!(END, BASE + IDS.len());
    }
}
