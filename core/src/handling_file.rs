// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Handling files (HANDLING.md section 19): every number of a car's handling parts saved to a small
//! TOML file per model (`handling-<model>.toml` beside the log, or `handling-<model>-<tag>.toml`),
//! and loaded back onto a car of the same model.
//!
//!   handling fields [page]             every mapped field, grouped by editor page, with its
//!                                      confidence and whether this build may write it (log)
//!   handling file save [tag]           write the file for the car you are in (reads only)
//!   handling file load [tag] [dry]     plan the file against the car you are in; write only the
//!                                      fields in handling_vi::VALIDATED (empty today), skip the rest
//!   handling file list                 saved files
//!
//! Loading uses the same gate and write path as the presets (`handling_lab::commit`): a field is
//! written only when it is validated (and its linked field too), the value is inside the field's
//! plausible range, every address still holds the value seen at planning time, and the first value
//! seen is kept for Reset everything / unload. Tyre definitions, flags, masks and arrays are never
//! written. A file made for another model is refused as a whole. Parts are shared by every car of
//! the model, so a load changes all of them.

use crate::handling_lab::{self as lab, Write};
use crate::handling_vi::{self as vi, Access, Field, Inst, Kind, Mem};
use crate::locate::Game;
use crate::lang::tr;
use std::fmt::Write as _;

pub const USAGE: &str = "handling fields [page] | handling file save [tag] | handling file load [tag] [dry] | handling file list";

/// File format version written in `version = ...`.
pub const VERSION: i64 = 1;
/// A file bigger than this is not read (a real one is about 10 KB).
const MAX_BYTES: u64 = 256 * 1024;
/// At most this many values in one file.
const MAX_VALUES: usize = 4096;

/// One block of the file: a part ("Wheels") or an element ("SuspensionInfo[1]").
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub label: String,
    /// axle wheel mask of an element when saved; checked at load
    pub axles: Option<u32>,
    /// (field offset, lanes): 1 lane for F32, 3 for Vec3
    pub values: Vec<(u64, Vec<f32>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HFile {
    /// handling entry name hash of the model
    pub model: u32,
    pub parent: u32,
    pub blocks: Vec<Block>,
}

/// The FIELDS class of a block label: a part with a known size ("Chassis"), or an element array
/// name with an index below MAX_ELEMS ("TyreInfo[1]"). Global blocks (tyre definitions) are not
/// file blocks.
pub fn class_of(label: &str) -> Option<&'static str> {
    if let Some((name, rest)) = label.split_once('[') {
        let idx: u16 = rest.strip_suffix(']')?.parse().ok()?;
        let e = vi::elem(name)?;
        return (idx < vi::MAX_ELEMS && format!("{name}[{idx}]") == label).then_some(e.name);
    }
    vi::PART_SIZE.iter().find(|p| p.0 == label && vi::elem(p.0).is_none() && !vi::GLOBAL_BLOCKS.iter().any(|g| g.0 == p.0)).map(|p| p.0)
}

/// Fields a file keeps for a class: numbers (F32, Vec3) that are not derived from another field.
fn file_fields(class: &str) -> impl Iterator<Item = &'static Field> + '_ {
    vi::FIELDS.iter().filter(move |f| f.part == class && matches!(f.kind, Kind::F32 | Kind::Vec3) && vi::access_with(f, |_, _| false) != Access::Linked)
}

/// Read the file contents of a car: every kept field of every block in `insts` whose lanes are
/// readable and finite. Reads only.
pub fn capture(m: &impl Mem, model: u32, parent: u32, insts: &[Inst]) -> HFile {
    let mut blocks = Vec::new();
    for i in insts {
        if class_of(&i.label) != Some(i.class) {
            continue;
        }
        let values: Vec<(u64, Vec<f32>)> = file_fields(i.class).filter_map(|f| Some((f.off, vi::lanes(m, i.base, f).filter(|l| l.iter().all(|x| x.is_finite()))?))).collect();
        if !values.is_empty() {
            blocks.push(Block { label: i.label.clone(), axles: vi::elem(i.class).and(i.axles), values });
        }
    }
    HFile { model, parent, blocks }
}

/// Shortest text that reads back to the same f32 and is a valid TOML number.
fn num(v: f32) -> String {
    format!("{v:?}")
}

/// The file as TOML. Each value line carries the field name, page, confidence and whether this
/// build may write it, as a comment.
pub fn to_toml(h: &HFile, validated: impl Fn(&str, u64) -> bool + Copy) -> String {
    let mut t = String::from(concat!(
        "# worldsmith handling file (HANDLING.md section 19).\n",
        "# Loading writes only the fields marked \"validated, writable\"; every other line is kept but skipped.\n",
        "# Handling parts are shared: loading changes every car of this model. Keys are offsets in the part.\n",
    ));
    let _ = writeln!(t, "version = {VERSION}\nmodel = \"{:08x}\"\nparent = \"{:08x}\"", h.model, h.parent);
    for b in &h.blocks {
        let Some(class) = class_of(&b.label) else { continue };
        if b.label.contains('[') {
            let _ = writeln!(t, "\n[\"{}\"]", b.label);
        } else {
            let _ = writeln!(t, "\n[{}]", b.label);
        }
        if let Some(a) = b.axles {
            let _ = writeln!(t, "axles = {a:#x}");
        }
        for (off, v) in &b.values {
            let val = if v.len() == 1 { num(v[0]) } else { format!("[{}]", v.iter().map(|x| num(*x)).collect::<Vec<_>>().join(", ")) };
            let note = vi::FIELDS.iter().find(|f| f.part == class && f.off == *off).map_or_else(String::new, |f| {
                format!(" # {}: {} ({:?}; {})", vi::page(f), f.name, f.conf, vi::access_label(vi::access_with(f, validated)))
            });
            let _ = writeln!(t, "{off:#04x} = {val}{note}");
        }
    }
    t
}

/// Drop a `#` comment that is not inside a quoted string.
fn strip_comment(l: &str) -> &str {
    let mut in_str = false;
    for (i, c) in l.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &l[..i],
            _ => {}
        }
    }
    l
}

fn unquote(s: &str) -> Option<&str> {
    let s = s.strip_prefix('"')?.strip_suffix('"')?;
    (!s.contains('"') && !s.contains('\\')).then_some(s)
}

/// TOML integer: decimal or 0x hex, `_` allowed between digits.
fn int(s: &str) -> Option<i64> {
    let s = s.replace('_', "");
    match s.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

/// A number (TOML float or integer) as f32; inf/nan are refused.
fn float(s: &str) -> Option<f32> {
    let s = s.trim().replace('_', "");
    if s.is_empty() || s.chars().any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        return None;
    }
    s.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// `"c1e908d2"` or an integer, as a u32 hash.
fn hash(s: &str) -> Option<u32> {
    match unquote(s) {
        Some(h) if !h.is_empty() && h.len() <= 8 => u32::from_str_radix(h, 16).ok(),
        Some(_) => None,
        None => int(s).and_then(|v| u32::try_from(v).ok()),
    }
}

/// Read a handling file (the TOML subset `to_toml` writes: top keys, `[Block]` / `["Block[n]"]`
/// tables, `0xOFF = number` or `[x, y, z]`, `axles = int`, `#` comments). Unknown keys, blocks or
/// duplicates are errors, so a typo never turns into a silent skip.
pub fn parse(t: &str) -> Result<HFile, String> {
    let (mut version, mut model, mut parent) = (None, None, 0u32);
    let mut blocks: Vec<Block> = Vec::new();
    let mut n = 0usize;
    for (ln, raw) in t.lines().enumerate() {
        let ln = ln + 1;
        let l = strip_comment(raw).trim();
        if l.is_empty() {
            continue;
        }
        if let Some(h) = l.strip_prefix('[') {
            let h = h.strip_suffix(']').filter(|h| !h.starts_with('[')).ok_or(format!("line {ln}: bad table header"))?.trim();
            let label = unquote(h).unwrap_or(h);
            if class_of(label).is_none() {
                return Err(format!("line {ln}: unknown block {label:?}"));
            }
            if blocks.iter().any(|b| b.label == label) {
                return Err(format!("line {ln}: block {label} twice"));
            }
            blocks.push(Block { label: label.to_string(), axles: None, values: Vec::new() });
            continue;
        }
        let (k, v) = l.split_once('=').ok_or(format!("line {ln}: expected key = value"))?;
        let (k, v) = (k.trim(), v.trim());
        let k = unquote(k).unwrap_or(k);
        let Some(b) = blocks.last_mut() else {
            match k {
                "version" => version = Some(int(v).ok_or(format!("line {ln}: bad version"))?),
                "model" => model = Some(hash(v).ok_or(format!("line {ln}: bad model hash"))?),
                "parent" => parent = hash(v).ok_or(format!("line {ln}: bad parent hash"))?,
                _ => return Err(format!("line {ln}: unknown key {k:?}")),
            }
            continue;
        };
        if k == "axles" {
            let a = int(v).and_then(|a| u32::try_from(a).ok()).ok_or(format!("line {ln}: bad axles"))?;
            if vi::elem(class_of(&b.label).unwrap_or("")).is_none() || b.axles.replace(a).is_some() {
                return Err(format!("line {ln}: axles only once, and only in an element block"));
            }
            continue;
        }
        let off = k.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()).ok_or(format!("line {ln}: key {k:?} is not an offset like 0xb4"))?;
        if b.values.iter().any(|x| x.0 == off) {
            return Err(format!("line {ln}: {} {off:#x} twice", b.label));
        }
        let lanes: Vec<f32> = match v.strip_prefix('[') {
            Some(a) => {
                let a = a.strip_suffix(']').ok_or(format!("line {ln}: unclosed array"))?;
                a.split(',').map(float).collect::<Option<Vec<f32>>>().filter(|x| (1..=3).contains(&x.len())).ok_or(format!("line {ln}: bad array (1 to 3 finite numbers)"))?
            }
            None => vec![float(v).ok_or(format!("line {ln}: {v:?} is not a finite number"))?],
        };
        n += lanes.len();
        if n > MAX_VALUES {
            return Err(format!("line {ln}: more than {MAX_VALUES} values"));
        }
        b.values.push((off, lanes));
    }
    match version {
        Some(VERSION) => {}
        Some(v) => return Err(format!("file version {v}, this build reads {VERSION}")),
        None => return Err("missing version".into()),
    }
    Ok(HFile { model: model.ok_or("missing model")?, parent, blocks })
}

/// What a load would do.
#[derive(Debug, Default)]
pub struct Load {
    pub writes: Vec<Write>,
    /// lines not written and why
    pub skipped: Vec<String>,
    /// values already equal to the file
    pub same: usize,
}

/// Plan `h` against the blocks of the car (`insts`, entry `model`). Only fields for which `validated`
/// holds (and the field linked to them) become writes; everything else is listed in `skipped`.
/// A file of another model is refused.
pub fn plan_load(m: &impl Mem, insts: &[Inst], h: &HFile, model: u32, validated: impl Fn(&str, u64) -> bool + Copy) -> Result<Load, String> {
    if h.model != model {
        return Err(tr("the file is for model {file}, this car is {car}; nothing written").replacen("{file}", &format!("{:08x}", h.model), 1).replacen("{car}", &format!("{model:08x}"), 1));
    }
    let mut out = Load::default();
    for b in &h.blocks {
        let Some(i) = insts.iter().find(|i| i.label == b.label && class_of(&b.label) == Some(i.class)) else {
            out.skipped.push(format!("{}: absent on this car ({} values)", b.label, b.values.len()));
            continue;
        };
        if let (Some(want), Some(have)) = (b.axles, i.axles)
            && want != have
        {
            out.skipped.push(format!("{}: axle mask {have:#x} here, {want:#x} in the file ({} values)", b.label, b.values.len()));
            continue;
        }
        for (off, v) in &b.values {
            let Some(f) = vi::FIELDS.iter().find(|f| f.part == i.class && f.off == *off) else {
                out.skipped.push(format!("{} +{off:#x}: not the start of a mapped field", b.label));
                continue;
            };
            let what = format!("{} +{off:#x} {}", b.label, f.name);
            let access = vi::access_with(f, validated);
            if matches!(access, Access::Global | Access::NotNumber | Access::Linked) {
                out.skipped.push(format!("{what}: {}", vi::access_label(access)));
                continue;
            }
            let want = if f.kind == Kind::Vec3 { 3 } else { 1 };
            if v.len() != want {
                out.skipped.push(format!("{what}: {} values, the field has {want}", v.len()));
                continue;
            }
            let Some(cur) = vi::lanes(m, i.base, f) else {
                out.skipped.push(format!("{what}: unreadable"));
                continue;
            };
            // equal first: a stock value outside our guessed range is not worth a skip line
            if cur.iter().zip(v).all(|(a, b)| a.to_bits() == b.to_bits()) {
                out.same += 1;
                continue;
            }
            if let Some(x) = v.iter().find(|x| !(f.lo..=f.hi).contains(*x)) {
                out.skipped.push(format!("{what}: {x} outside {}..{}", f.lo, f.hi));
                continue;
            }
            let change = |c: &[f32], n: &[f32]| if c.len() == 1 { format!("{} -> {}", c[0], n[0]) } else { format!("{c:?} -> {n:?}") };
            if access != Access::Writable {
                out.skipped.push(format!("{what}: {} ({:?}, not validated)", change(&cur, v), f.conf));
                continue;
            }
            for (k, (c, n)) in cur.iter().zip(v).enumerate() {
                if c.to_bits() != n.to_bits() {
                    let at = i.base + off + 4 * k as u64;
                    out.writes.retain(|w| w.at != at);
                    out.writes.push(Write { label: format!("{} +{:#x}", b.label, off + 4 * k as u64), part: i.class, field: f.off, at, old: c.to_bits(), new: n.to_bits() });
                }
            }
            if let Some(&(_, _, o2)) = vi::LINKED.iter().find(|l| l.0 == i.class && l.1 == *off) {
                let at2 = i.base + o2;
                match m.u32(at2) {
                    Some(c2) => {
                        out.writes.retain(|w| w.at != at2);
                        out.writes.push(Write { label: format!("{} +{o2:#x} (linked)", b.label), part: i.class, field: o2, at: at2, old: c2, new: lab::linked_value(v[0]).to_bits() });
                    }
                    None => {
                        // never write one half of a linked pair
                        out.writes.retain(|w| w.at != i.base + off);
                        out.skipped.push(format!("{what}: linked field unreadable"));
                    }
                }
            }
        }
    }
    Ok(out)
}

// ---- files and devcmd ----

fn file_name(model: u32, tag: Option<&str>) -> String {
    match tag {
        Some(t) => format!("handling-{model:08x}-{t}.toml"),
        None => format!("handling-{model:08x}.toml"),
    }
}

fn check_tag(tag: Option<&str>) -> Result<(), String> {
    match tag {
        Some(t) if !lab::tag_ok(t) || t == "dry" => Err(format!("bad tag {t:?} (letters, digits, _ and -, up to 32; not \"dry\")")),
        _ => Ok(()),
    }
}

/// Save the file of the car you are in (or nearest within 3 m). Returns (path, values) or an error.
pub fn save(g: &Game, tag: Option<&str>) -> Result<(String, usize), String> {
    check_tag(tag)?;
    let l = lab::live(g, false)?;
    let insts = vi::instances(&vi::Live, &l.parts, &mut Vec::new());
    let h = capture(&vi::Live, l.name, l.parent, &insts);
    let n = h.blocks.iter().map(|b| b.values.len()).sum();
    let path = crate::log::beside(&file_name(l.name, tag)).ok_or(tr("no log folder"))?;
    std::fs::write(&path, to_toml(&h, vi::is_validated)).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::log!("handling file: vehicle {:#x} entry {:08x}: {n} values saved to {}", l.vehicle, l.name, path.display());
    Ok((path.display().to_string(), n))
}

/// Outcome of a load: (written, skipped, same).
pub type Counts = (usize, usize, usize);

/// Load the file of the model of the car you are in. Only validated fields are written.
pub fn load(g: &Game, tag: Option<&str>, dry: bool) -> Result<Counts, String> {
    check_tag(tag)?;
    let l = lab::live(g, true)?;
    let path = crate::log::beside(&file_name(l.name, tag)).ok_or(tr("no log folder"))?;
    let meta = std::fs::metadata(&path).map_err(|_| format!("no file {}", path.display()))?;
    if meta.len() > MAX_BYTES {
        return Err(format!("{}: bigger than {MAX_BYTES} bytes", path.display()));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let h = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let insts = vi::instances(&vi::Live, &l.parts, &mut Vec::new());
    let plan = plan_load(&vi::Live, &insts, &h, l.name, vi::is_validated)?;
    for s in &plan.skipped {
        crate::log!("handling file load {:08x}: skipped {s}", l.name);
    }
    for w in &plan.writes {
        crate::log!("handling file load {:08x}: {}write {} = {}", l.name, if dry { "would " } else { "" }, w.label, f32::from_bits(w.new));
    }
    let (n, s, same) = (plan.writes.len(), plan.skipped.len(), plan.same);
    if dry {
        return Ok((0, s, same));
    }
    match lab::commit(plan.writes) {
        Ok(w) => {
            crate::log!("handling file load {:08x}: {w} of {n} values written (every car of this model), {s} skipped, {same} already equal", l.name);
            Ok((w, s, same))
        }
        Err(e) => Err(format!("{}: {e}", tr("refused"))),
    }
}

fn cmd_fields(q: &str) -> String {
    let lines = vi::field_pages(vi::is_validated);
    let q = q.to_ascii_lowercase();
    let picked: Vec<&String> = lines.iter().filter(|l| q.is_empty() || l.to_ascii_lowercase().starts_with(&q)).collect();
    for l in &picked {
        crate::log!("handling fields: {l}");
    }
    let writable = vi::FIELDS.iter().filter(|f| vi::access(f) == Access::Writable).count();
    if picked.is_empty() {
        format!("no page starts with {q:?}; pages: {}", vi::PAGES.join(", "))
    } else {
        format!("{} fields logged ({} pages in all; {writable} of {} writable in this build)", picked.len(), vi::PAGES.len(), vi::FIELDS.len())
    }
}

/// devcmd `handling fields ...` / `handling file ...` (see the file head).
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    match args {
        ["fields", rest @ ..] => cmd_fields(&rest.join(" ")),
        ["file", "save"] => save(g, None).map_or_else(|e| e, |(p, n)| format!("{n} values saved to {p}")),
        ["file", "save", t] => save(g, Some(t)).map_or_else(|e| e, |(p, n)| format!("{n} values saved to {p}")),
        ["file", "load", rest @ ..] if rest.len() <= 2 => {
            let (tag, dry) = match rest {
                [] => (None, false),
                ["dry"] => (None, true),
                [t] => (Some(*t), false),
                [t, "dry"] => (Some(*t), true),
                _ => return USAGE.into(),
            };
            match load(g, tag, dry) {
                Ok((_, s, same)) if dry => format!("dry run: {s} skipped, {same} already equal (planned writes logged)"),
                Ok((w, s, same)) => format!("{w} values written (every car of this model), {s} skipped (see log), {same} already equal"),
                Err(e) => e,
            }
        }
        ["file", "list"] => {
            let Some(dir) = crate::log::beside("x").and_then(|p| p.parent().map(std::path::Path::to_path_buf)) else { return "no log folder".into() };
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("handling-") && n.ends_with(".toml")).collect())
                .unwrap_or_default();
            names.sort();
            if names.is_empty() { "no handling files".into() } else { names.join(" ") }
        }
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
        fn get(&self, at: u64) -> f32 {
            f32::from_bits(self.u32(at).unwrap())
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
    const MODEL: u32 = 0xc1e9_08d2;

    /// Chassis, Wheels (2 tyre items, front / rear), Suspension (2 axles).
    fn car() -> (Fake, Vec<(&'static str, u64)>) {
        let mut m = Fake(BTreeMap::new());
        m.put(CH, &[0u8; 0xd0]);
        m.f(CH + 8, 1565.0);
        m.f(CH + 0x0c, 0.008);
        m.f(CH + 0x28, -0.1);
        m.f(CH + 0x30, 1.0);
        m.f(CH + 0x34, 1.0);
        m.f(CH + 0x38, 1.0);
        let mut w = vec![0u8; 0x210];
        w[0x1f8..0x200].copy_from_slice(&TY.to_le_bytes());
        w[0x200..0x202].copy_from_slice(&2u16.to_le_bytes());
        m.put(WH, &w);
        m.f(WH + 8, 0.7);
        m.f(WH + 0xc, 1.0 / 0.7);
        m.f(WH + 0xb4, 0.45);
        let mut t = vec![0u8; 0x68];
        t[0..4].copy_from_slice(&0x04d7_e4c2u32.to_le_bytes());
        t[4..8].copy_from_slice(&1u32.to_le_bytes());
        t[0x34 + 4..0x34 + 8].copy_from_slice(&4u32.to_le_bytes());
        m.put(TY, &t);
        m.f(TY + 0x24, 2.08);
        m.f(TY + 0x28, 1.79);
        m.f(TY + 0x34 + 0x24, 2.08);
        m.f(TY + 0x34 + 0x28, 1.79);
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
        (m, vec![("Chassis", CH), ("Wheels", WH), ("Suspension", SU)])
    }

    fn insts(m: &Fake, parts: &[(&'static str, u64)]) -> Vec<Inst> {
        vi::instances(m, parts, &mut Vec::new())
    }

    fn none(_: &str, _: u64) -> bool {
        false
    }

    #[test]
    fn every_field_is_on_one_page() {
        let lines = vi::field_pages(none);
        assert_eq!(lines.len(), vi::FIELDS.len());
        for p in vi::PAGES {
            assert!(vi::FIELDS.iter().any(|f| vi::page(f) == *p), "empty page {p}");
        }
        for f in vi::FIELDS {
            assert!(vi::PAGES.contains(&vi::page(f)), "{}", f.name);
        }
        // the page of a few known fields
        let at = |p: &str, o: u64| vi::page(vi::FIELDS.iter().find(|f| f.part == p && f.off == o).unwrap());
        assert_eq!(at("Wheels", 0x08), "Steering");
        assert_eq!(at("Wheels", 0x64), "Drive and gearbox");
        assert_eq!(at("Wheels", 0xb4), "Brakes");
        assert_eq!(at("Wheels", 0xcc), "Brakes");
        assert_eq!(at("Wheels", 0x108), "Traction and tyres");
        assert_eq!(at("TyreDef", 0x00), "Traction and tyres");
        assert_eq!(at("Engine", 0x20), "Engine");
        assert_eq!(at("SuspensionInfo", 0xac), "Suspension");
        assert_eq!(at("VehicleDamage", 0x08), "Fuel and damage");
        // lines come in page order
        let order: Vec<usize> = lines.iter().map(|l| vi::PAGES.iter().position(|p| l.starts_with(&format!("{p}: "))).unwrap()).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        assert!(lines.iter().any(|l| l == "Brakes: fBrakeForce Wheels+0xb4 (High; not validated, read-only)"), "{lines:#?}");
    }

    #[test]
    fn access_follows_the_validation_list() {
        let f = |p: &str, o: u64| vi::FIELDS.iter().find(|f| f.part == p && f.off == o).unwrap();
        // this build: nothing writable
        assert!(vi::FIELDS.iter().all(|x| vi::access(x) != Access::Writable));
        assert_eq!(vi::access(f("Wheels", 0xb4)), Access::NotValidated);
        assert_eq!(vi::access(f("Wheels", 0x208)), Access::NotNumber);
        assert_eq!(vi::access(f("TyreDef", 0x00)), Access::Global);
        assert_eq!(vi::access(f("Wheels", 0x0c)), Access::Linked);
        let all = |_: &str, _: u64| true;
        assert_eq!(vi::access_with(f("Wheels", 0xb4), all), Access::Writable);
        assert_eq!(vi::access_with(f("TyreDef", 0x00), all), Access::Global, "tyre definitions never");
        // steering lock needs its inverse validated too
        let lock_only = |p: &str, o: u64| p == "Wheels" && o == 0x08;
        assert_eq!(vi::access_with(f("Wheels", 0x08), lock_only), Access::NotValidated);
        assert_eq!(vi::access_with(f("Wheels", 0x08), all), Access::Writable);
    }

    #[test]
    fn file_round_trips_through_toml() {
        let (m, parts) = car();
        let h = capture(&m, MODEL, 0xfb86_8f5b, &insts(&m, &parts));
        let labels: Vec<&str> = h.blocks.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, ["Chassis", "Wheels", "SuspensionInfo[0]", "SuspensionInfo[1]", "TyreInfo[0]", "TyreInfo[1]"]);
        // Suspension itself has no numeric field mapped; derived 1/lock and flags are not kept
        let wh = &h.blocks[1];
        assert!(wh.values.iter().all(|v| v.0 != 0x0c && v.0 != 0x208));
        assert!(wh.values.contains(&(0xb4, vec![0.45])));
        assert!(h.blocks[0].values.contains(&(0x20, vec![0.0, 0.0, -0.1])));
        assert_eq!(h.blocks[3].axles, Some(4));
        assert_eq!(h.blocks[0].axles, None);
        let t = to_toml(&h, none);
        assert!(t.contains("version = 1\nmodel = \"c1e908d2\"\nparent = \"fb868f5b\"\n\n[Chassis]\n0x08 = 1565.0 # Body: fMass (High; not validated, read-only)\n"), "{t}");
        assert!(t.contains("\n[\"SuspensionInfo[1]\"]\naxles = 0x4\n"), "{t}");
        assert!(t.contains("0x20 = [0.0, 0.0, -0.1] # Body: CentreOfMassOffset"), "{t}");
        assert_eq!(parse(&t).unwrap(), h);
        // a load of the unchanged file is all "same", nothing planned or skipped
        let p = plan_load(&m, &insts(&m, &parts), &h, MODEL, |_, _| true).unwrap();
        assert!(p.writes.is_empty() && p.skipped.is_empty(), "{:?}", p.skipped);
        assert_eq!(p.same, h.blocks.iter().map(|b| b.values.len()).sum::<usize>());
    }

    #[test]
    fn parse_rejects_bad_files() {
        let ok = "version = 1\nmodel = \"c1e908d2\"\n[Wheels]\n0xb4 = 0.5\n";
        assert_eq!(parse(ok).unwrap().blocks[0].values, vec![(0xb4, vec![0.5])]);
        // integers, hex model, comments with # inside strings
        let h = parse("# x\nversion = 1 # v\nmodel = 0xc1e908d2\nparent = \"0\"\n[\"TyreInfo[1]\"]\naxles = 4\n0x24 = 2 # \"#\"\n").unwrap();
        assert_eq!((h.model, h.blocks[0].axles, h.blocks[0].values[0].1[0]), (MODEL, Some(4), 2.0));
        for (bad, why) in [
            ("model = \"1\"\n", "missing version"),
            ("version = 2\nmodel = \"1\"\n", "version 2"),
            ("version = 1\n", "missing model"),
            ("version = 1\nmodel = \"1\"\nname = \"x\"\n", "unknown key"),
            ("version = 1\nmodel = \"1\"\n[Wheel]\n", "unknown block"),
            ("version = 1\nmodel = \"1\"\n[TyreDef]\n", "unknown block"),
            ("version = 1\nmodel = \"1\"\n[\"TyreInfo[9]\"]\n", "unknown block"),
            ("version = 1\nmodel = \"1\"\n[\"Chassis[0]\"]\n", "unknown block"),
            ("version = 1\nmodel = \"1\"\n[[Wheels]]\n", "bad table header"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\n[Wheels]\n", "twice"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\n0xb4 = 1\n0xb4 = 2\n", "twice"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\nbrake = 1\n", "not an offset"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\n0xb4 = nan\n", "not a finite number"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\n0xb4 = inf\n", "not a finite number"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\n0xb4 = 1e40\n", "not a finite number"),
            ("version = 1\nmodel = \"1\"\n[Wheels]\n0xb4 = \"1\"\n", "not a finite number"),
            ("version = 1\nmodel = \"1\"\n[Chassis]\n0x20 = [1, 2, 3, 4]\n", "bad array"),
            ("version = 1\nmodel = \"1\"\n[Chassis]\n0x20 = [1, 2\n", "unclosed array"),
            ("version = 1\nmodel = \"1\"\n[Chassis]\naxles = 1\n", "only in an element block"),
            ("version = 1\nmodel = \"1\"\n[\"TyreInfo[0]\"]\naxles = 1\naxles = 1\n", "axles only once"),
            ("version = 1\nmodel = \"123456789\"\n", "bad model hash"),
            ("version = 1\nmodel = \"1\"\nwhat\n", "expected key = value"),
        ] {
            let e = parse(bad).unwrap_err();
            assert!(e.contains(why), "{bad:?}: {e}");
        }
        let many = format!("version = 1\nmodel = \"1\"\n[Chassis]\n{}", (0..5000).map(|i| format!("0x{i:x} = 1\n")).collect::<String>());
        assert!(parse(&many).unwrap_err().contains("more than"));
    }

    fn edited() -> HFile {
        parse(concat!(
            "version = 1\nmodel = \"c1e908d2\"\n",
            "[Chassis]\n0x08 = 1700\n0x20 = [0, 0, -0.2]\n0xa0 = 1\n",
            "[Wheels]\n0x08 = 0.8\n0x0c = 9\n0xb4 = 0.6\n0xb8 = 7\n0x14c = 1\n",
            "[\"TyreInfo[1]\"]\naxles = 4\n0x24 = 1.9\n",
            "[\"SuspensionInfo[1]\"]\naxles = 1\n0xac = 0.5\n",
            "[\"TyreInfo[3]\"]\n0x24 = 1\n",
        ))
        .unwrap()
    }

    #[test]
    fn load_writes_nothing_unless_validated() {
        let (m, parts) = car();
        let i = insts(&m, &parts);
        let p = plan_load(&m, &i, &edited(), MODEL, vi::is_validated).unwrap();
        assert!(p.writes.is_empty(), "this build validates nothing");
        let has = |s: &str| p.skipped.iter().any(|x| x.contains(s));
        assert!(has("Wheels +0xb4 fBrakeForce: 0.45 -> 0.6 (High, not validated)"), "{:#?}", p.skipped);
        assert!(has("Chassis +0x20 CentreOfMassOffset: [0.0, 0.0, -0.1] -> [0.0, 0.0, -0.2] (High, not validated)"), "{:#?}", p.skipped);
        assert!(has("Chassis +0xa0 Flags: flags or array, read-only"));
        assert!(has("Wheels +0xc fSteeringLockInv (runtime 1/lock): set with its linked field"));
        assert!(has("Wheels +0xb8 fBrakeBias (front): 7 outside 0..1"));
        assert!(has("Wheels +0x14c: not the start of a mapped field"));
        assert!(has("SuspensionInfo[1]: axle mask 0x4 here, 0x1 in the file (1 values)"));
        assert!(has("TyreInfo[3]: absent on this car (1 values)"));
        // another model: refused as a whole
        assert!(plan_load(&m, &i, &edited(), 0x1234, |_, _| true).unwrap_err().contains("nothing written"));
        // commit's own check refuses anything not in VALIDATED, whatever a plan says
        let all = plan_load(&m, &i, &edited(), MODEL, |_, _| true).unwrap();
        assert!(!all.writes.is_empty());
        assert!(lab::commit(all.writes).unwrap_err().contains("not a validated field"));
    }

    #[test]
    fn load_plans_validated_fields_lanes_and_links() {
        let (mut m, parts) = car();
        let i = insts(&m, &parts);
        let only = |p: &str, o: u64| matches!((p, o), ("Wheels", 0xb4) | ("Chassis", 0x20) | ("TyreInfo", 0x24));
        let p = plan_load(&m, &i, &edited(), MODEL, only).unwrap();
        let w = |at: u64| p.writes.iter().find(|w| w.at == at).map(|w| f32::from_bits(w.new));
        assert_eq!(w(WH + 0xb4), Some(0.6));
        // only the changed lane of a Vec3 is written
        assert_eq!((w(CH + 0x20), w(CH + 0x24), w(CH + 0x28)), (None, None, Some(-0.2)));
        assert_eq!(p.writes.iter().find(|x| x.at == CH + 0x28).unwrap().field, 0x20);
        // the rear tyre item, by label and matching axle mask
        assert_eq!(w(TY + 0x34 + 0x24), Some(1.9));
        assert_eq!(w(TY + 0x24), None);
        // steering lock is not validated with its inverse here: neither half written
        assert_eq!((w(WH + 8), w(WH + 0xc)), (None, None));
        assert!(p.skipped.iter().any(|s| s.starts_with("Wheels +0x8 fSteeringLock (rad): 0.7 -> 0.8")));
        assert_eq!(p.writes.len(), 3);
        // with both halves validated, the inverse comes from the file's lock, not the file's 0x0c
        let lock = |p: &str, o: u64| p == "Wheels" && (o == 0x08 || o == 0x0c);
        let p = plan_load(&m, &i, &edited(), MODEL, lock).unwrap();
        let w = |at: u64| p.writes.iter().find(|w| w.at == at).map(|w| f32::from_bits(w.new));
        assert_eq!(w(WH + 8), Some(0.8));
        assert!((w(WH + 0xc).unwrap() - 1.25).abs() < 1e-6);
        assert_eq!(p.writes.len(), 2);
        // old values are what the car holds now (commit re-checks them on the game thread)
        m.f(WH + 0xb4, 0.5);
        let p = plan_load(&m, &i, &edited(), MODEL, only).unwrap();
        assert_eq!(p.writes.iter().find(|w| w.at == WH + 0xb4).unwrap().old, 0.5f32.to_bits());
        assert_eq!(m.get(WH + 0xb4), 0.5, "planning never writes");
    }

    #[test]
    fn labels_and_tags() {
        assert_eq!(class_of("Chassis"), Some("Chassis"));
        assert_eq!(class_of("TyreInfo[5]"), Some("TyreInfo"));
        assert_eq!(class_of("TyreInfo[6]"), None);
        assert_eq!(class_of("TyreInfo[01]"), None);
        assert_eq!(class_of("TyreInfo"), None);
        assert_eq!(class_of("TyreDef"), None);
        assert_eq!(class_of("Chassis[0]"), None);
        assert_eq!(file_name(MODEL, None), "handling-c1e908d2.toml");
        assert_eq!(file_name(MODEL, Some("drift")), "handling-c1e908d2-drift.toml");
        assert!(check_tag(None).is_ok() && check_tag(Some("road_1")).is_ok());
        assert!(check_tag(Some("dry")).is_err() && check_tag(Some("../x")).is_err() && check_tag(Some("")).is_err());
    }
}
