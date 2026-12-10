// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! More teleports (Teleport section, chat, devcmd):
//! - `tpv x y z [heading]`: go there in the car you are in, set on its wheels on the floor there
//!   (also indoors); passengers stay in their seats.
//! - `sky`: 300 m straight up on foot, with a parachute if the game has one to give, and opens it.
//! - `skyv`: the car (or plane, helicopter) you are in 300 m up, moving forward.
//! - `tpwpv`: to the map waypoint, only in a vehicle (the car and passengers come along).
//! - `tpnear <category>`: the nearest place of a category of locations.json (locations.rs).
//! Menu rows also open Altify M.A.P and the Altify Lua Executor and choose their keys: both are
//! plugins now (plugin.rs); without them installed the rows say which DLL to install.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const TASK_PARACHUTE: u64 = 0x6811_7E54_2D0E_3AC3;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
const SET_ENTITY_ANGULAR_VELOCITY: u64 = 0x6C02_4422_F1CA_C1EA;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
const HAS_COLLISION_LOADED_AROUND_ENTITY: u64 = 0xAD46_30A3_414E_9FF6;
const REQUEST_COLLISION_AT_COORD: u64 = 0x9D5F_CC36_F5C8_DF0E;
const GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD: u64 = 0x9CE6_1954_D5D6_3565;
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
/// How far above the floor `tpv` puts the car before the game sets it on its wheels.
const TPV_LIFT: f32 = 1.0;
/// With no floor found the car goes this far above the asked point.
const TPV_NO_FLOOR_LIFT: f32 = 0.5;
/// The floor probe starts this far above the asked point (under a ceiling, so indoors it finds
/// the room's floor and not the roof), and a floor further below the point than TPV_BELOW is
/// not the place that was asked for (the street under a flat, the terrain under an interior).
const TPV_PROBE_UP: f32 = 1.5;
const TPV_BELOW: f32 = 3.0;
/// How long `tpv` holds the car still while the place's collision loads, and how often it looks.
const TPV_SETTLE: Duration = Duration::from_secs(3);
const TPV_LOOK: Duration = Duration::from_millis(150);
/// After the car is let go it is watched this long: a room too small for it pushes it over.
const TPV_WATCH: Duration = Duration::from_millis(2500);
/// Pitch or roll past which a car that was just set on its wheels counts as pushed over: 25
/// degrees, in radians as the game's rotation commands give and take them (read live: a car
/// seen standing on its nose read pitch -0.79, and headings only ever read 0 to 6.28).
const TPV_TIPPED: f32 = 0.436;
/// Counts vehicle teleports, so a hold from an earlier one ends when the next begins.
static TPV_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The vehicle held upright in a tight place (0 = none).
static TPV_HELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// A map point with no known height (waypoint, mission objective) is probed from this high: the
/// first thing under it is the ground there (or the roof, as the on foot teleport takes it).
const MAP_PROBE_FROM: f32 = 1000.0;
/// How far `sky` and `skyv` lift you.
pub const SKY_UP: f32 = 300.0;

pub const BASE: usize = 4391;
pub const SKY: usize = BASE;
pub const SKY_CAR: usize = BASE + 1;
pub const WAYPOINT_CAR: usize = BASE + 2;
pub const NEAREST: usize = BASE + 3;
pub const MAP: usize = BASE + 4;
pub const MAP_KEY: usize = BASE + 5;
pub const LUA: usize = BASE + 6;
pub const LUA_KEY: usize = BASE + 7;
pub const END: usize = BASE + 8;
pub const IDS: [usize; 8] = [SKY, SKY_CAR, WAYPOINT_CAR, NEAREST, MAP, MAP_KEY, LUA, LUA_KEY];

/// Teleport > Nearest of: the category picked with Left / Right (index into altmap::categories()).
static NEAR_CAT: AtomicUsize = AtomicUsize::new(0);

fn cats() -> Vec<String> {
    crate::locations::categories()
}

pub const MAP_DLL: &str = "altify_map.dll";
pub const LUA_DLL: &str = "altify_lua.dll";

fn install_hint(dll: &str) -> String {
    format!("{}: {dll} -> mods\\worldsmith\\plugins", tr("Install the plugin"))
}

/// A plugin's chat verb, or which DLL to install when no plugin answers it.
pub fn via_plugin(line: &str, dll: &str) -> String {
    crate::plugin::verb(false, line).unwrap_or_else(|| install_hint(dll))
}

/// The two key rows: (verb the plugin answers its label to, its DLL).
const KEY_ROWS: [(&str, &str); 2] = [("mapkey", MAP_DLL), ("luakey", LUA_DLL)];
/// Their labels as the plugins last gave them. A label used to be asked from the plugin each
/// time the row was drawn or indexed: plugin code ran on the overlay window's thread 20 times a
/// second with the menu's lock held, next to the worker running the same plugin's verbs, and a
/// plugin that answered by asking worldsmith for anything behind that lock would have hung both.
/// Now only the worker asks (`tick`, and right after a key change) and the rows show the copy.
static KEY_LABELS: std::sync::Mutex<[Option<String>; 2]> = std::sync::Mutex::new([None, None]);

fn key_label(k: usize) -> String {
    KEY_LABELS.lock().unwrap_or_else(|p| p.into_inner())[k].clone().unwrap_or_else(|| install_hint(KEY_ROWS[k].1))
}

/// The F keys the map and Lua plugins hold now, read from their key rows' labels.
pub(crate) fn plugin_keys() -> Vec<u16> {
    let labels = KEY_LABELS.lock().unwrap_or_else(|p| p.into_inner()).clone();
    labels.iter().flatten().flat_map(|l| f_keys_in(l)).collect()
}

/// `F1`..`F24` words in a label, as virtual keys.
fn f_keys_in(label: &str) -> Vec<u16> {
    label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|w| w.strip_prefix('F')?.parse::<u16>().ok().filter(|n| (1..=24).contains(n)))
        .map(|n| 0x6f + n)
        .collect()
}

fn set_key_label(k: usize, label: String) {
    KEY_LABELS.lock().unwrap_or_else(|p| p.into_inner())[k] = Some(label);
}

/// Worker thread, no lock held: asks the plugins for the key rows' labels.
fn refresh_key_labels() {
    for (k, (verb, dll)) in KEY_ROWS.iter().enumerate() {
        let label = via_plugin(verb, dll);
        set_key_label(k, label);
    }
}

/// Worker tick: the key rows' labels, once a second while the menu is open (and once at the start).
pub fn tick() {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let next = NEXT.load(Ordering::Relaxed);
    if now < next || (next != 0 && !crate::menu::is_open()) {
        return;
    }
    NEXT.store(now + 1000, Ordering::Relaxed);
    refresh_key_labels();
}

fn near_cat() -> Option<String> {
    let c = cats();
    (!c.is_empty()).then(|| c[NEAR_CAT.load(Ordering::Relaxed) % c.len()].clone())
}

pub fn label(i: usize) -> String {
    match i {
        SKY => tr("Sky: 300 m up with a parachute").into(),
        SKY_CAR => tr("Sky in vehicle: 300 m up").into(),
        WAYPOINT_CAR => tr("Waypoint in vehicle").into(),
        NEAREST => format!("{}: {}", tr("Nearest of"), near_cat().unwrap_or_else(|| "-".into())),
        MAP => "Altify M.A.P".into(),
        MAP_KEY => key_label(0),
        LUA => tr("Lua console").into(),
        LUA_KEY => key_label(1),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        SKY => tr("Lifts you 300 m straight up, gives a parachute if the game has one and opens it (chat /sky)"),
        SKY_CAR => tr("Lifts the vehicle you are in 300 m up, moving forward: for planes and skydives (chat /skyv)"),
        WAYPOINT_CAR => tr("Goes to the map waypoint with your vehicle and its passengers (chat /tpv)"),
        NEAREST => tr("Left: next category of the map data; Enter / Right: go to the nearest one (chat /tpnear <category>)"),
        MAP => tr("Opens the map overlay: layers, search, pins, teleports (chat /map)"),
        MAP_KEY => tr("Enter / Right: the next free F key for the map; Left: off"),
        LUA => tr("Opens the Lua console: scripts, a code editor and the output (chat /luaconsole)"),
        LUA_KEY => tr("Enter / Right: the next free F key for the Lua console (not the menu or map keys); Left: off"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        NEAREST => {
            let n = cats().len().max(1);
            Some((Some(NEAR_CAT.load(Ordering::Relaxed) % n), n))
        }
        MAP_KEY | LUA_KEY => Some((None, 1)),
        _ => None,
    }
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match (i, fwd) {
        (SKY, _) => sky(g, false),
        (SKY_CAR, _) => sky(g, true),
        (WAYPOINT_CAR, _) => waypoint_car(g),
        (NEAREST, true) => match near_cat() {
            Some(c) => nearest(g, &c),
            None => tr("no map data: locations.json beside the log").into(),
        },
        (NEAREST, false) => {
            let n = cats().len().max(1);
            NEAR_CAT.store((NEAR_CAT.load(Ordering::Relaxed) + n - 1) % n, Ordering::Relaxed);
            label(i)
        }
        (MAP, _) => via_plugin("map", MAP_DLL),
        (MAP_KEY | LUA_KEY, fwd) => {
            let (verb, dll) = KEY_ROWS[usize::from(i == LUA_KEY)];
            let r = via_plugin(&format!("{verb} {}", if fwd { "next" } else { "off" }), dll);
            refresh_key_labels();
            r
        }
        (LUA, _) => via_plugin("luaconsole", LUA_DLL),
        _ => String::new(),
    }
}

/// The floor a probe found, if it can be the floor of the place asked for: at most TPV_PROBE_UP
/// above the point (where the probe started) and TPV_BELOW under it.
pub(crate) fn floor_for(asked_z: f32, hit: Option<f32>) -> Option<f32> {
    hit.filter(|z| z.is_finite() && (asked_z - TPV_BELOW..=asked_z + TPV_PROBE_UP).contains(z))
}

/// Whether the place is ready for the car: a floor was found and the game says the collision
/// around the car is loaded, or the same floor was found twice running.
pub(crate) fn settled(before: Option<f32>, now: Option<f32>, loaded: bool) -> bool {
    now.is_some_and(|z| loaded || before.is_some_and(|b| (b - z).abs() < 0.05))
}

/// Which floor `move_vehicle_to` looks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Floor {
    /// The floor of the place asked for: the point's height is known (typed, saved, a landmark).
    Near,
    /// The ground under a map point: its height is only a guess (waypoint, mission objective).
    Under,
}

/// The height the floor probe starts from.
pub(crate) fn probe_from(how: Floor, asked_z: f32) -> f32 {
    match how {
        Floor::Near => asked_z + TPV_PROBE_UP,
        Floor::Under => MAP_PROBE_FROM,
    }
}

/// The floor a probe found, if it is one this kind of move takes.
pub(crate) fn floor_of(how: Floor, asked_z: f32, hit: Option<f32>) -> Option<f32> {
    match how {
        Floor::Near => floor_for(asked_z, hit),
        Floor::Under => hit.filter(|z| z.is_finite()),
    }
}

/// Whether the car can be set down. A known place: as `settled`. A map point: only once the
/// game says the collision is loaded, since far away the first hit can be the coarse terrain and
/// two looks 150 ms apart see the same coarse terrain (the wait ends at TPV_SETTLE either way).
pub(crate) fn ready(how: Floor, before: Option<f32>, now: Option<f32>, loaded: bool) -> bool {
    match how {
        Floor::Near => settled(before, now, loaded),
        Floor::Under => loaded && now.is_some(),
    }
}

/// SET_ENTITY_ROTATION's cells after the entity for a car on its wheels facing `heading`
/// (radians, as the game reads and writes rotations): no pitch, no roll, rotation order 2.
pub(crate) fn upright(heading: f32) -> [u64; 4] {
    let r = crate::scriptthread::v3([0.0, 0.0, heading]);
    [r[0], r[1], 2, 1]
}

/// How high a car's origin rides over the floor, from where it stood before the teleport (its
/// height and the ground under it); a car that was in the air or under a roof gets a usual value.
pub(crate) fn ride_height(car_z: Option<f32>, ground_z: Option<f32>) -> f32 {
    car_z.zip(ground_z).map(|(c, g)| c - g).filter(|h| (0.15..=1.5).contains(h)).unwrap_or(0.6)
}

/// Whether a rotation (pitch, roll, yaw in radians) is a car pushed off its wheels.
pub(crate) fn tipped(rot: [f32; 3]) -> bool {
    !rot[0].is_finite() || !rot[1].is_finite() || rot[0].abs() > TPV_TIPPED || rot[1].abs() > TPV_TIPPED
}

/// `x y z` or `x y z heading` (commas or spaces): the point and the heading in 0..360.
pub(crate) fn parse_tpv(text: &str) -> Option<([f32; 3], Option<f32>)> {
    let parts: Vec<&str> = text.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    let (xyz, heading) = match parts.len() {
        3 => (&parts[..], None),
        4 => (&parts[..3], Some(parts[3].parse::<f32>().ok().filter(|h| h.is_finite())?.rem_euclid(360.0))),
        _ => return None,
    };
    Some((crate::teleports::parse_coords(&xyz.join(" "))?, heading))
}

/// Script thread: no speed and no spin.
fn stop(h: [u64; 2]) {
    use crate::scriptthread::native;
    native(SET_ENTITY_VELOCITY, &[h[0], h[1], 0, 0]);
    native(SET_ENTITY_ANGULAR_VELOCITY, &[h[0], h[1], 0, 0]);
}

/// Script thread: the car at `at`, on its wheels, facing `heading` (radians).
fn put(h: [u64; 2], at: [f32; 3], heading: f32) {
    use crate::scriptthread::native;
    let p = crate::scriptthread::v3(at);
    native(crate::scriptthread::SET_ENTITY_COORDS, &[h[0], h[1], p[0], p[1], 0, 1, 1, 0, u64::from((-1.0f32).to_bits())]);
    let r = upright(heading);
    native(SET_ENTITY_ROTATION, &[h[0], h[1], r[0], r[1], r[2], r[3]]);
    native(SET_ENTITY_HEADING, &[h[0], h[1], u64::from(heading.to_bits())]);
}

/// Moves a vehicle to a point and leaves it standing on its wheels there, also indoors.
///
/// The car used to be dropped at the point and set on its wheels in a second script job a frame
/// later: it arrived with its speed and spin, before the place's collision had loaded, and the
/// ground probe fell back to the terrain height (the roof, or the ground under an interior).
/// Now, in one script job, it is stopped, frozen and moved, upright with its heading; then it
/// is held while the collision loads and a probe from just above the point finds the floor;
/// then, again in one job, it is put on that floor, unfrozen, set on its wheels and stopped.
/// False when the vehicle is gone or the script thread did not take the first job.
pub(crate) fn move_vehicle(g: &Game, veh: u64, p: [f32; 3], heading: Option<f32>) -> bool {
    move_vehicle_to(g, veh, p, heading, Floor::Near)
}

/// As `move_vehicle`, to a map point whose height `guess_z` is only a guess (the waypoint, the
/// mission objective): the car is held at the guess while the place loads, then set down on the
/// ground found under the point. The menu's waypoint teleport used to drop the car there, hold it
/// for a fixed 2 s and set it down in three separate script jobs: it arrived with its speed and
/// spin, and a job the script thread did not take left it frozen in the air.
pub(crate) fn move_vehicle_over(g: &Game, veh: u64, x: f32, y: f32, guess_z: f32) -> bool {
    move_vehicle_to(g, veh, [x, y, guess_z], None, Floor::Under)
}

fn move_vehicle_to(g: &Game, veh: u64, p: [f32; 3], heading: Option<f32>, how: Floor) -> bool {
    use crate::scriptthread::{handle_of, native};
    let base = g.base;
    let yes = |id: u64, a: &[u64]| native(id, a).is_some_and(|r| r[0] & 0xff != 0);
    let spot = crate::scriptthread::v3(p);
    // a hold from an earlier teleport ends here without touching the car: this one takes over
    let turn = TPV_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    TPV_HELD.store(0, Ordering::SeqCst);
    // dropped if the script thread does not start it in time: a late run would freeze the car
    // with nobody left to let it go
    let start = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        let h = handle_of(base, veh);
        if h[0] == 0 {
            return None;
        }
        // a typed heading is in degrees; the game's own is in radians, like what it is given back
        let was = crate::game::world_position(veh);
        let under = was.and_then(|w| {
            let from = crate::scriptthread::v3([w[0], w[1], w[2] + 0.5]);
            let (mut z, mut n) = (0u64, [0u64; 4]);
            yes(GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD, &[from[0], from[1], &raw mut z as u64, n.as_mut_ptr() as u64]).then(|| f32::from_bits(z as u32))
        });
        let ride = ride_height(was.map(|w| w[2]), under);
        let head = heading.map(f32::to_radians).or_else(|| native(GET_ENTITY_HEADING, &h).map(|r| f32::from_bits(r[0] as u32)).filter(|x| x.is_finite())).unwrap_or(0.0);
        stop(h);
        native(FREEZE_ENTITY_POSITION, &[h[0], h[1], 1]);
        native(REQUEST_COLLISION_AT_COORD, &spot);
        put(h, [p[0], p[1], p[2] + TPV_NO_FLOOR_LIFT], head);
        Some((head, ride))
    })
    .flatten();
    let Some((head, ride)) = start else { return false };
    let end = std::time::Instant::now() + TPV_SETTLE;
    let (mut floor, mut gone) = (None, false);
    loop {
        let look = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
            let h = handle_of(base, veh);
            if h[0] == 0 {
                return None;
            }
            native(REQUEST_COLLISION_AT_COORD, &spot);
            let from = crate::scriptthread::v3([p[0], p[1], probe_from(how, p[2])]);
            let (mut z, mut n) = (0u64, [0u64; 4]);
            let hit = yes(GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD, &[from[0], from[1], &raw mut z as u64, n.as_mut_ptr() as u64]).then(|| f32::from_bits(z as u32));
            Some((yes(HAS_COLLISION_LOADED_AROUND_ENTITY, &h), hit))
        });
        match look {
            Some(None) => {
                gone = true;
                break;
            }
            Some(Some((loaded, hit))) => {
                let now = floor_of(how, p[2], hit);
                let done = ready(how, floor, now, loaded);
                floor = now.or(floor);
                if done {
                    break;
                }
            }
            None => {}
        }
        if std::time::Instant::now() >= end || !crate::nap(TPV_LOOK) {
            break;
        }
    }
    if gone {
        return false;
    }
    let z = floor.map_or(p[2] + TPV_NO_FLOOR_LIFT, |f| f + TPV_LIFT);
    // not dropped on a slow script thread: this is the job that lets the car go again
    let done = crate::scriptthread::call(move || {
        let h = handle_of(base, veh);
        if h[0] == 0 {
            return false;
        }
        put(h, [p[0], p[1], z], head);
        native(FREEZE_ENTITY_POSITION, &[h[0], h[1], 0]);
        native(crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[h[0], h[1], 0, 0, 0]);
        stop(h);
        true
    });
    log!("tpx: vehicle {veh:#x} to {:.1}, {:.1}, {z:.1} heading {:.0} (floor {floor:?}, {how:?}, asked z {:.1}, set down {done:?})", p[0], p[1], head.to_degrees(), p[2]);
    if done == Some(true) {
        hold_if_tipped(g, veh, [p[0], p[1], floor.map_or(z, |f| f + ride)], head, turn);
    }
    done != Some(false)
}

/// A room smaller than the car pushes it out of the walls and onto its nose or side within a
/// moment of being let go. The car is watched for TPV_WATCH; if it tips it is put back on its
/// wheels and held still (frozen) for as long as the player sits in it, or until the next
/// vehicle teleport. Driving out of such a place is not possible anyway.
fn hold_if_tipped(g: &Game, veh: u64, at: [f32; 3], head: f32, turn: u64) {
    use crate::scriptthread::{handle_of, native};
    let base = g.base;
    let end = std::time::Instant::now() + TPV_WATCH;
    let (mut over, mut last) = (false, None);
    while !over && std::time::Instant::now() < end && crate::nap(TPV_LOOK) {
        let rot = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
            let h = handle_of(base, veh);
            (h[0] != 0).then(|| native(GET_ENTITY_ROTATION, &[h[0], h[1], 2]).map(|r| crate::scriptthread::to_v3(&r))).flatten()
        })
        .flatten();
        over = rot.is_some_and(tipped);
        last = rot.or(last);
    }
    log!("tpx: vehicle {veh:#x} after the set down: pitch, roll, heading (degrees) {:?}", last.map(|r: [f32; 3]| r.map(|v| v.to_degrees().round())));
    if !over || TPV_GEN.load(Ordering::SeqCst) != turn {
        return;
    }
    let held = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        let h = handle_of(base, veh);
        if h[0] == 0 {
            return false;
        }
        // at its ride height over the floor, not by the game's own "on the ground" command: that
        // one looks for room and put a car in a booth on the roof
        stop(h);
        native(FREEZE_ENTITY_POSITION, &[h[0], h[1], 1]);
        put(h, at, head);
        true
    });
    if held != Some(true) {
        return;
    }
    TPV_HELD.store(veh, Ordering::SeqCst);
    log!("tpx: vehicle {veh:#x} was pushed over (no room for it here): set upright again and held still while you sit in it");
    let g = *g;
    crate::background(move || {
        // ends when the player gets out, the next vehicle teleport takes over, or at unload
        #[allow(clippy::missing_spin_loop)] // nap() sleeps 400 ms a turn
        while crate::nap(Duration::from_millis(400)) && TPV_GEN.load(Ordering::SeqCst) == turn && crate::vehx::my_vehicle(&g) == Some(veh) {}
        if TPV_GEN.load(Ordering::SeqCst) != turn {
            return;
        }
        TPV_HELD.store(0, Ordering::SeqCst);
        let free = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
            let h = handle_of(base, veh);
            if h[0] != 0 {
                native(FREEZE_ENTITY_POSITION, &[h[0], h[1], 0]);
                stop(h);
            }
        });
        log!("tpx: vehicle {veh:#x} let go ({})", if free.is_some() { "you got out" } else { "script thread busy" });
    });
}

/// To a point in the vehicle you are in, keeping its heading (passengers stay seated).
pub fn tpv(g: &Game, p: [f32; 3], what: &str) -> String {
    tpv_facing(g, p, None, what)
}

/// `tpv x y z [heading]`: as `tpv`, facing `heading` degrees when one is given.
pub fn tpv_facing(g: &Game, p: [f32; 3], heading: Option<f32>, what: &str) -> String {
    let Some(veh) = crate::vehx::my_vehicle(g) else { return tr("not in a vehicle").into() };
    if !move_vehicle(g, veh, p, heading) {
        return tr("teleport failed").into();
    }
    if TPV_HELD.load(Ordering::SeqCst) == veh {
        return format!("{} {what} ({})", tr("at"), tr("no room for the car here: it is held still until you get out"));
    }
    format!("{} {what}", tr("at"))
}

/// `sky` / `skyv`: 300 m up from where you are.
pub fn sky(g: &Game, car: bool) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    let veh = crate::vehx::my_vehicle(g);
    if car && veh.is_none() {
        return tr("not in a vehicle").into();
    }
    let e = if car { veh.unwrap_or(ped) } else { ped };
    let Some(p) = crate::game::world_position(e) else { return "no player".into() };
    let to = [p[0], p[1], p[2] + SKY_UP];
    if !crate::spawn::teleport(g, e, to) {
        return tr("teleport failed").into();
    }
    if car {
        crate::scriptthread::entity_cmd(g.base, e, SET_VEHICLE_FORWARD_SPEED, &[u64::from(45.0f32.to_bits()), 0]);
        log!("tpx: skyv to {:.0}, {:.0}, {:.0}", to[0], to[1], to[2]);
        return tr("300 m up in your vehicle").into();
    }
    let chute = give_parachute(g);
    crate::scriptthread::call(|| {
        if let Some(p) = crate::scriptthread::native(crate::scriptthread::PLAYER_PED_ID, &[]) {
            crate::scriptthread::native(TASK_PARACHUTE, &[p[0], p[1], 1, 0]);
        }
    });
    log!("tpx: sky to {:.0}, {:.0}, {:.0} (parachute given {chute})", to[0], to[1], to[2]);
    if chute { tr("300 m up, parachute given").into() } else { tr("300 m up").into() }
}

/// The parachute gadget, if the game knows it (best effort: false if not given).
fn give_parachute(g: &Game) -> bool {
    let w = crate::garage::joaat("gadget_parachute");
    crate::people::give_one(g, w, 0, 2 << 32).is_some_and(|r| r != 0)
}

/// To the map waypoint in the vehicle you are in.
pub fn waypoint_car(g: &Game) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    if crate::vehx::my_vehicle(g).is_none() {
        return tr("not in a vehicle").into();
    }
    crate::menu::teleport_waypoint(g, ped)
}

/// The nearest location of a category (name match: exact, then prefix).
pub fn nearest(g: &Game, cat: &str) -> String {
    let Some(me) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return "no player".into() };
    let Some(cat) = crate::locations::match_category(cat) else {
        return format!("{}: {}", tr("categories"), cats().join(", "));
    };
    match crate::locations::nearest(&cat, [me[0], me[1]]) {
        Some((name, p)) => crate::teleports::to_point(g, p, &name),
        None => format!("{} {cat}", tr("nothing in")),
    }
}

/// devcmd and chat words: tpv x y z [heading] | sky | skyv | tpwpv | tpnear <category> | map.
pub fn run_line(g: &Game, w: &[&str]) -> String {
    match w {
        ["tpv"] | ["tpwpv"] => waypoint_car(g),
        ["tpv", rest @ ..] => match parse_tpv(&rest.join(" ")) {
            Some((p, heading)) => tpv_facing(g, p, heading, &format!("{:.1}, {:.1}, {:.1}", p[0], p[1], p[2])),
            None => tr("type three numbers: tpv x y z").into(),
        },
        // dev: puts the map waypoint at a point (for testing the waypoint teleports without the map)
        ["waypoint", x, y] => match (x.parse::<f32>(), y.parse::<f32>()) {
            (Ok(x), Ok(y)) if x.is_finite() && y.is_finite() => {
                // the command takes x and y as two cells (seen live: a packed vector gave y = 0)
                crate::scriptthread::call(move || crate::scriptthread::native(0x43D5_F41A_ED04_7FF0, &[u64::from(x.to_bits()), u64::from(y.to_bits()), 0, 0]));
                format!("waypoint now {:?}", crate::spawn::waypoint(g))
            }
            _ => "waypoint x y".into(),
        },
        ["sky", ..] => sky(g, false),
        ["skyv", ..] => sky(g, true),
        ["tpnear"] => format!("{}: {}", tr("categories"), cats().join(", ")),
        ["tpnear", c, ..] => nearest(g, c),
        ["map", ..] => via_plugin("map", MAP_DLL),
        _ => "unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rows_have_labels_and_help() {
        for i in super::IDS {
            assert!(!super::label(i).is_empty() && !super::help(i).is_empty(), "{i}");
        }
        assert_eq!(super::END - super::BASE, super::IDS.len());
    }

    #[test]
    fn key_rows_show_the_copy_the_worker_took() {
        // no plugin is asked when a row is drawn: before the worker's first look the row says
        // which DLL to install, afterwards what the plugin answered then
        assert!(super::label(super::LUA_KEY).contains(super::LUA_DLL));
        super::set_key_label(1, "Lua console key: F4".into());
        assert_eq!(super::label(super::LUA_KEY), "Lua console key: F4");
        assert!(super::label(super::MAP_KEY).contains(super::MAP_DLL) || !super::label(super::MAP_KEY).is_empty());
        assert_eq!(super::KEY_ROWS.map(|r| r.0), ["mapkey", "luakey"]);
        assert_eq!(super::f_keys_in("Map key: F10"), [0x79]);
        assert_eq!(super::f_keys_in("Lua console key: F4 (F12 free)"), [0x73, 0x7b]);
        assert!(super::f_keys_in("Install the plugin: altify_map.dll -> mods").is_empty());
        assert!(super::f_keys_in("F0 F25 Fx").is_empty());
    }

    #[test]
    fn tpv_takes_the_floor_of_the_place_asked_for() {
        use super::floor_for;
        // a garage floor a little under the point, or the point itself
        assert_eq!(floor_for(6.7, Some(5.9)), Some(5.9));
        assert_eq!(floor_for(6.7, Some(6.7)), Some(6.7));
        // the terrain far below an upstairs room, the roof above, no hit, junk
        assert_eq!(floor_for(65.8, Some(40.0)), None);
        assert_eq!(floor_for(6.7, Some(12.0)), None);
        assert_eq!(floor_for(6.7, None), None);
        assert_eq!(floor_for(6.7, Some(f32::NAN)), None);
    }

    #[test]
    fn tpv_waits_for_the_collision() {
        use super::settled;
        assert!(!settled(None, None, true), "no floor yet");
        assert!(settled(None, Some(5.9), true), "floor and collision loaded");
        assert!(!settled(None, Some(5.9), false), "first sight of a floor, not loaded");
        assert!(settled(Some(5.9), Some(5.91), false), "the same floor twice");
        assert!(!settled(Some(2.0), Some(5.9), false), "the floor moved: something loaded in");
    }

    #[test]
    fn a_map_point_takes_the_ground_under_it_once_loaded() {
        use super::{Floor, floor_of, probe_from, ready};
        // the waypoint's height is a guess (100 when nothing was found): the real ground far
        // below or above it is still the floor, which the known place rule would refuse
        assert_eq!(floor_of(Floor::Under, 100.0, Some(12.3)), Some(12.3));
        assert_eq!(floor_of(Floor::Under, 100.0, Some(410.0)), Some(410.0));
        assert_eq!(floor_of(Floor::Near, 100.0, Some(12.3)), None);
        assert_eq!(floor_of(Floor::Under, 100.0, Some(f32::NAN)), None);
        assert_eq!(floor_of(Floor::Under, 100.0, None), None);
        // probed from far above, not from just over the guess
        assert_eq!(probe_from(Floor::Under, 100.0), super::MAP_PROBE_FROM);
        assert_eq!(probe_from(Floor::Near, 6.7), 6.7 + super::TPV_PROBE_UP);
        // the same coarse terrain twice is not enough far away: the collision must be loaded
        assert!(!ready(Floor::Under, Some(40.0), Some(40.0), false));
        assert!(ready(Floor::Under, None, Some(12.3), true));
        assert!(!ready(Floor::Under, Some(12.3), None, true), "loaded but nothing under the point yet");
        assert!(ready(Floor::Near, Some(5.9), Some(5.91), false), "a known place keeps its rule");
    }

    #[test]
    fn tpv_reads_a_point_and_a_heading() {
        use super::parse_tpv;
        assert_eq!(parse_tpv("100 -200.5 30"), Some(([100.0, -200.5, 30.0], None)));
        assert_eq!(parse_tpv("100, -200.5, 30, 90"), Some(([100.0, -200.5, 30.0], Some(90.0))));
        assert_eq!(parse_tpv("1 2 3 -90"), Some(([1.0, 2.0, 3.0], Some(270.0))));
        assert_eq!(parse_tpv("1 2 3 nan"), None);
        assert_eq!(parse_tpv("1 2"), None);
        assert_eq!(parse_tpv("1 2 3 4 5"), None);
        assert_eq!(parse_tpv("30000 0 0"), None);
    }

    #[test]
    fn tpv_keeps_the_ride_height() {
        use super::ride_height;
        assert!((ride_height(Some(7.2), Some(6.69)) - 0.51).abs() < 1e-4);
        assert_eq!(ride_height(Some(300.0), Some(6.0)), 0.6, "in the air");
        assert_eq!(ride_height(Some(6.0), Some(9.0)), 0.6, "the probe found a roof");
        assert_eq!(ride_height(None, Some(6.0)), 0.6);
        assert_eq!(ride_height(Some(6.0), None), 0.6);
    }

    #[test]
    fn tpv_knows_a_car_pushed_over() {
        use super::tipped;
        let d = |p: f32, r: f32, y: f32| [p.to_radians(), r.to_radians(), y.to_radians()];
        assert!(!tipped(d(0.0, 0.0, 135.0)));
        assert!(!tipped(d(-8.0, 12.0, 300.0)), "a ramp or a kerb");
        assert!(tipped([-0.79, 0.34, 5.06]), "on its nose, as read in the game");
        assert!(tipped(d(0.0, 91.0, 5.0)), "on its side");
        assert!(tipped(d(0.0, -179.0, 5.0)), "on its roof");
        assert!(tipped([f32::NAN, 0.0, 0.0]));
    }

    #[test]
    fn tpv_sets_the_car_upright() {
        let r = super::upright(2.356);
        assert_eq!(crate::scriptthread::to_v3(&r[..2]), [0.0, 0.0, 2.356], "no pitch, no roll, the heading");
        assert_eq!(&r[2..], &[2, 1]);
    }
}
