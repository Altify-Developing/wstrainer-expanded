// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras (ids 4369.., worldx.rs dispatch): the single-player features well-known GTA IV /
//! V trainers have and worldsmith lacked (see TRAINER-GAPS.md): auto-flip, weapon loadouts, force
//! field, time scale, get into the nearest vehicle, kill yourself, airstrike gun, snow, lightning,
//! windows, instant stop, car hop. Every command is in natives-gta6-merged.json; most are already
//! used elsewhere in worldsmith. Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` (listed in TRAINER-GAPS.md) so chat aliases can call it.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native, to_v3, v3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// natives (natives-gta6-merged.json; entity = 2 cells, Vector3 = 2 cells)
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const GET_PED_IN_VEHICLE_SEAT: u64 = 0x8F49_AC99_44BF_22DD;
const IS_ENTITY_UPSIDEDOWN: u64 = 0xBE55_26B5_EF62_1C25;
const GET_ENTITY_UPRIGHT_VALUE: u64 = 0xAE9F_3C41_A9C6_7419;
const GET_ENTITY_SPEED: u64 = 0x5ACC_207E_0494_5AEF;
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const SET_VEHICLE_ON_GROUND_PROPERLY: u64 = 0xFE1F_80AD_8D9C_CCDA;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const GET_ENTITY_VELOCITY: u64 = 0x2730_6B56_B7FA_2D4E;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const SET_ENTITY_HEALTH: u64 = 0x7420_54EA_53D8_9812;
const IS_PED_A_PLAYER: u64 = 0x7393_4974_EDAC_B3CB;
const IS_ENTITY_A_MISSION_ENTITY: u64 = 0xB24B_442E_EC7E_6F09;
const IS_PED_SHOOTING: u64 = 0x32F8_0E5E_CB9E_97D7;
const GET_PED_LAST_WEAPON_IMPACT_COORD: u64 = 0x6C87_037D_8038_A882;
const ADD_EXPLOSION: u64 = 0x6256_DACF_8290_A709;
const SET_TIME_SCALE: u64 = 0xAF7A_B7A9_697D_509F;
const SET_SNOW: u64 = 0x6705_1301_5E5C_CC78;
const GET_SNOW_LEVEL: u64 = 0xBE41_E8F6_E1A2_8D8F;
const FORCE_LIGHTNING_FLASH: u64 = 0xAEF0_5F7F_C962_4A4D;
const ROLL_DOWN_WINDOWS: u64 = 0x96BA_A334_B9DD_FC73;
const ROLL_UP_WINDOW: u64 = 0xDA11_EA31_D6B9_4BA3;
const HAS_PED_GOT_WEAPON: u64 = 0x770B_D743_7213_4FD0;
const GET_SELECTED_PED_WEAPON: u64 = 0xA8FE_D254_7BDA_3A0F;
const DRIVER: u64 = 0xffff_ffff; // seat -1

pub const BASE: usize = 4369;
pub const AUTO_FLIP: usize = BASE;
pub const LOADOUT_SLOT: usize = BASE + 1;
pub const LOADOUT_SAVE: usize = BASE + 2;
pub const LOADOUT_LOAD: usize = BASE + 3;
pub const FORCE_FIELD: usize = BASE + 4;
pub const TIME_SCALE: usize = BASE + 5;
pub const INTO_NEAREST: usize = BASE + 6;
pub const KILL_ME: usize = BASE + 7;
pub const AIRSTRIKE: usize = BASE + 8;
pub const SNOW: usize = BASE + 9;
pub const LIGHTNING: usize = BASE + 10;
pub const WINDOWS: usize = BASE + 11;
pub const STOP_CAR: usize = BASE + 12;
pub const CAR_HOP: usize = BASE + 13;
pub const END: usize = BASE + 14;
pub const IDS: [usize; 14] = [AUTO_FLIP, LOADOUT_SLOT, LOADOUT_SAVE, LOADOUT_LOAD, FORCE_FIELD, TIME_SCALE, INTO_NEAREST, KILL_ME, AIRSTRIKE, SNOW, LIGHTNING, WINDOWS, STOP_CAR, CAR_HOP];

/// Switches (bit = row - BASE): AUTO_FLIP, FORCE_FIELD, AIRSTRIKE.
static ON: AtomicU32 = AtomicU32::new(0);
static SLOT_K: AtomicUsize = AtomicUsize::new(0);
static SCALE_K: AtomicUsize = AtomicUsize::new(0);
static SNOW_K: AtomicUsize = AtomicUsize::new(0);
static GAME: Mutex<Option<Game>> = Mutex::new(None);
/// Loadout slot names as last read from the file, for the slot row's label (drawn every menu
/// frame): read once, then again only after a save, a rename or a slot change.
static NAMES: Mutex<Option<Vec<(usize, String)>>> = Mutex::new(None);
/// The longest loadout name kept.
const NAME_MAX: usize = 24;

pub const LOADOUT_SLOTS: usize = 3;
const LOADOUT_FILE: &str = "weapon-loadouts.txt";
/// Time scale steps; 0 is the game's own.
const SCALES: [(f32, &str); 6] = [(1.0, ""), (0.8, "0.8x"), (0.6, "0.6x"), (0.4, "0.4x"), (0.2, "0.2x"), (0.1, "0.1x")];
/// Snow steps; 0 leaves the game's own.
const SNOWS: [(f32, &str); 4] = [(0.0, ""), (0.3, "light"), (0.7, "medium"), (1.0, "heavy")];
const FLIP_AFTER: Duration = Duration::from_millis(1500);
const FIELD_RADIUS: f32 = 8.0;
const FIELD_PUSH: f32 = 18.0;
const FIELD_GAP: Duration = Duration::from_millis(150);
const STRIKE_WAIT: u32 = 30;
const STRIKE_TYPE: u64 = 55; // as Nuke the waypoint
const STRIKE_SCALE: f32 = 2.0;
const STRIKE_DELAYS_MS: [u64; 4] = [300, 600, 900, 1200];
const STRIKE_SPREAD: f32 = 5.0;
const NEAREST_RADIUS: f32 = 30.0;

struct State {
    upside_since: Option<Instant>,
    field_at: Option<Instant>,
    strike_left: u32,
    strike_seen: Option<Option<[f32; 3]>>,
    strikes: Vec<(Instant, [f32; 3])>,
    /// time scale we set (so turning it off puts 1.0 back once)
    scaled: bool,
    /// snow level before we changed it
    snow_was: Option<f32>,
    windows_down: bool,
}
static STATE: Mutex<State> = Mutex::new(State { upside_since: None, field_at: None, strike_left: 0, strike_seen: None, strikes: Vec::new(), scaled: false, snow_was: None, windows_down: false });

fn on(row: usize) -> bool {
    ON.load(Ordering::Relaxed) >> (row - BASE) & 1 == 1
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn yes(id: u64, a: &[u64]) -> bool {
    native(id, a).is_some_and(|r| r[0] & 0xff != 0)
}

fn me() -> Option<[u64; 2]> {
    native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0)
}

fn my_vehicle(me: [u64; 2]) -> Option<[u64; 2]> {
    native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0)
}

fn coords(h: [u64; 2]) -> Option<[f32; 3]> {
    native(GET_ENTITY_COORDS, &[h[0], h[1], 0]).map(|r| to_v3(&r)).filter(|p| p.iter().all(|c| c.is_finite()))
}

fn switch(row: usize) -> String {
    ON.fetch_xor(1 << (row - BASE), Ordering::Relaxed);
    label(row)
}

// ---------- plain functions (menu rows and chat aliases) ----------

/// Auto-flip on / off: a car you drive that lands on its roof or side is put back on its wheels.
pub fn toggle_auto_flip() -> String {
    switch(AUTO_FLIP)
}

/// Force field on / off: people and cars within 8 m are pushed away.
pub fn toggle_force_field(g: &Game) -> String {
    *GAME.lock().unwrap() = Some(*g);
    switch(FORCE_FIELD)
}

/// Airstrike gun on / off: where your bullet lands, explosions follow.
pub fn toggle_airstrike() -> String {
    switch(AIRSTRIKE)
}

/// Time scale by step (0 = game, then 0.8x .. 0.1x).
pub fn set_time_scale(k: usize) -> String {
    SCALE_K.store(k % SCALES.len(), Ordering::Relaxed);
    label(TIME_SCALE)
}

/// Snow by step (0 = game, light, medium, heavy).
pub fn set_snow(k: usize) -> String {
    SNOW_K.store(k % SNOWS.len(), Ordering::Relaxed);
    label(SNOW)
}

/// A lightning flash in the sky.
pub fn lightning() -> String {
    crate::scriptthread::call(|| native(FORCE_LIGHTNING_FLASH, &[]));
    tr("Lightning!").into()
}

/// Kill yourself (the game's death and respawn follow).
pub fn kill_me() -> String {
    let done = crate::scriptthread::call(|| {
        let me = me()?;
        native(SET_ENTITY_HEALTH, &[me[0], me[1], 0, 0, 0, 1, 1])
    })
    .flatten()
    .is_some();
    if done { tr("You died").into() } else { tr("no player").into() }
}

/// Windows of the car you are in: all down, or all up when they were down.
pub fn toggle_windows() -> String {
    let down = !STATE.lock().unwrap().windows_down;
    let ok = crate::scriptthread::call(move || {
        let v = my_vehicle(me()?)?;
        if down {
            native(ROLL_DOWN_WINDOWS, &v);
        } else {
            for i in 0..4 {
                native(ROLL_UP_WINDOW, &[v[0], v[1], i]);
            }
        }
        Some(())
    })
    .flatten()
    .is_some();
    if !ok {
        return tr("get in a car first").into();
    }
    STATE.lock().unwrap().windows_down = down;
    if down { tr("Windows down").into() } else { tr("Windows up").into() }
}

/// The car you are in stops dead.
pub fn stop_car() -> String {
    let ok = crate::scriptthread::call(|| {
        let v = my_vehicle(me()?)?;
        native(SET_VEHICLE_FORWARD_SPEED, &[v[0], v[1], f(0.0), 0]);
        let [a, b] = v3([0.0; 3]);
        native(SET_ENTITY_VELOCITY, &[v[0], v[1], a, b])
    })
    .flatten()
    .is_some();
    if ok { tr("Stopped").into() } else { tr("get in a car first").into() }
}

/// The car you are in hops about 2.5 m up, keeping its speed.
pub fn car_hop() -> String {
    let ok = crate::scriptthread::call(|| {
        let v = my_vehicle(me()?)?;
        let s = to_v3(&native(GET_ENTITY_VELOCITY, &[v[0], v[1], 0])?);
        if !s.iter().all(|c| c.is_finite()) {
            return None;
        }
        let [a, b] = v3([s[0], s[1], s[2].max(0.0) + 7.0]);
        native(SET_ENTITY_VELOCITY, &[v[0], v[1], a, b])
    })
    .flatten()
    .is_some();
    if ok { tr("Hop!").into() } else { tr("get in a car first").into() }
}

/// Put you into the nearest vehicle (30 m): the driver's seat if free, else any free seat.
pub fn into_nearest_vehicle(g: &Game) -> String {
    let Ok(me_ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    let Some(at) = crate::game::world_position(me_ped) else { return tr("no player").into() };
    // the car the mod spawned last, when still there and close (`/car x` then `/getin`), else the nearest
    let last = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
    let close = |v: u64| crate::spawn::is_live_vehicle(g, v) && crate::game::world_position(v).is_some_and(|q| (q[0] - at[0]).hypot(q[1] - at[1]) < NEAREST_RADIUS);
    let Some(v) = Some(last).filter(|&v| v != 0 && close(v)).or_else(|| crate::spawn::nearest_vehicle(g, NEAREST_RADIUS)) else {
        return tr("no vehicle within 30 m").into();
    };
    let base = g.base;
    let mine = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, v);
        h[0] != 0 && me().and_then(my_vehicle) == Some(h)
    });
    match mine {
        None => return tr("no player").into(),
        Some(true) => return tr("you are already in the nearest vehicle").into(),
        Some(false) => {}
    }
    match crate::spawn::seat_ped(g, me_ped, v, false) {
        crate::spawn::Seated::Yes => tr("In the nearest vehicle").into(),
        _ => tr("could not seat you").into(),
    }
}

/// Loadout slot as file line: `<slot> <hex weapon>... [*<hex current>]`.
fn loadout_line(k: usize, owned: &[u32], current: Option<u32>) -> String {
    let mut s = format!("{}", k + 1);
    for w in owned {
        s += &format!(" {w:08x}");
    }
    if let Some(c) = current {
        s += &format!(" *{c:08x}");
    }
    s
}

fn parse_loadout(text: &str, k: usize) -> Option<(Vec<u32>, Option<u32>)> {
    let line = text.lines().find(|l| l.split_whitespace().next() == Some(&(k + 1).to_string()))?;
    let (mut owned, mut cur) = (Vec::new(), None);
    for t in line.split_whitespace().skip(1) {
        match t.strip_prefix('*') {
            Some(c) => cur = u32::from_str_radix(c, 16).ok(),
            None => owned.extend(u32::from_str_radix(t, 16).ok()),
        }
    }
    Some((owned, cur))
}

fn with_loadout(text: &str, k: usize, line: &str) -> String {
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && l.split_whitespace().next() != Some(&(k + 1).to_string())).collect();
    lines.push(line);
    lines.sort();
    lines.join("\n") + "\n"
}

/// A loadout name as typed: control characters dropped, spaces collapsed, at most NAME_MAX
/// characters; None when nothing is left (which clears the name).
fn clean_name(s: &str) -> Option<String> {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(NAME_MAX).collect();
    let s = s.trim_end().to_string();
    (!s.is_empty()).then_some(s)
}

/// Names live in the same file as `name <slot> <text>` lines, which the weapon lines skip.
fn names_in(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.trim_start().splitn(3, ' ');
            if w.next()? != "name" {
                return None;
            }
            let k = w.next()?.trim().parse::<usize>().ok().filter(|k| (1..=LOADOUT_SLOTS).contains(k))?;
            Some((k - 1, clean_name(w.next()?)?))
        })
        .collect()
}

fn with_name(text: &str, k: usize, name: Option<&str>) -> String {
    let mine = |l: &&str| {
        let mut w = l.split_whitespace();
        w.next() == Some("name") && w.next() == Some(&(k + 1).to_string())
    };
    let mut lines: Vec<String> = text.lines().filter(|l| !l.trim().is_empty() && !mine(l)).map(str::to_string).collect();
    if let Some(n) = name {
        lines.push(format!("name {} {n}", k + 1));
    }
    lines.sort();
    if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" }
}

fn read_loadouts() -> Result<String, ()> {
    let Some(path) = crate::log::beside(LOADOUT_FILE) else { return Err(()) };
    match std::fs::read(&path) {
        Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err(()),
    }
}

fn slot_name(k: usize) -> Option<String> {
    let mut c = NAMES.lock().unwrap();
    let all = c.get_or_insert_with(|| read_loadouts().map(|t| names_in(&t)).unwrap_or_default());
    all.iter().find(|x| x.0 == k).map(|x| x.1.clone())
}

fn forget_names() {
    *NAMES.lock().unwrap() = None;
}

/// Gives loadout slot k a name (None or an empty name clears it).
pub fn name_loadout(k: usize, name: &str) -> String {
    let k = k % LOADOUT_SLOTS;
    let name = clean_name(name);
    let Ok(text) = read_loadouts() else { return tr("could not write the file").into() };
    let Some(path) = crate::log::beside(LOADOUT_FILE) else { return tr("could not write the file").into() };
    if std::fs::write(&path, with_name(&text, k, name.as_deref())).is_err() {
        return tr("could not write the file").into();
    }
    forget_names();
    match name {
        Some(n) => format!("{} {}: {n}", tr("Slot"), k + 1),
        None => format!("{} {}: {}", tr("Slot"), k + 1, tr("name cleared")),
    }
}

/// Every slot: its name and how many weapons it holds.
pub fn list_loadouts() -> String {
    let Ok(text) = read_loadouts() else { return tr("could not read the file").into() };
    let names = names_in(&text);
    (0..LOADOUT_SLOTS)
        .map(|k| {
            let name = names.iter().find(|x| x.0 == k).map_or(String::new(), |x| format!(" ({})", x.1));
            match parse_loadout(&text, k) {
                Some((owned, _)) => format!("{} {}{name}: {} {}", tr("Slot"), k + 1, owned.len(), tr("weapons")),
                None => format!("{} {}{name}: {}", tr("Slot"), k + 1, tr("empty")),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn known_weapons() -> Vec<u32> {
    let mut v: Vec<u32> = crate::people::WEAPONS.to_vec();
    v.extend(crate::people::LONG.iter().filter(|w| !crate::people::WEAPONS.contains(w)));
    v
}

/// Save the weapons you carry (of the ones worldsmith knows) and the one in hand to slot k.
pub fn save_loadout(k: usize) -> String {
    let k = k % LOADOUT_SLOTS;
    let all = known_weapons();
    let Some((owned, cur)) = crate::scriptthread::call(move || {
        let me = me()?;
        let owned: Vec<u32> = all.into_iter().filter(|&w| yes(HAS_PED_GOT_WEAPON, &[me[0], me[1], u64::from(w), 0xffff_ffff, 0])).collect();
        // only a known weapon you carry (not bare hands), which loading takes in hand again
        let cur = native(GET_SELECTED_PED_WEAPON, &me).map(|r| r[0] as u32).filter(|w| owned.contains(w));
        Some((owned, cur))
    })
    .flatten() else { return tr("no player").into() };
    let Some(path) = crate::log::beside(LOADOUT_FILE) else { return tr("could not write the file").into() };
    let Ok(text) = read_loadouts() else { return tr("could not write the file").into() };
    let line = loadout_line(k, &owned, cur);
    if std::fs::write(&path, with_loadout(&text, k, &line)).is_err() {
        return tr("could not write the file").into();
    }
    forget_names();
    crate::log!("trainerx: loadout {line}");
    format!("{} {}: {} {}", tr("Saved to slot"), k + 1, owned.len(), tr("weapons"))
}

/// Only weapons the trainer knows go to the game: a hand-edited or damaged file can name any
/// hash. Unknown ones (and repeats) are dropped; the count of dropped ones is returned.
fn known_only(owned: &[u32], cur: Option<u32>, known: &[u32]) -> (Vec<u32>, Option<u32>, usize) {
    let mut keep: Vec<u32> = Vec::new();
    let mut bad = 0;
    for &w in owned {
        if !known.contains(&w) {
            bad += 1;
        } else if !keep.contains(&w) {
            keep.push(w);
        }
    }
    let cur = match cur {
        Some(c) if !known.contains(&c) => {
            bad += usize::from(!owned.contains(&c));
            None
        }
        c => c,
    };
    (keep, cur, bad)
}

/// Give back the weapons saved in slot k (missing ones only) and take the saved one in hand.
pub fn load_loadout(g: &Game, k: usize) -> String {
    let k = k % LOADOUT_SLOTS;
    let text = crate::log::beside(LOADOUT_FILE).and_then(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let Some((owned, cur)) = parse_loadout(&text, k) else { return format!("{} {} {}", tr("Slot"), k + 1, tr("is empty")) };
    let (owned, cur, bad) = known_only(&owned, cur, &known_weapons());
    if bad > 0 {
        crate::log!("trainerx: loadout slot {}: {bad} weapon hash(es) not in the trainer's weapon list skipped", k + 1);
    }
    let skipped = if bad > 0 { tr(", {n} skipped or failed (see log)").replacen("{n}", &bad.to_string(), 1) } else { String::new() };
    let mut given = 0;
    for w in owned.iter().copied() {
        let has = crate::scriptthread::call(move || me().map(|me| yes(HAS_PED_GOT_WEAPON, &[me[0], me[1], u64::from(w), 0xffff_ffff, 0]))).flatten().unwrap_or(true);
        if !has {
            given += usize::from(crate::people::give_one(g, w, 0, 2 << 32).is_some_and(|r| r != 0));
        }
    }
    if let Some(c) = cur {
        crate::people::equip(c);
    }
    format!("{} {}: {} {}, {given} {}{skipped}", tr("Slot"), k + 1, owned.len(), tr("weapons"), tr("given"))
}

// ---------- menu glue ----------

pub fn label(i: usize) -> String {
    let sw = |name: &str| format!("{}: {}", name, crate::worldx::on_off(on(i)));
    match i {
        AUTO_FLIP => sw(tr("Auto-flip")),
        LOADOUT_SLOT => {
            let k = SLOT_K.load(Ordering::Relaxed);
            match slot_name(k) {
                Some(n) => format!("{}: {} ({n})", tr("Weapon loadout slot"), k + 1),
                None => format!("{}: {}", tr("Weapon loadout slot"), k + 1),
            }
        }
        LOADOUT_SAVE => tr("Save my weapons to the loadout slot").into(),
        LOADOUT_LOAD => tr("Give me the loadout in the slot").into(),
        FORCE_FIELD => sw(tr("Force field")),
        TIME_SCALE => {
            let k = SCALE_K.load(Ordering::Relaxed);
            format!("{}: {}", tr("Time scale"), if k == 0 { tr("game") } else { SCALES[k].1 })
        }
        INTO_NEAREST => tr("Get into the nearest vehicle").into(),
        KILL_ME => tr("Kill yourself").into(),
        AIRSTRIKE => sw(tr("Airstrike gun")),
        SNOW => {
            let k = SNOW_K.load(Ordering::Relaxed);
            format!("{}: {}", tr("Snow"), if k == 0 { tr("game") } else { tr(SNOWS[k].1) })
        }
        LIGHTNING => tr("Lightning flash").into(),
        WINDOWS => tr("Windows down / up").into(),
        STOP_CAR => tr("Stop the car dead").into(),
        CAR_HOP => tr("Car hop").into(),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        AUTO_FLIP => tr("A car you drive that lands on its roof or side is put back on its wheels after 1.5 s (experimental)"),
        LOADOUT_SLOT => tr("Left / Right: loadout slot 1 to 3 (weapon-loadouts.txt beside the mod); /loadout name <n> <text> names one"),
        LOADOUT_SAVE => tr("Saves the weapons you carry and the one in hand to the slot"),
        LOADOUT_LOAD => tr("Gives back the weapons saved in the slot and takes the saved one in hand (experimental)"),
        FORCE_FIELD => tr("People and cars within 8 m are pushed away; not mission characters (experimental)"),
        TIME_SCALE => tr("Left / Right: how fast the whole game runs, game to 0.1x (Slow motion takes over while on)"),
        INTO_NEAREST => tr("Puts you in the closest vehicle within 30 m: the driver's seat if free, else any free seat"),
        KILL_ME => tr("You die; the game respawns you as usual"),
        AIRSTRIKE => tr("Where your bullet lands, four explosions follow (experimental)"),
        SNOW => tr("Left / Right: snow on the ground and in the air, game to heavy (experimental; may do nothing)"),
        LIGHTNING => tr("A lightning flash in the sky"),
        WINDOWS => tr("All windows of the car you are in go down, or back up"),
        STOP_CAR => tr("The car you are in stops at once"),
        CAR_HOP => tr("The car you are in jumps about 2.5 m"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        LOADOUT_SLOT => Some((Some(SLOT_K.load(Ordering::Relaxed)), LOADOUT_SLOTS)),
        TIME_SCALE => Some((Some(SCALE_K.load(Ordering::Relaxed)), SCALES.len())),
        SNOW => Some((Some(SNOW_K.load(Ordering::Relaxed)), SNOWS.len())),
        _ => None,
    }
}

fn step(a: &AtomicUsize, n: usize, fwd: bool) -> usize {
    let k = (a.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
    a.store(k, Ordering::Relaxed);
    k
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        LOADOUT_SLOT => {
            step(&SLOT_K, LOADOUT_SLOTS, fwd);
            forget_names();
            label(i)
        }
        TIME_SCALE => set_time_scale(step(&SCALE_K, SCALES.len(), fwd)),
        SNOW => set_snow(step(&SNOW_K, SNOWS.len(), fwd)),
        _ if !fwd => String::new(),
        AUTO_FLIP => toggle_auto_flip(),
        FORCE_FIELD => toggle_force_field(g),
        AIRSTRIKE => toggle_airstrike(),
        LOADOUT_SAVE => save_loadout(SLOT_K.load(Ordering::Relaxed)),
        LOADOUT_LOAD => load_loadout(g, SLOT_K.load(Ordering::Relaxed)),
        INTO_NEAREST => into_nearest_vehicle(g),
        KILL_ME => kill_me(),
        LIGHTNING => lightning(),
        WINDOWS => toggle_windows(),
        STOP_CAR => stop_car(),
        CAR_HOP => car_hop(),
        _ => String::new(),
    }
}

/// Menu > Reset everything: all off; the next script frame puts back time scale and snow.
pub fn reset() {
    ON.store(0, Ordering::Relaxed);
    SCALE_K.store(0, Ordering::Relaxed);
    SNOW_K.store(0, Ordering::Relaxed);
    // airstrike explosions still queued would go off after the reset
    let mut s = STATE.lock().unwrap();
    s.strikes.clear();
    (s.strike_left, s.strike_seen) = (0, None);
}

/// Unload: put back time scale and snow now.
pub fn shutdown() {
    reset();
    let s = STATE.lock().unwrap();
    if !s.scaled && s.snow_was.is_none() {
        return;
    }
    drop(s);
    crate::scriptthread::call(restore);
}

fn restore() {
    let mut s = STATE.lock().unwrap();
    if std::mem::take(&mut s.scaled) && !crate::toggles::is_on(crate::toggles::SLOWMO) {
        native(SET_TIME_SCALE, &[f(1.0)]);
    }
    if let Some(w) = s.snow_was.take() {
        native(SET_SNOW, &[f(w)]);
    }
}

/// Every script frame (worldx::frame).
pub fn frame() {
    let bits = ON.load(Ordering::Relaxed);
    let (scale_k, snow_k) = (SCALE_K.load(Ordering::Relaxed), SNOW_K.load(Ordering::Relaxed));
    {
        let s = STATE.lock().unwrap();
        if bits == 0 && scale_k == 0 && snow_k == 0 && !s.scaled && s.snow_was.is_none() && s.strikes.is_empty() {
            return;
        }
    }

    // time scale (Slow motion owns it while on)
    if scale_k != 0 && !crate::toggles::is_on(crate::toggles::SLOWMO) {
        native(SET_TIME_SCALE, &[f(SCALES[scale_k].0)]);
        STATE.lock().unwrap().scaled = true;
    } else if scale_k == 0 && STATE.lock().unwrap().scaled {
        restore_scale();
    }

    // snow
    if snow_k != 0 {
        let mut s = STATE.lock().unwrap();
        if s.snow_was.is_none() {
            s.snow_was = Some(native(GET_SNOW_LEVEL, &[]).map(|r| f32::from_bits(r[0] as u32)).filter(|x| x.is_finite()).unwrap_or(0.0));
        }
        native(SET_SNOW, &[f(SNOWS[snow_k].0)]);
    } else if let Some(w) = STATE.lock().unwrap().snow_was.take() {
        native(SET_SNOW, &[f(w)]);
    }

    let Some(me) = me() else { return };
    if on(AUTO_FLIP) {
        auto_flip(me);
    }
    if on(FORCE_FIELD) {
        force_field(me);
    }
    airstrike(me, on(AIRSTRIKE));
}

fn restore_scale() {
    STATE.lock().unwrap().scaled = false;
    if !crate::toggles::is_on(crate::toggles::SLOWMO) {
        native(SET_TIME_SCALE, &[f(1.0)]);
    }
}

fn auto_flip(me: [u64; 2]) {
    let Some(v) = my_vehicle(me).filter(|v| native(GET_PED_IN_VEHICLE_SEAT, &[v[0], v[1], DRIVER, 0]).is_some_and(|r| [r[0], r[1]] == me)) else {
        STATE.lock().unwrap().upside_since = None;
        return;
    };
    let upright = native(GET_ENTITY_UPRIGHT_VALUE, &v).map_or(1.0, |r| f32::from_bits(r[0] as u32));
    let speed = native(GET_ENTITY_SPEED, &v).map_or(0.0, |r| f32::from_bits(r[0] as u32));
    let over = yes(IS_ENTITY_UPSIDEDOWN, &v) || upright < 0.3;
    let mut s = STATE.lock().unwrap();
    if !over || speed > 3.0 {
        s.upside_since = None;
        return;
    }
    let since = *s.upside_since.get_or_insert_with(Instant::now);
    if since.elapsed() < FLIP_AFTER {
        return;
    }
    s.upside_since = None;
    drop(s);
    // keep the heading, zero pitch and roll (as Vehicle tuning > Flip upright)
    if let Some(r) = native(GET_ENTITY_ROTATION, &[v[0], v[1], 2]) {
        native(SET_ENTITY_ROTATION, &[v[0], v[1], 0, r[1] & 0xffff_ffff, 2, 1]);
    }
    native(SET_VEHICLE_ON_GROUND_PROPERLY, &[v[0], v[1], 0, 0, 0]);
    crate::log!("trainerx: auto-flip");
}

fn force_field(me: [u64; 2]) {
    {
        let mut s = STATE.lock().unwrap();
        if s.field_at.is_some_and(|t| t.elapsed() < FIELD_GAP) {
            return;
        }
        s.field_at = Some(Instant::now());
    }
    let Some(g) = *GAME.lock().unwrap() else { return };
    let Ok(me_ptr) = crate::game::player_ped(&g) else { return };
    let Some(at) = coords(me) else { return };
    let mine = my_vehicle(me);
    let mut ents: Vec<[u64; 2]> = crate::people::peds_near(&g, me_ptr, at, FIELD_RADIUS).into_iter().map(|e| crate::scriptthread::handle_of(g.base, e)).collect();
    ents.extend(crate::spawn::vehicles_near(&g, [at[0], at[1]], FIELD_RADIUS).into_iter().map(|e| crate::scriptthread::handle_of(g.base, e)));
    let guards = crate::people::guards();
    for h in ents {
        if h[0] == 0 || h == me || Some(h) == mine || guards.contains(&h) || !yes(DOES_ENTITY_EXIST, &h) || yes(IS_ENTITY_A_MISSION_ENTITY, &h) {
            continue;
        }
        if yes(IS_PED_A_PLAYER, &h) {
            continue;
        }
        let Some(p) = coords(h) else { continue };
        let d = [p[0] - at[0], p[1] - at[1]];
        let n = d[0].hypot(d[1]).max(0.5);
        if n > FIELD_RADIUS {
            continue;
        }
        let [a, b] = v3([d[0] / n * FIELD_PUSH, d[1] / n * FIELD_PUSH, 4.0]);
        native(SET_ENTITY_VELOCITY, &[h[0], h[1], a, b]);
    }
}

/// Spots around an impact: the hit itself, then three around it.
fn strike_spots(at: [f32; 3]) -> [[f32; 3]; 4] {
    let r = STRIKE_SPREAD;
    [at, [at[0] + r, at[1], at[2]], [at[0] - r * 0.5, at[1] + r * 0.87, at[2]], [at[0] - r * 0.5, at[1] - r * 0.87, at[2]]]
}

fn airstrike(me: [u64; 2], armed: bool) {
    let now = Instant::now();
    // due explosions (also after the switch goes off)
    let due: Vec<[f32; 3]> = {
        let mut s = STATE.lock().unwrap();
        let (due, later): (Vec<_>, Vec<_>) = s.strikes.drain(..).partition(|x| x.0 <= now);
        s.strikes = later;
        due.into_iter().map(|x| x.1).collect()
    };
    for p in due {
        let w = v3(p);
        native(ADD_EXPLOSION, &[w[0], w[1], STRIKE_TYPE, f(STRIKE_SCALE), 1, 0, f(0.5)]);
    }
    if !armed {
        let mut s = STATE.lock().unwrap();
        (s.strike_left, s.strike_seen) = (0, None);
        return;
    }
    // as the teleport gun: wait for this shot's impact to differ from the one seen before
    let shooting = yes(IS_PED_SHOOTING, &me);
    let mut buf = [0u64; 2];
    let impact = yes(GET_PED_LAST_WEAPON_IMPACT_COORD, &[me[0], me[1], buf.as_mut_ptr() as u64]).then(|| to_v3(&buf)).filter(|p| p.iter().all(|c| c.is_finite()) && p.iter().any(|c| *c != 0.0));
    let mut s = STATE.lock().unwrap();
    if shooting && s.strike_left == 0 {
        s.strike_left = STRIKE_WAIT;
    }
    let fresh = s.strike_left > 0 && s.strike_seen.is_some_and(|seen| seen != impact);
    s.strike_seen = Some(impact);
    s.strike_left = if fresh { 0 } else { s.strike_left.saturating_sub(1) };
    if let Some(at) = impact.filter(|_| fresh) {
        for (p, ms) in strike_spots(at).into_iter().zip(STRIKE_DELAYS_MS) {
            s.strikes.push((now + Duration::from_millis(ms), p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loadout_gives_only_known_weapons() {
        let known = [0x10, 0x20, 0x30];
        assert_eq!(known_only(&[0x10, 0xdead, 0x20, 0x10], Some(0x20), &known), (vec![0x10, 0x20], Some(0x20), 1));
        assert_eq!(known_only(&[0x10], Some(0xbeef), &known), (vec![0x10], None, 1), "an unknown weapon in hand is not taken");
        assert_eq!(known_only(&[0xbeef], Some(0xbeef), &known), (vec![], None, 1), "counted once");
        assert_eq!(known_only(&[], None, &known), (vec![], None, 0));
        let real = known_weapons();
        assert!(!real.is_empty());
        assert_eq!(known_only(&real, real.first().copied(), &real).2, 0);
    }

    #[test]
    fn loadout_lines_round_trip() {
        let line = loadout_line(1, &[0x6390_0E61, 0xB371_B958], Some(0xB371_B958));
        assert_eq!(line, "2 63900e61 b371b958 *b371b958");
        let text = with_loadout("1 aa\n2 bb\n", 1, &line);
        assert_eq!(text, "1 aa\n2 63900e61 b371b958 *b371b958\n");
        assert_eq!(parse_loadout(&text, 1), Some((vec![0x6390_0E61, 0xB371_B958], Some(0xB371_B958))));
        assert_eq!(parse_loadout(&text, 0), Some((vec![0xaa], None)));
        assert_eq!(parse_loadout(&text, 2), None);
    }

    #[test]
    fn loadout_file_tolerates_hand_edits() {
        // empty file, blank lines, Windows line ends, junk tokens and a bare slot number
        assert_eq!(parse_loadout("", 0), None);
        assert_eq!(parse_loadout("\n\n", 0), None);
        assert_eq!(parse_loadout("1 aa zz *qq bb\r\n", 0), Some((vec![0xaa, 0xbb], None)), "bad tokens are skipped");
        assert_eq!(parse_loadout("1\n", 0), Some((vec![], None)), "a slot with nothing saved");
        assert_eq!(parse_loadout("  2   0000000a  *0000000b ", 1), Some((vec![0xa], Some(0xb))));
        assert_eq!(parse_loadout("10 aa\n", 0), None, "slot 10 is not slot 1");
        assert_eq!(parse_loadout("1 100000000\n", 0), Some((vec![], None)), "a hash too big for 32 bits is dropped");
        // saving drops blank lines and the old line of that slot, keeps the others in order
        assert_eq!(with_loadout("\n3 cc\r\n1 aa\n", 0, "1 dd"), "1 dd\n3 cc\n");
        assert_eq!(with_loadout("", 2, &loadout_line(2, &[], None)), "3\n");
        // the slot row and saving wrap to the 3 slots
        assert_eq!(loadout_line(0, &[1], None), "1 00000001");
    }

    #[test]
    fn loadout_names_live_beside_the_weapons() {
        let text = with_loadout("", 0, "1 aa bb");
        let text = with_name(&text, 0, Some("Night run"));
        assert_eq!(text, "1 aa bb\nname 1 Night run\n");
        assert_eq!(parse_loadout(&text, 0), Some((vec![0xaa, 0xbb], None)), "the weapons still read");
        assert_eq!(names_in(&text), [(0, "Night run".to_string())]);
        // saving weapons over the slot keeps its name; renaming keeps the weapons
        let text = with_loadout(&text, 0, "1 cc");
        assert_eq!(names_in(&text), [(0, "Night run".to_string())]);
        let text = with_name(&text, 0, Some("Day"));
        assert_eq!(text, "1 cc\nname 1 Day\n");
        let text = with_name(&text, 2, Some("Boat"));
        assert_eq!(names_in(&text), [(0, "Day".to_string()), (2, "Boat".to_string())]);
        assert_eq!(with_name(&text, 0, None), "1 cc\nname 3 Boat\n", "clearing one name");
        assert_eq!(with_name("", 1, None), "");
        // hand edits: a bad slot number or an empty name is skipped
        assert!(names_in("name 4 x\nname 0 y\nname 1   \nname x z\n").is_empty());
        assert_eq!(names_in("name 2 a\tb\r\n"), [(1, "a b".to_string())]);
    }

    #[test]
    fn loadout_names_are_cleaned() {
        assert_eq!(clean_name("  Night   run "), Some("Night run".into()));
        assert_eq!(clean_name("a\nb"), Some("a b".into()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(40)).map(|s| s.chars().count()), Some(NAME_MAX));
        assert_eq!(clean_name("Ночь"), Some("Ночь".into()), "any language");
    }

    #[test]
    fn airstrike_spots_ring_the_hit() {
        let at = [100.0, -50.0, 10.0];
        let s = strike_spots(at);
        assert_eq!(s[0], at, "the hit itself first");
        for p in &s[1..] {
            let d = (p[0] - at[0]).hypot(p[1] - at[1]);
            assert!((d - STRIKE_SPREAD).abs() < 0.05 && p[2] == at[2], "{p:?}");
        }
        assert!(STRIKE_DELAYS_MS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn rows_switch_and_reset() {
        assert!(toggle_auto_flip().ends_with(crate::worldx::on_off(true)));
        assert!(on(AUTO_FLIP) && !on(FORCE_FIELD));
        set_time_scale(3);
        assert_eq!(slider(TIME_SCALE), Some((Some(3), SCALES.len())));
        set_snow(SNOWS.len() + 1);
        assert_eq!(SNOW_K.load(Ordering::Relaxed), 1);
        STATE.lock().unwrap().strikes.push((Instant::now() + Duration::from_secs(1), [1.0, 2.0, 3.0]));
        reset();
        assert!(STATE.lock().unwrap().strikes.is_empty(), "no queued airstrike goes off after Reset everything");
        assert_eq!(ON.load(Ordering::Relaxed), 0);
        assert_eq!(SCALE_K.load(Ordering::Relaxed), 0);
        assert!(IDS.iter().all(|&i| !label(i).is_empty() && !help(i).is_empty()));
        assert_eq!(strike_spots([0.0; 3]).len(), STRIKE_DELAYS_MS.len());
    }
}
