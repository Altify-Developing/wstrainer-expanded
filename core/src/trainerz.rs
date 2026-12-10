// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 3 (ids 4400..4440, its own block; menu.rs dispatch): the open gaps of
//! TRAINER-GAPS.md that build on commands worldsmith already calls elsewhere: seat switch, each
//! door on its own, cruise control, wanted level hold,
//! ammo refill for the weapon in hand, back into your last vehicle, speedometer units,
//! a key binder for chat commands, vehicle spawn options.
//! Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` so chat commands can call it.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native, to_v3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

// natives (natives-gta6-merged.json; entity = 2 cells), all already used in people.rs / vehx.rs
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const GET_SEAT_PED_IS_USING: u64 = 0xDDD5_FF1A_B189_34A8;
const GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS: u64 = 0xEA19_D1F9_563A_A0E3;
const IS_VEHICLE_SEAT_FREE: u64 = 0x355B_131B_1FAD_3E4E;
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;
// car.rs
const SET_VEHICLE_DOOR_OPEN: u64 = 0x5B98_DBED_AAF3_1C6D;
const SET_VEHICLE_DOORS_SHUT: u64 = 0xA4EE_0DA5_5B00_329B;
const GET_VEHICLE_DOOR_ANGLE_RATIO: u64 = 0x098A_5D55_219F_EBD4;
// vehx.rs / playerx.rs
const GET_PED_IN_VEHICLE_SEAT: u64 = 0x8F49_AC99_44BF_22DD;
const GET_ENTITY_VELOCITY: u64 = 0x2730_6B56_B7FA_2D4E;
const GET_ENTITY_FORWARD_VECTOR: u64 = 0xA44F_6468_DBED_263F;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const GET_CONTROL_NORMAL: u64 = 0xACD8_4A9C_13C3_6472;
const IS_ENTITY_IN_AIR: u64 = 0xB68D_FF49_7791_C813;
// scene.rs / people.rs
const GET_LAST_VEHICLE_PED_WAS_USING: u64 = 0x1BAF_6545_A8D3_4CFD;
const IS_VEHICLE_DRIVEABLE: u64 = crate::scriptthread::IS_VEHICLE_DRIVEABLE;
// people.rs / trainerx.rs
const GET_SELECTED_PED_WEAPON: u64 = 0xA8FE_D254_7BDA_3A0F;
const GET_PED_AMMO_TYPE_FROM_WEAPON: u64 = 0xCD94_608B_8015_2C74;
const GET_MAX_AMMO: u64 = 0x85DF_36CC_23E9_EDD3;
const SET_PED_AMMO_BY_TYPE: u64 = 0xEE18_9281_A02E_1E0F;
/// The reason hash people.rs passes with SET_PED_AMMO_BY_TYPE.
const AMMO_REASON: u64 = 0x4EB1_D11A;
/// Control ids are joaat of the input names, as vehx.rs.
const INPUT_VEH_ACCELERATE: u64 = crate::actions::joaat("INPUT_VEH_ACCELERATE") as u64;
const INPUT_VEH_BRAKE: u64 = crate::actions::joaat("INPUT_VEH_BRAKE") as u64;
/// Seat -1 (the driver's) as the natives take it.
const DRIVER: i32 = -1;
/// No vehicle has more seats than this; a bad read is clamped to it.
const MAX_PASSENGERS: i32 = 15;

pub const BASE: usize = 4400;
pub const SEAT: usize = BASE;
/// Door picker (slider) and the row that opens or shuts the picked door.
pub const DOOR: usize = BASE + 1;
pub const DOOR_GO: usize = BASE + 2;
/// Cruise control on / off (holds the speed you drive at when it goes on).
pub const CRUISE: usize = BASE + 3;
/// Hold the wanted level at: off, 1..=5 stars (slider; saved).
pub const WANTED_HOLD: usize = BASE + 4;
/// Refill the ammo of the weapon in hand.
pub const AMMO: usize = BASE + 5;
/// Back into the vehicle you used last.
pub const LAST_CAR: usize = BASE + 6;
/// Speedometer units: km/h and mph, km/h only, mph only (slider; saved).
pub const SPEED_UNITS: usize = BASE + 7;
/// Key bindings: lists them (they are made with /bind).
pub const BINDS_ROW: usize = BASE + 8;
/// Vehicle spawn options (switches; saved): sit in the new car, give it every upgrade, remove the
/// car spawned before.
pub const SPAWN_INSIDE: usize = BASE + 9;
pub const SPAWN_UPGRADED: usize = BASE + 10;
pub const SPAWN_REPLACE: usize = BASE + 11;
pub const END: usize = BASE + 12;
pub const IDS: [usize; 12] = [SEAT, DOOR, DOOR_GO, CRUISE, WANTED_HOLD, AMMO, LAST_CAR, SPEED_UNITS, BINDS_ROW, SPAWN_INSIDE, SPAWN_UPGRADED, SPAWN_REPLACE];

/// Door indices as the natives number them: front left, front right, rear left, rear right,
/// hood, trunk.
const DOORS: usize = 6;
/// A door open wider than this counts as open (car.rs uses the same).
const OPEN_RATIO: f32 = 0.1;
static DOOR_K: AtomicUsize = AtomicUsize::new(0);

/// Cruise control: the slowest and fastest speed it holds (m/s; 10 and 250 km/h), how far a
/// pedal must be pressed to count, how much speed it adds per frame at most, and below which
/// share of the held speed it lets go (a crash, a wall, a hard stop).
const CRUISE_MIN: f32 = 10.0 / 3.6;
const CRUISE_MAX: f32 = 250.0 / 3.6;
const PEDAL: f32 = 0.2;
const CRUISE_STEP: f32 = 0.5;
const CRUISE_DROP: f32 = 0.5;
/// The car cruise control holds, the speed (m/s) and the fastest it went since cruise control
/// went on, or None when off. A hard stop is measured from that fastest speed, not from the held
/// one: `/cruise 80` at 16 km/h turned itself off on its first frame (round 26). The last value is
/// the way the car moved along GET_ENTITY_FORWARD_VECTOR when it went on (1 or -1): in this game
/// a car driving ahead moves against that vector (round 27: north at 53 km/h read the vector 0, -1,
/// and SET_VEHICLE_FORWARD_SPEED pushed it the other way), so cruise control holds the way the
/// car was going instead of trusting the vector's sign.
static CRUISE_ON: Mutex<Option<([u64; 2], f32, f32, f32)>> = Mutex::new(None);

/// The way a car goes along its forward vector: -1 when it moves against it, else 1.
fn travel_sign(along: f32) -> f32 {
    if along < 0.0 { -1.0 } else { 1.0 }
}

/// Wanted level hold: 0 off, else the stars held (1..=HOLD_MAX); checked every HOLD_EVERY_MS.
const HOLD_MAX: usize = 5;
const HOLD_EVERY_MS: u64 = 1000;
static HOLD: AtomicUsize = AtomicUsize::new(0);
static HOLD_NEXT: AtomicU64 = AtomicU64::new(0);

/// Speedometer units (0 km/h with mph below, 1 km/h, 2 mph) and the mph dial ends.
const UNITS: usize = 3;
const KMH_PER_MPH: f32 = 1.609_344;
const MPH_TOPS: [f32; 5] = [100.0, 120.0, 160.0, 200.0, 250.0];
static UNITS_K: AtomicUsize = AtomicUsize::new(0);

/// Keys a chat command can be bound to (virtual key, name). Letters, digits and the mouse are the
/// game's; the arrows, Enter, Backspace and Tab drive the menu.
const BIND_KEYS: [(u16, &str); 31] = [
    (0x70, "F1"), (0x71, "F2"), (0x72, "F3"), (0x73, "F4"), (0x74, "F5"), (0x75, "F6"), (0x76, "F7"), (0x77, "F8"), (0x78, "F9"), (0x79, "F10"), (0x7a, "F11"), (0x7b, "F12"),
    (0x60, "Num0"), (0x61, "Num1"), (0x62, "Num2"), (0x63, "Num3"), (0x64, "Num4"), (0x65, "Num5"), (0x66, "Num6"), (0x67, "Num7"), (0x68, "Num8"), (0x69, "Num9"),
    (0x2d, "Insert"), (0x2e, "Delete"), (0x24, "Home"), (0x23, "End"), (0x21, "PageUp"), (0x22, "PageDown"), (0x13, "Pause"), (0x6a, "Num*"), (0x6f, "Num/"),
];
/// The menu's own navigation keys (Numpad 8 2 4 6 5 0, Page Up / Down, Home, End): taken even
/// while the menu is closed, so a binding never fires on a key that also moves the menu.
const MENU_NAV: [u16; 10] = [0x68, 0x62, 0x64, 0x66, 0x65, 0x60, 0x21, 0x22, 0x24, 0x23];
const MAX_BINDS: usize = 12;
/// A bound command line is at most this long (the chat box takes about as much).
const BIND_LINE_MAX: usize = 120;
/// Bindings (key, chat line) and which of their keys were down at the last worker tick.
static BINDS: Mutex<Vec<(u16, String)>> = Mutex::new(Vec::new());
static BIND_DOWN: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// Spawn option switches: bit (row - SPAWN_INSIDE).
static SPAWN_OPTS: AtomicUsize = AtomicUsize::new(0);

/// A lock that a panic elsewhere (a test, a game call) does not leave unusable: the menu draws
/// these rows every frame.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn yes(id: u64, a: &[u64]) -> bool {
    native(id, a).is_some_and(|r| r[0] & 0xff != 0)
}

fn int(id: u64, a: &[u64]) -> i32 {
    native(id, a).map_or(-2, |r| r[0] as i32)
}

fn me() -> Option<[u64; 2]> {
    native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0)
}

fn exists(h: [u64; 2]) -> bool {
    h[0] != 0 && yes(DOES_ENTITY_EXIST, &h)
}

/// The vehicle you are in, if it still exists.
fn my_vehicle(me: [u64; 2]) -> Option<[u64; 2]> {
    native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).map(|r| [r[0], r[1]]).filter(|&v| exists(v))
}

/// A seat number as the natives take it (-1 = 0xffff_ffff).
fn seat_arg(s: i32) -> u64 {
    u64::from(s as u32)
}

// ---------- seat switch ----------

/// The next seat after `cur` (-1 driver, 0.. passengers; `n` passenger seats) that `free` says is
/// free, going round; None when no other seat is free.
fn next_seat(cur: i32, n: i32, free: impl Fn(i32) -> bool) -> Option<i32> {
    let total = n.clamp(0, MAX_PASSENGERS) + 1;
    let at = (cur + 1).clamp(0, total - 1);
    (1..total).map(|k| (at + k) % total - 1).find(|&s| free(s))
}

/// `/seat` words: nothing or `next` = the next free seat (None); `driver` or 1 = the driver's
/// seat, 2 = the front passenger seat, 3 and up the rear seats.
fn parse_seat(arg: &str) -> Result<Option<i32>, ()> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "" | "next" => Ok(None),
        "driver" | "d" => Ok(Some(DRIVER)),
        n => n.parse::<i32>().ok().filter(|n| (1..=MAX_PASSENGERS + 1).contains(n)).map(|n| Some(n - 2)).ok_or(()),
    }
}

fn seat_name(s: i32) -> String {
    match s {
        DRIVER => tr("the driver's seat").into(),
        0 => tr("the front passenger seat").into(),
        s => tr("rear seat {n}").replacen("{n}", &s.to_string(), 1),
    }
}

enum Seat {
    NoPlayer,
    NoCar,
    Moved(i32),
    Already,
    Taken(i32),
    NoFree,
    NoSuch(i32),
    BackToWheel,
}

/// The game moves the player from the front passenger seat of a car nobody drives back to the
/// wheel within a second (seen in round 26; no config flag to stop it is known), so that seat is
/// only taken when someone else sits at the wheel: not when you are the driver (you would leave
/// it empty) or the driver's seat is free.
fn front_passenger_holds(cur: i32, driver_free: bool) -> bool {
    cur != DRIVER && !driver_free
}

/// Move to the next free seat (None) or to a given one (-1 driver, 0.. passengers).
pub fn switch_seat(want: Option<i32>) -> String {
    let r = crate::scriptthread::call(move || {
        let Some(me) = me() else { return Seat::NoPlayer };
        let Some(v) = my_vehicle(me) else { return Seat::NoCar };
        let n = int(GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS, &v).clamp(0, MAX_PASSENGERS);
        let cur = int(GET_SEAT_PED_IS_USING, &me);
        let free = |s: i32| yes(IS_VEHICLE_SEAT_FREE, &[v[0], v[1], seat_arg(s)]);
        let holds = front_passenger_holds(cur, free(DRIVER));
        let to = match want {
            None => match next_seat(cur, n, |s| free(s) && (s != 0 || holds)) {
                Some(s) => s,
                None if !holds && cur != 0 && free(0) => return Seat::BackToWheel,
                None => return Seat::NoFree,
            },
            Some(s) if s < DRIVER || s >= n => return Seat::NoSuch(n),
            Some(s) if s == cur => return Seat::Already,
            Some(s) if !free(s) => return Seat::Taken(s),
            Some(0) if !holds => return Seat::BackToWheel,
            Some(s) => s,
        };
        native(SET_PED_INTO_VEHICLE, &[me[0], me[1], v[0], v[1], seat_arg(to)]);
        Seat::Moved(to)
    });
    match r {
        None | Some(Seat::NoPlayer) => tr("no player").into(),
        Some(Seat::NoCar) => tr("get in a car first").into(),
        Some(Seat::Moved(s)) => format!("{} {}", tr("Moved to"), seat_name(s)),
        Some(Seat::Already) => tr("you are already in that seat").into(),
        Some(Seat::Taken(s)) => format!("{} {}", seat_name(s), tr("is taken")),
        Some(Seat::NoFree) => tr("no other seat is free").into(),
        Some(Seat::BackToWheel) => tr("the game moves you back to the wheel from that seat when nobody drives").into(),
        Some(Seat::NoSuch(n)) => tr("this vehicle has seats 1 to {n}").replacen("{n}", &(n + 1).to_string(), 1),
    }
}

/// `/seat [next|driver|<n>]`.
pub fn seat_cmd(arg: &str) -> String {
    match parse_seat(arg) {
        Ok(want) => switch_seat(want),
        Err(()) => "usage: /seat [next|driver|<1-16>] (1 is the driver's seat, 2 the front passenger seat)".into(),
    }
}

// ---------- doors one at a time ----------

fn door_name(d: usize) -> &'static str {
    match d {
        0 => tr("front left"),
        1 => tr("front right"),
        2 => tr("rear left"),
        3 => tr("rear right"),
        4 => tr("hood"),
        _ => tr("trunk"),
    }
}

/// `/door` words: a door (Some(Some(d))), `all` (Some(None)), or None when not a door.
fn parse_door(w: &str) -> Option<Option<usize>> {
    let w: String = w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    Some(Some(match w.as_str() {
        "all" => return Some(None),
        "fl" | "frontleft" | "driver" | "1" => 0,
        "fr" | "frontright" | "passenger" | "2" => 1,
        "rl" | "rearleft" | "3" => 2,
        "rr" | "rearright" | "4" => 3,
        "hood" | "bonnet" | "5" => 4,
        "trunk" | "boot" | "6" => 5,
        _ => return None,
    }))
}

/// The game shuts doors only all at once: to shut door `d`, every door is shut and the others
/// that were open (bits of `open`) are opened again at once.
fn reopen_after_shut(open: u8, d: usize) -> u8 {
    open & !(1 << d) & ((1 << DOORS) - 1)
}

/// Opens door `d` of the car you are in, or shuts it when it is open.
pub fn toggle_door(d: usize) -> String {
    let d = d % DOORS;
    let r = crate::scriptthread::call(move || {
        let me = me()?;
        let v = my_vehicle(me)?;
        let open = (0..DOORS).filter(|&i| native(GET_VEHICLE_DOOR_ANGLE_RATIO, &[v[0], v[1], i as u64]).is_some_and(|r| f32::from_bits(r[0] as u32) > OPEN_RATIO)).fold(0u8, |m, i| m | 1 << i);
        if open >> d & 1 == 1 {
            native(SET_VEHICLE_DOORS_SHUT, &[v[0], v[1], 0]);
            let back = reopen_after_shut(open, d);
            if back != 0 {
                crate::toggles::door_opened();
            }
            for i in (0..DOORS).filter(|i| back >> i & 1 == 1) {
                native(SET_VEHICLE_DOOR_OPEN, &[v[0], v[1], i as u64, 0, 1]);
            }
            Some(false)
        } else {
            crate::toggles::door_opened();
            native(SET_VEHICLE_DOOR_OPEN, &[v[0], v[1], d as u64, 0, 0]);
            Some(true)
        }
    })
    .flatten();
    match r {
        Some(true) => format!("{}: {}", door_name(d), tr("open")),
        Some(false) => format!("{}: {}", door_name(d), tr("shut")),
        None => tr("get in a car first").into(),
    }
}

/// `/door [fl|fr|rl|rr|hood|trunk|all]`: nothing = the door picked in the menu.
pub fn door_cmd(arg: &str) -> String {
    if arg.trim().is_empty() {
        return toggle_door(DOOR_K.load(Ordering::Relaxed));
    }
    match parse_door(arg) {
        Some(Some(d)) => toggle_door(d),
        Some(None) => crate::car::doors(),
        None => "usage: /door [fl|fr|rl|rr|hood|trunk|all]".into(),
    }
}

// ---------- cruise control ----------

#[derive(Debug, PartialEq)]
enum Cruise {
    /// leave the car alone this frame
    Coast,
    /// bring the car up to this speed
    Push(f32),
    /// you accelerate: hold this (higher) speed from now on
    Follow(f32),
    /// brake, crash or reversing: cruise control lets go
    Off,
}

/// One frame of cruise control: `fwd` the speed along the car's nose, `target` the held speed,
/// `peak` the fastest since it went on, the pedals (0..1) and whether the car is off the ground.
fn cruise_step(fwd: f32, target: f32, peak: f32, gas: f32, brake: f32, air: bool) -> Cruise {
    if !fwd.is_finite() {
        return Cruise::Coast;
    }
    if brake > PEDAL || fwd < peak.min(target) * CRUISE_DROP {
        return Cruise::Off;
    }
    if gas > PEDAL {
        return if fwd > target { Cruise::Follow(fwd.min(CRUISE_MAX)) } else { Cruise::Coast };
    }
    if air || fwd >= target - 0.2 {
        return Cruise::Coast;
    }
    Cruise::Push((fwd + CRUISE_STEP).min(target))
}

/// Speed along the car's nose (negative when reversing), NaN if unreadable (as vehx.rs).
fn forward_speed(v: [u64; 2]) -> f32 {
    let Some(vel) = native(GET_ENTITY_VELOCITY, &[v[0], v[1], 0]).map(|r| to_v3(&r)) else { return f32::NAN };
    let Some(fw) = native(GET_ENTITY_FORWARD_VECTOR, &v).map(|r| to_v3(&r)) else { return f32::NAN };
    vel[0] * fw[0] + vel[1] * fw[1] + vel[2] * fw[2]
}

/// The car you drive (you in the driver's seat), if any.
fn driving(me: [u64; 2]) -> Option<[u64; 2]> {
    my_vehicle(me).filter(|v| native(GET_PED_IN_VEHICLE_SEAT, &[v[0], v[1], seat_arg(DRIVER), 0]).is_some_and(|r| [r[0], r[1]] == me))
}

fn kmh(ms: f32) -> String {
    format!("{:.0} km/h", ms * 3.6)
}

/// Cruise control on at the speed you drive now (`at` None) or at `at` m/s, or off.
pub fn set_cruise(on: bool, at: Option<f32>) -> String {
    if !on {
        return match lock(&CRUISE_ON).take() {
            Some(_) => tr("Cruise control off").into(),
            None => tr("cruise control is off").into(),
        };
    }
    let r = crate::scriptthread::call(move || {
        let v = driving(me()?)?;
        Some((v, forward_speed(v)))
    })
    .flatten();
    let Some((v, now)) = r else { return tr("drive a car first").into() };
    let dir = travel_sign(now);
    let now = now.abs();
    // also for a set speed: from a standstill cruise control would launch the car
    if !now.is_finite() || now < CRUISE_MIN {
        return tr("drive faster than 10 km/h first").into();
    }
    let speed = at.unwrap_or(now).min(CRUISE_MAX);
    *lock(&CRUISE_ON) = Some((v, speed, now.min(speed), dir));
    format!("{}: {}", tr("Cruise control"), kmh(speed))
}

/// `/cruise [off|<km/h>]`: nothing turns it on at your speed, or off when on.
pub fn cruise_cmd(arg: &str) -> String {
    let a = arg.trim().to_ascii_lowercase();
    match a.trim_end_matches("kmh").trim_end_matches("km/h").trim() {
        "" => set_cruise(lock(&CRUISE_ON).is_none(), None),
        "off" | "0" => set_cruise(false, None),
        "on" => set_cruise(true, None),
        n => match n.parse::<f32>().ok().filter(|k| k.is_finite() && (10.0..=250.0).contains(k)) {
            Some(k) => set_cruise(true, Some(k / 3.6)),
            None => "usage: /cruise [on|off|<10-250 km/h>]".into(),
        },
    }
}

/// Script frame: hold the speed; let go on the brake, a crash, or when you leave the wheel.
fn cruise_frame() {
    let Some((v, target, peak, dir)) = *lock(&CRUISE_ON) else { return };
    let Some(me) = me() else { return };
    if driving(me) != Some(v) {
        *lock(&CRUISE_ON) = None;
        crate::chat::say(tr("Cruise control off"));
        return;
    }
    let ctl = |c: u64| native(GET_CONTROL_NORMAL, &[0, c]).map_or(0.0, |r| f32::from_bits(r[0] as u32)).clamp(0.0, 1.0);
    let fwd = dir * forward_speed(v);
    let peak = if fwd.is_finite() { peak.max(fwd.min(target)) } else { peak };
    if let Some(c) = lock(&CRUISE_ON).as_mut() {
        c.2 = peak;
    }
    let step = cruise_step(fwd, target, peak, ctl(INPUT_VEH_ACCELERATE), ctl(INPUT_VEH_BRAKE), yes(IS_ENTITY_IN_AIR, &v));
    match step {
        Cruise::Coast => {}
        Cruise::Push(s) => {
            native(SET_VEHICLE_FORWARD_SPEED, &[v[0], v[1], u64::from((dir * s).to_bits()), 0]);
        }
        Cruise::Follow(s) => *lock(&CRUISE_ON) = Some((v, s, peak.max(s), dir)),
        Cruise::Off => {
            *lock(&CRUISE_ON) = None;
            crate::chat::say(tr("Cruise control off"));
        }
    }
}

// ---------- wanted level set and hold ----------

#[derive(Debug, PartialEq)]
enum Wanted {
    Show,
    /// set once (0 clears)
    Set(usize),
    /// hold at these stars
    Hold(usize),
    Release,
}

/// `/wanted` words: nothing shows; `<0-5>` sets once; `<1-5> hold` holds; `off` or `hold off`
/// stops holding.
fn parse_wanted(args: &[&str]) -> Option<Wanted> {
    let n = |w: &str| w.parse::<usize>().ok().filter(|&n| n <= HOLD_MAX);
    match args {
        [] => Some(Wanted::Show),
        ["off" | "release"] | ["hold" | "lock", "off"] => Some(Wanted::Release),
        [w] => n(w).map(Wanted::Set),
        [w, "hold" | "lock"] | ["hold" | "lock", w] => match n(w)? {
            0 => Some(Wanted::Release),
            k => Some(Wanted::Hold(k)),
        },
        _ => None,
    }
}

fn hold_label_value(k: usize) -> String {
    if k == 0 { tr("off").into() } else { k.to_string() }
}

/// Hold the wanted level at k stars (0 = stop holding). Never wanted wins: no hold while it is on.
pub fn set_hold(k: usize) -> String {
    let k = k.min(HOLD_MAX);
    if k != 0 && crate::wanted::NEVER.load(Ordering::Relaxed) {
        return tr("never wanted is on").into();
    }
    HOLD.store(k, Ordering::Relaxed);
    HOLD_NEXT.store(0, Ordering::Relaxed);
    format!("{}: {}", tr("Hold wanted level at"), hold_label_value(k))
}

/// `/wanted [<0-5> [hold]|off]`.
pub fn wanted_cmd(g: &Game, args: &[&str]) -> String {
    let Some(w) = parse_wanted(args) else { return "usage: /wanted [<0-5> [hold]|off] (hold keeps the stars until /wanted off)".into() };
    let Ok(ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    match w {
        Wanted::Show => {
            let now = crate::wanted::level(g, ped).map_or_else(|| "?".into(), |n| n.to_string());
            format!("{} {now}; {}: {}", tr("wanted level"), tr("Hold wanted level at"), hold_label_value(HOLD.load(Ordering::Relaxed)))
        }
        Wanted::Release => set_hold(0),
        Wanted::Hold(k) => set_hold(k),
        Wanted::Set(0) => {
            HOLD.store(0, Ordering::Relaxed);
            if crate::wanted::clear(g, ped) { tr("wanted level cleared").into() } else { tr("could not set the wanted level").into() }
        }
        Wanted::Set(k) => {
            if crate::wanted::NEVER.load(Ordering::Relaxed) {
                return tr("never wanted is on").into();
            }
            // a hold moves to the new level instead of putting the old one back a second later
            if HOLD.load(Ordering::Relaxed) != 0 {
                HOLD.store(k, Ordering::Relaxed);
            }
            if crate::wanted::set_level(g, ped, k as i32) { format!("{} {k}", tr("wanted level")) } else { tr("could not set the wanted level").into() }
        }
    }
}

/// Worker tick: put the held level back once a second when it changed.
fn hold_tick(g: &Game) {
    let k = HOLD.load(Ordering::Relaxed);
    if k == 0 {
        return;
    }
    let now = now_ms();
    if now < HOLD_NEXT.load(Ordering::Relaxed) {
        return;
    }
    HOLD_NEXT.store(now + HOLD_EVERY_MS, Ordering::Relaxed);
    if crate::wanted::NEVER.load(Ordering::Relaxed) {
        HOLD.store(0, Ordering::Relaxed);
        crate::log!("trainerz: wanted level hold off: never wanted is on");
        return;
    }
    let Ok(ped) = crate::game::player_ped(g) else { return };
    if crate::wanted::level(g, ped).is_some_and(|n| n != k as i32) {
        crate::wanted::set_level(g, ped, k as i32);
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---------- back into the last vehicle ----------

/// The seat to take in a vehicle with `n` passenger seats: the driver's when free, else the
/// first free passenger seat.
fn seat_to_take(n: i32, free: impl Fn(i32) -> bool) -> Option<i32> {
    std::iter::once(DRIVER).chain(0..n.clamp(0, MAX_PASSENGERS)).find(|&s| free(s))
}

enum Last {
    NoPlayer,
    InOne,
    None,
    Wrecked,
    Full,
    In(i32),
}

/// Puts you back into the vehicle you used last, wherever it is (the driver's seat if free).
pub fn into_last_vehicle() -> String {
    let r = crate::scriptthread::call(|| {
        let Some(me) = me() else { return Last::NoPlayer };
        if my_vehicle(me).is_some() {
            return Last::InOne;
        }
        let Some(v) = native(GET_LAST_VEHICLE_PED_WAS_USING, &me).map(|r| [r[0], r[1]]).filter(|&v| exists(v)) else { return Last::None };
        if !yes(IS_VEHICLE_DRIVEABLE, &[v[0], v[1], 0, 0]) {
            return Last::Wrecked;
        }
        let n = int(GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS, &v);
        let Some(s) = seat_to_take(n, |s| yes(IS_VEHICLE_SEAT_FREE, &[v[0], v[1], seat_arg(s)])) else { return Last::Full };
        native(SET_PED_INTO_VEHICLE, &[me[0], me[1], v[0], v[1], seat_arg(s)]);
        Last::In(s)
    });
    match r {
        None | Some(Last::NoPlayer) => tr("no player").into(),
        Some(Last::InOne) => tr("you are in a vehicle already").into(),
        Some(Last::None) => tr("no last vehicle (it is gone)").into(),
        Some(Last::Wrecked) => tr("your last vehicle is wrecked").into(),
        Some(Last::Full) => tr("your last vehicle has no free seat").into(),
        Some(Last::In(s)) => format!("{}: {}", tr("Back in your last vehicle"), seat_name(s)),
    }
}

// ---------- ammo for the weapon in hand ----------

/// The ammo to set for a weapon: its maximum, when the game gives one and an ammo type.
fn refill_amount(ammo_type: u64, max: u64) -> Option<u32> {
    let max = max as u32 as i32;
    (ammo_type & 0xffff_ffff != 0 && max > 0).then_some(max as u32)
}

/// Fills the ammo of the weapon in your hand to its maximum (as Give weapons does for all of them).
pub fn refill_ammo() -> String {
    let r = crate::scriptthread::call(|| {
        let me = me()?;
        let w = native(GET_SELECTED_PED_WEAPON, &me).map_or(0, |r| r[0] & 0xffff_ffff);
        let ty = native(GET_PED_AMMO_TYPE_FROM_WEAPON, &[me[0], me[1], w]).map_or(0, |r| r[0] & 0xffff_ffff);
        let mut max = 0u64;
        native(GET_MAX_AMMO, &[me[0], me[1], &raw mut max as u64, w]);
        let Some(n) = refill_amount(ty, max).filter(|_| w != 0) else { return Some(None) };
        native(SET_PED_AMMO_BY_TYPE, &[me[0], me[1], ty, u64::from(n), AMMO_REASON]);
        Some(Some(n))
    })
    .flatten();
    match r {
        None => tr("no player").into(),
        Some(None) => tr("the weapon in your hand takes no ammo").into(),
        Some(Some(n)) => format!("{}: {n}", tr("Ammo full")),
    }
}

// ---------- speedometer units ----------

fn units_name(k: usize) -> &'static str {
    match k {
        1 => "km/h",
        2 => "mph",
        _ => tr("km/h and mph"),
    }
}

/// What the speedometer draws for a speed and dial end in km/h: (speed, dial end, unit under the
/// number, the small line under that). km/h and mph keeps the old look.
pub(crate) fn dial(kmh: f32, top_kmh: f32) -> (f32, f32, &'static str, Option<String>) {
    dial_in(UNITS_K.load(Ordering::Relaxed), kmh, top_kmh)
}

fn dial_in(units: usize, kmh: f32, top_kmh: f32) -> (f32, f32, &'static str, Option<String>) {
    match units {
        1 => (kmh, top_kmh, "km/h", None),
        2 => {
            let mph = kmh / KMH_PER_MPH;
            let top = MPH_TOPS.into_iter().find(|&t| t >= top_kmh / KMH_PER_MPH - 0.5).unwrap_or(MPH_TOPS[MPH_TOPS.len() - 1]);
            (mph, top.max(mph.min(MPH_TOPS[MPH_TOPS.len() - 1])), "mph", None)
        }
        _ => (kmh, top_kmh, "km/h", Some(format!("{:.0} mph", kmh / KMH_PER_MPH))),
    }
}

/// The speedometer units step now (0 both, 1 km/h, 2 mph).
pub(crate) fn speedo_units() -> usize {
    UNITS_K.load(Ordering::Relaxed) % UNITS
}

/// `/speedo [both|kmh|mph]`.
pub fn units_cmd(arg: &str) -> String {
    let k = match arg.trim().to_ascii_lowercase().replace('/', "").as_str() {
        "" => return format!("{}: {}", tr("Speedometer units"), units_name(UNITS_K.load(Ordering::Relaxed))),
        "both" | "all" => 0,
        "kmh" | "km" | "kph" => 1,
        "mph" | "mi" => 2,
        _ => return "usage: /speedo [both|kmh|mph]".into(),
    };
    UNITS_K.store(k, Ordering::Relaxed);
    label(SPEED_UNITS)
}

// ---------- key binder ----------

fn key_by_name(w: &str) -> Option<u16> {
    let w: String = w.chars().filter(|c| !c.is_whitespace() && *c != '_' && *c != '-').flat_map(char::to_lowercase).collect();
    let w = w.replace("numpad", "num");
    let w = match w.as_str() {
        "ins" => "insert",
        "del" => "delete",
        "pgup" => "pageup",
        "pgdn" | "pgdown" => "pagedown",
        x => x,
    };
    BIND_KEYS.iter().find(|k| k.1.to_ascii_lowercase() == w).map(|k| k.0)
}

fn key_label(vk: u16) -> String {
    BIND_KEYS.iter().find(|k| k.0 == vk).map_or_else(|| format!("{vk:#x}"), |k| k.1.to_string())
}

/// The trainer's own keys now: menu, prompt, chat, first person, the plugins' map and Lua keys,
/// and the menu's navigation keys.
fn own_keys() -> Vec<u16> {
    let mut v = vec![
        crate::menu::KEY_OPEN.load(Ordering::Relaxed),
        crate::menu::KEY_ACT.load(Ordering::Relaxed),
        crate::chat::KEY.load(Ordering::Relaxed),
        crate::hotkey::KEY_FP.load(Ordering::Relaxed),
    ];
    v.extend(crate::tpx::plugin_keys());
    v.extend(MENU_NAV);
    v
}

/// Why a key cannot take a binding, if it cannot: `own` the trainer's keys, `bound` the keys
/// already bound (a key bound again is replaced, not refused).
fn bind_problem(vk: u16, line: &str, own: &[u16], bound: usize, replacing: bool) -> Option<&'static str> {
    let verb = line.trim_start_matches('/').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if own.contains(&vk) {
        Some(tr("that key is one of the trainer's own keys"))
    } else if verb.is_empty() {
        Some(tr("type the command to bind after the key"))
    } else if matches!(verb.as_str(), "bind" | "unbind" | "binds") {
        Some(tr("a binding cannot run /bind itself"))
    } else if line.chars().count() > BIND_LINE_MAX || line.chars().any(char::is_control) {
        Some(tr("that command line is too long"))
    } else if !replacing && bound >= MAX_BINDS {
        Some(tr("all 12 bindings are used: /unbind one first"))
    } else {
        None
    }
}

/// The chat line a binding runs: what was typed, with one leading slash.
fn bind_line(s: &str) -> String {
    format!("/{}", s.trim().trim_start_matches('/').trim())
}

/// `/bind <key> <command>`: the key runs the chat command while the menu and chat are closed.
pub fn bind_cmd(rest: &str) -> String {
    let rest = rest.trim();
    let (key, cmd) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    if key.is_empty() {
        return list_binds();
    }
    let Some(vk) = key_by_name(key) else { return format!("usage: /bind <key> <command> (keys: {})", BIND_KEYS.iter().map(|k| k.1).collect::<Vec<_>>().join(" ")) };
    bind_vk(vk, cmd)
}

/// Binds the key `vk` (one of BIND_KEYS) to a chat line, checked as when typed: /bind's own path,
/// also used by settings profiles (trainerp.rs).
pub(crate) fn bind_vk(vk: u16, cmd: &str) -> String {
    if !BIND_KEYS.iter().any(|k| k.0 == vk) {
        return format!("{vk:#x}: {}", tr("not a key that can be bound"));
    }
    let line = bind_line(cmd);
    let mut b = lock(&BINDS);
    let replacing = b.iter().any(|x| x.0 == vk);
    if let Some(why) = bind_problem(vk, &line, &own_keys(), b.len(), replacing) {
        return format!("{}: {why}", key_label(vk));
    }
    b.retain(|x| x.0 != vk);
    b.push((vk, line.clone()));
    b.sort_by_key(|x| x.0);
    format!("{} {} {line}", key_label(vk), tr("now runs"))
}

/// The key bindings now (key, chat line), by key.
pub(crate) fn bindings() -> Vec<(u16, String)> {
    lock(&BINDS).clone()
}

/// `/unbind <key>|all`.
pub fn unbind_cmd(rest: &str) -> String {
    let w = rest.trim();
    let mut b = lock(&BINDS);
    if w.eq_ignore_ascii_case("all") {
        let n = b.len();
        b.clear();
        return tr("{n} bindings removed").replacen("{n}", &n.to_string(), 1);
    }
    let Some(vk) = key_by_name(w) else { return "usage: /unbind <key>|all".into() };
    let before = b.len();
    b.retain(|x| x.0 != vk);
    if b.len() < before { format!("{}: {}", key_label(vk), tr("binding removed")) } else { format!("{}: {}", key_label(vk), tr("nothing bound")) }
}

/// Every binding, one per line (or that there are none).
pub fn list_binds() -> String {
    let b = lock(&BINDS);
    if b.is_empty() {
        return tr("no key bindings (/bind F9 /heal)").into();
    }
    b.iter().map(|(k, l)| format!("{} = {l}", key_label(*k))).collect::<Vec<_>>().join("\n")
}

/// Worker tick: a bound key going down queues its chat line (menu and chat closed, game in front).
fn binds_tick() {
    let binds: Vec<(u16, String)> = lock(&BINDS).clone();
    if binds.is_empty() {
        return;
    }
    let quiet = crate::menu::is_open() || crate::chat::typing();
    let own = own_keys();
    let mut down = lock(&BIND_DOWN);
    let was: Vec<u16> = std::mem::take(&mut *down);
    for (vk, line) in binds {
        if !crate::pressed(vk) {
            continue;
        }
        down.push(vk);
        // a key the trainer took for itself since the binding was made does not fire it
        if !quiet && !was.contains(&vk) && !own.contains(&vk) {
            crate::log!("trainerz: key {} runs {line}", key_label(vk));
            crate::chat::queue(&line);
        }
    }
}

// ---------- vehicle spawn options ----------

/// The spawn options as their saved bits (1 sit inside, 2 upgraded, 4 replace).
pub(crate) fn spawn_opts() -> usize {
    SPAWN_OPTS.load(Ordering::Relaxed) & 0b111
}

fn spawn_opt(row: usize) -> bool {
    (SPAWN_INSIDE..=SPAWN_REPLACE).contains(&row) && SPAWN_OPTS.load(Ordering::Relaxed) >> (row - SPAWN_INSIDE) & 1 == 1
}

fn set_spawn_opt(row: usize, on: bool) -> String {
    let bit = 1 << (row - SPAWN_INSIDE);
    if on {
        SPAWN_OPTS.fetch_or(bit, Ordering::Relaxed);
    } else {
        SPAWN_OPTS.fetch_and(!bit, Ordering::Relaxed);
    }
    label(row)
}

/// The car spawned before goes away first, unless you sit in it: the vehicle list and /car call
/// this before a vehicle spawn (menu.rs spawn_vehicle_picked). `prev` is the last spawned car (0 = none).
fn replace_target(prev: u64, live: bool, mine: Option<u64>) -> Option<u64> {
    (prev != 0 && live && mine != Some(prev)).then_some(prev)
}

/// The car spawned before that you sat in when the new one was spawned with "sit in the new
/// vehicle" on: it goes once you sit in the new one (0 = none). With both options on you always
/// sit in the car spawned before, so it was never replaced (round 26).
static REPLACE_AFTER_SEAT: AtomicU64 = AtomicU64::new(0);

/// The car you sit in is replaced only once the spawn seats you in the new one.
fn replace_after_seat(prev: u64, live: bool, mine: Option<u64>, inside: bool) -> Option<u64> {
    (prev != 0 && live && inside && mine == Some(prev)).then_some(prev)
}

pub(crate) fn before_vehicle_spawn(g: &Game) {
    REPLACE_AFTER_SEAT.store(0, Ordering::Relaxed);
    if !spawn_opt(SPAWN_REPLACE) {
        return;
    }
    let prev = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    let live = prev != 0 && crate::spawn::is_live_vehicle(g, prev);
    let mine = live.then(|| crate::vehx::my_vehicle(g)).flatten();
    if let Some(v) = replace_target(prev, live, mine) {
        crate::log!("trainerz: spawn replaces the car spawned before ({v:#x})");
        crate::spawn::delete_one(g, v);
    } else if let Some(v) = replace_after_seat(prev, live, mine, spawn_opt(SPAWN_INSIDE)) {
        REPLACE_AFTER_SEAT.store(v, Ordering::Relaxed);
    }
}

/// After a vehicle spawn worked: seat you and fit every upgrade when those options are on; the
/// text to add to the spawn's answer.
pub(crate) fn after_vehicle_spawn(g: &Game, ped: u64, v: u64) -> String {
    let mut out = String::new();
    let old = REPLACE_AFTER_SEAT.swap(0, Ordering::Relaxed);
    if spawn_opt(SPAWN_INSIDE) {
        let seated = crate::spawn::seat_driver(g, ped, v);
        out += &format!(", {}", if seated { tr("in the driver's seat") } else { tr("could not seat you") });
        // only once you sit in the new car: a failed seat keeps you in the old one
        if seated && old != 0 && old != v && crate::spawn::is_live_vehicle(g, old) {
            crate::log!("trainerz: spawn replaces the car spawned before ({old:#x}) after seating you in the new one");
            crate::spawn::delete_one(g, old);
        }
    }
    if spawn_opt(SPAWN_UPGRADED) {
        let r = crate::spawn::randomize(g, v, true);
        crate::log!("trainerz: spawn upgrade: {r}");
        out += &format!(", {}", tr("upgraded"));
    }
    out
}

/// `/spawnopt [inside|upgraded|replace [on|off]]`.
pub fn spawn_opt_cmd(args: &[&str]) -> String {
    let row = |w: &str| match w {
        "inside" | "seat" | "in" => Some(SPAWN_INSIDE),
        "upgraded" | "upgrade" | "max" => Some(SPAWN_UPGRADED),
        "replace" | "delete" | "delprev" => Some(SPAWN_REPLACE),
        _ => None,
    };
    match args {
        [] => [SPAWN_INSIDE, SPAWN_UPGRADED, SPAWN_REPLACE].map(label).join(", "),
        [w] => match row(w) {
            Some(r) => set_spawn_opt(r, !spawn_opt(r)),
            None => "usage: /spawnopt [inside|upgraded|replace [on|off]]".into(),
        },
        [w, s @ ("on" | "off")] if row(w).is_some() => set_spawn_opt(row(w).unwrap_or(SPAWN_INSIDE), *s == "on"),
        _ => "usage: /spawnopt [inside|upgraded|replace [on|off]]".into(),
    }
}

// ---------- settings ----------

pub fn to_settings() -> String {
    let binds: String = lock(&BINDS).iter().map(|(k, l)| format!("bind_{k:x}={l}\n")).collect();
    format!("wanted_hold={}\nspeedo_units={}\nspawn_opts={}\n", HOLD.load(Ordering::Relaxed), UNITS_K.load(Ordering::Relaxed), SPAWN_OPTS.load(Ordering::Relaxed)) + &binds
}

pub fn from_settings(get: &dyn Fn(&str) -> Option<String>) {
    HOLD.store(get("wanted_hold").and_then(|v| v.trim().parse::<usize>().ok()).filter(|&k| k <= HOLD_MAX).unwrap_or(0), Ordering::Relaxed);
    UNITS_K.store(get("speedo_units").and_then(|v| v.trim().parse::<usize>().ok()).filter(|&k| k < UNITS).unwrap_or(0), Ordering::Relaxed);
    SPAWN_OPTS.store(get("spawn_opts").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0) & 0b111, Ordering::Relaxed);
    let mut b: Vec<(u16, String)> = BIND_KEYS
        .iter()
        .filter_map(|&(k, _)| {
            let line = bind_line(&get(&format!("bind_{k:x}"))?);
            // checked as when typed, except the trainer's keys (they may change later; a key the
            // trainer holds does not fire its binding)
            bind_problem(k, &line, &[], 0, true).is_none().then_some((k, line))
        })
        .collect();
    b.sort_by_key(|x| x.0);
    b.truncate(MAX_BINDS);
    *lock(&BINDS) = b;
}

// ---------- menu glue ----------

pub fn label(i: usize) -> String {
    match i {
        SEAT => tr("Move to the next free seat").into(),
        DOOR => format!("{}: {}", tr("Door"), door_name(DOOR_K.load(Ordering::Relaxed))),
        DOOR_GO => tr("Open / shut that door").into(),
        CRUISE => match *lock(&CRUISE_ON) {
            Some((_, s, _, _)) => format!("{}: {}", tr("Cruise control"), kmh(s)),
            None => format!("{}: {}", tr("Cruise control"), tr("off")),
        },
        WANTED_HOLD => format!("{}: {}", tr("Hold wanted level at"), hold_label_value(HOLD.load(Ordering::Relaxed))),
        AMMO => tr("Refill ammo of the weapon in hand").into(),
        LAST_CAR => tr("Back into my last vehicle").into(),
        SPEED_UNITS => format!("{}: {}", tr("Speedometer units"), units_name(UNITS_K.load(Ordering::Relaxed))),
        BINDS_ROW => format!("{}: {}", tr("Key bindings"), lock(&BINDS).len()),
        SPAWN_INSIDE => format!("{}: {}", tr("Spawn: sit in the new vehicle"), crate::worldx::on_off(spawn_opt(i))),
        SPAWN_UPGRADED => format!("{}: {}", tr("Spawn: every upgrade fitted"), crate::worldx::on_off(spawn_opt(i))),
        SPAWN_REPLACE => format!("{}: {}", tr("Spawn: remove the car spawned before"), crate::worldx::on_off(spawn_opt(i))),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        SEAT => tr("Moves you to the next free seat of the vehicle you are in; a car you leave the wheel of rolls on (/seat)"),
        DOOR => tr("Left / Right: the door the next row opens or shuts: front left, front right, rear left, rear right, hood, trunk"),
        DOOR_GO => tr("Opens the picked door of the car you are in, or shuts it when open (/door)"),
        CRUISE => tr("Holds the speed you drive at; accelerate to go faster, brake to let go (/cruise; experimental)"),
        WANTED_HOLD => tr("Left / Right: off or 1 to 5 stars; the wanted level is put back to it every second, saved (/wanted)"),
        AMMO => tr("Fills the ammo of the weapon you hold to the most it can carry (/ammo)"),
        LAST_CAR => tr("Puts you back into the vehicle you used last, wherever it is, if it still exists (/lastcar)"),
        SPEED_UNITS => tr("Left / Right: what the speedometer shows: km/h with mph below, km/h only or mph only; saved (/speedo)"),
        BINDS_ROW => tr("Enter lists them. A free key runs any chat command: /bind F9 /heal, /unbind F9; saved"),
        SPAWN_INSIDE => tr("A vehicle you spawn (menu or /car) puts you in the driver's seat; saved (/spawnopt)"),
        SPAWN_UPGRADED => tr("A vehicle you spawn gets every part slot filled and new paint, as Max out upgrades; saved (/spawnopt)"),
        SPAWN_REPLACE => tr("Spawning a vehicle first removes the one you spawned before, unless you sit in it; saved (/spawnopt)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        DOOR => Some((Some(DOOR_K.load(Ordering::Relaxed) % DOORS), DOORS)),
        WANTED_HOLD => Some((Some(HOLD.load(Ordering::Relaxed)), HOLD_MAX + 1)),
        SPEED_UNITS => Some((Some(UNITS_K.load(Ordering::Relaxed) % UNITS), UNITS)),
        _ => None,
    }
}

fn step(a: &AtomicUsize, n: usize, fwd: bool) {
    let k = (a.load(Ordering::Relaxed) % n + if fwd { 1 } else { n - 1 }) % n;
    a.store(k, Ordering::Relaxed);
}

pub fn activate(_g: &Game, i: usize, fwd: bool) -> String {
    match i {
        DOOR => {
            step(&DOOR_K, DOORS, fwd);
            label(i)
        }
        SPEED_UNITS => {
            step(&UNITS_K, UNITS, fwd);
            label(i)
        }
        WANTED_HOLD => {
            let n = HOLD_MAX + 1;
            set_hold((HOLD.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n)
        }
        _ if !fwd => String::new(),
        SEAT => switch_seat(None),
        DOOR_GO => toggle_door(DOOR_K.load(Ordering::Relaxed)),
        AMMO => refill_ammo(),
        LAST_CAR => into_last_vehicle(),
        BINDS_ROW => list_binds().replace('\n', ", "),
        SPAWN_INSIDE..=SPAWN_REPLACE => set_spawn_opt(i, !spawn_opt(i)),
        CRUISE => {
            let on = lock(&CRUISE_ON).is_none();
            set_cruise(on, None)
        }
        _ => String::new(),
    }
}

/// Menu > Reset everything: the pickers back to their first value.
pub fn reset() {
    DOOR_K.store(0, Ordering::Relaxed);
    *lock(&CRUISE_ON) = None;
    HOLD.store(0, Ordering::Relaxed);
    UNITS_K.store(0, Ordering::Relaxed);
    SPAWN_OPTS.store(0, Ordering::Relaxed);
}

/// Unload.
pub fn shutdown() {
    reset();
}

/// Worker tick (worldx::tick).
pub fn tick(g: &Game) {
    hold_tick(g);
    binds_tick();
}

/// Every script frame (worldx::frame).
pub fn frame() {
    cruise_frame();
}

#[cfg(test)]
mod tests {

    #[test]
    fn cruise_holds_the_way_the_car_goes() {
        // the live sample: velocity 0.18, 7.07 (north), forward vector 0.02, -1.00
        let along = 0.18 * 0.02 + 7.07 * -1.0;
        let dir = super::travel_sign(along);
        assert_eq!(dir, -1.0);
        assert!(dir * along > 7.0, "seen from the way it goes the car is fast, not reversing");
        assert_eq!(super::travel_sign(5.0), 1.0);
        assert_eq!(super::travel_sign(0.0), 1.0);
    }

    use super::*;

    /// Tests that change this module's switches (Reset everything clears them all) run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn next_seat_goes_round_and_skips_taken_ones() {
        let all = |_: i32| true;
        assert_eq!(next_seat(DRIVER, 3, all), Some(0), "driver to the front passenger seat");
        assert_eq!(next_seat(0, 3, all), Some(1));
        assert_eq!(next_seat(2, 3, all), Some(DRIVER), "the last rear seat back to the driver");
        assert_eq!(next_seat(DRIVER, 3, |s| s == 2), Some(2), "taken seats are skipped");
        assert_eq!(next_seat(DRIVER, 3, |s| s == DRIVER), None, "only your own seat is free");
        assert_eq!(next_seat(DRIVER, 0, all), None, "a one-seat bike");
        assert_eq!(next_seat(DRIVER, 1, all), Some(0));
        assert_eq!(next_seat(-2, 1, all), Some(0), "an unread seat counts as the driver's");
        assert_eq!(next_seat(0, 99, |s| s == 14), Some(14), "a bad passenger count is clamped");
        assert_eq!(next_seat(0, -5, all), None);
    }

    #[test]
    fn front_passenger_seat_only_when_someone_drives() {
        assert!(!front_passenger_holds(DRIVER, false), "the driver would leave the wheel empty");
        assert!(!front_passenger_holds(1, true), "from the back of a car nobody drives");
        assert!(front_passenger_holds(1, false), "someone else drives");
        // driving alone, the next seat skips the front passenger seat for the first rear one
        let holds = front_passenger_holds(DRIVER, false);
        assert_eq!(next_seat(DRIVER, 3, |s| s != DRIVER && (s != 0 || holds)), Some(1));
    }

    #[test]
    fn seat_words() {
        assert_eq!(parse_seat(""), Ok(None));
        assert_eq!(parse_seat(" Next "), Ok(None));
        assert_eq!(parse_seat("driver"), Ok(Some(DRIVER)));
        assert_eq!(parse_seat("1"), Ok(Some(DRIVER)));
        assert_eq!(parse_seat("2"), Ok(Some(0)));
        assert_eq!(parse_seat("4"), Ok(Some(2)));
        assert_eq!(parse_seat("0"), Err(()));
        assert_eq!(parse_seat("17"), Err(()));
        assert_eq!(parse_seat("back"), Err(()));
        assert_eq!(seat_arg(DRIVER), 0xffff_ffff);
        assert_eq!(seat_arg(2), 2);
    }

    #[test]
    fn door_words_and_reopen() {
        assert_eq!(parse_door("fl"), Some(Some(0)));
        assert_eq!(parse_door("Rear-Right"), Some(Some(3)));
        assert_eq!(parse_door("bonnet"), Some(Some(4)));
        assert_eq!(parse_door("BOOT"), Some(Some(5)));
        assert_eq!(parse_door("6"), Some(Some(5)));
        assert_eq!(parse_door("all"), Some(None));
        assert_eq!(parse_door("roof"), None);
        assert_eq!(parse_door("7"), None);
        // shutting the hood with both front doors and the hood open opens the front doors again
        assert_eq!(reopen_after_shut(0b01_0011, 4), 0b00_0011);
        assert_eq!(reopen_after_shut(0b10_0000, 5), 0, "the only open door");
        assert_eq!(reopen_after_shut(0xff, 0), 0b11_1110, "bits past the six doors are dropped");
        let names: Vec<&str> = (0..DOORS).map(door_name).collect();
        assert!(names.iter().all(|n| !n.is_empty()) && names[5] != names[4]);
    }

    #[test]
    fn door_picker_wraps_and_resets() {
        let _s = serial();
        DOOR_K.store(0, Ordering::Relaxed);
        step(&DOOR_K, DOORS, false);
        assert_eq!(slider(DOOR), Some((Some(DOORS - 1), DOORS)));
        step(&DOOR_K, DOORS, true);
        assert_eq!(DOOR_K.load(Ordering::Relaxed), 0);
        step(&DOOR_K, DOORS, true);
        reset();
        assert_eq!(DOOR_K.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn cruise_holds_follows_and_lets_go() {
        let t = 20.0;
        assert_eq!(cruise_step(20.0, t, t, 0.0, 0.0, false), Cruise::Coast, "at speed");
        assert_eq!(cruise_step(19.0, t, t, 0.0, 0.0, false), Cruise::Push(19.5), "a little slow: a small push");
        assert_eq!(cruise_step(19.9, t, t, 0.0, 0.0, false), Cruise::Coast, "close enough");
        assert_eq!(cruise_step(19.0, t, t, 0.0, 0.0, true), Cruise::Coast, "no push in the air");
        assert_eq!(cruise_step(19.7, t, t, 0.0, 0.0, false), Cruise::Push(20.0), "the last step stops at the held speed");
        assert_eq!(cruise_step(15.0, t, t, 0.0, 0.0, false), Cruise::Push(15.5), "never more than one step a frame");
        assert_eq!(cruise_step(25.0, t, t, 0.0, 0.0, false), Cruise::Coast, "downhill faster: the brake is yours");
        assert_eq!(cruise_step(25.0, t, t, 1.0, 0.0, false), Cruise::Follow(25.0), "accelerating raises the held speed");
        assert_eq!(cruise_step(18.0, t, t, 1.0, 0.0, false), Cruise::Coast);
        assert_eq!(cruise_step(100.0, t, t, 1.0, 0.0, false), Cruise::Follow(CRUISE_MAX));
        assert_eq!(cruise_step(20.0, t, t, 0.0, 0.5, false), Cruise::Off, "brake");
        assert_eq!(cruise_step(5.0, t, t, 0.0, 0.0, false), Cruise::Off, "a crash");
        assert_eq!(cruise_step(-3.0, t, t, 0.0, 0.0, false), Cruise::Off, "reversing");
        assert_eq!(cruise_step(f32::NAN, t, t, 0.0, 1.0, false), Cruise::Coast, "unreadable speed: do nothing");
        assert_eq!(cruise_step(4.5, 22.2, 4.5, 0.0, 0.0, false), Cruise::Push(5.0), "set above twice the speed you drive: it speeds up");
        assert_eq!(cruise_step(2.0, 22.2, 4.5, 0.0, 0.0, false), Cruise::Off, "half the fastest it went since: a hard stop");
    }

    #[test]
    fn cruise_command_words() {
        let _s = serial();
        // no script thread in tests: turning on answers that you are not driving
        assert_eq!(cruise_cmd("on"), tr("drive a car first"));
        assert_eq!(cruise_cmd("80"), tr("drive a car first"));
        assert!(cruise_cmd("5").starts_with("usage"), "below 10 km/h");
        assert!(cruise_cmd("fast").starts_with("usage"));
        assert_eq!(cruise_cmd("off"), tr("cruise control is off"));
        *lock(&CRUISE_ON) = Some(([1, 2], 25.0, 25.0, 1.0));
        assert!(label(CRUISE).ends_with("90 km/h"), "{}", label(CRUISE));
        reset();
        assert!(lock(&CRUISE_ON).is_none(), "Reset everything turns it off");
    }

    #[test]
    fn wanted_words() {
        assert_eq!(parse_wanted(&[]), Some(Wanted::Show));
        assert_eq!(parse_wanted(&["3"]), Some(Wanted::Set(3)));
        assert_eq!(parse_wanted(&["0"]), Some(Wanted::Set(0)));
        assert_eq!(parse_wanted(&["6"]), None, "past the 5 stars");
        assert_eq!(parse_wanted(&["2", "hold"]), Some(Wanted::Hold(2)));
        assert_eq!(parse_wanted(&["lock", "4"]), Some(Wanted::Hold(4)));
        assert_eq!(parse_wanted(&["0", "hold"]), Some(Wanted::Release));
        assert_eq!(parse_wanted(&["off"]), Some(Wanted::Release));
        assert_eq!(parse_wanted(&["hold", "off"]), Some(Wanted::Release));
        assert_eq!(parse_wanted(&["two"]), None);
        assert_eq!(parse_wanted(&["1", "2", "3"]), None);
    }

    #[test]
    fn wanted_hold_slider_settings_and_reset() {
        let _s = serial();
        crate::wanted::NEVER.store(false, Ordering::Relaxed);
        set_hold(3);
        assert_eq!(slider(WANTED_HOLD), Some((Some(3), HOLD_MAX + 1)));
        assert!(to_settings().starts_with("wanted_hold=3\n"));
        let saved = to_settings();
        reset();
        assert_eq!(HOLD.load(Ordering::Relaxed), 0, "Reset everything stops the hold");
        from_settings(&|k| saved.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string));
        assert_eq!(HOLD.load(Ordering::Relaxed), 3, "restored from settings.txt");
        from_settings(&|_| Some("9".into()));
        assert_eq!(HOLD.load(Ordering::Relaxed), 0, "a bad saved value is off");
        activate(&crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] }, WANTED_HOLD, false);
        assert_eq!(HOLD.load(Ordering::Relaxed), HOLD_MAX, "Left from off wraps to 5");
        crate::wanted::NEVER.store(true, Ordering::Relaxed);
        assert_eq!(set_hold(2), tr("never wanted is on"));
        crate::wanted::NEVER.store(false, Ordering::Relaxed);
        reset();
    }

    #[test]
    fn refill_takes_the_game_maximum() {
        assert_eq!(refill_amount(0x1234, 250), Some(250));
        assert_eq!(refill_amount(0, 250), None, "no ammo type: melee or unarmed");
        assert_eq!(refill_amount(0x1234, 0), None);
        assert_eq!(refill_amount(0x1234, 0xffff_ffff), None, "a negative maximum");
        assert_eq!(refill_amount(0xdead_0000_0000_1234, 0xffff_0000_0000_0009), Some(9), "only the low 32 bits count");
        // no script thread in tests
        assert_eq!(refill_ammo(), tr("no player"));
    }

    #[test]
    fn last_vehicle_seat() {
        assert_eq!(seat_to_take(3, |_| true), Some(DRIVER), "the wheel first");
        assert_eq!(seat_to_take(3, |s| s >= 1), Some(1), "else the first free passenger seat");
        assert_eq!(seat_to_take(0, |s| s == 0), None, "a bike has no passenger seat 0 to fall back on");
        assert_eq!(seat_to_take(3, |_| false), None);
        assert_eq!(seat_to_take(-1, |_| true), Some(DRIVER));
        assert_eq!(into_last_vehicle(), tr("no player"), "no script thread in tests");
    }

    #[test]
    fn speedometer_units() {
        let (v, top, unit, small) = dial_in(0, 100.0, 160.0);
        assert_eq!((v, top, unit), (100.0, 160.0, "km/h"), "both: the old look");
        assert_eq!(small.as_deref(), Some("62 mph"));
        assert_eq!(dial_in(1, 100.0, 160.0), (100.0, 160.0, "km/h", None));
        let (v, top, unit, small) = dial_in(2, 160.934_4, 160.0);
        assert!((v - 100.0).abs() < 0.01 && unit == "mph" && small.is_none());
        assert_eq!(top, 100.0, "a 160 km/h dial ends at 100 mph");
        assert_eq!(dial_in(2, 0.0, 200.0).1, 160.0, "200 km/h is 124 mph: the next dial up");
        assert_eq!(dial_in(2, 0.0, 190.0).1, 120.0);
        assert_eq!(dial_in(2, 0.0, 400.0).1, 250.0);
        assert_eq!(dial_in(2, 500.0, 400.0).1, 250.0, "never past the last dial");
        let _s = serial();
        assert_eq!(units_cmd("mph"), label(SPEED_UNITS));
        assert_eq!(UNITS_K.load(Ordering::Relaxed), 2);
        assert!(to_settings().contains("speedo_units=2"));
        assert!(units_cmd("knots").starts_with("usage"));
        units_cmd("km/h");
        assert_eq!(UNITS_K.load(Ordering::Relaxed), 1);
        reset();
        assert_eq!(slider(SPEED_UNITS), Some((Some(0), UNITS)));
    }

    #[test]
    fn bind_key_names() {
        assert_eq!(key_by_name("F9"), Some(0x78));
        assert_eq!(key_by_name("f12"), Some(0x7b));
        assert_eq!(key_by_name("Numpad7"), Some(0x67));
        assert_eq!(key_by_name("num 3"), Some(0x63));
        assert_eq!(key_by_name("ins"), Some(0x2d));
        assert_eq!(key_by_name("Insert"), Some(0x2d));
        assert_eq!(key_by_name("del"), Some(0x2e));
        assert_eq!(key_by_name("PgDn"), Some(0x22));
        assert_eq!(key_by_name("w"), None, "the game's keys are not offered");
        assert_eq!(key_by_name("F13"), None);
        assert!(BIND_KEYS.iter().all(|k| key_by_name(k.1) == Some(k.0)), "every key by its own name");
        assert_eq!(key_label(0x78), "F9");
    }

    #[test]
    fn bindings_check_conflicts() {
        let own = [0x77, 0x75, 0x68];
        assert!(bind_problem(0x78, "/heal", &own, 0, false).is_none());
        assert_eq!(bind_problem(0x77, "/heal", &own, 0, false), Some(tr("that key is one of the trainer's own keys")), "the menu key");
        assert_eq!(bind_problem(0x68, "/heal", &own, 0, false), Some(tr("that key is one of the trainer's own keys")), "a menu navigation key");
        assert!(bind_problem(0x78, "/", &own, 0, false).is_some(), "no command");
        assert!(bind_problem(0x78, "/bind F10 /heal", &own, 0, false).is_some());
        assert!(bind_problem(0x78, &format!("/{}", "x".repeat(200)), &own, 0, false).is_some());
        assert!(bind_problem(0x78, "/heal", &own, MAX_BINDS, false).is_some(), "full");
        assert!(bind_problem(0x78, "/heal", &own, MAX_BINDS, true).is_none(), "replacing one when full");
        assert!(MENU_NAV.iter().all(|k| BIND_KEYS.iter().any(|b| b.0 == *k)), "the menu keys are refused, not unknown");
        assert_eq!(bind_line("heal"), "/heal");
        assert_eq!(bind_line(" //car  Grotti "), "/car  Grotti");
    }

    #[test]
    fn bindings_save_and_load() {
        let _s = serial();
        lock(&BINDS).clear();
        // the defaults: F8 menu, F6 prompt, F5 first person; the F-keys up from F9 are free
        assert!(bind_cmd("F9 /car Grotti Cheetah").ends_with("/car Grotti Cheetah"), "case kept");
        assert!(bind_cmd("numpad1 heal").ends_with("/heal"));
        assert!(bind_cmd("F8 /heal").contains(tr("that key is one of the trainer's own keys")));
        assert!(bind_cmd("Q /heal").starts_with("usage"));
        assert_eq!(lock(&BINDS).len(), 2);
        bind_cmd("F9 /fix");
        assert_eq!(lock(&BINDS).len(), 2, "binding a key again replaces it");
        let saved = to_settings();
        assert!(saved.contains("bind_61=/heal\n") && saved.contains("bind_78=/fix\n"), "{saved}");
        assert_eq!(list_binds(), "Num1 = /heal\nF9 = /fix");
        reset();
        assert_eq!(lock(&BINDS).len(), 2, "Reset everything keeps the bindings (saved data)");
        assert!(unbind_cmd("f9").ends_with(tr("binding removed")));
        assert!(unbind_cmd("f9").ends_with(tr("nothing bound")));
        from_settings(&|k| saved.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string));
        assert_eq!(*lock(&BINDS), vec![(0x61, "/heal".to_string()), (0x78, "/fix".to_string())], "restored");
        from_settings(&|k| (k == "bind_79").then(|| "/bind F2 /heal".to_string()));
        assert!(lock(&BINDS).is_empty(), "a bad saved binding is dropped");
        assert_eq!(unbind_cmd("all"), tr("{n} bindings removed").replacen("{n}", "0", 1));
        assert_eq!(list_binds(), tr("no key bindings (/bind F9 /heal)"));
    }

    #[test]
    fn spawn_options() {
        assert_eq!(replace_target(0x10, true, None), Some(0x10));
        assert_eq!(replace_target(0x10, true, Some(0x10)), None, "never the car you sit in");
        assert_eq!(replace_target(0x10, false, None), None, "already gone");
        assert_eq!(replace_target(0, true, None), None, "nothing spawned yet");
        assert_eq!(replace_target(0x10, true, Some(0x20)), Some(0x10));
        assert_eq!(replace_after_seat(0x10, true, Some(0x10), true), Some(0x10), "sitting in it, seated in the new one: it goes after");
        assert_eq!(replace_after_seat(0x10, true, Some(0x10), false), None, "not seated in the new one: kept");
        assert_eq!(replace_after_seat(0x10, true, Some(0x20), true), None, "not the car you sit in: replaced before");
        assert_eq!(replace_after_seat(0x10, false, Some(0x10), true), None);
        let _s = serial();
        SPAWN_OPTS.store(0, Ordering::Relaxed);
        spawn_opt_cmd(&["inside"]);
        assert!(spawn_opt(SPAWN_INSIDE) && !spawn_opt(SPAWN_UPGRADED));
        spawn_opt_cmd(&["replace", "on"]);
        spawn_opt_cmd(&["replace", "on"]);
        assert!(spawn_opt(SPAWN_REPLACE), "on stays on");
        spawn_opt_cmd(&["inside", "off"]);
        assert!(!spawn_opt(SPAWN_INSIDE));
        assert!(spawn_opt_cmd(&["wings"]).starts_with("usage"));
        assert!(spawn_opt_cmd(&["replace", "maybe"]).starts_with("usage"));
        assert!(to_settings().contains("spawn_opts=4\n"));
        let saved = to_settings();
        reset();
        assert_eq!(SPAWN_OPTS.load(Ordering::Relaxed), 0, "Reset everything turns them off");
        from_settings(&|k| saved.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string));
        assert!(spawn_opt(SPAWN_REPLACE) && !spawn_opt(SPAWN_INSIDE));
        from_settings(&|k| (k == "spawn_opts").then(|| "255".to_string()));
        assert_eq!(SPAWN_OPTS.load(Ordering::Relaxed), 0b111, "only the three switches");
        reset();
        assert!(!spawn_opt(SEAT), "other rows are not switches");
    }

    #[test]
    fn rows_have_labels_and_help() {
        assert!(IDS.iter().all(|&i| !label(i).is_empty() && !help(i).is_empty()));
        assert_eq!(IDS.len(), END - BASE);
    }
}
