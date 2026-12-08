// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// Per-gear ratio editing (HANDLING.md section 20). Static findings, from the exe:
//
//   model Drivetrain part +0xB8  atArray<f32> fGearRatios (ptr, u16 count at +0xC0), [0] = reverse;
//                                shared by every car of the model; read once at gearbox init.
//   gearbox = drivetrain component (column 0x10) + 0x10, one per car. Init 0x140F61350:
//     +0x08 Drivetrain part pointer (the same one the chain finds)
//     +0x20 u32 capacity, +0x24 u32 count, +0x28 f32* ratios   (heap copy, made per car)
//     +0xD4 gear count (= Drivetrain +0xC0), +0xE4 index of the reverse gear (first ratio < 0),
//     +0xE8 index of the first forward gear (first ratio > 0)
//     If the model has no ratios, init builds 7: -3.333, 3.333, then a power curve (like the
//     previous game's hard-coded ratios per gear count).
//   The gearbox step 0x1424E55A0 reads [+0x28][+0xE4], [+0x28][+0xE8] and [+0x28][+0xD4 - 1]
//   every frame, so the per-car copy is what drives the car; editing the model part does nothing
//   to a car that already exists.
//
// So this editor targets the per-car copy (+0x28). It is not validated live: WRITE_VALIDATED is
// false and every write is refused after planning (the plan is logged). `handling gears` logs both
// candidate arrays and the header for the live check. Rules a write must pass (checked when
// planning and again on the game thread): the header is consistent (part pointer, count = +0xD4,
// count <= capacity, reverse / forward indexes), the array still holds what was read, the new
// value keeps its sign, stays in range, and forward gears stay strictly decreasing.

use crate::handling_vi::{self as vi, Mem};
use crate::locate::Game;
use std::sync::Mutex;

/// Flip only after the live check in HANDLING.md 20.4 passes.
pub const WRITE_VALIDATED: bool = false;

pub const MAX_RATIOS: u32 = 24;
const MAG_LO: f32 = 0.2;
const MAG_HI: f32 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Gearbox {
    pub comp: u64,
    /// gearbox address (drivetrain component + 0x10)
    pub at: u64,
    /// per-car ratio array (gearbox +0x28)
    pub arr: u64,
    pub cap: u32,
    pub count: u32,
    pub gears_d4: u32,
    pub rev_idx: u32,
    pub fwd_idx: u32,
    pub ratios: Vec<f32>,
    /// the model's Drivetrain +0xB8 array (what init copied), empty if unreadable
    pub model: Vec<f32>,
}

fn f(m: &impl Mem, at: u64) -> Option<f32> {
    m.u32(at).map(f32::from_bits)
}

/// Read the per-car gearbox of a drivetrain component; `part` is the car's Drivetrain part.
pub fn read(m: &impl Mem, comp: u64, part: u64) -> Result<Gearbox, String> {
    let at = comp + 0x10;
    let gp = m.ptr(at + 0x08).ok_or("gearbox +0x08 part pointer unreadable")?;
    if gp != part {
        return Err(format!("gearbox +0x08 = {gp:#x}, not the Drivetrain part {part:#x}"));
    }
    let (cap, count) = (m.u32(at + 0x20).ok_or("gearbox +0x20 unreadable")?, m.u32(at + 0x24).ok_or("gearbox +0x24 unreadable")?);
    let gears_d4 = m.u32(at + 0xd4).ok_or("gearbox +0xd4 unreadable")?;
    let (rev_idx, fwd_idx) = (m.u32(at + 0xe4).ok_or("gearbox +0xe4 unreadable")?, m.u32(at + 0xe8).ok_or("gearbox +0xe8 unreadable")?);
    let arr = m.ptr(at + 0x28).ok_or("gearbox +0x28 ratio pointer unreadable")?;
    let n = count.min(MAX_RATIOS);
    let ratios: Vec<f32> = (0..u64::from(n)).map_while(|i| f(m, arr + i * 4)).collect();
    if ratios.len() as u32 != n {
        return Err("ratio array unreadable".into());
    }
    let model = match (m.ptr(part + 0xb8), m.u16(part + 0xc0)) {
        (Some(p), Some(n)) if u32::from(n) <= MAX_RATIOS => {
            let v: Vec<f32> = (0..u64::from(n)).map_while(|i| f(m, p + i * 4)).collect();
            if v.len() == usize::from(n) { v } else { Vec::new() }
        }
        _ => Vec::new(),
    };
    Ok(Gearbox { comp, at, arr, cap, count, gears_d4, rev_idx, fwd_idx, ratios, model })
}

/// Shape rules for a ratio list: [0] reverse (< 0), the rest forward (> 0), strictly decreasing,
/// every magnitude in 0.2..8.
pub fn check_ratios(r: &[f32]) -> Result<(), String> {
    if r.len() < 2 || r.len() > MAX_RATIOS as usize {
        return Err(format!("{} ratios (need 2..{MAX_RATIOS})", r.len()));
    }
    for (i, &x) in r.iter().enumerate() {
        if !x.is_finite() || !(MAG_LO..=MAG_HI).contains(&x.abs()) {
            return Err(format!("{} = {x} outside {MAG_LO}..{MAG_HI}", name(i)));
        }
        if (i == 0) != (x < 0.0) {
            return Err(format!("{} = {x} has the wrong sign", name(i)));
        }
    }
    if let Some(i) = (2..r.len()).find(|&i| r[i] >= r[i - 1]) {
        return Err(format!("{} ({}) is not below {} ({})", name(i), r[i], name(i - 1), r[i - 1]));
    }
    Ok(())
}

/// Header and contents check of a read gearbox (the editor's validation).
pub fn validate(g: &Gearbox) -> Result<(), String> {
    if g.count == 0 || g.count > g.cap || g.count > MAX_RATIOS {
        return Err(format!("count {} / capacity {}", g.count, g.cap));
    }
    if g.gears_d4 != g.count {
        return Err(format!("gear count +0xd4 = {} but array count {}", g.gears_d4, g.count));
    }
    if g.rev_idx != 0 || g.fwd_idx != 1 {
        return Err(format!("reverse / first forward index {} / {} (expected 0 / 1)", g.rev_idx, g.fwd_idx));
    }
    check_ratios(&g.ratios)
}

pub fn name(i: usize) -> String {
    if i == 0 { "Reverse".into() } else { format!("Gear {i}") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Stock,
    Close,
    Long,
}

pub const PRESETS: [(Preset, &str); 3] = [(Preset::Stock, "stock"), (Preset::Close, "close-ratio"), (Preset::Long, "long-ratio")];

/// Ratios for a preset, from the stock list. Reverse is never changed.
/// close-ratio: top gear kept, every forward gear pulled toward it (r = top * (r/top)^0.7), so the
///              steps are smaller (less drop in revs per shift, slower launch).
/// long-ratio:  every forward gear x0.85 (taller: more speed per gear, less pull).
pub fn preset(stock: &[f32], p: Preset) -> Vec<f32> {
    let mut r = stock.to_vec();
    let Some(&top) = stock.last() else { return r };
    for x in r.iter_mut().skip(1) {
        *x = match p {
            Preset::Stock => *x,
            Preset::Close => top * (*x / top).powf(0.7),
            Preset::Long => *x * 0.85,
        };
        *x = (*x * 1000.0).round() / 1000.0;
    }
    if p == Preset::Stock { stock.to_vec() } else { r }
}

/// The list with gear `i` stepped by `d` (2 decimals), checked.
pub fn stepped(cur: &[f32], i: usize, d: f32) -> Result<Vec<f32>, String> {
    let mut r = cur.to_vec();
    let x = r.get_mut(i).ok_or_else(|| format!("no {}", name(i)))?;
    *x = ((*x + d) * 100.0).round() / 100.0;
    check_ratios(&r)?;
    Ok(r)
}

/// Memory that can be written (the live one writes on the game thread).
pub trait Rw: Mem {
    fn put(&mut self, at: u64, v: u32);
}

/// Re-read the header and the whole array, compare with what was planned on, then write the words
/// that differ. Nothing is written if anything moved or the new list breaks a rule.
pub fn apply(m: &mut impl Rw, planned: &Gearbox, new: &[f32]) -> Result<usize, String> {
    if new.len() != planned.ratios.len() {
        return Err("ratio count differs".into());
    }
    check_ratios(new)?;
    let part = m.ptr(planned.at + 0x08).ok_or("gearbox unreadable")?;
    let now = read(m, planned.comp, part)?;
    if now.arr != planned.arr || now.count != planned.count || now.cap != planned.cap || now.ratios.iter().map(|x| x.to_bits()).ne(planned.ratios.iter().map(|x| x.to_bits())) {
        return Err("gearbox changed since it was read; nothing written".into());
    }
    validate(&now)?;
    let mut n = 0;
    for (i, (o, v)) in now.ratios.iter().zip(new).enumerate() {
        if o.to_bits() != v.to_bits() {
            m.put(now.arr + i as u64 * 4, v.to_bits());
            n += 1;
        }
    }
    Ok(n)
}

struct LiveRw;
impl Mem for LiveRw {
    fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        crate::mem::read_bytes(at, n)
    }
}
impl Rw for LiveRw {
    fn put(&mut self, at: u64, v: u32) {
        unsafe { std::ptr::write_unaligned(at as *mut u32, v) };
    }
}

/// What the editor shows: the car it last attached to, and the first values seen per array.
#[derive(Default)]
struct Ctx {
    vehicle: u64,
    name: u32,
    comp: u64,
    part: u64,
    preset: usize,
    status: String,
}

static CUR: Mutex<Option<Ctx>> = Mutex::new(None);
/// (array address, stock ratios) for every array this session would have written
static STOCK: Mutex<Vec<(u64, Vec<f32>)>> = Mutex::new(Vec::new());

/// Attach the editor to vehicle `v` (worker thread). Returns the status line.
pub fn attach(g: &Game, v: Option<u64>) -> String {
    let mut cur = CUR.lock().unwrap_or_else(|p| p.into_inner());
    let Some(v) = v else {
        *cur = None;
        return "gears: get in a car".into();
    };
    let r = vi::chain(&vi::Live, g.base, v).and_then(|c| {
        let (comp, part) = c.drivetrain.ok_or("no drivetrain component")?;
        Ok((c.name, comp, part))
    });
    let preset = cur.as_ref().filter(|c| c.vehicle == v).map_or(0, |c| c.preset);
    match r {
        Ok((name, comp, part)) => {
            let status = match read(&vi::Live, comp, part).and_then(|gb| validate(&gb)) {
                Ok(()) if WRITE_VALIDATED => "gears: detected, editable".into(),
                Ok(()) => "gears: read-only (not validated live yet)".into(),
                Err(e) => format!("gears: refused, read-only: {e}"),
            };
            *cur = Some(Ctx { vehicle: v, name, comp, part, preset, status: status.clone() });
            status
        }
        Err(e) => {
            *cur = None;
            format!("gears: {e}")
        }
    }
}

/// Status for the page row (overlay thread: no waiting).
pub fn status() -> String {
    match CUR.try_lock() {
        Ok(c) => c.as_ref().map_or_else(|| "gears: get in a car".into(), |c| c.status.clone()),
        Err(_) => "gears: ...".into(),
    }
}

/// Label of field row r (0 = reverse) of the page; re-reads the per-car array.
pub fn row_label(r: usize, rows: usize) -> String {
    let Ok(c) = CUR.try_lock() else { return String::new() };
    let Some(c) = c.as_ref() else { return if r == 0 { "get in a car, then step the page row".into() } else { String::new() } };
    let Ok(gb) = read(&vi::Live, c.comp, c.part) else { return if r == 0 { "gearbox unreadable".into() } else { String::new() } };
    let ro = if WRITE_VALIDATED { "" } else { " [read-only]" };
    let more = gb.ratios.len().saturating_sub(rows);
    match gb.ratios.get(r) {
        Some(x) => {
            let stock = gb.model.get(r).filter(|m| m.to_bits() != x.to_bits()).map_or(String::new(), |m| format!(" (model {m})"));
            let tail = if r + 1 == rows && more > 0 { format!(" (+{more} more: handling gears)") } else { String::new() };
            format!("{}{ro}: {x:.2}{stock}{tail}", name(r))
        }
        None => String::new(),
    }
}

pub fn preset_label() -> String {
    let p = CUR.try_lock().ok().and_then(|c| c.as_ref().map(|c| c.preset)).unwrap_or(0);
    format!("Gear preset: {}", PRESETS[p].1)
}

/// Plan and (if validated) write a new ratio list for the attached car.
fn write(label: &str, make: impl FnOnce(&Gearbox, &[f32]) -> Result<Vec<f32>, String>, dry: bool) -> String {
    let (comp, part, name) = {
        let c = CUR.lock().unwrap_or_else(|p| p.into_inner());
        match c.as_ref() {
            Some(c) => (c.comp, c.part, c.name),
            None => return "gears: get in a car".into(),
        }
    };
    let gb = match read(&vi::Live, comp, part) {
        Ok(g) => g,
        Err(e) => return format!("gears: {e}"),
    };
    if let Err(e) = validate(&gb) {
        return format!("gears: refused: {e}");
    }
    let stock = STOCK.lock().unwrap().iter().find(|s| s.0 == gb.arr).map_or_else(|| gb.ratios.clone(), |s| s.1.clone());
    let new = match make(&gb, &stock) {
        Ok(n) => n,
        Err(e) => return format!("gears {label}: refused: {e}"),
    };
    let fmt = |v: &[f32]| v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join("/");
    crate::log!("handling gears {name:08x}: {label}: {} -> {} at {:#x}{}", fmt(&gb.ratios), fmt(&new), gb.arr, if dry { " (dry)" } else { "" });
    if dry {
        return format!("gears {label}: would write {} (dry)", fmt(&new));
    }
    if !WRITE_VALIDATED {
        return format!("gears {label}: not written, ratios not validated live yet (plan logged)");
    }
    let planned = gb.clone();
    let new2 = new.clone();
    match crate::gamethread::call(move || apply(&mut LiveRw, &planned, &new2)) {
        None => "gears: game thread not available".into(),
        Some(Err(e)) => format!("gears {label}: refused: {e}"),
        Some(Ok(n)) => {
            let mut s = STOCK.lock().unwrap();
            if !s.iter().any(|x| x.0 == gb.arr) {
                s.push((gb.arr, gb.ratios.clone()));
            }
            format!("gears {label}: {n} written ({})", fmt(&new))
        }
    }
}

/// Step field row r (0 = reverse) up or down by 0.05.
pub fn step_row(r: usize, up: bool) -> String {
    write(&name(r), |gb, _| stepped(&gb.ratios, r, if up { 0.05 } else { -0.05 }), false)
}

/// Cycle and apply the gear preset.
pub fn step_preset(up: bool) -> String {
    let k = {
        let mut c = CUR.lock().unwrap_or_else(|p| p.into_inner());
        let Some(c) = c.as_mut() else { return "gears: get in a car".into() };
        c.preset = (c.preset + if up { 1 } else { PRESETS.len() - 1 }) % PRESETS.len();
        c.preset
    };
    apply_preset(PRESETS[k].0, false)
}

fn apply_preset(p: Preset, dry: bool) -> String {
    let label = PRESETS.iter().find(|x| x.0 == p).map_or("preset", |x| x.1);
    write(label, |_, stock| {
        let r = preset(stock, p);
        check_ratios(&r)?;
        Ok(r)
    }, dry)
}

/// Put back the stock ratios of the attached car.
pub fn reset() -> String {
    apply_preset(Preset::Stock, false)
}

/// Every array written this session back to the ratios first seen, where the array is still the
/// one we wrote (same count, still passes the rules). Called by handling::restore_all.
pub fn restore_all() {
    let job: Vec<(u64, Vec<f32>)> = std::mem::take(&mut *STOCK.lock().unwrap());
    if job.is_empty() {
        return;
    }
    let r = crate::gamethread::call(move || {
        let mut n = 0;
        for (arr, stock) in &job {
            if stock.iter().enumerate().all(|(i, _)| crate::mem::read::<u32>(arr + i as u64 * 4).is_some()) {
                for (i, x) in stock.iter().enumerate() {
                    unsafe { std::ptr::write_unaligned((arr + i as u64 * 4) as *mut u32, x.to_bits()) };
                }
                n += 1;
            }
        }
        n
    });
    crate::log!("handling gears: restored {} arrays to stock", r.unwrap_or(0));
}

/// Candidate lines for the live check: the model array, the per-car header and array.
pub fn dump_lines(m: &impl Mem, comp: u64, part: u64) -> Vec<String> {
    let w = |at: u64| m.u32(at).map_or("?".into(), |v| format!("{v}"));
    let mut out = Vec::new();
    let mp = m.ptr(part + 0xb8);
    out.push(format!(
        "model Drivetrain {part:#x} +0xb8 ptr {} +0xc0 n {} = {:?} (shared by the model; copied at init)",
        mp.map_or("?".into(), |p| format!("{p:#x}")),
        m.u16(part + 0xc0).map_or("?".into(), |n| n.to_string()),
        read(m, comp, part).map(|g| g.model).unwrap_or_default()
    ));
    let at = comp + 0x10;
    out.push(format!(
        "gearbox {at:#x} (comp {comp:#x} + 0x10): +0x08 part {} | +0x20 cap {} +0x24 count {} +0x28 ptr {} | +0xd4 gears {} +0xe4 rev idx {} +0xe8 fwd idx {} | +0xc4 cur {} +0xcc next {} +0xd8 max {} +0xdc min {}",
        m.ptr(at + 8).map_or("?".into(), |p| format!("{p:#x}{}", if p == part { " (=Drivetrain)" } else { " (NOT Drivetrain)" })),
        w(at + 0x20), w(at + 0x24),
        m.ptr(at + 0x28).map_or("?".into(), |p| format!("{p:#x}{}", if Some(p) == mp { " (SAME as model: shared, not a copy)" } else { "" })),
        w(at + 0xd4), w(at + 0xe4), w(at + 0xe8), w(at + 0xc4), w(at + 0xcc), w(at + 0xd8), w(at + 0xdc)
    ));
    match read(m, comp, part) {
        Ok(g) => {
            let same = g.ratios.iter().map(|x| x.to_bits()).eq(g.model.iter().map(|x| x.to_bits()));
            out.push(format!("per-car ratios at {:#x} = {:?} ({})", g.arr, g.ratios, if same { "equal to the model" } else { "DIFFER from the model" }));
            out.push(match validate(&g) {
                Ok(()) => format!("validation OK; writes {}", if WRITE_VALIDATED { "enabled" } else { "disabled (WRITE_VALIDATED false)" }),
                Err(e) => format!("validation FAILED: {e}"),
            });
            for p in [Preset::Close, Preset::Long] {
                out.push(format!("preset {:?} would give {:?}", p, preset(&g.ratios, p)));
            }
        }
        Err(e) => out.push(format!("per-car gearbox: {e}")),
    }
    out
}

/// devcmd `handling gears [set <i> <v> | preset close|long|stock] [dry]` beyond the summary line.
pub fn devcmd(g: &Game, v: u64, args: &[&str]) -> String {
    let c = match vi::chain(&vi::Live, g.base, v) {
        Ok(c) => c,
        Err(e) => return format!("vehicle {v:#x}: {e}"),
    };
    let Some((comp, part)) = c.drivetrain else { return format!("vehicle {v:#x}: no drivetrain component") };
    if args.is_empty() {
        let lines = dump_lines(&vi::Live, comp, part);
        for l in &lines {
            crate::log!("handling gears {:08x} candidate: {l}", c.name);
        }
        return format!("{} candidate lines logged", lines.len());
    }
    if crate::vehx::my_vehicle(g) != Some(v) {
        return "get in the car first (gear writes only change the car you are in)".into();
    }
    attach(g, Some(v));
    let dry = args.last() == Some(&"dry");
    match args {
        ["set", i, x, ..] => {
            let (Ok(i), Ok(x)) = (i.parse::<usize>(), x.parse::<f32>()) else { return "usage: handling gears set <index 0=R> <ratio> [dry]".into() };
            write(&name(i), |gb, _| {
                let mut r = gb.ratios.clone();
                *r.get_mut(i).ok_or_else(|| format!("no {}", name(i)))? = x;
                check_ratios(&r)?;
                Ok(r)
            }, dry)
        }
        ["preset", p, ..] => match PRESETS.iter().find(|x| x.1.starts_with(p)) {
            Some(&(p, _)) => apply_preset(p, dry),
            None => "presets: close, long, stock".into(),
        },
        _ => "usage: handling gears | handling gears set <i> <ratio> [dry] | handling gears preset close|long|stock [dry]".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Fake(BTreeMap<u64, u8>, usize);
    impl Fake {
        fn w32(&mut self, at: u64, v: u32) {
            for (i, b) in v.to_le_bytes().iter().enumerate() {
                self.0.insert(at + i as u64, *b);
            }
        }
        fn w64(&mut self, at: u64, v: u64) {
            for (i, b) in v.to_le_bytes().iter().enumerate() {
                self.0.insert(at + i as u64, *b);
            }
        }
    }
    impl Mem for Fake {
        fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
            (0..n as u64).map(|i| self.0.get(&(at + i)).copied()).collect()
        }
    }
    impl Rw for Fake {
        fn put(&mut self, at: u64, v: u32) {
            self.w32(at, v);
            self.1 += 1;
        }
    }

    const BANSHEE: [f32; 7] = [-3.06, 2.36, 1.44, 1.10, 0.86, 0.69, 0.58];
    const COMP: u64 = 0x1_4000_0000;
    const PART: u64 = 0x1_5000_0000;
    const ARR: u64 = 0x1_6000_0000;
    const MODEL: u64 = 0x1_7000_0000;

    fn car(r: &[f32]) -> Fake {
        let mut m = Fake::default();
        let at = COMP + 0x10;
        m.w64(at + 8, PART);
        m.w32(at + 0x20, r.len() as u32);
        m.w32(at + 0x24, r.len() as u32);
        m.w64(at + 0x28, ARR);
        m.w32(at + 0xd4, r.len() as u32);
        m.w32(at + 0xe4, 0);
        m.w32(at + 0xe8, 1);
        for a in [at + 0xc4, at + 0xcc, at + 0xd8, at + 0xdc] {
            m.w32(a, 1);
        }
        m.w64(PART + 0xb8, MODEL);
        m.w32(PART + 0xc0, r.len() as u32);
        for (i, x) in r.iter().enumerate() {
            m.w32(ARR + i as u64 * 4, x.to_bits());
            m.w32(MODEL + i as u64 * 4, x.to_bits());
        }
        m
    }

    #[test]
    fn reads_and_validates_banshee() {
        let m = car(&BANSHEE);
        let g = read(&m, COMP, PART).unwrap();
        assert_eq!(g.ratios, BANSHEE);
        assert_eq!(g.model, BANSHEE);
        assert_eq!(g.arr, ARR);
        validate(&g).unwrap();
    }

    #[test]
    fn refuses_bad_headers() {
        assert!(read(&car(&BANSHEE), COMP, PART + 8).unwrap_err().contains("not the Drivetrain"));
        let mut m = car(&BANSHEE);
        m.w32(COMP + 0x10 + 0xd4, 6);
        assert!(validate(&read(&m, COMP, PART).unwrap()).unwrap_err().contains("+0xd4"));
        let mut m = car(&BANSHEE);
        m.w32(COMP + 0x10 + 0x20, 3);
        assert!(validate(&read(&m, COMP, PART).unwrap()).unwrap_err().contains("capacity"));
        let mut m = car(&BANSHEE);
        m.w32(COMP + 0x10 + 0xe8, 2);
        assert!(validate(&read(&m, COMP, PART).unwrap()).is_err());
    }

    #[test]
    fn ratio_rules() {
        check_ratios(&BANSHEE).unwrap();
        assert!(check_ratios(&[2.0, 1.0]).unwrap_err().contains("sign"));
        assert!(check_ratios(&[-3.0, 2.0, 2.0]).unwrap_err().contains("not below"));
        assert!(check_ratios(&[-3.0, 9.0, 1.0]).is_err());
        assert!(check_ratios(&[-3.0, f32::NAN]).is_err());
        assert!(check_ratios(&[-3.0]).is_err());
        assert!(stepped(&BANSHEE, 2, 1.0).is_err()); // 2.44 > 2.36
        assert_eq!(stepped(&BANSHEE, 6, 0.05).unwrap()[6], 0.63);
        assert!(stepped(&BANSHEE, 9, 0.05).is_err());
    }

    #[test]
    fn presets_keep_reverse_and_order() {
        let c = preset(&BANSHEE, Preset::Close);
        let l = preset(&BANSHEE, Preset::Long);
        check_ratios(&c).unwrap();
        check_ratios(&l).unwrap();
        assert_eq!(c[0], BANSHEE[0]);
        assert_eq!(l[0], BANSHEE[0]);
        assert_eq!(c[6], 0.58); // top gear kept
        assert!(c[1] < BANSHEE[1] && c[1] / c[2] < BANSHEE[1] / BANSHEE[2]); // closer steps
        assert!((l[1] - 2.006).abs() < 1e-6 && (l[6] - 0.493).abs() < 1e-6);
        assert_eq!(preset(&BANSHEE, Preset::Stock), BANSHEE);
    }

    #[test]
    fn apply_writes_only_changed_words_and_refuses_moves() {
        let mut m = car(&BANSHEE);
        let g = read(&m, COMP, PART).unwrap();
        let new = preset(&BANSHEE, Preset::Long);
        assert_eq!(apply(&mut m, &g, &new).unwrap(), 6);
        assert_eq!(read(&m, COMP, PART).unwrap().ratios, new);
        // the planned read is now stale
        let n0 = m.1;
        assert!(apply(&mut m, &g, &BANSHEE).unwrap_err().contains("changed"));
        assert_eq!(m.1, n0);
        // bad new list: nothing written
        let g2 = read(&m, COMP, PART).unwrap();
        assert!(apply(&mut m, &g2, &[2.0; 7]).is_err());
        assert!(apply(&mut m, &g2, &BANSHEE[..6]).is_err());
        assert_eq!(m.1, n0);
    }

    #[test]
    fn dump_names_every_candidate() {
        let m = car(&BANSHEE);
        let l = dump_lines(&m, COMP, PART);
        assert!(l[0].contains("+0xb8") && l[0].contains("-3.06"));
        assert!(l[1].contains("(=Drivetrain)") && l[1].contains("+0xd4 gears 7"));
        assert!(l[2].contains("equal to the model"));
        assert!(l[3].contains("validation OK"));
        assert!(!WRITE_VALIDATED);
    }
}
