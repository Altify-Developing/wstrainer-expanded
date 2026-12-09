// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::mem::{ptr_ok, read};

const ITEM_DB: u64 = 0x0abb_75a0;
const PLAYER_JASON: u32 = 0x072B_3FF4;
const PLAYER_LUCIA: u32 = 0xD058_819F;
const JASON_TAG: u64 = 0x42d0_3bde_ba83_522e;
const LUCIA_TAG: u64 = 0x42d0_3bde_207e_c4af;
const BOTH_TAG: u64 = 0x42d0_3bde_d836_7475;

const REASON: u32 = 0xb178_44b4;

fn joaat(s: &str) -> u32 {
    crate::garage::joaat(s)
}

fn list<T: Copy>(p: u64, n: u64, cap: u64) -> Vec<T> {
    if !ptr_ok(p) || n > cap {
        return Vec::new();
    }
    (0..n).filter_map(|i| read::<T>(p + i * std::mem::size_of::<T>() as u64)).collect()
}

fn tags(def: u64) -> Vec<u64> {
    list(read::<u64>(def + 0x30).unwrap_or(0), u64::from(read::<u16>(def + 0x38).unwrap_or(0)), 32)
}

fn class_slots(class: u64) -> Vec<u32> {
    list(read::<u64>(class + 0x28).unwrap_or(0), u64::from(read::<u16>(class + 0x30).unwrap_or(0)) * 3, 192)
}

fn offered(class: u64) -> Vec<(u32, u32)> {
    let words: Vec<u32> = list(read::<u64>(class + 0x18).unwrap_or(0), u64::from(read::<u16>(class + 0x20).unwrap_or(0)) * 3, 3 * 256);
    words.chunks_exact(3).map(|c| (c[0], c[1])).collect()
}

fn lead() -> Option<(u64, &'static str)> {
    match crate::swap::played_character() {
        PLAYER_JASON => Some((JASON_TAG, "Jason")),
        PLAYER_LUCIA => Some((LUCIA_TAG, "Lucia")),
        _ => None,
    }
}

fn wardrobe(all: &[crate::garage::Item], tag: u64) -> Option<crate::garage::Item> {
    let (w, slot) = (joaat("wardrobe"), joaat("slotid_wardrobe"));
    let def = |i: &crate::garage::Item| read::<u64>(i.ptr + 0x38).unwrap_or(0);
    all.iter()
        .filter(|i| i.hash == w && i.slot == slot)
        .map(|w| (all.iter().filter(|c| c.parent == w.ptr && tags(def(c)).contains(&tag)).count(), *w))
        .filter(|x| x.0 > 0)
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}

fn missing(g: &Game, all: &[crate::garage::Item], w: &crate::garage::Item, tag: u64) -> Vec<(u32, u32)> {
    let class = read::<u64>(w.ptr + 0x38).and_then(|d| read::<u64>(d)).unwrap_or(0);
    let slots = offered(class);
    let mine: Vec<&crate::garage::Item> = all.iter().filter(|c| c.parent == w.ptr).collect();
    let mut have: std::collections::HashSet<u32> = mine.iter().map(|c| c.hash).collect();
    let mut used: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for c in &mine {
        *used.entry(c.slot).or_default() += 1;
    }
    let db = read::<u64>(g.base + ITEM_DB).unwrap_or(0);
    let (Some(tab), Some(n)) = (read::<u64>(db + 0x58).filter(|&p| ptr_ok(p)), read::<u16>(db + 0x60)) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..u64::from(n) {
        let rec = tab + i * 0x68;
        let (Some(hash), Some(class)) = (read::<u32>(rec), read::<u64>(rec + 8)) else { continue };
        if have.contains(&hash) {
            continue;
        }
        let t = tags(rec + 8);
        if !t.contains(&tag) && !t.contains(&BOTH_TAG) {
            continue;
        }
        let cs = class_slots(class);
        let Some(&(slot, max)) = slots.iter().find(|s| cs.contains(&s.0)) else { continue };
        let u = used.entry(slot).or_default();
        if *u >= max {
            continue;
        }
        *u += 1;
        have.insert(hash);
        out.push((slot, hash));
    }
    out
}

pub fn own_all(g: &Game) -> String {
    own(g, usize::MAX)
}

pub fn own(g: &Game, limit: usize) -> String {
    let Some((tag, name)) = lead() else { return tr("Only for Jason and Lucia: play one of them").into() };
    let Ok(ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    let all = crate::garage::items(g, ped);
    let Some(w) = wardrobe(&all, tag) else { return tr("The wardrobe was not found").into() };
    let mut todo = missing(g, &all, &w, tag);
    if todo.is_empty() {
        return tr("Every wearable piece is owned already").into();
    }
    todo.truncate(limit);
    let n = crate::garage::create_many(g, ped, w.ptr, &todo, REASON);
    crate::log!("owned: {name}: {n} of {} added to the wardrobe", todo.len());
    if let Some(p) = crate::log::beside("owned-added.txt") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            todo.iter().for_each(|x| _ = writeln!(f, "{tag:016x} {:08x}", x.1));
        }
    }
    tr("{n} pieces now owned by {name}: they show in the game's wardrobe").replacen("{n}", &n.to_string(), 1).replacen("{name}", name, 1)
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    vec!["Only for Jason and Lucia: play one of them", "The wardrobe was not found", "Every wearable piece is owned already", "{n} pieces now owned by {name}: they show in the game's wardrobe"]
}

#[cfg(test)]
mod tests {
    #[test]
    fn reason_is_purchase() {
        assert_eq!(crate::garage::joaat("purchase"), super::REASON);
    }
}
