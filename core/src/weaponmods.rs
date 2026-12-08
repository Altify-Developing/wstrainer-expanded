// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Weapons: tint and flashlight on the weapon in your hand, and its parts (scopes, suppressors,
//! grips). No list of VI part hashes is known, so the parts rows work on the parts the weapon
//! already has: Left / Right picks one, Enter takes it off or puts it back. Experimental.
//!
//! The part natives are medium confidence and two of them take a script array whose VI layout is
//! not verified. They are called with a GTA V style array (count cell, then one 8-byte cell per
//! hash) inside a much larger zeroed buffer, the result is checked, and anything odd switches the
//! parts rows off for the session (`PARTS_OK`). Set `PARTS_ENABLED` to false to remove them.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const GET_CURRENT_PED_WEAPON_ENTITY_INDEX: u64 = 0x650F_4A03_C4C6_F56C;
const SET_OBJECT_TINT_INDEX: u64 = 0xACDB_2FCC_68E2_5FFA;
const SET_FLASHLIGHT_ON_WEAPON_OBJECT: u64 = 0xF293_FF17_8DF6_CD4B;
const IS_FLASHLIGHT_ON_WEAPON_OBJECT: u64 = 0x0EDA_F24C_4F42_011D;

// natives-gta6-merged.json: (object = 2 cells, hash or array = 1 cell) -> bool
const GET_WEAPON_OBJECT_PARTS: u64 = 0xA090_BB4E_508A_DB54; // _0xA090.. "_GET_MODIFIER_KEYS_OF_OBJECT", unnamed, est. low
const IS_WEAPON_MOD_ON_WEAPON_OBJECT: u64 = 0x0BBE_7D0D_8098_1DB3; // _IS_WEAPON_MOD_ON_WEAPON_OBJECT, exe-behaviour-medium
const REMOVE_WEAPON_OBJECT_COMPONENT: u64 = 0x097C_22FB_D51D_88D4; // exe-behaviour-medium, one hash
const ADD_WEAPON_OBJECT_COMPONENTS: u64 = 0x7EB4_D825_2084_C7E1; // exe-ghidra-medium, hash array

/// Compile-time switch for the parts rows.
const PARTS_ENABLED: bool = true;
/// Run-time switch: cleared when a part native gives an answer that does not fit.
static PARTS_OK: AtomicBool = AtomicBool::new(true);

pub const BASE: usize = 4220;
pub const TINT: usize = BASE;
pub const LIGHT: usize = BASE + 1;
pub const PART: usize = BASE + 2;
pub const PART_TOGGLE: usize = BASE + 3;
pub const END: usize = BASE + 4;
pub const IDS: [usize; 4] = [TINT, LIGHT, PART, PART_TOGGLE];

/// Parts a weapon can list (more is taken as a wrong array layout).
const MAX_PARTS: usize = 32;
/// Cells in the array buffer: header + MAX_PARTS, with slack in case VI writes a longer header.
const BUF: usize = 512;

#[derive(Default)]
struct Parts {
    /// weapon object (first handle cell) this state belongs to
    weapon: u64,
    /// parts on the weapon, then the ones taken off here (sorted, no repeats)
    list: Vec<u32>,
    /// parts taken off through this menu, so they can be put back
    removed: Vec<u32>,
    /// 1-based pick in `list`, 0 = none
    sel: usize,
}

static P: Mutex<Parts> = Mutex::new(Parts { weapon: 0, list: Vec::new(), removed: Vec::new(), sel: 0 });

/// Read a GTA V style script array back: cell 0 is the count, then one hash per cell. None when it
/// does not look like that (count too large, a hash cell with high bits set, or a zero hash).
fn parse_parts(buf: &[u64]) -> Option<Vec<u32>> {
    let n = usize::try_from(*buf.first()?).ok().filter(|&n| n <= MAX_PARTS && n < buf.len())?;
    let mut v = Vec::with_capacity(n);
    for &c in &buf[1..=n] {
        if c == 0 || c >> 32 != 0 {
            return None;
        }
        v.push(c as u32);
    }
    Some(v)
}

/// Parts on the weapon plus those taken off here, sorted with no repeats.
fn merge(on: &[u32], removed: &[u32]) -> Vec<u32> {
    let mut l: Vec<u32> = on.iter().chain(removed).copied().collect();
    l.sort_unstable();
    l.dedup();
    l
}

/// Next 1-based pick among n (0 = none); wraps both ways.
fn cycle(cur: usize, n: usize, fwd: bool) -> usize {
    if n == 0 {
        return 0;
    }
    let cur = cur.min(n);
    if fwd { cur % n + 1 } else if cur <= 1 { n } else { cur - 1 }
}

fn parts_live() -> bool {
    PARTS_ENABLED && PARTS_OK.load(Ordering::Relaxed)
}

fn parts_off(why: &str) {
    PARTS_OK.store(false, Ordering::Relaxed);
    crate::log!("weaponmods: parts rows switched off for this session: {why}");
}

/// Script thread: the parts on weapon object w.
fn read_parts(w: [u64; 2]) -> Result<Vec<u32>, String> {
    let mut buf = vec![0u64; BUF];
    buf[0] = MAX_PARTS as u64;
    let r = native(GET_WEAPON_OBJECT_PARTS, &[w[0], w[1], buf.as_mut_ptr() as u64]).ok_or("native missing")?;
    if buf[MAX_PARTS + 1..].iter().any(|&c| c != 0) {
        return Err(format!("wrote past {MAX_PARTS} parts (ret {:#x}, head {:x?})", r[0], &buf[..6]));
    }
    parse_parts(&buf).ok_or_else(|| format!("unexpected array (ret {:#x}, head {:x?})", r[0], &buf[..6]))
}


const TINTS: usize = 8;
static K: AtomicUsize = AtomicUsize::new(0);

fn part_label() -> String {
    if !parts_live() {
        return format!("{}: {}", tr("Weapon part"), tr("off (see log)"));
    }
    let p = P.lock().unwrap();
    match p.sel {
        0 => format!("{}: {}", tr("Weapon part"), tr("Left / Right to pick")),
        k => {
            let h = p.list.get(k - 1).copied().unwrap_or(0);
            let off = p.removed.contains(&h);
            format!("{}: {k} / {} {h:#010x} ({})", tr("Weapon part"), p.list.len(), crate::worldx::on_off(!off))
        }
    }
}

pub fn label(i: usize) -> String {
    match i {
        TINT => format!("{}: {}", tr("Weapon tint"), K.load(Ordering::Relaxed)),
        PART => part_label(),
        PART_TOGGLE => tr("Take the picked part off / put it back").into(),
        _ => tr("Weapon flashlight on / off").into(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        TINT => tr("Left / Right: tint 0 to 7 on the weapon in your hand (0 is the standard look; experimental)"),
        PART => tr("Left / Right: picks one of the parts (scope, suppressor, grip...) on the weapon in your hand; shown as a hash (experimental)"),
        PART_TOGGLE => tr("Takes the picked part off the weapon in your hand, or puts a part taken off here back (experimental)"),
        _ => tr("Turns the light on the weapon in your hand on or off, if it can take one"),
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        TINT => Some((Some(K.load(Ordering::Relaxed)), TINTS)),
        PART => Some((None, 1)),
        _ => None,
    }
}

/// The weapon object in the player's hand, on the script thread.
fn weapon() -> Option<[u64; 2]> {
    let p = native(PLAYER_PED_ID, &[])?;
    native(GET_CURRENT_PED_WEAPON_ENTITY_INDEX, &[p[0], p[1], 0]).map(|r| [r[0], r[1]]).filter(|w| w[0] != 0)
}

/// Left / Right on Weapon part: refresh the weapon's list and move the pick.
fn pick_part(fwd: bool) -> String {
    if !parts_live() {
        return part_label();
    }
    let r = crate::scriptthread::call(|| weapon().map(|w| (w, read_parts(w)))).flatten();
    let Some((w, on)) = r else { return tr("take a weapon out first").into() };
    let on = match on {
        Ok(v) => v,
        Err(e) => {
            parts_off(&e);
            return part_label();
        }
    };
    {
        let mut p = P.lock().unwrap();
        if p.weapon != w[0] {
            *p = Parts { weapon: w[0], ..Parts::default() };
        }
        p.removed.retain(|h| !on.contains(h));
        p.list = merge(&on, &p.removed);
        p.sel = cycle(p.sel, p.list.len(), fwd);
        crate::log!("weaponmods: weapon {:#x} parts on {on:x?}, taken off here {:x?}, pick {}", w[0], p.removed, p.sel);
        if p.list.is_empty() {
            return format!("{}: {}", tr("Weapon part"), tr("this weapon has none"));
        }
    }
    part_label()
}

/// Enter on the toggle row: take the picked part off, or put it back.
fn toggle_part() -> String {
    if !parts_live() {
        return part_label();
    }
    let (want, h) = {
        let p = P.lock().unwrap();
        let Some(&h) = p.sel.checked_sub(1).and_then(|k| p.list.get(k)) else { return format!("{}: {}", tr("Weapon part"), tr("Left / Right to pick")) };
        (p.weapon, h)
    };
    let r = crate::scriptthread::call(move || {
        let w = weapon().filter(|w| w[0] == want)?;
        let had = native(IS_WEAPON_MOD_ON_WEAPON_OBJECT, &[w[0], w[1], u64::from(h)]).is_some_and(|r| r[0] & 0xff != 0);
        let ok = if had {
            native(REMOVE_WEAPON_OBJECT_COMPONENT, &[w[0], w[1], u64::from(h)]).is_some_and(|r| r[0] & 0xff != 0)
        } else {
            let mut buf = vec![0u64; BUF];
            buf[0] = 1;
            buf[1] = u64::from(h);
            native(ADD_WEAPON_OBJECT_COMPONENTS, &[w[0], w[1], buf.as_mut_ptr() as u64]).is_some_and(|r| r[0] & 0xff != 0)
        };
        let now = native(IS_WEAPON_MOD_ON_WEAPON_OBJECT, &[w[0], w[1], u64::from(h)]).is_some_and(|r| r[0] & 0xff != 0);
        Some((had, ok, now))
    })
    .flatten();
    let Some((had, ok, now)) = r else { return tr("take a weapon out first").into() };
    crate::log!("weaponmods: part {h:#x} on weapon {want:#x}: was on {had}, call ok {ok}, now on {now}");
    {
        let mut p = P.lock().unwrap();
        if now {
            p.removed.retain(|&x| x != h);
        } else if !p.removed.contains(&h) {
            p.removed.push(h);
        }
    }
    if now == had {
        return format!("{}: {}", part_label(), tr("no change"));
    }
    part_label()
}

/// Reset everything (worker): put the parts taken off here back on the weapon they came from
/// (only if it is still in the player's hand) and forget the parts state.
pub fn reset() -> usize {
    let (want, removed) = {
        let mut p = P.lock().unwrap();
        let r = (p.weapon, std::mem::take(&mut p.removed));
        *p = Parts::default();
        r
    };
    if removed.is_empty() || !parts_live() {
        return 0;
    }
    let n = removed.len();
    let back = crate::scriptthread::call(move || {
        let w = weapon().filter(|w| w[0] == want)?;
        let mut buf = vec![0u64; BUF];
        buf[0] = removed.len() as u64;
        for (c, &h) in buf[1..].iter_mut().zip(&removed) {
            *c = u64::from(h);
        }
        native(ADD_WEAPON_OBJECT_COMPONENTS, &[w[0], w[1], buf.as_mut_ptr() as u64]).map(|r| r[0] & 0xff != 0)
    })
    .flatten();
    crate::log!("weaponmods: reset: {n} parts taken off here, put back: {back:?}");
    n
}

pub fn activate(_g: &Game, i: usize, fwd: bool) -> String {
    if i == PART {
        return pick_part(fwd);
    }
    if i == PART_TOGGLE {
        return if fwd { toggle_part() } else { String::new() };
    }
    if i == TINT {
        let k = (K.load(Ordering::Relaxed) + if fwd { 1 } else { TINTS - 1 }) % TINTS;
        K.store(k, Ordering::Relaxed);
        let ok = crate::scriptthread::call(move || weapon().map(|w| native(SET_OBJECT_TINT_INDEX, &[w[0], w[1], k as u64]))).flatten();
        return if ok.is_some() { label(i) } else { tr("take a weapon out first").into() };
    }
    if !fwd {
        return String::new();
    }
    let r = crate::scriptthread::call(|| {
        let w = weapon()?;
        let on = native(IS_FLASHLIGHT_ON_WEAPON_OBJECT, &w).is_some_and(|r| r[0] & 0xff != 0);
        native(SET_FLASHLIGHT_ON_WEAPON_OBJECT, &[w[0], w[1], u64::from(!on)]);
        Some(!on)
    })
    .flatten();
    match r {
        Some(on) => format!("{}: {}", tr("Weapon flashlight"), crate::worldx::on_off(on)),
        None => tr("take a weapon out first").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_array_parsing() {
        let mut b = vec![0u64; 8];
        assert_eq!(parse_parts(&b), Some(vec![]));
        b[0] = 2;
        b[1] = 0xDEAD_BEEF;
        b[2] = 0x1234;
        assert_eq!(parse_parts(&b), Some(vec![0xDEAD_BEEF, 0x1234]));
        b[2] = 0; // zero hash
        assert_eq!(parse_parts(&b), None);
        b[2] = 1 << 40; // not a hash
        assert_eq!(parse_parts(&b), None);
        b[0] = MAX_PARTS as u64 + 1;
        assert_eq!(parse_parts(&b), None);
        b[0] = 9; // past the buffer
        assert_eq!(parse_parts(&b), None);
        assert_eq!(parse_parts(&[]), None);
    }

    #[test]
    fn merge_and_cycle() {
        assert_eq!(merge(&[5, 1], &[3, 5]), vec![1, 3, 5]);
        assert_eq!(cycle(0, 0, true), 0);
        assert_eq!(cycle(0, 3, true), 1);
        assert_eq!(cycle(3, 3, true), 1);
        assert_eq!(cycle(0, 3, false), 3);
        assert_eq!(cycle(1, 3, false), 3);
        assert_eq!(cycle(2, 3, false), 1);
        assert_eq!(cycle(9, 2, true), 1); // list shrank
        assert_eq!(cycle(0, 1, false), 1);
    }

    #[test]
    fn ids_fit_the_range() {
        assert_eq!(IDS, [BASE, BASE + 1, BASE + 2, BASE + 3]);
        assert_eq!(END, BASE + IDS.len());
    }
}
