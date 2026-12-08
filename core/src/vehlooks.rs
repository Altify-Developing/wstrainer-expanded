// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Vehicle looks: neon, plates, wheels and window tint for the car you are in or next to. GTA VI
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
/// Tyres only: the slots named tyres, tyre and tire (Wheels above also includes tyres). GTA VI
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
