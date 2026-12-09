// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy)]
pub struct Num {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub unit: &'static str,
    pub default: f32,
    pub tested: (f32, f32),
    pub limits: (f32, f32),
    pub whole: bool,
    pub step: f32,
    pub game: bool,
    pub signed: bool,
    pub note: fn(usize) -> String,
    pub id: usize,
    pub get: fn(usize) -> Option<f32>,
    pub set: fn(&Game, usize, Option<f32>) -> Result<(), String>,
}

pub struct F32(AtomicU32);
impl F32 {
    pub const fn new(v: f32) -> Self {
        F32(AtomicU32::new(v.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn put(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

pub const FLY: usize = 0;
pub const ESP_RANGE: usize = 1;
pub const GAME_SPEED: usize = 2;
pub const JIGGLE: usize = 3;
pub const WEAPONS: usize = 6;
pub const TUNING: usize = 12;
pub const VEHICLE: usize = 14;
pub const MUSIC: usize = 16;
pub const FLY_CAR: usize = 17;
pub const SKY: usize = 22;
pub const PEOPLE: usize = 30;
pub const HOSTILE: usize = 32;
pub const CHAOS: usize = 35;
pub const MENU_SPEED: usize = 39;
pub const TRAIN_REACH: usize = 40;

const fn plain(key: &'static str, label: &'static str, hint: &'static str, unit: &'static str, default: f32, tested: (f32, f32), limits: (f32, f32), whole: bool, step: f32, id: usize) -> Num {
    Num {
        key,
        label,
        hint,
        unit,
        default,
        tested,
        limits,
        whole,
        step,
        game: false,
        signed: false,
        note: |_| String::new(),
        id,
        get: |k| Some(plain_value(k).get()),
        set: |_, k, v| {
            plain_value(k).put(v.unwrap_or(BUILTIN[PEOPLE + k].default));
            Ok(())
        },
    }
}

fn plain_value(k: usize) -> &'static F32 {
    use crate::world::*;
    [&crate::npcs::RADIUS, &crate::npcs::MAX, &HOSTILE_RADIUS, &HOSTILE_MAX, &DIE_RADIUS, &CHAOS_RADIUS, &CHAOS_GAP, &CHAOS_MAX, &CHAOS_AHEAD][k]
}

const fn weapon(key: &'static str, label: &'static str, hint: &'static str, unit: &'static str, default: f32, tested: (f32, f32), limits: (f32, f32), whole: bool, step: f32, id: usize) -> Num {
    Num {
        key,
        label,
        hint,
        unit,
        default,
        tested,
        limits,
        whole,
        step,
        game: false,
        signed: false,
        note: |_| String::new(),
        id,
        get: |k| Some(weapon_value(k).get()),
        set: |_, k, v| {
            weapon_value(k).put(v.unwrap_or(BUILTIN[WEAPONS + k].default));
            Ok(())
        },
    }
}

fn weapon_value(k: usize) -> &'static F32 {
    use crate::weapons::*;
    [&ROUNDS, &REACH, &NUKE_SIZE, &NUKE_GAP, &FUN_GAP, &FUN_NEAR][k]
}

const fn jiggle(key: &'static str, label: &'static str, hint: &'static str, tested: f32, id: usize) -> Num {
    Num {
        key,
        label,
        hint,
        unit: "x",
        default: 1.0,
        tested: (0.0, tested),
        limits: (0.0, 50.0),
        whole: false,
        step: 0.1,
        game: true,
        signed: false,
        note: |_| String::new(),
        id,
        get: |k| Some(crate::jiggle::tune(k)),
        set: |g, k, v| {
            crate::jiggle::set_tune(g, k, v.unwrap_or(1.0));
            Ok(())
        },
    }
}

pub const BUILTIN: [Num; 41] = [
    Num {
        key: "fly",
        label: "Noclip / fly speed",
        hint: "How fast noclip, fly and the free camera move (Shift: three times).",
        unit: " m/s",
        default: 12.0,
        tested: (2.0, 90.0),
        limits: (0.1, 10_000.0),
        whole: false,
        step: 1.0,
        game: false,
        signed: false,
        note: |_| String::new(),
        id: 0,
        get: |_| Some(crate::toggles::FLY_MPS.get()),
        set: |_, _, v| {
            crate::toggles::FLY_MPS.put(v.unwrap_or(BUILTIN[FLY].default));
            Ok(())
        },
    },
    Num {
        key: "esp_range",
        label: "ESP range",
        hint: "How far ESP looks.",
        unit: " m",
        default: 100.0,
        tested: (50.0, 400.0),
        limits: (1.0, 100_000.0),
        whole: true,
        step: 10.0,
        game: false,
        signed: false,
        note: |_| String::new(),
        id: 0,
        get: |_| Some(crate::esp::RANGE.get()),
        set: |_, _, v| {
            crate::esp::RANGE.put(v.unwrap_or(BUILTIN[ESP_RANGE].default));
            Ok(())
        },
    },
    Num {
        key: "",
        label: "Game speed",
        hint: "How fast the world runs, held until you put the game's back; the game can only be slowed.",
        unit: "%",
        default: 100.0,
        tested: (5.0, 100.0),
        limits: (1.0, 100.0),
        whole: true,
        step: 5.0,
        game: true,
        signed: false,
        note: |_| String::new(),
        id: 0,
        get: |_| crate::speed::percent(),
        set: |_, _, v| {
            crate::speed::set(v);
            Ok(())
        },
    },
    jiggle("jiggle_chest", "Chest jiggle amount", "How strongly the chest follows the game's own soft-body motion: 0 still, 1 the game's, 3 the usual top.", 3.0, 0),
    jiggle("jiggle_butt", "Butt jiggle amount", "How strongly the butt follows the game's own soft-body motion: 0 still, 1 the game's, 2 the usual top.", 2.0, 1),
    jiggle("jiggle_side", "Butt side to side", "How much of the butt's motion goes sideways: 1 the game's; the presets above Game raise it.", 3.0, 2),
    weapon("weapon_rounds", "Rounds per weapon", "Rounds a picked or given-back weapon comes with (the game caps it at the weapon's maximum).", "", 250.0, (1.0, 9999.0), (1.0, 100_000.0), true, 50.0, 0),
    weapon("shot_reach", "Shot reach", "How far the teleport, nuke and fun guns find what a shot hits.", " m", 250.0, (50.0, 1000.0), (1.0, 5000.0), true, 25.0, 1),
    weapon("nuke_size", "Nuke size", "How wide a nuke bullet's blast ring spreads: 1 medium, 0.7 small, 1.5 large, 2.2 huge.", "x", 1.0, (0.5, 2.2), (0.05, 10.0), false, 0.1, 2),
    weapon("nuke_gap", "Nuke bullets: gap", "At most one nuke per this many seconds; shots in between do nothing more.", " s", 1.5, (0.5, 5.0), (0.0, 60.0), false, 0.5, 3),
    weapon("fun_gap", "Fun guns: gap", "At most one fun gun effect per this many seconds.", " s", 0.25, (0.1, 2.0), (0.0, 60.0), false, 0.05, 4),
    weapon("fun_near", "Fun guns: not within", "A hit closer to you than this starts nothing.", " m", 6.0, (2.0, 20.0), (0.0, 1000.0), true, 1.0, 5),
    tuning("Top speed boost", "Top speed and pull of the vehicle you sit in, the game's own command: 100 doubles them, -99 barely moves; the game keeps it on this vehicle.", "%", (-50.0, 100.0), (-99.0, 100.0), true, 5.0, 0, 0.0),
    tuning("Power boost", "Extra engine power of the vehicle you sit in, the game's own command (0 = none); the game keeps it on this vehicle.", "x", (1.0, 2.0), (0.0, 10.0), false, 0.1, 1, 1.0),
    vehicle("air_height", "Air spawn height", "How high above you Spawn aircraft in the air puts a plane or helicopter.", " m", 150.0, (50.0, 600.0), (10.0, 2000.0), 25.0, 0),
    vehicle("getin_reach", "Get in: reach", "How far Get into the nearest vehicle looks.", " m", 30.0, (5.0, 100.0), (1.0, 500.0), 5.0, 1),
    Num {
        key: "music_volume",
        label: "Music volume",
        hint: "How loud My music plays: 100% is the file's own level.",
        unit: "%",
        default: 100.0,
        tested: (0.0, 100.0),
        limits: (0.0, 100.0),
        whole: true,
        step: 10.0,
        game: false,
        signed: false,
        note: |_| String::new(),
        id: 0,
        get: |_| Some(crate::music::VOLUME.get()),
        set: |_, _, v| {
            crate::music::VOLUME.put(v.unwrap_or(100.0));
            crate::music::volume_changed();
            Ok(())
        },
    },
    flying("flycar_takeoff", "Flying car: take-off speed", "How fast the car must go before it can lift off (65 km/h). Only the default is tried.", " m/s", 18.0, (10.0, 40.0), (1.0, 200.0), 1.0, 0),
    flying("flycar_cruise", "Flying car: cruise speed", "The speed the throttle pulls the car up to in the air; above it the air slows it. Only the default is tried.", " m/s", 65.0, (30.0, 120.0), (5.0, 500.0), 5.0, 1),
    flying("flycar_thrust", "Flying car: thrust", "How quickly the throttle adds speed in the air (and the brake takes it). Only the default is tried.", " m/s²", 7.0, (2.0, 20.0), (0.1, 100.0), 1.0, 2),
    flying("flycar_bank", "Flying car: bank angle", "How far the car leans into a turn at full stick. Only the default is tried.", "°", 65.0, (20.0, 80.0), (5.0, 89.0), 5.0, 3),
    flying("flycar_climb", "Flying car: climb rate", "How fast it climbs at full pull (a dive is a sixth faster). Only the default is tried.", " m/s", 9.0, (3.0, 25.0), (0.5, 100.0), 1.0, 4),
    sky("Hour", "The game's clock, the hour; the minute stays. Left / Right steps it at once.", "", 12.0, (0.0, 23.0), (0.0, 23.0), true, 1.0, false, 0),
    sky("Minute", "The game's clock, the minute; the hour stays. Left / Right steps it at once.", "", 0.0, (0.0, 59.0), (0.0, 59.0), true, 5.0, false, 1),
    sky("Game hour lasts", "How many real seconds one game hour takes: less runs the clock faster (the game's: 300 s, a day in 2 hours). Freeze time still stops it.", " s", crate::sky::GAME_HOUR_S, (10.0, 600.0), (1.0, 36_000.0), true, 30.0, true, 2),
    sky("Day", "The day Set the date puts in; it shows the game's date until you change it.", "", 1.0, (1.0, 31.0), (1.0, 31.0), true, 1.0, true, 3),
    sky("Month", "The month Set the date puts in, 1 to 12.", "", 1.0, (1.0, 12.0), (1.0, 12.0), true, 1.0, true, 4),
    sky("Year", "The year Set the date puts in; the game takes 1970 to 2499.", "", 2026.0, (1970.0, 2499.0), (1970.0, 2499.0), true, 1.0, true, 5),
    sky("Rain", "Holds the rain at this strength whatever the weather: 0 dry, 1 a downpour. It eases in over a few seconds.", "", 0.5, (0.0, 1.0), (0.0, 1.0), false, 0.1, true, 6),
    sky("Wind", "Holds the wind at this speed whatever the weather: trees, flags, rain and waves follow it.", " m/s", 6.0, (0.0, 12.0), (0.0, 30.0), false, 1.0, true, 7),
    plain("npcs_radius", "NPCs near me: how far", "How far around you NPCs near me looks for people.", " m", 40.0, (10.0, 100.0), (1.0, 500.0), true, 5.0, 0),
    plain("npcs_max", "NPCs near me: how many", "The most people NPCs near me lists, nearest first.", "", 20.0, (5.0, 50.0), (1.0, 200.0), true, 5.0, 1),
    plain("hostile_radius", "NPCs hostile and armed: how far", "People within this reach of you get a gun and attack you.", " m", 60.0, (20.0, 100.0), (1.0, 500.0), true, 5.0, 2),
    plain("hostile_max", "NPCs hostile and armed: how many", "The most people it turns on you at once.", "", 40.0, (5.0, 60.0), (1.0, 200.0), true, 5.0, 3),
    plain("die_radius", "Anyone can die: how far", "Story characters within this reach of you can be hurt and killed while Anyone can die is on.", " m", 100.0, (30.0, 200.0), (1.0, 1000.0), true, 10.0, 4),
    plain("chaos_radius", "Random NPC weapons: how far", "People within this reach of you get a random weapon.", " m", 45.0, (20.0, 100.0), (1.0, 500.0), true, 5.0, 5),
    plain("chaos_gap", "Random vehicles: every", "How often a random vehicle appears.", " s", 4.0, (2.0, 30.0), (0.5, 600.0), false, 1.0, 6),
    plain("chaos_max", "Random vehicles: how many", "The most chaos vehicles out at once; past it the oldest goes.", "", 6.0, (1.0, 10.0), (1.0, 50.0), true, 1.0, 7),
    plain("chaos_ahead", "Random vehicles: how far ahead", "How far in front of you a random vehicle appears.", " m", 14.0, (8.0, 30.0), (3.0, 200.0), true, 1.0, 8),
    Num {
        key: MENU_SPEED_KEY,
        label: "Game speed with menu open",
        hint: "How fast the world runs while the menu is open: 0.6x is 60% of its speed, 1x is Off (the game keeps its speed). Closing the menu puts back your own speed, slow motion or stop time.",
        unit: "x",
        default: 1.0,
        tested: (0.05, 1.0),
        limits: (0.01, 1.0),
        whole: false,
        step: 0.1,
        game: false,
        signed: false,
        note: |_| String::new(),
        id: 0,
        get: |_| Some(crate::speed::MENU.get()),
        set: |_, _, v| {
            crate::speed::MENU.put(v.unwrap_or(BUILTIN[MENU_SPEED].default));
            Ok(())
        },
    },
    Num {
        key: "train_reach",
        label: "Nearest train: how far",
        hint: "How far around you Into the nearest train looks; trains further out are not loaded by the game.",
        unit: " m",
        default: 400.0,
        tested: (50.0, 800.0),
        limits: (5.0, 5000.0),
        whole: true,
        step: 50.0,
        game: false,
        signed: false,
        note: |_| String::new(),
        id: 0,
        get: |_| Some(crate::vehicle::TRAIN_REACH.get()),
        set: |_, _, v| {
            crate::vehicle::TRAIN_REACH.put(v.unwrap_or(BUILTIN[TRAIN_REACH].default));
            Ok(())
        },
    },
];
const MENU_SPEED_KEY: &str = "menu_speed";
#[allow(clippy::too_many_arguments)]
const fn sky(label: &'static str, hint: &'static str, unit: &'static str, default: f32, tested: (f32, f32), limits: (f32, f32), whole: bool, step: f32, game: bool, id: usize) -> Num {
    Num { key: "", label, hint, unit, default, tested, limits, whole, step, game, signed: false, note: |_| String::new(), id, get: crate::sky::get, set: crate::sky::set }
}

const fn vehicle(key: &'static str, label: &'static str, hint: &'static str, unit: &'static str, default: f32, tested: (f32, f32), limits: (f32, f32), step: f32, id: usize) -> Num {
    Num {
        key,
        label,
        hint,
        unit,
        default,
        tested,
        limits,
        whole: true,
        step,
        game: false,
        signed: false,
        note: |_| String::new(),
        id,
        get: |k| Some(vehicle_value(k).get()),
        set: |_, k, v| {
            vehicle_value(k).put(v.unwrap_or(BUILTIN[VEHICLE + k].default));
            Ok(())
        },
    }
}

const fn flying(key: &'static str, label: &'static str, hint: &'static str, unit: &'static str, default: f32, tested: (f32, f32), limits: (f32, f32), step: f32, id: usize) -> Num {
    Num {
        key,
        label,
        hint,
        unit,
        default,
        tested,
        limits,
        whole: false,
        step,
        game: false,
        signed: false,
        note: |_| String::new(),
        id,
        get: |k| Some(fly_value(k).get()),
        set: |_, k, v| {
            fly_value(k).put(v.unwrap_or(BUILTIN[FLY_CAR + k].default));
            Ok(())
        },
    }
}

fn fly_value(k: usize) -> &'static F32 {
    use crate::flycar::*;
    [&TAKEOFF, &CRUISE, &THRUST, &BANK, &CLIMB][k]
}

fn vehicle_value(k: usize) -> &'static F32 {
    [&crate::vehicle::AIR_HEIGHT, &crate::vehicle::REACH][k]
}

const fn tuning(label: &'static str, hint: &'static str, unit: &'static str, tested: (f32, f32), limits: (f32, f32), whole: bool, step: f32, id: usize, default: f32) -> Num {
    Num {
        key: "",
        label,
        hint,
        unit,
        default,
        tested,
        limits,
        whole,
        step,
        game: true,
        signed: false,
        note: |_| String::new(),
        id,
        get: crate::custom::tune_get,
        set: crate::custom::tune_set,
    }
}

static ADDED: Mutex<Vec<Num>> = Mutex::new(Vec::new());
static STEPS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());
static PENDING: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());

pub fn num(i: usize) -> Option<Num> {
    BUILTIN.get(i).copied().or_else(|| ADDED.lock().unwrap().get(i - BUILTIN.len()).copied())
}

#[allow(dead_code)]
pub fn add(g: &Game, n: Num) -> usize {
    let i = {
        let mut a = ADDED.lock().unwrap();
        if let Some(k) = a.iter().position(|x| !n.key.is_empty() && x.key == n.key) {
            return BUILTIN.len() + k;
        }
        a.push(n);
        BUILTIN.len() + a.len() - 1
    };
    let saved = PENDING.lock().unwrap().iter().find(|p| !n.key.is_empty() && p.0 == n.key).map(|p| p.1);
    if let Some(v) = saved {
        let _ = (n.set)(g, n.id, Some(v));
    }
    i
}

fn number(v: f32, whole: bool) -> String {
    if whole {
        return format!("{v:.0}");
    }
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn text(n: &Num, v: Option<f32>) -> String {
    if n.key == MENU_SPEED_KEY && v.is_some_and(|v| v >= 1.0) {
        return tr("off").to_string();
    }
    v.map_or_else(|| tr("game").to_string(), |v| format!("{}{}{}", if n.signed && v >= 0.0 { "+" } else { "" }, number(v, n.whole), n.unit))
}

pub fn shown(i: usize) -> String {
    num(i).map_or(String::new(), |n| text(&n, (n.get)(n.id)))
}

pub fn untested(i: usize) -> bool {
    num(i).is_some_and(|n| (n.get)(n.id).is_some_and(|v| v < n.tested.0 - 1e-4 || v > n.tested.1 + 1e-4))
}

pub fn step(i: usize) -> f32 {
    STEPS.lock().unwrap().iter().find(|s| s.0 == i).map_or_else(|| num(i).map_or(1.0, |n| n.step), |s| s.1)
}

fn steps(whole: bool) -> &'static [f32] {
    if whole { &[1.0, 5.0, 10.0, 50.0] } else { &[0.01, 0.1, 0.5, 1.0, 5.0] }
}

pub fn next_step(i: usize) -> String {
    let Some(n) = num(i) else { return String::new() };
    let l = steps(n.whole);
    let now = step(i);
    let next = l.iter().copied().find(|&s| s > now + 1e-6).unwrap_or(l[0]);
    let mut s = STEPS.lock().unwrap();
    s.retain(|x| x.0 != i);
    s.push((i, next));
    format!("{}: {}", tr("Step"), number(next, n.whole))
}

fn put(g: &Game, i: usize, v: Option<f32>) -> String {
    let Some(n) = num(i) else { return String::new() };
    let v = v.map(|v| {
        let v = if n.whole { v.round() } else { (v * 100.0).round() / 100.0 };
        v.clamp(n.limits.0, n.limits.1)
    });
    if let Err(e) = (n.set)(g, n.id, v) {
        return format!("{}: {e}", tr("Not done"));
    }
    let tail = if v.is_none() {
        format!(" ({})", tr("default"))
    } else if untested(i) {
        format!(" ({})", tr("past the tested range"))
    } else {
        String::new()
    };
    format!("{}: {}{tail}", label(&n), shown(i))
}

pub fn more(g: &Game, i: usize, up: bool) -> String {
    let Some(n) = num(i) else { return String::new() };
    let now = (n.get)(n.id).unwrap_or(n.default);
    let s = step(i);
    put(g, i, Some(if up { now + s } else { now - s }))
}

pub fn reset(g: &Game, i: usize) -> String {
    put(g, i, None)
}

pub fn typed(g: &Game, i: usize, text: &str) -> String {
    let Some(n) = num(i) else { return String::new() };
    match parse(text) {
        Ok(None) => reset(g, i),
        Ok(Some(v)) => put(g, i, Some(v)),
        Err(()) => format!("{}: {}", label(&n), tr("not a number, nothing changed")),
    }
}

fn parse(t: &str) -> Result<Option<f32>, ()> {
    let t = t.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    let v: f64 = t.parse().map_err(|_| ())?;
    if !v.is_finite() {
        return Err(());
    }
    Ok(Some(v.clamp(-2_147_483_647.0, 2_147_483_647.0) as f32))
}

pub fn label(n: &Num) -> &'static str {
    if BUILTIN.iter().any(|b| b.label == n.label) { tr(n.label) } else { n.label }
}

pub fn hint(i: usize) -> String {
    let Some(n) = num(i) else { return String::new() };
    let what = if BUILTIN.iter().any(|b| b.hint == n.hint) { tr(n.hint) } else { n.hint };
    let mut s = format!(
        "{what} {}",
        tr("Default {d}, tested {a} to {b}.").replacen("{d}", &text(&n, Some(n.default)), 1).replacen("{a}", &number(n.tested.0, n.whole), 1).replacen("{b}", &text(&n, Some(n.tested.1)), 1)
    );
    if n.whole {
        s += &format!(" {}", tr("Whole numbers."));
    }
    if untested(i) {
        s += &format!(" {}", tr("Past the tested range now."));
    }
    let note = (n.note)(n.id);
    if !note.is_empty() {
        s += &format!(" {note}");
    }
    s
}

pub const FINE_ROWS: usize = 4;

pub fn fine_label(i: usize, k: usize) -> String {
    let Some(n) = num(i) else { return String::new() };
    let s = number(step(i), n.whole);
    match k {
        0 => format!("{}: {}", label(&n), shown(i)),
        1 => format!("{}: {s}", tr("Step")),
        2 => tr("Type a value").into(),
        _ if n.game => tr("The game's value").into(),
        _ => format!("{} ({})", tr("Default"), text(&n, Some(n.default))),
    }
}

pub fn fine_hint(k: usize) -> &'static str {
    tr(match k {
        0 => "Left / Right: one step down or up; hold to keep going",
        1 => "How much one step of Left / Right changes it",
        2 => "Keyboard: type the number; empty puts the default back",
        _ => "Back to where it started",
    })
}

pub fn to_settings() -> String {
    let added = ADDED.lock().unwrap().clone();
    BUILTIN.iter().chain(added.iter()).filter(|n| !n.key.is_empty()).filter_map(|n| (n.get)(n.id).map(|v| format!("value.{}={v}\n", n.key))).collect()
}

pub fn from_settings(g: &Game, text: &str) {
    let mut pending = PENDING.lock().unwrap();
    pending.clear();
    for l in text.lines() {
        if let Some((k, v)) = l.strip_prefix("value.").and_then(|r| r.split_once('='))
            && let Ok(v) = v.trim().parse::<f32>()
            && v.is_finite()
        {
            pending.push((k.to_string(), v));
        }
    }
    let saved: Vec<(String, f32)> = pending.clone();
    drop(pending);
    for n in BUILTIN.iter().filter(|n| !n.key.is_empty()) {
        let v = saved.iter().find(|p| p.0 == n.key).map(|p| p.1);
        let _ = (n.set)(g, n.id, v);
    }
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    BUILTIN.iter().flat_map(|n| [n.label, n.hint]).chain(["Left / Right: one step down or up; hold to keep going", "How much one step of Left / Right changes it", "Keyboard: type the number; empty puts the default back", "Back to where it started"]).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_and_number() {
        assert_eq!(super::parse(""), Ok(None));
        assert_eq!(super::parse(" 1,5 "), Ok(Some(1.5)));
        assert_eq!(super::parse("1e12"), Ok(Some(2_147_483_647.0)));
        assert!(super::parse("inf").is_err() && super::parse("nan").is_err() && super::parse("abc").is_err());
        assert_eq!(super::number(1.50, false), "1.5");
        assert_eq!(super::number(12.0, false), "12");
        assert_eq!(super::number(0.05, false), "0.05");
        assert_eq!(super::number(99.6, true), "100");
    }

    #[test]
    fn steps_cycle() {
        let i = super::FLY;
        assert_eq!(super::step(i), 1.0);
        super::next_step(i);
        assert_eq!(super::step(i), 5.0);
        super::next_step(i);
        assert_eq!(super::step(i), 0.01);
    }
}
