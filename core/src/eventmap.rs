// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Which events launch which program. A content definition names the event it launches by the
//! hash of the event's name (eventlaunch.rs, DEF_SCRIPT). For most events that name is the
//! program's own. This table holds the rest: events whose name is a variant of the program's
//! ("<program><gang>", "ie<program>", a place) or could not be worked out and is kept as its hash.
//! Each row was tied to its program by the name, by the program a forced start was seen to run
//! (mod-src\EVENTS.md, round 15), or by the cooldown the definitions share with the program.

/// (program, event names, event name hashes with no known name).
pub(crate) const LINKS: &[(&str, &[&str], &[u32])] = &[
    ("abandonedresearchoutpost", &["pageabandonedresearchoutpost"], &[]),
    ("atmmugging", &["atmmuggingemergent"], &[]),
    ("bankrobberygetaway", &["bankrobberygetawayamateur"], &[0x9e1a98aa]),
    ("basketballchallengedowntown", &["gfa1b_basketballchallengedowntown"], &[]),
    ("blockingvehiclegang", &["ieblockingvehiclegang"], &[]),
    ("carcrash", &["carcrashtrapped"], &[0x1c1053aa]),
    ("carjackingfightback", &["carjackingfightbackhypedup", "carjackingfightbackbiggun", "carjackingfightbackbreakdown"], &[]),
    ("coppatdown", &["coppatdownplanted", "coppatdownsan4san"], &[0x596d3ae4]),
    ("copscatter", &["copscatters4s", "copscatterptt"], &[]),
    ("drivebyplayer", &["drivebyplayersan4san", "drivebyplayerkolt"], &[]),
    ("emergentmeleeexpert", &["ieemergentmeleeexpert"], &[]),
    ("emergentmeleeexpertsparring", &["ieemergentmeleeexpertsparring"], &[]),
    ("gangcarfollow", &["physique_gangcarfollow"], &[]),
    ("hauntedfreeway", &[], &[0x17c58b1e, 0x2a17b397]),
    ("hopoutambush", &["hopoutambushkingfishers", "hopoutambushsan4san", "hopoutambushkolt"], &[]),
    ("mistakenvalet", &["mistakenvaletreturn"], &[]),
    ("mkultradrugtrip", &["pod6mkultradrugtrip"], &[]),
    ("motelcreepinteractions", &["motelcreepinteractionswindow"], &[]),
    ("motelcreepinteractionstrash", &["motelcreepinteractionstrashbipedbounds"], &[]),
    ("nervousclerk", &["nervousclerk_transitioning"], &[]),
    ("pianist", &["pianistvar0"], &[]),
    ("pilotcar", &["disgoodpilotcar"], &[]),
    ("planesmuggling", &["planesmugglingkingfishers", "planesmugglingkolt"], &[]),
    ("playervehiclecarjacking", &["playervehiclecarjackingemergent"], &[]),
    ("quickquestiongangwarning", &[], &[0x12952878, 0x29a894d5]),
    ("roguedeputyemergent", &["roguedeputyemergentcop"], &[]),
    ("runawaycow", &[], &[0x4b957bc9]),
    ("swampwitchpreacher", &["swampwitchpreacherrantend"], &[]),
    ("swatraid", &["swatraidapartment"], &[]),
    ("ufoabductionescapeufo", &[], &[0x8eba647f]),
    ("ufoseeker", &["ieufoseeker"], &[]),
    ("vanloadrobbery", &["vanloadrobberycriminal"], &[]),
    ("vehiclehitsquad", &["vehiclehitsquadkolt", "vehiclehitsquadkingfishers"], &[]),
    ("vehicleinfluencer", &["offmid01vehicleinfluencer"], &[]),
    ("yardsale", &[], &[0xbb9599e4, 0xc052c159]),
    ("0xE236ABC5", &[], &[0x112c35f8, 0xc101e0d8]),
];

/// The events of program `hash` that are not named like the program: hashes of their names.
pub(crate) fn ids(hash: u32) -> Vec<u32> {
    LINKS.iter().filter(|l| crate::events::program_hash(l.0) == hash).flat_map(|l| l.1.iter().map(|n| crate::events::joaat(n)).chain(l.2.iter().copied())).collect()
}

/// The program an event belongs to, when the table knows it.
pub(crate) fn program_of(event: u32) -> Option<&'static str> {
    LINKS.iter().find(|l| l.1.iter().any(|n| crate::events::joaat(n) == event) || l.2.contains(&event)).map(|l| l.0)
}
