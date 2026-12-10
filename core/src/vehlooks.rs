// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Vehicle looks: neon, plates, wheels and window tint for the car you are in or next to. the game
//! has no neon, plate or tint commands; these are the model's own catalog items in the slots
//! named neon, plate(s), wheels / rims / tyres and windows, installed like the other tuning items.
//! Tyres is the tyre slots alone. Plate text has no known command. Experimental.

use crate::lang::tr;
use crate::locate::Game;
use std::sync::atomic::{AtomicUsize, Ordering};

/// joaat of the catalog slot names (names-text.tsv).
const NEON: &[u32] = &[0x91CA_96EE];
const PLATES: &[u32] = &[0x1187_E851, 0xA195_3647];
const WHEELS: &[u32] = &[0x975A_C445, 0x5473_80DF, 0x5FBD_8E4D, 0x85BE_39BE];
const WINDOWS: &[u32] = &[0xBF7D_CC43];
/// Tyres only: the slots named tyres, tyre and tire (Wheels above also includes tyres). the game
/// has no wheel-type, custom-tyre or tyre-smoke command, so tyre types are catalog items too.
const TYRES: &[u32] = &[0x85BE_39BE, 0x6D3A_1CE5, 0xE8A4_BB1E];
const KINDS: [&[u32]; 5] = [NEON, PLATES, WHEELS, WINDOWS, TYRES];

pub const BASE: usize = 4200;
pub const END: usize = BASE + KINDS.len();
pub const IDS: [usize; 5] = [BASE, BASE + 1, BASE + 2, BASE + 3, BASE + 4];

static AT: [AtomicUsize; 5] = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)];

fn name(k: usize) -> &'static str {
    match k {
        0 => tr("Neon"),
        1 => tr("Plate style"),
        2 => tr("Wheels"),
        3 => tr("Window tint"),
        _ => tr("Tyres"),
    }
}

pub fn label(i: usize) -> String {
    let k = i - BASE;
    match AT[k].load(Ordering::Relaxed) {
        0 => format!("{}: {}", name(k), tr("game")),
        n => format!("{}: {n}", name(k)),
    }
}

pub fn help(_i: usize) -> &'static str {
    tr("Left / Right: the next item this model has in that slot, on the car you are in or next to (experimental; some models have none)")
}

pub fn slider(_i: usize) -> Option<(Option<usize>, usize)> {
    Some((None, 1))
}

fn car(g: &Game) -> Option<u64> {
    crate::vehx::mine_or_nearest(g, 3.0)
}

pub fn step(g: &Game, i: usize, fwd: bool) -> String {
    let k = i - BASE;
    let Some(v) = car(g) else { return tr("get in or next to a car first").into() };
    let Some(mh) = crate::spawn::vehicle_model_hash(v) else { return tr("get in or next to a car first").into() };
    let mut items: Vec<u32> = crate::spawn::appearance(g).get(&mh).map_or_else(Vec::new, |l| l.iter().filter(|(_, s)| KINDS[k].contains(s)).map(|x| x.0).collect());
    items.sort_unstable();
    items.dedup();
    if items.is_empty() {
        return format!("{}: {}", name(k), tr("this model has none"));
    }
    let n = items.len();
    let cur = AT[k].load(Ordering::Relaxed).min(n);
    // 1-based position, 0 = game's own. Backwards from 0 or 1 wraps to the last item; the old
    // `(cur + n - 2)` underflowed (panic) for cur 0 with a single item.
    let next = if fwd { cur % n + 1 } else if cur <= 1 { n } else { cur - 1 };
    AT[k].store(next, Ordering::Relaxed);
    let ok = crate::spawn::install_item(g, v, items[next - 1]);
    crate::log!("vehlooks: {} {next}/{n} item {:#x} on {v:#x}: {ok}", name(k), items[next - 1]);
    if ok { format!("{} {next} / {n}", name(k)) } else { format!("{} {next} / {n}: {}", name(k), tr("not installed")) }
}

#[cfg(test)]
mod tests {
    use crate::actions::joaat;

    #[test]
    fn tyre_slots_are_the_named_hashes() {
        assert_eq!(super::TYRES, &[joaat("tyres"), joaat("tyre"), joaat("tire")]);
        assert!(super::TYRES.iter().all(|t| !super::NEON.contains(t) && !super::WINDOWS.contains(t)));
        assert_eq!(super::IDS.len(), super::KINDS.len());
    }
}
// ---------------------------------------------------------------------------------------------
// Plate text (`/plate <text>`). Found live on 1.0.2.1 (notes kept outside the repository): the vehicle's
// customization component (the one `spawn::install_item` gets from 0x4e68150, slot 30, stride
// 0x530) holds the plate text as a NUL-padded ASCII string at +0x508, e.g. "AF3  92K". Cars
// without a plate have zeros there. The write only happens when the current bytes already look
// like a plate string, so a wrong build or a moved field is refused instead of corrupted.

const COMP_OF: u64 = 0x04e6_8150;
const PLATE_AT: u64 = 0x508;
/// Bytes checked: the text field (8 chars) plus the 4 that follow it, which must stay NUL. The u32
/// at +0x514 after those is another field (seen nonzero on a live banshee) and is not looked at.
const PLATE_SPAN: usize = 12;
pub const PLATE_MAX: usize = 8;

fn plate_char(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == b' '
}

/// The text in `b` (the 12 bytes at +0x508) when they look like a plate: 1..=8 plate characters,
/// not all spaces, then only NULs.
pub fn plate_of(b: &[u8]) -> Option<String> {
    if b.len() < PLATE_SPAN {
        return None;
    }
    let n = b.iter().position(|&c| c == 0)?;
    if n == 0 || n > PLATE_MAX || !b[..n].iter().all(|&c| plate_char(c)) || b[..n].iter().all(|&c| c == b' ') || b[n..PLATE_SPAN].iter().any(|&c| c != 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&b[..n]).into_owned())
}

/// The bytes to write for `text`: upper-cased, 1..=8 plate characters, NUL-padded to 8.
pub fn plate_bytes(text: &str) -> Result<[u8; PLATE_MAX], String> {
    let t = text.trim().to_ascii_uppercase();
    if t.is_empty() || t.len() > PLATE_MAX || !t.bytes().all(plate_char) {
        return Err(format!("plate text must be 1-{PLATE_MAX} letters, digits or spaces"));
    }
    let mut out = [0u8; PLATE_MAX];
    out[..t.len()].copy_from_slice(t.as_bytes());
    Ok(out)
}

/// `/plate` shows the plate of the car you are in or next to; `/plate <text>` sets it.
pub fn plate_cmd(g: &Game, rest: &str) -> String {
    let new = if rest.trim().is_empty() {
        None
    } else {
        match plate_bytes(rest) {
            Ok(b) => Some(b),
            Err(e) => return e,
        }
    };
    let Some(v) = car(g) else { return tr("get in or next to a car first").into() };
    match plate_on(g, v, new) {
        Ok((old, None)) => format!("plate: {old}"),
        Ok((old, Some(now))) => format!("plate: {old} -> {now}"),
        Err(e) => e,
    }
}

/// The plate text of vehicle `v` (a pointer), if it has one.
pub(crate) fn read_plate(g: &Game, v: u64) -> Option<String> {
    plate_on(g, v, None).ok().map(|(old, _)| old)
}

/// Reads the plate of vehicle `v` and, with `new`, writes it: (the text before, the text after a
/// write), or why not. Checked on the game thread that `v` is still a live vehicle.
pub(crate) fn plate_on(g: &Game, v: u64, new: Option<[u8; PLATE_MAX]>) -> Result<(String, Option<String>), String> {
    let g = *g;
    crate::gamethread::call(move || unsafe {
        // the car was found on the worker: on the game thread it can be gone, or its slot reused
        if !crate::spawn::is_live_vehicle(&g, v) {
            return Err("plate: the car is gone".to_string());
        }
        let comp_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(g.base + COMP_OF);
        let comp = comp_of(crate::mem::read::<u32>(v + 0x9c).unwrap_or(0));
        if !crate::mem::ptr_ok(comp) {
            return Err("plate: this vehicle has no customization data".to_string());
        }
        let at = comp + PLATE_AT;
        let Some(cur) = crate::mem::read_bytes(at, PLATE_SPAN) else { return Err("plate: not readable".to_string()) };
        let Some(old) = plate_of(&cur) else {
            crate::log!("plate: {v:#x} comp {comp:#x}: +0x508 is not plate text ({}), not written", cur.iter().map(|b| format!("{b:02x}")).collect::<String>());
            return Err("plate: this car has no plate text (or the field moved); nothing written".to_string());
        };
        let Some(new) = new else { return Ok((old, None)) };
        (at as *mut [u8; PLATE_MAX]).write_unaligned(new);
        let now = crate::mem::read_bytes(at, PLATE_SPAN).and_then(|b| plate_of(&b)).unwrap_or_default();
        crate::log!("plate: {v:#x} comp {comp:#x}: {old:?} -> {now:?}");
        Ok((old, Some(now)))
    })
    .unwrap_or_else(|| Err("plate: the game thread did not answer".into()))
}

#[cfg(test)]
mod plate_tests {
    use super::*;

    fn field(s: &[u8]) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[..s.len()].copy_from_slice(s);
        b
    }

    #[test]
    fn reads_real_plates() {
        assert_eq!(plate_of(&field(b"AF3  92K")).as_deref(), Some("AF3  92K"));
        assert_eq!(plate_of(&field(b"7H3 KING")).as_deref(), Some("7H3 KING"));
        assert_eq!(plate_of(&field(b"ABC")).as_deref(), Some("ABC"));
        // the 16 bytes read at +0x508 on a live banshee: the u32 after the 4 NULs is another field
        let live = [0x43, 0x53, 0x39, 0x20, 0x20, 0x32, 0x37, 0x56, 0, 0, 0, 0, 0xe4, 0xa4, 0x5a, 0x4c];
        assert_eq!(plate_of(&live).as_deref(), Some("CS9  27V"));
    }

    #[test]
    fn refuses_non_plates() {
        assert_eq!(plate_of(&[0u8; 16]), None);
        let mut hash = [0u8; 16];
        hash[12..].copy_from_slice(&0x87df_6b19u32.to_le_bytes());
        assert_eq!(plate_of(&hash), None);
        assert_eq!(plate_of(&field(b"ab3  92k")), None);
        assert_eq!(plate_of(&field(b"AF3  92K1")), None);
        assert_eq!(plate_of(&field(b"    ")), None);
        let mut tail = field(b"AF3  92K");
        tail[11] = 1;
        assert_eq!(plate_of(&tail), None);
    }

    #[test]
    fn builds_bytes() {
        assert_eq!(&plate_bytes(" worldsm ").unwrap(), b"WORLDSM\0");
        assert_eq!(&plate_bytes("LUCIA 1").unwrap(), b"LUCIA 1\0");
        assert!(plate_bytes("").is_err());
        assert!(plate_bytes("TOOLONG99").is_err());
        assert!(plate_bytes("A-1").is_err());
        assert_eq!(plate_of(&field(&plate_bytes("x").unwrap())).as_deref(), Some("X"));
    }
}
