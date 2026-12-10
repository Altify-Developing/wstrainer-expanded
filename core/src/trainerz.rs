// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 3 (ids 4400..4440, its own block; menu.rs dispatch): the open gaps of
//! TRAINER-GAPS.md that build on commands worldsmith already calls elsewhere: seat switch, each
//! door on its own.
//! Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` so chat commands can call it.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicUsize, Ordering};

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
/// Seat -1 (the driver's) as the natives take it.
const DRIVER: i32 = -1;
/// No vehicle has more seats than this; a bad read is clamped to it.
const MAX_PASSENGERS: i32 = 15;

pub const BASE: usize = 4400;
pub const SEAT: usize = BASE;
/// Door picker (slider) and the row that opens or shuts the picked door.
pub const DOOR: usize = BASE + 1;
pub const DOOR_GO: usize = BASE + 2;
pub const END: usize = BASE + 3;
pub const IDS: [usize; 3] = [SEAT, DOOR, DOOR_GO];

/// Door indices as the natives number them: front left, front right, rear left, rear right,
/// hood, trunk.
const DOORS: usize = 6;
/// A door open wider than this counts as open (car.rs uses the same).
const OPEN_RATIO: f32 = 0.1;
static DOOR_K: AtomicUsize = AtomicUsize::new(0);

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
}

/// Move to the next free seat (None) or to a given one (-1 driver, 0.. passengers).
pub fn switch_seat(want: Option<i32>) -> String {
    let r = crate::scriptthread::call(move || {
        let Some(me) = me() else { return Seat::NoPlayer };
        let Some(v) = my_vehicle(me) else { return Seat::NoCar };
        let n = int(GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS, &v).clamp(0, MAX_PASSENGERS);
        let cur = int(GET_SEAT_PED_IS_USING, &me);
        let free = |s: i32| yes(IS_VEHICLE_SEAT_FREE, &[v[0], v[1], seat_arg(s)]);
        let to = match want {
            None => match next_seat(cur, n, free) {
                Some(s) => s,
                None => return Seat::NoFree,
            },
            Some(s) if s < DRIVER || s >= n => return Seat::NoSuch(n),
            Some(s) if s == cur => return Seat::Already,
            Some(s) if !free(s) => return Seat::Taken(s),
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
            for i in (0..DOORS).filter(|i| back >> i & 1 == 1) {
                native(SET_VEHICLE_DOOR_OPEN, &[v[0], v[1], i as u64, 0, 1]);
            }
            Some(false)
        } else {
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

// ---------- menu glue ----------

pub fn label(i: usize) -> String {
    match i {
        SEAT => tr("Move to the next free seat").into(),
        DOOR => format!("{}: {}", tr("Door"), door_name(DOOR_K.load(Ordering::Relaxed))),
        DOOR_GO => tr("Open / shut that door").into(),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        SEAT => tr("Moves you to the next free seat of the vehicle you are in; a car you leave the wheel of rolls on (/seat)"),
        DOOR => tr("Left / Right: the door the next row opens or shuts: front left, front right, rear left, rear right, hood, trunk"),
        DOOR_GO => tr("Opens the picked door of the car you are in, or shuts it when open (/door)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        DOOR => Some((Some(DOOR_K.load(Ordering::Relaxed) % DOORS), DOORS)),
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
        _ if !fwd => String::new(),
        SEAT => switch_seat(None),
        DOOR_GO => toggle_door(DOOR_K.load(Ordering::Relaxed)),
        _ => String::new(),
    }
}

/// Menu > Reset everything: the pickers back to their first value.
pub fn reset() {
    DOOR_K.store(0, Ordering::Relaxed);
}

/// Unload.
pub fn shutdown() {
    reset();
}

/// Worker tick (worldx::tick).
pub fn tick(_g: &Game) {}

/// Every script frame (worldx::frame).
pub fn frame() {}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn rows_have_labels_and_help() {
        assert!(IDS.iter().all(|&i| !label(i).is_empty() && !help(i).is_empty()));
        assert_eq!(IDS.len(), END - BASE);
    }
}
