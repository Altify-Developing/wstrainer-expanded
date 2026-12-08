// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Weapons: tint, flashlight and attachments on the weapon in your hand. Experimental.
//!
//! Attachments (scopes, suppressors, grips, extended mags, flashlights) are weapon mod items. The
//! game's own weapon object code (the shared script library 0x08D17348, func_08C21D / func_08C46B)
//! puts them on and takes them off a weapon object with:
//!   WEAPON::_ADD_WEAPON_OBJECT_COMPONENTS    0x7EB4D8252084C7E1 (object, int[] mod item hashes)
//!   WEAPON::_REMOVE_WEAPON_OBJECT_COMPONENT  0x097C22FBD51D88D4 (object, mod item hash)
//!   WEAPON::_IS_WEAPON_MOD_ON_WEAPON_OBJECT  0x0BBE7D0D80981DB3 (object, mod item hash)
//! (GTA V's GIVE_WEAPON_COMPONENT_TO_WEAPON_OBJECT / HAS_WEAPON_GOT_WEAPON_COMPONENT). The mods
//! a weapon item can take come from WEAPON::_GET_MOD_ITEMS_FOR_WEAPON_ITEM 0xEA6BBD45D8A1E164
//! (weapon item hash, out int[]), which the shop and inventory UI use for their lists.
//!
//! Script arrays handed to these natives (handlers 0x4ABDAB0 / 0x4AAF690): +0x08 count (u32),
//! +0x0C capacity (u32), +0x10 element stride (u32), elements from +0x28.
//!
//! This changes the weapon object in your hand only: the inventory item is not changed, so the
//! game may put the stock look back when the weapon is put away or swapped.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const GET_CURRENT_PED_WEAPON: u64 = 0x465F_E2AB_C578_1BB4;
const GET_CURRENT_PED_WEAPON_ENTITY_INDEX: u64 = 0x650F_4A03_C4C6_F56C;
const GET_OBJECT_ITEM_HASH: u64 = 0x5EBD_4F93_250C_D485;
const SET_OBJECT_TINT_INDEX: u64 = 0xACDB_2FCC_68E2_5FFA;
const SET_FLASHLIGHT_ON_WEAPON_OBJECT: u64 = 0xF293_FF17_8DF6_CD4B;
const IS_FLASHLIGHT_ON_WEAPON_OBJECT: u64 = 0x0EDA_F24C_4F42_011D;
const GET_MOD_ITEMS_FOR_WEAPON_ITEM: u64 = 0xEA6B_BD45_D8A1_E164;
const ADD_WEAPON_OBJECT_COMPONENTS: u64 = 0x7EB4_D825_2084_C7E1;
const REMOVE_WEAPON_OBJECT_COMPONENT: u64 = 0x097C_22FB_D51D_88D4;
const IS_WEAPON_MOD_ON_WEAPON_OBJECT: u64 = 0x0BBE_7D0D_8098_1DB3;

pub const BASE: usize = 4220;
pub const TINT: usize = BASE;
pub const LIGHT: usize = BASE + 1;
/// Weapons > Attachments: one row per mod the weapon in hand can take.
pub const SLOT0: usize = BASE + 2;
pub const SLOTS: usize = 18;
pub const END: usize = SLOT0 + SLOTS;
pub const IDS: [usize; 2] = [TINT, LIGHT];
pub const ATTACH_IDS: [usize; SLOTS] = {
    let mut a = [0; SLOTS];
    let mut i = 0;
    while i < SLOTS {
        a[i] = SLOT0 + i;
        i += 1;
    }
    a
};

const TINTS: usize = 8;
static K: AtomicUsize = AtomicUsize::new(0);

/// The mods the weapon in hand can take, and whether each is on it: refreshed by `rescan`.
static LIST: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

pub fn label(i: usize) -> String {
    match i {
        TINT => format!("{}: {}", tr("Weapon tint"), K.load(Ordering::Relaxed)),
        LIGHT => tr("Weapon flashlight on / off").into(),
        _ => match LIST.lock().unwrap().get(i - SLOT0) {
            Some(&(h, on)) => format!("{} {:08X}: {}", tr("Attachment"), h, crate::worldx::on_off(on)),
            None => String::new(),
        },
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        TINT => tr("Left / Right: tint 0 to 7 on the weapon in your hand (0 is the standard look; experimental)"),
        LIGHT => tr("Turns the light on the weapon in your hand on or off, if it can take one"),
        _ => tr("Puts this attachment on the weapon in your hand, or takes it off (experimental; the game may reset it when you put the weapon away)"),
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    (i == TINT).then(|| (Some(K.load(Ordering::Relaxed)), TINTS))
}

/// Whether attachment row `i` has a mod behind it (the menu hides the rest).
pub fn shown(i: usize) -> bool {
    i < SLOT0 || LIST.lock().unwrap().len() > i - SLOT0
}

/// The weapon object in the player's hand, on the script thread.
fn weapon() -> Option<[u64; 2]> {
    let p = native(PLAYER_PED_ID, &[])?;
    native(GET_CURRENT_PED_WEAPON_ENTITY_INDEX, &[p[0], p[1], 0]).map(|r| [r[0], r[1]]).filter(|w| w[0] != 0)
}

/// A script array of u32 (`ARRAY_HEADER` bytes of header, then the elements) with room for `cap`.
const ARRAY_HEADER: usize = 0x28;
fn script_array(items: &[u32], cap: usize) -> Vec<u64> {
    let cap = cap.max(items.len());
    let mut b = vec![0u64; (ARRAY_HEADER + 4 * cap).div_ceil(8)];
    let w: &mut [u32] = unsafe { std::slice::from_raw_parts_mut(b.as_mut_ptr().cast::<u32>(), b.len() * 2) };
    w[2] = items.len() as u32;
    w[3] = cap as u32;
    w[4] = 4;
    w[ARRAY_HEADER / 4..ARRAY_HEADER / 4 + items.len()].copy_from_slice(items);
    b
}

fn array_items(b: &[u64]) -> Vec<u32> {
    let w: &[u32] = unsafe { std::slice::from_raw_parts(b.as_ptr().cast::<u32>(), b.len() * 2) };
    let (n, cap) = (w[2] as usize, w[3] as usize);
    w[ARRAY_HEADER / 4..ARRAY_HEADER / 4 + n.min(cap)].to_vec()
}

/// The mod items a weapon item can take, on the script thread.
fn mods_for(item: u32) -> Vec<u32> {
    if item == 0 {
        return Vec::new();
    }
    let mut buf = script_array(&[], 256);
    let mut slot: u64 = buf.as_mut_ptr() as u64;
    let ok = native(GET_MOD_ITEMS_FOR_WEAPON_ITEM, &[u64::from(item), &mut slot as *mut u64 as u64]).is_some_and(|r| r[0] & 0xff != 0);
    // the game only allocates a new array when ours is too small (never at 256)
    if !ok || slot != buf.as_ptr() as u64 {
        return Vec::new();
    }
    array_items(&buf).into_iter().filter(|&h| h != 0).collect()
}

fn is_on(w: [u64; 2], h: u32) -> bool {
    native(IS_WEAPON_MOD_ON_WEAPON_OBJECT, &[w[0], w[1], u64::from(h)]).is_some_and(|r| r[0] & 0xff != 0)
}

/// The weapon object in hand, its item hash and the mods it can take, on the script thread.
fn scan() -> Option<([u64; 2], u32, Vec<(u32, bool)>)> {
    let w = weapon()?;
    let p = native(PLAYER_PED_ID, &[])?;
    let obj_item = native(GET_OBJECT_ITEM_HASH, &[w[0], w[1]]).map_or(0, |r| r[0] as u32);
    let mut wh: u64 = 0;
    native(GET_CURRENT_PED_WEAPON, &[p[0], p[1], &mut wh as *mut u64 as u64, 0, 0]);
    let wh = wh as u32;
    let (item, mods) = [obj_item, wh].into_iter().map(|h| (h, mods_for(h))).find(|(_, m)| !m.is_empty()).unwrap_or((obj_item, Vec::new()));
    Some((w, item, mods.into_iter().map(|h| (h, is_on(w, h))).collect()))
}

/// Re-reads the attachment list of the weapon in hand; true when it changed.
pub fn rescan() -> bool {
    let new = crate::scriptthread::call(|| scan().map(|s| s.2)).flatten().unwrap_or_default();
    let mut l = LIST.lock().unwrap();
    let changed = *l != new;
    *l = new;
    changed
}

/// Puts mod `h` on the weapon in hand (`on`), or takes it off; the state after, on the script thread.
fn set(h: u32, on: bool) -> Option<bool> {
    let w = weapon()?;
    if on {
        let a = script_array(&[h], 1);
        native(ADD_WEAPON_OBJECT_COMPONENTS, &[w[0], w[1], a.as_ptr() as u64]);
    } else {
        native(REMOVE_WEAPON_OBJECT_COMPONENT, &[w[0], w[1], u64::from(h)]);
    }
    Some(is_on(w, h))
}

fn toggle_slot(k: usize) -> String {
    let Some((h, _)) = LIST.lock().unwrap().get(k).copied() else { return String::new() };
    let r = crate::scriptthread::call(move || {
        let w = weapon()?;
        let was = is_on(w, h);
        set(h, !was).map(|now| (was, now))
    })
    .flatten();
    rescan();
    match r {
        Some((was, now)) if was != now => format!("{} {h:08X}: {}", tr("Attachment"), crate::worldx::on_off(now)),
        Some(_) => format!("{} {h:08X}: {}", tr("Attachment"), tr("the weapon did not take it")),
        None => tr("take a weapon out first").into(),
    }
}

pub fn activate(_g: &Game, i: usize, fwd: bool) -> String {
    if i == TINT {
        let k = (K.load(Ordering::Relaxed) + if fwd { 1 } else { TINTS - 1 }) % TINTS;
        K.store(k, Ordering::Relaxed);
        let ok = crate::scriptthread::call(move || weapon().map(|w| native(SET_OBJECT_TINT_INDEX, &[w[0], w[1], k as u64]))).flatten();
        return if ok.is_some() { label(i) } else { tr("take a weapon out first").into() };
    }
    if !fwd {
        return String::new();
    }
    if (SLOT0..END).contains(&i) {
        return toggle_slot(i - SLOT0);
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

/// A mod item from a devcmd word: a list number (1, 2...), a hex hash (0x1234ABCD or 1234ABCD) or
/// an item name (hashed).
fn parse_mod(s: &str, list: &[(u32, bool)]) -> u32 {
    if let Ok(n) = s.parse::<usize>()
        && (1..=list.len()).contains(&n)
    {
        return list[n - 1].0;
    }
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    if hex.len() == 8
        && let Ok(h) = u32::from_str_radix(hex, 16)
    {
        return h;
    }
    crate::actions::joaat(s)
}

pub const USAGE: &str = "weapon attach list | weapon attach <n|hash|name> | weapon detach <n|hash|name>";

/// `weapon attach list`, `weapon attach <n|hash|name>`, `weapon detach <n|hash|name>`.
pub fn devcmd(w: &[&str]) -> String {
    let attach = match w.first() {
        Some(&"attach") => true,
        Some(&"detach") => false,
        _ => return USAGE.into(),
    };
    let r = crate::scriptthread::call(scan).flatten();
    let Some((_, item, list)) = r else { return "take a weapon out first".into() };
    *LIST.lock().unwrap() = list.clone();
    let listing = || list.iter().enumerate().map(|(k, (h, on))| format!("{}={h:08X}{}", k + 1, if *on { "*" } else { "" })).collect::<Vec<_>>().join(" ");
    match w.get(1) {
        None | Some(&"list") => format!("weapon item {item:08X}: {} mods (* = on): {}", list.len(), listing()),
        Some(s) => {
            let h = parse_mod(s, &list);
            let known = list.iter().any(|x| x.0 == h);
            let after = crate::scriptthread::call(move || set(h, attach)).flatten();
            rescan();
            match after {
                Some(on) => format!("{} {h:08X} on weapon item {item:08X}: now {}{}", if attach { "attach" } else { "detach" }, if on { "on" } else { "off" }, if known { "" } else { " (not in this weapon's mod list)" }),
                None => "take a weapon out first".into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_array_layout() {
        let a = script_array(&[0x1122_3344, 0xAABB_CCDD], 4);
        let w: &[u32] = unsafe { std::slice::from_raw_parts(a.as_ptr().cast::<u32>(), a.len() * 2) };
        assert_eq!((w[2], w[3], w[4]), (2, 4, 4));
        assert_eq!((w[10], w[11]), (0x1122_3344, 0xAABB_CCDD));
        assert_eq!(array_items(&a), vec![0x1122_3344, 0xAABB_CCDD]);
    }

    #[test]
    fn parse_mod_words() {
        let l = [(0xDEAD_BEEF, false), (0x0102_0304, true)];
        assert_eq!(parse_mod("2", &l), 0x0102_0304);
        assert_eq!(parse_mod("0x12345678", &l), 0x1234_5678);
        assert_eq!(parse_mod("ABCDEF01", &l), 0xABCD_EF01);
        assert_eq!(parse_mod("9", &l), crate::actions::joaat("9"));
        assert_eq!(parse_mod("some_mod", &l), crate::actions::joaat("some_mod"));
    }

    #[test]
    fn rows_fit_before_playerx() {
        assert!(END <= crate::playerx::BASE);
        assert_eq!(ATTACH_IDS[SLOTS - 1], END - 1);
    }
}
