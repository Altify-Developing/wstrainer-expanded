// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// Handling editor: the car you are in (or next to) points at its model's handling block. The block
// has no readable names in the image, so it is found by shape: a mass, then a pair of floats where
// the first is 1.2 times the second (top speed and its derived copy), with a gear count before it.
// Field offsets are taken relative to that pair. Edits change every car of the same model, as the
// block is shared; "Reset to stock" puts back what was there when we first touched it.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::{ptr_ok, read, read_bytes};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const FIRST: usize = 150;
pub const ROWS: usize = 10;
const SPAN: usize = 0x200;

enum At {
    Abs(u64),
    Pair(i64),
}

// label, where, step, min, max, shown as (scale)
const FIELDS: [(&str, At, f32, f32, f32, f32); 9] = [
    ("Mass (kg)", At::Abs(0x0c), 100.0, 50.0, 100_000.0, 1.0),
    ("Drive force", At::Pair(-4), 0.05, 0.01, 10.0, 1.0),
    // within shape()'s 3..150 m/s, or the block is no longer found (and cannot be reset)
    ("Top speed (km/h)", At::Pair(4), 10.0 / 3.6, 3.0, 150.0, 3.6),
    ("Brake force", At::Pair(8), 0.1, 0.01, 10.0, 1.0),
    ("Grip max", At::Pair(0x24), 0.1, 0.1, 10.0, 1.0),
    ("Grip min", At::Pair(0x2c), 0.1, 0.1, 10.0, 1.0),
    ("Suspension force", At::Pair(0x58), 0.2, 0.1, 20.0, 1.0),
    ("Downforce", At::Abs(0x14), 0.5, 0.0, 100.0, 1.0),
    ("Centre of mass height", At::Abs(0x28), 0.05, -2.0, 2.0, 1.0),
];

#[derive(Clone, Copy, Default)]
struct Found {
    block: u64,
    pair: u64,
}

struct State {
    game: Option<Game>,
    at: Option<Instant>,
    found: Option<Found>,
    slot: u64,
    stock: Vec<(u64, Vec<u8>)>,
}

static S: Mutex<State> = Mutex::new(State { game: None, at: None, found: None, slot: 0, stock: Vec::new() });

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

fn addr(f: Found, k: usize) -> u64 {
    match FIELDS[k].1 {
        At::Abs(o) => f.block + o,
        At::Pair(d) => f.block.wrapping_add_signed(f.pair as i64 + d),
    }
}

fn put(at: u64, v: f32) -> bool {
    crate::gamethread::call(move || unsafe { (at as *mut f32).write_unaligned(v) }).is_some()
}

pub fn label(i: usize) -> String {
    let k = i - FIRST;
    if k == FIELDS.len() {
        return tr("Reset to stock").into();
    }
    let mut s = S.lock().unwrap();
    refresh(&mut s, false);
    let name = tr(FIELDS[k].0);
    match s.found.and_then(|f| read::<f32>(addr(f, k))) {
        Some(v) => format!("{name}: {:.2}", v * FIELDS[k].5),
        None => format!("{name}: {}", tr("not found")),
    }
}

pub fn step(g: &Game, i: usize, up: bool) -> String {
    let k = i - FIRST;
    let mut s = S.lock().unwrap();
    s.game = Some(*g);
    refresh(&mut s, true);
    let Some(f) = s.found else { return tr("handling not found: get in a car").into() };
    if !s.stock.iter().any(|x| x.0 == f.block) {
        // stock kept in a file for this game process, so a hot-reload does not take edited values as stock
        if let Some(b) = stock_from_file(f.block).or_else(|| read_bytes(f.block, SPAN)) {
            stock_to_file(f.block, &b);
            s.stock.push((f.block, b));
        }
    }
    if k == FIELDS.len() {
        let Some((_, b)) = s.stock.iter().find(|x| x.0 == f.block) else { return tr("nothing to reset").into() };
        let mut ok = true;
        for j in 0..FIELDS.len() {
            let a = addr(f, j);
            ok &= put(a, f32_at(b, (a - f.block) as usize));
        }
        ok &= put(f.block + f.pair, f32_at(b, f.pair as usize));
        return if ok { tr("handling back to stock").into() } else { tr("could not write").into() };
    }
    let (name, _, d, lo, hi, scale) = FIELDS[k];
    let a = addr(f, k);
    let Some(v) = read::<f32>(a).filter(|v| v.is_finite()) else { return tr("not found").into() };
    let n = (v + if up { d } else { -d }).clamp(lo, hi);
    let mut ok = put(a, n);
    if let At::Pair(4) = FIELDS[k].1 {
        ok &= put(f.block + f.pair, n * 1.2);
    }
    log!("handling: {name} {v} -> {n} at {a:#x}");
    if ok { format!("{}: {:.2}", tr(name), n * scale) } else { tr("could not write").into() }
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
    lines.push(format!("{pid} {block:x} {}", b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    let _ = std::fs::write(path, lines.join("
") + "
");
}

fn unhex(h: &str) -> Option<Vec<u8>> {
    (h.len() == SPAN * 2).then_some(())?;
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect()
}

pub fn remember(g: &Game) {
    S.lock().unwrap().game = Some(*g);
}

pub fn names() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map(|f| f.0)
}
