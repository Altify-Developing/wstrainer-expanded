// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Which events launch which program. A content definition names the event it launches by the
//! hash of the event's name (eventlaunch.rs, DEF_SCRIPT). For most events that name is the
//! program's own. This table holds the rest: events whose name is a variant of the program's
//! ("<program><gang>", "ie<program>", a place) or could not be worked out and is kept as its hash.
//! Each row was tied to its program by the name, by the program a forced start was seen to run
//! (mod-src\EVENTS.md, rounds 15 and 16), or by the cooldown the definitions share with the program.
//!
//! The rows are in eventmap_table.rs. A build may carry that table empty: then no event is tied by
//! a name unlike its program's, every definition is found by the other readings (its name, a
//! cooldown id, a component value, eventlaunch.rs `how`) and the event commands say so (`note`).

pub(crate) use crate::eventmap_table::LINKS;

/// Said where the table would have tied an event and it is empty in this build.
pub(crate) const NO_TABLE: &str = "no event table in this build: an event named unlike its program is found by its name, cooldown id or a component instead";

/// Whether this build carries the table.
pub(crate) fn loaded() -> bool {
    !LINKS.is_empty()
}

/// "; " and NO_TABLE when the table is empty, else nothing: appended to replies that found less
/// than they could have with it.
pub(crate) fn note() -> String {
    if loaded() { String::new() } else { format!("; {NO_TABLE}") }
}

/// The events of program `hash` that are not named like the program: hashes of their names.
pub(crate) fn ids(hash: u32) -> Vec<u32> {
    ids_in(LINKS, hash)
}

/// `ids` over the given rows.
pub(crate) fn ids_in(links: &[(&str, &[&str], &[u32])], hash: u32) -> Vec<u32> {
    links.iter().filter(|l| crate::randevents::program_hash(l.0) == hash).flat_map(|l| l.1.iter().map(|n| crate::randevents::joaat(n)).chain(l.2.iter().copied())).collect()
}

/// The program an event belongs to, when the table knows it.
pub(crate) fn program_of(event: u32) -> Option<&'static str> {
    program_in(LINKS, event)
}

/// `program_of` over the given rows.
pub(crate) fn program_in<'a>(links: &[(&'a str, &[&str], &[u32])], event: u32) -> Option<&'a str> {
    links.iter().find(|l| l.1.iter().any(|n| crate::randevents::joaat(n) == event) || l.2.contains(&event)).map(|l| l.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_table_ties_nothing_and_says_so() {
        let h = crate::randevents::program_hash("atmmugging");
        assert!(ids_in(&[], h).is_empty());
        assert_eq!(program_in(&[], crate::randevents::joaat("atmmuggingemergent")), None);
        // the note is there exactly when this build has no rows
        assert_eq!(note().is_empty(), loaded());
        if !loaded() {
            assert!(ids(h).is_empty());
            assert!(note().contains("no event table"), "{}", note());
        }
    }

    #[test]
    fn rows_tie_named_and_hashed_events_to_their_program() {
        let rows: &[(&str, &[&str], &[u32])] = &[("atmmugging", &["atmmuggingemergent"], &[0x1234]), ("0xE236ABC5", &[], &[0x112c35f8])];
        let h = crate::randevents::program_hash("atmmugging");
        assert_eq!(ids_in(rows, h), [crate::randevents::joaat("atmmuggingemergent"), 0x1234]);
        assert_eq!(ids_in(rows, 0xE236_ABC5), [0x112c35f8]);
        assert_eq!(program_in(rows, 0x1234), Some("atmmugging"));
        assert_eq!(program_in(rows, 0x5678), None);
    }
}
