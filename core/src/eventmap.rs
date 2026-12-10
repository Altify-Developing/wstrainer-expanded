// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Which events launch which program. A content definition names the event it launches by the
//! hash of the event's name (eventlaunch.rs, DEF_SCRIPT). For most events that name is the
//! program's own. This table holds the rest: events whose name is a variant of the program's
//! ("<program><gang>", "ie<program>", a place) or could not be worked out and is kept as its hash.
//! Each row was tied to its program by the name, by the program a forced start was seen to run
//! (mod-src\EVENTS.md, rounds 15 and 16), or by the cooldown the definitions share with the program.

/// (program, event names, event name hashes with no known name).
pub(crate) const LINKS: &[(&str, &[&str], &[u32])] = &[
    ("abandonedresearchoutpost", &["pageabandonedresearchoutpost"], &[]),
    ("atmmugging", &["atmmuggingemergent"], &[]),
    ("bankrobberygetaway", &["bankrobberygetawayamateur"], &[0x9e1a98aa]),
    ("basketballchallengedowntown", &["gfa1b_basketballchallengedowntown"], &[]),
    ("beachlifeguardlivestreaming", &[], &[0x400bc346, 0xa90043eb, 0x8d356140]),
    ("beachlifeguardsleepingonjob", &[], &[0x8293091c]),
    ("bikinirobbergolfcart", &[], &[0x5ca2c6c5]),
    ("blockingvehiclegang", &["ieblockingvehiclegang"], &[]),
    ("bridgejumpers", &[], &[0xa8e09873]),
    ("carcrash", &["carcrashtrapped"], &[0x1c1053aa]),
    ("carjackingfightback", &["carjackingfightbackhypedup", "carjackingfightbackbiggun", "carjackingfightbackbreakdown"], &[]),
    ("conveniencestorerobbery_aggressive", &[], &[0xccdfcfc7]),
    ("conveniencestorerobberyfleeingrobber", &[], &[0xcf2253e6]),
    ("coppatdown", &["coppatdownplanted", "coppatdownsan4san"], &[0x596d3ae4]),
    ("copscatter", &["copscatters4s", "copscatterptt"], &[]),
    ("drivebyplayer", &["drivebyplayersan4san", "drivebyplayerkolt"], &[]),
    ("drivethrumeltdown", &[], &[0x12f536f7]),
    ("drunkthiefbeergrab", &[], &[0x6e45da2d]),
    ("emergentmeleeexpert", &["ieemergentmeleeexpert"], &[]),
    ("emergentmeleeexpertsparring", &["ieemergentmeleeexpertsparring"], &[]),
    ("fightchallenge", &[], &[0xb30f6257, 0xe096bd65]),
    ("freewayprotests", &[], &[0xde679878]),
    ("gangcarfollow", &["physique_gangcarfollow"], &[]),
    ("hauntedfreeway", &[], &[0x17c58b1e, 0x2a17b397]),
    ("hopoutambush", &["hopoutambushkingfishers", "hopoutambushsan4san", "hopoutambushkolt"], &[]),
    ("hopoutattack_san4san", &[], &[0x2a8a7df4]),
    ("mistakenvalet", &["mistakenvaletreturn"], &[]),
    ("mkultradrugtrip", &["pod6mkultradrugtrip"], &[]),
    ("motelcreepinteractions", &["motelcreepinteractionswindow"], &[]),
    ("motelcreepinteractionstrash", &["motelcreepinteractionstrashbipedbounds"], &[]),
    ("nakedjohn", &[], &[0x9b138613]),
    ("nervousclerk", &["nervousclerk_transitioning"], &[]),
    ("pianist", &["pianistvar0"], &[]),
    ("pilotcar", &["disgoodpilotcar"], &[]),
    ("planesmuggling", &["planesmugglingkingfishers", "planesmugglingkolt"], &[]),
    ("playervehiclecarjacking", &["playervehiclecarjackingemergent"], &[0x8b1609a8]),
    ("quickquestiongangwarning", &[], &[0x12952878, 0x29a894d5]),
    ("roguedeputyemergent", &["roguedeputyemergentcop"], &[]),
    ("runawaycow", &[], &[0x4b957bc9]),
    ("stuntinfluencer", &[], &[0xecbfcc6d]),
    ("swampskunkroadcrossings", &[], &[0x64636ecb]),
    ("swampwitchpreacher", &["swampwitchpreacherrantend"], &[]),
    ("swatraid", &["swatraidapartment"], &[]),
    ("targetpracticefriendlyfire", &[], &[0x319a0c4a]),
    ("targetpracticerednecks", &[], &[0xffcea8b4]),
    ("ufoabductionabandonedcar", &[], &[0x5dd52079]),
    ("ufoabductionescapeufo", &[], &[0x8eba647f]),
    ("ufoseeker", &["ieufoseeker"], &[]),
    ("vanloadrobbery", &["vanloadrobberycriminal"], &[]),
    ("vehiclehitsquad", &["vehiclehitsquadkolt", "vehiclehitsquadkingfishers"], &[]),
    ("vehicleinfluencer", &["offmid01vehicleinfluencer"], &[]),
    ("yardsale", &[], &[0xbb9599e4, 0xc052c159]),
    ("0x1E17F5A3", &[], &[0x0611a2df]),
    ("0x28497506", &[], &[0x0926e24f]),
    ("0x95A73DEB", &[], &[0xc4492550]),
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
