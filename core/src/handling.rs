// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// Handling editor, Menyoo-style. The car you are in points at its model's handling block. The block
// has no readable names in the image, so it is found by shape: a mass, then a pair of floats where
// the first is 1.2 times the second (top speed and its derived copy), with a gear count before it.
// Every offset that was checked live (mass 0x0c, downforce 0x14, CoM z 0x28, gears 0x50, drive force,
// top speed, brakes, grip max/min, suspension force) sits exactly where GTA V's CHandlingData keeps
// it, so the other fields use the V layout relative to the found pair (pair = V 0x64). Fields not yet
// checked live are marked "?" in the menu and in HANDLING.md.
//
// Ten menu rows: row 0 picks the page, rows 1..7 are the page's fields, row 8 cycles presets
// (applies on change), row 9 resets to stock. Edits change every car of the same model, as the block
// is shared. "Save for this model" stores the block keyed by the model's handling name hash and is
// applied again the first time that model's block is touched in a later session.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::{ptr_ok, read, read_bytes};
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const FIRST: usize = 150;
pub const ROWS: usize = 10;
const SPAN: usize = 0x200;
const V_PAIR: i64 = 0x64; // where GTA V keeps fDriveMaxFlatVel; the anchor every offset below is taken from
const PER_PAGE: usize = 7;

#[derive(Clone, Copy, PartialEq)]
enum K {
    F,    // plain float
    Kmh,  // initial top speed (m/s, shown km/h); also writes the 1.2x copy at the pair
    Bias, // stored front = 2*f, rear = 2 - front; shown 0..1 front share
    Inv,  // plain float with a 1/x ratio in the next slot
    Deg,  // radians shown as degrees, 1/x ratio in the next slot
    U8,   // gear count byte
    Arr,  // atArray count (sub-handling), read only
}

struct Field {
    page: usize,
    name: &'static str,
    off: i64, // GTA V CHandlingData offset
    k: K,
    d: f32,
    lo: f32,
    hi: f32,
    ok: bool, // checked live in GTA VI
}

const fn f(page: usize, name: &'static str, off: i64, k: K, d: f32, lo: f32, hi: f32, ok: bool) -> Field {
    Field { page, name, off, k, d, lo, hi, ok }
}

const PAGES: [&str; 9] = ["Body", "Inertia & damage", "Engine & gearbox", "Brakes & steering", "Traction", "Suspension", "Anti-roll & misc", "Extras", "Presets"];
const EXTRAS: usize = 7;
const PRESET_PAGE: usize = 8;

#[rustfmt::skip]
const FIELDS: &[Field] = &[
    f(0, "Mass (kg)", 0x0c, K::F, 100.0, 50.0, 100_000.0, true),
    f(0, "Drag", 0x10, K::F, 0.5, 0.0, 100.0, false),
    f(0, "Downforce", 0x14, K::F, 0.5, 0.0, 100.0, true),
    f(0, "Centre of mass X", 0x20, K::F, 0.05, -2.0, 2.0, false),
    f(0, "Centre of mass Y", 0x24, K::F, 0.05, -2.0, 2.0, false),
    f(0, "Centre of mass height", 0x28, K::F, 0.05, -2.0, 2.0, true),
    f(0, "Percent submerged", 0x40, K::F, 5.0, 0.0, 200.0, false),
    f(1, "Inertia X", 0x30, K::F, 0.1, 0.1, 10.0, false),
    f(1, "Inertia Y", 0x34, K::F, 0.1, 0.1, 10.0, false),
    f(1, "Inertia Z", 0x38, K::F, 0.1, 0.1, 10.0, false),
    f(1, "Collision damage x", 0xf0, K::F, 0.1, 0.0, 10.0, false),
    f(1, "Weapon damage x", 0xf4, K::F, 0.1, 0.0, 10.0, false),
    f(1, "Deformation x", 0xf8, K::F, 0.1, 0.0, 10.0, false),
    f(1, "Engine damage x", 0xfc, K::F, 0.1, 0.0, 10.0, false),
    f(2, "Drive force", 0x60, K::F, 0.05, 0.01, 10.0, true),
    // within shape()'s 3..150 m/s, or the block is no longer found (and cannot be reset)
    f(2, "Top speed (km/h)", 0x68, K::Kmh, 10.0 / 3.6, 3.0, 150.0, true),
    f(2, "Drive bias front", 0x48, K::Bias, 0.05, 0.0, 1.0, false),
    f(2, "Drive inertia", 0x54, K::F, 0.1, 0.01, 10.0, false),
    f(2, "Clutch up-shift rate", 0x58, K::F, 0.5, 0.1, 50.0, false),
    f(2, "Clutch down-shift rate", 0x5c, K::F, 0.5, 0.1, 50.0, false),
    f(2, "Gears", 0x50, K::U8, 1.0, 1.0, 10.0, true),
    f(3, "Brake force", 0x6c, K::F, 0.1, 0.01, 10.0, true),
    f(3, "Brake bias front", 0x74, K::Bias, 0.05, 0.0, 1.0, false),
    f(3, "Handbrake force", 0x7c, K::F, 0.1, 0.0, 10.0, false),
    f(3, "Steering lock (deg)", 0x80, K::Deg, 2.0, 5.0, 90.0, false),
    f(3, "Low-speed traction loss", 0xa8, K::F, 0.1, 0.0, 10.0, false),
    f(3, "Camber stiffness", 0xac, K::F, 0.1, 0.0, 10.0, false),
    f(3, "Traction spring delta", 0xa0, K::Inv, 0.02, 0.01, 2.0, false),
    f(4, "Grip max", 0x88, K::Inv, 0.1, 0.1, 10.0, true),
    f(4, "Grip min", 0x90, K::Inv, 0.1, 0.1, 10.0, true),
    f(4, "Grip lateral (deg)", 0x98, K::Deg, 1.0, 1.0, 60.0, false),
    f(4, "Traction bias front", 0xb0, K::Bias, 0.05, 0.0, 1.0, false),
    f(4, "Traction loss x", 0xb8, K::F, 0.1, 0.0, 10.0, false),
    f(4, "Petrol tank", 0x100, K::F, 5.0, 0.0, 500.0, false),
    f(4, "Oil volume", 0x104, K::F, 1.0, 0.0, 100.0, false),
    f(5, "Suspension force", 0xbc, K::F, 0.2, 0.1, 20.0, true),
    f(5, "Compression damping", 0xc0, K::F, 0.1, 0.0, 10.0, false),
    f(5, "Rebound damping", 0xc4, K::F, 0.1, 0.0, 10.0, false),
    f(5, "Upper limit", 0xc8, K::F, 0.02, -1.0, 1.0, false),
    f(5, "Lower limit", 0xcc, K::F, 0.02, -1.0, 1.0, false),
    f(5, "Raise (ride height)", 0xd0, K::F, 0.02, -1.0, 1.0, false),
    f(5, "Suspension bias front", 0xd4, K::Bias, 0.05, 0.0, 1.0, false),
    f(6, "Anti-roll force", 0xdc, K::F, 0.1, 0.0, 10.0, false),
    f(6, "Anti-roll bias front", 0xe0, K::Bias, 0.05, 0.0, 1.0, false),
    f(6, "Roll centre front", 0xe8, K::F, 0.05, -1.0, 1.0, false),
    f(6, "Roll centre rear", 0xec, K::F, 0.05, -1.0, 1.0, false),
    f(6, "Sub-handling blocks", 0x158, K::Arr, 0.0, 0.0, 0.0, false),
];

const EXTRA_NAMES: [&str; 7] = ["Gravity", "Power multiplier", "Top-speed override (km/h)", "Reduced grip", "Tyres can burst", "Livery", "Paint colour"];

// natives (natives-gta6-merged.json)
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const SET_VEHICLE_GRAVITY: u64 = 0x588A_DBCC_60B3_3179;
const SET_VEHICLE_CHEAT_POWER_INCREASE: u64 = 0xAD41_E5E7_3182_066B;
const SET_OVERRIDE_VEHICLE_MAX_SPEED: u64 = 0xA647_5879_07CC_C565;
const SET_VEHICLE_REDUCE_GRIP: u64 = 0x1196_3553_6CC8_6D8E;
const SET_VEHICLE_TYRES_CAN_BURST: u64 = 0xCAEF_901A_142F_5B16;
const SET_VEHICLE_LIVERY: u64 = 0xED60_C59F_F0F9_6510;

const COLOURS: [(&str, [u64; 3]); 8] = [
    ("white", [240, 240, 240]), ("black", [10, 10, 12]), ("red", [180, 10, 10]), ("blue", [20, 50, 170]),
    ("yellow", [230, 190, 20]), ("green", [20, 120, 40]), ("orange", [230, 100, 10]), ("pink", [230, 90, 170]),
];

// presets: (name, [(V offset, value as shown)]), applied on top of the current values
const PRESETS: [(&str, &[(i64, f32)]); 7] = [
    ("Saved for this model", &[]),
    ("Save current for this model", &[]),
    ("Grip", &[(0x88, 3.2), (0x90, 2.9), (0x98, 20.0), (0xb8, 0.6), (0xbc, 3.0), (0xdc, 1.2), (0x14, 3.0)]),
    ("Drift", &[(0x88, 1.6), (0x90, 1.3), (0x98, 25.0), (0xb0, 0.45), (0x80, 60.0), (0xb8, 1.4), (0x48, 0.0)]),
    ("Drag", &[(0x60, 1.2), (0x68, 120.0), (0x88, 3.0), (0x48, 0.0), (0x80, 25.0), (0xd0, 0.05)]),
    ("Off-road", &[(0xbc, 1.4), (0xc0, 1.2), (0xc4, 1.6), (0xd0, 0.15), (0xdc, 0.4), (0x48, 0.5), (0x88, 2.0)]),
    ("Moon (floaty)", &[(0x0c, 300.0), (0xbc, 0.8), (0xc0, 0.3), (0xc4, 0.3), (0xdc, 0.1)]),
];

#[derive(Clone, Copy, Default)]
struct Found {
    block: u64,
    pair: u64,
}

#[derive(Clone, Copy)]
struct Extra {
    gravity: bool,
    power: f32,
    vmax: f32,
    grip: bool,
    burst: bool,
    livery: i32,
    colour: usize,
}

struct State {
    game: Option<Game>,
    at: Option<Instant>,
    found: Option<Found>,
    slot: u64,
    stock: Vec<(u64, Vec<u8>)>,
    page: usize,
    preset: usize,
    x: Extra,
}

static S: Mutex<State> = Mutex::new(State {
    game: None,
    at: None,
    found: None,
    slot: 0,
    stock: Vec::new(),
    page: 0,
    preset: 0,
    x: Extra { gravity: true, power: 1.0, vmax: 0.0, grip: false, burst: true, livery: -1, colour: 0 },
});

fn f32_at(b: &[u8], o: usize) -> f32 {
    b.get(o..o + 4).map_or(f32::NAN, |x| f32::from_le_bytes(x.try_into().unwrap()))
}

fn shape(block: u64) -> Option<Found> {
    let b = read_bytes(block, SPAN)?;
    let mass = f32_at(&b, 0x0c);
    if !(50.0..=200_000.0).contains(&mass) {
        return None;
    }
    (0x40..0x100usize).step_by(4).find_map(|k| {
        let (top, init) = (f32_at(&b, k), f32_at(&b, k + 4));
        let gears = u32::from_le_bytes(b.get(k - 0x14..k - 0x10)?.try_into().ok()?);
        let force = f32_at(&b, k - 4);
        let ok = (3.0..=150.0).contains(&init) && (top - init * 1.2).abs() < 0.01 * top && (1..=10).contains(&gears) && (0.01..=10.0).contains(&force);
        ok.then_some(Found { block, pair: k as u64 })
    })
}

fn locate(slot: &mut u64, v: u64) -> Option<Found> {
    let at = |o: u64| read::<u64>(v + o).filter(|&p| ptr_ok(p)).and_then(shape);
    if *slot != 0 && let Some(f) = at(*slot) {
        return Some(f);
    }
    let (o, f) = (0x100..0x2000u64).step_by(8).find_map(|o| at(o).map(|f| (o, f)))?;
    if *slot != o {
        log!("handling: block at vehicle+{o:#x} -> {:#x}, pair +{:#x}", f.block, f.pair);
    }
    *slot = o;
    Some(f)
}

fn refresh(s: &mut State, force: bool) {
    if !force && s.at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
        return;
    }
    s.at = Some(Instant::now());
    let Some(g) = s.game else { return };
    let v = crate::toggles::in_vehicle().then(|| crate::spawn::nearest_vehicle(&g, 3.0)).flatten();
    let mut slot = s.slot;
    s.found = v.and_then(|v| locate(&mut slot, v));
    s.slot = slot;
}

/// Byte offset inside the block of a V-layout offset, shifted by however far this block's pair sits from V's.
fn rel(f: Found, off: i64) -> usize {
    (off + f.pair as i64 - V_PAIR) as usize
}

#[derive(Clone, Copy)]
enum W {
    F(f32),
    B(u8),
}

thread_local! {
    /// Writes queued by put / put_u8 while S is held; flush() runs them in one game-thread call
    /// after S is released. One write per game-thread round trip (5 s timeout each, about 40 for
    /// a preset) held S and froze the menu for minutes when the game thread was slow.
    static PENDING: std::cell::RefCell<Vec<(u64, W)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn put(at: u64, v: f32) -> bool {
    PENDING.with(|p| p.borrow_mut().push((at, W::F(v))));
    true
}

fn put_u8(at: u64, v: u8) -> bool {
    PENDING.with(|p| p.borrow_mut().push((at, W::B(v))));
    true
}

/// Runs the queued writes in one game-thread call. True if there were none or they ran.
fn flush() -> bool {
    let w = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    if w.is_empty() {
        return true;
    }
    crate::gamethread::call(move || {
        for (at, v) in w {
            match v {
                W::F(v) => unsafe { (at as *mut f32).write_unaligned(v) },
                W::B(v) => unsafe { (at as *mut u8).write(v) },
            }
        }
    })
    .is_some()
}

fn get(f: Found, fl: &Field) -> Option<f32> {
    let a = f.block + rel(f, fl.off) as u64;
    match fl.k {
        K::U8 => read::<u8>(a).map(f32::from),
        K::Arr => read::<u16>(a + 8).map(f32::from),
        _ => read::<f32>(a).filter(|v| v.is_finite()),
    }
}

fn shown(fl: &Field, raw: f32) -> f32 {
    match fl.k {
        K::Kmh => raw * 3.6,
        K::Bias => raw / 2.0,
        K::Deg => raw.to_degrees(),
        _ => raw,
    }
}

/// Write a value in display units (km/h for top speed is passed in m/s, as FIELDS' steps are).
fn set(f: Found, fl: &Field, v: f32) -> bool {
    let a = f.block + rel(f, fl.off) as u64;
    let v = v.clamp(fl.lo, fl.hi);
    match fl.k {
        K::F => put(a, v),
        K::Kmh => put(a, v) & put(f.block + f.pair, v * 1.2),
        K::Bias => put(a, v * 2.0) & put(a + 4, 2.0 - v * 2.0),
        K::Inv => put(a, v) & put(a + 4, 1.0 / v),
        K::Deg => {
            let r = v.to_radians();
            put(a, r) & put(a + 4, 1.0 / r)
        }
        K::U8 => put_u8(a, v.round() as u8),
        K::Arr => false,
    }
}

fn page_fields(p: usize) -> Vec<&'static Field> {
    FIELDS.iter().filter(|x| x.page == p).collect()
}

fn mark(fl: &Field) -> &'static str {
    if fl.ok { "" } else { " ?" }
}

pub fn label(i: usize) -> String {
    let k = i - FIRST;
    let mut s = S.lock().unwrap();
    refresh(&mut s, false);
    match k {
        0 => return format!("{}: {}  ({}/{})", tr("Page"), tr(PAGES[s.page]), s.page + 1, PAGES.len()),
        8 => return format!("{}: {}", tr("Preset"), tr(PRESETS[s.preset].0)),
        9 => return tr("Reset to stock").into(),
        _ => {}
    }
    let r = k - 1;
    if s.page == EXTRAS {
        return extra_label(&s.x, r);
    }
    if s.page == PRESET_PAGE {
        return PRESETS.get(r).map_or(String::new(), |p| format!("{}  \u{25b8}", tr(p.0)));
    }
    let Some(fl) = page_fields(s.page).get(r).copied() else { return String::new() };
    let name = tr(fl.name);
    match s.found.and_then(|f| get(f, fl)) {
        Some(v) => format!("{name}{}: {:.2}", mark(fl), shown(fl, v)),
        None => format!("{name}: {}", tr("not found")),
    }
}

fn extra_label(x: &Extra, r: usize) -> String {
    let Some(&n) = EXTRA_NAMES.get(r) else { return String::new() };
    let v = match r {
        0 => (if x.gravity { "on" } else { "off" }).to_string(),
        1 => format!("{:.1}x", x.power),
        2 => if x.vmax <= 0.0 { tr("game").into() } else { format!("{:.0}", x.vmax) },
        3 => (if x.grip { "on" } else { "off" }).to_string(),
        4 => (if x.burst { "on" } else { "off" }).to_string(),
        5 => if x.livery < 0 { tr("game").into() } else { x.livery.to_string() },
        _ => COLOURS[x.colour].0.to_string(),
    };
    format!("{} ?: {v}", tr(n))
}

fn car_native(id: u64, rest: Vec<u64>) -> bool {
    crate::scriptthread::call(move || {
        let p = native(PLAYER_PED_ID, &[])?;
        let v = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).filter(|r| r[0] != 0)?;
        native(id, &[&[v[0], v[1]][..], &rest].concat())
    })
    .flatten()
    .is_some()
}

fn fbits(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn step_extra(x: &mut Extra, r: usize, up: bool) -> String {
    let ok = match r {
        0 => {
            x.gravity = !x.gravity;
            car_native(SET_VEHICLE_GRAVITY, vec![u64::from(x.gravity)])
        }
        1 => {
            x.power = (x.power + if up { 0.5 } else { -0.5 }).clamp(1.0, 50.0);
            car_native(SET_VEHICLE_CHEAT_POWER_INCREASE, vec![fbits(x.power)])
        }
        2 => {
            x.vmax = (x.vmax + if up { 20.0 } else { -20.0 }).clamp(0.0, 1000.0);
            // 0 hands the limit back to the game
            car_native(SET_OVERRIDE_VEHICLE_MAX_SPEED, vec![fbits(x.vmax / 3.6)])
        }
        3 => {
            x.grip = !x.grip;
            car_native(SET_VEHICLE_REDUCE_GRIP, vec![u64::from(x.grip)])
        }
        4 => {
            x.burst = !x.burst;
            car_native(SET_VEHICLE_TYRES_CAN_BURST, vec![u64::from(x.burst)])
        }
        5 => {
            x.livery = (x.livery + if up { 1 } else { -1 }).clamp(0, 31);
            car_native(SET_VEHICLE_LIVERY, vec![x.livery as u64])
        }
        6 => {
            x.colour = (x.colour + if up { 1 } else { COLOURS.len() - 1 }) % COLOURS.len();
            let c = COLOURS[x.colour].1;
            car_native(crate::scriptthread::SET_VEHICLE_TINT_RGB, vec![c[0], c[1], c[2]])
        }
        _ => return String::new(),
    };
    if ok { extra_label(x, r) } else { tr("get in a car first").into() }
}

fn ensure_stock(s: &mut State, f: Found) {
    if s.stock.iter().any(|x| x.0 == f.block) {
        return;
    }
    // stock kept in a file for this game process, so a hot-reload does not take edited values as stock
    let fresh = stock_from_file(f.block).is_none();
    if let Some(b) = stock_from_file(f.block).or_else(|| read_bytes(f.block, SPAN)) {
        stock_to_file(f.block, &b);
        s.stock.push((f.block, b));
    }
    if fresh && let Some(saved) = saved_for(f) {
        let n = apply_bytes(f, &saved);
        log!("handling: applied saved preset for model {:#x} ({n} fields)", model_key(f));
    }
}

fn apply_bytes(f: Found, b: &[u8]) -> usize {
    let mut n = 0;
    for fl in FIELDS.iter().filter(|x| !matches!(x.k, K::Arr)) {
        let o = rel(f, fl.off);
        let ok = match fl.k {
            K::U8 => b.get(o).is_some_and(|&g| put_u8(f.block + o as u64, g)),
            K::Bias | K::Inv | K::Deg => put(f.block + o as u64, f32_at(b, o)) & put(f.block + o as u64 + 4, f32_at(b, o + 4)),
            _ => put(f.block + o as u64, f32_at(b, o)),
        };
        n += usize::from(ok);
    }
    put(f.block + f.pair, f32_at(b, f.pair as usize));
    n
}

fn apply_preset(f: Found, k: usize) -> String {
    match k {
        0 => match saved_for(f) {
            Some(b) => format!("{} ({})", tr("saved handling applied"), apply_bytes(f, &b)),
            None => tr("nothing saved for this model").into(),
        },
        1 => match read_bytes(f.block, SPAN) {
            Some(b) => {
                save_for(f, &b);
                tr("saved for this model").into()
            }
            None => tr("could not read").into(),
        },
        _ => {
            let mut n = 0;
            for &(off, v) in PRESETS[k].1 {
                if let Some(fl) = FIELDS.iter().find(|x| x.off == off) {
                    let v = match fl.k {
                        K::Kmh => v / 3.6,
                        _ => v,
                    };
                    n += usize::from(set(f, fl, v));
                }
            }
            format!("{}: {} ({n})", tr("preset"), tr(PRESETS[k].0))
        }
    }
}

pub fn step(g: &Game, i: usize, up: bool) -> String {
    let k = i - FIRST;
    let extra = {
        let mut s = S.lock().unwrap();
        s.game = Some(*g);
        (s.page == EXTRAS && (1..=7).contains(&k)).then_some(s.x)
    };
    if let Some(mut x) = extra {
        // script-thread commands: run without S held, store the new values after
        let out = step_extra(&mut x, k - 1, up);
        S.lock().unwrap().x = x;
        return out;
    }
    PENDING.with(|p| p.borrow_mut().clear());
    let out = step_locked(i, up);
    if flush() { out } else { tr("could not write").into() }
}

/// The edit itself under S; game writes are only queued here (see PENDING).
fn step_locked(i: usize, up: bool) -> String {
    let k = i - FIRST;
    let mut s = S.lock().unwrap();
    if k == 0 {
        s.page = (s.page + if up { 1 } else { PAGES.len() - 1 }) % PAGES.len();
        return format!("{}: {}", tr("Page"), tr(PAGES[s.page]));
    }
    refresh(&mut s, true);
    let Some(f) = s.found else { return tr("handling not found: get in a car").into() };
    ensure_stock(&mut s, f);
    if k == 9 {
        let Some((_, b)) = s.stock.iter().find(|x| x.0 == f.block) else { return tr("nothing to reset").into() };
        let n = apply_bytes(f, b);
        return if n > 0 { tr("handling back to stock").into() } else { tr("could not write").into() };
    }
    if k == 8 {
        s.preset = (s.preset + if up { 1 } else { PRESETS.len() - 1 }) % PRESETS.len();
        return apply_preset(f, s.preset);
    }
    if s.page == PRESET_PAGE {
        return if k - 1 < PRESETS.len() { apply_preset(f, k - 1) } else { String::new() };
    }
    let Some(fl) = page_fields(s.page).get(k - 1).copied() else { return String::new() };
    if fl.k == K::Arr {
        return tr("read only").into();
    }
    let Some(raw) = get(f, fl) else { return tr("not found").into() };
    // work in the units set() takes: plain for most, front share for bias, degrees for angles
    let cur = match fl.k {
        K::Bias => raw / 2.0,
        K::Deg => raw.to_degrees(),
        _ => raw,
    };
    let n = (cur + if up { fl.d } else { -fl.d }).clamp(fl.lo, fl.hi);
    let ok = set(f, fl, n);
    log!("handling: {} {cur} -> {n} at {:#x}+{:#x}", fl.name, f.block, rel(f, fl.off));
    let shown = match fl.k {
        K::Kmh => n * 3.6,
        _ => n,
    };
    if ok { format!("{}{}: {:.2}", tr(fl.name), mark(fl), shown) } else { tr("could not write").into() }
}

/// The model's handling name hash (V keeps it at 0x08); stable across runs, unlike the block address.
fn model_key(f: Found) -> u32 {
    read::<u32>(f.block + 8).unwrap_or(0)
}

fn presets_file() -> Option<std::path::PathBuf> {
    crate::log::beside("handling-presets.txt")
}

/// Lines "model-hash hex-bytes", one per model.
fn saved_for(f: Found) -> Option<Vec<u8>> {
    let key = format!("{:08x}", model_key(f));
    let text = std::fs::read_to_string(presets_file()?).ok()?;
    text.lines().find_map(|l| l.split_once(' ').filter(|(k, _)| *k == key).and_then(|(_, h)| unhex(h)))
}

fn save_for(f: Found, b: &[u8]) {
    let Some(path) = presets_file() else { return };
    let key = format!("{:08x}", model_key(f));
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().filter(|l| !l.starts_with(&key)).map(str::to_string).collect();
    lines.push(format!("{key} {}", hex(b)));
    let _ = std::fs::write(path, lines.join("\n") + "\n");
    log!("handling: saved preset for model {key}");
}

fn stock_file() -> Option<std::path::PathBuf> {
    crate::log::beside("handling-stock.txt")
}

/// Lines "pid block hex-bytes"; only this game process's lines count (blocks move between runs).
fn stock_from_file(block: u64) -> Option<Vec<u8>> {
    let text = std::fs::read_to_string(stock_file()?).ok()?;
    let pid = format!("{:x}", std::process::id());
    text.lines().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        (w.len() == 3 && w[0] == pid && u64::from_str_radix(w[1], 16).ok() == Some(block)).then(|| unhex(w[2])).flatten()
    })
}

fn stock_to_file(block: u64, b: &[u8]) {
    let Some(path) = stock_file() else { return };
    let pid = format!("{:x}", std::process::id());
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().filter(|l| l.split_whitespace().next() == Some(pid.as_str())).map(str::to_string).collect();
    if lines.iter().any(|l| l.split_whitespace().nth(1).and_then(|x| u64::from_str_radix(x, 16).ok()) == Some(block)) {
        return;
    }
    lines.push(format!("{pid} {block:x} {}", hex(b)));
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(h: &str) -> Option<Vec<u8>> {
    (h.len() == SPAN * 2).then_some(())?;
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect()
}

pub fn remember(g: &Game) {
    S.lock().unwrap().game = Some(*g);
}

/// Every string the editor shows, for the translation table.
pub fn names() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map(|f| f.name).chain(PAGES).chain(EXTRA_NAMES).chain(PRESETS.iter().map(|p| p.0))
}
