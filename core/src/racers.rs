// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! World > Street racers: 1 to 4 fast cars with aggressive drivers, spawned on the road ahead.
//!
//! Each car is a Sports or Super model from the vehicle catalog, placed on the vehicle node
//! closest to a point `dist` metres ahead of the player (GET_CLOSEST_VEHICLE_NODE_WITH_HEADING,
//! falling back to the heading offset snapped to the ground). The driver is a local's model.
//! Modes: cruise (drive-wander, fast and aggressive), race (drive to the waypoint, or 2 km
//! ahead, at top speed), chase (follow the player). They are deleted when more than 1.5 km
//! away or 5 minutes old. Experimental, not tested in game.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const BASE: usize = 3800;
pub const SPAWN: usize = BASE;
pub const MODE_ROW: usize = BASE + 1;
pub const COUNT_ROW: usize = BASE + 2;
pub const DIST_ROW: usize = BASE + 3;
pub const CLEAR: usize = BASE + 4;
pub const END: usize = BASE + 5;
pub const IDS: [usize; 5] = [SPAWN, MODE_ROW, COUNT_ROW, DIST_ROW, CLEAR];

const GET_CLOSEST_VEHICLE_NODE_WITH_HEADING: u64 = 0x34DB_CCAB_DC30_02B3;
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const SET_DRIVER_ABILITY: u64 = 0xFBD0_3A3C_4E6A_0057;
const SET_DRIVER_AGGRESSIVENESS: u64 = 0x35EF_B1C3_58CE_09F7;
const TASK_VEHICLE_DRIVE_WANDER: u64 = 0x62CC_82FF_B7FE_BD6A;
const TASK_VEHICLE_DRIVE_TO_DESTINATION: u64 = 0xEBCA_BA7C_80DB_E5F2;
const TASK_VEHICLE_FOLLOW: u64 = 0xF9D9_1C49_03AB_A560;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;

/// Driving style: rushed, ignores lights, overtakes (the game's 0x400C0025 "rushed").
const STYLE_RUSHED: u64 = 0x400C_0025;
/// Driving style: avoids cars only at the last moment, ignores lights (786468).
const STYLE_RACE: u64 = 0x000C_0024;
const CRUISE_SPEED: f32 = 40.0;
const RACE_SPEED: f32 = 80.0;
const CHASE_SPEED: f32 = 60.0;
const RACE_AHEAD: f32 = 2000.0;
const GAP: f32 = 14.0;

pub const MAX: usize = 4;
pub const DISTS: [u32; 8] = [100, 200, 300, 400, 500, 600, 700, 800];
pub const DESPAWN_M: f32 = 1500.0;
pub const LIFETIME: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Cruise,
    Race,
    Chase,
}

const MODES: [Mode; 3] = [Mode::Cruise, Mode::Race, Mode::Chase];

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Cruise => tr("cruise ahead"),
            Mode::Race => tr("race me"),
            Mode::Chase => tr("chase me"),
        }
    }

    fn parse(w: &str) -> Option<Self> {
        match w.to_ascii_lowercase().as_str() {
            "cruise" | "wander" | "ahead" => Some(Mode::Cruise),
            "race" | "raceme" => Some(Mode::Race),
            "chase" | "follow" | "chaseme" => Some(Mode::Chase),
            _ => None,
        }
    }
}

static MODE: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(2);
/// Index into DISTS (300 m).
static DIST: AtomicUsize = AtomicUsize::new(2);

struct Racer {
    ped: [u64; 2],
    thread: u64,
    car: u64,
    born: Instant,
}

static RACERS: Mutex<(Option<Game>, Vec<Racer>, Option<Instant>)> = Mutex::new((None, Vec::new(), None));

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

/// `racers <n> [cruise|race|chase] [dist]`: (count 1-4, mode, metres 100-800).
pub fn parse_args(args: &[&str]) -> Result<(usize, Mode, u32), String> {
    let usage = || "usage: racers <1-4> [cruise|race|chase] [100-800]".to_string();
    let (mut n, mut mode, mut dist) = (COUNT.load(Ordering::Relaxed).clamp(1, MAX), MODES[MODE.load(Ordering::Relaxed) % 3], DISTS[DIST.load(Ordering::Relaxed) % DISTS.len()]);
    let mut nums = 0;
    for w in args {
        if let Some(m) = Mode::parse(w) {
            mode = m;
        } else if let Ok(x) = w.trim_end_matches('m').parse::<u32>() {
            if nums == 0 {
                n = x as usize;
            } else {
                dist = x;
            }
            nums += 1;
        } else {
            return Err(usage());
        }
    }
    if !(1..=MAX).contains(&n) || !(100..=800).contains(&dist) {
        return Err(usage());
    }
    Ok((n, mode, dist))
}

/// Whether a racer this far from the player and this old goes.
pub fn expired(age: Duration, dist: Option<f32>) -> bool {
    age >= LIFETIME || dist.is_none_or(|d| d > DESPAWN_M)
}

/// Where racer `i` aims for before snapping to a road: staggered along the heading.
pub fn aim(p: [f32; 3], fw: [f32; 2], dist: f32, i: usize) -> [f32; 2] {
    let d = dist + i as f32 * GAP;
    [p[0] + fw[0] * d, p[1] + fw[1] * d]
}

/// Unit forward vector of a game heading in degrees.
pub fn heading_dir(h: f32) -> [f32; 2] {
    let r = h.to_radians();
    [-r.sin(), r.cos()]
}

/// A forward vector read from the player's matrix, as a unit vector on the ground; north when it
/// is unreadable, not finite or too short to point anywhere (straight up or down, garbage), so no
/// NaN or far-off spot reaches a spawn or a teleport.
pub(crate) fn flat_forward(v: Option<[f32; 2]>) -> [f32; 2] {
    let Some([x, y]) = v else { return [0.0, 1.0] };
    let n = x.hypot(y);
    if !n.is_finite() || n < 0.1 {
        return [0.0, 1.0];
    }
    [x / n, y / n]
}

/// The road node closest to `xy` and its forward direction, turned to agree with `fw`.
pub(crate) fn road_node(g: &Game, xy: [f32; 2], z: f32, fw: [f32; 2]) -> Option<([f32; 3], [f32; 2])> {
    let at = crate::scriptthread::v3([xy[0], xy[1], z]);
    let r = crate::scriptthread::call(move || {
        #[repr(C, align(16))]
        struct Out([u64; 4]);
        let (mut pos, mut h) = (Out([0; 4]), 0u64);
        let ok = native(GET_CLOSEST_VEHICLE_NODE_WITH_HEADING, &[at[0], at[1], pos.0.as_mut_ptr() as u64, &raw mut h as u64, 1, f(3.0), 0])?[0] & 0xff != 0;
        ok.then(|| (crate::scriptthread::to_v3(&pos.0), f32::from_bits(h as u32)))
    })
    .flatten();
    let (q, h) = r?;
    if !q.iter().all(|v| v.is_finite()) || !h.is_finite() || (q[0] - xy[0]).hypot(q[1] - xy[1]) > 150.0 || q == [0.0; 3] {
        log!("racers: road node near ({:.0}, {:.0}) rejected: {q:?} {h}", xy[0], xy[1]);
        return None;
    }
    let mut d = heading_dir(h);
    if d[0] * fw[0] + d[1] * fw[1] < 0.0 {
        d = [-d[0], -d[1]];
    }
    let _ = g;
    log!("racers: road node near ({:.0}, {:.0}) accepted: ({:.1}, {:.1}, {:.1}) heading {h:.0}", xy[0], xy[1], q[0], q[1], q[2]);
    Some((q, d))
}

fn place(g: &Game, p: [f32; 3], fw: [f32; 2], dist: f32, i: usize) -> ([f32; 3], [f32; 2]) {
    let xy = aim(p, fw, dist, i);
    if let Some(r) = road_node(g, xy, p[2], fw) {
        return r;
    }
    let z = crate::spawn::ground_z(g, xy[0], xy[1], p[2] + 50.0).unwrap_or(p[2]);
    ([xy[0], xy[1], z], fw)
}

/// Spawns `n` racers in the background; the answer is immediate.
pub fn start(g: &Game, n: usize, mode: Mode, dist: u32) -> String {
    let cars = crate::menu::sports_cars();
    if cars.is_empty() {
        return tr("no sports cars in the vehicle list").into();
    }
    let g = *g;
    crate::background(move || {
        let made = spawn_all(&g, n, mode, dist as f32, &cars);
        log!("racers: {made} of {n} spawned ({mode:?}, {dist} m)");
    });
    tr("spawning {n} street racers ({mode}, {d} m ahead)...").replacen("{n}", &n.to_string(), 1).replacen("{mode}", mode.name(), 1).replacen("{d}", &dist.to_string(), 1)
}

fn spawn_all(g: &Game, n: usize, mode: Mode, dist: f32, cars: &[(String, u64)]) -> usize {
    let Ok(me) = crate::game::player_ped(g) else { return 0 };
    let Some(p) = crate::game::world_position(me) else { return 0 };
    let fw = flat_forward(crate::mem::read::<[f32; 2]>(me + 0x50));
    let goal = match mode {
        Mode::Race => Some(crate::spawn::waypoint(g).map_or_else(
            || {
                let (x, y) = (p[0] + fw[0] * RACE_AHEAD, p[1] + fw[1] * RACE_AHEAD);
                [x, y, crate::spawn::ground_z(g, x, y, p[2] + 200.0).unwrap_or(p[2])]
            },
            |[x, y]| [x, y, crate::spawn::ground_z(g, x, y, 1000.0).unwrap_or(0.0)],
        )),
        _ => None,
    };
    let mut made = 0;
    for i in 0..n {
        if crate::stopping() {
            break;
        }
        let (name, hash) = &cars[(crate::spawn::random() as usize) % cars.len()];
        let Some(model) = crate::spawn::model_by_hash(g, *hash) else { continue };
        let (at, dir) = place(g, p, fw, dist, i);
        let bottom = crate::spawn::model_info(g, model).and_then(|mi| crate::mem::read::<f32>(mi + 0x38)).unwrap_or(-0.5);
        let at = [at[0], at[1], at[2] - bottom + 0.3];
        let Some(car) = crate::spawn::spawn_vehicle_real(g, model, at, dir) else {
            log!("racers: {name} did not spawn");
            continue;
        };
        if !crate::nap(Duration::from_millis(800)) {
            // unloading: no driver or task now, and no car left behind that nothing would remove
            crate::spawn::delete_vehicles(g, &[car]);
            break;
        }
        crate::spawn::vehicle_to_world(g, car, at, dir);
        let heading = dir[1].atan2(dir[0]).to_degrees() - 90.0;
        let Some((ped, thread)) = crate::people::spawn_driver(g, [at[0] + 3.0, at[1], at[2] + 1.0], heading) else {
            crate::spawn::delete_vehicles(g, &[car]);
            continue;
        };
        let base = g.base;
        let tasked = crate::people::on_ped_thread(thread, move || {
            // the car can be gone by now (handle_of gives [0, 0] for a freed slot): no tasks on it
            let v = crate::scriptthread::handle_of(base, car);
            if v[0] == 0 || native(DOES_ENTITY_EXIST, &ped).is_none_or(|r| r[0] & 0xff == 0) {
                return false;
            }
            let me = native(PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
            native(SET_PED_INTO_VEHICLE, &[ped[0], ped[1], v[0], v[1], u64::from(u32::MAX)]);
            native(SET_DRIVER_ABILITY, &[ped[0], ped[1], f(1.0)]);
            native(SET_DRIVER_AGGRESSIVENESS, &[ped[0], ped[1], f(1.0)]);
            match (mode, goal) {
                (Mode::Race, Some(at)) => {
                    let to = crate::scriptthread::v3(at);
                    native(TASK_VEHICLE_DRIVE_TO_DESTINATION, &[ped[0], ped[1], v[0], v[1], to[0], to[1], f(RACE_SPEED), STYLE_RACE, 1, f(4.0), f(5.0), 0, 0]);
                }
                (Mode::Chase, _) => {
                    native(TASK_VEHICLE_FOLLOW, &[ped[0], ped[1], v[0], v[1], me[0], me[1], f(CHASE_SPEED), STYLE_RACE, 8]); // minDistance is an int (a float here read as ~1e9 m: "already there", the car never moved)
                }
                _ => {
                    native(TASK_VEHICLE_DRIVE_WANDER, &[ped[0], ped[1], v[0], v[1], f(CRUISE_SPEED), STYLE_RUSHED, 0]);
                }
            }
            native(SET_VEHICLE_FORWARD_SPEED, &[v[0], v[1], f(15.0)]);
            true
        });
        log!("racers: {name} car {car:#x} driver {ped:x?} tasked {}", tasked == Some(true));
        let mut r = RACERS.lock().unwrap();
        r.0 = Some(*g);
        r.1.push(Racer { ped, thread, car, born: Instant::now() });
        made += 1;
    }
    made
}

/// Every 2 s: deletes racers that are too far, too old or gone.
pub fn tick(g: &Game) {
    let Ok(mut r) = RACERS.try_lock() else { return };
    if r.1.is_empty() || r.2.is_some_and(|t| Instant::now() < t) {
        return;
    }
    r.2 = Some(Instant::now() + Duration::from_secs(2));
    let me = crate::game::player_ped(g).ok().and_then(crate::game::world_position);
    let (go, keep): (Vec<Racer>, Vec<Racer>) = std::mem::take(&mut r.1).into_iter().partition(|x| {
        let d = crate::spawn::is_live_vehicle(g, x.car).then(|| crate::game::world_position(x.car)).flatten().zip(me).map(|(q, p)| (q[0] - p[0]).hypot(q[1] - p[1]));
        me.is_some() && expired(x.born.elapsed(), d)
    });
    r.1 = keep;
    drop(r);
    if !go.is_empty() {
        let n = go.len();
        let g = *g;
        crate::background(move || remove(&g, go));
        log!("racers: {n} despawned (far, old or gone)");
    }
}

/// How long a driver's own script thread gets to take the delete job before any thread may.
const OWNER_WAIT: Duration = Duration::from_millis(1500);

/// Which way a driver is deleted: by its own thread, or (that thread has ended or sleeps, as the
/// game's short lived event scripts do) by any thread that first takes the driver over.
pub(crate) fn by_owner(thread: u64, silent: &[u64]) -> bool {
    thread != 0 && !silent.contains(&thread)
}

fn remove(g: &Game, list: Vec<Racer>) {
    // threads that did not take a job: the other drivers of the same thread do not wait for it
    let mut silent: Vec<u64> = Vec::new();
    for x in &list {
        let ped = x.ped;
        // a driver the game already removed (streamed out, killed and cleaned up) gets no native
        if !crate::people::handle_ok(ped) {
            continue;
        }
        let mut ran = None;
        if by_owner(x.thread, &silent) {
            ran = crate::scriptthread::call_in(x.thread, crate::people::has_ped_task, OWNER_WAIT, move || {
                if native(DOES_ENTITY_EXIST, &ped).is_none_or(|r| r[0] & 0xff == 0) {
                    return;
                }
                let mut e = ped;
                native(0x066C_9A3A_33F1_0EBF, &[e.as_mut_ptr() as u64]);
            })
            .map(|_| ());
            if ran.is_none() {
                log!("racers: script thread {} did not answer, its drivers go through another", x.thread);
                silent.push(x.thread);
            }
        }
        if ran.is_none() {
            ran = crate::people::delete(ped).starts_with("Some").then_some(());
        }
        // no script thread took the job in 5 s (paused, loading): the other drivers would each
        // wait as long; the cars still go below
        if ran.is_none() {
            log!("racers: the script thread is not running jobs, drivers left to the game");
            break;
        }
    }
    let cars: Vec<u64> = list.iter().map(|x| x.car).collect();
    crate::spawn::delete_vehicles(g, &cars);
}

/// Unload: the racers still out go with the mod (nothing would despawn them afterwards). Runs
/// after the background jobs are joined, while the script and game thread hooks are still in.
pub fn shutdown() {
    let (g, list) = {
        let mut r = RACERS.lock().unwrap_or_else(|p| p.into_inner());
        (r.0, std::mem::take(&mut r.1))
    };
    if let (Some(g), false) = (g, list.is_empty()) {
        log!("racers: unload, removing {}", list.len());
        remove(&g, list);
    }
}

/// `racers status`: each racer's distance from you and speed over one second (m/s).
pub fn status(g: &Game) -> String {
    let cars: Vec<u64> = RACERS.lock().unwrap().1.iter().map(|x| x.car).collect();
    if cars.is_empty() {
        return "no racers".into();
    }
    let me = crate::game::player_ped(g).ok().and_then(crate::game::world_position);
    let a: Vec<Option<[f32; 3]>> = cars.iter().map(|&c| crate::game::world_position(c)).collect();
    crate::nap(Duration::from_secs(1));
    let b: Vec<Option<[f32; 3]>> = cars.iter().map(|&c| crate::game::world_position(c)).collect();
    let mut out = Vec::new();
    for (i, c) in cars.iter().enumerate() {
        match (a[i], b[i]) {
            (Some(p), Some(q)) => {
                let v = (q[0] - p[0]).hypot(q[1] - p[1]);
                let d = me.map_or(-1.0, |m| (q[0] - m[0]).hypot(q[1] - m[1]));
                out.push(format!("{c:#x} at ({:.0}, {:.0}, {:.0}) {d:.0} m away, {v:.1} m/s", q[0], q[1], q[2]));
            }
            _ => out.push(format!("{c:#x} gone")),
        }
    }
    out.join("; ")
}

pub fn clear(g: &Game) -> String {
    let list = std::mem::take(&mut RACERS.lock().unwrap().1);
    let n = list.len();
    let g = *g;
    crate::background(move || remove(&g, list));
    tr("{n} street racers removed").replacen("{n}", &n.to_string(), 1)
}

pub fn label(t: usize) -> String {
    match t {
        SPAWN => tr("Spawn street racers").into(),
        MODE_ROW => format!("{}: {}", tr("Racer mode"), MODES[MODE.load(Ordering::Relaxed) % 3].name()),
        COUNT_ROW => format!("{}: {}", tr("Racer count"), COUNT.load(Ordering::Relaxed).clamp(1, MAX)),
        DIST_ROW => format!("{}: {} m", tr("Racer distance"), DISTS[DIST.load(Ordering::Relaxed) % DISTS.len()]),
        CLEAR => tr("Remove street racers").into(),
        _ => String::new(),
    }
}

pub fn help(t: usize) -> &'static str {
    match t {
        SPAWN => tr("Fast cars with aggressive drivers on the road ahead; gone after 5 min or 1.5 km (experimental)"),
        MODE_ROW => tr("Left / Right: cruise ahead (wander fast), race me (to the waypoint or 2 km ahead), chase me"),
        COUNT_ROW => tr("Left / Right: 1 to 4 cars"),
        DIST_ROW => tr("Left / Right: how far ahead they appear, 100 to 800 m"),
        CLEAR => tr("Deletes every street racer and its car now"),
        _ => "",
    }
}

pub fn slider(t: usize) -> Option<(Option<usize>, usize)> {
    match t {
        MODE_ROW => Some((Some(MODE.load(Ordering::Relaxed) % 3), 3)),
        COUNT_ROW => Some((Some(COUNT.load(Ordering::Relaxed).clamp(1, MAX) - 1), MAX)),
        DIST_ROW => Some((Some(DIST.load(Ordering::Relaxed) % DISTS.len()), DISTS.len())),
        _ => None,
    }
}

pub fn step(t: usize, up: bool) -> String {
    let d = |n: usize, v: usize| if up { (v + 1) % n } else { (v + n - 1) % n };
    match t {
        MODE_ROW => MODE.store(d(3, MODE.load(Ordering::Relaxed) % 3), Ordering::Relaxed),
        COUNT_ROW => COUNT.store(d(MAX, COUNT.load(Ordering::Relaxed).clamp(1, MAX) - 1) + 1, Ordering::Relaxed),
        DIST_ROW => DIST.store(d(DISTS.len(), DIST.load(Ordering::Relaxed) % DISTS.len()), Ordering::Relaxed),
        _ => return String::new(),
    }
    label(t)
}

pub fn activate(g: &Game, t: usize) -> String {
    match t {
        SPAWN => {
            let Ok((n, mode, dist)) = parse_args(&[]) else { return String::new() };
            start(g, n, mode, dist)
        }
        MODE_ROW | COUNT_ROW | DIST_ROW => step(t, true),
        CLEAR => clear(g),
        _ => String::new(),
    }
}

/// devcmd / chat: `racers <n> [cruise|race|chase] [dist]`, `racers clear`.
pub fn run_line(g: &Game, line: &str) -> String {
    let w: Vec<&str> = line.split_whitespace().skip(1).collect();
    match w.as_slice() {
        ["clear" | "off" | "remove"] => clear(g),
        ["status" | "list"] => status(g),
        args => match parse_args(args) {
            Ok((n, mode, dist)) => start(g, n, mode, dist),
            Err(e) => e,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_driver_of_a_silent_thread_goes_through_another() {
        assert!(by_owner(7, &[]));
        assert!(!by_owner(7, &[7]), "the thread did not answer for an earlier driver");
        assert!(by_owner(8, &[7]));
        assert!(!by_owner(0, &[]), "made on no thread in particular");
    }

    #[test]
    fn parses_racer_commands() {
        assert_eq!(parse_args(&["3", "race", "500"]), Ok((3, Mode::Race, 500)));
        assert_eq!(parse_args(&["1", "chase"]).map(|x| (x.0, x.1)), Ok((1, Mode::Chase)));
        assert_eq!(parse_args(&["4", "cruise", "800m"]), Ok((4, Mode::Cruise, 800)));
        assert!(parse_args(&["5"]).is_err());
        assert!(parse_args(&["0"]).is_err());
        assert!(parse_args(&["2", "race", "900"]).is_err());
        assert!(parse_args(&["2", "fly"]).is_err());
    }

    #[test]
    fn racers_expire() {
        assert!(!expired(Duration::from_secs(10), Some(300.0)));
        assert!(expired(Duration::from_secs(10), Some(1600.0)));
        assert!(expired(Duration::from_secs(301), Some(10.0)));
        assert!(expired(Duration::from_secs(1), None));
    }

    #[test]
    fn aims_ahead_and_staggers() {
        let a = aim([0.0, 0.0, 0.0], [0.0, 1.0], 300.0, 0);
        let b = aim([0.0, 0.0, 0.0], [0.0, 1.0], 300.0, 2);
        assert_eq!(a, [0.0, 300.0]);
        assert_eq!(b, [0.0, 300.0 + 2.0 * GAP]);
        let d = heading_dir(0.0);
        assert!(d[0].abs() < 1e-6 && (d[1] - 1.0).abs() < 1e-6);
        let d = heading_dir(90.0);
        assert!((d[0] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn forward_from_memory_is_sane() {
        assert_eq!(flat_forward(None), [0.0, 1.0]);
        assert_eq!(flat_forward(Some([f32::NAN, 1.0])), [0.0, 1.0]);
        assert_eq!(flat_forward(Some([f32::INFINITY, 0.0])), [0.0, 1.0]);
        assert_eq!(flat_forward(Some([0.0, 0.01])), [0.0, 1.0], "pointing straight up: no direction");
        let [x, y] = flat_forward(Some([0.0, -0.5]));
        assert!(x.abs() < 1e-6 && (y + 1.0).abs() < 1e-6, "a tilted ped still faces south");
        let [x, y] = flat_forward(Some([0.6, 0.8]));
        assert!((x - 0.6).abs() < 1e-6 && (y - 0.8).abs() < 1e-6);
    }

    #[test]
    fn rows_are_in_range() {
        assert!(IDS.iter().all(|&i| (BASE..END).contains(&i)));
        assert!(crate::combat::END <= BASE && END <= crate::worldx::EXT_BASE);
    }
}
