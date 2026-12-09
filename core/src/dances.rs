// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Numbered dance variants: `act twerk:<n>`, `/e twerk:<n>`, `/e twerk list`, `/e twerk random`,
//! and the same for `pole` and `dance`. Every entry is a scenario the game's scripts start or a
//! clip of an ambient scenario dictionary the game ships (base, idle low / medium A-C, step in,
//! step out); nothing is authored. Clips load their dictionary first and loop (actions.rs).

use crate::lang::tr;
use crate::locate::Game;

#[derive(Clone, Copy)]
pub(crate) enum V {
    /// Scenario name.
    S(&'static str),
    /// Anim dictionary and clip.
    C(&'static str, &'static str),
}
use V::{C, S};

/// (command name, variants)
pub const FAMILIES: [(&str, &[(&str, V)]); 3] = [("twerk", TWERK), ("pole", POLE), ("dance", DANCE)];

pub fn is_family(f: &str) -> bool {
    FAMILIES.iter().any(|x| x.0 == f)
}

fn family(f: &str) -> Option<&'static [(&'static str, V)]> {
    FAMILIES.iter().find(|x| x.0 == f).map(|x| x.1)
}

/// `twerk:3`, `twerk 3`, `twerk list`, `twerk random`, `twerk` (= 1). None when `f` is no family.
pub fn cmd(g: &Game, f: &str, rest: &[&str], all: bool) -> Option<String> {
    let list = family(f)?;
    Some(match rest.first().copied() {
        Some("list") => list.iter().enumerate().map(|(i, e)| format!("{f}:{} {}", i + 1, e.0)).collect::<Vec<_>>().join("\n"),
        Some("random" | "r") => play(g, f, list, (crate::spawn::random() % list.len() as u64) as usize, all),
        None => play(g, f, list, 0, all),
        Some(n) => match n.parse::<usize>() {
            Ok(k) if (1..=list.len()).contains(&k) => play(g, f, list, k - 1, all),
            _ => tr("{f}: pick 1 to {n}, list or random").replacen("{f}", f, 1).replacen("{n}", &list.len().to_string(), 1),
        },
    })
}

/// A variant by name for a ped that is not the player (plugin puppets): `twerk:3`, `twerk 3` or
/// `twerk` (the first). Its label and what it plays.
pub(crate) fn variant_of(name: &str) -> Option<(String, V)> {
    let (f, n) = name.split_once([':', ' ']).map_or((name, "1"), |(f, n)| (f, n.trim()));
    let list = family(f)?;
    let k = n.parse::<usize>().ok().filter(|k| (1..=list.len()).contains(k))?;
    Some((format!("{f}:{k} {}", list[k - 1].0), list[k - 1].1))
}

/// `twerk:3` style names (act, /e): Some when the part before ':' is a family.
pub fn run_name(g: &Game, name: &str, all: bool) -> Option<String> {
    let (f, n) = name.split_once(':')?;
    cmd(g, f, &[n], all)
}

fn play(g: &Game, f: &str, list: &[(&str, V)], i: usize, all: bool) -> String {
    let (label, v) = list[i];
    let name = format!("{f}:{} {label}", i + 1);
    crate::actions::play_variant(g, &name, v, all)
}

/// Menu: Actions > Twerk styles, a Random row then one row per twerk variant.
pub const BASE: usize = 5000;
pub const RANDOM: usize = BASE;
pub const FIRST: usize = BASE + 1;
pub const END: usize = FIRST + TWERK.len();
pub const IDS: [usize; 1 + TWERK.len()] = {
    let mut a = [0; 1 + TWERK.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

pub fn label(id: usize) -> String {
    match id {
        RANDOM => tr("Random twerk").into(),
        i if (FIRST..END).contains(&i) => format!("{}. {}", i - FIRST + 1, TWERK[i - FIRST].0),
        _ => String::new(),
    }
}

pub fn help(id: usize) -> &'static str {
    match id {
        RANDOM => tr("Plays one of the twerk variants at random; Stop actions ends it"),
        _ => tr("Plays this game animation; loops or holds where it can"),
    }
}

pub fn activate(g: &Game, id: usize) -> String {
    let all = crate::actions::ALL.load(std::sync::atomic::Ordering::Relaxed);
    match id {
        RANDOM => cmd(g, "twerk", &["random"], all).unwrap_or_default(),
        i if (FIRST..END).contains(&i) => play(g, "twerk", TWERK, i - FIRST, all),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_well_formed() {
        assert!(TWERK.len() >= 30 && POLE.len() >= 10 && DANCE.len() >= 30);
        for (f, list) in FAMILIES {
            for (i, (l, v)) in list.iter().enumerate() {
                assert!(!l.is_empty(), "{f}:{}", i + 1);
                assert!(list[i + 1..].iter().all(|y| !matches!((y.1, *v), (C(a, b), C(c, d)) if a == c && b == d)), "{f}: duplicate clip {l}");
                if let C(d, c) = v {
                    assert!(d.starts_with("ambient@scenarios@") && !c.is_empty(), "{f}: {l}");
                }
            }
        }
        // the old single twerk action is variant 5
        assert!(matches!(TWERK[4].1, C("ambient@scenarios@stand@dance@twerk@female_a@average@base", "base")));
        assert_eq!(IDS.len(), 1 + TWERK.len());
        assert!(END <= 5400);
    }
}

// generated from the game's anim dictionary names; see MOVES.md "Twerk and dance variants"
pub(super) const TWERK: &[(&str, V)] = &[
    ("Standing (scenario)", S("stand_dance_twerk")),
    ("Against a booth (scenario)", S("lean_booth_dance_twerk")),
    ("Against a railing (scenario)", S("lean_railing_dance_twerk")),
    ("At the stage edge (scenario)", S("lean_stage_dance_twerk")),
    ("Standing A, base", C("ambient@scenarios@stand@dance@twerk@female_a@average@base", "base")),
    ("Standing B, base", C("ambient@scenarios@stand@dance@twerk@female_b@average@base", "base")),
    ("Against a booth A, base", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@base", "base")),
    ("Against a booth B, base", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@base", "base")),
    ("Against a railing A, base", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@base", "base")),
    ("Against a railing B, base", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@base", "base")),
    ("At the stage edge A, base", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@base", "base")),
    ("At the stage edge B, base", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@base", "base")),
    ("Pole, facing it A, base", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@base", "base")),
    ("Pole, back to it A, base", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@base", "base")),
    ("Standing A, idle low A", C("ambient@scenarios@stand@dance@twerk@female_a@average@idles@idle_lo", "idle_a")),
    ("Standing B, idle low A", C("ambient@scenarios@stand@dance@twerk@female_b@average@idles@idle_lo", "idle_a")),
    ("Against a booth A, idle low A", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@idles@idle_lo", "idle_a")),
    ("Against a booth B, idle low A", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@idles@idle_lo", "idle_a")),
    ("Against a railing A, idle low A", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@idles@idle_lo", "idle_a")),
    ("Against a railing B, idle low A", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@idles@idle_lo", "idle_a")),
    ("At the stage edge A, idle low A", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@idles@idle_lo", "idle_a")),
    ("At the stage edge B, idle low A", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@idles@idle_lo", "idle_a")),
    ("Pole, facing it A, idle low A", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_a")),
    ("Pole, back to it A, idle low A", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_a")),
    ("Standing A, idle low B", C("ambient@scenarios@stand@dance@twerk@female_a@average@idles@idle_lo", "idle_b")),
    ("Standing B, idle low B", C("ambient@scenarios@stand@dance@twerk@female_b@average@idles@idle_lo", "idle_b")),
    ("Against a booth A, idle low B", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@idles@idle_lo", "idle_b")),
    ("Against a booth B, idle low B", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@idles@idle_lo", "idle_b")),
    ("Against a railing A, idle low B", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@idles@idle_lo", "idle_b")),
    ("Against a railing B, idle low B", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@idles@idle_lo", "idle_b")),
    ("At the stage edge A, idle low B", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@idles@idle_lo", "idle_b")),
    ("At the stage edge B, idle low B", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@idles@idle_lo", "idle_b")),
    ("Pole, facing it A, idle low B", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_b")),
    ("Pole, back to it A, idle low B", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_b")),
    ("Standing A, idle low C", C("ambient@scenarios@stand@dance@twerk@female_a@average@idles@idle_lo", "idle_c")),
    ("Standing B, idle low C", C("ambient@scenarios@stand@dance@twerk@female_b@average@idles@idle_lo", "idle_c")),
    ("Against a booth A, idle low C", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@idles@idle_lo", "idle_c")),
    ("Against a booth B, idle low C", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@idles@idle_lo", "idle_c")),
    ("Against a railing A, idle low C", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@idles@idle_lo", "idle_c")),
    ("Against a railing B, idle low C", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@idles@idle_lo", "idle_c")),
    ("At the stage edge A, idle low C", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@idles@idle_lo", "idle_c")),
    ("At the stage edge B, idle low C", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@idles@idle_lo", "idle_c")),
    ("Pole, facing it A, idle low C", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_c")),
    ("Pole, back to it A, idle low C", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_c")),
    ("Standing A, idle medium A", C("ambient@scenarios@stand@dance@twerk@female_a@average@idles@idle_med", "idle_a")),
    ("Standing B, idle medium A", C("ambient@scenarios@stand@dance@twerk@female_b@average@idles@idle_med", "idle_a")),
    ("Against a booth A, idle medium A", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@idles@idle_med", "idle_a")),
    ("Against a booth B, idle medium A", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@idles@idle_med", "idle_a")),
    ("Against a railing A, idle medium A", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@idles@idle_med", "idle_a")),
    ("Against a railing B, idle medium A", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@idles@idle_med", "idle_a")),
    ("At the stage edge A, idle medium A", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@idles@idle_med", "idle_a")),
    ("At the stage edge B, idle medium A", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@idles@idle_med", "idle_a")),
    ("Pole, facing it A, idle medium A", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_a")),
    ("Pole, back to it A, idle medium A", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_a")),
    ("Standing A, idle medium B", C("ambient@scenarios@stand@dance@twerk@female_a@average@idles@idle_med", "idle_b")),
    ("Standing B, idle medium B", C("ambient@scenarios@stand@dance@twerk@female_b@average@idles@idle_med", "idle_b")),
    ("Against a booth A, idle medium B", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@idles@idle_med", "idle_b")),
    ("Against a booth B, idle medium B", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@idles@idle_med", "idle_b")),
    ("Against a railing A, idle medium B", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@idles@idle_med", "idle_b")),
    ("Against a railing B, idle medium B", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@idles@idle_med", "idle_b")),
    ("At the stage edge A, idle medium B", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@idles@idle_med", "idle_b")),
    ("At the stage edge B, idle medium B", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@idles@idle_med", "idle_b")),
    ("Pole, facing it A, idle medium B", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_b")),
    ("Pole, back to it A, idle medium B", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_b")),
    ("Standing A, idle medium C", C("ambient@scenarios@stand@dance@twerk@female_a@average@idles@idle_med", "idle_c")),
    ("Standing B, idle medium C", C("ambient@scenarios@stand@dance@twerk@female_b@average@idles@idle_med", "idle_c")),
    ("Against a booth A, idle medium C", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@idles@idle_med", "idle_c")),
    ("Against a booth B, idle medium C", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@idles@idle_med", "idle_c")),
    ("Against a railing A, idle medium C", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@idles@idle_med", "idle_c")),
    ("Against a railing B, idle medium C", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@idles@idle_med", "idle_c")),
    ("At the stage edge A, idle medium C", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@idles@idle_med", "idle_c")),
    ("At the stage edge B, idle medium C", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@idles@idle_med", "idle_c")),
    ("Pole, facing it A, idle medium C", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_c")),
    ("Pole, back to it A, idle medium C", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_c")),
    ("Standing A, step in", C("ambient@scenarios@stand@dance@twerk@female_a@average@stand_enter", "enter")),
    ("Standing B, step in", C("ambient@scenarios@stand@dance@twerk@female_b@average@stand_enter", "enter")),
    ("Against a booth A, step in", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@stand_enter", "enter")),
    ("Against a booth B, step in", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@stand_enter", "enter")),
    ("Against a railing A, step in", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@stand_enter", "enter")),
    ("Against a railing B, step in", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@stand_enter", "enter")),
    ("At the stage edge A, step in", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@stand_enter", "enter")),
    ("At the stage edge B, step in", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@stand_enter", "enter")),
    ("Pole, facing it A, step in", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@stand_enter", "enter")),
    ("Pole, back to it A, step in", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@stand_enter", "enter")),
    ("Standing A, step out", C("ambient@scenarios@stand@dance@twerk@female_a@average@stand_exit", "exit")),
    ("Standing B, step out", C("ambient@scenarios@stand@dance@twerk@female_b@average@stand_exit", "exit")),
    ("Against a booth A, step out", C("ambient@scenarios@lean@booth@dance@twerk@female_a@average@stand_exit", "exit")),
    ("Against a booth B, step out", C("ambient@scenarios@lean@booth@dance@twerk@female_b@average@stand_exit", "exit")),
    ("Against a railing A, step out", C("ambient@scenarios@lean@railing@dance@twerk@female_a@average@stand_exit", "exit")),
    ("Against a railing B, step out", C("ambient@scenarios@lean@railing@dance@twerk@female_b@average@stand_exit", "exit")),
    ("At the stage edge A, step out", C("ambient@scenarios@lean@stage@dance@twerk@female_a@average@stand_exit", "exit")),
    ("At the stage edge B, step out", C("ambient@scenarios@lean@stage@dance@twerk@female_b@average@stand_exit", "exit")),
    ("Pole, facing it A, step out", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@stand_exit", "exit")),
    ("Pole, back to it A, step out", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@stand_exit", "exit")),
];
pub(super) const POLE: &[(&str, V)] = &[
    ("Pole, facing it A, base", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@base", "base")),
    ("Pole, back to it A, base", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@base", "base")),
    ("Pole, facing it A, idle low A", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_a")),
    ("Pole, back to it A, idle low A", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_a")),
    ("Pole, facing it A, idle low B", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_b")),
    ("Pole, back to it A, idle low B", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_b")),
    ("Pole, facing it A, idle low C", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_c")),
    ("Pole, back to it A, idle low C", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_lo", "idle_c")),
    ("Pole, facing it A, idle medium A", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_a")),
    ("Pole, back to it A, idle medium A", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_a")),
    ("Pole, facing it A, idle medium B", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_b")),
    ("Pole, back to it A, idle medium B", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_b")),
    ("Pole, facing it A, idle medium C", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_c")),
    ("Pole, back to it A, idle medium C", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@idles@idle_med", "idle_c")),
    ("Pole, facing it A, step in", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@stand_enter", "enter")),
    ("Pole, back to it A, step in", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@stand_enter", "enter")),
    ("Pole, facing it A, step out", C("ambient@scenarios@prop@stripperpole@front@dance@twerk@dancer@female_a@average@stand_exit", "exit")),
    ("Pole, back to it A, step out", C("ambient@scenarios@prop@stripperpole@onback@dance@twerk@dancer@female_a@average@stand_exit", "exit")),
];
pub(super) const DANCE: &[(&str, V)] = &[
    ("Sexy, waiting dancer (scenario)", S("stand_dance_sexy_waiting_dancer")),
    ("Sexy, on a railing (scenario)", S("lean_railing_front_dance_sexy")),
    ("lean bar front rock med female a", C("ambient@scenarios@lean@bar@front@dance@rock@med@female_a@average@base", "base")),
    ("lean bar front rock med male a", C("ambient@scenarios@lean@bar@front@dance@rock@med@male_a@average@base", "base")),
    ("lean bar onback drink rock med female a", C("ambient@scenarios@lean@bar@onback@dance@drink@rock@med@female_a@average@base", "base")),
    ("lean bar onback drink rock med male a", C("ambient@scenarios@lean@bar@onback@dance@drink@rock@med@male_a@average@base", "base")),
    ("lean railing front hiphop med female a", C("ambient@scenarios@lean@railing@front@dance@hiphop@med@female_a@average@base", "base")),
    ("lean railing front hiphop med male a", C("ambient@scenarios@lean@railing@front@dance@hiphop@med@male_a@average@base", "base")),
    ("lean railing front hiphop withproprhand low female a", C("ambient@scenarios@lean@railing@front@dance@hiphop@withproprhand@low@female_a@average@base", "base")),
    ("lean railing front sexy female a", C("ambient@scenarios@lean@railing@front@dance@sexy@female_a@average@base", "base")),
    ("lean railing front techno med female a", C("ambient@scenarios@lean@railing@front@dance@techno@med@female_a@average@base", "base")),
    ("lean railing front techno med male a", C("ambient@scenarios@lean@railing@front@dance@techno@med@male_a@average@base", "base")),
    ("lean railing onback drink rock med female a", C("ambient@scenarios@lean@railing@onback@dance@drink@rock@med@female_a@average@base", "base")),
    ("lean railing onback drink rock med male a", C("ambient@scenarios@lean@railing@onback@dance@drink@rock@med@male_a@average@base", "base")),
    ("lean railing onback hiphop withproprhand low female a", C("ambient@scenarios@lean@railing@onback@dance@hiphop@withproprhand@low@female_a@average@base", "base")),
    ("lean railing onback hiphop withproprhand low male a", C("ambient@scenarios@lean@railing@onback@dance@hiphop@withproprhand@low@male_a@average@base", "base")),
    ("lean railing onback techno low female a", C("ambient@scenarios@lean@railing@onback@dance@techno@low@female_a@average@base", "base")),
    ("lean railing onback techno low male a", C("ambient@scenarios@lean@railing@onback@dance@techno@low@male_a@average@base", "base")),
    ("lean railing onright hiphop med female a", C("ambient@scenarios@lean@railing@onright@dance@hiphop@med@female_a@average@base", "base")),
    ("stand drunk med female a", C("ambient@scenarios@stand@dance@drunk@med@female_a@average@base", "base")),
    ("stand hiphop cringe med male a", C("ambient@scenarios@stand@dance@hiphop@cringe@med@male_a@average@base", "base")),
    ("stand hiphop high female a", C("ambient@scenarios@stand@dance@hiphop@high@female_a@average@base", "base")),
    ("stand hiphop high male a", C("ambient@scenarios@stand@dance@hiphop@high@male_a@average@base", "base")),
    ("stand hiphop low female a", C("ambient@scenarios@stand@dance@hiphop@low@female_a@average@base", "base")),
    ("stand hiphop low male a", C("ambient@scenarios@stand@dance@hiphop@low@male_a@average@base", "base")),
    ("stand hiphop med female a", C("ambient@scenarios@stand@dance@hiphop@med@female_a@average@base", "base")),
    ("stand hiphop med male a", C("ambient@scenarios@stand@dance@hiphop@med@male_a@average@base", "base")),
    ("stand hiphop sexy high female a", C("ambient@scenarios@stand@dance@hiphop@sexy@high@female_a@average@base", "base")),
    ("stand hiphop sexy low female a", C("ambient@scenarios@stand@dance@hiphop@sexy@low@female_a@average@base", "base")),
    ("stand hiphop sexy low male a", C("ambient@scenarios@stand@dance@hiphop@sexy@low@male_a@average@base", "base")),
    ("stand hiphop sexy max female a", C("ambient@scenarios@stand@dance@hiphop@sexy@max@female_a@average@base", "base")),
    ("stand hiphop sexy med female a", C("ambient@scenarios@stand@dance@hiphop@sexy@med@female_a@average@base", "base")),
    ("stand hiphop smoke female a", C("ambient@scenarios@stand@dance@hiphop@smoke@female_a@average@base", "base")),
    ("stand hiphop smoke male a", C("ambient@scenarios@stand@dance@hiphop@smoke@male_a@average@base", "base")),
    ("stand hiphop withproprhand low female a", C("ambient@scenarios@stand@dance@hiphop@withproprhand@low@female_a@average@base", "base")),
    ("stand hiphop withproprhand low male a", C("ambient@scenarios@stand@dance@hiphop@withproprhand@low@male_a@average@base", "base")),
    ("stand hiphop withproprhand med female a", C("ambient@scenarios@stand@dance@hiphop@withproprhand@med@female_a@average@base", "base")),
    ("stand hiphop withproprhand med male a", C("ambient@scenarios@stand@dance@hiphop@withproprhand@med@male_a@average@base", "base")),
    ("stand latin cellphone low female a", C("ambient@scenarios@stand@dance@latin@cellphone@low@female_a@average@base", "base")),
    ("stand latin drink low female a", C("ambient@scenarios@stand@dance@latin@drink@low@female_a@average@base", "base")),
    ("stand latin drink med female a", C("ambient@scenarios@stand@dance@latin@drink@med@female_a@average@base", "base")),
    ("stand latin high female a", C("ambient@scenarios@stand@dance@latin@high@female_a@average@base", "base")),
    ("stand latin low female a", C("ambient@scenarios@stand@dance@latin@low@female_a@average@base", "base")),
    ("stand latin low male a", C("ambient@scenarios@stand@dance@latin@low@male_a@average@base", "base")),
    ("stand latin med female a", C("ambient@scenarios@stand@dance@latin@med@female_a@average@base", "base")),
    ("stand latin med male a", C("ambient@scenarios@stand@dance@latin@med@male_a@average@base", "base")),
    ("stand latin sexy cellphone high female a", C("ambient@scenarios@stand@dance@latin@sexy@cellphone@high@female_a@average@base", "base")),
    ("stand latin sexy cellphone low female a", C("ambient@scenarios@stand@dance@latin@sexy@cellphone@low@female_a@average@base", "base")),
    ("stand latin sexy drink low female a", C("ambient@scenarios@stand@dance@latin@sexy@drink@low@female_a@average@base", "base")),
    ("stand latin sexy handsinair high female a", C("ambient@scenarios@stand@dance@latin@sexy@handsinair@high@female_a@average@base", "base")),
    ("stand latin sexy high female a", C("ambient@scenarios@stand@dance@latin@sexy@high@female_a@average@base", "base")),
    ("stand latin sexy high male a", C("ambient@scenarios@stand@dance@latin@sexy@high@male_a@average@base", "base")),
    ("stand latin sexy low female a", C("ambient@scenarios@stand@dance@latin@sexy@low@female_a@average@base", "base")),
    ("stand latin sexy low male a", C("ambient@scenarios@stand@dance@latin@sexy@low@male_a@average@base", "base")),
    ("stand rock drink high female a", C("ambient@scenarios@stand@dance@rock@drink@high@female_a@average@base", "base")),
    ("stand rock drink high male a", C("ambient@scenarios@stand@dance@rock@drink@high@male_a@average@base", "base")),
    ("stand rock drink low female a", C("ambient@scenarios@stand@dance@rock@drink@low@female_a@average@base", "base")),
    ("stand rock drink low male a", C("ambient@scenarios@stand@dance@rock@drink@low@male_a@average@base", "base")),
    ("stand rock drink max female a", C("ambient@scenarios@stand@dance@rock@drink@max@female_a@average@base", "base")),
    ("stand rock drink max male a", C("ambient@scenarios@stand@dance@rock@drink@max@male_a@average@base", "base")),
    ("stand rock drink med female a", C("ambient@scenarios@stand@dance@rock@drink@med@female_a@average@base", "base")),
    ("stand rock drink med male a", C("ambient@scenarios@stand@dance@rock@drink@med@male_a@average@base", "base")),
    ("stand rock high female a", C("ambient@scenarios@stand@dance@rock@high@female_a@average@base", "base")),
    ("stand rock high male a", C("ambient@scenarios@stand@dance@rock@high@male_a@average@base", "base")),
    ("stand rock low female a", C("ambient@scenarios@stand@dance@rock@low@female_a@average@base", "base")),
    ("stand rock low male a", C("ambient@scenarios@stand@dance@rock@low@male_a@average@base", "base")),
    ("stand rock max female a", C("ambient@scenarios@stand@dance@rock@max@female_a@average@base", "base")),
    ("stand rock max male a", C("ambient@scenarios@stand@dance@rock@max@male_a@average@base", "base")),
    ("stand rock med female a", C("ambient@scenarios@stand@dance@rock@med@female_a@average@base", "base")),
    ("stand rock med male a", C("ambient@scenarios@stand@dance@rock@med@male_a@average@base", "base")),
    ("stand rock sexy high female a", C("ambient@scenarios@stand@dance@rock@sexy@high@female_a@average@base", "base")),
    ("stand rock sexy high male a", C("ambient@scenarios@stand@dance@rock@sexy@high@male_a@average@base", "base")),
    ("stand rock sexy low female a", C("ambient@scenarios@stand@dance@rock@sexy@low@female_a@average@base", "base")),
    ("stand rock sexy low male a", C("ambient@scenarios@stand@dance@rock@sexy@low@male_a@average@base", "base")),
    ("stand rock sexy max female a", C("ambient@scenarios@stand@dance@rock@sexy@max@female_a@average@base", "base")),
    ("stand rock sexy max male a", C("ambient@scenarios@stand@dance@rock@sexy@max@male_a@average@base", "base")),
    ("stand rock sexy med female a", C("ambient@scenarios@stand@dance@rock@sexy@med@female_a@average@base", "base")),
    ("stand rock sexy med male a", C("ambient@scenarios@stand@dance@rock@sexy@med@male_a@average@base", "base")),
    ("stand sexy waiting dancer female a", C("ambient@scenarios@stand@dance@sexy@waiting@dancer@female_a@average@base", "base")),
    ("stand sexy waiting dancer female b", C("ambient@scenarios@stand@dance@sexy@waiting@dancer@female_b@average@base", "base")),
    ("stand sexy waiting dancer female c", C("ambient@scenarios@stand@dance@sexy@waiting@dancer@female_c@average@base", "base")),
    ("stand techno cringe high male a", C("ambient@scenarios@stand@dance@techno@cringe@high@male_a@average@base", "base")),
    ("stand techno cringe max male a", C("ambient@scenarios@stand@dance@techno@cringe@max@male_a@average@base", "base")),
    ("stand techno cringe med male a", C("ambient@scenarios@stand@dance@techno@cringe@med@male_a@average@base", "base")),
    ("stand techno handsinair high female a", C("ambient@scenarios@stand@dance@techno@handsinair@high@female_a@average@base", "base")),
    ("stand techno handsinair high male a", C("ambient@scenarios@stand@dance@techno@handsinair@high@male_a@average@base", "base")),
    ("stand techno handsinair low female a", C("ambient@scenarios@stand@dance@techno@handsinair@low@female_a@average@base", "base")),
    ("stand techno handsinair low male a", C("ambient@scenarios@stand@dance@techno@handsinair@low@male_a@average@base", "base")),
    ("stand techno handsinair max female a", C("ambient@scenarios@stand@dance@techno@handsinair@max@female_a@average@base", "base")),
    ("stand techno handsinair max male a", C("ambient@scenarios@stand@dance@techno@handsinair@max@male_a@average@base", "base")),
    ("stand techno handsinair med female a", C("ambient@scenarios@stand@dance@techno@handsinair@med@female_a@average@base", "base")),
    ("stand techno handsinair med male a", C("ambient@scenarios@stand@dance@techno@handsinair@med@male_a@average@base", "base")),
    ("stand techno high female a", C("ambient@scenarios@stand@dance@techno@high@female_a@average@base", "base")),
    ("stand techno high male a", C("ambient@scenarios@stand@dance@techno@high@male_a@average@base", "base")),
    ("stand techno low female a", C("ambient@scenarios@stand@dance@techno@low@female_a@average@base", "base")),
    ("stand techno low male a", C("ambient@scenarios@stand@dance@techno@low@male_a@average@base", "base")),
    ("stand techno max female a", C("ambient@scenarios@stand@dance@techno@max@female_a@average@base", "base")),
    ("stand techno max male a", C("ambient@scenarios@stand@dance@techno@max@male_a@average@base", "base")),
    ("stand techno med female a", C("ambient@scenarios@stand@dance@techno@med@female_a@average@base", "base")),
    ("stand techno med male a", C("ambient@scenarios@stand@dance@techno@med@male_a@average@base", "base")),
    ("stand techno sexy high female a", C("ambient@scenarios@stand@dance@techno@sexy@high@female_a@average@base", "base")),
    ("stand techno sexy low female a", C("ambient@scenarios@stand@dance@techno@sexy@low@female_a@average@base", "base")),
    ("stand techno sexy low male a", C("ambient@scenarios@stand@dance@techno@sexy@low@male_a@average@base", "base")),
    ("stand techno sexy max female a", C("ambient@scenarios@stand@dance@techno@sexy@max@female_a@average@base", "base")),
    ("stand techno sexy med female a", C("ambient@scenarios@stand@dance@techno@sexy@med@female_a@average@base", "base")),
];
