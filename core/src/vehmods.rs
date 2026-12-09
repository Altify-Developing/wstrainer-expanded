// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Per-vehicle looks and tuning memory (HANDLING.md sections 17 and 18). Static map only: nothing
//! here was checked in a live round yet.
//!
//!   vehicle mods dump            log every field below, the paint layers, neon and catalog items
//!   vehicle mods fields          list the fields, their confidence and whether they are writable
//!   vehicle mods set <f> <v>     write one field of the car you are in; refused unless <f> is in
//!                                VALIDATED (empty until a live round confirms it)
//!   vehicle mods stock           put back the first value seen at each address `set` changed
//!
//! Paint, neon and catalog items are not plain numbers in this build: they are the car's installed
//! catalog items (look component, column 0x1E, +0x304 count / +0x308 item definitions), and paint
//! is a colour value record inside a paint item. Those are listed by the dump and never written here
//! (spawn.rs owns the respray / install paths).

use crate::handling_vi::{self as vi, Mem};
use crate::locate::Game;
use std::fmt::Write as _;
use std::sync::Mutex;

pub const USAGE: &str = "vehicle mods dump | vehicle mods fields | vehicle mods set <field> <value> | vehicle mods stock";

/// Where a field lives. Components are entity component columns (`handling_vi::component`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    /// column 0x1E, getter 0x144E68150: catalog items, paint, mod kit
    Look,
    /// column 0x06, getter 0x144DA0DF0: general vehicle flags (365 callers)
    Flags,
    /// column 0x0C, getter 0x144EC2D10: control settings (CHEAT_POWER_INCREASE)
    Control,
    /// column 0x10, getter 0x145056860: drivetrain / gearbox (HANDLING.md 11.1)
    Drive,
    /// draw handler extension type 0x15 of [vehicle+0x28] (0x144F56F90): shader effect
    Effect,
}

impl Base {
    pub fn column(self) -> Option<u64> {
        match self {
            Base::Look => Some(0x1e),
            Base::Flags => Some(0x06),
            Base::Control => Some(0x0c),
            Base::Drive => Some(0x10),
            Base::Effect => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Base::Look => "Look",
            Base::Flags => "Flags",
            Base::Control => "Control",
            Base::Drive => "Drive",
            Base::Effect => "Effect",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    I8,
    U32,
    F32,
    /// u32 word, only these bits are meaningful
    Bits(u32),
}

impl Ty {
    pub fn size(self) -> usize {
        match self {
            Ty::I8 => 1,
            _ => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conf {
    High,
    Medium,
    Low,
}

impl Conf {
    pub fn name(self) -> &'static str {
        match self {
            Conf::High => "high",
            Conf::Medium => "medium",
            Conf::Low => "low",
        }
    }
}

#[derive(Debug)]
pub struct Field {
    pub name: &'static str,
    pub base: Base,
    pub off: u64,
    pub ty: Ty,
    pub conf: Conf,
    /// plausible range; writes outside it are refused
    pub range: (f32, f32),
    /// may ever be written (still needs VALIDATED)
    pub writable: bool,
    pub evidence: &'static str,
}

pub const FIELDS: &[Field] = &[
    Field { name: "mod_kit", base: Base::Look, off: 0x518, ty: Ty::I8, conf: Conf::Medium, range: (-1.0, 3.0), writable: true, evidence: "SET_VEHICLE_MOD_KIT body 0x144A9CCF0 -> 0x143D45FF0 stores the kit byte; -1 path 0x143D46040 stores 0xFF" },
    Field { name: "mod_kit_value", base: Base::Look, off: 0x51c, ty: Ty::F32, conf: Conf::Medium, range: (-1.0, 1.0e6), writable: false, evidence: "0x143D45FF0: u32 [[look+0x298]+0x28+kit*4] - 1.0; -1.0 with no kit (derived, never written)" },
    Field { name: "look_items", base: Base::Look, off: 0x304, ty: Ty::U32, conf: Conf::High, range: (0.0, 512.0), writable: false, evidence: "count of installed catalog items (+0x308 array); spawn.rs install/paint paths use it live" },
    Field { name: "power_mult", base: Base::Control, off: 0xb8, ty: Ty::F32, conf: Conf::Medium, range: (0.0, 10.0), writable: true, evidence: "CHEAT_POWER_INCREASE body 0x144A9E620: settings at comp+0x78, 0x1410488A0 copies 32 bytes to +0x78+0x40, float 0 = the value; sets +0xD9 = 1. Other writers of float 0: 0x1449CA2F0 (1 + 4 x clamp, so 1..5) and 0x144997D40 (0.3): a multiplier with 1 = stock" },
    Field { name: "ctrl_f1", base: Base::Control, off: 0xbc, ty: Ty::F32, conf: Conf::Low, range: (0.0, 5.0), writable: false, evidence: "float 1 of the same 7-float block (0x14515DA80 adds 7 floats + a flag byte); 0x144996A10 writes 0.2 x a speed-change term clamped 0..5, with float 3; not a torque multiplier" },
    Field { name: "ctrl_f3", base: Base::Control, off: 0xc4, ty: Ty::F32, conf: Conf::Low, range: (0.0, 5.0), writable: false, evidence: "float 3 of the block; 0x144996A10 writes the speed-change term clamped 0..5; 0x144997760 writes 1.0" },
    Field { name: "top_speed_factor", base: Base::Drive, off: 0x8c, ty: Ty::F32, conf: Conf::Medium, range: (0.0, 5.0), writable: true, evidence: "GET_VEHICLE_ESTIMATED_MAX_SPEED 0x144AABD90: [comp+0x8C] x Drivetrain+0x9C (HANDLING.md 11.1)" },
    Field { name: "interior_r", base: Base::Effect, off: 0x154, ty: Ty::F32, conf: Conf::High, range: (0.0, 1.0), writable: true, evidence: "_SET_INTERIOR_COLOUR body 0x144AA19C0: effect+0x154 = r/255, then 0x1450B6BD0 (dirty)" },
    Field { name: "interior_g", base: Base::Effect, off: 0x158, ty: Ty::F32, conf: Conf::High, range: (0.0, 1.0), writable: true, evidence: "same, g/255" },
    Field { name: "interior_b", base: Base::Effect, off: 0x15c, ty: Ty::F32, conf: Conf::High, range: (0.0, 1.0), writable: true, evidence: "same, b/255" },
    Field { name: "flags_1900", base: Base::Flags, off: 0x10, ty: Ty::Bits(0x1900), conf: Conf::Low, range: (0.0, 0.0), writable: false, evidence: "the table's SET_VEHICLE_LIVERY body 0x144AA5710 sets bits 0x100/0x800/0x1000 from arg bits 0..2; _SET_VEHICLE_ALLOW_DUMMY_CONVERSION sets bit 0x100 of the same word, so these are physics/dummy flags, not a livery (the livery is a catalog item: see `livery_index`)" },
];

/// Fields confirmed in a live round. Writes to anything else are refused.
pub const VALIDATED: &[&str] = &[];

pub fn is_validated(name: &str) -> bool {
    VALIDATED.contains(&name)
}

pub fn field(name: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// Paint layer value slots in priority order (0x141620860 maps them to 0, 1, 2; 0x14377B870 picks the
/// first one present as the car's main colour). The paint build 0x141620590 fills its three colour
/// records from items in the catalog slots `paint1_colour` / `paint2_colour` / `paint3_colour`
/// (`COLOUR_SLOTS`, in that order), so layer k is the game's "paint(k+1)". the game has three paint
/// colours, and each painted part picks one of them (`PART_LAYER_SLOTS`); there is no fixed
/// secondary / pearl / wheel colour as in the previous game.
pub const PAINT_SLOTS: &[(u32, &str, Conf)] = &[(0x7ed7_6b9f, "primary", Conf::Medium), (0x4c44_0679, "paint2", Conf::Medium), (0xa161_30b6, "paint3", Conf::Medium)];
/// Catalog slots of the colour items per layer (joaat "paint1_colour", "paint2_colour",
/// "paint3_colour"; 0x141620590 stores them at accumulator +0x00 / +0x0C / +0x18).
pub const COLOUR_SLOTS: [u32; 3] = [0xfdb5_08cb, 0x9685_3611, 0x5a3d_8325];
/// Catalog slots whose item carries a "layer" value record (type 0x5FB63802, +0x10 = a paint layer
/// slot): the part of the car that slot paints uses that layer. 0x141620590 stores the layer index at
/// accumulator +0x28 .. +0x3C (body is +0x24, always layer 0); 0x141620B30 counts them per layer.
/// Only `d418625e` has a name ("chassis"); the wheel colour, if any, is one of the unnamed five.
pub const PART_LAYER_SLOTS: &[(u32, &str)] = &[(0xad04_b881, "part ad04b881"), (0x8de6_4860, "part 8de64860"), (0x138d_ff3f, "part 138dff3f"), (0x6de8_311a, "part 6de8311a"), (0xe68e_11f7, "part e68e11f7"), (0xd418_625e, "chassis")];
/// Catalog slot of liveries (names-text.tsv "livery"; same as `spawn::LIVERY_SLOT`).
pub const LIVERY_SLOT: u32 = 0x805d_8f10;
/// Colour record strides: paint (0x38) and finish (0x20) tables, as spawn.rs respray tells them apart.
pub const PAINT_STRIDE: u64 = 0x38;
pub const FINISH_STRIDE: u64 = 0x20;
/// Catalog slot of neon items (names-text.tsv "neon").
pub const NEON_SLOT: u32 = 0x91ca_96ee;
const COLOUR_REG: u64 = 0x0a92_2f70;
const ITEM_POOL: u64 = 0x0ab8_3ec0;
const EFFECT_TYPE: u32 = 0x15;
const MAX_ITEMS: u32 = 512;

/// The shader effect of a vehicle: the game's 0x1450705D0 on [vehicle+0x28]+0x18.
pub fn effect(m: &impl Mem, vehicle: u64) -> Option<u64> {
    let d = m.ptr(vehicle + 0x28)? + 0x18;
    let mask = m.bytes(d + 0x10, 8).map(|b| u64::from_le_bytes(b[..8].try_into().unwrap()))?;
    if ((mask >> 31) as u32) & (1 << EFFECT_TYPE) == 0 {
        return None;
    }
    let n = m.u32(d + 4)?.min(64);
    let arr = m.ptr(d + 8)?;
    (0..u64::from(n)).filter_map(|i| m.ptr(arr + 8 * i)).find(|&e| m.u32(e + 0x10) == Some(EFFECT_TYPE))
}

pub fn base_of(m: &impl Mem, base: u64, vehicle: u64, b: Base) -> Option<u64> {
    match b.column() {
        Some(c) => vi::component(m, base, vehicle, c),
        None => effect(m, vehicle),
    }
}

pub fn fmt_value(ty: Ty, b: &[u8]) -> String {
    match ty {
        Ty::I8 => format!("{}", b[0] as i8),
        Ty::U32 => format!("{}", u32::from_le_bytes(b[..4].try_into().unwrap())),
        Ty::F32 => format!("{}", f32::from_le_bytes(b[..4].try_into().unwrap())),
        Ty::Bits(mask) => format!("{:#x}", u32::from_le_bytes(b[..4].try_into().unwrap()) & mask),
    }
}

fn value_f32(ty: Ty, b: &[u8]) -> Option<f32> {
    match ty {
        Ty::I8 => Some(f32::from(b[0] as i8)),
        Ty::U32 => Some(u32::from_le_bytes(b[..4].try_into().unwrap()) as f32),
        Ty::F32 => Some(f32::from_le_bytes(b[..4].try_into().unwrap())),
        Ty::Bits(_) => None,
    }
}

/// One line per field: `name = value [conf] @Base+0xOFF`, or why it could not be read.
pub fn read_fields(m: &impl Mem, base: u64, vehicle: u64) -> Vec<String> {
    FIELDS
        .iter()
        .map(|f| {
            let at = base_of(m, base, vehicle, f.base);
            let Some(at) = at else { return format!("{} = ? ({} not found) [{}]", f.name, f.base.name(), f.conf.name()) };
            match m.bytes(at + f.off, f.ty.size()) {
                Some(b) => {
                    let v = fmt_value(f.ty, &b);
                    let odd = match (value_f32(f.ty, &b), f.ty) {
                        (Some(x), _) if !(f.range.0..=f.range.1).contains(&x) => " OUT OF RANGE",
                        _ => "",
                    };
                    format!("{} = {v}{odd} [{}] @{}+{:#x}", f.name, f.conf.name(), f.base.name(), f.off)
                }
                None => format!("{} = ? (unreadable at {:#x}) [{}]", f.name, at + f.off, f.conf.name()),
            }
        })
        .collect()
}

/// Installed catalog item definitions of the look component (+0x304 count, +0x308 array).
pub fn look_defs(m: &impl Mem, look: u64) -> Vec<u64> {
    let (Some(n), Some(list)) = (m.u32(look + 0x304), m.ptr(look + 0x308)) else { return Vec::new() };
    (0..u64::from(n.min(MAX_ITEMS))).filter_map(|i| m.ptr(list + 8 * i)).collect()
}

/// Value records of an item definition (def+0x2C count, def+0x30 array of items, item+0x10 value).
fn values(m: &impl Mem, def: u64) -> Vec<u64> {
    let (Some(n), Some(arr)) = (m.u32(def + 0x2c), m.ptr(def + 0x30)) else { return Vec::new() };
    (0..u64::from(n.min(8))).filter_map(|j| m.ptr(m.ptr(arr + 8 * j)? + 0x10)).collect()
}

/// Length of the run of same-kind colour records around `v` with stride `vs` (capped at 64 a side).
pub fn run_len(m: &impl Mem, v: u64, vs: u64) -> u64 {
    let key = |x: u64| Some((m.bytes(x, 8)?, m.u32(x + 0x10)?));
    let Some(k) = key(v) else { return 0 };
    let same = |x: u64| key(x).as_ref() == Some(&k);
    let mut n = 1;
    for dir in [-1i64, 1] {
        for s in 1..=64u64 {
            let x = (v as i64 + dir * (s * vs) as i64) as u64;
            if !same(x) {
                break;
            }
            n += 1;
        }
    }
    n
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    /// "paint" or "finish"
    pub kind: &'static str,
    pub layer: usize,
    pub slot: u32,
    pub colour: u32,
    pub item: u32,
}

/// Paint and finish values on the car: each installed item whose value record has a paint layer
/// slot (+0x10) and sits in a paint (0x38) or finish (0x20) table run of 16 or more.
pub fn paints(m: &impl Mem, look: u64) -> Vec<Paint> {
    let mut out = Vec::new();
    for d in look_defs(m, look) {
        let item = m.u32(d + 0x20).unwrap_or(0);
        for v in values(m, d) {
            let Some(slot) = m.u32(v + 0x10) else { continue };
            let Some(layer) = PAINT_SLOTS.iter().position(|p| p.0 == slot) else { continue };
            let kind = if run_len(m, v, PAINT_STRIDE) >= 16 {
                "paint"
            } else if run_len(m, v, FINISH_STRIDE) >= 16 {
                "finish"
            } else {
                continue;
            };
            out.push(Paint { kind, layer, slot, colour: m.u32(v + 0x14).unwrap_or(0), item });
        }
    }
    out
}

/// RGBA of a colour hash from the colour registry (def+0x20 hash, def+0x2C rgba).
pub fn colour_rgba(m: &impl Mem, base: u64, hash: u32) -> Option<[u8; 4]> {
    let reg = m.ptr(base + COLOUR_REG)?;
    let pool = m.ptr(base + ITEM_POOL)?;
    let (n, arr) = (m.u32(reg + 0x14)?, m.ptr(reg + 0x18)?);
    (0..u64::from(n.min(4096))).filter_map(|i| m.u32(arr + 4 * i).filter(|&o| o != 0)).map(|o| pool + u64::from(o)).find(|&d| m.u32(d + 0x20) == Some(hash)).and_then(|d| m.bytes(d + 0x2c, 4)).map(|b| [b[0], b[1], b[2], b[3]])
}

/// (item hash, slot hash) of each installed item; `slot_of` maps an item to its catalog slot.
pub fn items(m: &impl Mem, look: u64, slot_of: &impl Fn(u32) -> Option<u32>) -> Vec<(u32, u32)> {
    look_defs(m, look).into_iter().filter_map(|d| m.u32(d + 0x20)).map(|it| (it, slot_of(it).unwrap_or(0))).collect()
}

/// Which paint layer each painted part uses: for every installed item in a `PART_LAYER_SLOTS` slot,
/// the first value record whose +0x10 is a paint layer slot. (slot, item, layer index or None).
pub fn part_layers(m: &impl Mem, look: u64, slot_of: impl Fn(u32) -> Option<u32>) -> Vec<(u32, u32, Option<usize>)> {
    let mut out = Vec::new();
    for d in look_defs(m, look) {
        let Some(item) = m.u32(d + 0x20) else { continue };
        let Some(slot) = slot_of(item).filter(|s| PART_LAYER_SLOTS.iter().any(|p| p.0 == *s)) else { continue };
        let layer = values(m, d).into_iter().find_map(|v| m.u32(v + 0x10).and_then(|h| PAINT_SLOTS.iter().position(|p| p.0 == h)));
        out.push((slot, item, layer));
    }
    out
}

/// The livery as the previous game's index: the installed item in the livery slot and its 1-based
/// position in the model's livery list (`spawn::liveries` order). None when no livery item is fitted.
pub fn livery_index(items: &[(u32, u32)], model_liveries: &[u32]) -> Option<(u32, Option<usize>)> {
    let it = items.iter().find(|x| x.1 == LIVERY_SLOT)?.0;
    Some((it, model_liveries.iter().position(|&l| l == it).map(|i| i + 1)))
}

fn layer_name(layer: Option<usize>) -> &'static str {
    match layer.and_then(|l| PAINT_SLOTS.get(l)) {
        Some(p) => p.1,
        None => "no layer record",
    }
}

/// Every dump line for one vehicle. `model_liveries` is the model's livery item list (may be empty).
pub fn dump(m: &impl Mem, base: u64, vehicle: u64, slot_of: impl Fn(u32) -> Option<u32>, model_liveries: &[u32]) -> Vec<String> {
    let mut out = read_fields(m, base, vehicle);
    let Some(look) = base_of(m, base, vehicle, Base::Look) else {
        out.push("look component not found: no paint, neon or items".into());
        return out;
    };
    let ps = paints(m, look);
    for (i, (slot, name, conf)) in PAINT_SLOTS.iter().enumerate() {
        let here: Vec<&Paint> = ps.iter().filter(|p| p.layer == i).collect();
        if here.is_empty() {
            out.push(format!("paint {name} ({slot:08x}) = none [{}]", conf.name()));
        }
        for p in here {
            let rgb = colour_rgba(m, base, p.colour).map_or("rgb ?".to_string(), |c| format!("rgb {},{},{}", c[0], c[1], c[2]));
            out.push(format!("{} {name} ({slot:08x}) = {:08x} {rgb} item {:08x} [{}]", p.kind, p.colour, p.item, conf.name()));
        }
    }
    let its = items(m, look, &slot_of);
    for (k, cs) in COLOUR_SLOTS.iter().enumerate() {
        let here: Vec<String> = its.iter().filter(|x| x.1 == *cs).map(|x| format!("{:08x}", x.0)).collect();
        out.push(format!("colour item {} ({cs:08x}) = {} [medium]", PAINT_SLOTS[k].1, if here.is_empty() { "none".to_string() } else { here.join(",") }));
    }
    let pl = part_layers(m, look, &slot_of);
    for (slot, name) in PART_LAYER_SLOTS {
        let here: Vec<String> = pl.iter().filter(|x| x.0 == *slot).map(|x| format!("{} item {:08x}", layer_name(x.2), x.1)).collect();
        out.push(format!("part layer {name} ({slot:08x}) = {} [low]", if here.is_empty() { "default".to_string() } else { here.join(", ") }));
    }
    out.push("paint wheel = not mapped (one of the part layer slots above; which one is not known) [low]".into());
    let neon: Vec<(u32, u64)> = look_defs(m, look).into_iter().filter_map(|d| Some((m.u32(d + 0x20)?, d))).filter(|x| slot_of(x.0) == Some(NEON_SLOT)).collect();
    out.push(format!("neon = {} [medium]{}", if neon.is_empty() { "off" } else { "on" }, if neon.is_empty() { String::new() } else { format!(" items {}", neon.iter().map(|x| format!("{:08x}", x.0)).collect::<Vec<_>>().join(",")) }));
    for (it, d) in &neon {
        // a neon item's colour, if it carries a colour value record like paint items do (+0x14)
        let c = values(m, *d).into_iter().find_map(|v| {
            let h = m.u32(v + 0x14)?;
            colour_rgba(m, base, h).map(|c| (h, c))
        });
        out.push(match c {
            Some((h, c)) => format!("neon colour {it:08x} = {h:08x} rgb {},{},{} [low]", c[0], c[1], c[2]),
            None => format!("neon colour {it:08x} = not mapped (no colour record on the item) [low]"),
        });
    }
    out.push(match livery_index(&its, model_liveries) {
        None => format!("livery = none of {} [medium]", model_liveries.len()),
        Some((it, Some(i))) => format!("livery = {i} of {} item {it:08x} [medium]", model_liveries.len()),
        Some((it, None)) => format!("livery = item {it:08x}, not in the model's list of {} [medium]", model_liveries.len()),
    });
    let mut slots: Vec<(u32, Vec<u32>)> = Vec::new();
    for (it, sl) in its {
        match slots.iter_mut().find(|s| s.0 == sl) {
            Some(s) => s.1.push(it),
            None => slots.push((sl, vec![it])),
        }
    }
    let mut t = format!("mod slots ({}):", slots.len());
    for (sl, list) in &slots {
        let _ = write!(t, " {sl:08x}=");
        let _ = write!(t, "{}", list.iter().map(|i| format!("{i:08x}")).collect::<Vec<_>>().join(","));
    }
    out.push(t);
    out
}

// ---- gated writers ----

#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    pub field: &'static str,
    pub at: u64,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

/// Plan one write. Refused when the field is unknown, read-only, not validated, the value does not
/// parse or is out of range. `old` is the current bytes at the address.
pub fn plan_write(name: &str, value: &str, at_base: Option<u64>, old: Option<Vec<u8>>, validated: impl Fn(&str) -> bool) -> Result<Write, String> {
    let f = field(name).ok_or_else(|| format!("no field {name:?}"))?;
    if !f.writable {
        return Err(format!("{} is read-only", f.name));
    }
    if !validated(f.name) {
        return Err(format!("{} is not a validated field; nothing written", f.name));
    }
    let x: f32 = value.trim().parse().map_err(|_| format!("bad value {value:?}"))?;
    if !x.is_finite() || !(f.range.0..=f.range.1).contains(&x) {
        return Err(format!("{} = {x} outside {}..{}", f.name, f.range.0, f.range.1));
    }
    let new = match f.ty {
        Ty::I8 => {
            if x.fract() != 0.0 {
                return Err(format!("{} takes a whole number", f.name));
            }
            vec![(x as i8) as u8]
        }
        Ty::U32 => {
            if x.fract() != 0.0 || x < 0.0 {
                return Err(format!("{} takes a whole number", f.name));
            }
            (x as u32).to_le_bytes().to_vec()
        }
        Ty::F32 => x.to_le_bytes().to_vec(),
        Ty::Bits(_) => return Err(format!("{} is read-only", f.name)),
    };
    let b = at_base.ok_or_else(|| format!("{} not found on this car", f.base.name()))?;
    let old = old.filter(|o| o.len() == new.len()).ok_or("could not read the current value")?;
    Ok(Write { field: f.name, at: b + f.off, old, new })
}

struct Touched {
    at: u64,
    orig: Vec<u8>,
    last: Vec<u8>,
    field: &'static str,
}

static STOCK: Mutex<Vec<Touched>> = Mutex::new(Vec::new());

fn read_live(at: u64, n: usize) -> Option<Vec<u8>> {
    crate::mem::read_bytes(at, n)
}

/// The only write path: on the game thread, check the value is still the planned old one, then write.
fn commit(w: Write) -> Result<(), String> {
    if !is_validated(w.field) {
        return Err(format!("{} is not a validated field; nothing written", w.field));
    }
    let (at, old, new) = (w.at, w.old.clone(), w.new.clone());
    let r = crate::gamethread::call(move || {
        if read_live(at, old.len()).as_deref() != Some(&old[..]) {
            return false;
        }
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), at as *mut u8, new.len()) };
        true
    });
    match r {
        None => Err("game thread not available".into()),
        Some(false) => Err(format!("{} changed since planning; nothing written", w.field)),
        Some(true) => {
            let mut s = STOCK.lock().unwrap();
            match s.iter_mut().find(|t| t.at == w.at) {
                Some(t) => t.last = w.new,
                None => s.push(Touched { at: w.at, orig: w.old, last: w.new, field: w.field }),
            }
            Ok(())
        }
    }
}

/// Put back the first value seen at each address `set` changed, where it still holds ours.
pub fn restore_all() -> String {
    let job: Vec<(u64, Vec<u8>, Vec<u8>, &'static str)> = STOCK.lock().unwrap().iter().map(|t| (t.at, t.orig.clone(), t.last.clone(), t.field)).collect();
    if job.is_empty() {
        return "nothing to restore".into();
    }
    let r = crate::gamethread::call(move || {
        let (mut n, mut left) = (0, Vec::new());
        for (at, orig, last, f) in &job {
            if read_live(*at, last.len()).as_deref() == Some(&last[..]) {
                unsafe { std::ptr::copy_nonoverlapping(orig.as_ptr(), *at as *mut u8, orig.len()) };
                n += 1;
            } else {
                left.push(*f);
            }
        }
        (n, left)
    });
    let msg = match r {
        None => "vehicle mods: could not restore (game thread not available)".to_string(),
        Some((n, left)) => {
            STOCK.lock().unwrap().clear();
            if left.is_empty() { format!("vehicle mods: restored {n} values") } else { format!("vehicle mods: restored {n}; changed elsewhere, left as is: {}", left.join(", ")) }
        }
    };
    crate::log!("{msg}");
    msg
}

// ---- devcmd ----

fn fields_line() -> String {
    FIELDS.iter().map(|f| format!("{} ({}{}{})", f.name, f.conf.name(), if f.writable { ", writable" } else { "" }, if is_validated(f.name) { ", validated" } else { "" })).collect::<Vec<_>>().join("; ")
}

/// devcmd `vehicle mods ...` (see the file head).
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    match args {
        ["dump"] => {
            let Some(v) = crate::vehx::mine_or_nearest(g, 3.0) else { return "no vehicle within 3 m".into() };
            let slots = crate::spawn::item_slots(g);
            let liv: Vec<u32> = crate::spawn::vehicle_model_hash(v).map(|mh| crate::spawn::liveries(g, mh).into_iter().map(|x| x.0).collect()).unwrap_or_default();
            let base = g.base;
            let lines = crate::gamethread::call(move || dump(&vi::Live, base, v, |it| slots.get(&it).copied(), &liv)).unwrap_or_else(|| vec!["game thread not available".into()]);
            for l in &lines {
                crate::log!("vehicle mods {v:#x}: {l}");
            }
            format!("{} lines logged for {v:#x}", lines.len())
        }
        ["fields"] => fields_line(),
        ["stock"] => restore_all(),
        ["set", name, value] => {
            // refuse before touching the game when the field may not be written
            if let Err(e) = plan_write(name, value, Some(0), field(name).map(|f| vec![0; f.ty.size()]), is_validated) {
                return format!("refused: {e}");
            }
            let Some(v) = crate::vehx::my_vehicle(g) else { return "get in the car first".into() };
            let f = field(name).expect("checked above");
            let b = base_of(&vi::Live, g.base, v, f.base);
            let old = b.and_then(|b| read_live(b + f.off, f.ty.size()));
            match plan_write(name, value, b, old, is_validated).and_then(commit) {
                Ok(()) => format!("{} = {value} on {v:#x}", f.name),
                Err(e) => format!("refused: {e}"),
            }
        }
        _ => USAGE.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Fake(BTreeMap<u64, Vec<u8>>);
    impl Fake {
        fn put(&mut self, at: u64, b: &[u8]) {
            self.0.insert(at, b.to_vec());
        }
        fn q(&mut self, at: u64, v: u64) {
            self.put(at, &v.to_le_bytes());
        }
        fn d(&mut self, at: u64, v: u32) {
            self.put(at, &v.to_le_bytes());
        }
    }
    impl Mem for Fake {
        fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
            let (&s, b) = self.0.range(..=at).next_back()?;
            let o = (at - s) as usize;
            b.get(o..o + n).map(<[u8]>::to_vec)
        }
    }

    const BASE: u64 = 0x1_4000_0000;
    const VEH: u64 = 0x10_0000;

    /// A car with components laid out as the game's getter expects (one slot per column).
    fn car() -> (Fake, u64) {
        let mut m = Fake::default();
        m.put(VEH, &[0u8; 0x100]);
        m.d(VEH + 0x9c, 0x4_0000 | 1); // entity type tag + row 1
        m.d(BASE + 0x0abb_dfe4, 0x20);
        let (slots, mgr) = (0x20_0000u64, 0x21_0000u64);
        m.q(BASE + 0x0abb_dff0, slots);
        m.q(BASE + 0x0abb_e000, mgr);
        let mut table = vec![0xffu8; 0x100];
        let mut mg = vec![0u8; 0x200];
        for (col, store) in [(0x1eu64, 0x30_0000u64), (0x06, 0x31_0000), (0x0c, 0x32_0000), (0x10, 0x33_0000)] {
            table[((0x20 + col) * 2) as usize..((0x20 + col) * 2 + 2) as usize].copy_from_slice(&0u16.to_le_bytes());
            mg[(col * 0x10) as usize..(col * 0x10 + 8) as usize].copy_from_slice(&store.to_le_bytes());
            mg[(col * 0x10 + 8) as usize..(col * 0x10 + 12) as usize].copy_from_slice(&0x600u32.to_le_bytes());
            m.put(store, &[0u8; 0x600]);
        }
        m.put(slots, &table);
        m.put(mgr, &mg);
        let look = 0x30_0000;
        // look +0x518 kit 2, +0x51C 0.5, flags word, power 1.5, top speed factor 1
        let mut l = vec![0u8; 0x600];
        l[0x518] = 2;
        l[0x51c..0x520].copy_from_slice(&0.5f32.to_le_bytes());
        m.put(look, &l);
        let mut fl = vec![0u8; 0x600];
        fl[0x10..0x14].copy_from_slice(&0x0000_0900u32.to_le_bytes());
        m.put(0x31_0000, &fl);
        let mut c = vec![0u8; 0x600];
        c[0xb8..0xbc].copy_from_slice(&1.5f32.to_le_bytes());
        m.put(0x32_0000, &c);
        let mut dr = vec![0u8; 0x600];
        dr[0x8c..0x90].copy_from_slice(&1.0f32.to_le_bytes());
        m.put(0x33_0000, &dr);
        // effect: [veh+0x28] -> draw handler; +0x18 list with mask bit 21 (after >>31), one element type 0x15
        let dh = 0x40_0000u64;
        let mut vb = m.bytes(VEH, 0x100).unwrap();
        vb[0x28..0x30].copy_from_slice(&dh.to_le_bytes());
        m.put(VEH, &vb);
        let mut d = vec![0u8; 0x40];
        d[0x18 + 4..0x18 + 8].copy_from_slice(&1u32.to_le_bytes());
        d[0x18 + 8..0x18 + 16].copy_from_slice(&0x41_0000u64.to_le_bytes());
        d[0x18 + 0x10..0x18 + 0x18].copy_from_slice(&((1u64 << 21) << 31).to_le_bytes());
        m.put(dh, &d);
        m.q(0x41_0000, 0x42_0000);
        let mut e = vec![0u8; 0x200];
        e[0x10..0x14].copy_from_slice(&0x15u32.to_le_bytes());
        e[0x154..0x158].copy_from_slice(&0.25f32.to_le_bytes());
        e[0x158..0x15c].copy_from_slice(&0.5f32.to_le_bytes());
        e[0x15c..0x160].copy_from_slice(&2.0f32.to_le_bytes());
        m.put(0x42_0000, &e);
        (m, look)
    }

    /// A paint table of 20 records (stride vs) of one kind, slot `slot`, colours 0x100+k.
    fn table(m: &mut Fake, at: u64, vs: u64, slot: u32) {
        let mut b = vec![0u8; (vs * 20) as usize];
        for k in 0..20u64 {
            let o = (k * vs) as usize;
            b[o..o + 8].copy_from_slice(&0x5555u64.to_le_bytes());
            b[o + 0x10..o + 0x14].copy_from_slice(&slot.to_le_bytes());
            b[o + 0x14..o + 0x18].copy_from_slice(&(0x100 + k as u32).to_le_bytes());
        }
        m.put(at, &b);
    }

    /// Installed item def at `d` with hash `item` and one value record `v`.
    fn def(m: &mut Fake, d: u64, item: u32, v: Option<u64>) {
        let mut b = vec![0u8; 0x40];
        b[0x20..0x24].copy_from_slice(&item.to_le_bytes());
        if v.is_some() {
            b[0x2c..0x30].copy_from_slice(&1u32.to_le_bytes());
            b[0x30..0x38].copy_from_slice(&(d + 0x100).to_le_bytes());
        }
        m.put(d, &b);
        if let Some(v) = v {
            m.q(d + 0x100, d + 0x200);
            let mut it = vec![0u8; 0x18];
            it[0x10..0x18].copy_from_slice(&v.to_le_bytes());
            m.put(d + 0x200, &it);
        }
    }

    fn with_items(m: &mut Fake, look: u64, defs: &[u64]) {
        let mut l = m.bytes(look, 0x600).unwrap();
        l[0x304..0x308].copy_from_slice(&(defs.len() as u32).to_le_bytes());
        l[0x308..0x310].copy_from_slice(&0x50_0000u64.to_le_bytes());
        m.put(look, &l);
        let mut arr = Vec::new();
        for d in defs {
            arr.extend_from_slice(&d.to_le_bytes());
        }
        m.put(0x50_0000, &arr);
    }

    #[test]
    fn reads_every_field_and_flags_range() {
        let (m, _) = car();
        let lines = read_fields(&m, BASE, VEH);
        assert_eq!(lines.len(), FIELDS.len());
        assert!(lines.contains(&"mod_kit = 2 [medium] @Look+0x518".to_string()), "{lines:?}");
        assert!(lines.contains(&"power_mult = 1.5 [medium] @Control+0xb8".to_string()));
        assert!(lines.contains(&"top_speed_factor = 1 [medium] @Drive+0x8c".to_string()));
        assert!(lines.contains(&"interior_r = 0.25 [high] @Effect+0x154".to_string()));
        assert!(lines.contains(&"interior_b = 2 OUT OF RANGE [high] @Effect+0x15c".to_string()));
        assert!(lines.contains(&"flags_1900 = 0x900 [low] @Flags+0x10".to_string()));
        assert!(lines.contains(&"ctrl_f1 = 0 [low] @Control+0xbc".to_string()));
    }

    #[test]
    fn slot_names_are_the_joaat_of_their_names() {
        let j = |s: &str| crate::garage::joaat(s);
        assert_eq!(COLOUR_SLOTS, [j("paint1_colour"), j("paint2_colour"), j("paint3_colour")]);
        assert_eq!(LIVERY_SLOT, j("livery"));
        assert_eq!(LIVERY_SLOT, crate::spawn::LIVERY_SLOT);
        assert_eq!(NEON_SLOT, j("neon"));
        assert_eq!(PART_LAYER_SLOTS.iter().find(|p| p.1 == "chassis").map(|p| p.0), Some(j("chassis")));
    }

    #[test]
    fn part_layers_colour_items_livery_and_neon_colour() {
        let (mut m, look) = car();
        // layer records: a part item pointing at layer slot paint2, a chassis item at the primary layer
        m.put(0x60_0000, &[0u8; 0x18]);
        m.d(0x60_0010, 0x4c44_0679);
        m.put(0x61_0000, &[0u8; 0x18]);
        m.d(0x61_0010, 0x7ed7_6b9f);
        def(&mut m, 0x70_0000, 0xa1, Some(0x60_0000)); // part 6de8311a -> paint2
        def(&mut m, 0x71_0000, 0xa2, Some(0x61_0000)); // chassis -> primary
        def(&mut m, 0x72_0000, 0xa3, None); // paint1_colour item
        def(&mut m, 0x73_0000, 0xa4, None); // livery item
        // neon item with a colour record whose +0x14 resolves in the colour registry
        m.put(0x62_0000, &[0u8; 0x18]);
        m.d(0x62_0014, 0x103);
        def(&mut m, 0x74_0000, 0xa5, Some(0x62_0000));
        let (reg, pool, arr) = (0x80_0000u64, 0x81_0000u64, 0x82_0000u64);
        m.q(BASE + COLOUR_REG, reg);
        m.q(BASE + ITEM_POOL, pool);
        let mut r = vec![0u8; 0x20];
        r[0x14..0x18].copy_from_slice(&1u32.to_le_bytes());
        r[0x18..0x20].copy_from_slice(&arr.to_le_bytes());
        m.put(reg, &r);
        m.put(arr, &[0x40, 0, 0, 0]);
        let mut p = vec![0u8; 0x100];
        p[0x60..0x64].copy_from_slice(&0x103u32.to_le_bytes());
        p[0x6c..0x70].copy_from_slice(&[200, 0, 50, 255]);
        m.put(pool, &p);
        with_items(&mut m, look, &[0x70_0000, 0x71_0000, 0x72_0000, 0x73_0000, 0x74_0000]);
        let slot = |it: u32| match it {
            0xa1 => Some(0x6de8_311a),
            0xa2 => Some(0xd418_625e),
            0xa3 => Some(0xfdb5_08cb),
            0xa4 => Some(LIVERY_SLOT),
            0xa5 => Some(NEON_SLOT),
            _ => None,
        };
        assert_eq!(part_layers(&m, look, slot), vec![(0x6de8_311a, 0xa1, Some(1)), (0xd418_625e, 0xa2, Some(0))]);
        let lines = dump(&m, BASE, VEH, slot, &[0xa0, 0xa4, 0xa9]);
        let has = |want: &str| assert!(lines.iter().any(|l| l == want), "missing {want:?} in {lines:?}");
        has("part layer part 6de8311a (6de8311a) = paint2 item 000000a1 [low]");
        has("part layer chassis (d418625e) = primary item 000000a2 [low]");
        has("part layer part ad04b881 (ad04b881) = default [low]");
        has("colour item primary (fdb508cb) = 000000a3 [medium]");
        has("colour item paint2 (96853611) = none [medium]");
        has("livery = 2 of 3 item 000000a4 [medium]");
        has("neon = on [medium] items 000000a5");
        has("neon colour 000000a5 = 00000103 rgb 200,0,50 [low]");
        // a fitted livery the model list does not know, and no livery at all
        assert_eq!(livery_index(&[(0xa4, LIVERY_SLOT)], &[0xa0]), Some((0xa4, None)));
        assert_eq!(livery_index(&[(0xa4, 0x1234)], &[0xa4]), None);
        let none = dump(&m, BASE, VEH, |_| None, &[0xa4]);
        assert!(none.iter().any(|l| l == "livery = none of 1 [medium]"), "{none:?}");
        assert!(none.iter().all(|l| !l.contains("not found")), "the verify script fails on 'not found': {none:?}");
    }

    #[test]
    fn missing_components_are_reported_not_guessed() {
        let (mut m, _) = car();
        m.d(VEH + 0x9c, 0x8_0000 | 1); // not a vehicle tag
        let mut vb = m.bytes(VEH, 0x100).unwrap();
        vb[0x28..0x30].copy_from_slice(&0u64.to_le_bytes());
        m.put(VEH, &vb);
        let lines = dump(&m, BASE, VEH, |_| None, &[]);
        assert!(lines.iter().all(|l| l.contains("not found") || l.contains("? (")), "{lines:?}");
    }

    #[test]
    fn effect_needs_the_mask_bit_and_type() {
        let (mut m, _) = car();
        assert_eq!(effect(&m, VEH), Some(0x42_0000));
        let mut d = m.bytes(0x40_0000, 0x40).unwrap();
        d[0x28..0x30].copy_from_slice(&0u64.to_le_bytes());
        m.put(0x40_0000, &d);
        assert_eq!(effect(&m, VEH), None);
    }

    #[test]
    fn paint_layers_neon_and_slots() {
        let (mut m, look) = car();
        table(&mut m, 0x60_0000, PAINT_STRIDE, 0x7ed7_6b9f);
        table(&mut m, 0x61_0000, FINISH_STRIDE, 0x4c44_0679);
        table(&mut m, 0x62_0000, PAINT_STRIDE, 0xa161_30b6);
        // primary paint colour record 3 (0x103), secondary finish record 5, third layer record 1
        def(&mut m, 0x70_0000, 0xaaaa, Some(0x60_0000 + 3 * PAINT_STRIDE));
        def(&mut m, 0x71_0000, 0xbbbb, Some(0x61_0000 + 5 * FINISH_STRIDE));
        def(&mut m, 0x72_0000, 0xcccc, Some(0x62_0000 + PAINT_STRIDE));
        def(&mut m, 0x73_0000, 0xdddd, None); // neon item
        def(&mut m, 0x74_0000, 0xeeee, None); // spoiler
        with_items(&mut m, look, &[0x70_0000, 0x71_0000, 0x72_0000, 0x73_0000, 0x74_0000]);
        let ps = paints(&m, look);
        assert_eq!(ps.len(), 3);
        assert_eq!(ps[0], Paint { kind: "paint", layer: 0, slot: 0x7ed7_6b9f, colour: 0x103, item: 0xaaaa });
        assert_eq!(ps[1].kind, "finish");
        assert_eq!(ps[1].colour, 0x105);
        assert_eq!(ps[2].layer, 2);
        let slot = |it: u32| match it {
            0xdddd => Some(NEON_SLOT),
            0xeeee => Some(0x1234),
            _ => None,
        };
        let lines = dump(&m, BASE, VEH, slot, &[]);
        assert!(lines.iter().any(|l| l.starts_with("paint primary (7ed76b9f) = 00000103 rgb ? item 0000aaaa")), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("finish paint2 (4c440679) = 00000105")));
        assert!(lines.iter().any(|l| l == "neon = on [medium] items 0000dddd"));
        assert!(lines.iter().any(|l| l.starts_with("mod slots (3):") && l.contains("91ca96ee=0000dddd") && l.contains("00001234=0000eeee")));
    }

    #[test]
    fn a_short_run_is_not_paint() {
        let (mut m, look) = car();
        let mut b = vec![0u8; 0x38 * 4];
        for k in 0..4 {
            b[k * 0x38 + 0x10..k * 0x38 + 0x14].copy_from_slice(&0x7ed7_6b9fu32.to_le_bytes());
        }
        m.put(0x60_0000, &b);
        def(&mut m, 0x70_0000, 0xaaaa, Some(0x60_0000 + 0x38));
        with_items(&mut m, look, &[0x70_0000]);
        assert!(paints(&m, look).is_empty());
        assert!(dump(&m, BASE, VEH, |_| None, &[]).iter().any(|l| l == "neon = off [medium]"));
    }

    #[test]
    fn colour_lookup_by_hash() {
        let (mut m, _) = car();
        let (reg, pool, arr) = (0x80_0000u64, 0x81_0000u64, 0x82_0000u64);
        m.q(BASE + COLOUR_REG, reg);
        m.q(BASE + ITEM_POOL, pool);
        let mut r = vec![0u8; 0x20];
        r[0x14..0x18].copy_from_slice(&2u32.to_le_bytes());
        r[0x18..0x20].copy_from_slice(&arr.to_le_bytes());
        m.put(reg, &r);
        m.put(arr, &[0x40, 0, 0, 0, 0x80, 0, 0, 0]);
        let mut p = vec![0u8; 0x100];
        p[0x60..0x64].copy_from_slice(&0x103u32.to_le_bytes());
        p[0x6c..0x70].copy_from_slice(&[10, 20, 30, 255]);
        p[0xa0..0xa4].copy_from_slice(&0x104u32.to_le_bytes());
        m.put(pool, &p);
        assert_eq!(colour_rgba(&m, BASE, 0x103), Some([10, 20, 30, 255]));
        assert_eq!(colour_rgba(&m, BASE, 0x999), None);
    }

    #[test]
    fn writes_are_refused_unless_validated() {
        // nothing is validated in this build of the map
        assert!(VALIDATED.is_empty());
        let e = plan_write("power_mult", "2", Some(0x1000), Some(vec![0; 4]), is_validated).unwrap_err();
        assert!(e.contains("not a validated field"), "{e}");
        // read-only and unknown fields are refused even when "validated"
        let yes = |_: &str| true;
        assert!(plan_write("look_items", "3", Some(0x1000), Some(vec![0; 4]), yes).unwrap_err().contains("read-only"));
        assert!(plan_write("flags_1900", "1", Some(0x1000), Some(vec![0; 4]), yes).unwrap_err().contains("read-only"));
        assert!(plan_write("mod_kit_value", "1", Some(0x1000), Some(vec![0; 4]), yes).unwrap_err().contains("read-only"));
        assert!(plan_write("nope", "1", Some(0x1000), None, yes).unwrap_err().contains("no field"));
    }

    #[test]
    fn plan_parses_types_and_ranges() {
        let yes = |_: &str| true;
        let w = plan_write("mod_kit", "-1", Some(0x1000), Some(vec![2]), yes).unwrap();
        assert_eq!((w.at, w.old.clone(), w.new.clone()), (0x1518, vec![2], vec![0xff]));
        let w = plan_write("POWER_MULT", "2.5", Some(0x1000), Some(vec![0; 4]), yes).unwrap();
        assert_eq!((w.field, w.at, w.new), ("power_mult", 0x10b8, 2.5f32.to_le_bytes().to_vec()));
        assert!(plan_write("mod_kit", "1.5", Some(0), Some(vec![0]), yes).unwrap_err().contains("whole number"));
        assert!(plan_write("mod_kit", "9", Some(0), Some(vec![0]), yes).unwrap_err().contains("outside"));
        assert!(plan_write("interior_r", "1.5", Some(0), Some(vec![0; 4]), yes).unwrap_err().contains("outside"));
        assert!(plan_write("interior_r", "NaN", Some(0), Some(vec![0; 4]), yes).is_err());
        assert!(plan_write("interior_r", "x", Some(0), Some(vec![0; 4]), yes).unwrap_err().contains("bad value"));
        assert!(plan_write("interior_r", "0.5", None, Some(vec![0; 4]), yes).unwrap_err().contains("not found"));
        assert!(plan_write("interior_r", "0.5", Some(0), Some(vec![0; 1]), yes).unwrap_err().contains("current value"));
    }

    #[test]
    fn field_table_is_consistent() {
        for f in FIELDS {
            assert!(f.range.0 <= f.range.1, "{}", f.name);
            assert_eq!(FIELDS.iter().filter(|g| g.name == f.name).count(), 1, "{}", f.name);
            if matches!(f.ty, Ty::Bits(_)) {
                assert!(!f.writable, "{} bits are never writable", f.name);
            }
        }
        for n in VALIDATED {
            let f = field(n).expect("validated names must be fields");
            assert!(f.writable, "{n} is validated but read-only");
        }
        assert_eq!(PAINT_SLOTS.len(), 3);
        assert_eq!(COLOUR_SLOTS.len(), PAINT_SLOTS.len());
        assert_eq!(PART_LAYER_SLOTS.len(), 6, "0x141620590 has six layer-record slots");
    }

    #[test]
    fn devcmd_set_refuses_before_reading_the_game() {
        // plan_write with a dummy base and zero bytes is what devcmd checks before finding the car
        let f = field("interior_g").unwrap();
        let e = plan_write("interior_g", "0.5", Some(0), Some(vec![0; f.ty.size()]), is_validated).unwrap_err();
        assert!(e.contains("not a validated field"));
    }
}
