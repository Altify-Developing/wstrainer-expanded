// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// Handling editor, Menyoo-style. The car you are in points at its model's handling block. The block
// has no readable names in the image, so it is found by shape: a mass, then a pair of floats where
// the first is 1.2 times the second (top speed and its derived copy), with a gear count before it.
// The fields use the previous game's CHandlingData layout relative to the found pair (pair = V 0x64). Rows with
// ok = true were described as checked live by an earlier commit, but HANDLING.md found no log or stock
// file showing the finder ever matched, and the game's handling file uses a different layout
// (CHandlingEntry with Chassis/Wheels/Engine/... parts; Chassis mass at +0x08). So every V offset here
// is a GUESS for the game. Fields marked "?" in the menu are guesses even for the V layout.
//
// Safety (branch handling-safe): nothing is written unless the found block passes `validate` (strict
// V-layout plausibility: x and 1/x slots, top = 1.2 x initial, finite values in range, not a VI Chassis
// part). Until then the editor is read-only and row 0 says why. Every write goes through `commit`,
// which re-reads the block on the game thread and refuses if any watched byte differs from what was
// validated. Stock bytes are kept and written back on reset, "Reset everything" and unload.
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

pub const FIRST: usize = 7910;
pub const ROWS: usize = 10;
const SPAN: usize = 0x200;
const V_PAIR: i64 = 0x64; // where the previous game keeps fDriveMaxFlatVel; the anchor every offset below is taken from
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
    off: i64, // the previous game CHandlingData offset
    k: K,
    d: f32,
    lo: f32,
    hi: f32,
    ok: bool, // checked live in the game
}

const fn f(page: usize, name: &'static str, off: i64, k: K, d: f32, lo: f32, hi: f32, ok: bool) -> Field {
    Field { page, name, off, k, d, lo, hi, ok }
}

const PAGES: [&str; 10] = ["Body", "Inertia & damage", "Engine & gearbox", "Brakes & steering", "Traction", "Suspension", "Anti-roll & misc", "Extras", "Presets", "Gearbox ratios"];
const EXTRAS: usize = 7;
const PRESET_PAGE: usize = 8;
/// per-car gear ratios (handling_gears): rows 1..7 = reverse and gears, 8 = gear preset, 9 = stock
const GEARS_PAGE: usize = 9;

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

// natives (the native table)
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const SET_VEHICLE_GRAVITY: u64 = 0x588A_DBCC_60B3_3179;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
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

/// What the editor knows about the car you are in. Only `Ready` allows writes.
#[derive(Clone, PartialEq)]
enum Status {
    NoCar,
    NotDetected,
    Refused(String),
    Stopped(String),
    Ready,
}

/// A block that passed `validate`. `stock` is what is written back on reset and unload; `expect` is
/// what the watched bytes must still be right before every write (the bytes read at validation, plus
/// our own writes). Any difference disarms the guard for good.
struct Guard {
    block: u64,
    pair: usize,
    key: u32,
    fresh: bool, // no stock in the file for this process: a saved model preset may be applied once
    stock: Vec<u8>,
    expect: Vec<u8>,
    locked: Vec<i64>,
    armed: bool,
}

struct State {
    game: Option<Game>,
    at: Option<Instant>,
    found: Option<Found>,
    status: Status,
    logged: String,
    slot: u64,
    guards: Vec<Guard>,
    page: usize,
    preset: usize,
    x: Extra,
    /// Cars an Extras row changed, with a bit per physics row (gravity, power, top speed, grip,
    /// tyres) that differs from the game's; put back by `restore_all` on the cars still there.
    cars: Vec<([u64; 2], u8)>,
}

/// What the game gives a car; the Extras rows start here and go back here on reset and unload.
const STOCK_X: Extra = Extra { gravity: true, power: 1.0, vmax: 0.0, grip: false, burst: true, livery: -1, colour: 0 };
/// Cars remembered for the Extras undo; the oldest is dropped past this.
const MAX_CARS: usize = 16;

static S: Mutex<State> = Mutex::new(State {
    game: None,
    at: None,
    found: None,
    status: Status::NoCar,
    logged: String::new(),
    slot: 0,
    guards: Vec::new(),
    page: 0,
    preset: 0,
    x: STOCK_X,
    cars: Vec::new(),
});

fn f32_at(b: &[u8], o: usize) -> f32 {
    b.get(o..o + 4).map_or(f32::NAN, |x| f32::from_le_bytes(x.try_into().unwrap()))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// The the previous game-shape search (unchanged from before): a cheap first filter only. `validate` decides.
fn shape(block: u64, b: &[u8]) -> Option<Found> {
    let mass = f32_at(b, 0x0c);
    if !(50.0..=200_000.0).contains(&mass) {
        return None;
    }
    (0x40..0x100usize).step_by(4).find_map(|k| {
        let (top, init) = (f32_at(b, k), f32_at(b, k + 4));
        let gears = u32_at(b, k - 0x14)?;
        let force = f32_at(b, k - 4);
        let ok = (3.0..=150.0).contains(&init) && (top - init * 1.2).abs() < 0.01 * top && (1..=10).contains(&gears) && (0.01..=10.0).contains(&force);
        ok.then_some(Found { block, pair: k as u64 })
    })
}

// ---- validation: pure functions on the block's bytes (unit-tested below) ----

type Patch = (usize, Vec<u8>);

/// Byte offset inside the block of a V-layout offset, shifted by however far this block's pair sits from V's.
/// `validate` only accepts pair == V_PAIR, so for a writable block this is the V offset itself.
fn rel(pair: usize, off: i64) -> usize {
    (off + pair as i64 - V_PAIR) as usize
}

/// Bytes a field occupies (its value plus the derived slot the editor also writes).
fn width(k: K) -> usize {
    match k {
        K::U8 => 1,
        K::Bias | K::Inv | K::Deg => 8,
        K::Arr => 0,
        _ => 4,
    }
}

/// Every byte range the editor reads as a field or may write: the fields, the 1.2x top-speed copy at
/// the pair, and the model name hash at +0x08 (V's CHandlingData keeps it there; unverified for VI).
fn watched(pair: usize) -> Vec<(usize, usize)> {
    let mut w: Vec<(usize, usize)> = FIELDS.iter().filter(|f| width(f.k) > 0).map(|f| (rel(pair, f.off), width(f.k))).collect();
    w.push((pair, 4));
    w.push((0x08, 4));
    w
}

/// A field's raw value in the units the editor steps in: m/s for top speed, front share for bias,
/// degrees for angles, the value itself otherwise.
fn units(fl: &Field, raw: f32) -> f32 {
    match fl.k {
        K::Bias => raw / 2.0,
        K::Deg => raw.to_degrees(),
        _ => raw,
    }
}

fn raw_of(b: &[u8], pair: usize, fl: &Field) -> f32 {
    let o = rel(pair, fl.off);
    match fl.k {
        K::U8 => b.get(o).map_or(f32::NAN, |&g| f32::from(g)),
        _ => f32_at(b, o),
    }
}

/// the game's ChassisHandlingData from the handling file's type table (HANDLING.md 3.1, "meta"): mass at
/// +0x08, drag coefficient (0..0.035, median 0.00054) at +0x0C. Seen at a candidate's base, the V
/// offsets would land on the wrong fields, so it is refused.
fn looks_like_vi_chassis(b: &[u8]) -> bool {
    let (m, d) = (f32_at(b, 0x08), f32_at(b, 0x0c));
    (0.3..=400_000.0).contains(&m) && d > 0.0 && d <= 0.035
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Verdict {
    refuse: Vec<String>, // any entry: the block is not written to at all
    locked: Vec<i64>,    // V offsets of single fields that look wrong: shown, never written
}

impl Verdict {
    fn ok(&self) -> bool {
        self.refuse.is_empty()
    }
}

/// Is this a the previous game-layout CHandlingData that the V offsets in FIELDS can be written to?
/// Hard checks (any failure refuses the block): pair at V's 0x64, not a the game Chassis part, finite
/// mass / top speed / gears / drive force / brake force in V's ranges, top = 1.2 x initial, and every
/// value + 1/x slot the editor writes really holding x and 1/x. The ranges are the previous game handling.meta
/// ranges (editor bounds), not the game facts. Soft checks (field locked, block still usable): every other
/// field finite and within the editor's bounds, and bias pairs summing to 2 (or 1/0, 0/1).
fn validate(b: &[u8], pair: usize) -> Verdict {
    let mut v = Verdict::default();
    if b.len() < SPAN {
        v.refuse.push(format!("short read ({} of {SPAN:#x} bytes)", b.len()));
        return v;
    }
    if pair as i64 != V_PAIR {
        v.refuse.push(format!("top-speed pair at +{pair:#x}, not the previous game's +{V_PAIR:#x}: V offsets do not apply"));
        return v;
    }
    if looks_like_vi_chassis(b) {
        v.refuse.push("bytes at +0x08/+0x0c look like the game ChassisHandlingData (mass, drag), not the previous game CHandlingData".into());
    }
    let hard = |name: &str, x: f32, lo: f32, hi: f32, v: &mut Verdict| {
        if !x.is_finite() || !(lo..=hi).contains(&x) {
            v.refuse.push(format!("{name} = {x} not in {lo}..{hi}"));
        }
    };
    hard("mass +0x0c", f32_at(b, 0x0c), 50.0, 200_000.0, &mut v);
    let (top, init) = (f32_at(b, pair), f32_at(b, pair + 4));
    hard("initial top speed", init, 3.0, 150.0, &mut v);
    if !top.is_finite() || (top - init * 1.2).abs() > 0.01 * top.abs() {
        v.refuse.push(format!("top speed {top} is not 1.2 x {init}"));
    }
    match u32_at(b, rel(pair, 0x50)) {
        Some(g) if (1..=10).contains(&g) => {}
        g => v.refuse.push(format!("gear count {g:?} not in 1..10")),
    }
    hard("drive force", f32_at(b, rel(pair, 0x60)), 0.01, 10.0, &mut v);
    hard("brake force", f32_at(b, rel(pair, 0x6c)), 0.01, 10.0, &mut v);
    for fl in FIELDS.iter().filter(|f| matches!(f.k, K::Inv | K::Deg)) {
        let o = rel(pair, fl.off);
        let (x, inv) = (f32_at(b, o), f32_at(b, o + 4));
        if !(x.is_finite() && inv.is_finite() && x > 0.0 && (x * inv - 1.0).abs() < 0.01) {
            v.refuse.push(format!("{} +{o:#x}: {x} and next slot {inv} are not x and 1/x", fl.name));
        }
    }
    for fl in FIELDS.iter().filter(|f| width(f.k) > 0) {
        let raw = raw_of(b, pair, fl);
        let u = units(fl, raw);
        let mut good = raw.is_finite() && (fl.lo..=fl.hi).contains(&u);
        if fl.k == K::Bias {
            let rear = f32_at(b, rel(pair, fl.off) + 4);
            let ends = (raw == 1.0 && rear == 0.0) || (raw == 0.0 && rear == 1.0);
            good &= rear.is_finite() && (0.0..=2.0).contains(&raw) && ((raw + rear - 2.0).abs() < 0.01 || ends);
        }
        if !good {
            v.locked.push(fl.off);
        }
    }
    v
}

/// First watched offset whose bytes differ between what was validated and what is there now.
fn changed(expect: &[u8], now: &[u8], pair: usize) -> Option<usize> {
    watched(pair).into_iter().find_map(|(o, w)| (expect.get(o..o + w) != now.get(o..o + w)).then_some(o))
}

fn field_range(pair: usize, fl: &Field) -> (usize, usize) {
    let o = rel(pair, fl.off);
    (o, o + width(fl.k))
}

/// The bytes to write for a field set to `v` (editor units, clamped to the field's bounds).
fn field_patches(pair: usize, fl: &Field, v: f32) -> Vec<Patch> {
    let o = rel(pair, fl.off);
    let v = v.clamp(fl.lo, fl.hi);
    let p = |o: usize, x: f32| (o, x.to_le_bytes().to_vec());
    match fl.k {
        K::F => vec![p(o, v)],
        K::Kmh => vec![p(o, v), p(pair, v * 1.2)],
        K::Bias => vec![p(o, v * 2.0), p(o + 4, 2.0 - v * 2.0)],
        K::Inv => vec![p(o, v), p(o + 4, 1.0 / v)],
        K::Deg => {
            let r = v.to_radians();
            vec![p(o, r), p(o + 4, 1.0 / r)]
        }
        K::U8 => vec![(o, vec![v.round() as u8])],
        K::Arr => vec![],
    }
}

/// Patches that turn the watched bytes of `from` into those of `to`, skipping locked fields and the
/// model hash: used for reset/unload (to = stock) and saved model presets.
fn diff_patches(from: &[u8], to: &[u8], pair: usize, locked: &[i64]) -> Vec<Patch> {
    let mut w: Vec<(usize, usize)> = FIELDS.iter().filter(|f| width(f.k) > 0 && !locked.contains(&f.off)).map(|f| field_range(pair, f)).map(|(a, e)| (a, e - a)).collect();
    if !locked.contains(&0x68) {
        w.push((pair, 4));
    }
    w.into_iter().filter(|&(o, n)| from.get(o..o + n) != to.get(o..o + n)).filter_map(|(o, n)| Some((o, to.get(o..o + n)?.to_vec()))).collect()
}

/// Checks a write before it happens and returns the block as it will be after it: every patch inside
/// a watched, unlocked range, and the result still passing `validate` with no newly locked field.
fn plan(expect: &[u8], pair: usize, locked: &[i64], patches: &[Patch]) -> Result<Vec<u8>, String> {
    let w = watched(pair);
    let mut after = expect.to_vec();
    for (o, x) in patches {
        let (o, end) = (*o, *o + x.len());
        if (o < 0x0c && end > 0x08) || !w.iter().any(|&(a, n)| o >= a && end <= a + n) {
            return Err(format!("write at +{o:#x} is outside the editor's fields"));
        }
        let hit = |f: &&Field| {
            let (a, e) = field_range(pair, f);
            locked.contains(&f.off) && o < e && end > a
        };
        if let Some(fl) = FIELDS.iter().find(hit) {
            return Err(format!("{} is locked (implausible stock value)", fl.name));
        }
        after.get_mut(o..end).ok_or("write past the block")?.copy_from_slice(x);
    }
    let v = validate(&after, pair);
    if !v.ok() {
        return Err(format!("result would fail validation: {}", v.refuse.join("; ")));
    }
    if let Some(off) = v.locked.iter().find(|o| !locked.contains(o)) {
        return Err(format!("result would put the field at V +{off:#x} out of bounds"));
    }
    Ok(after)
}

// ---- guarded writing ----

/// The only way handling memory is written. Re-reads the block on the game thread right before the
/// write and refuses (and disarms the guard) if any watched byte is not what was validated.
fn commit(g: &mut Guard, patches: Vec<Patch>, why: &str) -> Result<usize, String> {
    if !g.armed {
        return Err(tr("editing stopped for this block").into());
    }
    if patches.is_empty() {
        return Ok(0);
    }
    let after = plan(&g.expect, g.pair, &g.locked, &patches).inspect_err(|e| log!("handling: refused {why} at {:#x}: {e}", g.block))?;
    let (block, pair, expect, n) = (g.block, g.pair, g.expect.clone(), patches.len());
    let r = crate::gamethread::call(move || {
        let Some(now) = read_bytes(block, SPAN) else { return Err(usize::MAX) };
        if let Some(o) = changed(&expect, &now, pair) {
            return Err(o);
        }
        for (o, x) in &patches {
            unsafe { std::ptr::copy_nonoverlapping(x.as_ptr(), (block + *o as u64) as *mut u8, x.len()) };
        }
        Ok(())
    });
    match r {
        None => Err(tr("game thread not available").into()),
        Some(Err(o)) => {
            g.armed = false;
            let e = if o == usize::MAX { tr("block no longer readable").to_string() } else { tr("bytes at {at} changed since validation").replacen("{at}", &format!("+{o:#x}"), 1) };
            log!("handling: refused {why} at {:#x} and stopped editing this block: {e}", g.block);
            Err(e)
        }
        Some(Ok(())) => {
            g.expect = after;
            Ok(n)
        }
    }
}

fn new_guard(f: Found, now: Vec<u8>, v: &Verdict) -> Guard {
    let pair = f.pair as usize;
    let key = u32_at(&now, 0x08).unwrap_or(0);
    // stock kept in a file for this game process, so a hot-reload does not take edited values as stock;
    // a file copy is only trusted if it validates and has the same model hash
    let file = stock_from_file(f.block).filter(|b| validate(b, pair).ok() && u32_at(b, 0x08) == Some(key));
    let fresh = file.is_none();
    let stock = file.unwrap_or_else(|| now.clone());
    stock_to_file(f.block, &stock);
    if !v.locked.is_empty() {
        let names: Vec<&str> = FIELDS.iter().filter(|x| v.locked.contains(&x.off)).map(|x| x.name).collect();
        log!("handling: block {:#x}: locked (implausible stock, read-only): {}", f.block, names.join(", "));
    }
    Guard { block: f.block, pair, key, fresh, stock, expect: now, locked: v.locked.clone(), armed: true }
}

fn locate(slot: &mut u64, v: u64) -> Option<(Found, Vec<u8>, Verdict)> {
    let at = |o: u64| -> Option<(Found, Vec<u8>, Verdict)> {
        let p = read::<u64>(v + o).filter(|&p| ptr_ok(p))?;
        let b = read_bytes(p, SPAN)?;
        let f = shape(p, &b)?;
        let verdict = validate(&b, f.pair as usize);
        Some((f, b, verdict))
    };
    if *slot != 0
        && let Some(r) = at(*slot)
        && r.2.ok()
    {
        return Some(r);
    }
    let mut first = None;
    for o in (0x100..0x2000u64).step_by(8) {
        if let Some(r) = at(o) {
            if r.2.ok() {
                if *slot != o {
                    log!("handling: block at vehicle+{o:#x} -> {:#x}, pair +{:#x}, validated", r.0.block, r.0.pair);
                }
                *slot = o;
                return Some(r);
            }
            first.get_or_insert(r);
        }
    }
    first
}

fn note(s: &mut State, line: String) {
    if s.logged != line {
        log!("{line}");
        s.logged = line;
    }
}

/// `forced`: Some(the car you are in, from vehx::my_vehicle, asked by the caller before it took
/// S) for a step on the worker; None for labels, at most every 0.5 s.
fn refresh(s: &mut State, forced: Option<Option<u64>>) {
    if forced.is_none() && s.at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
        return;
    }
    s.at = Some(Instant::now());
    let Some(g) = s.game else { return };
    // the car you are in, not the nearest one (that can be the car beside you in traffic). Labels
    // are drawn on the menu overlay thread, which also runs the keyboard hook: they take the
    // worker's last answer instead of waiting up to 1 s on the script thread.
    let mine = forced.unwrap_or_else(|| crate::vehx::my_vehicle_now(&g));
    let Some(v) = mine else {
        s.found = None;
        s.status = Status::NoCar;
        return;
    };
    let mut slot = s.slot;
    let r = locate(&mut slot, v);
    s.slot = slot;
    let Some((f, now, verdict)) = r else {
        s.found = None;
        s.status = Status::NotDetected;
        note(s, format!("handling: not detected on vehicle {v:#x} (no the previous game-shaped block); editor read-only"));
        return;
    };
    s.found = Some(f);
    if let Some(gd) = s.guards.iter_mut().find(|x| x.block == f.block) {
        if gd.armed
            && let Some(o) = changed(&gd.expect, &now, gd.pair)
        {
            gd.armed = false;
            log!("handling: block {:#x} changed at +{o:#x} outside the editor; editing stopped for it", f.block);
        }
        s.status = if gd.armed { Status::Ready } else { Status::Stopped(tr("block changed outside the editor").into()) };
        return;
    }
    if !verdict.ok() {
        let why = verdict.refuse.join("; ");
        note(s, format!("handling: refused block {:#x} (pair +{:#x}): {why}; editor read-only", f.block, f.pair));
        s.status = Status::Refused(why);
        return;
    }
    note(s, format!("handling: block {:#x} validated as the previous game layout; editing enabled", f.block));
    let gd = new_guard(f, now, &verdict);
    s.guards.push(gd);
    s.status = Status::Ready;
}

fn get(f: Found, fl: &Field) -> Option<f32> {
    let a = f.block + rel(f.pair as usize, fl.off) as u64;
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

fn page_fields(p: usize) -> Vec<&'static Field> {
    FIELDS.iter().filter(|x| x.page == p).collect()
}

fn mark(fl: &Field) -> &'static str {
    if fl.ok { "" } else { " ?" }
}

const STATUS: [&str; 5] = ["handling: get in a car", "handling: not detected, read-only", "handling: detected but refused, read-only", "handling: stopped (block changed), read-only", "handling: detected, editable"];

fn status_text(st: &Status) -> &'static str {
    STATUS[match st {
        Status::NoCar => 0,
        Status::NotDetected => 1,
        Status::Refused(_) => 2,
        Status::Stopped(_) => 3,
        Status::Ready => 4,
    }]
}

fn read_only_reason(st: &Status) -> String {
    match st {
        Status::Refused(w) | Status::Stopped(w) => format!("{}: {w}", tr("read-only")),
        _ => tr(status_text(st)).into(),
    }
}

/// Last label drawn per row, shown while a step on the worker holds S.
static SHOWN: Mutex<[String; 10]> = Mutex::new([const { String::new() }; 10]);

/// Drawn on the menu overlay thread, which also runs the keyboard hook: never wait for S. A step
/// holds S across commit (a game-thread call of up to 5 s); blocking here froze the overlay and
/// stalled the low-level keyboard hook for that long. On contention, the row's last label.
pub fn label(i: usize) -> String {
    let k = i - FIRST;
    let mut s = match S.try_lock() {
        Ok(s) => s,
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return SHOWN.lock().unwrap_or_else(|p| p.into_inner()).get(k).cloned().unwrap_or_default(),
    };
    let out = label_locked(&mut s, k);
    drop(s);
    if let Some(c) = SHOWN.lock().unwrap_or_else(|p| p.into_inner()).get_mut(k) {
        c.clone_from(&out);
    }
    out
}

fn label_locked(s: &mut State, k: usize) -> String {
    if s.page == GEARS_PAGE {
        return match k {
            0 => format!("{}: {}  ({}/{})  [{}]", tr("Page"), tr(PAGES[s.page]), s.page + 1, PAGES.len(), crate::handling_gears::status()),
            8 => crate::handling_gears::preset_label(),
            9 => tr("Reset gears to stock").into(),
            _ => crate::handling_gears::row_label(k - 1, ROWS - 3),
        };
    }
    refresh(s, None);
    match k {
        0 => return format!("{}: {}  ({}/{})  [{}]", tr("Page"), tr(PAGES[s.page]), s.page + 1, PAGES.len(), tr(status_text(&s.status))),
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
    let block = s.found.map(|f| f.block);
    let ro = match &s.status {
        Status::Ready if s.guards.iter().any(|g| Some(g.block) == block && g.locked.contains(&fl.off)) => " [locked]",
        Status::Ready => "",
        _ => " [read-only]",
    };
    match s.found.and_then(|f| get(f, fl)) {
        Some(v) => format!("{name}{}{ro}: {:.2}", mark(fl), shown(fl, v)),
        None => format!("{name}: {}", tr("not found")),
    }
}

fn extra_label(x: &Extra, r: usize) -> String {
    let Some(&n) = EXTRA_NAMES.get(r) else { return String::new() };
    let v = match r {
        0 => (if x.gravity { tr("on") } else { tr("off") }).to_string(),
        1 => format!("{:.1}x", x.power),
        2 => if x.vmax <= 0.0 { tr("game").into() } else { format!("{:.0}", x.vmax) },
        3 => (if x.grip { tr("on") } else { tr("off") }).to_string(),
        4 => (if x.burst { tr("on") } else { tr("off") }).to_string(),
        5 => if x.livery < 0 { tr("game").into() } else { x.livery.to_string() },
        _ => COLOURS[x.colour].0.to_string(),
    };
    format!("{} ?: {v}", tr(n))
}

/// The native on the car you are using; the car's handle when it ran.
fn car_native(id: u64, rest: Vec<u64>) -> Option<[u64; 2]> {
    crate::scriptthread::call(move || {
        let p = native(PLAYER_PED_ID, &[])?;
        let v = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).filter(|r| r[0] != 0)?;
        native(id, &[&[v[0], v[1]][..], &rest].concat())?;
        Some([v[0], v[1]])
    })
    .flatten()
}

/// Bits of the physics rows (gravity, power, top speed, grip, tyres) that differ from the game's.
fn changed_bits(x: &Extra) -> u8 {
    let d = [x.gravity != STOCK_X.gravity, x.power != STOCK_X.power, x.vmax != STOCK_X.vmax, x.grip != STOCK_X.grip, x.burst != STOCK_X.burst];
    d.iter().enumerate().fold(0, |m, (i, &b)| m | (u8::from(b) << i))
}

/// Remember that `car` now has the rows in `bits` changed (a row back at the game's value is
/// forgotten). A car with nothing left changed is dropped; the list never grows past MAX_CARS.
fn note_car(cars: &mut Vec<([u64; 2], u8)>, car: [u64; 2], bits: u8, row: usize) {
    let row_bit = if row < 5 { 1u8 << row } else { 0 };
    let i = match cars.iter().position(|c| c.0 == car) {
        Some(i) => i,
        None => {
            cars.push((car, 0));
            cars.len() - 1
        }
    };
    cars[i].1 = (cars[i].1 & !row_bit) | (bits & row_bit);
    if cars[i].1 == 0 {
        cars.remove(i);
    }
    while cars.len() > MAX_CARS {
        cars.remove(0);
    }
}

/// The natives that put the rows in `bits` back to the game's values.
fn undo_calls(bits: u8) -> Vec<(u64, Vec<u64>)> {
    let all = [
        (SET_VEHICLE_GRAVITY, vec![u64::from(STOCK_X.gravity)]),
        (SET_VEHICLE_CHEAT_POWER_INCREASE, vec![fbits(STOCK_X.power)]),
        (SET_OVERRIDE_VEHICLE_MAX_SPEED, vec![fbits(STOCK_X.vmax)]),
        (SET_VEHICLE_REDUCE_GRIP, vec![u64::from(STOCK_X.grip)]),
        (SET_VEHICLE_TYRES_CAN_BURST, vec![u64::from(STOCK_X.burst)]),
    ];
    all.into_iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, c)| c).collect()
}

/// Reset everything and unload: the Extras rows show the game's values again, and every car they
/// changed that is still in the game gets the game's gravity, power, top speed, grip and tyres back.
fn restore_extras() {
    let cars = {
        let mut s = S.lock().unwrap();
        s.x = STOCK_X;
        std::mem::take(&mut s.cars)
    };
    if cars.is_empty() {
        return;
    }
    let n = crate::scriptthread::call(move || {
        let mut n = 0;
        for (car, bits) in cars {
            if car[0] == 0 || native(DOES_ENTITY_EXIST, &car).is_none_or(|r| r[0] & 0xff == 0) {
                continue;
            }
            for (id, rest) in undo_calls(bits) {
                native(id, &[&car[..], &rest].concat());
            }
            n += 1;
        }
        n
    });
    log!("handling: extras put back on {} car(s)", n.map_or("no (script thread closed)".to_string(), |n| n.to_string()));
}

fn fbits(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn step_extra(x: &mut Extra, r: usize, up: bool) -> (String, Option<[u64; 2]>) {
    let mut car = None;
    let out = step_extra_with(x, r, up, |id, rest| {
        car = car_native(id, rest);
        car.is_some()
    });
    (out, car)
}

/// One Extras row step: the next value goes to the car through `send`, and is kept in `x` only
/// when the car took it. On foot nothing changes, so the row keeps showing what the car has.
fn step_extra_with(x: &mut Extra, r: usize, up: bool, send: impl FnOnce(u64, Vec<u64>) -> bool) -> String {
    let mut n = *x;
    let ok = match r {
        0 => {
            n.gravity = !n.gravity;
            send(SET_VEHICLE_GRAVITY, vec![u64::from(n.gravity)])
        }
        1 => {
            n.power = (n.power + if up { 0.5 } else { -0.5 }).clamp(1.0, 50.0);
            send(SET_VEHICLE_CHEAT_POWER_INCREASE, vec![fbits(n.power)])
        }
        2 => {
            n.vmax = (n.vmax + if up { 20.0 } else { -20.0 }).clamp(0.0, 1000.0);
            // 0 hands the limit back to the game
            send(SET_OVERRIDE_VEHICLE_MAX_SPEED, vec![fbits(n.vmax / 3.6)])
        }
        3 => {
            n.grip = !n.grip;
            send(SET_VEHICLE_REDUCE_GRIP, vec![u64::from(n.grip)])
        }
        4 => {
            n.burst = !n.burst;
            send(SET_VEHICLE_TYRES_CAN_BURST, vec![u64::from(n.burst)])
        }
        5 => {
            n.livery = (n.livery + if up { 1 } else { -1 }).clamp(0, 31);
            send(SET_VEHICLE_LIVERY, vec![n.livery as u64])
        }
        6 => {
            n.colour = (n.colour + if up { 1 } else { COLOURS.len() - 1 }) % COLOURS.len();
            let c = COLOURS[n.colour].1;
            send(crate::scriptthread::SET_VEHICLE_TINT_RGB, vec![c[0], c[1], c[2]])
        }
        _ => return String::new(),
    };
    if !ok {
        return tr("get in a car first").into();
    }
    *x = n;
    extra_label(x, r)
}

/// A saved model preset, once per block per process, the first time the block is edited.
fn apply_saved_once(g: &mut Guard) {
    if !std::mem::take(&mut g.fresh) {
        return;
    }
    if let Some(saved) = saved_for(g.key) {
        let p = diff_patches(&g.expect, &saved, g.pair, &g.locked);
        match commit(g, p, "saved model preset") {
            Ok(n) => log!("handling: applied saved preset for model {:#x} ({n} writes)", g.key),
            Err(e) => log!("handling: saved preset for model {:#x} not applied: {e}", g.key),
        }
    }
}

fn apply_preset(g: &mut Guard, k: usize) -> String {
    match k {
        0 => match saved_for(g.key) {
            Some(b) => {
                let p = diff_patches(&g.expect, &b, g.pair, &g.locked);
                match commit(g, p, "saved model preset") {
                    Ok(n) => format!("{} ({n})", tr("saved handling applied")),
                    Err(e) => format!("{}: {e}", tr("refused")),
                }
            }
            None => tr("nothing saved for this model").into(),
        },
        1 => {
            save_for(g.key, &g.expect);
            tr("saved for this model").into()
        }
        _ => {
            let mut p = Vec::new();
            for &(off, v) in PRESETS[k].1 {
                if let Some(fl) = FIELDS.iter().find(|x| x.off == off && !g.locked.contains(&x.off)) {
                    let v = match fl.k {
                        K::Kmh => v / 3.6,
                        _ => v,
                    };
                    p.extend(field_patches(g.pair, fl, v));
                }
            }
            match commit(g, p, "preset") {
                Ok(n) => format!("{}: {} ({n})", tr("preset"), tr(PRESETS[k].0)),
                Err(e) => format!("{}: {e}", tr("refused")),
            }
        }
    }
}

pub fn step(g: &Game, i: usize, up: bool) -> String {
    let k = i - FIRST;
    let gears = S.lock().unwrap().page == GEARS_PAGE;
    if gears && k != 0 {
        // per-car gear ratios: their own guarded path, never the V block's
        let st = crate::handling_gears::attach(g, crate::vehx::my_vehicle(g));
        return match k {
            8 => crate::handling_gears::step_preset(up),
            9 => crate::handling_gears::reset(),
            _ if st.starts_with("gears: get") => st,
            _ => crate::handling_gears::step_row(k - 1, up),
        };
    }
    let extra = {
        let s = S.lock().unwrap();
        (s.page == EXTRAS && (1..=7).contains(&k)).then_some(s.x)
    };
    if let Some(mut x) = extra {
        // script-thread commands: run without S held, store the new values after
        let (out, car) = step_extra(&mut x, k - 1, up);
        let mut s = S.lock().unwrap();
        s.x = x;
        if let Some(car) = car {
            note_car(&mut s.cars, car, changed_bits(&x), k - 1);
        }
        return out;
    }
    // ask the script thread for your car before taking S: the overlay thread's labels wait on S
    let needs_car = k != 0;
    let mine = if needs_car { crate::vehx::my_vehicle(g) } else { None };
    let mut s = S.lock().unwrap();
    s.game = Some(*g);
    if k == 0 {
        s.page = (s.page + if up { 1 } else { PAGES.len() - 1 }) % PAGES.len();
        let line = format!("{}: {}", tr("Page"), tr(PAGES[s.page]));
        if s.page == GEARS_PAGE {
            drop(s);
            return format!("{line}: {}", crate::handling_gears::attach(g, crate::vehx::my_vehicle(g)));
        }
        return line;
    }
    refresh(&mut s, Some(mine));
    if s.status != Status::Ready {
        return read_only_reason(&s.status);
    }
    let (page, preset, block) = (s.page, s.preset, s.found.map(|f| f.block));
    let Some(gd) = s.guards.iter_mut().find(|g| Some(g.block) == block && g.armed) else { return tr("handling: not detected, read-only").into() };
    if k == 9 {
        let p = diff_patches(&gd.expect, &gd.stock, gd.pair, &gd.locked);
        return match commit(gd, p, "reset") {
            Ok(0) => tr("already stock").into(),
            Ok(_) => tr("handling back to stock").into(),
            Err(e) => format!("{}: {e}", tr("could not reset")),
        };
    }
    apply_saved_once(gd);
    if k == 8 {
        let preset = (preset + if up { 1 } else { PRESETS.len() - 1 }) % PRESETS.len();
        let r = apply_preset(gd, preset);
        s.preset = preset;
        return r;
    }
    if page == PRESET_PAGE {
        return if k - 1 < PRESETS.len() { apply_preset(gd, k - 1) } else { String::new() };
    }
    let Some(fl) = page_fields(page).get(k - 1).copied() else { return String::new() };
    if fl.k == K::Arr {
        return tr("read only").into();
    }
    if gd.locked.contains(&fl.off) {
        return tr("locked: stock value looks wrong, not written").into();
    }
    let raw = raw_of(&gd.expect, gd.pair, fl);
    // work in the units field_patches() takes: plain for most, front share for bias, degrees for angles
    let cur = units(fl, raw);
    let n = (cur + if up { fl.d } else { -fl.d }).clamp(fl.lo, fl.hi);
    let r = commit(gd, field_patches(gd.pair, fl, n), fl.name);
    log!("handling: {} {cur} -> {n} at {:#x}+{:#x}: {}", fl.name, gd.block, rel(gd.pair, fl.off), if r.is_ok() { "written" } else { "refused" });
    let shown = match fl.k {
        K::Kmh => n * 3.6,
        _ => n,
    };
    match r {
        Ok(_) => format!("{}{}: {:.2}", tr(fl.name), mark(fl), shown),
        Err(e) => format!("{}: {e}", tr("could not write")),
    }
}

/// On unload and "Reset everything": every block written to goes back to its stock bytes, through the
/// same checks as any write. A block that changed outside the editor is left as it is (logged).
pub fn restore_all() {
    crate::handling_gears::restore_all();
    restore_extras();
    let mut s = S.lock().unwrap();
    for g in s.guards.iter_mut() {
        let p = diff_patches(&g.expect, &g.stock, g.pair, &g.locked);
        if p.is_empty() {
            continue;
        }
        match commit(g, p, "restore") {
            Ok(n) => log!("handling: restored {:#x} to stock ({n} writes)", g.block),
            Err(e) => log!("handling: could not restore {:#x}: {e}", g.block),
        }
    }
}

fn presets_file() -> Option<std::path::PathBuf> {
    crate::log::beside("handling-presets.txt")
}

/// Lines "model-hash hex-bytes", one per model.
fn saved_for(key: u32) -> Option<Vec<u8>> {
    let key = format!("{key:08x}");
    let text = std::fs::read_to_string(presets_file()?).ok()?;
    text.lines().find_map(|l| l.split_once(' ').filter(|(k, _)| *k == key).and_then(|(_, h)| unhex(h)))
}

fn save_for(key: u32, b: &[u8]) {
    let Some(path) = presets_file() else { return };
    let key = format!("{key:08x}");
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
    FIELDS.iter().map(|f| f.name).chain(PAGES).chain(EXTRA_NAMES).chain(PRESETS.iter().map(|p| p.0)).chain(STATUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(b: &mut [u8], o: usize, v: f32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn apply(b: &mut [u8], p: Vec<Patch>) {
        for (o, x) in p {
            b[o..o + x.len()].copy_from_slice(&x);
        }
    }

    fn field(off: i64) -> &'static Field {
        FIELDS.iter().find(|f| f.off == off).unwrap()
    }

    #[test]
    fn extras_change_only_when_the_car_takes_them() {
        let mut x = STOCK_X;
        // on foot: every row says so and nothing moves, so the next press in a car is not a no-op
        for r in 0..7 {
            assert_eq!(step_extra_with(&mut x, r, true, |_, _| false), tr("get in a car first"));
        }
        assert_eq!((x.gravity, x.power, x.vmax, x.grip, x.burst, x.livery, x.colour), (true, 1.0, 0.0, false, true, -1, 0));
        // in a car: the value sent is the one kept
        let mut sent = Vec::new();
        step_extra_with(&mut x, 0, true, |id, a| {
            sent.push((id, a));
            true
        });
        assert_eq!(sent, [(SET_VEHICLE_GRAVITY, vec![0])]);
        assert!(!x.gravity);
        step_extra_with(&mut x, 1, false, |_, _| true);
        assert_eq!(x.power, 1.0, "power never goes under 1x");
        step_extra_with(&mut x, 5, false, |_, _| true);
        assert_eq!(x.livery, 0, "from the game's livery, Left picks the first");
        step_extra_with(&mut x, 6, false, |_, _| true);
        assert_eq!(x.colour, COLOURS.len() - 1);
        assert_eq!(step_extra_with(&mut x, 7, true, |_, _| panic!("no row 7")), "");
    }

    #[test]
    fn extras_undo_only_what_each_car_still_has_changed() {
        let (a, b) = ([0x100, 0], [0x200, 0]);
        let mut cars = Vec::new();
        let mut x = STOCK_X;
        x.gravity = false;
        note_car(&mut cars, a, changed_bits(&x), 0);
        x.power = 2.0;
        note_car(&mut cars, a, changed_bits(&x), 1);
        assert_eq!(cars, [(a, 0b11)]);
        // the same rows on another car: that car only has power changed by its own press
        note_car(&mut cars, b, changed_bits(&x), 1);
        assert_eq!(cars, [(a, 0b11), (b, 0b10)]);
        // gravity back on in car a: only power is left to undo there
        x.gravity = true;
        note_car(&mut cars, a, changed_bits(&x), 0);
        assert_eq!(cars, [(a, 0b10), (b, 0b10)]);
        // livery and colour are not undone, and do not add a car
        note_car(&mut cars, [0x300, 0], changed_bits(&x) & 0, 5);
        assert_eq!(cars.len(), 2);
        // power back to 1x in car b: nothing left there
        x.power = 1.0;
        note_car(&mut cars, b, changed_bits(&x), 1);
        assert_eq!(cars, [(a, 0b10)]);
        let calls = undo_calls(0b10);
        assert_eq!(calls, [(SET_VEHICLE_CHEAT_POWER_INCREASE, vec![u64::from(1.0f32.to_bits())])]);
        assert_eq!(undo_calls(0b1_1111).len(), 5);
        assert!(undo_calls(0b1_1111).contains(&(SET_VEHICLE_TYRES_CAN_BURST, vec![1])));
        for i in 0..40 {
            note_car(&mut cars, [0x1000 + i, 0], 1, 0);
        }
        assert_eq!(cars.len(), MAX_CARS);
        assert_eq!(cars.last().unwrap().0, [0x1000 + 39, 0]);
    }

    /// A synthetic the previous game-layout CHandlingData (every field mid-range, V-like core values) that should pass.
    fn v_block() -> Vec<u8> {
        let mut b = vec![0u8; SPAN];
        for fl in FIELDS.iter().filter(|f| width(f.k) > 0) {
            apply(&mut b, field_patches(0x64, fl, (fl.lo + fl.hi) / 2.0));
        }
        b[0x08..0x0c].copy_from_slice(&0xC1E9_08D2u32.to_le_bytes());
        put(&mut b, 0x0c, 1400.0);
        put(&mut b, 0x60, 0.32);
        apply(&mut b, field_patches(0x64, field(0x68), 160.0 / 3.6));
        b[0x50..0x54].copy_from_slice(&6u32.to_le_bytes());
        put(&mut b, 0x6c, 1.0);
        b
    }

    #[test]
    fn synthetic_v_block_passes() {
        let b = v_block();
        assert_eq!(shape(0x1000, &b).map(|f| f.pair), Some(0x64));
        let v = validate(&b, 0x64);
        assert!(v.ok(), "{:?}", v.refuse);
        assert!(v.locked.is_empty(), "{:?}", v.locked);
    }

    #[test]
    fn refuses_bad_core_values() {
        for (o, x) in [(0x0c, f32::NAN), (0x0c, 10.0), (0x0c, 1e7), (0x60, f32::INFINITY), (0x6c, 0.0), (0x6c, -1.0)] {
            let mut b = v_block();
            put(&mut b, o, x);
            assert!(!validate(&b, 0x64).ok(), "+{o:#x} = {x} should refuse");
        }
        let mut b = v_block();
        b[0x50..0x54].copy_from_slice(&0u32.to_le_bytes());
        assert!(!validate(&b, 0x64).ok());
        let mut b = v_block();
        put(&mut b, 0x64, 50.0); // top no longer 1.2 x initial
        assert!(!validate(&b, 0x64).ok());
    }

    #[test]
    fn refuses_broken_inverse_slot() {
        let mut b = v_block();
        put(&mut b, 0x8c, 0.5); // grip max's 1/x slot
        let v = validate(&b, 0x64);
        assert!(!v.ok() && v.refuse.iter().any(|r| r.contains("Grip max")), "{:?}", v.refuse);
    }

    #[test]
    fn refuses_shifted_pair_and_short_read() {
        assert!(!validate(&v_block(), 0x68).ok());
        assert!(!validate(&v_block()[..0x100], 0x64).ok());
    }

    #[test]
    fn refuses_new_chassis_signature() {
        // banshee's Chassis+0x08 bytes from HANDLING.md section 6: mass 1565, drag about 0.0005
        let mut b = v_block();
        b[0x08..0x10].copy_from_slice(&[0x00, 0xa0, 0xc3, 0x44, 0x85, 0xb1, 0x05, 0x3a]);
        assert!(looks_like_vi_chassis(&b));
        assert!(shape(0x1000, &b).is_none());
        assert!(!validate(&b, 0x64).ok());
        assert!(!looks_like_vi_chassis(&v_block()));
    }

    #[test]
    fn locks_soft_fields_without_refusing() {
        let mut b = v_block();
        put(&mut b, 0x40, 1e9); // percent submerged
        put(&mut b, 0x48, 1.5); // drive bias front/rear no longer sum to 2
        let v = validate(&b, 0x64);
        assert!(v.ok(), "{:?}", v.refuse);
        assert_eq!(v.locked, vec![0x40, 0x48]);
    }

    #[test]
    fn detects_changes_in_watched_bytes_only() {
        let a = v_block();
        let mut b = a.clone();
        b[0x1f0] ^= 0xff; // not a field
        assert_eq!(changed(&a, &b, 0x64), None);
        b[0x0e] ^= 0x01; // mass
        assert_eq!(changed(&a, &b, 0x64), Some(0x0c));
    }

    #[test]
    fn plan_checks_writes() {
        let a = v_block();
        let after = plan(&a, 0x64, &[], &field_patches(0x64, field(0x0c), 2000.0)).unwrap();
        assert_eq!(f32_at(&after, 0x0c), 2000.0);
        // breaks top = 1.2 x initial
        assert!(plan(&a, 0x64, &[], &[(0x68, 40.0f32.to_le_bytes().to_vec())]).is_err());
        // outside any field, and the model hash
        assert!(plan(&a, 0x64, &[], &[(0x1f0, vec![0; 4])]).is_err());
        assert!(plan(&a, 0x64, &[], &[(0x08, vec![0; 4])]).is_err());
        // a locked field is never written
        assert!(plan(&a, 0x64, &[0x40], &field_patches(0x64, field(0x40), 50.0)).is_err());
        assert!(plan(&a, 0x64, &[], &field_patches(0x64, field(0x40), 50.0)).is_ok());
        // top speed writes both slots and stays valid
        let after = plan(&a, 0x64, &[], &field_patches(0x64, field(0x68), 100.0 / 3.6)).unwrap();
        assert!(validate(&after, 0x64).ok());
        assert!((f32_at(&after, 0x64) - 1.2 * f32_at(&after, 0x68)).abs() < 1e-4);
    }

    #[test]
    fn diff_patches_restore_stock() {
        let stock = v_block();
        let mut edited = stock.clone();
        for off in [0x0c, 0x88, 0x40, 0x68] {
            let f = field(off);
            apply(&mut edited, field_patches(0x64, f, f.lo));
        }
        assert!(changed(&stock, &edited, 0x64).is_some());
        let p = diff_patches(&edited, &stock, 0x64, &[]);
        let back = plan(&edited, 0x64, &[], &p).unwrap();
        assert_eq!(changed(&stock, &back, 0x64), None);
        assert!(diff_patches(&stock, &stock, 0x64, &[]).is_empty());
        assert!(diff_patches(&edited, &stock, 0x64, &[0x40]).iter().all(|(o, _)| *o != 0x40));
    }
}
