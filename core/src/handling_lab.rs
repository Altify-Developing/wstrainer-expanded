// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// Handling lab: tools for confirming the static field map (handling_vi::FIELDS) in a live round, and
// presets that only ever touch confirmed fields (HANDLING.md section 13).
//
//   handling diff save <tag>     snapshot every handling part of the car you are in to
//                                handling-snap-<tag>.txt beside the log (read-only)
//   handling diff <a> <b|now>    log every 4-byte word that differs between two snapshots
//   handling diff list           list saved snapshots
//   handling verify <field|Part+0xOFF|all>   value(s) of a field against its plausible range
//   handling preset list | <name> [dry] | stock
//
// Snapshots, diffs and verify only read game memory. Presets plan writes for every field they name
// but write only fields listed in handling_vi::VALIDATED (empty until a live round confirms them);
// the rest are reported as skipped. Every write re-reads the value on the game thread first and
// refuses all writes if any value changed; the first value seen at each address is kept and written
// back by `preset stock`, Reset everything and unload. Parts are shared by every car of the model.

use crate::handling_vi::{self as vi, Field, Inst, Kind, Mem};
use crate::locate::Game;
use crate::lang::tr;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Mutex;

pub const USAGE: &str = "handling diff save <tag> | handling diff <a> <b|now> | handling diff list | handling verify <field|Part+0xOFF|all> | handling preset list | handling preset <name> [dry] | handling preset stock";

// ---- snapshots ----

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub label: String,
    /// FIELDS class of the block, or "-" for raw arrays (gear ratios)
    pub class: String,
    pub at: u64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub name: u32,
    pub parent: u32,
    pub blocks: Vec<Block>,
}

fn size_of(class: &str) -> Option<u64> {
    vi::PART_SIZE.iter().find(|p| p.0 == class).map(|p| p.1)
}

/// Read every part and element block (and the gear ratio array) into a snapshot.
pub fn snapshot(m: &impl Mem, name: u32, parent: u32, parts: &[(&'static str, u64)]) -> Snap {
    let mut notes = Vec::new();
    let mut blocks = Vec::new();
    for i in vi::instances(m, parts, &mut notes) {
        let Some(n) = size_of(i.class) else { continue };
        if let Some(bytes) = m.bytes(i.base, n as usize) {
            blocks.push(Block { label: i.label, class: i.class.to_string(), at: i.base, bytes });
        }
    }
    if let Some(&(_, dt)) = parts.iter().find(|p| p.0 == "Drivetrain")
        && let (Some(p), Some(n)) = (m.ptr(dt + 0xb8), m.u16(dt + 0xc0))
        && let Some(bytes) = m.bytes(p, usize::from(n.min(24)) * 4)
    {
        blocks.push(Block { label: "GearRatios".into(), class: "-".into(), at: p, bytes });
    }
    Snap { name, parent, blocks }
}

pub fn to_text(s: &Snap) -> String {
    let mut t = format!("# worldsmith handling snapshot v1\nentry {:08x} {:08x}\n", s.name, s.parent);
    for b in &s.blocks {
        let _ = write!(t, "{} {} {:x} ", b.label, b.class, b.at);
        for x in &b.bytes {
            let _ = write!(t, "{x:02x}");
        }
        t.push('\n');
    }
    t
}

pub fn from_text(t: &str) -> Result<Snap, String> {
    let mut lines = t.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
    let head: Vec<&str> = lines.next().ok_or("empty snapshot")?.split_whitespace().collect();
    let hx = |s: &str| u32::from_str_radix(s, 16).map_err(|_| format!("bad hash {s}"));
    let (name, parent) = match head.as_slice() {
        ["entry", n, p] => (hx(n)?, hx(p)?),
        _ => return Err("missing entry line".into()),
    };
    let mut blocks = Vec::new();
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        let [label, class, at, hex] = w.as_slice() else { return Err(format!("bad line: {l}")) };
        let at = u64::from_str_radix(at, 16).map_err(|_| format!("bad address in {label}"))?;
        // byte slicing below: a non-ASCII character would split inside a char and panic
        if !hex.is_ascii() {
            return Err(format!("bad hex in {label}"));
        }
        if hex.len() % 2 != 0 {
            return Err(format!("odd hex in {label}"));
        }
        let bytes = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16)).collect::<Result<Vec<u8>, _>>().map_err(|_| format!("bad hex in {label}"))?;
        blocks.push(Block { label: label.to_string(), class: class.to_string(), at, bytes });
    }
    Ok(Snap { name, parent, blocks })
}

fn word(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()))
}

/// Floats as numbers when they look like one, anything else as hex.
fn fmt_word(bits: u32) -> String {
    let f = f32::from_bits(bits);
    if bits == 0 {
        "0".into()
    } else if f.is_finite() && (1e-6..1e7).contains(&f.abs()) {
        format!("{f}")
    } else {
        format!("{bits:#010x}")
    }
}

/// An 8-aligned qword that is null or looks like a user-mode heap pointer (high dword 1..0x7fff, which
/// as a float would be a denormal; low dword 8-aligned).
fn ptr_like(b: &[u8], o: usize) -> bool {
    o % 8 == 0
        && match (word(b, o), word(b, o + 4)) {
            (Some(0), Some(0)) => true,
            (Some(lo), Some(hi)) => (1..0x8000).contains(&hi) && lo & 7 == 0,
            _ => false,
        }
}

fn word_name(class: &str, off: u64) -> String {
    if class == "-" {
        return format!("gear[{}]", off / 4);
    }
    match vi::field_at(class, off) {
        Some(f) if f.kind == Kind::Vec3 => format!("{}.{} ({:?})", f.name, ["x", "y", "z"][((off - f.off) / 4) as usize], f.conf),
        Some(f) => format!("{} ({:?})", f.name, f.conf),
        None => "unmapped".into(),
    }
}

/// Every 4-byte word that differs between two snapshots, by block label. Pointer pairs and the
/// vtable are counted, not listed. Returns (lines, pointer words ignored).
pub fn diff(a: &Snap, b: &Snap) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut ptrs = 0;
    if (a.name, a.parent) != (b.name, b.parent) {
        out.push(format!("entries differ: {:08x} (parent {:08x}) vs {:08x} (parent {:08x})", a.name, a.parent, b.name, b.parent));
    }
    for x in &a.blocks {
        let Some(y) = b.blocks.iter().find(|y| y.label == x.label) else {
            out.push(format!("{}: only in A", x.label));
            continue;
        };
        if x.bytes.len() != y.bytes.len() {
            out.push(format!("{}: length {} vs {}", x.label, x.bytes.len(), y.bytes.len()));
        }
        let n = x.bytes.len().min(y.bytes.len());
        let skip_vt = vi::elem(&x.class).is_none() && x.class != "-";
        let mut o = 0;
        while o + 4 <= n {
            if (skip_vt && o < 8) || (ptr_like(&x.bytes, o) && ptr_like(&y.bytes, o)) {
                if x.bytes[o..o + 8.min(n - o)] != y.bytes[o..o + 8.min(n - o)] {
                    ptrs += 1;
                }
                o += 8;
                continue;
            }
            let (p, q) = (word(&x.bytes, o).unwrap(), word(&y.bytes, o).unwrap());
            if p != q {
                out.push(format!("{} +{o:#x}: {} -> {}  [{}]", x.label, fmt_word(p), fmt_word(q), word_name(&x.class, o as u64)));
            }
            o += 4;
        }
    }
    for y in b.blocks.iter().filter(|y| !a.blocks.iter().any(|x| x.label == y.label)) {
        out.push(format!("{}: only in B", y.label));
    }
    (out, ptrs)
}

// ---- verify ----

/// Value of each matching field in each block against its plausible range. Returns (lines, number
/// of readings outside the range or unreadable).
pub fn verify(m: &impl Mem, insts: &[Inst], fields: &[&Field]) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut bad = 0;
    for f in fields {
        let tag = format!("{:?}, {}", f.conf, if vi::is_validated(f.part, f.off) { "validated" } else { "not validated" });
        let mut seen = false;
        for i in insts.iter().filter(|i| i.class == f.part) {
            seen = true;
            let v = vi::read_field(m, i.base, f);
            let verdict = match (f.kind, vi::lanes(m, i.base, f)) {
                (Kind::Hex32 | Kind::ArrF32, _) if v != "unreadable" => "no range".to_string(),
                (_, Some(l)) if l.iter().all(|x| (f.lo..=f.hi).contains(x)) => "OK".to_string(),
                (_, Some(_)) => {
                    bad += 1;
                    "OUT OF RANGE".to_string()
                }
                _ => {
                    bad += 1;
                    "unreadable".to_string()
                }
            };
            let range = if f.lo.is_finite() { format!(" expect {}..{}", f.lo, f.hi) } else { String::new() };
            out.push(format!("{}+{:#x} {} = {v}{range} {verdict} ({tag})", i.label, f.off, f.name));
        }
        if !seen {
            out.push(format!("{}+{:#x} {}: part absent ({tag})", f.part, f.off, f.name));
        }
    }
    (out, bad)
}

// ---- presets ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Mul(f32),
    Add(f32),
    Set(f32),
}

impl Op {
    fn apply(self, v: f32) -> f32 {
        match self {
            Op::Mul(k) => v * k,
            Op::Add(k) => v + k,
            Op::Set(k) => k,
        }
    }
}

/// Which elements of an element array an op touches (ignored for plain parts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sel {
    All,
    /// elements whose axle mask has 0x1
    Front,
    /// elements whose axle mask has 0x4 or 0x8
    Rear,
}

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    /// (part or element class, offset, which elements, change). Offsets may point at a Vec3 lane.
    pub ops: &'static [(&'static str, u64, Sel, Op)],
}

use Op::{Add, Mul, Set};
use Sel::{All, Front, Rear};

/// Presets as multipliers/offsets on stock values (HANDLING.md section 7, plus the tyre grip pair).
/// Results are clamped to each field's plausible range.
#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset { name: "grip", about: "more tyre grip, lower and stiffer", ops: &[
        ("TyreInfo", 0x24, All, Mul(1.15)), ("TyreInfo", 0x28, All, Mul(1.2)),
        ("Wheels", 0x108, All, Mul(0.5)), ("Chassis", 0x28, All, Add(-0.10)),
        ("SuspensionInfo", 0x08, All, Mul(1.3)), ("SuspensionInfo", 0x0c, All, Mul(1.3)), ("SuspensionInfo", 0xac, All, Add(0.3)),
        ("SuspensionInfo", 0x8c, All, Mul(0.8)), ("SuspensionInfo", 0x90, All, Mul(0.8)), ("Wheels", 0xb4, All, Mul(1.2)),
    ]},
    Preset { name: "drift", about: "loose rear, more lock and power", ops: &[
        ("TyreInfo", 0x24, Rear, Mul(0.85)), ("TyreInfo", 0x28, Rear, Mul(0.7)),
        ("Wheels", 0x100, All, Set(0.35)), ("Wheels", 0x108, All, Mul(2.0)), ("Wheels", 0x08, All, Mul(1.3)),
        ("Wheels", 0xcc, All, Mul(1.5)), ("SuspensionInfo", 0xac, Rear, Add(0.3)), ("Engine", 0x20, All, Mul(1.3)),
    ]},
    Preset { name: "offroad", about: "long soft travel, higher", ops: &[
        ("SuspensionInfo", 0x8c, All, Mul(1.6)), ("SuspensionInfo", 0x90, All, Mul(1.6)), ("SuspensionInfo", 0x9c, All, Add(0.05)),
        ("SuspensionInfo", 0x08, All, Mul(0.8)), ("SuspensionInfo", 0x0c, All, Mul(0.8)), ("SuspensionInfo", 0xac, All, Mul(0.5)),
        ("Chassis", 0x08, All, Mul(1.1)), ("Wheels", 0x108, All, Mul(0.8)), ("TyreInfo", 0x28, All, Mul(1.1)),
    ]},
    Preset { name: "heavy", about: "heavier, harder to push, same pace", ops: &[
        ("Chassis", 0x08, All, Mul(2.5)), ("Chassis", 0x30, All, Mul(1.3)), ("Chassis", 0x34, All, Mul(1.3)), ("Chassis", 0x38, All, Mul(1.3)),
        ("Engine", 0x20, All, Mul(1.8)), ("Wheels", 0xb4, All, Mul(1.6)),
        ("SuspensionInfo", 0x08, All, Mul(1.4)), ("SuspensionInfo", 0x0c, All, Mul(1.4)),
        ("VehicleDamage", 0x08, All, Mul(0.5)), ("VehicleDamage", 0x10, All, Mul(0.5)),
    ]},
    Preset { name: "arcade", about: "quick, grippy, forgiving", ops: &[
        ("Engine", 0x20, All, Mul(1.6)), ("Wheels", 0xb4, All, Mul(1.8)), ("Wheels", 0x08, All, Mul(1.15)),
        ("Chassis", 0x0c, All, Mul(0.7)), ("Chassis", 0x28, All, Add(-0.2)),
        ("Chassis", 0x30, All, Mul(0.8)), ("Chassis", 0x34, All, Mul(0.8)), ("Chassis", 0x38, All, Mul(0.8)),
        ("Wheels", 0x108, All, Mul(0.6)), ("TyreInfo", 0x24, All, Mul(1.25)), ("TyreInfo", 0x28, All, Mul(1.25)),
    ]},
];

/// Writes that must happen together: changing the first field also sets the second from it.
/// Steering lock: the game keeps 1/lock beside it (finaliser 0x140ef9f10).
/// (handling_vi::LINKED, shared with handling files)
use vi::LINKED;

pub(crate) fn linked_value(v: f32) -> f32 {
    if v > 0.0 { 1.0 / v } else { 1.0 }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    pub label: String,
    /// class and field offset written (checked against VALIDATED again at commit)
    pub part: &'static str,
    pub field: u64,
    pub at: u64,
    pub old: u32,
    pub new: u32,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub writes: Vec<Write>,
    /// what was not written and why (also what a dry run would do)
    pub skipped: Vec<String>,
}

fn selected(i: &Inst, sel: Sel) -> bool {
    if vi::elem(i.class).is_none() {
        return true;
    }
    let idx = i.label.rsplit('[').next().and_then(|s| s.trim_end_matches(']').parse::<u32>().ok()).unwrap_or(0);
    match (sel, i.axles) {
        (All, _) => true,
        (Front, Some(m)) => m & 0x1 != 0,
        (Rear, Some(m)) => m & 0xc != 0,
        (Front, None) => idx == 0,
        (Rear, None) => idx == 1,
    }
}

/// Plan a preset on the given blocks. The base for each change is the stock value of the address
/// when known (so presets do not stack), else the current value. Only fields for which `validated`
/// holds (and whose linked field is validated too) become writes.
pub fn plan(m: &impl Mem, insts: &[Inst], p: &Preset, stock: impl Fn(u64) -> Option<u32>, validated: impl Fn(&str, u64) -> bool) -> Plan {
    let mut out = Plan::default();
    let mut planned: HashMap<u64, f32> = HashMap::new();
    for &(part, off, sel, op) in p.ops {
        let Some(f) = vi::field_at(part, off).filter(|f| matches!(f.kind, Kind::F32 | Kind::Vec3)) else {
            out.skipped.push(format!("{part}+{off:#x}: not a mapped numeric field"));
            continue;
        };
        let targets: Vec<&Inst> = insts.iter().filter(|i| i.class == part && selected(i, sel)).collect();
        if targets.is_empty() {
            out.skipped.push(format!("{part}+{off:#x} {}: absent on this car", f.name));
            continue;
        }
        let link = LINKED.iter().find(|l| l.0 == part && l.1 == off).map(|l| l.2);
        let ok = validated(part, f.off) && link.is_none_or(|o| validated(part, o));
        for i in targets {
            let at = i.base + off;
            let Some(cur) = m.u32(at) else {
                out.skipped.push(format!("{} +{off:#x} {}: unreadable", i.label, f.name));
                continue;
            };
            let base = planned.get(&at).copied().unwrap_or_else(|| f32::from_bits(stock(at).unwrap_or(cur)));
            if !base.is_finite() {
                out.skipped.push(format!("{} +{off:#x} {}: current value not finite", i.label, f.name));
                continue;
            }
            let new = op.apply(base).clamp(f.lo, f.hi);
            planned.insert(at, new);
            let line = format!("{} +{off:#x} {}: {base} -> {new}", i.label, f.name);
            if !ok {
                let why = if validated(part, f.off) { "linked field not validated" } else { "not validated" };
                out.skipped.push(format!("{line} ({:?}, {why})", f.conf));
                continue;
            }
            out.writes.retain(|w| w.at != at);
            out.writes.push(Write { label: format!("{} +{off:#x}", i.label), part, field: f.off, at, old: cur, new: new.to_bits() });
            if let Some(o2) = link {
                let at2 = i.base + o2;
                if let Some(c2) = m.u32(at2) {
                    out.writes.retain(|w| w.at != at2);
                    out.writes.push(Write { label: format!("{} +{o2:#x} (linked)", i.label), part, field: o2, at: at2, old: c2, new: linked_value(new).to_bits() });
                }
            }
        }
    }
    out
}

struct Touched {
    at: u64,
    orig: u32,
    last: u32,
    label: String,
}

static STOCK: Mutex<Vec<Touched>> = Mutex::new(Vec::new());

fn stock_of(at: u64) -> Option<u32> {
    STOCK.lock().unwrap().iter().find(|t| t.at == at).map(|t| t.orig)
}

/// The only write path of this module: on the game thread, check that every address still holds the
/// value seen at planning time, then write all of them; or write nothing.
pub(crate) fn commit(writes: Vec<Write>) -> Result<usize, String> {
    if writes.is_empty() {
        return Ok(0);
    }
    // the planner only produces validated fields; checked again so no other caller can bypass it
    if let Some(w) = writes.iter().find(|w| !vi::is_validated(w.part, w.field)) {
        return Err(format!("{} is not a validated field; nothing written", w.label));
    }
    let n = writes.len();
    let job = writes.iter().map(|w| (w.at, w.old, w.new, w.label.clone())).collect::<Vec<_>>();
    let r = crate::gamethread::call(move || {
        for (at, old, _, label) in &job {
            if crate::mem::read::<u32>(*at) != Some(*old) {
                return Err(label.clone());
            }
        }
        for (at, _, new, _) in &job {
            unsafe { std::ptr::write_unaligned(*at as *mut u32, *new) };
        }
        Ok(())
    });
    match r {
        None => Err(tr("game thread not available").into()),
        Some(Err(l)) => Err(format!("{l} changed since planning; nothing written")),
        Some(Ok(())) => {
            let mut s = STOCK.lock().unwrap();
            for w in writes {
                match s.iter_mut().find(|t| t.at == w.at) {
                    Some(t) => t.last = w.new,
                    None => s.push(Touched { at: w.at, orig: w.old, last: w.new, label: w.label }),
                }
            }
            Ok(n)
        }
    }
}

/// Write back the first value seen at every address a preset changed, where the value is still
/// what we wrote (anything else changed it since; left alone and logged).
pub fn restore_all() -> String {
    let job: Vec<(u64, u32, u32, String)> = STOCK.lock().unwrap().iter().map(|t| (t.at, t.orig, t.last, t.label.clone())).collect();
    if job.is_empty() {
        return "nothing to restore".into();
    }
    let r = crate::gamethread::call(move || {
        let mut left = Vec::new();
        let mut n = 0;
        for (at, orig, last, label) in &job {
            if crate::mem::read::<u32>(*at) == Some(*last) {
                unsafe { std::ptr::write_unaligned(*at as *mut u32, *orig) };
                n += 1;
            } else {
                left.push(label.clone());
            }
        }
        (n, left)
    });
    let msg = match r {
        None => "handling lab: could not restore (game thread not available)".to_string(),
        Some((n, left)) => {
            STOCK.lock().unwrap().clear();
            if left.is_empty() { format!("handling lab: restored {n} values to stock") } else { format!("handling lab: restored {n}; changed elsewhere, left as is: {}", left.join(", ")) }
        }
    };
    crate::log!("{msg}");
    msg
}

// ---- devcmd ----

pub(crate) fn tag_ok(t: &str) -> bool {
    !t.is_empty() && t.len() <= 32 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn snap_path(tag: &str) -> Option<std::path::PathBuf> {
    crate::log::beside(&format!("handling-snap-{tag}.txt"))
}

pub(crate) struct Live {
    pub vehicle: u64,
    pub name: u32,
    pub parent: u32,
    pub parts: Vec<(&'static str, u64)>,
}

/// The car you are in. Read-only commands (`write` false) fall back to the nearest car within
/// 3 m; a preset never does, since the nearest car can be one beside you in traffic and a preset
/// changes every car of its model.
pub(crate) fn live(g: &Game, write: bool) -> Result<Live, String> {
    let v = match crate::vehx::my_vehicle(g) {
        Some(v) => v,
        None if write => return Err(tr("get in the car first (presets only change the car you are in)").into()),
        None => crate::spawn::nearest_vehicle(g, 3.0).ok_or(tr("no vehicle within 3 m"))?,
    };
    let c = vi::chain(&vi::Live, g.base, v).map_err(|e| format!("vehicle {v:#x}: {e}"))?;
    Ok(Live { vehicle: v, name: c.name, parent: c.parent, parts: c.parts.iter().map(|p| (p.0, p.1)).collect() })
}

fn load(tag: &str) -> Result<Snap, String> {
    if !tag_ok(tag) {
        return Err(format!("bad tag {tag:?} (letters, digits, _ and -, up to 32)"));
    }
    let path = snap_path(tag).ok_or("no log folder")?;
    let t = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    from_text(&t)
}

fn cmd_diff(g: &Game, args: &[&str]) -> String {
    match args {
        ["save", tag] => {
            if !tag_ok(tag) {
                return format!("bad tag {tag:?} (letters, digits, _ and -, up to 32)");
            }
            let l = match live(g, false) {
                Ok(l) => l,
                Err(e) => return e,
            };
            let s = snapshot(&vi::Live, l.name, l.parent, &l.parts);
            let Some(path) = snap_path(tag) else { return "no log folder".into() };
            match std::fs::write(&path, to_text(&s)) {
                Ok(()) => format!("vehicle {:#x} entry {:08x}: {} blocks saved to {}", l.vehicle, s.name, s.blocks.len(), path.display()),
                Err(e) => format!("{}: {e}", path.display()),
            }
        }
        ["list"] => {
            let Some(dir) = snap_path("x").and_then(|p| p.parent().map(std::path::Path::to_path_buf)) else { return "no log folder".into() };
            let mut tags: Vec<String> = std::fs::read_dir(dir)
                .map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter_map(|n| Some(n.strip_prefix("handling-snap-")?.strip_suffix(".txt")?.to_string())).collect())
                .unwrap_or_default();
            tags.sort();
            if tags.is_empty() { "no snapshots".into() } else { tags.join(" ") }
        }
        [a, b] => {
            let sa = match load(a) {
                Ok(s) => s,
                Err(e) => return e,
            };
            let sb = if *b == "now" {
                match live(g, false) {
                    Ok(l) => snapshot(&vi::Live, l.name, l.parent, &l.parts),
                    Err(e) => return e,
                }
            } else {
                match load(b) {
                    Ok(s) => s,
                    Err(e) => return e,
                }
            };
            let (lines, ptrs) = diff(&sa, &sb);
            for l in &lines {
                crate::log!("handling diff {a} {b}: {l}");
            }
            let head: Vec<&str> = lines.iter().take(3).map(String::as_str).collect();
            format!("{} differences logged ({ptrs} pointer words ignored){}{}", lines.len(), if head.is_empty() { "" } else { "; first: " }, head.join(" | "))
        }
        _ => USAGE.into(),
    }
}

fn cmd_verify(g: &Game, q: &str) -> String {
    let fields = vi::find_fields(q);
    if fields.is_empty() {
        return format!("no field matches {q:?}");
    }
    let l = match live(g, false) {
        Ok(l) => l,
        Err(e) => return e,
    };
    let mut notes = Vec::new();
    let insts = vi::instances_at(&vi::Live, Some(g.base), &l.parts, &mut notes);
    let (lines, bad) = verify(&vi::Live, &insts, &fields);
    for x in lines.iter().chain(&notes) {
        crate::log!("handling verify {:08x}: {x}", l.name);
    }
    if lines.len() <= 4 {
        format!("{} ({bad} out of range)", lines.join(" | "))
    } else {
        format!("{} readings logged, {bad} out of range or unreadable", lines.len())
    }
}

fn cmd_preset(g: &Game, args: &[&str]) -> String {
    let (name, dry) = match args {
        ["list"] => return PRESETS.iter().map(|p| format!("{} ({})", p.name, p.about)).collect::<Vec<_>>().join("; "),
        ["stock"] => return restore_all(),
        [n] => (*n, false),
        [n, "dry"] => (*n, true),
        _ => return USAGE.into(),
    };
    let Some(p) = PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(name)) else { return format!("no preset {name:?}") };
    let l = match live(g, true) {
        Ok(l) => l,
        Err(e) => return e,
    };
    let mut notes = Vec::new();
    let insts = vi::instances(&vi::Live, &l.parts, &mut notes);
    let plan = plan(&vi::Live, &insts, p, stock_of, vi::is_validated);
    for s in &plan.skipped {
        crate::log!("handling preset {} {:08x}: skipped {s}", p.name, l.name);
    }
    for w in &plan.writes {
        crate::log!("handling preset {} {:08x}: {}write {} = {}", p.name, l.name, if dry { "would " } else { "" }, w.label, f32::from_bits(w.new));
    }
    if dry {
        return format!("{}: {} validated writes, {} skipped (dry run, logged)", p.name, plan.writes.len(), plan.skipped.len());
    }
    let n = plan.writes.len();
    match commit(plan.writes) {
        Ok(0) => format!("{}: nothing written; {} changes skipped (fields not validated yet, see log)", p.name, plan.skipped.len()),
        Ok(w) => format!("{}: {w} of {n} values written to entry {:08x} (every car of this model), {} skipped", p.name, l.name, plan.skipped.len()),
        Err(e) => format!("{}: refused: {e}", p.name),
    }
}

/// devcmd `handling diff|verify|preset ...` (see the file head).
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    match args {
        ["diff", rest @ ..] => cmd_diff(g, rest),
        ["verify", rest @ ..] if !rest.is_empty() => cmd_verify(g, &rest.join(" ")),
        ["preset", rest @ ..] => cmd_preset(g, rest),
        _ => USAGE.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct Fake(BTreeMap<u64, Vec<u8>>);
    impl Fake {
        fn put(&mut self, at: u64, b: &[u8]) {
            self.0.insert(at, b.to_vec());
        }
        fn f(&mut self, at: u64, v: f32) {
            let (&s, b) = self.0.range_mut(..=at).next_back().unwrap();
            let o = (at - s) as usize;
            b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    impl Mem for Fake {
        fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
            let (&s, b) = self.0.range(..=at).next_back()?;
            let o = (at - s) as usize;
            b.get(o..o + n).map(<[u8]>::to_vec)
        }
    }

    const CH: u64 = 0x10_0000;
    const WH: u64 = 0x20_0000;
    const SU: u64 = 0x30_0000;
    const AX: u64 = 0x40_0000;
    const TY: u64 = 0x50_0000;
    const DT: u64 = 0x60_0000;
    const GR: u64 = 0x70_0000;

    /// A car with Chassis, Wheels (2 tyre items), Suspension (2 axles) and Drivetrain (3 gears).
    fn car() -> (Fake, Vec<(&'static str, u64)>) {
        let mut m = Fake(BTreeMap::new());
        let mut c = vec![0u8; 0xd0];
        c[0..8].copy_from_slice(&0x1_4655_9480u64.to_le_bytes());
        m.put(CH, &c);
        m.f(CH + 8, 1500.0);
        m.f(CH + 0x28, 0.1);
        let mut w = vec![0u8; 0x210];
        w[0x1f8..0x200].copy_from_slice(&TY.to_le_bytes());
        w[0x200..0x202].copy_from_slice(&2u16.to_le_bytes());
        m.put(WH, &w);
        m.f(WH + 8, 0.7);
        m.f(WH + 0xc, 1.0 / 0.7);
        m.f(WH + 0xb4, 0.5);
        let mut t = vec![0u8; 0x68];
        t[4..8].copy_from_slice(&1u32.to_le_bytes());
        t[0x34 + 4..0x34 + 8].copy_from_slice(&4u32.to_le_bytes());
        m.put(TY, &t);
        for (i, (mx, mn)) in [(2.0f32, 1.8f32), (2.1, 1.7)].into_iter().enumerate() {
            m.f(TY + i as u64 * 0x34 + 0x24, mx);
            m.f(TY + i as u64 * 0x34 + 0x28, mn);
        }
        let mut s = vec![0u8; 0x48];
        s[8..16].copy_from_slice(&AX.to_le_bytes());
        s[0x10..0x12].copy_from_slice(&2u16.to_le_bytes());
        m.put(SU, &s);
        let mut a = vec![0u8; 0x1e0];
        a[0xd8..0xdc].copy_from_slice(&1u32.to_le_bytes());
        a[0xf0 + 0xd8..0xf0 + 0xdc].copy_from_slice(&4u32.to_le_bytes());
        m.put(AX, &a);
        m.f(AX + 0xac, 0.2);
        m.f(AX + 0xf0 + 0xac, 0.1);
        let mut d = vec![0u8; 0xf8];
        d[0xb8..0xc0].copy_from_slice(&GR.to_le_bytes());
        d[0xc0..0xc2].copy_from_slice(&3u16.to_le_bytes());
        m.put(DT, &d);
        m.put(GR, &[-3.0f32, 2.5, 1.5].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        (m, vec![("Chassis", CH), ("Wheels", WH), ("Suspension", SU), ("Drivetrain", DT)])
    }

    fn insts(m: &Fake, parts: &[(&'static str, u64)]) -> Vec<Inst> {
        vi::instances(m, parts, &mut Vec::new())
    }

    #[test]
    fn snapshot_round_trips_and_lists_blocks() {
        let (m, parts) = car();
        let s = snapshot(&m, 0xc1e9_08d2, 0xfb86_8f5b, &parts);
        let labels: Vec<&str> = s.blocks.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, ["Chassis", "Wheels", "Suspension", "Drivetrain", "SuspensionInfo[0]", "SuspensionInfo[1]", "TyreInfo[0]", "TyreInfo[1]", "GearRatios"]);
        assert_eq!(s.blocks[0].bytes.len(), 0xd0);
        assert_eq!(s.blocks.last().unwrap().bytes.len(), 12);
        let t = to_text(&s);
        assert!(t.starts_with("# worldsmith handling snapshot v1\nentry c1e908d2 fb868f5b\nChassis Chassis 100000 "));
        assert_eq!(from_text(&t).unwrap(), s);
        assert!(from_text("entry zz 0\n").is_err());
        assert!(from_text("entry 1 2\nChassis Chassis 10 abc\n").is_err());
        assert!(from_text("").is_err());
        // a hand-edited file with a non-ASCII byte pair is an error, not a panic
        assert!(from_text("entry 1 2\nChassis Chassis 10 a\u{e9}b\n").is_err());
    }

    #[test]
    fn diff_names_fields_and_ignores_pointers() {
        let (mut m, parts) = car();
        let a = snapshot(&m, 1, 2, &parts);
        m.f(WH + 0xb4, 1.5);
        m.f(WH + 0x14c, 35.0); // unmapped word
        m.f(CH + 0x28, 0.3); // CoM z lane
        m.f(TY + 0x34 + 0x28, 1.0);
        m.f(GR + 4, 3.0);
        let mut b = snapshot(&m, 1, 2, &parts);
        // same data at another address: the array pointer differs but is not reported
        let mut a = a;
        let w = a.blocks.iter_mut().find(|x| x.label == "Wheels").unwrap();
        w.bytes[0x1f8..0x200].copy_from_slice(&0x2_0000_1000u64.to_le_bytes());
        let w = b.blocks.iter_mut().find(|x| x.label == "Wheels").unwrap();
        w.bytes[0x1f8..0x200].copy_from_slice(&0x2_1234_5670u64.to_le_bytes());
        let (lines, ptrs) = diff(&a, &b);
        assert_eq!(ptrs, 1, "{lines:#?}");
        assert!(lines.contains(&"Wheels +0xb4: 0.5 -> 1.5  [fBrakeForce (High)]".to_string()), "{lines:#?}");
        assert!(lines.contains(&"Wheels +0x14c: 0 -> 35  [unmapped]".to_string()));
        assert!(lines.contains(&"Chassis +0x28: 0.1 -> 0.3  [CentreOfMassOffset.z (High)]".to_string()));
        assert!(lines.contains(&"TyreInfo[1] +0x28: 1.7 -> 1  [fRoadTractionSliding (traction curve min, set A) (High)]".to_string()));
        assert!(lines.contains(&"GearRatios +0x4: 2.5 -> 3  [gear[1]]".to_string()));
        assert_eq!(lines.len(), 5);
        // different entries and missing blocks are reported
        let mut c = b.clone();
        c.name = 9;
        c.blocks.retain(|x| x.label != "GearRatios");
        let (l2, _) = diff(&b, &c);
        assert!(l2[0].starts_with("entries differ: 00000001"));
        assert!(l2.contains(&"GearRatios: only in A".to_string()));
        assert!(diff(&a, &a).0.is_empty());
    }

    #[test]
    fn verify_reports_range_per_block() {
        let (mut m, parts) = car();
        m.f(TY + 0x24, 9.0);
        let i = insts(&m, &parts);
        let (l, bad) = verify(&m, &i, &vi::find_fields("TyreInfo+0x24"));
        assert_eq!(bad, 1);
        assert_eq!(l[0], "TyreInfo[0]+0x24 fRoadTractionPeak (traction curve max, set A) = 9 expect 0..5 OUT OF RANGE (High, not validated)");
        assert_eq!(l[1], "TyreInfo[1]+0x24 fRoadTractionPeak (traction curve max, set A) = 2.1 expect 0..5 OK (High, not validated)");
        let (l, bad) = verify(&m, &i, &vi::find_fields("Wheels+0xb4"));
        assert_eq!((l.len(), bad), (1, 0));
        assert!(l[0].starts_with("Wheels+0xb4 fBrakeForce = 0.5 expect 0..10 OK (High"));
        let (l, _) = verify(&m, &i, &vi::find_fields("Chassis+0x28"));
        assert!(l[0].contains("CentreOfMassOffset = (0, 0, 0.1)"), "{l:?}");
        let (l, bad) = verify(&m, &i, &vi::find_fields("fOilVolume"));
        assert_eq!(bad, 0);
        assert!(l[0].contains("part absent"));
        assert!(vi::find_fields("nothing like this").is_empty());
        assert_eq!(vi::find_fields("all").len(), vi::FIELDS.len());
        // flags have no range
        let (l, bad) = verify(&m, &i, &vi::find_fields("Wheels+0x208"));
        assert_eq!(bad, 0);
        assert!(l[0].contains("no range"));
    }

    #[test]
    fn presets_write_only_validated_fields() {
        let (m, parts) = car();
        let i = insts(&m, &parts);
        let grip = PRESETS.iter().find(|p| p.name == "grip").unwrap();
        // nothing validated: everything is skipped, nothing written
        let p = plan(&m, &i, grip, |_| None, vi::is_validated);
        assert!(p.writes.is_empty());
        assert!(p.skipped.iter().any(|s| s.starts_with("TyreInfo[0] +0x24 fRoadTractionPeak (traction curve max, set A): 2 -> 2.") && s.ends_with("(High, not validated)")), "{:#?}", p.skipped);
        // brake force validated: only it is written, from stock, clamped
        let only = |part: &str, off: u64| part == "Wheels" && off == 0xb4;
        let p = plan(&m, &i, grip, |_| None, only);
        assert_eq!(p.writes, vec![Write { label: "Wheels +0xb4".into(), part: "Wheels", field: 0xb4, at: WH + 0xb4, old: 0.5f32.to_bits(), new: 0.6f32.to_bits() }]);
        // commit refuses fields that are not in VALIDATED, whatever the plan says
        assert!(commit(p.writes.clone()).unwrap_err().contains("not a validated field"));
        // base is the stock value, so a second run does not stack
        let p2 = plan(&m, &i, grip, |a| (a == WH + 0xb4).then_some(0.5f32.to_bits()), only);
        assert_eq!(p2.writes[0].new, 0.6f32.to_bits());
    }

    #[test]
    fn presets_pick_axles_link_steering_and_clamp() {
        let (m, parts) = car();
        let i = insts(&m, &parts);
        let drift = PRESETS.iter().find(|p| p.name == "drift").unwrap();
        // rear-only ops go to the elements whose axle mask has 0x4
        let all = |_: &str, _: u64| true;
        let p = plan(&m, &i, drift, |_| None, all);
        let at = |a: u64| p.writes.iter().find(|w| w.at == a).map(|w| f32::from_bits(w.new));
        assert_eq!(at(TY + 0x24), None);
        assert!((at(TY + 0x34 + 0x24).unwrap() - 2.1 * 0.85).abs() < 1e-5);
        assert!((at(AX + 0xf0 + 0xac).unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(at(AX + 0xac), None);
        // steering lock writes its inverse with it
        let lock = at(WH + 8).unwrap();
        assert!((lock - 0.91).abs() < 1e-5);
        assert!((at(WH + 0xc).unwrap() - 1.0 / lock).abs() < 1e-5);
        // ... and is skipped when the inverse is not validated
        let no_inv = |part: &str, off: u64| !(part == "Wheels" && off == 0xc);
        let p = plan(&m, &i, drift, |_| None, no_inv);
        assert!(p.writes.iter().all(|w| w.at != WH + 8 && w.at != WH + 0xc));
        assert!(p.skipped.iter().any(|s| s.contains("fSteeringLock") && s.contains("linked field not validated")));
        // results stay inside the field's plausible range
        let heavy = PRESETS.iter().find(|p| p.name == "heavy").unwrap();
        let mut big = Fake(m.0.clone());
        big.f(CH + 8, 400_000.0);
        let p = plan(&big, &i, heavy, |_| None, all);
        assert_eq!(p.writes.iter().find(|w| w.at == CH + 8).map(|w| f32::from_bits(w.new)), Some(500_000.0));
        // missing parts are reported, not written
        assert!(p.skipped.iter().any(|s| s.starts_with("Engine+0x20")));
    }

    #[test]
    fn every_preset_op_targets_a_mapped_number() {
        for p in PRESETS {
            assert!(!p.ops.is_empty() && tag_ok(p.name), "{}", p.name);
            for &(part, off, _, op) in p.ops {
                let f = vi::field_at(part, off).unwrap_or_else(|| panic!("{} {part}+{off:#x} unmapped", p.name));
                assert!(matches!(f.kind, Kind::F32 | Kind::Vec3), "{} {part}+{off:#x}", p.name);
                assert_eq!(off % 4, 0);
                if let Op::Set(v) = op {
                    assert!((f.lo..=f.hi).contains(&v), "{} {part}+{off:#x}", p.name);
                }
            }
        }
        assert!(tag_ok("banshee_1") && !tag_ok("") && !tag_ok("../x") && !tag_ok(&"a".repeat(33)));
    }
}
