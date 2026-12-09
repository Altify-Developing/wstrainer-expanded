// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::shape::Act;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static AT_SIDE: AtomicBool = AtomicBool::new(false);

pub const PAGE: usize = 470;
const GROUP: usize = 471;
pub const LAST: usize = GROUP + GROUPS.len() - 1;

const BACK: u64 = 2 << 32;
const GROUP_ROW: u64 = 3 << 32;
const ANIMAL: u64 = 4 << 32;
const NONE: u64 = 5 << 32;
const MODE: u64 = 6 << 32;

pub const GROUPS: [&str; 10] = ["Cats", "Dogs", "Birds", "Water birds", "Fish", "Sea life", "Farm animals", "Wild animals", "Reptiles and frogs", "Other"];
const WET: [usize; 2] = [4, 5];

pub fn all() -> &'static [(u64, usize, String)] {
    list()
}

fn list() -> &'static [(u64, usize, String)] {
    static L: OnceLock<Vec<(u64, usize, String)>> = OnceLock::new();
    L.get_or_init(|| {
        crate::props::data_text("animals.tsv")
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let mut w = l.split('\t');
                let key = u64::from_str_radix(w.next()?, 16).ok()?;
                let g = w.next()?.parse::<usize>().ok().filter(|&g| g < GROUPS.len())?;
                Some((key, g, w.next()?.to_string()))
            })
            .collect()
    })
}

pub fn title(tag: usize) -> String {
    tr(tag.checked_sub(GROUP).and_then(|k| GROUPS.get(k)).copied().unwrap_or("Play as an animal")).into()
}

pub fn back(tag: usize) -> Option<usize> {
    (tag != PAGE).then_some(PAGE)
}

pub fn rows(_: &Game, tag: usize) -> Vec<(u64, String)> {
    let l = list();
    if tag == PAGE {
        if l.is_empty() {
            return vec![(NONE, String::new())];
        }
        let mut v = vec![(BACK, String::new()), (MODE, String::new())];
        v.extend((0..GROUPS.len()).filter_map(|g| {
            let n = l.iter().filter(|a| a.1 == g).count();
            (n > 0).then(|| (GROUP_ROW | g as u64, format!("{}\t{n}", tr(GROUPS[g]))))
        }));
        return v;
    }
    let g = tag - GROUP;
    l.iter().enumerate().filter(|(_, a)| a.1 == g).map(|(i, a)| (ANIMAL | i as u64, a.2.clone())).collect()
}

pub fn label(id: u64, text: &str) -> String {
    match id & !0xffff_ffff {
        BACK => tr("Back to yourself").into(),
        MODE => format!("{}: {}", tr("Picking an animal"), tr(if AT_SIDE.load(Ordering::Relaxed) { "attacks at your side" } else { "play as it" })),
        NONE => format!("{}\t{}", tr("Animals"), tr("none found")),
        _ => text.into(),
    }
}

fn wet(id: u64) -> bool {
    let i = (id & 0xffff_ffff) as usize;
    match id & !0xffff_ffff {
        GROUP_ROW => WET.contains(&i),
        _ => list().get(i).is_some_and(|a| WET.contains(&a.1)),
    }
}

pub fn hint(id: u64) -> &'static str {
    tr(match id & !0xffff_ffff {
        BACK => "Back into your own character, where you stand now",
        MODE => "Enter switches: play as the animal you pick, or have it at your side, attacking your enemies with its own bites (People > Dismiss bodyguards sends it away)",
        NONE => "No animal model found: the release's animal list is missing",
        GROUP_ROW if wet(id) => "Pick one to play as it. Fish and sea life die at once on land: try them by the water. No weapons; the map may not open",
        GROUP_ROW => "Pick one to play as it. Animals carry no weapons, and the map may not open: go back to yourself first",
        _ if wet(id) => "You become this animal beside where you stand; it dies at once on land. Back to yourself returns",
        _ => "You become this animal; Back to yourself returns. Animals carry no weapons; the map may not open",
    })
}

pub fn act(id: u64) -> Act {
    match id & !0xffff_ffff {
        GROUP_ROW => Act::Page(GROUP + (id & 0xffff_ffff) as usize),
        NONE => Act::Say(tr("No animal model found").into()),
        MODE => {
            let on = !AT_SIDE.fetch_xor(true, Ordering::Relaxed);
            Act::Say(tr(if on { "Animals you pick now attack at your side" } else { "Animals you pick now become you" }).into())
        }
        _ => Act::Run,
    }
}

pub fn run(g: &Game, id: u64) -> String {
    match id & !0xffff_ffff {
        BACK => crate::swap::back_to_me(),
        _ => match list().get((id & 0xffff_ffff) as usize) {
            Some((key, _, name)) if AT_SIDE.load(Ordering::Relaxed) => crate::people::animal_guard(g, *key, name),
            Some((key, _, name)) => crate::swap::play_animal(g, *key, name),
            None => tr("No animal model found").into(),
        },
    }
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    let mut v: Vec<&str> = [BACK, MODE, NONE, GROUP_ROW, GROUP_ROW | 4, ANIMAL | 0xffff].iter().map(|&id| hint(id)).collect();
    v.push("You become this animal beside where you stand; it dies at once on land. Back to yourself returns");
    v.extend(GROUPS);
    v.extend(["Play as an animal", "Back to yourself", "Animals", "none found", "No animal model found"]);
    v.extend(["Picking an animal", "attacks at your side", "play as it", "Animals you pick now attack at your side", "Animals you pick now become you", "{name} is at your side and attacks your enemies"]);
    v
}
