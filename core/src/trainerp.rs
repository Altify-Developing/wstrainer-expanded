// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 5 (ids 4600..4640, its own block; menu.rs dispatch): named outfits for
//! you, kept per character model (`named-outfits.txt`).
//! Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` so chat commands can call it. The named list helpers
//! (names, exact and closest matching, the files beside the settings) are trainerq.rs's.

use crate::lang::tr;
use crate::locate::Game;
use crate::trainerq::{Put, after_verb, after_verb_raw, closest_text, exact, put, read_file, suggest, two_names, valid_name, write_file};
use std::sync::Mutex;

pub const BASE: usize = 4600;
/// Named outfits (section Character & body > Clothes > Named outfits): save what you wear under a
/// new name, then one row per saved outfit (the first OUTFIT_ROWS by name; hidden when empty).
pub const OUTFIT_SAVE: usize = BASE;
pub const OUTFIT0: usize = BASE + 1;
pub const OUTFIT_ROWS: usize = 12;
pub const END: usize = OUTFIT0 + OUTFIT_ROWS;
pub const IDS: [usize; END - BASE] = {
    let mut v = [0; END - BASE];
    let mut i = 0;
    while i < v.len() {
        v[i] = BASE + i;
        i += 1;
    }
    v
};
/// The rows of the Named outfits section.
pub const OUTFIT_IDS: [usize; 1 + OUTFIT_ROWS] = {
    let mut v = [OUTFIT_SAVE; 1 + OUTFIT_ROWS];
    let mut i = 1;
    while i < v.len() {
        v[i] = OUTFIT0 + i - 1;
        i += 1;
    }
    v
};

// ---------- named outfits ----------

const OUTFIT_FILE: &str = "named-outfits.txt";
const OUTFIT_MAX: usize = 40;
/// The most pieces one outfit keeps (a ped wears a few dozen at most).
const KITS_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct Outfit {
    /// the character model it was saved on (outfit.rs's model key)
    model: u64,
    /// the worn pieces (kit, variant), body parts left out
    kits: Vec<(u32, u32)>,
}

/// The saved outfits, sorted by name; read from the file once (None = read it next time).
static OUTFITS: Mutex<Option<Vec<(String, Outfit)>>> = Mutex::new(None);

fn outfit_line(name: &str, o: &Outfit) -> String {
    let kits: Vec<String> = o.kits.iter().map(|(k, v)| format!("{k:08x}:{v:08x}")).collect();
    format!("{}\t{:016x}\t{}", name.trim(), o.model, kits.join(","))
}

fn outfit_of(line: &str) -> Option<(String, Outfit)> {
    let w: Vec<&str> = line.split('\t').collect();
    let [name, model, kits] = w.as_slice() else { return None };
    let model = u64::from_str_radix(model.trim(), 16).ok().filter(|&m| m != 0)?;
    let kits: Vec<(u32, u32)> = kits
        .split(',')
        .map(|p| {
            let (k, v) = p.trim().split_once(':')?;
            Some((u32::from_str_radix(k, 16).ok()?, u32::from_str_radix(v, 16).ok()?))
        })
        .collect::<Option<_>>()?;
    (valid_name(name) && !kits.is_empty() && kits.len() <= KITS_MAX).then(|| (name.trim().to_string(), Outfit { model, kits }))
}

/// The file's lines, first of each name kept, sorted by name, at most OUTFIT_MAX.
fn outfits_of(text: &str) -> Vec<(String, Outfit)> {
    let mut v: Vec<(String, Outfit)> = Vec::new();
    for e in text.lines().filter_map(outfit_of) {
        if exact(&v, &e.0).is_none() && v.len() < OUTFIT_MAX {
            v.push(e);
        }
    }
    v.sort_by_key(|e| e.0.to_lowercase());
    v
}

fn with_outfits<R>(f: impl FnOnce(&mut Vec<(String, Outfit)>) -> R) -> R {
    let mut g = OUTFITS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let v = g.get_or_insert_with(|| outfits_of(&read_file(OUTFIT_FILE).unwrap_or_default()));
    f(v)
}

/// Writes the list; refused when the file is there but unreadable (it would lose the others).
fn save_outfits(v: &[(String, Outfit)]) -> bool {
    if read_file(OUTFIT_FILE).is_err() {
        return false;
    }
    let text: String = v.iter().map(|(n, o)| outfit_line(n, o) + "\n").collect();
    write_file(OUTFIT_FILE, &text)
}

/// Why an outfit saved on `saved` cannot go on `now`, if it cannot: another character's clothes
/// may not fit (or exist for) this one.
fn wrong_model(saved: u64, now: u64) -> bool {
    now == 0 || saved != now
}

/// The first `Outfit <n>` name not taken.
fn free_outfit_name<T>(v: &[(String, T)]) -> String {
    (1..).map(|n| format!("Outfit {n}")).find(|n| exact(v, n).is_none()).unwrap_or_default()
}

/// A character's name for messages (the game's own name, never translated).
fn who(g: &Game, model: u64) -> String {
    crate::people::name_of(g, model)
}

/// `/outfit save <name>` (and the menu's save row with a free `Outfit <n>` name): what you wear
/// now, on the character you are now.
pub fn outfit_save(g: &Game, name: &str) -> String {
    if !valid_name(name) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    if crate::outfit::active() {
        return tr("your clothes are off: /dress first").into();
    }
    let Some((e, _)) = crate::outfit::me(g) else { return tr("no player").into() };
    let model = crate::outfit::model_key(e);
    if model == 0 {
        return tr("could not read your character").into();
    }
    let mut kits = crate::outfit::worn_kits(g, e);
    if kits.is_empty() {
        return tr("could not read what you wear").into();
    }
    kits.truncate(KITS_MAX);
    let n = kits.len();
    let r = with_outfits(|v| {
        let r = put(v, name, Outfit { model, kits }, OUTFIT_MAX);
        (r, r != Put::Full && save_outfits(v))
    });
    crate::log!("trainerp: outfit {} saved on {model:016x}: {n} pieces", name.trim());
    match r {
        (Put::Full, _) => tr("40 outfits are saved: /outfit del one first").into(),
        (_, false) => tr("could not write the file").into(),
        (r, true) => format!("{} {}: {} ({n} {})", if r == Put::Replaced { tr("replaced") } else { tr("saved") }, tr("outfit"), name.trim(), tr("pieces")),
    }
}

/// Puts a saved outfit on you; refused on another character than the one it was saved on.
fn wear(g: &Game, name: &str, o: &Outfit) -> String {
    if crate::outfit::active() {
        return tr("your clothes are off: /dress first").into();
    }
    let Some((e, ped)) = crate::outfit::me(g) else { return tr("no player").into() };
    let now = crate::outfit::model_key(e);
    if wrong_model(o.model, now) {
        return format!("{name}: {} {}, {} {} ({})", tr("saved on"), who(g, o.model), tr("you are"), who(g, now), tr("switch to that character to wear it"));
    }
    let (on, off) = crate::outfit::change_into(g, e, ped, &o.kits);
    crate::log!("trainerp: outfit {name}: {on}/{} on, {off} off", o.kits.len());
    format!("{} {name}: {on}/{} {}, {off} {}", tr("wearing"), o.kits.len(), tr("pieces on"), tr("taken off"))
}

/// `/outfit load <name>`: the exact name only; a typo lists the closest names.
pub fn outfit_load(g: &Game, q: &str) -> String {
    let r = with_outfits(|v| exact(v, q).map(|i| v[i].clone()).ok_or_else(|| suggest(v, q)));
    match r {
        Ok((n, o)) => wear(g, &n, &o),
        Err(c) => format!("{} {q}; {}: {}", tr("no outfit named"), tr("closest"), closest_text(&c)),
    }
}

/// `/outfit list`: every name, the ones saved on another character marked.
pub fn outfit_list() -> String {
    let me = crate::outfit::noted_player_model();
    with_outfits(|v| {
        if v.is_empty() {
            return tr("no named outfits (/outfit save <name>)").into();
        }
        let names: Vec<String> = v.iter().map(|(n, o)| if me != 0 && o.model != me { format!("{n} {}", tr("(other character)")) } else { n.clone() }).collect();
        format!("{} {}: {}", v.len(), tr("named outfits"), names.join(", "))
    })
}

/// `/outfit del <name>`: the exact name only.
pub fn outfit_del(q: &str) -> String {
    let r = with_outfits(|v| match exact(v, q) {
        Some(i) => {
            let n = v.remove(i).0;
            Ok((n, save_outfits(v)))
        }
        None => Err(suggest(v, q)),
    });
    match r {
        Ok((n, true)) => format!("{}: {n}", tr("removed")),
        Ok((_, false)) => tr("could not write the file").into(),
        Err(c) => format!("{} {q}; {}: {}", tr("no outfit named"), tr("closest"), closest_text(&c)),
    }
}

/// `/outfit rename <old> <new>`: exact old name; the new one must be free.
pub fn outfit_rename(old: &str, new: &str) -> String {
    if !valid_name(new) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    let r = with_outfits(|v| {
        let Some(i) = exact(v, old) else { return Err(Some(suggest(v, old))) };
        if exact(v, new).is_some_and(|j| j != i) {
            return Err(None);
        }
        v[i].0 = new.trim().to_string();
        v.sort_by_key(|e| e.0.to_lowercase());
        Ok(save_outfits(v))
    });
    match r {
        Ok(true) => format!("{old} -> {}", new.trim()),
        Ok(false) => tr("could not write the file").into(),
        Err(None) => tr("that name is taken").into(),
        Err(Some(c)) => format!("{} {old}; {}: {}", tr("no outfit named"), tr("closest"), closest_text(&c)),
    }
}

pub(crate) const OUTFIT_USAGE: &str = "usage: /outfit save|load|del <name>, /outfit rename <old> <new> (quote names with spaces), /outfit list";

/// `/outfit ...` with `rest` as typed (case kept).
pub fn outfit_cmd(g: &Game, rest: &str) -> String {
    let verb = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let name = after_verb(rest);
    match verb.as_str() {
        "" | "list" => outfit_list(),
        "save" | "add" | "set" if !name.is_empty() => outfit_save(g, name),
        "load" | "wear" | "on" if !name.is_empty() => outfit_load(g, name),
        "del" | "delete" | "remove" | "rm" if !name.is_empty() => outfit_del(name),
        "rename" | "mv" => match two_names(after_verb_raw(rest)) {
            Some((a, b)) => outfit_rename(&a, &b),
            None => OUTFIT_USAGE.into(),
        },
        _ => OUTFIT_USAGE.into(),
    }
}

fn outfit_row(i: usize) -> Option<(String, Outfit)> {
    (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&i).then(|| with_outfits(|v| v.get(i - OUTFIT0).cloned())).flatten()
}

// ---------- menu glue ----------

/// The menu shows an outfit row only when an outfit is saved there.
pub fn shown(i: usize) -> bool {
    match i {
        OUTFIT0.. if i < OUTFIT0 + OUTFIT_ROWS => outfit_row(i).is_some(),
        _ => true,
    }
}

pub fn label(i: usize) -> String {
    match i {
        OUTFIT_SAVE => format!("{} ({})", tr("Save what I wear as a named outfit"), with_outfits(|v| v.len())),
        t if (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&t) => outfit_row(t).map_or_else(String::new, |(n, o)| {
            let me = crate::outfit::noted_player_model();
            if me != 0 && o.model != me { format!("{n} {}", tr("(other character)")) } else { n }
        }),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        OUTFIT_SAVE => tr("Saves the clothes you wear as Outfit 1, Outfit 2...; /outfit save <name>, /outfit rename, /outfit del, /outfit list"),
        t if (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&t) => tr("Enter: wear this outfit (only on the character it was saved on; /outfit load <name>)"),
        _ => "",
    }
}

pub fn slider(_i: usize) -> Option<(Option<usize>, usize)> {
    None
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        _ if !fwd => String::new(),
        OUTFIT_SAVE => {
            let name = with_outfits(|v| free_outfit_name(v));
            outfit_save(g, &name)
        }
        t if (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&t) => match outfit_row(t) {
            Some((n, o)) => wear(g, &n, &o),
            None => tr("no outfit there").into(),
        },
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outfit_lines_round_trip_and_bad_ones_are_dropped() {
        let o = Outfit { model: 0x1234_5678_9abc_def0, kits: vec![(0xdead_beef, 1), (2, 0xffff_ffff)] };
        assert_eq!(outfit_of(&outfit_line("Beach day", &o)), Some(("Beach day".into(), o.clone())));
        assert_eq!(outfit_of("x\t0\t00000001:00000002"), None, "model 0");
        assert_eq!(outfit_of("x\tzz\t00000001:00000002"), None);
        assert_eq!(outfit_of("x\t1\t"), None, "no pieces");
        assert_eq!(outfit_of("x\t1\t1:2,bad"), None, "a bad piece drops the line");
        assert_eq!(outfit_of("bad;name\t1\t1:2"), None);
        let many = vec!["1:2"; KITS_MAX + 1].join(",");
        assert_eq!(outfit_of(&format!("x\t1\t{many}")), None, "too many pieces");
        let text = format!("{}\njunk\n{}\n{}\n", outfit_line("b", &o), outfit_line("A", &o), outfit_line("B", &o));
        assert_eq!(outfits_of(&text).iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["A", "b"], "sorted, a second B dropped");
    }

    #[test]
    fn an_outfit_only_goes_on_the_model_it_was_saved_on() {
        assert!(!wrong_model(7, 7));
        assert!(wrong_model(7, 8), "another character");
        assert!(wrong_model(7, 0), "a character that could not be read");
    }

    #[test]
    fn outfit_names_and_words() {
        let mut v: Vec<(String, u8)> = Vec::new();
        assert_eq!(free_outfit_name(&v), "Outfit 1");
        v.push(("outfit 1".into(), 0));
        assert_eq!(free_outfit_name(&v), "Outfit 2", "names compare without case");
        // no file in tests: the checks before the file answer first
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        assert_eq!(outfit_cmd(&g, "save"), OUTFIT_USAGE, "save needs a name");
        assert_eq!(outfit_cmd(&g, "load"), OUTFIT_USAGE);
        assert_eq!(outfit_cmd(&g, "rename one"), OUTFIT_USAGE);
        assert_eq!(outfit_cmd(&g, "zap x"), OUTFIT_USAGE);
        assert!(outfit_cmd(&g, "save bad;name").contains("a name is 1 to 24"));
        assert!(outfit_rename("a", "").contains("a name is 1 to 24"));
    }

    #[test]
    fn strict_names_offer_the_closest() {
        let v: Vec<(String, u8)> = vec![("Beach day".into(), 0), ("Night out".into(), 1)];
        assert_eq!(exact(&v, "beach DAY"), Some(0));
        assert_eq!(exact(&v, "beach"), None, "load and del take the whole name");
        assert_eq!(suggest(&v, "beach"), ["Beach day"], "the name a shorter word would pick is offered");
        assert!(suggest(&v, "nite out").contains(&"Night out".to_string()));
    }

    #[test]
    fn rows_have_labels_and_help() {
        assert!(!label(OUTFIT_SAVE).is_empty());
        assert!(IDS.iter().all(|&i| !help(i).is_empty()));
        assert!(IDS.iter().all(|&i| (BASE..END).contains(&i)) && IDS.len() == END - BASE);
        assert!(OUTFIT_IDS.iter().all(|i| IDS.contains(i)));
    }
}
