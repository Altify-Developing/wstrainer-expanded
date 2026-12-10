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
// So this editor targets the per-car copy (+0x28). Reading it is validated live (HANDLING.md 20.5),
// and so is writing (round 21, two banshees: `preset long` changed only the car sat in, the other
// kept the model's values, leaving and getting back in kept the edit, `preset stock` put the
// model's values back). `handling gears` logs both candidate arrays and the header.
//
// Rules a write must pass, checked when planning and again on the game thread right before the
// first word is written:
//   - the car is still a live vehicle whose handling chain gives this drivetrain component and part,
//     and the job started within APPLY_WITHIN of the plan (a late job is dropped, not run on a car
//     that may be gone);
//   - the header is consistent: +0x08 is the planned Drivetrain part, count = +0xD4, count <=
//     capacity, reverse / forward indexes 0 / 1;
//   - the array is a per-car copy: it is not the model's array, does not overlap it or the gearbox,
//     has the model's count, and holds the model's values or exactly what this session wrote last;
//   - the array still holds, bit for bit, what the plan was made on, and its pages are committed,
//     private and read-write;
//   - the new list keeps every sign, stays in range and keeps the forward gears strictly decreasing,
//     and so does the array after every single word written (raises from first gear up, then cuts
//     from top gear down), since the gearbox step reads it while the words go in;
//   - the words read back as written.
// Putting stock back (reset, Reset everything, unload) goes through the same rules: an array that
// no longer holds what this session wrote last is left alone.

use crate::handling_vi::{self as vi, Mem};
use crate::locate::Game;
use std::sync::Mutex;

/// The live check in HANDLING.md 20.4 passed in round 21 (see the top of this file).
pub const WRITE_VALIDATED: bool = true;

pub const MAX_RATIOS: u32 = 24;
const MAG_LO: f32 = 0.2;
const MAG_HI: f32 = 8.0;
/// Bytes of the gearbox the header fields span (the ratio array must lie outside them).
const GEARBOX_SPAN: u64 = 0xf0;
/// A planned write that the game thread starts later than this is dropped.
const APPLY_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
pub struct Gearbox {
    pub comp: u64,
    /// the Drivetrain part the gearbox was read for (gearbox +0x08 pointed at it)
    pub part: u64,
    /// gearbox address (drivetrain component + 0x10)
    pub at: u64,
    /// per-car ratio array (gearbox +0x28)
    pub arr: u64,
    /// the model's array (Drivetrain +0xB8), 0 if unreadable
    pub model_arr: u64,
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
    let model_arr = m.ptr(part + 0xb8).unwrap_or(0);
    let model = match (model_arr, m.u16(part + 0xc0)) {
        (p, Some(n)) if p != 0 && u32::from(n) <= MAX_RATIOS => {
            let v: Vec<f32> = (0..u64::from(n)).map_while(|i| f(m, p + i * 4)).collect();
            if v.len() == usize::from(n) { v } else { Vec::new() }
        }
        _ => Vec::new(),
    };
    Ok(Gearbox { comp, part, at, arr, model_arr, cap, count, gears_d4, rev_idx, fwd_idx, ratios, model })
}

fn same_bits(a: &[f32], b: &[f32]) -> bool {
    a.iter().map(|x| x.to_bits()).eq(b.iter().map(|x| x.to_bits()))
}

fn overlap(a: u64, a_len: u64, b: u64, b_len: u64) -> bool {
    a < b.saturating_add(b_len) && b < a.saturating_add(a_len)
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
    // a per-car copy: never the model's own array (shared by every car of the model), never
    // inside the gearbox itself, and as long as the model's list it was copied from
    let bytes = u64::from(g.count) * 4;
    if g.model_arr == 0 || g.model.len() != g.ratios.len() {
        return Err(format!("the model has {} ratios, the car {} (a gearbox the game built itself is not edited)", g.model.len(), g.ratios.len()));
    }
    if overlap(g.arr, bytes, g.model_arr, bytes) {
        return Err("the car's ratio array is the model's own (shared by every car of the model)".into());
    }
    if overlap(g.arr, bytes, g.at, GEARBOX_SPAN) {
        return Err("the ratio array lies inside the gearbox".into());
    }
    check_ratios(&g.ratios)
}

/// The array holds what init copied from the model, or exactly what this session wrote last
/// (`ours`). Anything else is not a gearbox this editor knows the stock values of.
pub fn check_known(g: &Gearbox, ours: Option<&[f32]>) -> Result<(), String> {
    if same_bits(&g.ratios, &g.model) || ours.is_some_and(|o| same_bits(&g.ratios, o)) {
        Ok(())
    } else {
        Err("the car's ratios differ from the model's and are not what this session wrote".into())
    }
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
    /// Whether `len` bytes at `at` are committed, private, plain read-write memory.
    fn writable(&self, at: u64, len: usize) -> bool;
    fn put(&mut self, at: u64, v: u32);
}

/// The order to write the changed words in so that the list passes `check_ratios` after every
/// single one: the reverse gear first (nothing orders it against the others), then the gears
/// that go up from first gear on (each stays under the one before it, which is already final or
/// still at least as high), then the gears that go down from top gear back (each stays over the
/// one after it, which is already final). The gearbox step reads the array while the words go in.
pub fn write_order(old: &[f32], new: &[f32]) -> Vec<usize> {
    let changed = |i: &usize| old[*i].to_bits() != new[*i].to_bits();
    let n = old.len().min(new.len());
    let mut order: Vec<usize> = (0..n.min(1)).filter(changed).collect();
    order.extend((1..n).filter(changed).filter(|&i| new[i] > old[i]));
    order.extend((1..n).rev().filter(changed).filter(|&i| new[i] <= old[i]));
    order
}

/// Re-read the header and the whole array, compare with what was planned on, then write the words
/// that differ and read them back. Nothing is written if anything moved, the array is not a
/// known per-car copy in writable memory, or the new list breaks a rule. `ours`: what this
/// session wrote to this array last, if it did.
pub fn apply(m: &mut impl Rw, planned: &Gearbox, new: &[f32], ours: Option<&[f32]>) -> Result<usize, String> {
    if new.len() != planned.ratios.len() {
        return Err("ratio count differs".into());
    }
    check_ratios(new)?;
    // against the part the plan was made for: reading +0x08 again and trusting it would accept a
    // component slot another car has taken since
    let now = read(m, planned.comp, planned.part)?;
    if now.arr != planned.arr || now.model_arr != planned.model_arr || now.count != planned.count || now.cap != planned.cap || !same_bits(&now.ratios, &planned.ratios) {
        return Err("gearbox changed since it was read; nothing written".into());
    }
    validate(&now)?;
    check_known(&now, ours)?;
    if !m.writable(now.arr, now.ratios.len() * 4) {
        return Err("the ratio array is not in writable memory; nothing written".into());
    }
    let order = write_order(&now.ratios, new);
    let mut step = now.ratios.clone();
    for &i in &order {
        step[i] = new[i];
        if let Err(e) = check_ratios(&step) {
            return Err(format!("no safe order to write the gears in ({e}); nothing written"));
        }
    }
    for &i in &order {
        m.put(now.arr + i as u64 * 4, new[i].to_bits());
    }
    let after: Vec<f32> = (0..new.len() as u64).map_while(|i| f(m, now.arr + i * 4)).collect();
    if !same_bits(&after, new) {
        return Err(format!("{} words written but the array reads back {after:?}", order.len()));
    }
    Ok(order.len())
}

struct LiveRw;
impl Mem for LiveRw {
    fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        crate::mem::read_bytes(at, n)
    }
}
impl Rw for LiveRw {
    fn writable(&self, at: u64, len: usize) -> bool {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery};
        let Some(end) = at.checked_add(len as u64) else { return false };
        let mut p = at;
        while p < end {
            let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            if unsafe { VirtualQuery(p as *const _, &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
                return false;
            }
            if m.State != MEM_COMMIT || m.Type != MEM_PRIVATE || m.Protect != PAGE_READWRITE || m.RegionSize == 0 {
                return false;
            }
            p = (m.BaseAddress as u64).saturating_add(m.RegionSize as u64);
        }
        len != 0
    }
    fn put(&mut self, at: u64, v: u32) {
        unsafe { std::ptr::write_unaligned(at as *mut u32, v) };
    }
}

/// Game thread, right before a write: the car is still a live vehicle and its handling chain
/// still gives this drivetrain component and part (a deleted car's slot can hold another car).
fn still_this_car(g: &Game, vehicle: u64, comp: u64, part: u64) -> Result<(), String> {
    if !crate::spawn::is_live_vehicle(g, vehicle) {
        return Err("the car is gone; nothing written".into());
    }
    match vi::chain(&vi::Live, g.base, vehicle).map(|c| c.drivetrain) {
        Ok(Some(d)) if d == (comp, part) => Ok(()),
        _ => Err("the car's drivetrain is not the one that was read; nothing written".into()),
    }
}

/// What the editor shows: the car it last attached to, and the first values seen per array.
#[derive(Default)]
struct Ctx {
    game: Option<Game>,
    vehicle: u64,
    name: u32,
    comp: u64,
    part: u64,
    preset: usize,
    status: String,
}

static CUR: Mutex<Option<Ctx>> = Mutex::new(None);

/// An array this session wrote: whose it is, what it held first and what was written last.
#[derive(Clone)]
struct Written {
    game: Game,
    vehicle: u64,
    comp: u64,
    part: u64,
    arr: u64,
    stock: Vec<f32>,
    last: Vec<f32>,
}
static STOCK: Mutex<Vec<Written>> = Mutex::new(Vec::new());

fn stock_lock() -> std::sync::MutexGuard<'static, Vec<Written>> {
    STOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// What this session wrote to the array a gearbox read shows, if the array still holds it:
/// (stock, last written). An entry whose array holds something else is someone else's memory
/// now (the car went, the block was reused) and is forgotten.
fn ours_of(list: &mut Vec<Written>, gb: &Gearbox) -> Option<(Vec<f32>, Vec<f32>)> {
    list.retain(|w| w.arr != gb.arr || (w.comp == gb.comp && w.part == gb.part && same_bits(&w.last, &gb.ratios)));
    list.iter().find(|w| w.arr == gb.arr).map(|w| (w.stock.clone(), w.last.clone()))
}

/// After a write of `new`: remember it, or forget the array when it is back at stock.
fn remember(list: &mut Vec<Written>, w: Written, new: &[f32]) {
    list.retain(|x| x.arr != w.arr);
    if !same_bits(&w.stock, new) {
        list.push(Written { last: new.to_vec(), ..w });
    }
}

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
            *cur = Some(Ctx { game: Some(*g), vehicle: v, name, comp, part, preset, status: status.clone() });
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
    let (game, vehicle, comp, part, name) = {
        let c = CUR.lock().unwrap_or_else(|p| p.into_inner());
        match c.as_ref() {
            Some(Ctx { game: Some(g), vehicle, comp, part, name, .. }) => (*g, *vehicle, *comp, *part, *name),
            _ => return "gears: get in a car".into(),
        }
    };
    let gb = match read(&vi::Live, comp, part) {
        Ok(g) => g,
        Err(e) => return format!("gears: {e}"),
    };
    if let Err(e) = validate(&gb) {
        return format!("gears: refused: {e}");
    }
    let ours = ours_of(&mut stock_lock(), &gb);
    if let Err(e) = check_known(&gb, ours.as_ref().map(|o| o.1.as_slice())) {
        return format!("gears: refused: {e}");
    }
    let stock = ours.as_ref().map_or_else(|| gb.ratios.clone(), |o| o.0.clone());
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
    let (planned, new2, last, at) = (gb.clone(), new.clone(), ours.map(|o| o.1), std::time::Instant::now());
    let done = crate::gamethread::call(move || {
        // a job the game thread reaches late is dropped: the plan is about a moment that has passed
        if at.elapsed() > APPLY_WITHIN {
            return Err("the game thread took too long; nothing written".to_string());
        }
        still_this_car(&game, vehicle, planned.comp, planned.part)?;
        apply(&mut LiveRw, &planned, &new2, last.as_deref())
    });
    match done {
        None => "gears: game thread not available".into(),
        Some(Err(e)) => format!("gears {label}: refused: {e}"),
        Some(Ok(n)) => {
            remember(&mut stock_lock(), Written { game, vehicle, comp, part, arr: gb.arr, stock, last: Vec::new() }, &new);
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

/// One array back to the ratios first seen, through the same rules as any write: only when the
/// gearbox is still the one that was written and its array still holds what was written last.
fn restore_one(m: &mut impl Rw, w: &Written) -> Result<usize, String> {
    let now = read(m, w.comp, w.part)?;
    if now.arr != w.arr || !same_bits(&now.ratios, &w.last) {
        return Err("the array is not the one this session wrote any more".into());
    }
    apply(m, &now, &w.stock, Some(&w.last))
}

/// Every array written this session back to the ratios first seen, where the car is still there
/// and the array still holds what was written last. Called by handling::restore_all.
pub fn restore_all() {
    let job: Vec<Written> = std::mem::take(&mut *stock_lock());
    if job.is_empty() {
        return;
    }
    let total = job.len();
    let r = crate::gamethread::call(move || job.iter().filter(|w| still_this_car(&w.game, w.vehicle, w.comp, w.part).and_then(|()| restore_one(&mut LiveRw, w)).is_ok()).count());
    crate::log!("handling gears: restored {} of {total} arrays to stock", r.unwrap_or(0));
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
            // what this session wrote counts as known here too, as it does for a write (round 21:
            // after `preset long` this line said the ratios were "not what this session wrote")
            let ours = ours_of(&mut stock_lock(), &g).map(|o| o.1);
            out.push(match validate(&g) {
                Ok(()) => match check_known(&g, ours.as_deref()) {
                    Ok(()) => format!("validation OK; writes {}", if WRITE_VALIDATED { "enabled" } else { "disabled (WRITE_VALIDATED false)" }),
                    Err(e) => format!("validation OK, but {e}"),
                },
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
        fn writable(&self, at: u64, len: usize) -> bool {
            !READ_ONLY.with(|r| r.get()) && self.bytes(at, len).is_some()
        }
        fn put(&mut self, at: u64, v: u32) {
            // every word written leaves a list the gearbox step can read
            if !STUCK.with(|r| r.get()) {
                self.w32(at, v);
            }
            self.1 += 1;
            if let Ok(g) = read(self, COMP, PART) {
                check_ratios(&g.ratios).unwrap();
            }
        }
    }
    thread_local! {
        static READ_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static STUCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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
        assert_eq!(apply(&mut m, &g, &new, None).unwrap(), 6);
        assert_eq!(read(&m, COMP, PART).unwrap().ratios, new);
        // the planned read is now stale
        let n0 = m.1;
        assert!(apply(&mut m, &g, &BANSHEE, None).unwrap_err().contains("changed"));
        assert_eq!(m.1, n0);
        // bad new list: nothing written
        let g2 = read(&m, COMP, PART).unwrap();
        assert!(apply(&mut m, &g2, &[2.0; 7], Some(&new)).is_err());
        assert!(apply(&mut m, &g2, &BANSHEE[..6], Some(&new)).is_err());
        assert_eq!(m.1, n0);
    }

    #[test]
    fn only_a_known_per_car_copy_is_written() {
        let long = preset(&BANSHEE, Preset::Long);
        // the array is the model's own: every car of the model would change
        let mut m = car(&BANSHEE);
        m.w64(COMP + 0x10 + 0x28, MODEL);
        let g = read(&m, COMP, PART).unwrap();
        assert!(validate(&g).unwrap_err().contains("model's own"));
        assert!(apply(&mut m, &g, &long, None).is_err());
        // the array overlaps the model's, or sits in the gearbox
        let mut m = car(&BANSHEE);
        m.w64(COMP + 0x10 + 0x28, MODEL + 8);
        for (i, x) in BANSHEE.iter().enumerate() {
            m.w32(MODEL + 8 + i as u64 * 4, x.to_bits());
        }
        assert!(validate(&read(&m, COMP, PART).unwrap()).is_err());
        // the model has another count (a gearbox the game built itself)
        let mut m = car(&BANSHEE);
        m.w32(PART + 0xc0, 6);
        assert!(validate(&read(&m, COMP, PART).unwrap()).unwrap_err().contains("model has 6"));
        // values that are neither the model's nor ours: not written over
        let mut m = car(&BANSHEE);
        m.w32(ARR + 4, 2.5f32.to_bits());
        let g = read(&m, COMP, PART).unwrap();
        validate(&g).unwrap();
        assert!(check_known(&g, None).is_err() && check_known(&g, Some(&BANSHEE)).is_err());
        assert!(apply(&mut m, &g, &long, None).unwrap_err().contains("differ from the model"));
        assert_eq!(m.1, 0);
        // after our own write the array differs from the model and is still ours
        let mut m = car(&BANSHEE);
        let g = read(&m, COMP, PART).unwrap();
        apply(&mut m, &g, &long, None).unwrap();
        let g = read(&m, COMP, PART).unwrap();
        assert!(apply(&mut m, &g, &BANSHEE, None).is_err(), "not without knowing it is ours");
        assert_eq!(apply(&mut m, &g, &BANSHEE, Some(&long)).unwrap(), 6);
        assert_eq!(read(&m, COMP, PART).unwrap().ratios, BANSHEE);
    }

    #[test]
    fn a_gearbox_that_moved_to_another_part_is_refused() {
        // review: apply read +0x08 again and compared the gearbox with that, so a component slot
        // taken by another car since the plan passed the check
        let mut m = car(&BANSHEE);
        let g = read(&m, COMP, PART).unwrap();
        m.w64(COMP + 0x10 + 8, PART + 0x1000);
        m.w64(PART + 0x1000 + 0xb8, MODEL);
        m.w32(PART + 0x1000 + 0xc0, 7);
        assert!(apply(&mut m, &g, &preset(&BANSHEE, Preset::Long), None).unwrap_err().contains("not the Drivetrain"));
        assert_eq!(m.1, 0);
    }

    #[test]
    fn memory_that_cannot_take_the_write_is_refused() {
        let long = preset(&BANSHEE, Preset::Long);
        let mut m = car(&BANSHEE);
        let g = read(&m, COMP, PART).unwrap();
        READ_ONLY.with(|r| r.set(true));
        let e = apply(&mut m, &g, &long, None);
        READ_ONLY.with(|r| r.set(false));
        assert!(e.unwrap_err().contains("writable"));
        assert_eq!(m.1, 0);
        STUCK.with(|r| r.set(true));
        let e = apply(&mut m, &g, &long, None);
        STUCK.with(|r| r.set(false));
        assert!(e.unwrap_err().contains("reads back"));
    }

    #[test]
    fn words_go_in_an_order_that_is_valid_at_every_step() {
        let lists = [BANSHEE.to_vec(), preset(&BANSHEE, Preset::Long), preset(&BANSHEE, Preset::Close), vec![-2.0, 7.9, 7.0, 6.0, 5.0, 4.0, 3.0], vec![-7.5, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3], vec![-3.06, 3.0, 1.0, 0.9, 0.86, 0.3, 0.25]];
        for a in &lists {
            for b in &lists {
                let order = write_order(a, b);
                assert_eq!(order.len(), a.iter().zip(b).filter(|(x, y)| x.to_bits() != y.to_bits()).count());
                let mut step = a.clone();
                for i in order {
                    step[i] = b[i];
                    check_ratios(&step).unwrap_or_else(|e| panic!("{a:?} -> {b:?}: {e}"));
                }
                assert_eq!(&step, b);
                // and through apply (the fake checks the array after every word)
                let mut m = car(a);
                for (i, x) in BANSHEE.iter().enumerate() {
                    m.w32(MODEL + i as u64 * 4, x.to_bits());
                }
                let g = read(&m, COMP, PART).unwrap();
                apply(&mut m, &g, b, Some(a)).unwrap();
            }
        }
        // the naive order (first gear first) would have passed through 2.36 / 3.0 -> not below
        assert_eq!(write_order(&[-3.0, 2.0, 1.0], &[-3.0, 4.0, 3.0]), [1, 2]);
        assert_eq!(write_order(&[-3.0, 4.0, 3.0], &[-3.0, 2.0, 1.0]), [2, 1]);
    }

    #[test]
    fn stock_goes_back_only_where_our_write_still_is() {
        let long = preset(&BANSHEE, Preset::Long);
        let g0 = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        let mut m = car(&BANSHEE);
        let g = read(&m, COMP, PART).unwrap();
        apply(&mut m, &g, &long, None).unwrap();
        let w = Written { game: g0, vehicle: 1, comp: COMP, part: PART, arr: ARR, stock: BANSHEE.to_vec(), last: long.clone() };
        // the list of written arrays: ours while the array holds our write, forgotten when not
        let mut list = Vec::new();
        remember(&mut list, w.clone(), &long);
        let now = read(&m, COMP, PART).unwrap();
        assert_eq!(ours_of(&mut list, &now), Some((BANSHEE.to_vec(), long.clone())));
        // the block now holds something else (the car went, the memory was reused): left alone
        let mut other = car(&BANSHEE);
        other.w32(ARR + 8, 1.3f32.to_bits());
        let n0 = other.1;
        assert!(restore_one(&mut other, &w).is_err());
        assert_eq!(other.1, n0);
        assert_eq!(ours_of(&mut list.clone(), &read(&other, COMP, PART).unwrap()), None);
        // ours: back to stock, and then nothing is left to restore
        assert_eq!(restore_one(&mut m, &w).unwrap(), 6);
        assert_eq!(read(&m, COMP, PART).unwrap().ratios, BANSHEE);
        remember(&mut list, w, &BANSHEE);
        assert!(list.is_empty());
    }

    #[test]
    fn dump_names_every_candidate() {
        let m = car(&BANSHEE);
        let l = dump_lines(&m, COMP, PART);
        assert!(l[0].contains("+0xb8") && l[0].contains("-3.06"));
        assert!(l[1].contains("(=Drivetrain)") && l[1].contains("+0xd4 gears 7"));
        assert!(l[2].contains("equal to the model"));
        assert!(l[3].contains("validation OK; writes enabled"));
        assert!(WRITE_VALIDATED);
    }
}
