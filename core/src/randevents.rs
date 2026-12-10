// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! World > Random events: start one of the game's ambient / emergent event programs on demand,
//! stop what we started. EXPERIMENTAL. The request returns an async task that must be pinned and
//! polled (see request_and_start); dropping it was why no event program ever loaded.
//!
//! The game launches every script program through one helper in the shared library
//! (program 0x08D17348, func_74470A then func_4B6DD1 / Method_12 of type_CD10FB42B0891F79):
//!   1. `_0xC1D326E309B1F532(hash, cancelToken, typeof(type_4EA3FF3F5A0CAF96).TypeHandle)`
//!      requests the program and returns an awaitable (we do not await it, we poll instead);
//!   2. `START_NEW_SCRIPT_WITH_NAME_HASH(hash, args, stack, flags)` runs it (kind 0 of the
//!      launch descriptor Cells3 {kind, hash, stack}); kind 1 uses `_START_NEW_SCRIPT_WITH_ARGS`;
//!   3. `SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED`.
//! No event program hash is pushed by any other script: the event programs are chosen from data
//! (world points / script areas in the map data), not from a script table, so we start them by
//! name hash here. Most event scripts place themselves around the player (they read the player's
//! position at start). Some hold fixed world points in their code; those points are not shipped
//! here (nothing from the game's files goes into this repository): they are read at runtime from
//! `eventspots.txt` beside worldsmith.log, one line per program, `program x y z [x y z ...]`,
//! built outside the repository from the decompiled scripts. With a spot known, the menu can
//! teleport there (each press goes to the next spot) or teleport and then start the event.
//! Location needs the scripts make plain (freeway, water, your own car) are tagged in NEEDS.
//!
//! Auto: every N real minutes, start one random event that needs no special place.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::scriptthread::{self as st, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const REQUEST_SCRIPT_ASYNC: u64 = 0xC1D3_26E3_09B1_F532;
const HAS_SCRIPT_WITH_NAME_HASH_LOADED: u64 = 0xBB37_C9E0_E033_A2A5;
const START_NEW_SCRIPT_WITH_NAME_HASH: u64 = 0x5ACC_C56D_14E3_983C;
const SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED: u64 = 0x9837_C9E1_AF8D_C5EA;
const DOES_SCRIPT_WITH_NAME_HASH_EXIST: u64 = 0x609D_7D7B_5CB1_768B;
const IS_THREAD_ACTIVE: u64 = 0x2705_9BE8_B916_51C9;
const TERMINATE_THREAD: u64 = 0xBF15_E5AD_7812_AD51;
/// The type handle the shared launcher passes to the request (type_4EA3FF3F5A0CAF96).
const REQUEST_TYPE: u64 = 0x4EA3_FF3F_5A0C_AF96;
/// START's third argument is not a stack size: the thread init (rva 0x03DEBBD0) looks it up as the
/// NAME HASH of an entry in the program's entry table (header 0x100, count 0xC8, rows {name, offset,
/// takes-args}) and requires takes-args == (args given). Live, 356 of 377 resident programs have the
/// entry {0, .., 0}: `main` with no args. So 0, with null args. 3650/4096/8192 matched no entry and
/// every START returned 0. (Name kept: the menu/eventcmd value overrides the entry name.)
const DEFAULT_STACK: u64 = 0;

pub(crate) const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        let c = if b[i] >= b'A' && b[i] <= b'Z' { b[i] + 32 } else { b[i] };
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// (friendly name, program). Robberies live in robbery.rs (Story > Robberies) and are left out.
/// Programs 0x60 on are from EVENTS-ALL.md: interactive events (ie_ dialogue), ambient characters, discoverables.
/// Unnamed programs are given as "0x<hash>" (no name cracked).
pub const EVENTS: [(&str, &str); 218] = [
    ("Street race challenger (green car, freeway)", "freewaychallenge"),
    ("Street racer meet", "streetracermeet"),
    ("Freeway chase", "freewaychase"),
    ("Street fight challenge", "fightchallenge"),
    ("Basketball challenge (downtown)", "basketballchallengedowntown"),
    ("Drone race", "dronerace"),
    ("Vehicle racing", "vehicleracing"),
    ("Car crash", "carcrash"),
    ("Car bomb", "carbomb"),
    ("Highway heist accident", "highwayheistaccident"),
    ("Emergency landing", "emergencylanding"),
    ("Emergency landing (Kolt)", "emergencylandingkolt"),
    ("Boat disaster", "boatdisaster"),
    ("Stalled watercraft", "stalledwatercraft"),
    ("Stuck vehicle", "stuckvehicle"),
    ("Pilot car", "pilotcar"),
    ("Hunting accident", "huntingaccident"),
    ("Bridge jumpers", "bridgejumpers"),
    ("Runaway cow", "runawaycow"),
    ("Visit the cow", "visitcow"),
    ("Dog thief", "dogthief"),
    ("Watercraft dog", "watercraftdog"),
    ("Feral pet house", "feralpethouse"),
    ("Mugging (mobility scooter)", "muggingmobilityscooter"),
    ("Alley ambush", "alleyambush"),
    ("Drive-by (AI)", "drivebyai"),
    ("Drive-by on you", "drivebyplayer"),
    ("Vehicle hit squad", "vehiclehitsquad"),
    ("Carjacking fight back", "carjackingfightback"),
    ("Carjacking cat", "carjackingcat"),
    ("Your car gets carjacked", "playervehiclecarjacking"),
    ("Gang escape", "gangescape"),
    ("Gang execution", "gangexecution"),
    ("Gang car following you", "gangcarfollow"),
    ("Gang initiation", "ganginitiation"),
    ("Cop pat-down", "coppatdown"),
    ("Cops scatter", "copscatter"),
    ("Rogue deputy", "roguedeputyemergent"),
    ("SWAT raid", "swatraid"),
    ("Sniper target", "emergentsnipertarget"),
    ("Gun owner", "emergentgunowner"),
    ("Senior vigilante", "seniorvigilante"),
    ("Killer Karen confrontation", "killerkarenconfrontation"),
    ("Busybody neighbour", "busybodyneighbournemesis"),
    ("Gas pump confrontation", "gasfillupconfrontation"),
    ("Drive-thru meltdown", "drivethrumeltdown"),
    ("Nervous clerk", "nervousclerk"),
    ("Cashier quits", "cashierquits"),
    ("Cashier selfie", "cashierselfie"),
    ("Busted cheater", "bustedcheater"),
    ("Separated couple", "separatedcouple"),
    ("Naked John", "nakedjohn"),
    ("Tourist photo", "touristphoto"),
    ("Dumpster ped", "dumpsterped"),
    ("Creepy clown (elevator)", "creepyclownelevator"),
    ("Freeway protests", "freewayprotests"),
    ("Yard sale", "yardsale"),
    ("Bulletproof demonstration", "bulletproofdemonstration"),
    ("UFO seeker", "ufoseeker"),
    ("Haunted freeway", "hauntedfreeway"),
    ("ATV speeders stunt", "atvspeedersstunt4x4"),
    ("Bangs on your window", "bangsonwindow"),
    ("Bank robbery getaway", "bankrobberygetaway"),
    ("Bank robbery getaway (amateur crew)", "bankrobberygetawayamateurcrew"),
    ("Beach influencer", "beachinfluencer"),
    ("Lifeguard livestreaming", "beachlifeguardlivestreaming"),
    ("Lifeguard private rave", "beachlifeguardprivaterave"),
    ("Lifeguard asleep on the job", "beachlifeguardsleepingonjob"),
    ("Bikini robber (golf cart)", "bikinirobbergolfcart"),
    ("Gang blocking the road", "blockingvehiclegang"),
    ("Broken-down racer", "brokendowncarracer"),
    ("Carjacking (advanced)", "carjackingadvancedai"),
    ("Car thief fails", "carthieffail"),
    ("Car thief in your trunk", "carthiefplayervehicletrunk"),
    ("Cashier cooperates", "cashiercooperates"),
    ("Store robbery (aggressive)", "conveniencestorerobbery_aggressive"),
    ("Store robbery (banana)", "conveniencestorerobbery_banana"),
    ("Store robbery (strung out)", "conveniencestorerobbery_strungout"),
    ("Store robber fleeing", "conveniencestorerobberyfleeingrobber"),
    ("Couch loader", "couchloader"),
    ("Criminal fail", "criminalfail"),
    ("Seaplane import", "criminalseaplaneimport"),
    ("Crypto nut", "cryptonut"),
    ("Crypto nut (authored)", "cryptonutauthored"),
    ("Dirty cop shakedown (cash)", "dirtycopshakedownfoundcash"),
    ("Dirty cop shakedown (drugs)", "dirtycopshakedownfounddrugs"),
    ("Drunk thief beer grab", "drunkthiefbeergrab"),
    ("DUI test (drag queen)", "duisobrietytestdragqueen"),
    ("DUI test (rich girl)", "duisobrietytestrichgirl"),
    ("DUI tractor", "duitractor"),
    ("Emergency landing crash site", "emergencylandingcrashsite"),
    ("Emergency landing crash site (Kolt)", "emergencylandingkoltcrashsite"),
    ("Emergency vehicle drug lab", "emergencyvehicledruglab"),
    ("Melee expert", "emergentmeleeexpert"),
    ("Melee expert sparring", "emergentmeleeexpertsparring"),
    ("Mobility scooter race", "emergentmobilityscooterrace"),
    ("Slap-off", "emergentslapoff"),
    ("Escape time", "escapetime"),
    ("Farmhouse emergency", "farmhouseemergency"),
    ("Farmhouse emergency (return)", "farmhouseemergencyreturn"),
    ("Window toss", "finalchapterwindowtoss"),
    ("Gas fill-up", "gasfillup"),
    ("Gun nut", "gunnut"),
    ("Haunted freeway (back seat)", "hauntedfreewaybackseathaunting"),
    ("Haunted freeway (car fire)", "hauntedfreewaycarfire"),
    ("Haunted freeway (trunk)", "hauntedfreewaytrunkhaunting"),
    ("Haunted warehouse", "hauntedwarehouse"),
    ("Haunted warehouse (return)", "hauntedwarehousereturn"),
    ("High cashier", "highcashier"),
    ("High-tech fishing", "hightechfishing"),
    ("Hop-out ambush", "hopoutambush"),
    ("Hop-out attack (Kingfishers)", "hopoutattack_kingfishers"),
    ("Hop-out attack (San4San)", "hopoutattack_san4san"),
    ("Hotel rager", "hotelrager"),
    ("Car crash, trapped in fire", "iecarcrashtrappedinfire"),
    ("Kingfishers stilt house", "kingfishersstilthouse"),
    ("Lifeguard tower", "lifeguardtower"),
    ("M7 torture warehouse", "m7torturewarehouse"),
    ("Mistaken valet", "mistakenvalet"),
    ("Mistaken valet (return)", "mistakenvaletreturnvisit"),
    ("Drunk thief mugs you", "muggingplayerdrunkthief"),
    ("Murder island", "murderisland"),
    ("Murder island (tranquilizer)", "murderislandtranq"),
    ("Non-interactive scenes (authored)", "nieauthored"),
    ("Night-time unloading", "nighttimeunloading"),
    ("No drunk passengers", "nodrunkpassengers"),
    ("Overpass idiots", "overpassidiots"),
    ("Panther chase workout", "pantherchaseworkout"),
    ("Passed out hungover", "passedouthungover"),
    ("Plane smuggling", "planesmuggling"),
    ("Plane smuggling double-cross", "planesmugglingdoublecross"),
    ("Police chopper hunt", "policechopperhunt"),
    ("Prison acquaintance", "prisonacquaintance"),
    ("Quick question: cigarette trick", "quickquestioncigarettetrick"),
    ("Quick question: flirt (club)", "quickquestionflirtclub"),
    ("Quick question: flirt (gym)", "quickquestionflirtgym"),
    ("Quick question: flirt (Lucia)", "quickquestionflirtlucia"),
    ("Quick question: gang warning", "quickquestiongangwarning"),
    ("Quick question: money for advice", "quickquestionmoneyforadvice"),
    ("Quick question: party girl", "quickquestionpartygirl"),
    ("Quick question: street interview", "quickquestionstreetinterview"),
    ("Sahara delivery", "saharadelivery"),
    ("Sex robots", "sexrobots"),
    ("Stalked hiker", "stalkedhiker"),
    ("Stunt influencer", "stuntinfluencer"),
    ("Swamp skunk road crossing", "swampskunkroadcrossings"),
    ("SWAT raid (garage)", "swatraidgarage"),
    ("Target practice (friendly fire)", "targetpracticefriendlyfire"),
    ("Target practice (rednecks)", "targetpracticerednecks"),
    ("Tied up in bed", "tiedupinbed"),
    ("Python in the trunk", "trunkopenpython"),
    ("UFO abduction (abandoned car)", "ufoabductionabandonedcar"),
    ("UFO abduction (escape)", "ufoabductionescapeufo"),
    ("UFO seeker (home)", "ufoseekerhome"),
    ("Van load robbery (final chapter)", "vanloadrobberyfinalchapter"),
    ("Van load robbery (mother and daughter)", "vanloadrobberymotherdaughter"),
    ("Vehicle influencer", "vehicleinfluencer"),
    ("VR sex session", "vrsexsession"),
    ("Event 0x1E17F5A3", "0x1E17F5A3"),
    ("Event 0x28497506", "0x28497506"),
    ("Event 0x3460D0EC", "0x3460D0EC"),
    ("Event 0x4558298E", "0x4558298E"),
    ("Event 0x5A4D41DC", "0x5A4D41DC"),
    ("Event 0x9433744A", "0x9433744A"),
    ("Event 0x95A73DEB", "0x95A73DEB"),
    ("Event 0x97B68A88", "0x97B68A88"),
    ("Event 0xB90C3361", "0xB90C3361"),
    ("Event 0xCB3C169B", "0xCB3C169B"),
    ("Event 0xCEACCD56", "0xCEACCD56"),
    ("Event 0xCF622C02", "0xCF622C02"),
    ("Event 0xE236ABC5", "0xE236ABC5"),
    ("Event 0xF6983B24", "0xF6983B24"),
    ("Event 0xF826E688", "0xF826E688"),
    ("Addict trailer", "addicttrailerinteractions"),
    ("Busybody neighbour: rum", "busybodyneighbourcollectrum"),
    ("Busybody neighbour: scooter", "busybodyneighbourcollectscooter"),
    ("Busybody neighbour: shopping", "busybodyneighbourshoppingtask"),
    ("Gangster holdout (coffee store)", "gangsterholdoutcoffeestore"),
    ("Gangster holdout rant", "gangsterholdoutrant"),
    ("Gangster holdout recruited", "gangsterholdoutrecruited"),
    ("Hammer lady (balcony)", "hammerladybalconyconfront"),
    ("Hammer lady (threat)", "hammerladyhammerthreat"),
    ("Hammer lady (car attack)", "hammerladyvehicleattack"),
    ("Hollow Earther sinkhole", "hollowearthersinkhole"),
    ("Iguana lady drinking", "iguanaladydrinking"),
    ("Motel creep", "motelcreepinteractions"),
    ("Motel creep (animal)", "motelcreepinteractionsanimal"),
    ("Motel creep (trash)", "motelcreepinteractionstrash"),
    ("Pianist", "pianist"),
    ("Spirit medium preacher", "spiritmediumpreacher"),
    ("Swamp witch preacher", "swampwitchpreacher"),
    ("Event 0x9C752A65", "0x9C752A65"),
    ("Abandoned research outpost", "abandonedresearchoutpost"),
    ("Backyard wrestling fight", "backyardwrestlingringfight"),
    ("Big house storage unit", "bighousestorageunit"),
    ("Black cat mystery", "blackcatmystery"),
    ("Circles of Hell drug trip", "circlesofhelldrugtrip"),
    ("Circles of Hell house", "circlesofhellhouse"),
    ("Lobster shack mystery", "drugislandmysterylobstershack"),
    ("Emerald Springs hut", "emeraldspringshut"),
    ("Abandoned van", "foundabandonedvan"),
    ("Hollow Earth convention", "hollowearthconvention"),
    ("Logging site drug trip", "loggingsitedrugtrip"),
    ("Merman on the beach", "mermanonthebeach"),
    ("MK-Ultra drug trip", "mkultradrugtrip"),
    ("Motel drug drop", "moteldrugsdrop"),
    ("Motel Salton", "motelsalton"),
    ("Non-interactive scenes (emergent)", "nieemergent"),
    ("Old folks home beach lady", "oldfolkshomemysterybeachlady"),
    ("Prison tunnel", "prisontunnel"),
    ("Psychic", "psychic"),
    ("Tower influencer", "towerinfluencer"),
    ("Voice in the field", "voiceinfield"),
    ("Voice in the storm drain", "voiceinstormdrain"),
    ("Weed cannon", "weedcannon"),
    ("Event 0x3696363D", "0x3696363D"),
    ("Event 0xC4B4AF16", "0xC4B4AF16"),
    ("Event 0xE15A8196", "0xE15A8196"),
];

/// Where an event needs you, from its script (programs not listed start around you).
pub const NEEDS: [(&str, &str); 17] = [
    ("freewaychallenge", "freeway"),
    ("freewaychase", "freeway"),
    ("freewayprotests", "freeway"),
    ("hauntedfreeway", "freeway"),
    ("highwayheistaccident", "freeway"),
    ("boatdisaster", "water"),
    ("stalledwatercraft", "water"),
    ("watercraftdog", "water"),
    ("playervehiclecarjacking", "in your car"),
    ("carthiefplayervehicletrunk", "in your car"),
    ("criminalseaplaneimport", "water"),
    ("hauntedfreewaybackseathaunting", "freeway"),
    ("hauntedfreewaycarfire", "freeway"),
    ("hauntedfreewaytrunkhaunting", "freeway"),
    ("hightechfishing", "water"),
    ("overpassidiots", "freeway"),
    ("0xF6983B24", "in your car"),
];

pub fn need(i: usize) -> Option<&'static str> {
    NEEDS.iter().find(|n| n.0 == EVENTS[i].1).map(|n| n.1)
}

/// Moved from 3400 (room for 200 ids ended at combat) when the list grew past 195 events.
pub const BASE: usize = 6000;
pub const STOP: usize = BASE;
pub const AUTO: usize = BASE + 1;
pub const PRESS: usize = BASE + 2;
pub const RANDOM: usize = BASE + 3;
pub const SPOTS: usize = BASE + 4;
pub const FIRST: usize = BASE + 5;
pub const END: usize = FIRST + EVENTS.len();
pub const IDS: [usize; 5 + EVENTS.len()] = {
    let mut a = [0; 5 + EVENTS.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

/// Auto random event: minutes between starts, 0 off.
static AUTO_MIN: AtomicU64 = AtomicU64::new(0);
const AUTOS: [u64; 7] = [0, 2, 5, 10, 15, 30, 60];
static AUTO_LAST: AtomicU64 = AtomicU64::new(0);
/// What pressing an event row does: 0 start here, 1 teleport to its spot, 2 teleport then start.
static PRESS_I: AtomicUsize = AtomicUsize::new(0);
const PRESSES: usize = 3;

fn press_name(i: usize) -> &'static str {
    match i {
        0 => tr("start here"),
        1 => tr("teleport to event spot"),
        _ => tr("teleport, then start"),
    }
}

/// The place an event needs, for display.
fn need_name(w: &str) -> &'static str {
    match w {
        "freeway" => tr("freeway"),
        "water" => tr("water"),
        _ => tr("in your car"),
    }
}
/// Spots read from eventspots.txt: (program, points). None until first read.
static SPOT_LIST: Mutex<Option<Vec<(String, Vec<[f32; 3]>)>>> = Mutex::new(None);
/// (event, next spot) of the last spot press: each press on the same event goes to its next
/// point; another event starts at its first point.
static SPOT_NEXT: Mutex<(usize, usize)> = Mutex::new((usize::MAX, 0));

fn next_spot(i: usize, n: usize) -> usize {
    let mut s = SPOT_NEXT.lock().unwrap_or_else(|p| p.into_inner());
    let k = if s.0 == i { s.1 % n.max(1) } else { 0 };
    *s = (i, k + 1);
    k
}
static RNG: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn rand_below(n: usize) -> usize {
    let mut x = RNG.load(Ordering::Relaxed);
    if x == 0 {
        x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64 | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    RNG.store(x, Ordering::Relaxed);
    (x % n.max(1) as u64) as usize
}

/// `program x y z [x y z ...]` per line; `#` starts a comment. Unknown programs are skipped.
pub fn parse_spots(text: &str) -> Vec<(String, Vec<[f32; 3]>)> {
    let mut out = Vec::new();
    for l in text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()) {
        let mut w = l.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty());
        let Some(prog) = w.next().map(str::to_ascii_lowercase) else { continue };
        if !EVENTS.iter().any(|e| e.1 == prog) && crate::robbery::index(&prog).is_none() {
            continue;
        }
        let n: Vec<f32> = w.filter_map(|p| p.parse().ok()).collect();
        let pts: Vec<[f32; 3]> = n.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).filter(|p| p.iter().all(|v| v.is_finite()) && p[0].abs() <= 20000.0 && p[1].abs() <= 20000.0).collect();
        if !pts.is_empty() {
            out.push((prog, pts));
        }
    }
    out
}

/// (Re)reads eventspots.txt; returns how many programs have spots.
pub fn load_spots() -> usize {
    let text = crate::log::beside("eventspots.txt").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let v = parse_spots(&text);
    let n = v.len();
    *SPOT_LIST.lock().unwrap_or_else(|p| p.into_inner()) = Some(v);
    n
}

/// Spots of a program (events and robberies share the file).
pub fn spots(prog: &str) -> Vec<[f32; 3]> {
    let mut g = SPOT_LIST.lock().unwrap_or_else(|p| p.into_inner());
    if g.is_none() {
        drop(g);
        load_spots();
        g = SPOT_LIST.lock().unwrap_or_else(|p| p.into_inner());
    }
    g.as_ref().and_then(|v| v.iter().find(|s| s.0 == prog).map(|s| s.1.clone())).unwrap_or_default()
}

/// Teleport to the next known spot of event i.
pub fn to_spot(g: &Game, i: usize) -> Result<String, String> {
    let (name, prog) = EVENTS[i];
    let s = spots(prog);
    if s.is_empty() {
        return Err(format!("{name}: {}{}", tr("no spot known (eventspots.txt)"), need(i).map(|n| format!("; {}: {}", tr("needs"), need_name(n))).unwrap_or_default()));
    }
    let k = next_spot(i, s.len());
    remember_here(g);
    Ok(format!("{}; {}", crate::teleports::to_point(g, s[k], &format!("{name} {}", tr("spot {n} of {total}").replacen("{n}", &(k + 1).to_string(), 1).replacen("{total}", &s.len().to_string(), 1))), back_note()))
}

/// Where the player was before the first event teleport since the last `event back` (None:
/// no event has moved them).
static BACK: Mutex<Option<[f32; 3]>> = Mutex::new(None);

/// Before an event moves the player: keeps where they are, unless a place is kept already, so
/// several starts in a row go back to where the first one began.
pub(crate) fn remember_here(g: &Game) {
    if let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) {
        remember(p);
    }
}

fn remember(p: [f32; 3]) {
    if p.iter().all(|v| v.is_finite()) {
        BACK.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert(p);
    }
}

/// The reply text's pointer to `event back`, after every event teleport.
pub(crate) fn back_note() -> &'static str {
    tr("event back takes you back")
}

/// `event back`: to where the player was before the first event teleport, with the vehicle they
/// are in. The place is let go once there; a failed teleport keeps it for another try.
fn back(g: &Game, force: bool) -> String {
    if let Err(e) = mission_guard("event back", force) {
        return e;
    }
    let Some(p) = BACK.lock().unwrap_or_else(|p| p.into_inner()).take() else { return tr("no place to go back to: no event has moved you").into() };
    let out = crate::teleports::to_point(g, p, tr("where you were before the event"));
    if out == tr("teleport failed") || out == tr("no player") {
        remember(p);
    }
    out
}

/// The one mission check of every way an event is started or reached: menu rows, random and auto
/// starts, `event start`, `go`, `tp`, `tpstart`, `back`, a bare `event <name>` and spot visits.
/// Refused while a mission runs; `force` is the only way past it.
pub(crate) fn mission_guard(name: &str, force: bool) -> Result<(), String> {
    guard_with(crate::mission::running(), name, force)
}

fn guard_with(mission: bool, name: &str, force: bool) -> Result<(), String> {
    if mission && !force {
        return Err(tr("{name}: a mission is running, nothing done (add force as the last word to do it anyway)").replacen("{name}", name, 1));
    }
    Ok(())
}

/// A trailing `force` word: (the words before it, whether it was there).
fn split_force<'a, 'b>(w: &'a [&'b str]) -> (&'a [&'b str], bool) {
    match w.split_last() {
        Some((&"force", rest)) => (rest, true),
        _ => (w, false),
    }
}

/// Nothing, or only `force`, after a command's name.
fn is_force(w: &[&str]) -> bool {
    matches!(w, [] | ["force"])
}

/// `event tp` and the menu's spot press: the mission check, then the next spot.
fn tp(g: &Game, i: usize, force: bool) -> String {
    match mission_guard(EVENTS[i].0, force) {
        Ok(()) => to_spot(g, i).unwrap_or_else(|e| e),
        Err(e) => e,
    }
}

/// Starts event i off the calling thread; `wait` lets the world stream in after a teleport.
/// An event the game has places for is launched by the game itself at the nearest one (the
/// player is taken there when `travel`, else it has to be within AROUND metres); the others go
/// the old way, a plain program start that most event programs refuse.
fn start_bg(g: &Game, i: usize, wait: Duration, travel: bool) -> String {
    if let Err(e) = mission_guard(EVENTS[i].0, false) {
        return e;
    }
    let Some(c) = claim(hash(i)) else { return tr("{name} is already starting").replacen("{name}", EVENTS[i].0, 1) };
    let g = *g;
    let queued = crate::background(move || {
        let _c = c;
        if !wait.is_zero() && !crate::nap(wait) {
            return;
        }
        refresh_places(&g);
        let out = if places(i) != 0 { launch(&g, Some(i), EVENTS[i].1, program_hash(EVENTS[i].1), 0, false, (!travel).then_some(AROUND)) } else { start(&g, i, DEFAULT_STACK, false) };
        log!("events: {out}");
    });
    if queued { tr("starting {name}...").replacen("{name}", EVENTS[i].0, 1) } else { tr("unloading").into() }
}

/// How far from the player a start that may not move the player looks for a place.
const AROUND: f32 = 400.0;

/// A random event that needs no special place (for Auto and the menu's random row): one the
/// game has a place for within AROUND metres when there is one, else any.
fn random_event(g: &Game) -> usize {
    pick_random(&crate::eventlaunch::scripts_near(g, AROUND))
}

/// `near`: the events (hashes of their names) that have a place near the player.
fn pick_random(near: &[u32]) -> usize {
    let here: Vec<usize> = (0..EVENTS.len()).filter(|&i| need(i).is_none()).filter(|&i| {
        let h = program_hash(EVENTS[i].1);
        near.contains(&h) || crate::eventmap::ids(h).iter().any(|e| near.contains(e))
    }).collect();
    let c: Vec<usize> = if here.is_empty() { (0..EVENTS.len()).filter(|&i| need(i).is_none()).collect() } else { here };
    c[rand_below(c.len())]
}

pub fn set_auto(min: u64) -> String {
    AUTO_MIN.store(min.min(1440), Ordering::Relaxed);
    AUTO_LAST.store(now(), Ordering::Relaxed);
    label(AUTO)
}

pub fn slider(t: usize) -> Option<(Option<usize>, usize)> {
    match t {
        AUTO => Some((AUTOS.iter().position(|&x| x == AUTO_MIN.load(Ordering::Relaxed)), AUTOS.len())),
        PRESS => Some((Some(PRESS_I.load(Ordering::Relaxed) % PRESSES), PRESSES)),
        _ => None,
    }
}

pub fn step(t: usize, up: bool) -> String {
    match t {
        AUTO => {
            let n = AUTOS.len();
            let v = AUTO_MIN.load(Ordering::Relaxed);
            let k = AUTOS.iter().position(|&x| x >= v).unwrap_or(0);
            let k = if AUTOS[k] == v { if up { (k + 1) % n } else { (k + n - 1) % n } } else if up { k } else { (k + n - 1) % n };
            set_auto(AUTOS[k])
        }
        PRESS => {
            let v = PRESS_I.load(Ordering::Relaxed);
            PRESS_I.store(if up { (v + 1) % PRESSES } else { (v + PRESSES - 1) % PRESSES }, Ordering::Relaxed);
            label(PRESS)
        }
        _ => String::new(),
    }
}

pub fn to_settings() -> String {
    format!("events={},{}\n", AUTO_MIN.load(Ordering::Relaxed), PRESS_I.load(Ordering::Relaxed))
}

pub fn from_settings(v: Option<&str>) {
    let Some(v) = v else { return };
    let p: Vec<&str> = v.split(',').map(str::trim).collect();
    if let Some(m) = p.first().and_then(|s| s.parse::<u64>().ok()).filter(|&m| m <= 1440) {
        set_auto(m);
    }
    if let Some(k) = p.get(1).and_then(|s| s.parse::<usize>().ok()).filter(|&k| k < PRESSES) {
        PRESS_I.store(k, Ordering::Relaxed);
    }
}

/// Reset everything: auto off.
pub fn reset_auto() {
    AUTO_MIN.store(0, Ordering::Relaxed);
}

/// Worker tick: the auto random event.
pub fn tick(g: &Game) {
    crate::eventlaunch::tick(g);
    saves_tick(g);
    refresh_places(g);
    let m = AUTO_MIN.load(Ordering::Relaxed);
    if m == 0 || crate::stopping() {
        return;
    }
    let at = now();
    if at.saturating_sub(AUTO_LAST.load(Ordering::Relaxed)) < m * 60 {
        return;
    }
    AUTO_LAST.store(at, Ordering::Relaxed);
    let i = random_event(g);
    log!("events: auto: {}", start_bg(g, i, Duration::ZERO, false));
}

/// Loaded definitions per event (eventlaunch::scripts), refreshed by the worker tick.
static PLACES: Mutex<Option<std::collections::HashMap<u32, u32>>> = Mutex::new(None);
static PLACES_AT: AtomicU64 = AtomicU64::new(0);
const PLACES_EVERY: u64 = 20;

fn refresh_places(g: &Game) {
    let at = now();
    if at.saturating_sub(PLACES_AT.load(Ordering::Relaxed)) < PLACES_EVERY {
        return;
    }
    PLACES_AT.store(at, Ordering::Relaxed);
    *PLACES.lock().unwrap_or_else(|p| p.into_inner()) = crate::eventlaunch::scripts(g);
}

/// How many places the game has for event i: definitions that launch its program, here and now.
/// 0 also while the world is not loaded. An event with places can be started on demand.
pub fn places(i: usize) -> u32 {
    let h = program_hash(EVENTS[i].1);
    let p = PLACES.lock().unwrap_or_else(|p| p.into_inner());
    p.as_ref().map_or(0, |m| std::iter::once(h).chain(crate::eventmap::ids(h)).filter_map(|e| m.get(&e)).sum())
}

/// Short info line for a row's label and `event info`.
pub fn info(i: usize) -> String {
    let p = places(i);
    if p != 0 {
        let s = tr("{n} start point(s)").replacen("{n}", &p.to_string(), 1);
        return need(i).map_or(s.clone(), |w| format!("{s}, {} {}", tr("needs"), need_name(w)));
    }
    let n = spots(EVENTS[i].1).len();
    match (need(i), n) {
        (Some(w), 0) => format!("{} {}", tr("needs"), need_name(w)),
        (Some(w), n) => format!("{} {}, {}", tr("needs"), need_name(w), tr("{n} spot(s)").replacen("{n}", &n.to_string(), 1)),
        (None, 0) => tr("around you").into(),
        (None, n) => tr("{n} spot(s)").replacen("{n}", &n.to_string(), 1),
    }
}

/// (event index, thread id) of what we started.
static STARTED: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());

/// Program hash: joaat of the name, or the hash itself for unnamed programs ("0x1E17F5A3").
pub(crate) fn program_hash(p: &str) -> u32 {
    p.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| joaat(p))
}

/// Whether `h` is one of the random event programs (they take the mission event as missions do).
pub(crate) fn is_event_program(h: u32) -> bool {
    EVENTS.iter().any(|e| program_hash(e.1) == h)
}

fn hash(i: usize) -> u64 {
    u64::from(program_hash(EVENTS[i].1))
}

fn has_request_type() -> bool {
    crate::scriptspawn::owns(REQUEST_TYPE)
}

pub fn index(name: &str) -> Option<usize> {
    resolve(name).ok()
}

/// How a typed name picks an event: its exact program or friendly name (any case; spaces and
/// punctuation do not count), a start of one that fits a single event, or an unnamed program's
/// 0x hash. Anything else picks nothing and names the three closest events: the first event whose
/// name merely contained the text used to be started, so a typo could start an event.
pub(crate) fn resolve(name: &str) -> Result<usize, String> {
    let q = crate::chat::norm(name);
    let keys = |i: usize| [crate::chat::norm(EVENTS[i].1), crate::chat::norm(EVENTS[i].0)];
    if !q.is_empty() {
        if let Some(i) = (0..EVENTS.len()).find(|&i| keys(i).contains(&q)) {
            return Ok(i);
        }
        let fits: Vec<usize> = (0..EVENTS.len()).filter(|&i| keys(i).iter().any(|k| k.starts_with(&q))).collect();
        match fits.as_slice() {
            [i] => return Ok(*i),
            [] => {}
            _ => {
                return Err(tr("{name} fits {n} events: {names}; type more of the name").replacen("{name}", name, 1).replacen("{n}", &fits.len().to_string(), 1).replacen("{names}", &closest(&q, &fits).join(", "), 1));
            }
        }
    }
    let all: Vec<usize> = (0..EVENTS.len()).collect();
    Err(tr("no event {name}; closest: {names} (event list shows them all)").replacen("{name}", name, 1).replacen("{names}", &closest(&q, &all).join(", "), 1))
}

/// The program names of the three events among `among` nearest to `q` by edit distance (to the
/// whole name, or to its start as long as `q`, whichever is nearer; program or friendly name).
fn closest(q: &str, among: &[usize]) -> Vec<&'static str> {
    let d = |k: &str| {
        let head: String = k.chars().take(q.chars().count()).collect();
        crate::chat::distance(q, k).min(crate::chat::distance(q, &head) + 1)
    };
    let mut v: Vec<(usize, usize)> = among.iter().map(|&i| (d(&crate::chat::norm(EVENTS[i].1)).min(d(&crate::chat::norm(EVENTS[i].0))), i)).collect();
    v.sort_unstable();
    v.into_iter().take(3).map(|(_, i)| EVENTS[i].1).collect()
}

/// Script-thread wait for our calls (start threads, menu Stop, Reset everything, unload): a job not
/// started within 1 s is dropped, so a stalled script thread cannot hold unload or the menu for 5 s.
const WAIT: Duration = Duration::from_secs(1);

/// STARTED is only changed on the script thread (start and stop_all run there in order), so an
/// event started just before a stop is stopped too; tolerate poisoning on the game's thread.
fn started() -> std::sync::MutexGuard<'static, Vec<(usize, u64)>> {
    STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn loaded(h: u64) -> Option<bool> {
    st::call_for(WAIT, move || native(HAS_SCRIPT_WITH_NAME_HASH_LOADED, &[h]).map(|r| r[0] & 0xff != 0)).flatten()
}

/// Program hashes with a menu start in flight (events and robberies). One press = one load: a
/// second press while it loads is refused instead of starting another thread and request.
static IN_FLIGHT: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Held by a start job; removes its hash when dropped (also on panic).
pub(crate) struct Claim(u64);

impl Drop for Claim {
    fn drop(&mut self) {
        IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner()).retain(|&x| x != self.0);
    }
}

/// None if a start of program `h` is already in flight.
pub(crate) fn claim(h: u64) -> Option<Claim> {
    let mut v = IN_FLIGHT.lock().unwrap_or_else(|p| p.into_inner());
    if v.contains(&h) {
        return None;
    }
    v.push(h);
    Some(Claim(h))
}

/// rva of the gate the game's launcher checks before starting at once (0x08D17348 func_74470A:
/// `if (rva_03E86BE0() > 0) func_4B6DD1(..) else queue it`; the queue (Method_8) starts one per tick).
const START_GATE_RVA: u64 = 0x03E8_6BE0;

/// Requests program `h` and starts it the way the game's launcher does (0x08D17348 func_74470A ->
/// func_4B6DD1): the START runs as the request's continuation, in the same job on the script
/// thread that made the request, while the request task is still held, and only when the start
/// gate is open (else retried next tick, like the game's queue). Then NO_LONGER_NEEDED.
/// `on_start(thread)` runs on that script thread for a non-zero thread id.
/// Ok(thread id; 0 = START refused) or Err(reason).
pub(crate) fn request_and_start(g: &Game, h: u64, stack: u64, tag: &'static str, on_start: impl Fn(u64) + Send + Sync + 'static) -> Result<u64, &'static str> {
    let gate = st::id_at_rva(START_GATE_RVA);
    // Live reads (2026-12-08): START (rva 0x03DDF420 -> launcher rva 0x029DE990) looks the name
    // hash up in the script store and returns 0 while the store slot has no resident program. The
    // gate rva_03E86BE0 is a set of state flags; with it 0 the game does not start at completion
    // but queues the descriptor and its owner's Method_8 tries func_4B6DD1 on later ticks. So START
    // is retried once per poll (one frame) on the requesting thread, task still held, until it
    // returns a thread or run_task_then gives up (~5 s); NO_LONGER_NEEDED only after that.
    let tries = std::sync::Arc::new(AtomicU64::new(0));
    let n = tries.clone();
    let r = crate::scriptspawn::run_task_then(g, has_request_type, REQUEST_TYPE, REQUEST_SCRIPT_ASYNC, move |tok| vec![h, 0, u64::from(tok)], move |res| {
        if crate::stopping() {
            native(SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &[h]);
            return Some(Err(tr("unloading, not started")));
        }
        let k = n.fetch_add(1, Ordering::SeqCst) + 1;
        let open = gate.and_then(|id| native(id, &[])).map(|r| r[0] as u32);
        let ld = native(HAS_SCRIPT_WITH_NAME_HASH_LOADED, &[h]).map(|r| r[0] & 0xff);
        // f_58 args null, f_8 stack, f_68 flags 0 (see the crash notes in EVENTS.md)
        let t = native(START_NEW_SCRIPT_WITH_NAME_HASH, &[h, 0, stack, 0]).map(|r| r[0] as u32 as u64);
        if k == 1 || t != Some(0) || k % 60 == 0 {
            log!("{tag}: {h:#x} try {k} (result {res:x?}), gate {gate:x?}={open:?}, 0xBB37={ld:?}, START entry {stack:#x} -> {t:?}");
        }
        match t {
            Some(0) => None,
            None => Some(Err(tr("start command not bound"))),
            Some(t) => {
                native(SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &[h]);
                on_start(t);
                Some(Ok(t))
            }
        }
    });
    match r {
        Some((r, _)) => r,
        None => {
            let k = tries.load(Ordering::SeqCst);
            log!("{tag}: {h:#x} not started: {k} START tries after the request completed (0 = request never completed)");
            st::call_for(WAIT, move || native(SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &[h]));
            Err(if k > 0 { tr("start refused") } else { tr("program did not load (see worldsmith.log scriptspawn lines)") })
        }
    }
}

pub fn start(g: &Game, i: usize, stack: u64, force: bool) -> String {
    let (name, prog) = EVENTS[i];
    if let Err(e) = mission_guard(name, force) {
        return e;
    }
    let h = hash(i);
    match st::call_for(WAIT, move || native(DOES_SCRIPT_WITH_NAME_HASH_EXIST, &[h]).map(|r| r[0] & 0xff != 0)).flatten() {
        Some(true) => {}
        Some(false) => return format!("{name}: {}", tr("program {prog} not in the game files").replacen("{prog}", prog, 1)),
        None => return format!("{name}: {}", tr("script thread busy or command not bound")),
    }
    if crate::stopping() {
        return format!("{name}: {}", tr("unloading, not started"));
    }
    // a forced program start blocks game saves while it runs: without the save hooks, no start
    if !crate::nosave::install() {
        return format!("{name}: {}", tr("not done: the save blocker could not be installed, so nothing was changed"));
    }
    // Always the game's sequence: request, then START as its continuation (request_and_start).
    let r = match request_and_start(g, h, stack, "events", move |t| {
        started().push((i, t));
        hold_saves();
    }) {
        Ok(t) => Some(t),
        Err(e) => return format!("{name}: {e}"),
    };
    match r {
        Some(0) | None => format!("{name}: {}", tr("start refused")),
        Some(t) => {
            log!("events: started {prog} ({h:#x}) thread {t} stack {stack}");
            tr("{name} started").replacen("{name}", name, 1)
        }
    }
}

/// Menu Stop, Reset everything and unload. The list is taken on the script thread; if the job
/// does not run, the list is kept for the next try.
pub fn stop_all(g: Option<&Game>) -> String {
    // an event the game launched for `event start` is ended by the game itself: its hold is let
    // go and, with the game at hand, its instance fails the game's next condition test
    let let_go = match g {
        Some(g) => crate::eventlaunch::stop(g),
        None => crate::eventlaunch::release("event stop"),
    };
    let r = st::call_for(WAIT, || {
        let ids = std::mem::take(&mut *started());
        let mut n = 0;
        for (_, t) in ids {
            if native(IS_THREAD_ACTIVE, &[t, 0]).is_some_and(|r| r[0] & 0xff != 0) {
                native(TERMINATE_THREAD, &[t]);
                n += 1;
            }
        }
        n
    });
    if r.is_some() {
        let_go_of_saves("event stop");
    }
    match r {
        Some(n) => tr("stopped {n} event(s)").replacen("{n}", &(n + usize::from(let_go && n == 0)).to_string(), 1),
        None => tr("events not stopped, script thread busy ({n} kept)").replacen("{n}", &started().len().to_string(), 1),
    }
}

/// When the save hold for the programs we started went up (None: not held).
static SAVES_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
/// The longest the programs' save hold lasts, as eventlaunch's hold on an instance.
const SAVES_FOR: Duration = Duration::from_secs(20 * 60);

/// A program we started runs: game saves blocked until it ends, `event stop`, unload or SAVES_FOR.
fn hold_saves() {
    match crate::nosave::hold_for_event(crate::nosave::EVENT_PROGRAMS, true, 0) {
        Ok(()) => {
            SAVES_SINCE.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(Instant::now);
        }
        Err(e) => log!("events: {e}"),
    }
}

fn let_go_of_saves(why: &str) {
    if SAVES_SINCE.lock().unwrap_or_else(|p| p.into_inner()).take().is_some() || crate::nosave::event_held(crate::nosave::EVENT_PROGRAMS) {
        log!("events: save hold for started programs let go: {why}");
    }
    let _ = crate::nosave::hold_for_event(crate::nosave::EVENT_PROGRAMS, false, crate::eventlaunch::SAVE_GRACE);
}

/// Why the programs' save hold should end now (pure): `listed` programs on the started list,
/// `live` of them still running (None: the threads cannot be read in this build).
fn saves_hold_over(listed: usize, live: Option<usize>, age: Duration) -> Option<&'static str> {
    if listed == 0 {
        Some("no started program left")
    } else if live == Some(0) {
        Some("the started programs ended")
    } else if age >= SAVES_FOR {
        Some("time is up")
    } else {
        None
    }
}

/// Worker tick: ends the programs' save hold once nothing we started runs.
fn saves_tick(g: &Game) {
    if !crate::nosave::event_held(crate::nosave::EVENT_PROGRAMS) {
        return;
    }
    let ids: Vec<u64> = started().iter().map(|s| s.1).collect();
    let live = all_threads(g).map(|t| ids.iter().filter(|&&id| t.iter().any(|t| u64::from(t.0) == id)).count());
    let age = SAVES_SINCE.lock().unwrap_or_else(|p| p.into_inner()).map_or(Duration::ZERO, |t| t.elapsed());
    if let Some(why) = saves_hold_over(ids.len(), live, age) {
        let_go_of_saves(why);
    }
}

/// How many started programs are still on the list (not yet stopped).
pub fn pending() -> usize {
    started().len()
}

pub fn label(t: usize) -> String {
    match t {
        STOP => tr("Stop event").into(),
        AUTO => match AUTO_MIN.load(Ordering::Relaxed) {
            0 => format!("{}: {}", tr("Auto random event"), tr("off")),
            m => format!("{}: {}", tr("Auto random event"), tr("{n} min").replacen("{n}", &m.to_string(), 1)),
        },
        PRESS => format!("{}: {}", tr("Event row press"), press_name(PRESS_I.load(Ordering::Relaxed) % PRESSES)),
        RANDOM => tr("Start a random event now").into(),
        SPOTS => tr("Reload event spots").into(),
        t @ FIRST..END => format!("{} [{}]", EVENTS[t - FIRST].0, info(t - FIRST)),
        _ => String::new(),
    }
}

pub fn help(t: usize) -> &'static str {
    match t {
        STOP => tr("Ends every random event worldsmith started"),
        AUTO => tr("Left / Right: start a random event (one that needs no special place) every N minutes (saved)"),
        PRESS => tr("Left / Right: what an event row does: start here, teleport to its spot, or teleport and then start (saved)"),
        RANDOM => tr("Starts one random event that needs no special place, around you now"),
        SPOTS => tr("Re-reads eventspots.txt beside worldsmith.log (event spots, built outside worldsmith)"),
        _ => tr("Starts this random event around you now (experimental; some only make sense on a road, freeway or in water)"),
    }
}

pub fn activate(g: &Game, t: usize) -> String {
    match t {
        STOP => stop_all(Some(g)),
        AUTO | PRESS => step(t, true),
        RANDOM => start_bg(g, random_event(g), Duration::ZERO, false),
        SPOTS => tr("{n} events and robberies with spots in eventspots.txt").replacen("{n}", &load_spots().to_string(), 1),
        // Loading can take seconds: starts run off the menu thread.
        t @ FIRST..END => match PRESS_I.load(Ordering::Relaxed) {
            1 => tp(g, t - FIRST, false),
            // teleport, then let the game start it (event go), watched in the background
            2 if places(t - FIRST) == 0 => go_bg(g, t - FIRST),
            // the game has a place for it: taken there and launched by the game itself
            2 => start_bg(g, t - FIRST, Duration::ZERO, true),
            _ => start_bg(g, t - FIRST, Duration::ZERO, false),
        },
        _ => String::new(),
    }
}

/// Dev commands from mods\worldsmith\eventcmd.txt (one per line, file removed after):
/// `event list` | `event stop` | `event spots` | `event random` | `event auto <min>` |
/// `event info <name>` | `event tp <name>` | `event tpstart <name>` | `event <name> [stack]`
/// (program name or part of the friendly name).
pub fn devcmd_file(g: &Game) {
    let Some(path) = crate::log::beside("eventcmd.txt") else { return };
    // moved aside first, so a line written while these run is not removed unread
    let work = path.with_extension("processing");
    if std::fs::rename(&path, &work).is_err() {
        return;
    }
    let text = std::fs::read_to_string(&work).unwrap_or_default();
    let _ = std::fs::remove_file(&work);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let out = run_line(g, line);
        log!("eventcmd: {line} -> {out}");
    }
}

/// One command line, as the file channel and the chat box run it.
fn parse_entry(s: &str) -> Option<u64> {
    s.strip_prefix("0x").map_or_else(|| s.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
}

/// Read-only: the entry table of program `h` if it is resident, from the game's script store.
/// Offsets were read from the 2026-12-08 build (EVENTS.md); the store's name string is checked
/// first, so another build answers "store not found" instead of reading garbage.
const STORE: u64 = 0x09DD_7BC8;
const THREAD_TABLE: u64 = 0x09DF_7858;

fn store_ok(b: u64) -> bool {
    crate::mem::read_bytes(b + STORE + 0x18, 11).as_deref() == Some(b"ScriptStore".as_slice())
}

/// Read-only: program `h`'s resident object in the script store (None: build not recognised).
fn resident(g: &Game, h: u64) -> Option<u64> {
    use crate::mem::{read, read_bytes};
    let b = g.base;
    if !store_ok(b) {
        return None;
    }
    let (ents, cap) = (read::<u64>(b + 0x09DD_7C48)?, read::<u32>(b + 0x09DD_7C50)?);
    let slot = (0..u64::from(cap.min(4096))).find_map(|i| {
        let r = read_bytes(ents + i * 12, 12)?;
        (u64::from(u32::from_le_bytes(r[0..4].try_into().ok()?)) == h).then(|| u32::from_le_bytes(r[4..8].try_into().unwrap()) & 0x3f_ffff)
    })?;
    let (bm, stride, items) = (read::<u64>(b + STORE + 0x60)?, read::<u32>(b + STORE + 0x40)?, read::<u64>(b + STORE + 0x38)?);
    let used = read::<u8>(bm + u64::from(slot >> 3)).is_some_and(|x| x >> (slot & 7) & 1 != 0);
    Some(if used { read::<u64>(items + u64::from(slot) * u64::from(stride)).unwrap_or(0) } else { 0 })
}

/// Read-only: ids of live script threads running program `h` (thread init stores the program
/// hash at +0x2B8 and the id at +0x348; state at +0x344, 0 = free). None: build not recognised.
pub(crate) fn threads_of(g: &Game, h: u64) -> Option<Vec<u32>> {
    use crate::mem::read;
    let b = g.base;
    if !store_ok(b) {
        return None;
    }
    let (arr, n) = (read::<u64>(b + THREAD_TABLE)?, read::<u16>(b + THREAD_TABLE + 8)?);
    if n == 0 || n > 256 {
        return None;
    }
    Some((0..u64::from(n)).filter_map(|i| {
        let t = read::<u64>(arr + i * 8)?;
        let id = read::<u32>(t + 0x348)?;
        (id != 0 && u64::from(read::<u32>(t + 0x2B8)?) == h && read::<u8>(t + 0x344)? != 0).then_some(id)
    }).collect())
}

/// Read-only: (thread id, program hash) of every live script thread. None: build not recognised.
pub(crate) fn all_threads(g: &Game) -> Option<Vec<(u32, u32)>> {
    threads_at(g.base)
}

/// The program hash script thread `id` runs (read only).
pub(crate) fn program_of_thread(base: u64, id: u32) -> Option<u32> {
    threads_at(base)?.into_iter().find(|t| t.0 == id).map(|t| t.1)
}

fn threads_at(b: u64) -> Option<Vec<(u32, u32)>> {
    use crate::mem::read;
    if !store_ok(b) {
        return None;
    }
    let (arr, n) = (read::<u64>(b + THREAD_TABLE)?, read::<u16>(b + THREAD_TABLE + 8)?);
    if n == 0 || n > 256 {
        return None;
    }
    Some((0..u64::from(n)).filter_map(|i| {
        let t = read::<u64>(arr + i * 8)?;
        let id = read::<u32>(t + 0x348)?;
        (id != 0 && read::<u8>(t + 0x344)? != 0).then_some((id, read::<u32>(t + 0x2B8)?))
    }).collect())
}

fn program_name(h: u32) -> String {
    EVENTS.iter().find(|e| program_hash(e.1) == h).map_or_else(|| format!("{h:#x}"), |e| format!("{} {h:#x}", e.1))
}

/// `event go <name>`: the game starts these programs itself (from world-point data, with a context
/// object we cannot build) when the player reaches the event's point. So: request the program,
/// teleport to its spot (eventspots.txt, else a locations.json name match; repeats go to the
/// next spot), then watch up to 20 s for a script thread running it. Read-only checks.
pub fn go(g: &Game, i: usize, force: bool) -> String {
    let (name, prog) = EVENTS[i];
    if let Err(e) = mission_guard(name, force) {
        return e;
    }
    let h = hash(i);
    let Some(_c) = claim(h) else { return tr("{name} is already starting").replacen("{name}", name, 1) };
    if threads_of(g, h).is_some_and(|v| !v.is_empty()) {
        return format!("{name}: already running");
    }
    let req = crate::scriptspawn::run_task(g, has_request_type, REQUEST_TYPE, REQUEST_SCRIPT_ASYNC, move |tok| vec![h, 0, u64::from(tok)]);
    log!("events: go {prog} ({h:#x}) request -> {req:x?}, resident {:x?}", resident(g, h));
    let tp = match to_spot(g, i) {
        Ok(s) => s,
        Err(e) => {
            let alt = crate::locations::named(&[name, prog]);
            if alt.is_empty() {
                return e;
            }
            let k = next_spot(i, alt.len());
            remember_here(g);
            format!("{}; {}", crate::teleports::to_point(g, alt[k].1, &format!("{name} ({})", alt[k].0)), back_note())
        }
    };
    let t0 = Instant::now();
    let mut seen = None;
    while t0.elapsed() < Duration::from_secs(20) {
        if let Some(v) = threads_of(g, h).filter(|v| !v.is_empty()) {
            seen = Some(v);
            break;
        }
        if !crate::nap(Duration::from_millis(250)) {
            break;
        }
    }
    let res = resident(g, h);
    st::call_for(WAIT, move || native(SET_SCRIPT_WITH_NAME_HASH_AS_NO_LONGER_NEEDED, &[h]));
    let out = match seen {
        Some(v) => {
            started().extend(v.iter().map(|&t| (i, u64::from(t))));
            hold_saves();
            format!("{tp}; {name} running (thread {v:?}) after {:.1} s", t0.elapsed().as_secs_f32())
        }
        None if threads_of(g, h).is_none() => format!("{tp}; {name}: cannot watch threads in this game build"),
        None => format!("{tp}; {name}: no thread within 20 s (program {}; the game may need a time of day, a cooldown or a closer point)", if res.is_some_and(|o| o != 0) { "loaded" } else { "not loaded" }),
    };
    log!("events: go: {out}");
    out
}

/// `event start`: the game's own trigger loop launches one definition of the program (see
/// eventlaunch.rs), then the same read-only thread watch as `go`. `i` is the event's row when the
/// target was given by name.
/// Events the game runs at fixed spots from a script of another name: (program, that script).
/// The street racer meet's cars and people are placed by the race script (mod-src\RACE.md)
/// whenever the player is near a meet spot; no definition launches a program called streetracermeet.
pub(crate) const HOSTED: &[(&str, u32)] = &[("streetracermeet", 0x26AE_A22E)];

/// How far before a spot `visit` puts the player.
const VISIT_SHORT: f32 = 40.0;

/// `event start` for an event with no start point in the game's data but with known spots: the
/// player is put a little before the next spot, facing it, and the game is watched for the
/// event's script. Nothing is forced: the game starts these itself when the player is there.
fn visit(g: &Game, i: usize, force: bool) -> String {
    let (name, prog) = EVENTS[i];
    if let Err(e) = mission_guard(name, force) {
        return e;
    }
    let s = spots(prog);
    if s.is_empty() {
        return format!("{prog}: none of its definitions is loaded and no spot is known");
    }
    let k = next_spot(i, s.len());
    remember_here(g);
    let moved = crate::teleports::to_point_short(g, s[k], VISIT_SHORT, &format!("{name} {}", tr("spot {n} of {total}").replacen("{n}", &(k + 1).to_string(), 1).replacen("{total}", &s.len().to_string(), 1)));
    let want: Vec<u64> = std::iter::once(u64::from(program_hash(prog))).chain(HOSTED.iter().filter(|h| h.0 == prog).map(|h| u64::from(h.1))).collect();
    let t0 = Instant::now();
    let mut seen = None;
    while seen.is_none() && t0.elapsed() < Duration::from_secs(20) {
        seen = want.iter().find_map(|&h| threads_of(g, h).filter(|v| !v.is_empty()).map(|v| (h, v)));
        if seen.is_none() && !crate::nap(Duration::from_millis(200)) {
            break;
        }
    }
    let scene = crate::eventlaunch::scene(g, VISIT_SHORT, Some([s[k][0], s[k][1]]));
    let out = match seen {
        Some((h, v)) => format!("{moved}; {} running (thread {v:?}) after {:.1} s; {scene}; {}", program_name(h as u32), t0.elapsed().as_secs_f32(), back_note()),
        None => format!("{moved}; none of its scripts within 20 s (the game starts this one itself, try the next spot or another hour); {scene}; {}", back_note()),
    };
    log!("events: visit {prog}: {out}");
    out
}

fn launch(g: &Game, i: Option<usize>, label: &str, h: u32, nth: usize, force: bool, travel: Option<f32>) -> String {
    let before = all_threads(g).unwrap_or_default();
    let made = match crate::eventlaunch::start(g, label, h, nth, force, travel) {
        Ok(s) => s,
        Err(e) => {
            log!("events: start: {e}");
            return e;
        }
    };
    log!("events: start: {made}; context flags {:#x}", crate::eventlaunch::context_flags(g).unwrap_or(0));
    let (h, t0) = (u64::from(h), Instant::now());
    let mut seen = None;
    // what else the game did with the instance: threads that were not there before, and the
    // instance's own bytes whenever they change (read only, for the log)
    let mut fresh: Vec<(u32, u32)> = Vec::new();
    let (mut bytes, mut gone) = (Vec::new(), None);
    while t0.elapsed() < Duration::from_secs(20) {
        for t in all_threads(g).unwrap_or_default() {
            if !before.contains(&t) && !fresh.contains(&t) {
                log!("events: start: new thread {} runs {} at {:.1} s", t.0, program_name(t.1), t0.elapsed().as_secs_f32());
                fresh.push(t);
            }
        }
        if let Some((at, live, b)) = crate::eventlaunch::last_instance(g) {
            if b != bytes {
                log!("events: start: instance {at:#x} at {:.1} s: {}", t0.elapsed().as_secs_f32(), b.chunks(4).map(|c| c.iter().rev().map(|x| format!("{x:02x}")).collect::<String>()).collect::<Vec<_>>().join(" "));
                bytes = b;
            }
            if !live && gone.is_none() {
                gone = Some(t0.elapsed().as_secs_f32());
                log!("events: start: instance {at:#x} left the live table at {:.1} s, failed test {:?}, context flags {:#x}", t0.elapsed().as_secs_f32(), crate::eventlaunch::last_reason(), crate::eventlaunch::context_flags(g).unwrap_or(0));
            }
        }
        if let Some(v) = threads_of(g, h).filter(|v| !v.is_empty()) {
            seen = Some(v);
            break;
        }
        // an instance the game has ended (a stop right after the start) starts no program: two
        // more seconds for a late thread, not the whole 20
        if gone.is_some_and(|s| t0.elapsed().as_secs_f32() > s + 2.0) {
            break;
        }
        if !crate::nap(Duration::from_millis(100)) {
            break;
        }
    }
    let waited = t0.elapsed().as_secs_f32().round();
    let out = match seen {
        Some(v) => {
            // not put on the started list: Stop event and unload let go of the hold, and the
            // game then ends the event itself, cleaning up what its program made. Ending the
            // thread from here would leave that behind.
            let _ = i;
            // for the log: how long the program stays (an event that ends at once did not find
            // what it needs), read only, at most 3 minutes
            let (g2, v2, name) = (*g, v.clone(), label.to_string());
            crate::background(move || {
                let t1 = Instant::now();
                let (mut bytes, mut gone) = (Vec::new(), false);
                while t1.elapsed() < Duration::from_secs(180) && crate::nap(Duration::from_millis(250)) {
                    if let Some((at, live, b)) = crate::eventlaunch::last_instance(&g2) {
                        if b != bytes {
                            log!("events: watch {name}: instance {at:#x} at {:.1} s: {}", t1.elapsed().as_secs_f32(), b.chunks(4).map(|c| c.iter().rev().map(|x| format!("{x:02x}")).collect::<String>()).collect::<Vec<_>>().join(" "));
                            bytes = b;
                        }
                        if !live && !gone {
                            gone = true;
                            log!("events: watch {name}: the instance left the live table after {:.1} s (failed test {:?})", t1.elapsed().as_secs_f32(), crate::eventlaunch::last_reason());
                        }
                    }
                    if threads_of(&g2, h).is_some_and(|now| !v2.iter().any(|t| now.contains(t))) {
                        log!("events: watch {name}: the program ended after {:.1} s", t1.elapsed().as_secs_f32());
                        return;
                    }
                }
                log!("events: watch {name}: the program still runs after {:.0} s", t1.elapsed().as_secs_f32());
            });
            format!("{made}; program running (thread {v:?}) after {:.1} s", t0.elapsed().as_secs_f32())
        }
        None => format!(
            "{made}; no thread of the program within {waited} s{}{}",
            gone.map(|s| format!("; the instance ended after {s:.1} s (failed test {})", crate::eventlaunch::last_reason().unwrap_or(0))).unwrap_or_default(),
            if fresh.is_empty() { String::new() } else { format!("; new threads: {}", fresh.iter().map(|t| program_name(t.1)).collect::<Vec<_>>().join(", ")) },
        ),
    };
    log!("events: start: {out}");
    out
}

fn go_bg(g: &Game, i: usize) -> String {
    if let Err(e) = mission_guard(EVENTS[i].0, false) {
        return e;
    }
    let g = *g;
    if crate::background(move || { let out = go(&g, i, false); log!("events: {out}"); }) { tr("starting {name}...").replacen("{name}", EVENTS[i].0, 1) } else { tr("unloading").into() }
}

pub(crate) fn entries(g: &Game, h: u64) -> String {
    use crate::mem::{read, read_bytes};
    let prog = match resident(g, h) {
        None => return "script store not found in this game build (or program not in it)".into(),
        Some(0) => return format!("{h:#x}: not resident (request it first, e.g. `event <name>`)"),
        Some(p) => p,
    };
    let (n, tab) = (read::<u32>(prog + 0xC8).unwrap_or(0), read::<u64>(prog + 0x100).unwrap_or(0));
    let rows: Vec<String> = (0..u64::from(n.min(32)))
        .filter_map(|j| read_bytes(tab + j * 12, 12))
        .map(|r| format!("{:#x}{}", u32::from_le_bytes(r[0..4].try_into().unwrap()), if r[8] != 0 { " (takes args)" } else { "" }))
        .collect();
    let out = format!("{h:#x}: resident, {n} entries: {}", rows.join(", "));
    log!("events: {out}");
    out
}

/// The words after `event` that are commands. One of them is never read as an event's name, so
/// `event tp` with the name left out answers with the usage instead of starting an event whose
/// name holds "tp" (it used to start the abandoned research outpost).
const SUBCOMMANDS: [&str; 18] = ["list", "map", "scene", "stop", "spots", "random", "auto", "info", "entries", "go", "tp", "tpstart", "dump", "running", "defs", "start", "back", "force"];

/// What a command line that starts an event or moves the player does, worked out before anything
/// is done (pure: tested without the game).
#[derive(Debug, PartialEq)]
enum Act {
    /// The plain program start (`event <name> [entry] [force]`).
    Start { i: usize, entry: u64, force: bool },
    /// `event start`: the game's own launch of definition `nth`; `i` when the program is listed.
    Launch { i: Option<usize>, label: String, h: u32, nth: usize, force: bool },
    Go { i: usize, force: bool },
    Tp { i: usize, force: bool },
    TpStart { i: usize, force: bool },
    /// `event back`: to where the first event teleport took the player from.
    Back { force: bool },
    /// Nothing is done: this is the answer (an unknown name, a bad argument).
    Say(String),
    /// A read-only command (or the usage): run_line's own table.
    Other,
}

fn plan(w: &[&str]) -> Act {
    match w {
        ["event", "start", name, rest @ ..] => {
            let (rest, force) = split_force(rest);
            let nth = match rest {
                [] => Some(0),
                [n] => n.parse::<usize>().ok().filter(|n| (1..=64).contains(n)).map(|n| n - 1),
                _ => None,
            };
            let Some(nth) = nth else { return Act::Say("event start <name or 0x hash> [which definition, 1 = nearest] [force]".into()) };
            match crate::eventlaunch::parse_pick(&[name]) {
                Ok(crate::eventlaunch::Pick::Hash(h)) => {
                    let i = EVENTS.iter().position(|e| program_hash(e.1) == h);
                    Act::Launch { i, label: i.map_or_else(|| format!("{h:#x}"), |i| EVENTS[i].1.to_string()), h, nth, force }
                }
                Ok(crate::eventlaunch::Pick::Name(n)) => match resolve(&n) {
                    Ok(i) => Act::Launch { i: Some(i), label: EVENTS[i].1.to_string(), h: program_hash(EVENTS[i].1), nth, force },
                    Err(e) => Act::Say(e),
                },
                _ => Act::Say(resolve(name).err().unwrap_or_default()),
            }
        }
        ["event", "go", name, f @ ..] if is_force(f) => {
            let force = !f.is_empty();
            resolve(name).map_or_else(Act::Say, |i| Act::Go { i, force })
        }
        ["event", "tp", name, f @ ..] if is_force(f) => {
            let force = !f.is_empty();
            resolve(name).map_or_else(Act::Say, |i| Act::Tp { i, force })
        }
        ["event", "tpstart", name, f @ ..] if is_force(f) => {
            let force = !f.is_empty();
            resolve(name).map_or_else(Act::Say, |i| Act::TpStart { i, force })
        }
        ["event", "back", f @ ..] if is_force(f) => Act::Back { force: !f.is_empty() },
        // a command word with the wrong arguments: the usage, never a start
        ["event", c, ..] if SUBCOMMANDS.contains(c) => Act::Other,
        ["event", name, rest @ ..] => {
            let usage = || Act::Say(format!("event <name> [entry, decimal or 0x hex] [force]: {}", resolve(name).map_or_else(|e| e, |i| EVENTS[i].1.to_string())));
            match split_force(rest) {
                ([], force) => resolve(name).map_or_else(Act::Say, |i| Act::Start { i, entry: DEFAULT_STACK, force }),
                ([e], force) => match (resolve(name), parse_entry(e)) {
                    (Ok(i), Some(entry)) => Act::Start { i, entry, force },
                    (Err(e), _) => Act::Say(e),
                    _ => usage(),
                },
                _ => usage(),
            }
        }
        _ => Act::Other,
    }
}

/// What run_line takes (also `/help event`).
pub(crate) const USAGE: &str = "event list|stop|running [all]|scene [m [x y]]|spots|random|auto <min>|info <name>|tp <name> [force]|tpstart <name> [force]|go <name> [force]|back [force]|entries <name>|defs [name|0x hash|near [m]]|map <name>|start <name|0x hash> [which] [force]|<name> [entry, decimal or 0x hex] [force]";

pub(crate) fn run_line(g: &Game, line: &str) -> String {
    // quoted names (`event start "yard sale"`) are one word; command words match in any case
    let low: Vec<String> = crate::chat::split_args(line).iter().map(|w| w.to_lowercase()).collect();
    let w: Vec<&str> = low.iter().map(String::as_str).collect();
    if w == ["event", "mission"] {
        return crate::mission::probe(g);
    }
    match plan(&w) {
        Act::Say(s) => return s,
        Act::Start { i, entry, force } => return start(g, i, entry, force),
        Act::Launch { i: Some(i), nth: _, force, .. } if { refresh_places(g); places(i) == 0 } && !spots(EVENTS[i].1).is_empty() => return visit(g, i, force),
        Act::Launch { i, label, h, nth, force } => return launch(g, i, &label, h, nth, force, None),
        Act::Go { i, force } => return go(g, i, force),
        Act::Tp { i, force } => return tp(g, i, force),
        Act::Back { force } => return back(g, force),
        Act::TpStart { i, force } => {
            return match mission_guard(EVENTS[i].0, force).and_then(|()| to_spot(g, i)) {
                Ok(s) => {
                    crate::nap(Duration::from_secs(3));
                    format!("{s}; {}", start(g, i, DEFAULT_STACK, force))
                }
                Err(e) => e,
            };
        }
        Act::Other => {}
    }
    match w.as_slice() {
        ["event", "list"] => {
            refresh_places(g);
            let n = (0..EVENTS.len()).filter(|&i| places(i) != 0).count();
            format!("{n} of {} startable (event start <name>): {}", EVENTS.len(), EVENTS.iter().enumerate().map(|(i, e)| format!("{}{}={} [{}]", if places(i) != 0 { "+" } else { "-" }, e.1, e.0, info(i))).collect::<Vec<_>>().join(", "))
        }
        ["event", "map", name] => match resolve(name) {
            Ok(i) => {
                PLACES_AT.store(0, Ordering::Relaxed);
                refresh_places(g);
                let h = program_hash(EVENTS[i].1);
                let p = PLACES.lock().unwrap_or_else(|p| p.into_inner());
                let rows: Vec<String> = std::iter::once(h).chain(crate::eventmap::ids(h)).map(|e| format!("{e:#x}: {}", p.as_ref().and_then(|m| m.get(&e)).copied().unwrap_or(0))).collect();
                format!("{} ({h:#x}): places per event {}{}", EVENTS[i].1, rows.join(", "), crate::eventmap::note())
            }
            Err(e) => e,
        },
        ["event", "scene", rest @ ..] => crate::eventlaunch::scene(g, rest.first().and_then(|r| r.parse::<f32>().ok()).filter(|r| (5.0..=400.0).contains(r)).unwrap_or(60.0), match rest { [_, x, y] => x.parse::<f32>().ok().zip(y.parse::<f32>().ok()).map(|(x, y)| [x, y]), _ => None }),
        ["event", "stop"] => stop_all(Some(g)),
        ["event", "spots"] => format!("{} programs with spots", load_spots()),
        ["event", "random"] => start_bg(g, random_event(g), Duration::ZERO, false),
        ["event", "auto", m] => match m.parse::<u64>() {
            Ok(m) if m <= 1440 => set_auto(m),
            _ => "minutes 0 (off) to 1440".into(),
        },
        ["event", "info", name] => match resolve(name) {
            Ok(i) => format!("{} ({}): {}; spots {:?}", EVENTS[i].0, EVENTS[i].1, info(i), spots(EVENTS[i].1)),
            Err(e) => e,
        },
        ["event", "entries", name] => match resolve(name) {
            Ok(i) => entries(g, hash(i)),
            Err(e) => e,
        },
        ["event", "dump", h] => match h.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()) {
            Some(h) => crate::eventlaunch::dump(g, h),
            None => "event dump 0x<definition name hash>".into(),
        },
        ["event", "running", "all"] => match all_threads(g) {
            Some(v) => format!("{} script threads: {}", v.len(), v.iter().map(|t| format!("{} ({})", program_name(t.1), t.0)).collect::<Vec<_>>().join(", ")),
            None => "cannot read the threads in this game build".into(),
        },
        ["event", "running"] => match all_threads(g) {
            Some(v) => {
                let ours: Vec<String> = v.iter().filter(|t| EVENTS.iter().any(|e| program_hash(e.1) == t.1)).map(|t| format!("{} (thread {})", program_name(t.1), t.0)).collect();
                format!("{} script threads, {} of events{}{}", v.len(), ours.len(), if ours.is_empty() { "" } else { ": " }, ours.join(", "))
            }
            None => "cannot read the threads in this game build".into(),
        },
        ["event", "defs", rest @ ..] => match crate::eventlaunch::parse_pick(rest) {
            Ok(p) => {
                let h = match &p {
                    crate::eventlaunch::Pick::Hash(h) => Some(*h),
                    crate::eventlaunch::Pick::Name(n) => match resolve(n) {
                        Ok(i) => Some(program_hash(EVENTS[i].1)),
                        Err(e) => return e,
                    },
                    _ => None,
                };
                crate::eventlaunch::report(g, &p, h)
            }
            Err(e) => e.into(),
        },
        _ => format!("usage: {USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spot_presses_cycle_per_event() {
        use super::next_spot;
        assert_eq!(next_spot(1, 3), 0);
        assert_eq!(next_spot(1, 3), 1);
        assert_eq!(next_spot(2, 2), 0);
        assert_eq!(next_spot(1, 3), 0);
        assert_eq!(next_spot(1, 3), 1);
        assert_eq!(next_spot(1, 3), 2);
        assert_eq!(next_spot(1, 3), 0);
    }

    #[test]
    fn claim_dedupes_until_dropped() {
        let h = 0x5eed_0000_1234;
        let c = super::claim(h).expect("first claim");
        assert!(super::claim(h).is_none());
        drop(c);
        assert!(super::claim(h).is_some());
    }

    #[test]
    fn spots_parse_and_needs() {
        let v = super::parse_spots("# c\nyardsale -1 2 3\nnosuchprogram 1 2 3\nswatraid 1,2,3 4 5 6 7\nfreeroamrobbery 9 9 9 # r\n");
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], ("yardsale".to_string(), vec![[-1.0, 2.0, 3.0]]));
        assert_eq!(v[1].1.len(), 2);
        assert_eq!(super::need(super::index("freewaychase").unwrap()), Some("freeway"));
        for n in super::NEEDS {
            assert!(super::EVENTS.iter().any(|e| e.1 == n.0), "{}", n.0);
        }
        let ys = super::index("yardsale").unwrap();
        for _ in 0..50 {
            assert!(super::need(super::pick_random(&[])).is_none());
            assert_eq!(super::pick_random(&[super::joaat("yardsale"), super::joaat("freewaychase")]), ys, "the one with a place here, not the one that needs a freeway");
        }
    }

    #[test]
    fn rows_have_labels_and_fit() {
        for &i in &super::IDS {
            assert!(!super::label(i).is_empty(), "{i}");
        }
        assert!(super::BASE >= crate::dances::END && super::END <= crate::resume::ACTION);
    }

    #[test]
    fn joaat_matches_names_programs() {
        assert_eq!(super::joaat("freewaychallenge"), 0xE275_26D0);
        assert_eq!(super::joaat("streetracermeet"), 0xED91_2B03);
        assert_eq!(super::joaat("fightchallenge"), 0xD8EA_D8ED);
        assert_eq!(super::program_hash("0x1E17F5A3"), 0x1E17_F5A3);
        assert_eq!(super::program_hash("yardsale"), 0x6853_100B);
    }

    #[test]
    fn programs_are_unique() {
        let mut h: Vec<u32> = super::EVENTS.iter().map(|e| super::program_hash(e.1)).collect();
        h.sort_unstable();
        h.dedup();
        assert_eq!(h.len(), super::EVENTS.len());
    }

    #[test]
    fn every_way_in_has_the_mission_check() {
        use super::{guard_with, is_force, split_force};
        assert!(guard_with(true, "Yard sale", false).unwrap_err().contains("Yard sale"));
        assert!(guard_with(true, "Yard sale", true).is_ok(), "force is the way past it");
        assert!(guard_with(false, "Yard sale", false).is_ok());
        assert_eq!(split_force(&["2", "force"]), (&["2"][..], true));
        assert_eq!(split_force(&["2"]), (&["2"][..], false));
        assert!(is_force(&[]) && is_force(&["force"]) && !is_force(&["now"]) && !is_force(&["force", "x"]));
        // every start and teleport goes through mission_guard (a source check, as the game is not here)
        let src = include_str!("randevents.rs");
        for f in ["pub fn start(", "pub fn go(", "fn visit(", "fn tp(", "fn start_bg(", "fn go_bg(", "fn back("] {
            let at = src.find(f).unwrap_or_else(|| panic!("{f}"));
            let body = &src[at..at + src[at..].find("\n}").unwrap()];
            assert!(body.contains("mission_guard("), "{f} has no mission check");
        }
        assert!(include_str!("eventlaunch.rs").contains("crate::randevents::mission_guard(name, force)?"));
    }

    #[test]
    fn back_goes_to_where_the_first_event_teleport_began() {
        use super::{Act, BACK, plan, remember};
        assert_eq!(plan(&["event", "back"]), Act::Back { force: false });
        assert_eq!(plan(&["event", "back", "force"]), Act::Back { force: true });
        assert_eq!(plan(&["event", "back", "now"]), Act::Other, "the usage");
        let take = || BACK.lock().unwrap().take();
        take();
        remember([1.0, 2.0, 3.0]);
        remember([9.0, 9.0, 9.0]);
        assert_eq!(take(), Some([1.0, 2.0, 3.0]), "the first start's place is kept");
        assert_eq!(take(), None, "let go once used");
        remember([f32::NAN, 0.0, 0.0]);
        assert_eq!(take(), None);
        // every event teleport keeps the place first and says how to come back
        let src = include_str!("randevents.rs");
        for f in ["pub fn to_spot(", "fn visit("] {
            let at = src.find(f).unwrap();
            let body = &src[at..at + src[at..].find("\n}").unwrap()];
            assert!(body.contains("remember_here(g)") && body.contains("back_note()"), "{f}");
        }
        assert!(include_str!("eventlaunch.rs").contains("crate::randevents::remember_here(g);"));
    }

    #[test]
    fn started_programs_hold_saves_until_they_end() {
        use super::{SAVES_FOR, saves_hold_over};
        use std::time::Duration;
        let s = Duration::from_secs;
        assert_eq!(saves_hold_over(1, Some(1), s(5)), None);
        assert_eq!(saves_hold_over(2, None, s(60)), None, "threads unreadable: kept until stop or timeout");
        assert!(saves_hold_over(0, None, s(5)).is_some(), "event stop emptied the list");
        assert!(saves_hold_over(2, Some(0), s(5)).is_some(), "they ended by themselves");
        assert!(saves_hold_over(1, Some(1), SAVES_FOR).is_some(), "time is up");
        // every start path that can leave a program running puts the hold up, and stop lets go
        let src = include_str!("randevents.rs");
        assert_eq!(src.lines().filter(|l| l.trim() == "hold_saves();").count(), 2, "the program start and go");
        let stop = &src[src.find("pub fn stop_all(").unwrap()..];
        assert!(stop[..stop.find("\n}").unwrap()].contains("let_go_of_saves("));
        let el = include_str!("eventlaunch.rs");
        assert!(el.contains("hold_for_event(crate::nosave::EVENT_INSTANCE, true, 0)"));
        let rel = &el[el.find("pub(crate) fn release(").unwrap()..];
        assert!(rel[..rel.find("\n}").unwrap()].contains("hold_for_event(crate::nosave::EVENT_INSTANCE, false"));
    }

    #[test]
    fn names_are_exact_a_unique_start_or_a_hash() {
        use super::resolve;
        let ys = super::EVENTS.iter().position(|e| e.1 == "yardsale").unwrap();
        assert_eq!(resolve("yardsale"), Ok(ys));
        assert_eq!(resolve("Yard Sale"), Ok(ys), "the friendly name, any case and spacing");
        assert_eq!(resolve("yardsa"), Ok(ys), "a start that fits one event");
        assert_eq!(resolve("0x1e17f5a3").map(|i| super::EVENTS[i].1), Ok("0x1E17F5A3"));
        let typo = resolve("yardsael").unwrap_err();
        assert!(typo.contains("yardsale"), "{typo}");
        assert_eq!(typo.matches(", ").count(), 2, "three closest names: {typo}");
        // the old lookup started any event whose name held the text
        assert!(resolve("tp").is_err(), "outpost holds tp");
        assert!(resolve("sale").is_err());
        assert!(resolve("").is_err());
        let many = resolve("haunted").unwrap_err();
        assert!(many.contains("hauntedfreeway") || many.contains("hauntedwarehouse"), "{many}");
    }

    #[test]
    fn typed_lines_that_name_nothing_only_answer() {
        // no game here: each of these must answer before anything reads or moves the game
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        assert!(super::run_line(&g, "event tp").starts_with("usage"));
        assert!(super::run_line(&g, "event go x y").starts_with("usage"));
        assert!(super::run_line(&g, "event yardsael").contains("yardsale"));
        assert!(super::run_line(&g, "event start \"yard saal\"").contains("yardsale"), "quoted names are one word");
        assert!(super::run_line(&g, "EVENT TP").starts_with("usage"), "any case");
    }

    #[test]
    fn command_words_never_start_an_event() {
        use super::{Act, plan};
        let ys = super::index("yardsale").unwrap();
        let acts = |a: &Act| matches!(a, Act::Start { .. } | Act::Launch { .. } | Act::Go { .. } | Act::Tp { .. } | Act::TpStart { .. });
        for c in super::SUBCOMMANDS {
            for w in [vec!["event", c], vec!["event", c, "x", "y", "z"], vec!["event", c, "force"]] {
                assert!(!acts(&plan(&w)), "{w:?}: {:?}", plan(&w));
            }
        }
        for w in [["event", "tp"].as_slice(), &["event", "go"], &["event", "start"], &["event", "stop", "now"], &["event", "tpstart", "yardsale", "now"], &["event", "yardsael"], &["event", "yardsale", "junk"], &["event", "yardsale", "1", "2"]] {
            assert!(!acts(&plan(w)), "{w:?}: {:?}", plan(w));
        }
        assert_eq!(plan(&["event", "yardsale"]), Act::Start { i: ys, entry: 0, force: false });
        assert_eq!(plan(&["event", "yardsale", "0x10", "force"]), Act::Start { i: ys, entry: 16, force: true });
        assert_eq!(plan(&["event", "tp", "yardsale", "force"]), Act::Tp { i: ys, force: true });
        assert_eq!(plan(&["event", "go", "yardsale"]), Act::Go { i: ys, force: false });
        assert_eq!(plan(&["event", "start", "yardsale", "2", "force"]), Act::Launch { i: Some(ys), label: "yardsale".into(), h: 0x6853_100B, nth: 1, force: true });
        assert_eq!(plan(&["event", "start", "0x6853100b"]), Act::Launch { i: Some(ys), label: "yardsale".into(), h: 0x6853_100B, nth: 0, force: false });
        assert!(matches!(plan(&["event", "start", "0x12345678"]), Act::Launch { i: None, .. }), "an unlisted hash is still allowed");
        assert!(matches!(plan(&["event", "start", "yardsael"]), Act::Say(_)));
        assert!(matches!(plan(&["event", "start", "yardsale", "99"]), Act::Say(_)));
    }

    #[test]
    fn stop_keeps_the_list_when_the_job_does_not_run() {
        // no script thread in tests: call_for returns None at once
        super::started().push((0, 0xDEAD_0002));
        assert!(super::stop_all(None).contains("not stopped"));
        assert!(super::started().contains(&(0, 0xDEAD_0002)));
        super::started().retain(|s| s.1 != 0xDEAD_0002);
    }
}
