// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::game::{player_ped, world_position};
use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::read;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(crate) static KEY_OPEN: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0x77);
pub(crate) static KEY_ACT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0x75);

fn key_name(vk: u16) -> String {
    format!("F{}", vk.saturating_sub(0x6f))
}

fn request_unload() -> String {
    let Some(p) = crate::log::beside("unload.request") else { return tr("no folder to write the request").into() };
    if std::fs::write(&p, b"").is_err() {
        return tr("could not write the request").into();
    }
    log!("menu: unload requested");
    if crate::nap(std::time::Duration::from_secs(4)) {
        let _ = std::fs::remove_file(&p);
        return tr("this loader cannot unload: restart the game once with this build's loader").into();
    }
    tr("unloading").into()
}

fn next_key(key: &std::sync::atomic::AtomicU16, other: &std::sync::atomic::AtomicU16) -> u16 {
    let mut k = key.load(Ordering::Relaxed);
    loop {
        k = if (0x70..0x7b).contains(&k) { k + 1 } else { 0x70 };
        if k != other.load(Ordering::Relaxed) {
            key.store(k, Ordering::Relaxed);
            return k;
        }
    }
}
const NUM: [u16; 6] = [0x68, 0x62, 0x64, 0x66, 0x65, 0x60];
const ARROWS: [&[u16]; 6] = [&[0x26], &[0x28], &[0x25], &[0x27], &[0x0d], &[0x08]];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Move(usize),
    Tab,
    Esc,
    Bksp,
    Char(char),
    Jump(i32),
    Rename,
}

static KEYS: Mutex<std::collections::VecDeque<Key>> = Mutex::new(std::collections::VecDeque::new());
static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TYPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ENTRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

fn nav(vk: u16) -> Option<usize> {
    (0..6).find(|&k| NUM[k] == vk || ARROWS[k].contains(&vk)).map(|k| k + 1)
}

fn key_of(vk: u16, typing: bool) -> Option<Key> {
    if typing && ENTRY.load(Ordering::Relaxed) {
        let shift = crate::pressed(0x10);
        match vk {
            0x60..=0x69 => return Some(Key::Char((b'0' + (vk - 0x60) as u8) as char)),
            0x6e | 0xbe => return Some(Key::Char('.')),
            0xbc => return Some(Key::Char(',')),
            0x6d => return Some(Key::Char('-')),
            0xbd => return Some(Key::Char(if shift { '_' } else { '-' })),
            0x41..=0x5a if shift => return Some(Key::Char(vk as u8 as char)),
            _ => {}
        }
    }
    if typing {
        match vk {
            0x08 => return Some(Key::Bksp),
            0x1b => return Some(Key::Esc),
            0x20 => return Some(Key::Char(' ')),
            0x30..=0x39 | 0x41..=0x5a => return Some(Key::Char((vk as u8).to_ascii_lowercase() as char)),
            // for typed coordinates (tp x y z): minus, dot, comma, also the numpad minus and dot
            0xbd | 0x6d => return Some(Key::Char('-')),
            0xbe | 0x6e => return Some(Key::Char('.')),
            0xbc => return Some(Key::Char(',')),
            _ => {}
        }
    }
    match vk {
        0x09 => Some(Key::Tab),
        0x21 => Some(Key::Jump(-10)),
        0x22 => Some(Key::Jump(10)),
        0x24 => Some(Key::Jump(i32::MIN)),
        0x23 => Some(Key::Jump(i32::MAX)),
        0x71 if !typing && KEY_OPEN.load(Ordering::Relaxed) != 0x71 && KEY_ACT.load(Ordering::Relaxed) != 0x71 => Some(Key::Rename),
        _ => nav(vk).map(Key::Move),
    }
}

unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(|| unsafe { keyboard_inner(code, wp, lp) }) {
        Ok(r) => r,
        Err(_) => unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) },
    }
}

unsafe fn keyboard_inner(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // plugins first (plugin.rs: Altify M.A.P, the Lua console): a plugin's key handler may
    // capture the key, and while its overlay is open it takes every key
    if code == HC_ACTION as i32 && crate::game_focused() {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
        if crate::plugin::on_key(k.vkCode as u16, down, k.flags & LLKHF_ALTDOWN != 0) {
            wake(false);
            return 1;
        }
    }
    // the chat box (chat.rs) first: while it is open it takes every key down
    if code == HC_ACTION as i32 && !OPEN.load(Ordering::Relaxed) && crate::game_focused() {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
        if crate::chat::on_key(k.vkCode as u16, down, k.flags & LLKHF_ALTDOWN != 0) {
            // the overlay may be on its idle tick: show the box at once
            wake(false);
            return 1;
        }
    }
    if code == HC_ACTION as i32 && OPEN.load(Ordering::Relaxed) && crate::game_focused() {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let (vk, down, typing) = (k.vkCode as u16, wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize, TYPING.load(Ordering::Relaxed));
        let alt = k.flags & LLKHF_ALTDOWN != 0;
        if let Some(m) = key_of(vk, typing).filter(|_| !alt) {
            if down && let Ok(mut q) = KEYS.try_lock() && q.len() < 32 {
                q.push_back(m);
            }
            if down || matches!(m, Key::Move(_)) {
                return 1;
            }
        } else if typing && down && !alt && !(0x70..=0x87).contains(&vk) && !matches!(vk, 0x5b | 0x5c) {
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}
const ROWS: usize = 16;
const CLASS: &str = "worldsmith_menu";

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Prop,
    Building,
    Vehicle,
    Person,
    Wardrobe,
    Look,
    Weapon,
}

struct Entry {
    name: String,
    hash: u64,
    size: f32,
    path: Vec<String>,
}

impl Entry {
    fn clone_entry(&self) -> Entry {
        Entry { name: self.name.clone(), hash: self.hash, size: self.size, path: self.path.clone() }
    }
}

#[derive(Clone)]
enum Row {
    Group(String, usize),
    Leaf(usize),
    Action(usize),
    Var(usize),
    VarGroup(&'static str, usize),
    Car(usize),
    Section(usize),
    Pick(usize, usize),
    Search,
    Slot(usize),
    Saved(usize),
    Num(usize),
    Fine(usize),
}

const SYNONYMS: [(&str, &[&str]); 21] = [
    ("defaults", &["reset"]),
    ("criminal", &["jason:", "lucia:"]),
    ("profile", &["jason:", "lucia:"]),
    ("police", &["wanted", "suspect"]),
    ("cop", &["wanted", "suspect", "police"]),
    ("cops", &["wanted", "suspect", "police"]),
    ("stars", &["wanted", "suspect"]),
    ("car", &["vehicle"]),
    ("cars", &["vehicle"]),
    ("tp", &["teleport", "waypoint", "objective"]),
    ("teleport", &["waypoint", "objective", "forward", "position"]),
    ("money", &["cash", "bank"]),
    ("health", &["heal", "god"]),
    ("invincible", &["god", "proof"]),
    ("noclip", &["fly"]),
    ("jiggle", &["physics"]),
    ("upgrades", &["tuning", "max out"]),
    ("tune", &["tuning", "max out"]),
    ("skin", &["outfit", "person"]),
    ("color", &["colour", "vignette"]),
    ("colour", &["vignette"]),
];

fn rank(label: &str, section: &str, query: &str) -> Option<u8> {
    let hit = |hay: &str, w: &str| hay.contains(w) || SYNONYMS.iter().any(|(k, alts)| *k == w && alts.iter().any(|a| hay.contains(a)));
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        None
    } else if words.iter().all(|w| hit(label, w)) {
        Some(0)
    } else if words.iter().all(|w| hit(label, w) || hit(section, w)) {
        Some(1)
    } else {
        None
    }
}

fn search_hits<'a>(index: impl Iterator<Item = (&'a str, &'a str)>, query: &str) -> Vec<usize> {
    let q = query.to_lowercase();
    let mut v: Vec<(u8, usize)> = index.enumerate().filter_map(|(i, (l, s))| rank(l, s, &q).map(|r| (r, i))).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

struct Found {
    section: Option<usize>,
    row: Row,
    hay: String,
    sec: String,
}

struct Search {
    text: String,
    hits: Vec<usize>,
    sel: usize,
}

fn section_name(s: Option<usize>) -> &'static str {
    s.map_or(tr("Main menu"), |k| tr(SECTIONS[k].0))
}

fn build_index(m: &Menu) -> Vec<Found> {
    let mk = |section: Option<usize>, row: Row| {
        let words = || (row_view(row_label(m, &row)).0.to_lowercase(), section_name(section).to_lowercase());
        let (mut hay, mut sec) = words();
        if crate::lang::active() {
            let (h, s) = crate::lang::english(words);
            hay = format!("{hay} {h}");
            sec = format!("{sec} {s}");
        }
        Found { section, row, hay, sec }
    };
    let mut v: Vec<Found> = (0..TOP).map(|k| mk(None, Row::Section(k))).collect();
    let in_sub = |i: usize| SECTIONS[TOP..].iter().any(|x| x.2.contains(&i));
    let mut seen = std::collections::HashSet::new();
    for (k, (_, _, rows)) in SECTIONS.iter().enumerate() {
        v.extend(rows.iter().filter(|&&i| (k >= TOP || !in_sub(i)) && seen.insert(i)).map(|&i| mk(Some(k), item_row(i))));
    }
    v
}

fn jump(sel: usize, n: usize, d: i32) -> usize {
    (sel as i64 + d as i64).clamp(0, n.saturating_sub(1) as i64) as usize
}

const TOGGLE: usize = 100;
// Partner replacement rows: past the toggles, below SUB (ROOT is full).
/// Row ids of ours that sit outside the upstream ranges (actions under 300, values 8000..).
const MNK: usize = 7901;
const LOWER_DETAIL: usize = 7904;
const PARTNER_SET: usize = 7902;
const PARTNER_CLEAR: usize = 7903;

const SUB: usize = 900;
const NUMBER: usize = 8000;
const ALL_VALUES: usize = 56;
const TOP: usize = 13;

const SECTIONS: [(&str, &str, &[usize]); 73] = [
    ("Player", "Invincible, damage proofs, stamina, focus, fast run, strength, no ragdoll, noclip, fly, heal, armor, super jump, fast swim, invisible, opacity, explosive melee, low gravity", &[26, SUB + 38, 28, TOGGLE + 3, TOGGLE + 32, crate::trainerq::RUN_SPEED, TOGGLE + 38, TOGGLE + 1, TOGGLE + 23, TOGGLE + 39, 29, 51, TOGGLE + 16, crate::playerx::SUPER_JUMP, crate::playerx::FAST_SWIM, crate::trainerq::SWIM_SPEED, crate::playerx::INVISIBLE, crate::playerx::ALPHA, crate::playerx::MELEE_BLAST, crate::playerx::MOON, crate::trainerx::FORCE_FIELD, crate::trainerx::KILL_ME, crate::trainerfx::RAGDOLL, SUB + 46, SUB + 47, SUB + 54]),
    ("Weapons", "Give all weapons, infinite ammo, no reload, bullets, weapons anywhere, damage multiplier, one-shot kill, rapid fire, delete gun, no recoil", &[49, crate::trainerz::AMMO, 27, TOGGLE, SUB + 13, SUB + 44, TOGGLE + 24, crate::combat::DAMAGE, crate::combat::ONE_SHOT, crate::combat::RAPID, crate::combat::DELETE, crate::combat::NO_RECOIL, crate::weaponmods::TINT, crate::weaponmods::LIGHT, crate::weaponmods::PART, crate::weaponmods::PART_TOGGLE, crate::trainerx::LOADOUT_SLOT, crate::trainerx::LOADOUT_SAVE, crate::trainerx::LOADOUT_LOAD, crate::trainerx::AIRSTRIKE, SUB + ATTACHMENTS, 190, 199, 192, 191, 197, 198, 200, 194, 195, SUB + 59]),
    ("Vehicles", "My vehicles, tuning, looks, controls; spawn, bring, lock, remove; saved vehicles", &[SUB + 14, SUB + 15, SUB + 16, SUB + 25, SUB + 17, 2, crate::trainerz::SPAWN_INSIDE, crate::trainerz::SPAWN_UPGRADED, crate::trainerz::SPAWN_REPLACE, 10, 3, 40, 4, 11, crate::race::ID, crate::vehx::SLOT, crate::vehx::SAVE, crate::vehx::LOAD, SUB + 70, crate::vehx::CALLBACK, 202, 203, 204, SUB + 61, SUB + 60]),
    ("Character & body", "Switch character, play as someone else, phone off, your clothes, body", &[76, 77, PARTNER_SET, PARTNER_CLEAR, crate::phone::PHONE_OFF, SUB + 18, SUB + 19, SUB + 20, SUB + 26, SUB + 37, 242, 181]),
    ("People", "Spawn people and enemies, copy someone, saved people, bodyguards (formation, weapons), nearby", &[SUB + 27, 64, 45, 46, 44, 88, 89, 63, crate::guardx::IDS[0], crate::guardx::IDS[1], crate::guardx::IDS[2], crate::guardx::IDS[3], crate::guardx::IDS[4], crate::guardx::IDS[5], 54, SUB + 66, 235, SUB + 64]),
    ("World", "ESP, weather, time, slow motion, traffic and people, riot, anyone can die, spawn props, wind, blackout, calm water", &[55, 41, TOGGLE + 22, 31, crate::trainerq::CLOCK_FWD, crate::trainerq::CLOCK_BACK, TOGGLE + 15, crate::worldx::TIME_LOCK, SUB + 21, SUB + 22, TOGGLE + 40, TOGGLE + 41, SUB + 43, crate::worldx::WIND, crate::worldx::WIND_DIR, crate::worldx::BLACKOUT, crate::worldx::WAVES, crate::trainerx::TIME_SCALE, crate::trainerx::SNOW, crate::trainerx::LIGHTNING, crate::trainerfx::TIMECYCLE, crate::trainerfx::POSTFX, crate::trainerfx::WAVE, crate::racers::IDS[0], crate::racers::IDS[1], crate::racers::IDS[2], crate::racers::IDS[3], crate::racers::IDS[4], SUB + 62, SUB + 63, SUB + 52, 230, 231, 236, SUB + 65, SUB + 55]),
    ("Police", "Wanted level, heat, suspect stars", &[23, 24, 87, crate::trainerz::WANTED_HOLD, 25, TOGGLE + 9, TOGGLE + 17, 52, TOGGLE + 26]),
    ("Teleport", "Waypoint, mission objective, nuke, forward, up, 10 saved positions, landmarks, typed coordinates", &[9, 53, 74, 5, 6, 7, SUB + 45, SUB + 69, crate::teleports::TYPE, crate::trainerx::INTO_NEAREST, crate::trainerz::LAST_CAR, crate::tpx::SKY, crate::tpx::SKY_CAR, crate::tpx::WAYPOINT_CAR, crate::tpx::NEAREST, crate::tpx::MAP, crate::tpx::MAP_KEY, crate::tpx::LUA, crate::tpx::LUA_KEY, 247, 248]),
    ("Money & Jason & Lucia", "Money; relationship status; Jason's and Lucia's criminal profile", &[SUB + 23, 50, 65, 79]),
    ("Story", "Skip checkpoint, pass mission, auto-skip on fail, skip cutscenes, reveal map, max skills, block saves", &[62, crate::storyx::PASS, TOGGLE + 28, TOGGLE + 27, crate::storyx::MAP, crate::storyx::SKILLS, crate::storyx::BLOCK_SAVES, crate::storyx::FREEROAM, SUB + 42, 232, 245, 246]),
    ("Camera & GUI", "First person, free camera, hide HUD, hide prompts, see-through me, no black bars, vignette off or a colour", &[MNK, TOGGLE + 29, TOGGLE + 35, TOGGLE + 36, 161, TOGGLE + 33, TOGGLE + 42, crate::hud::COORDS, crate::camerafov::FOV, crate::camerafov::SHAKE, 144, 145, 180, 244, 146, SUB + 53]),
    ("Menu", "Menu position, language, game speed with the menu open, keys, every value, reset everything, unload worldsmith", &[42, 98, SUB + 24, crate::trainerz::BINDS_ROW, crate::trainerq::MACROS_ROW, SUB + 72, crate::trainerq::PANIC, SUB + 68, 80, 91, NUMBER + crate::values::MENU_SPEED, SUB + ALL_VALUES]),
    ("Director", "Place people, props, buildings and vehicles; move, rotate, freeze; actions, scenes, poses; free camera; save / load", &DIRECTOR),
    ("Bullets", "Fire, explosive and nuke bullets, teleport gun, fun guns", &[TOGGLE + 37, TOGGLE + 10, 193, 196, 201]),
    ("My vehicles", "Your own cars: bring, claim, call, copy, remove, tracker, autopilot, map mark", &[71, crate::vehx::CALLBACK, 22, 34, 20, 21, 32, 72, 208, 209]),
    ("Vehicle tuning", "Repair, flip, max out, boost, refuel, fuel, invincible, auto-repair, nitrous, drift, seat belt, drive on water, horn boost", &[30, 36, 37, 38, TOGGLE + 21, TOGGLE + 11, TOGGLE + 12, TOGGLE + 7, crate::vehx::DRIFT, crate::vehx::BELT, crate::vehx::WATER, crate::vehx::HORN, crate::trainerx::AUTO_FLIP, crate::trainerz::CRUISE, crate::trainerx::STOP_CAR, crate::trainerx::CAR_HOP, crate::trainerfx::VEH_GUNS, crate::trainerfx::VEH_GUN_WEAPON, 207, 205]),
    ("Vehicle looks", "Clean or filthy, random looks, paint, rainbow paint, finish, unique looks, variants, dirt colour", &[TOGGLE + 13, 39, crate::vehx::RAINBOW, 18, 16, 17, 12, crate::vehlooks::IDS[0], crate::vehlooks::IDS[1], crate::vehlooks::IDS[2], crate::vehlooks::IDS[3], crate::vehlooks::IDS[4], 206]),
    ("Controls", "Engine, lights, doors, hazard lights, speedometer, flying car", &[67, 68, 69, 70, crate::trainerz::SEAT, crate::trainerz::DOOR, crate::trainerz::DOOR_GO, crate::trainerx::WINDOWS, crate::trainerfx::RADIO, crate::trainerfx::RADIO_SKIP, TOGGLE + 31, crate::trainerz::SPEED_UNITS, 219]),
    ("Playable characters", "Play as Vicki, Mandy, or back to yourself; phone off", &[81, 82, 78, crate::phone::PHONE_OFF]),
    ("Clothes", "Your outfits, wardrobe, appearance and saved looks; take off / put back; the nearby person's outfit and pieces", &[60, 90, 57, 58, 59, LOWER_DETAIL, 160, 173, 175, 170, 243, 171, 172, 174, SUB + 71]),
    ("Body", "Body shape, chest and butt jiggle, the game's fitness levels", &[83, 84, 183, SUB + 57, SUB + 58]),
    ("Traffic", "Remove people, remove traffic, no trains, boats or random police, aggressive, kill near, clear area", &[TOGGLE + 5, TOGGLE + 6, TOGGLE + 34, 73, 75, 223, 224, 225]),
    ("Spawn", "Props and buildings", &[0, 1]),
    ("Money", "Cash, bank, wallet & bank status, no wallet limit, empty the bank", &[85, 13, TOGGLE + 30, 35, 86]),
    ("Keys", "Rebind the menu keys", &[92, 93, 99, 8]),
    ("Handling", "Mass, drive force, top speed, brakes, grip, suspension of the car you are in; reset to stock; engine power, top speed boost, speed limit, gravity, top gear, livery, gearbox info", &[7910, 7911, 7912, 7913, 7914, 7915, 7916, 7917, 7918, 7919, crate::vehtune::IDS[0], crate::vehtune::IDS[1], crate::vehtune::IDS[2], crate::vehtune::IDS[3], crate::vehtune::IDS[4], crate::vehtune::IDS[5], crate::vehtune::IDS[6], crate::vehtune::IDS[7], crate::vehtune::IDS[8]]),
    ("Body sizes", "Size of each body part for you and your partner, 0.25x to 10x, and chest lift, saved per character", &BODY_SIZES_H),
    ("Actions", "Play the game's own animations and scenarios on you or nearby people: idle, emotes, dances, poses", &ACT_ROOT),
    (crate::actions::CATEGORIES[0], "Game animations", &ACT_0),
    (crate::actions::CATEGORIES[1], "Game animations", &ACT_1),
    (crate::actions::CATEGORIES[2], "Game animations", &ACT_2),
    (crate::actions::CATEGORIES[3], "Game animations", &ACT_3),
    (crate::actions::CATEGORIES[4], "Game animations", &ACT_4),
    (crate::actions::CATEGORIES[5], "Game animations", &ACT_5),
    (crate::actions::CATEGORIES[6], "Game animations", &ACT_6),
    (crate::actions::CATEGORIES[7], "Game animations", &ACT_7),
    (crate::actions::CATEGORIES[8], "Game animations", &ACT_8),
    ("Skin", "Wet, oily / sunscreen, sweat, dirt, mud, sand on your skin (and nearby people's), or clear", &crate::bodyscale::SKIN),
    ("Damage proofs", "Bullets, fire, blasts, staggers, falls", &[TOGGLE + 19, TOGGLE + 20, TOGGLE + 4, TOGGLE + 18, TOGGLE + 2]),
    // moves.rs: sections 39..=41, listed in Actions
    ("Workout", "Exercises: the game's push-ups, sit-ups, plank, squats, stretches, and custom jumping jacks, calf raises, lunges, arm circles; speed", &crate::moves::WORKOUT_IDS),
    ("Poses (custom)", "Held body poses: lying, kneeling, yoga, splits, bends; intensity, slow sway", &crate::moves::POSE_IDS),
    ("Group (custom)", "Activities for you and 1 to 3 nearest people: volleyball, photo, pyramid, carries, partner stretches", &crate::moves::GROUP_IDS),
    // robbery.rs: section 42, listed in Story
    ("Robberies", "Start stickups, smash and grabs, store, illegal and bank jobs; keep some running (experimental)", &crate::robbery::IDS),
    // events.rs: section 43, listed in World
    ("Random events", "Start the game's random events on demand: street race challenger, chases, crashes, ambushes, encounters; stop", &crate::randevents::IDS),
    // combat.rs: section 44, listed in Weapons
    ("Combat", "Aimbot, triggerbot, one-shot kill, rapid fire, no recoil; gravity, delete, force and teleport guns", &crate::combat::IDS),
    // Extras (worldx.rs dispatch): sections 45..=47
    ("Landmarks", "City areas, beaches, airport, raceway, strip club, safehouses: go there, or save where you stand", &crate::teleports::IDS),
    ("Walk style", "How you and a selected person walk: stroll, brisk, drunk, the game's moods (injured, scared, sad...); your facial mood", &crate::walk::IDS),
    ("Cheats", "The game's cheat list: invincibility, weapons, wanted level, weather, time, drunk, parachute, vehicle spawns", &crate::cheats::IDS),
    // actions.rs category 9: section 48, listed in Actions
    (crate::actions::CATEGORIES[9], "You and 1 to 3 nearest people with game animations: beach, picnic, photo, dancing, cheering, toasts, workouts", &ACT_9),
    // weaponmods.rs: section 49, listed in Weapons
    ("Attachments", "Scopes, suppressors, grips, extended mags, flashlights: the mods the weapon in your hand can take, on or off (experimental)", &crate::weaponmods::ATTACH_IDS),
    // dances.rs: section 50, listed in Actions
    ("Twerk styles", "Every twerk variant the game has: standing, booth, railing, stage, pole; base, idles, step in / out (/e twerk:<n>)", &crate::dances::IDS),
    // bodyscale.rs face parts: section 51, listed in Body sizes
    ("Face", "Lips, cheekbones, jaw, chin, nose, eyes and brows for you and your partner, saved per character", &FACE_ROWS),
    // ported from worldsmithh upstream: sections 52..=67
    ("Game speed", "Slow motion, stop time, reset; the speed itself is in World values", &[148, 149, 150]),
    ("Graphics", "Vignette, depth of field, motion blur, colour filter, white balance, chromatic aberration, tint", &[TOGGLE + 43, 151, 152, 153, 154, 155, 156, 157, 158, 159]),
    ("Player values", "Noclip and fly speed, to the hundredth", &[NUMBER + crate::values::FLY]),
    ("World values", "ESP range, game speed, how long a game hour lasts, rain and wind, hostile NPCs, anyone can die, chaos", &[NUMBER + crate::values::ESP_RANGE, NUMBER + crate::values::GAME_SPEED, NUMBER + crate::values::SKY + 2, NUMBER + crate::values::SKY + 6, NUMBER + crate::values::SKY + 7, NUMBER + crate::values::HOSTILE, NUMBER + crate::values::HOSTILE + 1, NUMBER + crate::values::HOSTILE + 2, NUMBER + crate::values::CHAOS, NUMBER + crate::values::CHAOS + 1, NUMBER + crate::values::CHAOS + 2, NUMBER + crate::values::CHAOS + 3]),
    ("All values", "Every section's numbers, page by page", &[SUB + 54, SUB + 59, SUB + 60, SUB + 64, SUB + 55, SUB + 58]),
    ("Fitness levels", "The game's own weight, muscle and body type levels, dressed as waking up does", &[95, 94, 96, 97]),
    ("Jiggle fine tune", "Chest and butt jiggle by the number: amount, butt side to side", &[NUMBER + crate::values::JIGGLE, NUMBER + crate::values::JIGGLE + 1, NUMBER + crate::values::JIGGLE + 2]),
    ("Weapons values", "Rounds per weapon, shot reach, nuke size and gap, fun guns gap and distance", &[NUMBER + crate::values::WEAPONS, NUMBER + crate::values::WEAPONS + 1, NUMBER + crate::values::WEAPONS + 2, NUMBER + crate::values::WEAPONS + 3, NUMBER + crate::values::WEAPONS + 4, NUMBER + crate::values::WEAPONS + 5]),
    ("Vehicle values", "Air spawn height, the get-in reach, the nearest train reach, the music volume and the flying car", &[NUMBER + crate::values::VEHICLE, NUMBER + crate::values::VEHICLE + 1, NUMBER + crate::values::TRAIN_REACH, NUMBER + crate::values::MUSIC, NUMBER + crate::values::FLY_CAR, NUMBER + crate::values::FLY_CAR + 1, NUMBER + crate::values::FLY_CAR + 2, NUMBER + crate::values::FLY_CAR + 3, NUMBER + crate::values::FLY_CAR + 4]),
    ("My music", "Your own music files as the vehicle radio: next, previous, shuffle, volume, on foot, folder", &[210, 211, 212, 213, 214, NUMBER + crate::values::MUSIC, 215, 216, 217, 218]),
    ("Weather effects", "A lightning flash; rain and wind held at a strength you pick", &[222, NUMBER + crate::values::SKY + 6, NUMBER + crate::values::SKY + 7]),
    ("Clock & date", "The clock to the minute, how long a game hour lasts, the date", &[NUMBER + crate::values::SKY, NUMBER + crate::values::SKY + 1, TOGGLE + 15, NUMBER + crate::values::SKY + 2, NUMBER + crate::values::SKY + 3, NUMBER + crate::values::SKY + 4, NUMBER + crate::values::SKY + 5, 220, 221]),
    ("People values", "How far NPCs near me looks and how many it lists", &[NUMBER + crate::values::PEOPLE, NUMBER + crate::values::PEOPLE + 1]),
    ("Chaos", "Random weapons for NPCs, random vehicles near you (the oldest go first), one row that removes what Chaos made", &[237, 238, 239, 240, 241, NUMBER + crate::values::CHAOS, NUMBER + crate::values::CHAOS + 1, NUMBER + crate::values::CHAOS + 2, NUMBER + crate::values::CHAOS + 3]),
    ("Bodyguards", "Presets or any model, one at a time (up to 10), weapon, invincible, heal, no clothes, dismiss", &[SUB + 67, 269, 234, 270, 233, 61, 48]),
    ("Presets", "One bodyguard each: soldier, SWAT, Mandy, Vicki, both, bear, panther, attack dog, alligator", &[260, 261, 262, 263, 264, 265, 266, 267, 268]),
    // plugin.rs: section 68, listed in Menu
    ("Plugins", "Plugin DLLs loaded from the plugins folder and their versions", &crate::plugin::IDS),
    // trainerq.rs: section 69, listed in Teleport
    ("Named positions", "Places you saved by name: go there (with your car), save where you stand; /pos save, go, rename, del, list", &crate::trainerq::POS_IDS),
    // trainerq.rs: section 70, listed in Vehicles
    ("Favourite vehicles", "Cars you keep with their paint, parts and plate: spawn one, add the car you are in; /fav add, spawn, del, list", &crate::trainerq::FAV_IDS),
    // trainerp.rs: section 71, listed in Clothes
    ("Named outfits", "Clothes you saved by name, kept per character: wear one, save what you wear; /outfit save, load, rename, del, list", &crate::trainerp::OUTFIT_IDS),
    // trainerp.rs: section 72, listed in Menu
    ("Settings profiles", "Vehicle switches, speedometer, HUD, spawn options, speeds, field of view and key bindings saved by name; body, god mode, saves, language and plugins stay out", &crate::trainerp::PROFILE_IDS),
];
const CLOTHES: usize = 19;
const BODY: usize = 20;
const FITNESS: usize = 57;
const CLOCK_PAGE: usize = 63;

/// Body sizes > Face (bodyscale.rs): FACE_BASE.. for you, then the partner, then reset.
const FACE_ROWS: [usize; crate::bodyscale::FACE_END - crate::bodyscale::FACE_BASE] = {
    let mut a = [0; crate::bodyscale::FACE_END - crate::bodyscale::FACE_BASE];
    let mut i = 0;
    while i < a.len() {
        a[i] = crate::bodyscale::FACE_BASE + i;
        i += 1;
    }
    a
};

/// Weapons > Attachments (weaponmods.rs): its rows follow the weapon in hand.
const ATTACHMENTS: usize = 49;

// Director (director.rs): the catalogs, then its own rows.
const DIRECTOR: [usize; 5 + crate::director::ITEMS.len()] = {
    let mut a = [0; 5 + crate::director::ITEMS.len()];
    a[1] = 1;
    a[2] = 2;
    a[3] = 45;
    a[4 + crate::director::ITEMS.len()] = crate::height::SELECTED;
    let mut i = 0;
    while i < crate::director::ITEMS.len() {
        a[4 + i] = crate::director::ITEMS[i];
        i += 1;
    }
    a
};

// Actions (actions.rs): People > Actions, its categories are sections 28..=36.
const ACT_ROOT: [usize; 16] = [crate::actions::TARGET, crate::actions::STOP, SUB + 50, SUB + 48, SUB + 39, SUB + 40, SUB + 41, SUB + 28, SUB + 29, SUB + 30, SUB + 31, SUB + 32, SUB + 33, SUB + 34, SUB + 35, SUB + 36];
const ACT_0: [usize; crate::actions::count(0)] = crate::actions::ids(0);
const ACT_1: [usize; crate::actions::count(1)] = crate::actions::ids(1);
const ACT_2: [usize; crate::actions::count(2)] = crate::actions::ids(2);
const ACT_3: [usize; crate::actions::count(3)] = crate::actions::ids(3);
const ACT_4: [usize; crate::actions::count(4)] = crate::actions::ids(4);
const ACT_5: [usize; crate::actions::count(5)] = crate::actions::ids(5);
const ACT_6: [usize; crate::actions::count(6)] = crate::actions::ids(6);
const ACT_7: [usize; crate::actions::count(7)] = crate::actions::ids(7);
const ACT_8: [usize; crate::actions::count(8)] = crate::actions::ids(8);
const ACT_9: [usize; crate::actions::count(9)] = crate::actions::ids(9);

const BODY_SIZES: [usize; crate::bodyscale::RESET - crate::bodyscale::ACTIONS + 4 - 2 * crate::bodyscale::HIDDEN.len()] = {
    let n = crate::bodyscale::PARTS.len();
    let mut a = [0; crate::bodyscale::RESET - crate::bodyscale::ACTIONS + 4 - 2 * crate::bodyscale::HIDDEN.len()];
    let (mut k, mut j) = (0, 0);
    while k <= crate::bodyscale::RESET + 3 - crate::bodyscale::ACTIONS {
        let mut hidden = false;
        let mut h = 0;
        while h < crate::bodyscale::HIDDEN.len() {
            if k < 2 * n && k % n == crate::bodyscale::HIDDEN[h] {
                hidden = true;
            }
            h += 1;
        }
        if !hidden {
            a[j] = crate::bodyscale::ACTIONS + k;
            j += 1;
        }
        k += 1;
    }
    a
};

// height.rs rows after the body-size rows
const BODY_SIZES_H: [usize; BODY_SIZES.len() + 3] = {
    let mut a = [0; BODY_SIZES.len() + 3];
    let mut i = 0;
    while i < BODY_SIZES.len() {
        a[i] = BODY_SIZES[i];
        i += 1;
    }
    a[i] = crate::height::BODY_IDS[0];
    a[i + 1] = crate::height::BODY_IDS[1];
    a[i + 2] = SUB + 51;
    a
};

fn parent(k: usize) -> Option<usize> {
    SECTIONS.iter().enumerate().position(|(j, x)| j != ALL_VALUES && x.2.contains(&(SUB + k)))
}

fn chain(k: usize) -> Vec<usize> {
    let mut v = vec![k];
    while let Some(p) = parent(v[0]) {
        v.insert(0, p);
    }
    v
}

fn item_row(i: usize) -> Row {
    if (SUB..SUB + SECTIONS.len()).contains(&i) {
        Row::Section(i - SUB)
    } else if (NUMBER..NUMBER + 1000).contains(&i) {
        // Only SUB..SUB + SECTIONS.len() are sections and NUMBER..NUMBER + 1000 value rows; the module ids
        // (actions 2000, moves 2700, height 2900, robbery 3200, combat 3600, extras 4000..4400, trainerz 4400, trainerq 4440, trainerp 4600, dances 5000,
        // events 6000, plugins 7000, ours outside the upstream ranges 7900..) are actions.
        Row::Num(i - NUMBER)
    } else {
        Row::Action(i)
    }
}

const VAR_GROUPS: [&str; 4] = ["Designed looks", "Logos & decals", "Paint liveries", "Props & extras"];

fn var_group(v: &(String, u32, bool)) -> &'static str {
    if v.2 {
        VAR_GROUPS[0]
    } else if v.0.starts_with("decal: ") {
        VAR_GROUPS[1]
    } else if v.0.starts_with("paint: ") {
        VAR_GROUPS[2]
    } else {
        VAR_GROUPS[3]
    }
}

const ROOT: [&str; 100] = [
    "Props", "Buildings", "Spawn a vehicle", "Bring nearest vehicle", "Remove last spawn", "50 m forward", "20 m up", "Saved positions", "Prompt action on controller", "To map waypoint", "Get in last spawned vehicle", "Remove spawned vehicles", "Dirt colour", "Give cash (fill wallet)", "Paint (next colour)", "Paint finish (next)", "Respawn as next variant", "Respawn with next upgrade", "Unique look (next)", "Randomize looks", "Copy an owned car to a free garage", "Remove an owned car", "Make this vehicle mine", "Clear wanted level and heat", "Wanted level +1", "Never wanted",
    "Invincible (god mode)", "Infinite ammo", "Infinite stamina", "Heal", "Fix vehicle", "Time of day",
    "Remove tracker", "Max out upgrades", "Call a vehicle from a garage", "Fill the bank",
    "Flip upright", "Boost forward", "Refuel", "Make vehicle filthy",
    "Lock", "Weather", "Menu position", "Fly speed",
    "Spawn person", "Person", "Count", "Bodyguards", "Dismiss bodyguards", "Give weapons",
    "Relationship status", "Armor", "Suspect stars", "To mission objective", "Nearby people", "ESP", "ESP range",
    "Nearby person: next outfit", "Nearby person: take a piece off", "Nearby person: put pieces back",
    "Take off all clothes", "Bodyguards: no clothes",
    "Skip checkpoint", "Spawn enemies",
    "Quick pick", "Jason", "Guards",
    "Engine on / off", "Lights", "Doors open / shut", "Hazard lights",
    "Bring my vehicle to me", "Autopilot to waypoint",
    "Kill everyone near", "Nuke the waypoint", "Clear area",
    "Switch Jason / Lucia", "Play as nearest person", "Back to yourself", "Lucia", "Reset everything",
    "Play as Vicki", "Play as Mandy",
    "Chest physics", "Butt physics",
    "Wallet & bank", "Empty the bank", "Max wanted level",
    "Spawn a copy of the nearest person", "Saved people",
    "Put your clothes back on",
    "Unload worldsmith", "Open the menu", "Act on a prompt",
    "Weight", "Muscle", "Body type", "Apply body shape",
    "Language", "First person on controller",
];

const QUICK_PICKS: [(&str, u64); 11] = [
    ("Mandy", 0x9546_0bfd_b390_7738),
    ("Vicki", 0x6307_3d1e_e4a0_783a),
    ("Cal", 0x78b2_6fde_4636_0cd8),
    ("Brian", 0xb691_2a80_ed6c_91a8),
    ("Dre'Quan", 0x7bec_e054_2858_499b),
    ("Stefanie", 0x8b25_fb11_bca9_0835),
    ("Armored SWAT", 0xe309_3586_4a8f_db5a),
    ("Bodyguard", 0x4c52_6f3b_ba2d_8444),
    ("Legendary bear", 0x0a96_439a_0064_36d6),
    ("Black panther", 0xc6e7_e492_66b1_ee9f),
    ("Two-headed gator", 0x16ce_7804_4eed_2b21),
];
static QUICK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) static CORNER: AtomicUsize = AtomicUsize::new(0);
const CORNERS: [&str; 4] = ["top left", "top right", "bottom left", "bottom right"];

struct Menu {
    open: bool,
    at: Option<Kind>,
    path: Vec<String>,
    sel: Vec<usize>,
    rows: Vec<Row>,
    cats: [Vec<Entry>; 7],
    slots: bool,
    status: String,
    keys: [bool; 6],
    var: Option<(usize, Vec<(String, u32, bool)>)>,
    var_group: Option<&'static str>,
    cars: Option<(usize, Vec<(u64, String)>)>,
    section: Option<usize>,
    pick: Option<usize>,
    index: Vec<Found>,
    search: Option<Search>,
    saved: bool,
    fine: Option<usize>,
    entry: Option<Typing>,
    trail: Vec<Option<usize>>,
    list: Option<Vec<usize>>,
}

struct Typing {
    title: String,
    text: String,
    sel: usize,
    what: Want,
}

#[derive(Clone, Copy)]
enum Want {
    Num(usize),
    Name(Named, usize, bool),
    Shape(&'static str),
    PropSearch,
}

#[derive(Clone, Copy, PartialEq)]
enum Named {
    Place,
    Person,
    Look,
}

static MENU: Mutex<Menu> = Mutex::new(Menu {
    open: false,
    at: None,
    path: Vec::new(),
    sel: Vec::new(),
    rows: Vec::new(),
    cats: [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
    slots: false,
    status: String::new(),
    keys: [false; 6],
    var: None,
    var_group: None,
    cars: None,
    section: None,
    pick: None,
    index: Vec::new(),
    search: None,
    saved: false,
    fine: None,
    entry: None,
    trail: Vec::new(),
    list: None,
});
static HWND_: AtomicUsize = AtomicUsize::new(0);
/// The picture the overlay window last had uploaded, and where: the same picture in the same place
/// is left alone on the ticks in between (see `render_prompt`).
static UPLOADED: Mutex<Option<(Arc<Vec<u32>>, POINT, SIZE)>> = Mutex::new(None);

pub(crate) fn is_overlay(h: HWND) -> bool {
    h as usize == HWND_.load(Ordering::Relaxed)
}
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// Unload asked the overlay thread to end. A thread that makes its window only after `remove`
/// stopped waiting for it sees this and closes the window itself instead of looping forever.
static QUIT: AtomicBool = AtomicBool::new(false);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

const VEHICLE_CLASSES: [(u8, &str); 26] = [
    (0, "Compacts"), (1, "Sedans"), (3, "Coupes"), (6, "Sports"), (5, "Sports classics"), (7, "Super"),
    (4, "Muscle cars"), (2, "SUVs"), (29, "Pickups"), (12, "Vans"), (9, "Off-road"), (8, "Motorcycles"),
    (13, "Cycles"), (14, "Boats"), (15, "Helicopters"), (16, "Planes"), (18, "Emergency"), (19, "Military"),
    (27, "Armored"), (26, "Weaponized"), (17, "Service"), (20, "Commercial"), (10, "Industrial"),
    (28, "Industrial"), (11, "Utility"), (21, "Trains"),
];

fn class_rank(group: &str) -> usize {
    VEHICLE_CLASSES.iter().position(|c| c.1 == group).unwrap_or(if group == "Other" { VEHICLE_CLASSES.len() } else { usize::MAX })
}

fn load(file: &str, kind: Kind, keep: impl Fn(&str, f32) -> bool) -> Vec<Entry> {
    let text = crate::props::data_text(file).unwrap_or_default();
    let g = if kind == Kind::Vehicle { crate::locate::find_game() } else { None };
    let mut v: Vec<Entry> = text
        .lines()
        .filter_map(|l| {
            let mut w = l.split(' ');
            let (h, n, s) = (w.next()?, w.next()?, w.next()?);
            let d: Vec<f32> = s.split('x').filter_map(|x| x.parse().ok()).collect();
            let size = d.iter().take(2).cloned().fold(0.0, f32::max);
            if !keep(n, size) {
                return None;
            }
            let hash = u64::from_str_radix(h, 16).ok()?;
            let path: Vec<String> = match kind {
                Kind::Vehicle if n.contains('|') => n.split('|').filter(|p| !p.is_empty()).map(str::to_string).collect(),
                Kind::Vehicle => {
                    let c = g.as_ref().and_then(|g| crate::spawn::model_by_hash(g, hash).and_then(|m| crate::spawn::vehicle_class(g, m)));
                    let group = VEHICLE_CLASSES.iter().find(|v| Some(v.0) == c).map_or("Other", |v| v.1);
                    vec![group.to_string(), n.to_string()]
                }
                _ => n.split('_').map(str::to_string).collect(),
            };
            let name = if kind == Kind::Vehicle { path.last()?.clone() } else { n.to_string() };
            Some(Entry { name, hash, size, path })
        })
        .collect();
    if kind == Kind::Vehicle {
        v.sort_by(|a, b| (class_rank(&a.path[0]), &a.path).cmp(&(class_rank(&b.path[0]), &b.path)));
    } else {
        v.sort_by(|a, b| a.name.cmp(&b.name));
    }
    v.dedup_by(|a, b| a.hash == b.hash);
    v
}

/// Chat `/car <model>`: the vehicle catalog's (name, hash, size) best matching `query`.
pub(crate) fn find_vehicle(query: &str) -> Option<(String, u64, f32)> {
    let mut m = MENU.lock().unwrap();
    if m.cats[2].is_empty() {
        load_all(&mut m);
    }
    let names: Vec<&str> = m.cats[2].iter().map(|e| e.name.as_str()).collect();
    let i = crate::chat::best_match(&names, query)?;
    let e = &m.cats[2][i];
    Some((e.name.clone(), e.hash, e.size))
}

/// The vehicle catalog's name for a model hash (a car captured from the world has only its hash).
pub(crate) fn vehicle_name_of(hash: u64) -> Option<String> {
    let mut m = MENU.lock().unwrap();
    if m.cats[2].is_empty() {
        load_all(&mut m);
    }
    m.cats[2].iter().find(|e| e.hash == hash).map(|e| e.name.clone())
}

/// Street racers: (name, hash) of every Sports and Super car in the vehicle catalog.
pub(crate) fn sports_cars() -> Vec<(String, u64)> {
    let mut m = MENU.lock().unwrap();
    if m.cats[2].is_empty() {
        load_all(&mut m);
    }
    m.cats[2].iter().filter(|e| matches!(e.path.first().map(String::as_str), Some("Sports" | "Super"))).map(|e| (e.name.clone(), e.hash)).collect()
}

/// Chat aliases: the id of a ROOT row by its English label.
pub(crate) fn root_id(label: &str) -> Option<usize> {
    ROOT.iter().position(|r| *r == label)
}

fn load_all(m: &mut Menu) {
    let no_parts = |n: &str| !["_lod", "slod", "proxy", "_shad", "decal", "gi_"].iter().any(|k| n.contains(k));
    m.cats[0] = prop_catalogue().unwrap_or_else(|| load("names.txt", Kind::Prop, |n, s| no_parts(n) && s > 0.05));
    m.cats[1] = load("names2.txt", Kind::Building, |n, s| no_parts(n) && s > 0.5);
    m.cats[2] = load("vehicles.txt", Kind::Vehicle, |_, _| true);
    m.cats[3] = people();
    log!("menu: {} props, {} buildings, {} vehicles, {} people", m.cats[0].len(), m.cats[1].len(), m.cats[2].len(), m.cats[3].len());
}

const PROP_GROUPS: [&str; 30] = [
    "Animals and pets", "Barriers and roadworks", "Bathroom and medical", "Beach, camping and leisure", "Books and papers", "Boxes, crates and containers",
    "Clothing and accessories", "Decor and art", "Doors, gates and windows", "Drinks", "Drugs and smoking", "Electronics", "Fences, walls and building parts",
    "Food", "Furniture", "Industry and utilities", "Kitchen and tableware", "Lights", "Money and valuables", "Music", "Other", "Plants and garden",
    "Rubbish and clutter", "Shops and displays", "Signs and posters", "Sport and games", "Street furniture", "Tools and construction", "Vehicles and parts",
    "Weapons and ammo",
];
const PROP_PART: usize = 200;

fn prop_catalogue() -> Option<Vec<Entry>> {
    Some(prop_entries(&crate::props::data_text("prop-catalogue.tsv")?))
}

fn prop_entries(text: &str) -> Vec<Entry> {
    let mut v: Vec<Entry> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut w = l.split('\t');
            let (h, n, s, g) = (w.next()?, w.next()?, w.next()?, w.next()?);
            Some(Entry { name: n.to_string(), hash: u64::from_str_radix(h, 16).ok()?, size: s.parse().unwrap_or(1.0), path: vec![g.to_string(), n.to_string()] })
        })
        .collect();
    v.sort_by(|a, b| a.path.cmp(&b.path));
    v.dedup_by(|a, b| a.hash == b.hash);
    let mut i = 0;
    while i < v.len() {
        let n = v[i..].iter().take_while(|e| e.path[0] == v[i].path[0]).count();
        if n > PROP_PART {
            for (k, part) in v[i..i + n].chunks_mut(PROP_PART).enumerate() {
                let token = format!("{}: {} \u{2026} {}", k + 1, part[0].name, part[part.len() - 1].name);
                part.iter_mut().for_each(|e| e.path.insert(1, token.clone()));
            }
        }
        i += n;
    }
    v
}

fn prop_search(v: &[Entry], text: &str) -> Vec<usize> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
    v.iter().enumerate().filter(|(_, e)| !words.is_empty() && words.iter().all(|w| e.name.to_lowercase().contains(w) || e.path[0].to_lowercase().contains(w))).map(|(i, _)| i).take(100).collect()
}

const PEOPLE_WORDS: [&str; 17] = ["People", "Animals", "Story characters", "Police & law", "Military", "Security", "Gangs", "Workers & staff", "Women", "Men", "Other people", "Unnamed", "Young", "Middle-aged", "Older", "Any age", "Other"];

fn wardrobe_entries(look: bool, fits: &str) -> Vec<Entry> {
    let l: Vec<_> = crate::outfit::items(look).iter().filter(|x| x.3.chars().any(|c| fits.contains(c))).collect();
    let mut v = Vec::with_capacity(l.len());
    let mut i = 0;
    while i < l.len() {
        let (cat, sub) = (l[i].1, l[i].2);
        let n = l[i..].iter().take_while(|x| x.1 == cat && x.2 == sub).count();
        for (k, x) in l[i..i + n].iter().enumerate() {
            let mut path = vec![cat.to_string(), sub.to_string()];
            if n > 300 {
                path.push(format!("{}-{}", k / 300 * 300 + 1, (k / 300 * 300 + 300).min(n)));
            }
            let name = format!("{} {}", tr(sub), k + 1);
            path.push(name.clone());
            v.push(Entry { name, hash: u64::from(x.0), size: 0.0, path });
        }
        i += n;
    }
    v
}

fn weapon_entries(g: &Game) -> Vec<Entry> {
    let l = crate::weapons::list(g);
    let all = crate::weapons::variants(g);
    let kind = |w: &crate::weapons::Weapon| crate::weapons::KINDS[w.kind].1.to_string();
    let stock = |w: &crate::weapons::Weapon, path: Vec<String>| Entry { name: path.last().cloned().unwrap_or_default(), hash: u64::from(w.hash), size: 0.0, path };
    let mut v = Vec::new();
    let mut special = Vec::new();
    for w in &l {
        let mut mine: Vec<(String, u32, bool)> = all.iter().filter(|x| x.weapon == w.hash).map(|x| (x.label.clone().unwrap_or_default(), x.preset, x.special)).collect();
        mine.sort_by(|a, b| (a.0.is_empty(), &a.0).cmp(&(b.0.is_empty(), &b.0)));
        let mut k = 0;
        for m in mine.iter_mut().filter(|m| m.0.is_empty()) {
            k += 1;
            m.0 = format!("{} {k}", tr("Variant"));
        }
        if mine.is_empty() {
            v.push(stock(w, vec![kind(w), w.name.clone()]));
            continue;
        }
        v.push(stock(w, vec![kind(w), w.name.clone(), tr("Stock").to_string()]));
        for (label, preset, sp) in mine {
            let e = Entry { name: label.clone(), hash: u64::from(w.hash) | u64::from(preset) << 32, size: 0.0, path: vec![kind(w), w.name.clone(), label.clone()] };
            if sp {
                let name = format!("{}: {label}", w.name);
                special.push(Entry { name: name.clone(), path: vec!["Special variants".to_string(), name], ..e.clone_entry() });
            }
            v.push(e);
        }
    }
    v.extend(special);
    v.extend(l.iter().map(|w| stock(w, vec!["All weapons".to_string(), w.name.clone()])));
    v
}

fn people() -> Vec<Entry> {
    let mut v: Vec<(usize, Vec<String>, u64)> = Vec::new();
    for (k, n) in crate::people::models() {
        if n.starts_with("cr") {
            continue;
        }
        let t: Vec<&str> = n.split('_').collect();
        let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
        let (cat, sub) = match t[0] {
            "?" => (11, None),
            "cs" => (2, None),
            "g" => (6, None),
            "s" if has(&["cop", "sheriff", "swat", "trooper", "police", "coastguard", "ltf", "fib"]) => (3, None),
            "s" if has(&["navy", "army", "marine", "soldier", "military"]) => (4, None),
            "s" if has(&["security", "bodyguard", "bouncer", "guard"]) => (5, None),
            "s" => (7, None),
            "a" => (if t.get(1) == Some(&"f") { 8 } else { 9 }, Some(match t.get(2) { Some(&"y") => 12, Some(&"m") => 13, Some(&"o") => 14, _ => 15 })),
            _ => (10, None),
        };
        let mut path = vec![PEOPLE_WORDS[0].to_string(), PEOPLE_WORDS[cat].to_string()];
        path.extend(sub.map(|s| PEOPLE_WORDS[s].to_string()));
        v.push((cat * 100 + sub.unwrap_or(0), [path, vec![person_name(n, *k)]].concat(), *k));
    }
    for (k, g, name) in crate::animal::all() {
        v.push((10_000 + g, vec![PEOPLE_WORDS[1].to_string(), crate::animal::GROUPS[*g].to_string(), name.clone()], *k));
    }
    v.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut count: std::collections::HashMap<Vec<String>, usize> = std::collections::HashMap::new();
    for x in &v {
        *count.entry(x.1[..x.1.len() - 1].to_vec()).or_default() += 1;
    }
    v.into_iter()
        .map(|(_, mut path, hash)| {
            let name = path.pop().unwrap_or_default();
            if count[&path] > 60 {
                path.push(name.chars().next().unwrap_or('?').to_uppercase().to_string());
            }
            path.push(name.clone());
            Entry { name, hash, size: 0.0, path }
        })
        .collect()
}

fn person_name(n: &str, k: u64) -> String {
    if n == "?" {
        return format!("{k:016x}");
    }
    let t: Vec<&str> = n.split('_').collect();
    let cap = |w: String| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    };
    if t[0] == "cs" {
        return cap(t[1..].join(" "));
    }
    let skip = if matches!(t[0], "a" | "s" | "g") && t.len() > 3 { 3 } else { 0 };
    let mut words: Vec<&str> = t[skip..].iter().copied().filter(|w| !w.is_empty() && *w != "mixed").collect();
    if skip == 3 && words.len() > 1 && words[0].len() == 2 {
        words.remove(0);
    }
    let num = words.last().and_then(|w| w.parse::<u32>().ok());
    if num.is_some() {
        words.pop();
    }
    let mut s = cap(words.join(" "));
    if t[0] == "s" && t.get(1) == Some(&"f") {
        s += &format!(" ({})", tr("woman"));
    }
    if let Some(n) = num.filter(|&n| n > 0) {
        s += &format!(" {}", n + 1);
    }
    s
}

const MONEY: usize = 23;
static MONEY_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn emote_page() -> Vec<(u64, String)> {
    let who = if crate::emote::NEARBY.load(Ordering::Relaxed) { tr("Who does it: nearby person") } else { tr("Who does it: you") };
    [(0, who.to_string()), (0, tr("Stop").to_string()), (0, tr("Nearby person: stop").to_string())]
        .into_iter()
        .chain(crate::emote::groups().into_iter().map(|(g, n)| (g as u64, format!("{}  \u{25b8}  ({n})", tr(crate::emote::GROUPS[g])))))
        .collect()
}

fn rebuild(m: &mut Menu) {
    m.index = build_index(m);
    if m.section == Some(MONEY) {
        MONEY_DIRTY.store(true, Ordering::Relaxed);
    }
    if let Some(w) = m.pick {
        m.rows = (0..5).map(|k| Row::Pick(w, k)).collect();
        return;
    }
    if m.fine.is_some() {
        m.rows = (0..crate::values::FINE_ROWS).map(Row::Fine).collect();
        return;
    }
    if m.slots {
        m.rows = (0..crate::positions::COUNT).map(Row::Slot).collect();
        return;
    }
    if m.saved {
        m.rows = (0..crate::people::SAVED_COUNT).map(Row::Saved).collect();
        return;
    }
    if let Some((t, l)) = &m.cars {
        let paged = pages(*t).is_some();
        m.rows = l.iter().enumerate().map(|(k, (id, _))| if paged && id >> 32 == PAGE_NUM >> 32 { Row::Num((id & 0xffff_ffff) as usize) } else { Row::Car(k) }).collect();
        return;
    }
    if let Some((_, l)) = &m.var {
        m.rows = match m.var_group {
            Some(g) => (1..=l.len()).filter(|&k| var_group(&l[k - 1]) == g).map(Row::Var).collect(),
            None => std::iter::once(Row::Var(0))
                .chain(VAR_GROUPS.iter().map(|&g| Row::VarGroup(g, l.iter().filter(|v| var_group(v) == g).count())).filter(|r| matches!(r, Row::VarGroup(_, n) if *n > 0)))
                .collect(),
        };
        return;
    }
    let Some(kind) = m.at else {
        m.rows = match m.section {
            Some(k) => {
                let h = *HERE.lock().unwrap();
                SECTIONS[k].2.iter().filter(|&&i| applies(i, &h)).map(|&i| item_row(i)).collect()
            }
            None => std::iter::once(Row::Search).chain((0..TOP).map(Row::Section)).chain(TRACKED.load(Ordering::Relaxed).then_some(Row::Action(32))).collect(),
        };
        return;
    };
    if let Some(l) = &m.list {
        m.rows = l.iter().map(|&i| Row::Leaf(i)).collect();
        return;
    }
    let entries = &m.cats[kind as usize];
    let d = m.path.len();
    let mut groups: Vec<(String, usize, usize)> = Vec::new();
    let mut leaves = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if e.path.len() <= d || e.path[..d] != m.path[..] {
            continue;
        }
        if e.path.len() == d + 1 {
            leaves.push(i);
            continue;
        }
        match groups.last_mut() {
            Some(g) if g.0 == e.path[d] => {
                g.1 += 1;
                g.2 = i;
            }
            _ => groups.push((e.path[d].clone(), 1, i)),
        }
    }
    let tools: &[usize] = if kind == Kind::Prop && d == 0 { &[226, 227, 228, 229] } else { &[] };
    m.rows = tools.iter().map(|&i| Row::Action(i)).chain(groups.into_iter().map(|(t, n, i)| if n == 1 { Row::Leaf(i) } else { Row::Group(t, n) })).chain(leaves.into_iter().map(Row::Leaf)).collect();
}

fn group_label(t: &str) -> String {
    VEHICLE_CLASSES.iter().map(|c| c.1).chain(["Other", "Unnamed", "All weapons", "Special variants"]).chain(crate::weapons::KINDS.iter().map(|k| k.1)).chain(PEOPLE_WORDS).chain(crate::animal::GROUPS).chain(PROP_GROUPS).chain(crate::outfit::WORDS).find(|c| c == &t).map_or_else(|| t.to_string(), |c| tr(c).to_string())
}


fn row_label(m: &Menu, r: &Row) -> String {
    match r {
        Row::Group(t, n) => format!("{}  \u{25b8}  ({n})", group_label(t)),
        Row::Leaf(i) if matches!(m.at, Some(Kind::Wardrobe | Kind::Look)) => m.at.and_then(|k| m.cats[k as usize].get(*i)).map_or(String::new(), |e| {
            if crate::outfit::is_worn(e.hash as u32) { format!("{}: on", e.name) } else { e.name.clone() }
        }),
        Row::Leaf(i) => m.at.and_then(|k| m.cats[k as usize].get(*i)).map_or(String::new(), |e| {
            if m.at == Some(Kind::Vehicle) && crate::spawn::has_unique_variants(e.hash) { format!("{}  +", e.name) } else { e.name.clone() }
        }),
        Row::Var(0) => tr("Default (traffic look)").into(),
        Row::Var(k) => m.var.as_ref().and_then(|v| v.1.get(k - 1)).map_or(String::new(), |v| v.0.trim_start_matches("decal: ").trim_start_matches("paint: ").replace('_', " ")),
        Row::VarGroup(g, n) => format!("{}  \u{25b8}  ({n})", tr(g)),
        Row::Section(k) => format!("{}  \u{25b8}", tr(SECTIONS[*k].0)),
        Row::Search => tr("Search").into(),
        Row::Slot(k) => named(Named::Place, *k, crate::positions::label(*k)),
        Row::Saved(k) => named(Named::Person, *k, crate::people::saved_label(*k)),
        Row::Num(i) => crate::values::num(*i).map_or(String::new(), |n| format!("{}: {}", crate::values::label(&n), crate::values::shown(*i))),
        Row::Fine(k) => crate::values::fine_label(m.fine.unwrap_or(0), *k),
        Row::Car(k) if let Some(p) = open_pages(m) => m.cars.as_ref().and_then(|c| c.1.get(*k)).map_or(String::new(), |c| (p.label)(c.0, &c.1)),
        Row::Car(k) => m.cars.as_ref().and_then(|c| c.1.get(*k)).map_or(String::new(), |c| {
            match m.cars.as_ref().map(|c| c.0) {
                Some(160) if *k >= 2 && crate::outfit::is_now(*k - 2) => format!("{}: on", c.1),
                Some(173 | 175) if crate::outfit::is_worn(c.0 as u32) => format!("{}: on", c.1),
                Some(172) => match *k {
                    0 => tr("Next look").to_string(),
                    1 => tr("Previous look").to_string(),
                    k if crate::outfit::look_is_now(k - 2) => format!("{}: on", named(Named::Look, k - 2, crate::outfit::look_label(k - 2))),
                    k => named(Named::Look, k - 2, crate::outfit::look_label(k - 2)),
                },
                _ => c.1.clone(),
            }
        }),
        Row::Pick(w, k) => {
            let h = *HERE.lock().unwrap();
            let (name, active) = match (*w, k.checked_sub(1)) {
                (_, None) => (tr("Natural (game decides)"), if *w == 0 { crate::character::BOND.load(Ordering::Relaxed) } else { crate::character::TEMPER[*w - 1].load(Ordering::Relaxed) } == 0),
                (0, Some(s)) => (if s == 1 && h.partners { "Partners in Crime" } else { crate::character::STATES[s] }, crate::character::BOND.load(Ordering::Relaxed) == *k),
                (_, Some(t)) => (crate::character::TEMPERS[t], crate::character::TEMPER[*w - 1].load(Ordering::Relaxed) == *k),
            };
            if active { format!("{name}: {}", tr("on")) } else { name.into() }
        }
        Row::Action(i) => match *i {
            0..=2 => format!("{}  \u{25b8}  ({})", tr(ROOT[*i]), m.cats[*i].len()),
            7 | 20 | 21 | 34 | 89 => format!("{}  \u{25b8}", tr(ROOT[*i])),
            50 => format!("{}: {}  \u{25b8}", tr(ROOT[50]), HERE.lock().unwrap().bond),
            65 | 79 => format!("{}: {}  \u{25b8}", tr(ROOT[*i]), HERE.lock().unwrap().tempers[usize::from(*i == 79)]),
            25 => format!("{}: {}", tr(ROOT[25]), if crate::wanted::NEVER.load(std::sync::atomic::Ordering::Relaxed) { tr("on") } else { tr("off") }),
            26..=28 => {
                let f = [&crate::player::GOD, &crate::player::AMMO, &crate::player::STAMINA][*i - 26];
                format!("{}: {}", tr(ROOT[*i]), if f.load(std::sync::atomic::Ordering::Relaxed) { tr("on") } else { tr("off") })
            }
            h @ 7910..=7919 => crate::handling::label(h),
            t @ (105 | 106) => crate::toggles::level_label(t - 105),
            143 => crate::toggles::vignette_label(),
            crate::race::ID => crate::race::label(),
            LOWER_DETAIL => format!("{}: {}", tr("Add lower detail"), if crate::outfit::lower_add() { "on" } else { "off" }),
            PARTNER_SET => crate::swap::partner_label(),
            PARTNER_CLEAR => crate::swap::PARTNER_CLEAR_LABEL.into(),
            t @ crate::director::BASE..crate::director::END => crate::director::label(t),
            t @ crate::actions::BASE..crate::actions::END => crate::actions::label(t),
            t @ crate::dances::BASE..crate::dances::END => crate::dances::label(t),
            t @ crate::moves::BASE..crate::moves::END => crate::moves::label(t),
            t @ crate::height::BASE..crate::height::END => crate::height::label(t),
            t @ crate::robbery::BASE..crate::robbery::END => crate::robbery::label(t),
            t @ crate::racers::BASE..crate::racers::END => crate::racers::label(t),
            t @ crate::storyx::BASE..crate::storyx::END => crate::storyx::label(t),
            t @ crate::combat::BASE..crate::combat::END => crate::combat::label(t),
            t @ crate::worldx::EXT_BASE..crate::worldx::EXT_END => crate::worldx::ext_label(t),
            t @ crate::trainerz::BASE..crate::trainerz::END => crate::trainerz::label(t),
            t @ crate::trainerq::BASE..crate::trainerq::END => crate::trainerq::label(t),
            t @ crate::trainerp::BASE..crate::trainerp::END => crate::trainerp::label(t),
            t @ crate::randevents::BASE..crate::randevents::END => crate::randevents::label(t),
            t @ crate::plugin::BASE..crate::plugin::END => crate::plugin::label(t),
            t @ crate::bodyscale::ACTIONS..crate::bodyscale::RESET => crate::bodyscale::label(t),
            crate::bodyscale::RESET => tr("Reset body sizes").into(),
            t @ crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => crate::bodyscale::face_label(t),
            crate::bodyscale::FACE_RESET => tr("Reset face").into(),
            t if t == crate::bodyscale::CLIP[2] => "Restore all worn pieces".into(),
            t if crate::bodyscale::CLIP.contains(&t) => crate::bodyscale::clip_label(t),
            t if crate::bodyscale::SKIN.contains(&t) => crate::bodyscale::skin_label(t),
            144 => crate::fov::label(),
            145 => tr("Reset field of view").into(),
            146 => crate::hide::label(),
            180 => tr("Unstick me").into(),
            181 => format!("{}  \u{25b8}", tr("Dances & emotes")),
            190 => format!("{}  \u{25b8}", tr("Pick a weapon")),
            191 => format!("{}: {}", tr("Carry every weapon"), if crate::weapons::CARRY.load(Ordering::Relaxed) { "on" } else { "off" }),
            192 => format!("{}: {}", tr("No bullet spread"), if crate::weapons::NO_SPREAD.load(Ordering::Relaxed) { "on" } else { "off" }),
            193 => format!("{}: {}", tr("Nuke bullets"), if crate::weapons::NUKE.load(Ordering::Relaxed) { "on" } else { "off" }),
            194 => tr("Clean weapon").into(),
            195 => format!("{}: {}", tr("No weapon wear"), if crate::weapons::NO_WEAR.load(Ordering::Relaxed) { "on" } else { "off" }),
            196 => format!("{}: {}", tr("Teleport gun"), if crate::weapons::TELEPORT.load(Ordering::Relaxed) { "on" } else { "off" }),
            197 => tr("Save my weapons").into(),
            198 => format!("{} ({})", tr("Give back saved weapons"), tr("{n} saved").replacen("{n}", &crate::weapons::saved_count().to_string(), 1)),
            199 => tr("Refill all ammo").into(),
            200 => tr("Remove all weapons").into(),
            201 => crate::weapons::fun_label(),
            183 => format!("{}  \u{25b8}", tr("Body shape")),
            202 => format!("{}  \u{25b8}", tr("Customise")),
            203 => crate::vehicle::air_label(),
            204 => tr("Get into the nearest vehicle").into(),
            205 => crate::vehicle::tyres_label(),
            206 => crate::custom::neon_label(),
            207 => crate::vehicle::dents_label(),
            208 => tr("Mark my vehicle on the map").into(),
            209 => tr("Remove mark").into(),
            k @ 210..=218 => crate::music::label(k - 210),
            219 => crate::flycar::label(),
            220 => crate::sky::date_label(false),
            221 => crate::sky::date_label(true),
            222 => tr("Lightning flash").into(),
            226 => format!("{}  \u{25b8}", tr("Search")),
            227 => format!("{}  \u{25b8}  ({})", tr("Recently used"), crate::props::recent().len()),
            228 => format!("{} ({})", tr("Delete last"), tr("{n} out").replacen("{n}", &crate::props::count().to_string(), 1)),
            229 => tr("Delete all mine").into(),
            230 => format!("{}  \u{25b8}", tr("Interiors")),
            231 => format!("{}  \u{25b8}", tr("Minigame maps")),
            232 => tr("Skip mission").into(),
            233 => tr("Heal bodyguards").into(),
            234 => format!("{}  \u{25b8}", crate::people::guard_weapon_label()),
            235 => format!("{}  \u{25b8}", tr("NPCs near me")),
            242 => format!("{}  \u{25b8}", tr("Play as an animal")),
            k @ 260..=268 => if (262..=264).contains(&k) { crate::people::GUARD_PRESETS[k - 260].0.into() } else { tr(crate::people::GUARD_PRESETS[k - 260].0).into() },
            269 => format!("{}  \u{25b8}", tr("Pick from every model")),
            270 => crate::people::guard_god_label(),
            243 => tr("Own all wearable outfits").into(),
            245 => crate::darner::label(),
            247 => tr("Into the nearest train").into(),
            248 => if BACKED.load(Ordering::Relaxed) { tr("Go forward again").into() } else { tr("Go back to where I was").into() },
            246 => format!("{}: {}", tr(crate::toggles::NAMES[crate::toggles::FAST_OPENING]), if crate::toggles::is_on(crate::toggles::FAST_OPENING) { "on" } else { "off" }),
            244 => format!("{}: {}", tr(crate::toggles::NAMES[crate::toggles::POS_FPS]), if crate::toggles::is_on(crate::toggles::POS_FPS) { "on" } else { "off" }),
            241 => format!("{} ({})", tr("Clear chaos vehicles"), crate::world::chaos_cars()),
            k @ 236..=240 => format!("{}: {}", tr(crate::toggles::NAMES[crate::toggles::HOSTILE + k - 236]), if crate::toggles::is_on(crate::toggles::HOSTILE + k - 236) { "on" } else { "off" }),
            k @ 223..=225 => format!("{}: {}", tr(crate::toggles::NAMES[crate::toggles::NO_TRAINS + k - 223]), if crate::toggles::is_on(crate::toggles::NO_TRAINS + k - 223) { "on" } else { "off" }),
            148 => crate::speed::slow_label(),
            149 => crate::speed::stop_label(),
            150 => tr("Reset speed").into(),
            160 => format!("{}  \u{25b8}", tr("Outfits")),
            170 => format!("{}  \u{25b8}", tr("Wardrobe")),
            171 => format!("{}  \u{25b8}", tr("Appearance")),
            172 => format!("{}  \u{25b8}", tr("Saved looks")),
            174 => format!("{}: {}", tr("Invisible body"), if crate::outfit::invisible() { "on" } else { "off" }),
            173 => format!("{}  \u{25b8}", tr("What you wear")),
            175 => format!("{}  \u{25b8}", tr("Skin pieces")),
            k @ 151..=158 => crate::toggles::graphics_label(k - 151),
            159 => tr("Reset colours").into(),
            161 => format!("{}: {}", tr(crate::toggles::NAMES[crate::toggles::HIDE_PROMPTS]), if crate::toggles::is_on(crate::toggles::HIDE_PROMPTS) { "on" } else { "off" }),
            MNK => crate::larp::mnk_label(),
            k @ TOGGLE.. => format!("{}: {}", tr(crate::toggles::NAMES[k - TOGGLE]), if crate::toggles::is_on(k - TOGGLE) { tr("on") } else { tr("off") }),
            40 => if HERE.lock().unwrap().locked { tr("Unlock car") } else { tr("Lock car") }.into(),
            41 => format!("{}: {}", tr(ROOT[41]), tr(crate::toggles::WEATHERS[crate::toggles::WEATHER.load(Ordering::Relaxed) as usize % crate::toggles::WEATHERS.len()].0)),
            31 => format!("{}: {}", tr(ROOT[31]), time_label()),
            12 => format!("{}: {}", tr(ROOT[12]), tr(DIRTS.get(DIRT.load(Ordering::Relaxed).wrapping_sub(1)).map_or("game", |d| d.0))),
            90 => tr("Put your clothes back on").into(),
            83 => crate::jiggle::label(0),
            84 => crate::jiggle::label(1),
            94..=96 => crate::body::label(*i - 94),
            92 => format!("{}: {}", tr(ROOT[92]), key_name(KEY_OPEN.load(Ordering::Relaxed))),
            93 => format!("{}: {}", tr(ROOT[93]), key_name(KEY_ACT.load(Ordering::Relaxed))),
            99 => format!("{}: {}", tr(ROOT[99]), crate::hotkey::pad_label(crate::hotkey::pad_choice())),
            8 => format!("{}: {}", tr(ROOT[8]), crate::hotkey::pad_label(crate::hotkey::act_choice())),
            85 => match crate::wallet::BALANCES.lock().unwrap().as_str() {
                "" => format!("{}: {}", tr(ROOT[85]), tr("reading...")),
                b => format!("{}: {b}", tr(ROOT[85])),
            },
            68 => crate::car::lights_label(),
            72 => format!("{}: {}", tr(ROOT[72]), if crate::car::AUTOPILOT.load(Ordering::Relaxed) { tr("on") } else { tr("off") }),
            70 => format!("{}: {}", tr(ROOT[70]), if crate::car::HAZARDS.load(Ordering::Relaxed) { tr("on") } else { tr("off") }),
            52 => match HERE.lock().unwrap().crime {
                0 => format!("{}: {}", tr(ROOT[52]), tr("none")),
                n => format!("{}: {n} / 6", tr(ROOT[52])),
            },
            64 => format!("{}: {}", tr(ROOT[64]), QUICK_PICKS.get(QUICK.load(Ordering::Relaxed).wrapping_sub(1)).map_or(tr("none"), |q| q.0)),
            45 => format!("{}: {}  \u{25b8}  ({})", tr(ROOT[45]), crate::people::model_name(), m.cats[3].len()),
            46 => crate::people::count_label(),
            54 => crate::people::near_label(),
            47 => crate::people::squad_label(),
            66 => crate::people::guard_count_label(),
            55 => crate::esp::label(),
            60 => format!("{}: {}", tr(ROOT[60]), if crate::outfit::active() { tr("on") } else { tr("off") }),
            61 => format!("{}: {}", tr(ROOT[61]), if crate::outfit::guards_bare() { tr("on") } else { tr("off") }),
            42 => format!("{}: {}", tr("Menu"), tr(CORNERS[CORNER.load(Ordering::Relaxed) % 4])),
            98 => format!("{}: {}", tr(ROOT[98]), crate::lang::name()),
            9 if !HERE.lock().unwrap().waypoint => format!("{} {}", tr(ROOT[9]), tr("(none set)")),
            32 if TRACKED.load(Ordering::Relaxed) => format!("{}  \u{25cf}  {}", tr(ROOT[32]), tr("advanced tracker in this car")),
            _ => tr(ROOT[*i]).to_string(),
        },
    }
}

fn owned_cars(g: &Game) -> Vec<(u64, String)> {
    let Ok(ped) = crate::game::player_ped(g) else { return Vec::new() };
    let all = crate::garage::items(g, ped);
    let text = |f: &str| crate::props::data_text(f).unwrap_or_default();
    let models: std::collections::HashMap<u32, String> =
        text("vehicle-names.txt").lines().map(|n| (crate::garage::joaat(&format!("vehiclespec_{n}_base_spec_item")), n.to_string())).collect();
    let places: std::collections::HashMap<u32, String> =
        text("property-names.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).filter_map(|(h, n)| Some((u32::from_str_radix(h, 16).ok()?, n.to_string()))).collect();
    let garages = crate::garage::garages(&all);
    crate::garage::cars(&all)
        .into_iter()
        .map(|c| {
            let model = models.get(&c.hash).cloned().unwrap_or_else(|| format!("{:08x}", c.hash));
            let place = garages.iter().find(|gr| gr.item == c.parent).map_or_else(|| tr("active car").to_string(), |gr| places.get(&gr.property).cloned().unwrap_or_else(|| format!("{} {:08x}", tr("garage"), gr.property)));
            (c.ptr, format!("{model}  @ {place}"))
        })
        .collect()
}

fn me(g: &Game) -> Option<(u64, [f32; 3], [f32; 2])> {
    let ped = player_ped(g).ok()?;
    let (p, rot) = (world_position(ped)?, read::<[[f32; 4]; 3]>(ped + 0x40)?);
    Some((ped, p, [rot[1][0], rot[1][1]]))
}

pub(crate) fn spawn_unique(g: &Game, name: &str, hash: u64, size: f32, set: &str, item: u32, preset: bool) -> String {
    let r = spawn_entry(g, Kind::Vehicle, name, hash, size);
    if preset {
        let v = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
        let n = if v != 0 { crate::spawn::apply_vehicle_preset(g, v, item) } else { 0 };
        if n > 0 {
            crate::pegasus::adopt(g, v, name);
        }
        return if n > 0 { format!("{r}, {set}") } else { format!("{r} ({set} {})", tr("not applied")) };
    }
    let v = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
    let ok = v != 0 && crate::spawn::install_item(g, v, item);
    if ok {
        // the installed set must not bring a tracker back
        crate::pegasus::adopt(g, v, name);
    }
    if ok { format!("{r}, {set}") } else { format!("{r} ({set} {})", tr("not installed")) }
}

/// A vehicle picked from the list or typed with /car: spawn_entry with the spawn options of
/// trainerz.rs (remove the car spawned before, sit in, every upgrade). Variant and upgrade
/// respawns, unique looks, saved presets and cheats keep plain spawn_entry: they choose the look.
pub(crate) fn spawn_vehicle_picked(g: &Game, name: &str, hash: u64, size: f32) -> String {
    crate::trainerz::before_vehicle_spawn(g);
    let before = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    let r = spawn_entry(g, Kind::Vehicle, name, hash, size);
    let v = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    match me(g) {
        Some((ped, ..)) if v != 0 && v != before && crate::spawn::is_live_vehicle(g, v) => r + &crate::trainerz::after_vehicle_spawn(g, ped, v),
        _ => r,
    }
}

pub(crate) fn spawn_entry(g: &Game, kind: Kind, name: &str, hash: u64, size: f32) -> String {
    let Some((_, p, f)) = me(g) else { return tr("no player").into() };
    let Some(model) = crate::spawn::model_by_hash(g, hash) else {
        if kind == Kind::Prop {
            return tr("{name}: not loaded around here; try near where the game uses it").replacen("{name}", name, 1);
        }
        return tr("{name}: not in this build").replacen("{name}", name, 1);
    };
    let ahead = match kind {
        Kind::Prop => 1.5 + size / 2.0,
        Kind::Building => 6.0 + size / 2.0,
        Kind::Vehicle | Kind::Person | Kind::Wardrobe | Kind::Look | Kind::Weapon => 2.5 + size / 2.0,
    };
    let centre = [p[0] + f[0] * ahead, p[1] + f[1] * ahead];
    if kind == Kind::Vehicle {
        let bottom = crate::spawn::model_info(g, model).and_then(|mi| crate::mem::read::<f32>(mi + 0x38)).unwrap_or(-0.5);
        let at = [centre[0], centre[1], p[2] - 1.0 - bottom + 0.05];
        let dir = [-f[1], f[0]];
        if let Some(v) = crate::spawn::spawn_vehicle_real(g, model, at, dir) {
            crate::nap(std::time::Duration::from_millis(1500));
            crate::spawn::vehicle_to_world(g, v, at, dir);
            crate::pegasus::adopt(g, v, name);
            if crate::vehicle::air_start(g, v, model) {
                return tr("spawned {name} in the air").replacen("{name}", name, 1);
            }
            return tr("spawned {name} (drivable)").replacen("{name}", name, 1);
        }
    }
    let dir = if kind == Kind::Vehicle { [-f[1], f[0]] } else { [-f[0], -f[1]] };
    match crate::spawn::spawn_centered(g, model, centre, p[2] - 1.0, dir) {
        Some(o) => {
            crate::props::remember(o);
            if kind == Kind::Prop {
                crate::props::used(hash);
                let n = crate::props::count();
                if n > 50 {
                    return tr("spawned {name}; {n} props of yours are out: many slow the game (Delete all mine)").replacen("{name}", name, 1).replacen("{n}", &n.to_string(), 1);
                }
            }
            if kind == Kind::Vehicle { tr("spawned {name} (static: the real spawn failed)").replacen("{name}", name, 1) } else { tr("spawned {name}").replacen("{name}", name, 1) }
        }
        None => tr("{name}: spawn failed (see log)").replacen("{name}", name, 1),
    }
}

fn bring_nearest_vehicle(g: &Game, ped: u64, p: [f32; 3], f: [f32; 2]) -> String {
    let ptr = |a: u64| read::<u64>(a).filter(|&v| crate::mem::ptr_ok(v)).unwrap_or(0);
    let pool = ptr(g.base + g.build.offsets.entity_pools + 2 * 8);
    let (storage, elem, n, flags, occ) = (ptr(pool), u64::from(read::<u32>(pool + 8).unwrap_or(0)), read::<u32>(pool + 0xc).unwrap_or(0), ptr(pool + 0x28), read::<u32>(pool + 0x30).unwrap_or(0));
    let mut best: Option<(f32, u64)> = None;
    for i in 0..u64::from(n) {
        if read::<u32>(flags + i * 4).unwrap_or(0) & occ != occ { continue }
        let v = storage + i * elem;
        let Some(q) = world_position(v) else { continue };
        let d = (q[0] - p[0]).hypot(q[1] - p[1]);
        if (3.0..400.0).contains(&d) && best.is_none_or(|b| d < b.0) { best = Some((d, v)) }
    }
    let Some((d, v)) = best else { return tr("no vehicle within 400 m").into() };
    let name = read::<u64>(ptr(v + 0x20) + 0x60).unwrap_or(0);
    let to = [p[0] + f[0] * 4.0, p[1] + f[1] * 4.0, p[2] + 0.3];
    let ok = crate::spawn::teleport(g, v, to);
    let _ = ped;
    log!("menu: brought vehicle {v:#x} (model {name:016x}) from {d:.0} m: {ok}");
    if ok { tr("brought a vehicle from {d} m (F to enter)").replacen("{d}", &format!("{d:.0}"), 1) } else { tr("teleport failed").into() }
}

pub(crate) fn run_action(g: &Game, i: usize) -> String {
    if i == 98 {
        return crate::lang::step(true);
    }
    let Some((ped, p, f)) = me(g) else { return tr("no player").into() };
    match i {
        h @ 7910..=7919 => crate::handling::step(g, h, true),
        t @ (105 | 106) => crate::toggles::cycle_level(t - 105),
        143 => crate::toggles::step_vignette(true),
        crate::race::ID => format!("{} {}", tr("Race: accept any car"), if crate::race::toggle() { tr("on") } else { tr("off") }),
        LOWER_DETAIL => format!("{} {}", tr("Add lower detail"), if crate::toggles::toggle(crate::toggles::NO_LOWER) { tr("off") } else { tr("on") }),
        t @ crate::director::BASE..crate::director::END => crate::director::activate(g, t),
        t @ crate::actions::BASE..crate::actions::END => crate::actions::activate(g, t),
        t @ crate::dances::BASE..crate::dances::END => crate::dances::activate(g, t),
        t @ crate::moves::BASE..crate::moves::END => crate::moves::activate(g, t),
        t @ crate::height::BASE..crate::height::END => crate::height::step(g, t, true),
        t @ crate::robbery::BASE..crate::robbery::END => crate::robbery::activate(g, t),
        t @ crate::racers::BASE..crate::racers::END => crate::racers::activate(g, t),
        t @ crate::storyx::BASE..crate::storyx::END => crate::storyx::activate(g, t),
        t @ crate::combat::BASE..crate::combat::END => crate::combat::activate(g, t),
        t @ crate::worldx::EXT_BASE..crate::worldx::EXT_END => crate::worldx::ext_activate(g, t),
        t @ crate::trainerz::BASE..crate::trainerz::END => crate::trainerz::activate(g, t, true),
        t @ crate::trainerq::BASE..crate::trainerq::END => crate::trainerq::activate(g, t, true),
        t @ crate::trainerp::BASE..crate::trainerp::END => crate::trainerp::activate(g, t, true),
        t @ crate::randevents::BASE..crate::randevents::END => crate::randevents::activate(g, t),
        t @ crate::plugin::BASE..crate::plugin::END => crate::plugin::activate(t),
        t @ crate::bodyscale::ACTIONS..crate::bodyscale::RESET => crate::bodyscale::step(g, t, true),
        crate::bodyscale::RESET => crate::bodyscale::reset(g),
        t @ crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => crate::bodyscale::face_step(g, t, true),
        crate::bodyscale::FACE_RESET => crate::bodyscale::face_reset(g),
        t if t == crate::bodyscale::CLIP[2] => crate::outfit::restore_all(g),
        t if crate::bodyscale::CLIP.contains(&t) => crate::bodyscale::clip_step(t, true),
        t if crate::bodyscale::SKIN.contains(&t) => crate::bodyscale::skin_run(g, t),
        t if t == TOGGLE + crate::toggles::JETPACK && !crate::toggles::is_on(crate::toggles::JETPACK) && crate::toggles::in_vehicle() => tr("get out of the car first").into(),
        PARTNER_SET => crate::swap::set_partner(g),
        PARTNER_CLEAR => crate::swap::clear_partner(),
        144 => crate::fov::step(g.base, true),
        145 => crate::fov::reset(),
        146 => crate::hide::toggle(),
        180 => crate::unstick::run(),
        191 => crate::weapons::toggle_carry(g),
        203 => crate::vehicle::toggle_air(),
        204 => crate::vehicle::get_in(g),
        205 => crate::vehicle::toggle_tyres(g),
        206 => crate::custom::toggle_neon(g),
        207 => crate::vehicle::toggle_dents(g),
        208 => crate::vehicle::mark(g),
        209 => crate::vehicle::unmark(),
        k @ 210..=218 => crate::music::run(k - 210),
        219 => crate::flycar::toggle(),
        220 => crate::sky::set_date(),
        221 => crate::sky::old_date(),
        222 => crate::sky::lightning(),
        228 => crate::props::delete_last(),
        229 => crate::props::delete_all(),
        232 => crate::mission::skip_mission(g),
        233 => crate::people::heal_guards(),
        241 => crate::world::clear_chaos(g),
        243 => crate::owned::own_all(g),
        k @ 260..=268 => crate::people::preset_squad(g, k - 260),
        270 => crate::people::toggle_guard_god(),
        245 => crate::darner::next(),
        247 => crate::vehicle::into_train(g),
        248 => go_back(g),
        246 if !crate::mission::opening_ok() => format!("{}: {}", tr(crate::toggles::NAMES[crate::toggles::FAST_OPENING]), tr("this game version's code is not the one expected")),
        246 => format!("{} {}", tr(crate::toggles::NAMES[crate::toggles::FAST_OPENING]), if crate::toggles::toggle(crate::toggles::FAST_OPENING) { tr("on") } else { tr("off") }),
        244 => format!("{} {}", tr(crate::toggles::NAMES[crate::toggles::POS_FPS]), if crate::toggles::toggle(crate::toggles::POS_FPS) { tr("on") } else { tr("off") }),
        k @ 236..=240 => chaos_switch(crate::toggles::HOSTILE + k - 236),
        k @ 223..=225 => format!("{} {}", tr(crate::toggles::NAMES[crate::toggles::NO_TRAINS + k - 223]), if crate::toggles::toggle(crate::toggles::NO_TRAINS + k - 223) { tr("on") } else { tr("off") }),
        192 => crate::weapons::toggle_spread(g),
        193 => crate::weapons::toggle_nuke(),
        194 => crate::weapons::clean(),
        195 => crate::weapons::toggle_wear(),
        196 => crate::weapons::toggle_teleport(),
        197 => crate::weapons::save(g),
        198 => crate::weapons::restore(g),
        199 => crate::weapons::refill(g),
        200 => crate::weapons::remove_all(g),
        201 => crate::weapons::step_fun(true),
        148 => crate::speed::slow_motion(),
        149 => crate::speed::stop(),
        150 => crate::speed::reset(),
        174 => crate::outfit::toggle_invisible(g),
        k @ 151..=158 => crate::toggles::step_graphics(k - 151, true),
        159 => crate::toggles::reset_graphics(),
        161 => format!("{} {}", tr(crate::toggles::NAMES[crate::toggles::HIDE_PROMPTS]), if crate::toggles::toggle(crate::toggles::HIDE_PROMPTS) { tr("on") } else { tr("off") }),
        MNK => crate::larp::toggle_mnk(),
        k @ TOGGLE.. => format!("{} {}", tr(crate::toggles::NAMES[k - TOGGLE]), if crate::toggles::toggle(k - TOGGLE) { tr("on") } else { tr("off") }),
        40 => match crate::vehx::mine_or_nearest(g, 3.0) {
            Some(v) => {
                let base = g.base;
                let r = crate::scriptthread::call(move || {
                    use crate::scriptthread::native;
                    let h = crate::scriptthread::handle_of(base, v);
                    let locked = native(0xB0DB_962C_3798_02EB, &h).is_some_and(|r| r[0] as u32 > 1);
                    native(0xF8A2_AA26_6908_7595, &[h[0], h[1], if locked { 1 } else { 2 }]);
                    native(0xB0DB_962C_3798_02EB, &h).map(|r| r[0] as u32)
                })
                .flatten();
                match r {
                    Some(s) => {
                        HERE.lock().unwrap().locked = s > 1;
                        if s > 1 { format!("{} ({s})", tr("car locked")) } else { format!("{} ({s})", tr("car unlocked")) }
                    }
                    None => tr("could not lock").into(),
                }
            }
            None => tr("get in or next to a car first").into(),
        },
        41 => crate::toggles::next_weather(),
        83 => crate::jiggle::cycle(g, 0),
        84 => crate::jiggle::cycle(g, 1),
        94..=96 => crate::body::step(i - 94, true),
        97 => crate::body::apply(g),
        85 => {
            crate::wallet::refresh(g);
            crate::wallet::BALANCES.lock().unwrap().clone()
        }
        86 => {
            static ARMED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            if !ARMED.lock().unwrap().take().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3)) {
                *ARMED.lock().unwrap() = Some(std::time::Instant::now());
                return tr("Press again to empty the bank (the money is gone for good)").into();
            }
            crate::wallet::empty_bank(g)
        }
        87 => crate::wanted::max_out(g, ped),
        88 => crate::people::copy_nearest(g),
        91 => {
            static ARMED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            if !ARMED.lock().unwrap().take().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3)) {
                *ARMED.lock().unwrap() = Some(std::time::Instant::now());
                return tr("Press again to unload worldsmith (back after a game restart)").into();
            }
            request_unload()
        }
        92 => format!("{}: {}", tr("open the menu"), key_name(next_key(&KEY_OPEN, &KEY_ACT))),
        93 => format!("{}: {}", tr("act on a prompt"), key_name(next_key(&KEY_ACT, &KEY_OPEN))),
        99 => format!("{}: {}", tr(ROOT[99]), crate::hotkey::step_pad(true)),
        8 => format!("{}: {}", tr(ROOT[8]), crate::hotkey::step_act(true)),
        89 => (0..crate::people::SAVED_COUNT).map(crate::people::saved_label).collect::<Vec<_>>().join(" | "),
        67 => crate::car::engine(),
        68 => crate::car::lights(),
        69 => crate::car::doors(),
        70 => crate::car::hazards(),
        71 => crate::car::bring_mine(g),
        72 => crate::car::autopilot(g),
        73 => crate::world::kill_near(g),
        74 => crate::world::nuke(g),
        75 => crate::world::clear_area(g),
        76 => crate::swap::switch_lead(),
        77 => crate::swap::play_nearest(g),
        78 => crate::swap::back_to_me(),
        81 => crate::swap::play_as(g, QUICK_PICKS[1].1, "Vicki"),
        82 => crate::swap::play_as(g, QUICK_PICKS[0].1, "Mandy"),
        44 => crate::people::spawn(g),
        63 => crate::people::spawn_enemies(g),
        57 => crate::outfit::next_outfit(g),
        58 => crate::outfit::remove_piece(g),
        59 => crate::outfit::put_back(g),
        60 => crate::outfit::toggle(g),
        61 => crate::outfit::toggle_guards(g),
        46 => crate::people::cycle_count(),
        47 => crate::people::bodyguards(g),
        66 => crate::people::cycle_guard_count(),
        48 => crate::people::dismiss(g),
        49 => crate::people::give_weapons(g),
        51 => crate::character::armour(g),
        52 => crate::wanted::next_crime_tier(),
        53 => match crate::spawn::route_end(&crate::spawn::MISSION_GPS_SLOTS) {
            Some([x, y, _]) => teleport_xy(g, ped, x, y, tr("the mission objective")),
            None => tr("no mission route on the GPS").into(),
        },
        54 => crate::people::act_on_nearby(g),
        55 => crate::esp::cycle(),
        62 => crate::mission::skip(),
        42 => {
            let c = (CORNER.load(Ordering::Relaxed) + 1) % 4;
            CORNER.store(c, Ordering::Relaxed);
            format!("{}: {}", tr("Menu"), tr(CORNERS[c]))
        }
        3 => bring_nearest_vehicle(g, ped, p, f),
        23 => crate::wanted::clear_all(),
        24 => {
            let n = crate::wanted::level(g, ped).unwrap_or(0) + 1;
            if !crate::wanted::set_level(g, ped, n) {
                return tr("could not set the wanted level").into();
            }
            crate::nap(std::time::Duration::from_millis(500));
            match crate::wanted::level(g, ped).unwrap_or(0) {
                0 => tr("wanted level stays 0 (never wanted or police ignore me is on)").into(),
                now => format!("{} {now}", tr("wanted level")),
            }
        }
        25 => {
            let on = !crate::wanted::NEVER.load(std::sync::atomic::Ordering::Relaxed);
            crate::wanted::set_never(g, ped, on);
            format!("{} {}", tr("never wanted"), if on { tr("on") } else { tr("off") })
        }
        26..=28 => {
            let f = [&crate::player::GOD, &crate::player::AMMO, &crate::player::STAMINA][i - 26];
            let on = !f.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
            match i {
                26 => crate::player::set_god(g, ped, on),
                27 => crate::player::set_ammo(g, ped, on),
                _ => crate::player::set_stamina(g, ped, on),
            }
            format!("{} {}", tr(ROOT[i]), if on { tr("on") } else { tr("off") })
        }
        29 => if crate::player::heal(g, ped) { tr("healed").into() } else { tr("could not heal").into() },
        30 => match crate::vehx::mine_or_nearest(g, 3.0) {
            Some(v) if crate::player::fix_car(g, v) => tr("car repaired").into(),
            _ => tr("get in or next to a car first").into(),
        },
        31 => time_of_day(g, true),
        32 => match crate::vehx::mine_or_nearest(g, 3.0) {
            Some(v) => match crate::spawn::clear_slot(g, v, crate::spawn::TRACKER_SLOT) {
                0 => tr("this car has no tracker").into(),
                _ => tr("tracker removed").into(),
            },
            None => tr("get in or next to a car first").into(),
        },
        22 => match crate::vehx::mine_or_nearest(g, 3.0) {
            Some(veh) => crate::garage::make_active(g, ped, veh).unwrap_or_else(|e| format!("{}: {e}", tr("not made yours"))),
            None => tr("get in a car first").into(),
        },
        4 => {
            crate::props::remove_last();
            tr("removed last spawn").into()
        }
        5 | 6 => {
            let (e, car) = carried(g, ped);
            left(g, e);
            let p = if car { crate::game::world_position(e).unwrap_or(p) } else { p };
            let to = if i == 5 { [p[0] + f[0] * 50.0, p[1] + f[1] * 50.0, p[2]] } else { [p[0], p[1], p[2] + 20.0] };
            if !crate::spawn::teleport(g, e, to) {
                return tr("teleport failed").into();
            }
            if car && i == 5 {
                crate::scriptthread::entity_cmd(g.base, e, crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[0, 0, 0]);
            }
            format!("{}{}", tr(ROOT[i]), if car { tr(", with your car") } else { "" })
        }
        80 => {
            static ARMED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            let armed = ARMED.lock().unwrap().take().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3));
            if !armed {
                *ARMED.lock().unwrap() = Some(std::time::Instant::now());
                return tr("Press again to reset everything").into();
            }
            crate::settings::reset_all(g)
        }
        7 => (0..crate::positions::COUNT).map(crate::positions::label).collect::<Vec<_>>().join(" | "),
        9 => teleport_waypoint(g, ped),
        10 => match crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed) {
            0 => tr("no vehicle spawned yet").into(),
            v if crate::spawn::seat_driver(g, ped, v) => tr("in the driver's seat").into(),
            _ => tr("could not seat the player").into(),
        },
        11 => tr("removed {n} spawned vehicles").replacen("{n}", &crate::spawn::delete_spawned_vehicles(g).to_string(), 1),
        12 => dirt_colour(g, true),
        13 => {
            let n = crate::wallet::fill_amount();
            if crate::spawn::give_cash(g, ped, n) { tr("wallet: +${n}").replacen("{n}", &n.to_string(), 1) } else { tr("the wallet is already full").into() }
        }
        64 => quick_pick(true),
        90 if !crate::outfit::active() => tr("you are dressed").into(),
        90 => crate::outfit::toggle(g),
        36..=39 => {
            if !crate::toggles::in_vehicle() {
                return tr("get in a car first").into();
            }
            let before = if i == 38 { crate::toggles::fuel() } else { None };
            crate::toggles::once([crate::toggles::FLIP, crate::toggles::BOOST, crate::toggles::REFUEL, crate::toggles::FILTHY][i - 36]);
            if let Some(before) = before {
                crate::nap(std::time::Duration::from_millis(300));
                return crate::toggles::fuel().map_or_else(|| tr("tank full").to_string(), |f| format!("{} {} -> {f}", tr("tank"), before.split(" /").next().unwrap_or("")));
            }
            [tr("flipped"), tr("boost!"), tr("tank full"), tr("as filthy as it gets")][i - 36].to_string()
        }
        35 => match crate::spawn::fill_bank(g, ped) {
            Ok((a, b)) if b > a => tr("bank ${a} -> ${b}").replacen("{a}", &a.to_string(), 1).replacen("{b}", &b.to_string(), 1),
            Ok((a, _)) => tr("the bank is full (${a})").replacen("{a}", &a.to_string(), 1),
            Err(e) => e,
        },
        14 => {
            let v = crate::vehx::mine_or_nearest(g, 3.0).unwrap_or_else(|| crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed));
            if v == 0 {
                return tr("no vehicle").into();
            }
            crate::spawn::set_paint(g, v, None).map_or(tr("could not paint").into(), |h| format!("{} {h:#x}", tr("paint")))
        }
        15 => {
            let v = crate::vehx::mine_or_nearest(g, 3.0).unwrap_or_else(|| crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed));
            if v == 0 {
                return tr("no vehicle").into();
            }
            crate::spawn::set_finish(g, v, None).map_or(tr("could not change finish").into(), |h| format!("{} {h:#x}", tr("finish")))
        }
        16 => {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let v = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
            let Some(hash) = crate::mem::read::<u64>(v + 0x20).and_then(|mi| crate::mem::read::<u64>(mi + 0x60)).filter(|_| v != 0) else { return tr("no vehicle spawned yet").into() };
            let presets = crate::spawn::presets_of(g, hash);
            if presets.is_empty() {
                return tr("this model has no variation presets").into();
            }
            let i = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % presets.len();
            crate::spawn::PRESET.store(presets[i], std::sync::atomic::Ordering::Relaxed);
            crate::spawn::delete_one(g, v);
            format!("{} {}/{} ({:#x}): {}", tr("variant"), i + 1, presets.len(), presets[i], spawn_entry(g, Kind::Vehicle, tr("variant"), hash, 5.0))
        }
        17 => {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let v = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
            let Some(hash) = crate::mem::read::<u64>(v + 0x20).and_then(|mi| crate::mem::read::<u64>(mi + 0x60)).filter(|_| v != 0) else { return tr("no vehicle spawned yet").into() };
            let parts = crate::spawn::parts_of(g, hash);
            if parts.is_empty() {
                return tr("this model has no part presets").into();
            }
            let i = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % parts.len();
            let whole = crate::spawn::LAST_PRESET.load(std::sync::atomic::Ordering::Relaxed);
            crate::spawn::PRESET.store(whole, std::sync::atomic::Ordering::Relaxed);
            crate::spawn::HOLDER_SET.lock().unwrap().push((2, 0xffff_ffff_0000_0000 | u64::from(parts[i])));
            crate::spawn::delete_one(g, v);
            format!("{} {}/{} ({:#x}): {}", tr("upgrade"), i + 1, parts.len(), parts[i], spawn_entry(g, Kind::Vehicle, tr("upgrade"), hash, 5.0))
        }
        18 => {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let v = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
            let Some(hash) = crate::mem::read::<u64>(v + 0x20).and_then(|mi| crate::mem::read::<u64>(mi + 0x60)).filter(|_| v != 0) else { return tr("no vehicle spawned yet").into() };
            let list = crate::spawn::unique_variants(g, hash);
            if list.is_empty() {
                return tr("no unique variants listed for this model").into();
            }
            let i = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % list.len();
            let (name, item, preset) = &list[i];
            crate::spawn::delete_one(g, v);
            let r = spawn_entry(g, Kind::Vehicle, tr("variant"), hash, 5.0);
            let v = crate::spawn::LAST_VEHICLE.load(std::sync::atomic::Ordering::Relaxed);
            let ok = if *preset { crate::spawn::apply_vehicle_preset(g, v, *item) > 0 } else { crate::spawn::install_item(g, v, *item) };
            if ok { format!("{name} ({}/{}): {r}", i + 1, list.len()) } else { format!("{name}: {}", tr("could not install")) }
        }
        19 | 33 => match crate::vehx::mine_or_nearest(g, 6.0) {
            Some(v) => crate::spawn::randomize(g, v, i == 33),
            None => tr("no vehicle within 6 m").into(),
        },
        _ => String::new(),
    }
}

fn step1(v: usize, n: usize, fwd: bool) -> usize {
    if fwd { v % n + 1 } else if v <= 1 { n } else { v - 1 }
}

const HOURS: usize = 24;
static TIME: AtomicUsize = AtomicUsize::new(0);

fn time_label() -> String {
    match TIME.load(Ordering::Relaxed) {
        0 => tr("game").to_string(),
        k => format!("{:02}:00", k - 1),
    }
}

fn time_of_day(g: &Game, fwd: bool) -> String {
    let k = match TIME.load(Ordering::Relaxed) {
        // The first press starts from noon (forward) or midnight (back).
        0 => if fwd { 13 } else { 1 },
        v => step1(v, HOURS, fwd),
    };
    TIME.store(k, Ordering::Relaxed);
    let h = (k - 1) as i32;
    crate::player::set_time(g, h);
    format!("{}: {h:02}:00", tr("time"))
}

const DIRTS: [(&str, [f32; 3]); 6] = [("red", [0.8, 0.02, 0.02]), ("blue", [0.02, 0.1, 0.8]), ("green", [0.05, 0.6, 0.08]), ("gold", [0.8, 0.55, 0.1]), ("white", [0.9, 0.9, 0.9]), ("black", [0.02, 0.02, 0.02])];
static DIRT: AtomicUsize = AtomicUsize::new(0);

fn dirt_colour(g: &Game, fwd: bool) -> String {
    let v = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    if v == 0 {
        return tr("no vehicle spawned yet").into();
    }
    let k = step1(DIRT.load(Ordering::Relaxed), DIRTS.len(), fwd);
    DIRT.store(k, Ordering::Relaxed);
    let (name, rgb) = DIRTS[k - 1];
    if crate::spawn::set_dirt_colour(g, v, rgb) { format!("{} {name}", tr("dirt colour")) } else { tr("could not recolour").into() }
}

fn quick_pick(fwd: bool) -> String {
    let k = step1(QUICK.load(Ordering::Relaxed), QUICK_PICKS.len(), fwd);
    QUICK.store(k, Ordering::Relaxed);
    let (name, key) = QUICK_PICKS[k - 1];
    crate::people::choose(key, name)
}

fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    use crate::{esp, jiggle, people, toggles};
    let at = |v: usize, n: usize| Some((Some(v % n), n));
    let at1 = |v: usize, n: usize| Some((v.checked_sub(1), n));
    match i {
        7910..=7918 => Some((None, 1)),
        t @ (105 | 106) => at(toggles::LEVEL[t - 105].load(Ordering::Relaxed) as usize, toggles::LEVELS.len()),
        143 => at(toggles::VIGNETTE.load(Ordering::Relaxed) as usize, toggles::VIGNETTES.len()),
        t @ crate::director::BASE..crate::director::END => crate::director::slider(t),
        t @ crate::bodyscale::ACTIONS..crate::bodyscale::RESET => Some(crate::bodyscale::slider(t)),
        t @ crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => Some(crate::bodyscale::face_slider(t)),
        t @ crate::moves::BASE..crate::moves::END => crate::moves::slider(t),
        t @ crate::height::BASE..crate::height::END => crate::height::slider(t),
        t @ crate::combat::BASE..crate::combat::END => crate::combat::slider(t),
        t @ crate::worldx::EXT_BASE..crate::worldx::EXT_END => crate::worldx::ext_slider(t),
        t @ crate::trainerz::BASE..crate::trainerz::END => crate::trainerz::slider(t),
        t @ crate::trainerq::BASE..crate::trainerq::END => crate::trainerq::slider(t),
        t @ crate::trainerp::BASE..crate::trainerp::END => crate::trainerp::slider(t),
        t @ crate::robbery::BASE..crate::robbery::END => crate::robbery::slider(t),
        t @ crate::racers::BASE..crate::racers::END => crate::racers::slider(t),
        t @ crate::randevents::BASE..crate::randevents::END => crate::randevents::slider(t),
        144 => at(crate::fov::PICK.load(Ordering::Relaxed), crate::fov::STEPS.len()),
        201 => at(crate::weapons::FUN.load(Ordering::Relaxed), crate::weapons::FUN_KINDS.len()),
        k @ 151..=158 => {
            let (i, n) = toggles::graphics_at(k - 151);
            at(i, n)
        }
        41 => at(toggles::WEATHER.load(Ordering::Relaxed) as usize, toggles::WEATHERS.len()),
        55 => at(esp::MODE.load(Ordering::Relaxed), esp::MODES.len()),
        46 => at(people::COUNT.load(Ordering::Relaxed), people::COUNTS.len()),
        66 => at(people::GUARD_COUNT.load(Ordering::Relaxed), people::GUARD_SIZES.len()),
        83 | 84 => at(jiggle::LEVEL[i - 83].load(Ordering::Relaxed), jiggle::LEVELS[i - 83]),
        94..=96 => Some(crate::body::slider(i - 94)),
        42 => at(CORNER.load(Ordering::Relaxed), CORNERS.len()),
        98 => Some((Some(crate::lang::slider().0), crate::lang::slider().1)),
        99 => at(crate::hotkey::pad_choice(), crate::hotkey::PAD_CHOICES.len()),
        8 => at(crate::hotkey::act_choice(), crate::hotkey::PAD_CHOICES.len()),
        52 => at(HERE.lock().unwrap().crime, 7),
        31 => at1(TIME.load(Ordering::Relaxed), HOURS),
        12 => at1(DIRT.load(Ordering::Relaxed), DIRTS.len()),
        64 => at1(QUICK.load(Ordering::Relaxed), QUICK_PICKS.len()),
        _ => None,
    }
}

fn slide_back(g: &Game, i: usize) -> String {
    use crate::{esp, jiggle, people, toggles};
    match i {
        h @ 7910..=7918 => crate::handling::step(g, h, false),
        t @ (105 | 106) => toggles::prev_level(t - 105),
        143 => toggles::step_vignette(false),
        t @ crate::director::BASE..crate::director::END => crate::director::slide(t, false).unwrap_or_default(),
        t @ crate::bodyscale::ACTIONS..crate::bodyscale::RESET => crate::bodyscale::step(g, t, false),
        t @ crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => crate::bodyscale::face_step(g, t, false),
        t @ (crate::moves::SPEED_ID | crate::moves::INTENSITY_ID) => crate::moves::step(g, t, false),
        t @ crate::height::BASE..crate::height::END => crate::height::step(g, t, false),
        t @ crate::combat::BASE..crate::combat::END => crate::combat::step(t, false),
        t @ crate::worldx::EXT_BASE..crate::worldx::EXT_END => crate::worldx::ext_slide_back(g, t),
        t @ crate::trainerz::BASE..crate::trainerz::END => crate::trainerz::activate(g, t, false),
        t @ crate::trainerq::BASE..crate::trainerq::END => crate::trainerq::activate(g, t, false),
        t @ crate::trainerp::BASE..crate::trainerp::END => crate::trainerp::activate(g, t, false),
        t @ crate::robbery::BASE..crate::robbery::END => crate::robbery::step(t, false),
        t @ crate::racers::BASE..crate::racers::END => crate::racers::step(t, false),
        t @ crate::randevents::BASE..crate::randevents::END => crate::randevents::step(t, false),
        t if t == crate::bodyscale::CLIP[2] => crate::outfit::restore_all(g),
        t if crate::bodyscale::CLIP.contains(&t) => crate::bodyscale::clip_step(t, false),
        144 => crate::fov::step(g.base, false),
        201 => crate::weapons::step_fun(false),
        k @ 151..=158 => toggles::step_graphics(k - 151, false),
        41 => toggles::prev_weather(),
        55 => esp::prev(),
        46 => people::prev_count(),
        66 => people::prev_guard_count(),
        83 | 84 => jiggle::prev(g, i - 83),
        94..=96 => crate::body::step(i - 94, false),
        42 => {
            let c = (CORNER.load(Ordering::Relaxed) + CORNERS.len() - 1) % CORNERS.len();
            CORNER.store(c, Ordering::Relaxed);
            format!("{}: {}", tr("Menu"), tr(CORNERS[c]))
        }
        98 => crate::lang::step(false),
        99 => format!("{}: {}", tr(ROOT[99]), crate::hotkey::step_pad(false)),
        8 => format!("{}: {}", tr(ROOT[8]), crate::hotkey::step_act(false)),
        52 => crate::wanted::prev_crime_tier(),
        31 => time_of_day(g, false),
        12 => dirt_colour(g, false),
        64 => quick_pick(false),
        _ => String::new(),
    }
}

pub(crate) fn teleport_waypoint(g: &Game, ped: u64) -> String {
    let Some([x, y]) = crate::spawn::waypoint(g) else { return tr("no waypoint set on the map").into() };
    teleport_xy(g, ped, x, y, tr("the waypoint"))
}

static BACK: Mutex<Option<[f32; 3]>> = Mutex::new(None);
static BACKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn left(_g: &Game, e: u64) {
    if let Some(p) = crate::game::world_position(e) {
        *BACK.lock().unwrap() = Some(p);
        BACKED.store(false, Ordering::Relaxed);
    }
}

fn go_back(g: &Game) -> String {
    let Some(to) = *BACK.lock().unwrap() else { return tr("No teleport to go back from yet").into() };
    let was = BACKED.load(Ordering::Relaxed);
    if let Err(e) = crate::maps::put(g, [to[0], to[1], to[2] + 0.3]) {
        return e;
    }
    BACKED.store(!was, Ordering::Relaxed);
    if was { tr("Forward again").into() } else { tr("Back where you were").into() }
}

fn teleport_xy(g: &Game, ped: u64, x: f32, y: f32, what: &str) -> String {
    let z = crate::spawn::ground_z(g, x, y, 1000.0).unwrap_or(100.0);
    let (e, car) = carried(g, ped);
    left(g, e);
    if car {
        // held, set down on the ground found there and left on its wheels (tpx.rs)
        if !crate::tpx::move_vehicle_over(g, e, x, y, z) {
            return tr("teleport failed").into();
        }
    } else {
        if !crate::spawn::teleport(g, e, [x, y, z + 2.0]) {
            return tr("teleport failed").into();
        }
        let hold = |on: u64| crate::scriptthread::entity_cmd(g.base, e, 0x294E_68AB_8261_0485, &[on]);
        hold(1);
        crate::nap(std::time::Duration::from_millis(2000));
        if let Some(z2) = crate::spawn::ground_z(g, x, y, z + 50.0) {
            crate::spawn::teleport(g, e, [x, y, z2 + 1.2]);
        }
        hold(0);
    }
    log!("menu: teleport to {what} {x:.0}, {y:.0} (ground {z:.1}, car {car})");
    let (x, y) = (format!("{x:.0}"), format!("{y:.0}"));
    if car { tr("at {what} {x}, {y}, with your car").replacen("{what}", what, 1).replacen("{x}", &x, 1).replacen("{y}", &y, 1) } else { tr("at {what} {x}, {y}").replacen("{what}", what, 1).replacen("{x}", &x, 1).replacen("{y}", &y, 1) }
}

pub(crate) fn carried(g: &Game, ped: u64) -> (u64, bool) {
    // the car you are in (not the nearest: in traffic that can be the car beside you); on foot, you
    match crate::vehx::my_vehicle(g) {
        Some(v) => (v, true),
        None => (ped, false),
    }
}

static TRACKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy, Default, PartialEq)]
struct Here {
    car: bool,
    damaged: bool,
    flipped: bool,
    wanted: bool,
    hurt: bool,
    locked: bool,
    inside: bool,
    bond: &'static str,
    partners: bool,
    tempers: [&'static str; 2],
    crime: usize,
    waypoint: bool,
    route: bool,
}
static HERE: Mutex<Here> = Mutex::new(Here { car: false, damaged: false, flipped: false, wanted: false, hurt: false, locked: false, inside: false, bond: "", partners: false, tempers: ["", ""], crime: 0, waypoint: false, route: false });

/// None when the script thread did not answer within POLL (menu tick: keep the last state).
fn sense(g: &Game) -> Option<Here> {
    let near = crate::spawn::nearest_vehicle(g, 3.0);
    // the cars around you, to turn the car you are in (a script handle) back into a pointer for
    // the tracker flag: in your car the nearest car can be one beside you in traffic
    let around = crate::vehx::cars_near_me(g);
    let base = g.base;
    let (here, mine) = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        use crate::scriptthread::{PLAYER_PED_ID, native};
        let lo = |r: Option<[u64; 4]>| r.map_or(0.0, |r| f32::from_bits(r[0] as u32));
        let Some(r) = native(PLAYER_PED_ID, &[]) else { return (Here::default(), None) };
        let p = [r[0], r[1]];
        let inside = native(0xE5D1_5782_9F6B_52FE, &[p[0], p[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0);
        // the vehtune sliders follow the car you are in (review12: per car, not global)
        crate::vehtune::seen_car(inside);
        let car = inside.or(near.map(|v| crate::scriptthread::handle_of(base, v)));
        let int = |r: Option<[u64; 4]>| r.map_or(0, |r| r[0] as u32 as i32);
        let health = int(native(0x158C_3F08_7DC9_7878, &p));
        let max = int(native(0x17CD_B10C_B8FF_5BE9, &p));
        let here = Here {
            car: car.is_some(),
            damaged: car.is_some_and(|v| lo(native(0x81CC_3E91_BDEE_C47A, &v)) < 0.99),
            flipped: car.is_some_and(|v| lo(native(0xAE9F_3C41_A9C6_7419, &v)) < 0.5),
            wanted: int(native(0xF674_0262_543A_CD06, &p)) > 0 || crate::wanted::heat_left(p),
            hurt: max > 0 && health < max,
            locked: car.is_some_and(|v| native(0xB0DB_962C_3798_02EB, &v).is_some_and(|r| r[0] as u32 > 1)),
            inside: inside.is_some(),
            bond: crate::character::bond_label(),
            partners: crate::character::partners(),
            tempers: [crate::character::temper_label(0), crate::character::temper_label(1)],
            crime: crate::wanted::crime_tier(p),
            waypoint: native(crate::scriptthread::IS_WAYPOINT_ACTIVE, &[]).is_some_and(|r| r[0] & 0xff != 0),
            route: crate::spawn::MISSION_GPS_SLOTS.iter().any(|&s| native(0xA622_71C0_366E_CBA9, &[s]).is_some_and(|r| r[0] & 0xff != 0)),
        };
        let mine = inside.and_then(|h| crate::vehx::pick_handle(&around, h, |e| crate::scriptthread::handle_of(base, e)));
        (here, mine)
    })?;
    TRACKED.store(tracker_car(here.inside, mine, near).is_some_and(|v| crate::spawn::has_item(g, v, crate::spawn::ADVANCED_TRACKER)), Ordering::Relaxed);
    Some(here)
}

/// The car the tracker flag (and its "remove tracker" row) is about: the car you are in, or on
/// foot the nearest car. In a car that could not be matched to a pointer: none, rather than the
/// car beside you.
fn tracker_car(inside: bool, mine: Option<u64>, near: Option<u64>) -> Option<u64> {
    if inside { mine } else { near }
}

fn applies(i: usize, h: &Here) -> bool {
    match i {
        32 => TRACKED.load(Ordering::Relaxed),
        30 => h.car && h.damaged,
        36 => h.car && h.flipped,
        37 | 38 | 39 | 40 | 12 | 14..=19 | 33 | 121 => h.car,
        67..=70 | 72 => h.inside,
        23 => h.wanted,
        29 => h.hurt,
        9 => true,
        53 => h.route,
        74 => h.waypoint,
        78 => crate::swap::is_borrowed(),
        90 => crate::outfit::active(),
        48 => crate::people::has_guards(),
        t @ crate::weaponmods::SLOT0..crate::weaponmods::END => crate::weaponmods::shown(t),
        t @ crate::plugin::BASE..crate::plugin::END => crate::plugin::shown(t),
        t @ crate::trainerq::BASE..crate::trainerq::END => crate::trainerq::shown(t),
        t @ crate::trainerp::BASE..crate::trainerp::END => crate::trainerp::shown(t),
        _ => true,
    }
}

fn refresh_here(g: &Game) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if !MENU.lock().unwrap().open {
        return;
    }
    {
        let mut last = LAST.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let attach = MENU.lock().unwrap().section == Some(ATTACHMENTS) && crate::weaponmods::rescan();
    let Some(h) = sense(g) else { return };
    let changed = std::mem::replace(&mut *HERE.lock().unwrap(), h) != h || attach;
    let mut m = MENU.lock().unwrap();
    if changed && m.at.is_none() && m.var.is_none() && m.cars.is_none() && m.pick.is_none() && !m.slots && !m.saved {
        let level = m.sel.len() - 1;
        let was = m.rows.get(m.sel[level]).cloned();
        rebuild(&mut m);
        let at = was.and_then(|w| m.rows.iter().position(|r| std::mem::discriminant(r) == std::mem::discriminant(&w) && row_key(r) == row_key(&w)));
        m.sel[level] = at.unwrap_or(m.sel[level].min(m.rows.len().saturating_sub(1)));
    }
}

static PROMPT: Mutex<Option<(&'static str, Option<usize>, usize, std::time::Instant)>> = Mutex::new(None);
static TOAST_CLOSED: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

pub(crate) fn toast(s: &str) {
    *TOAST_CLOSED.lock().unwrap() = Some((s.to_string(), std::time::Instant::now()));
    MENU.lock().unwrap().status = s.to_string();
}
const PROMPT_FOR: std::time::Duration = std::time::Duration::from_secs(6);

fn watch(g: &Game) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if MENU.lock().unwrap().open || crate::toggles::is_on(crate::toggles::HIDE_PROMPTS) {
        return;
    }
    {
        let mut last = LAST.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    let tracked_before = TRACKED.load(Ordering::Relaxed);
    let Some(h) = sense(g) else {
        // no answer: compare against the same state next time
        TRACKED.store(tracked_before, Ordering::Relaxed);
        return;
    };
    let before = std::mem::replace(&mut *HERE.lock().unwrap(), h);
    let tracked = TRACKED.load(Ordering::Relaxed);
    let new = if tracked && !tracked_before {
        Some((tr("Advanced tracker in this car"), None, 32))
    } else if h.car && h.flipped && !before.flipped {
        Some((tr("Car on its side"), Some(15), 36))
    } else if h.wanted && !before.wanted {
        Some((tr("Wanted: clear stars and heat"), Some(6), 23))
    } else if h.locked && !h.inside && !before.locked {
        Some((tr("Locked car"), Some(2), 40))
    } else {
        None
    };
    if let Some((text, section, action)) = new {
        *PROMPT.lock().unwrap() = Some((text, section, action, std::time::Instant::now()));
    }
}

/// Shows an F6 prompt for `how_long` that runs `action` (crate::resume::ACTION is handled here too).
pub(crate) fn offer_prompt(text: &'static str, action: usize, how_long: std::time::Duration) {
    let shown = std::time::Instant::now() + how_long.saturating_sub(PROMPT_FOR);
    *PROMPT.lock().unwrap() = Some((text, None, action, shown));
}

fn closed_banner() -> Option<(String, bool)> {
    if !crate::toggles::is_on(crate::toggles::HIDE_PROMPTS) && let Some((t, ..)) = prompt() {
        return Some((t.to_string(), true));
    }
    let mut r = TOAST_CLOSED.lock().unwrap();
    if r.as_ref().is_some_and(|(_, t)| t.elapsed() > std::time::Duration::from_secs(3)) {
        *r = None;
    }
    r.as_ref().map(|(s, _)| (s.clone(), false))
}

fn prompt() -> Option<(&'static str, Option<usize>, usize)> {
    let mut p = PROMPT.lock().unwrap();
    if p.is_some_and(|(.., t)| t.elapsed() > PROMPT_FOR) {
        *p = None;
    }
    p.map(|(text, s, a, _)| (text, s, a))
}

fn row_key(r: &Row) -> usize {
    match r {
        Row::Action(i) | Row::Section(i) => *i,
        _ => usize::MAX,
    }
}

// empty branches of an else-if chain are on purpose: their conditions do the work (take, pop)
#[allow(clippy::if_same_then_else)]
pub fn tick(g: &Game) {
    crate::handling::remember(g);
    let now = [crate::pressed(KEY_OPEN.load(Ordering::Relaxed)), false, false, false, false, false];
    let press = KEYS.lock().unwrap().pop_front();
    let mut job: Option<Box<dyn FnOnce() -> String>> = None;
    crate::outfit::note_player(g);
    crate::perf::time(&crate::perf::SECTIONS[crate::perf::S_BODY], || crate::bodyscale::tick(g));
    crate::perf::time(&crate::perf::SECTIONS[crate::perf::S_HEIGHT], || crate::height::tick(g));
    crate::race::tick();
    refresh_here(g);
    watch(g);
    if let Some(n) = crate::world::NOTICE.lock().unwrap().take() {
        MENU.lock().unwrap().status = n.clone();
        *TOAST_CLOSED.lock().unwrap() = Some((n, std::time::Instant::now()));
    }
    {
        static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let down = crate::pressed(KEY_ACT.load(Ordering::Relaxed)) || crate::hotkey::act_down();
        if down && !HELD.swap(true, Ordering::Relaxed) {
            if let Some((_, _, action)) = prompt() {
                *PROMPT.lock().unwrap() = None;
                let s = if action == crate::resume::ACTION { crate::resume::go(g) } else if action == crate::larp::SWITCH_ACTION { crate::larp::switch_layout() } else if action == crate::swap::PARTNER_ACTION { crate::swap::partner_go(g) } else { run_action(g, action) };
                log!("menu: prompt: {s}");
                MENU.lock().unwrap().status = s.clone();
                *TOAST_CLOSED.lock().unwrap() = Some((s, std::time::Instant::now()));
            }
        } else if !down {
            HELD.store(false, Ordering::Relaxed);
        }
    }
    {
        let mut m = MENU.lock().unwrap();
        let mut edge: Vec<bool> = (0..6).map(|k| now[k] && !m.keys[k]).collect();
        let back_key = press == Some(Key::Move(6));
        if let Some(Key::Move(k)) = press
            && k < 6
        {
            edge[k] = true;
        }
        m.keys = now;
        if edge[0] {
            m.open = !m.open;
            OPEN.store(m.open, Ordering::Relaxed);
            end_search(&mut m);
            KEYS.lock().unwrap().clear();
            if m.open && m.cats[0].is_empty() {
                load_all(&mut m);
            }
            if m.rows.is_empty() {
                m.sel = vec![0];
                rebuild(&mut m);
                reopen_page(&mut m);
            }
            if m.open && let Some((_, section, action)) = prompt() {
                *PROMPT.lock().unwrap() = None;
                go_to(&mut m, section, Row::Action(action));
            }
            // the first open after an update (or a first run): where to read first, once
            if m.open && let Some(tip) = crate::trainerp::first_open_tip(crate::settings::loaded()) {
                m.status = tip;
            }
        }
        if !m.open {
            wake(false);
            return;
        }
        if m.entry.is_some() {
            job = entry_key(g, &mut m, press);
        } else if m.search.is_some() {
            job = search_key(g, &mut m, press);
        } else {
            let n = m.rows.len().max(1);
            let level = m.sel.len() - 1;
            if edge[1] { m.sel[level] = (m.sel[level] + n - 1) % n }
            if edge[2] { m.sel[level] = (m.sel[level] + 1) % n }
            if let Some(Key::Jump(d)) = press { m.sel[level] = jump(m.sel[level], n, d) }
            if press == Some(Key::Tab) { start_search(&mut m) }
            if press == Some(Key::Rename) && let Some(r) = m.rows.get(m.sel[level]).cloned() { rename(&mut m, &r) }
            let on_slider = match m.rows.get(m.sel[level]) {
                Some(&Row::Action(i)) if m.at.is_none() && slider(i).is_some() => Some(i),
                _ => None,
            };
            let stepper = match m.rows.get(m.sel[level]) {
                Some(&Row::Num(i)) => Some(i),
                Some(Row::Fine(0)) => m.fine,
                _ => None,
            };
            if (edge[2 + 1] || edge[4]) && let Some(i) = stepper {
                let (g, up) = (*g, edge[4]);
                job = Some(Box::new(move || crate::values::more(&g, i, up)));
            } else if edge[2 + 1] && let Some(i) = on_slider {
                let g = *g;
                job = Some(Box::new(move || slide_back(&g, i)));
            } else if (edge[2 + 1] || back_key) && level > 0 {
                m.sel.pop();
                if m.cars.as_ref().is_some_and(|c| c.0 == 182) {
                    m.cars = Some((181, emote_page()));
                } else if m.fine.is_none()
                    && let Some((f, p)) = open_pages(&m).and_then(|f| m.cars.as_ref().and_then(|c| (f.back)(c.0)).map(|p| (f, p)))
                {
                    m.cars = Some((p, (f.rows)(g, p)));
                } else if m.fine.take().is_some() || m.pick.take().is_some() || m.cars.take().is_some() || std::mem::take(&mut m.slots) || std::mem::take(&mut m.saved) {
                } else if m.var_group.take().is_some() {
                } else if m.var.take().is_none() && m.list.take().is_none() && m.path.pop().is_none() && m.at.take().is_none() {
                    m.section = m.trail.pop().unwrap_or_else(|| m.section.and_then(parent));
                }
                rebuild(&mut m);
            }
            if (edge[5] || edge[4] && stepper.is_none()) && let Some(r) = m.rows.get(m.sel[level]).cloned() {
                job = activate(g, &mut m, r, edge[4]);
            }
        }
        note_page(&m);
    }
    if let Some(job) = job {
        MENU.lock().unwrap().status = tr("working...").into();
        let s = job();
        log!("menu: {s}");
        MENU.lock().unwrap().status = s;
    }
    if MONEY_DIRTY.swap(false, Ordering::Relaxed) {
        crate::wallet::refresh(g);
    }
    wake(MENU.lock().unwrap().open);
}

fn start_search(m: &mut Menu) {
    m.search = Some(Search { text: String::new(), hits: Vec::new(), sel: 0 });
    TYPING.store(true, Ordering::Relaxed);
}

fn end_search(m: &mut Menu) {
    m.search = None;
    m.entry = None;
    TYPING.store(false, Ordering::Relaxed);
    ENTRY.store(false, Ordering::Relaxed);
}

fn set_search(m: &mut Menu, text: String) {
    let hits = search_hits(m.index.iter().map(|f| (f.hay.as_str(), f.sec.as_str())), &text);
    m.search = Some(Search { text, hits, sel: 0 });
}

fn go_to(m: &mut Menu, section: Option<usize>, row: Row) {
    (m.at, m.var, m.var_group, m.cars, m.pick, m.slots, m.saved, m.fine) = (None, None, None, None, None, false, false, None);
    m.path.clear();
    m.trail.clear();
    m.section = None;
    rebuild(m);
    m.sel = vec![0];
    let select = |m: &mut Menu, row: &Row| {
        let level = m.sel.len() - 1;
        if let Some(i) = m.rows.iter().position(|r| std::mem::discriminant(r) == std::mem::discriminant(row) && row_key(r) == row_key(row)) {
            m.sel[level] = i;
        }
    };
    for k in section.map(chain).unwrap_or_default() {
        select(m, &Row::Section(k));
        m.trail.push(m.section);
        m.section = Some(k);
        rebuild(m);
        m.sel.push(0);
    }
    select(m, &row);
}

static GUARD_PICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static GUARD_MODEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn chaos_switch(t: usize) -> String {
    let on = crate::toggles::toggle(t);
    format!("{}: {}", tr(crate::toggles::NAMES[t]), if on { tr("on") } else { tr("off") })
}

struct Pages {
    first: usize,
    last: usize,
    rows: fn(&Game, usize) -> Vec<(u64, String)>,
    back: fn(usize) -> Option<usize>,
    title: fn(usize) -> String,
    label: fn(u64, &str) -> String,
    hint: fn(u64) -> &'static str,
    act: fn(u64) -> crate::shape::Act,
    run: fn(&Game, u64) -> String,
}
const PAGE_NUM: u64 = 1 << 32;
const PAGES: [Pages; 5] = [
    Pages { first: crate::shape::PAGE, last: crate::shape::LAST, rows: crate::shape::rows, back: crate::shape::back, title: crate::shape::title, label: crate::shape::label, hint: crate::shape::hint, act: crate::shape::act, run: crate::shape::run },
    Pages { first: crate::custom::PAGE, last: crate::custom::LAST, rows: crate::custom::rows, back: crate::custom::back, title: crate::custom::title, label: crate::custom::label, hint: crate::custom::hint, act: crate::custom::act, run: crate::custom::run },
    Pages { first: crate::maps::PAGE, last: crate::maps::LAST, rows: crate::maps::rows, back: crate::maps::back, title: crate::maps::title, label: crate::maps::label, hint: crate::maps::hint, act: crate::maps::act, run: crate::maps::run },
    Pages { first: crate::npcs::PAGE, last: crate::npcs::LAST, rows: crate::npcs::rows, back: crate::npcs::back, title: crate::npcs::title, label: crate::npcs::label, hint: crate::npcs::hint, act: crate::npcs::act, run: crate::npcs::run },
    Pages { first: crate::animal::PAGE, last: crate::animal::LAST, rows: crate::animal::rows, back: crate::animal::back, title: crate::animal::title, label: crate::animal::label, hint: crate::animal::hint, act: crate::animal::act, run: crate::animal::run },
];
const _: () = assert!(crate::shape::NUM == PAGE_NUM && crate::custom::NUM == PAGE_NUM);

fn pages(tag: usize) -> Option<&'static Pages> {
    PAGES.iter().find(|p| (p.first..=p.last).contains(&tag))
}

fn open_pages(m: &Menu) -> Option<&'static Pages> {
    m.cars.as_ref().and_then(|c| pages(c.0))
}

fn shape_page(g: &Game, m: &mut Menu, tag: usize) {
    let Some(p) = pages(tag) else { return };
    m.cars = Some((tag, (p.rows)(g, tag)));
    m.sel.push(0);
    rebuild(m);
}

fn open_fine(m: &mut Menu, i: usize) {
    if crate::values::num(i).is_some() {
        m.fine = Some(i);
        m.sel.push(0);
        rebuild(m);
    }
}

fn open_entry(m: &mut Menu, title: String, text: String, what: Want) {
    end_search(m);
    m.entry = Some(Typing { title, text, sel: 0, what });
    TYPING.store(true, Ordering::Relaxed);
    ENTRY.store(true, Ordering::Relaxed);
}

fn entry_key(g: &Game, m: &mut Menu, press: Option<Key>) -> Option<Box<dyn FnOnce() -> String>> {
    let e = m.entry.as_mut()?;
    match press? {
        Key::Char(c) if e.text.chars().count() < 40 => e.text.push(c),
        Key::Bksp => {
            e.text.pop();
        }
        Key::Move(1 | 2) => e.sel ^= 1,
        Key::Esc | Key::Move(6) => end_search(m),
        Key::Move(4 | 5) => {
            let e = m.entry.take()?;
            end_search(m);
            if e.sel == 1 {
                return None;
            }
            let (g, text) = (*g, e.text.trim().to_string());
            if let Want::Shape(default) = e.what {
                m.status = crate::shape::save_new(&g, &text, default);
                m.cars = Some((crate::shape::SAVED, crate::shape::rows(&g, crate::shape::SAVED)));
                rebuild(m);
                return None;
            }
            if let Want::PropSearch = e.what {
                let hits = prop_search(&m.cats[Kind::Prop as usize], &text);
                if hits.is_empty() {
                    m.status = tr("Nothing found: no prop has those words in its name or group").into();
                } else {
                    m.list = Some(hits);
                    m.sel.push(0);
                    rebuild(m);
                }
                return None;
            }
            return Some(match e.what {
                Want::Shape(_) | Want::PropSearch => return None,
                Want::Num(i) => Box::new(move || crate::values::typed(&g, i, &text)),
                Want::Name(kind, k, save) => Box::new(move || {
                    let s = if save {
                        match kind {
                            Named::Place => crate::positions::activate(&g, k, true),
                            Named::Person => crate::people::saved_activate(&g, k, true),
                            Named::Look => crate::outfit::look_activate(&g, k, true),
                        }
                    } else {
                        format!("{}: {}", tr("Renamed"), if text.is_empty() { default_name(kind, k) } else { text.clone() })
                    };
                    if filled(&slot_label(kind, k)) {
                        set_name(kind, k, &text);
                    }
                    s
                }),
            });
        }
        _ => {}
    }
    None
}

static NAMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn name_key(kind: Named, k: usize) -> String {
    format!("{}{}", match kind { Named::Place => "slot", Named::Person => "person", Named::Look => "look" }, k + 1)
}

fn default_name(kind: Named, k: usize) -> String {
    format!("{} {}", tr(match kind { Named::Place => "Slot", Named::Person => "Person", Named::Look => "Look" }), k + 1)
}

fn slot_label(kind: Named, k: usize) -> String {
    match kind {
        Named::Place => crate::positions::label(k),
        Named::Person => crate::people::saved_label(k),
        Named::Look => crate::outfit::look_label(k),
    }
}

fn filled(label: &str) -> bool {
    !label.ends_with(tr("empty"))
}

fn name(kind: Named, k: usize) -> Option<String> {
    let key = name_key(kind, k);
    NAMES.lock().unwrap().iter().find(|n| n.0 == key).map(|n| n.1.clone())
}

fn set_name(kind: Named, k: usize, text: &str) {
    let key = name_key(kind, k);
    let mut n = NAMES.lock().unwrap();
    n.retain(|x| x.0 != key);
    let text: String = text.chars().filter(|c| !c.is_control() && *c != '=').collect();
    if !text.trim().is_empty() && text.trim() != default_name(kind, k) {
        n.push((key, text.trim().to_string()));
    }
}

fn named(kind: Named, k: usize, label: String) -> String {
    match name(kind, k) {
        Some(n) if filled(&label) => label.strip_prefix(&default_name(kind, k)).map_or_else(|| label.clone(), |rest| format!("{n}{rest}")),
        _ => label,
    }
}

fn ask_name(m: &mut Menu, kind: Named, k: usize, save: bool) {
    let now = name(kind, k).unwrap_or_else(|| default_name(kind, k));
    open_entry(m, format!("{}: {}", tr("Name"), default_name(kind, k)), now, Want::Name(kind, k, save));
}

fn rename(m: &mut Menu, r: &Row) {
    let slot = match *r {
        Row::Slot(k) => Some((Named::Place, k)),
        Row::Saved(k) => Some((Named::Person, k)),
        Row::Car(k) if k >= 2 && m.cars.as_ref().is_some_and(|c| c.0 == 172) => Some((Named::Look, k - 2)),
        _ => None,
    };
    match slot {
        Some((kind, k)) if filled(&slot_label(kind, k)) => ask_name(m, kind, k, false),
        _ => m.status = tr("F2 renames a saved slot").into(),
    }
}

pub fn names_to_settings() -> String {
    NAMES.lock().unwrap().iter().map(|(k, v)| format!("name.{k}={v}\n")).collect()
}

pub fn names_from_settings(text: &str) {
    *NAMES.lock().unwrap() = text.lines().filter_map(|l| l.strip_prefix("name.")?.split_once('=')).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect();
}

static PAGE: Mutex<String> = Mutex::new(String::new());
static REOPEN: Mutex<Option<(usize, usize)>> = Mutex::new(None);

fn note_page(m: &Menu) {
    let p = m.section.map_or(String::new(), |k| format!("menu_page={k},{}\n", m.sel.get(m.trail.len()).copied().unwrap_or(0)));
    if let Ok(mut s) = PAGE.try_lock() && *s != p {
        *s = p;
    }
}

pub fn page_to_settings() -> String {
    PAGE.lock().unwrap().clone()
}

pub fn page_from_settings(v: Option<&str>) {
    *REOPEN.lock().unwrap() = v.and_then(|v| v.split_once(',')).and_then(|(k, s)| Some((k.trim().parse().ok().filter(|&k: &usize| k < SECTIONS.len())?, s.trim().parse().ok()?)));
}

fn reopen_page(m: &mut Menu) {
    let Some((k, sel)) = REOPEN.lock().unwrap().take() else { return };
    go_to(m, Some(k), Row::Search);
    let (l, n) = (m.sel.len() - 1, m.rows.len());
    m.sel[l] = sel.min(n.saturating_sub(1));
}

pub(crate) fn on_number() -> bool {
    let m = MENU.lock().unwrap();
    m.entry.is_none() && m.search.is_none() && matches!(m.rows.get(*m.sel.last().unwrap_or(&0)), Some(Row::Num(_) | Row::Fine(0)))
}

fn search_key(g: &Game, m: &mut Menu, press: Option<Key>) -> Option<Box<dyn FnOnce() -> String>> {
    let s = m.search.as_mut()?;
    let n = s.hits.len().max(1);
    match press? {
        Key::Char(c) if s.text.len() < 40 => {
            let t = format!("{}{c}", s.text);
            set_search(m, t);
        }
        Key::Esc => end_search(m),
        Key::Bksp | Key::Move(6) if s.text.is_empty() => end_search(m),
        Key::Bksp | Key::Move(6) => {
            let mut t = s.text.clone();
            t.pop();
            set_search(m, t);
        }
        Key::Move(1) => s.sel = (s.sel + n - 1) % n,
        Key::Move(2) => s.sel = (s.sel + 1) % n,
        Key::Jump(d) => s.sel = jump(s.sel, n, d),
        Key::Move(4 | 5) if crate::teleports::parse_coords(&s.text).is_some() => {
            let (g, text) = (*g, s.text.clone());
            return Some(Box::new(move || crate::teleports::to_coords(&g, &text)));
        }
        Key::Move(k @ (4 | 5)) => {
            let f = m.index.get(*s.hits.get(s.sel)?)?;
            let (section, row) = (f.section, f.row.clone());
            let opens = matches!(row, Row::Section(_) | Row::Num(_) | Row::Action(0..=2 | 7 | 45 | 20 | 21 | 34 | 50 | 65 | 79 | 89 | 160 | 170 | 171 | 172 | 173 | 175 | 181 | 183 | 190 | 242 | 269));
            if !opens {
                return activate(g, m, row, k == 4);
            }
            end_search(m);
            go_to(m, section, row.clone());
            return activate(g, m, row, k == 4);
        }
        _ => {}
    }
    None
}

fn activate(g: &Game, m: &mut Menu, row: Row, right: bool) -> Option<Box<dyn FnOnce() -> String>> {
    let mut job: Option<Box<dyn FnOnce() -> String>> = None;
    if let Row::Action(i) = row
        && [CLOTHES, BODY, FITNESS].iter().any(|&k| SECTIONS[k].2.contains(&i))
        && crate::swap::not_human()
    {
        m.status = tr("Not available for this character").into();
        return None;
    }
    match row {
        Row::Search => start_search(m),
        Row::Action(crate::teleports::TYPE) => {
            start_search(m);
            set_search(m, "tp ".into());
        }
        Row::Action(i) if i < 3 || i == 45 || i == 269 => {
            GUARD_MODEL.store(i == 269, Ordering::Relaxed);
            let i = if i >= 45 { 3 } else { i };
            if i == 2 {
                crate::spawn::appearance(g);
            }
            m.at = Some([Kind::Prop, Kind::Building, Kind::Vehicle, Kind::Person][i]);
            m.path.clear();
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(226) => open_entry(m, tr("Search props").into(), String::new(), Want::PropSearch),
        Row::Action(227) => {
            let hashes = crate::props::recent();
            let l: Vec<usize> = hashes.iter().filter_map(|h| m.cats[Kind::Prop as usize].iter().position(|e| e.hash == *h)).collect();
            if l.is_empty() {
                m.status = tr("Nothing yet: props you spawn from this list show here").into();
            } else {
                m.list = Some(l);
                m.sel.push(0);
                rebuild(m);
            }
        }
        Row::Section(k) => {
            if k == CLOCK_PAGE {
                std::thread::spawn(crate::sky::refresh);
            }
            m.trail.push(m.section);
            m.section = Some(k);
            m.sel.push(0);
            rebuild(m);
        }
        Row::Num(i) => open_fine(m, i),
        Row::Fine(k) => {
            let (g, i) = (*g, m.fine?);
            match k {
                0 => job = Some(Box::new(move || crate::values::more(&g, i, true))),
                1 => job = Some(Box::new(move || crate::values::next_step(i))),
                2 => {
                    let n = crate::values::num(i)?;
                    let now = (n.get)(n.id).map_or(String::new(), |v| crate::values::text(&crate::values::Num { unit: "", ..n }, Some(v)));
                    let unit = n.unit.trim();
                    let title = if unit.is_empty() { crate::values::label(&n).to_string() } else { format!("{} ({unit})", crate::values::label(&n)) };
                    open_entry(m, title, now, Want::Num(i));
                }
                _ => job = Some(Box::new(move || crate::values::reset(&g, i))),
            }
        }
        Row::Group(t, _) => {
            m.path.push(t);
            m.sel.push(0);
            rebuild(m);
        }
        Row::Leaf(i) => {
            let kind = m.at.unwrap_or(Kind::Prop);
            let e = &m.cats[kind as usize][i];
            let (name, hash, size) = (e.name.clone(), e.hash, e.size);
            if crate::director::capturing() {
                if kind == Kind::Person {
                    crate::people::choose(hash, &name);
                }
                let dk = match kind {
                    Kind::Person => crate::director::Kind::Ped,
                    Kind::Vehicle => crate::director::Kind::Vehicle,
                    _ => crate::director::Kind::Prop,
                };
                let g = *g;
                return Some(Box::new(move || crate::director::spawn_hash(&g, dk, &name, hash)));
            }
            if matches!(kind, Kind::Wardrobe | Kind::Look) {
                let g = *g;
                job = Some(Box::new(move || crate::outfit::toggle_item(&g, hash as u32)));
                return job;
            }
            if kind == Kind::Person && GUARD_MODEL.load(Ordering::Relaxed) {
                let g = *g;
                job = Some(Box::new(move || crate::people::squad_of(&g, hash, &name)));
                return job;
            }
            if kind == Kind::Person {
                m.status = crate::people::choose(hash, &name);
                return None;
            }
            if kind == Kind::Weapon && GUARD_PICK.load(Ordering::Relaxed) {
                let g = *g;
                job = Some(Box::new(move || crate::people::choose_guard_weapon(&g, hash as u32, (hash >> 32) as u32)));
                return job;
            }
            if kind == Kind::Weapon {
                let g = *g;
                job = Some(Box::new(move || crate::weapons::pick(&g, hash as u32, (hash >> 32) as u32)));
                return job;
            }
            let variants = if kind == Kind::Vehicle { crate::spawn::unique_variants(g, hash) } else { vec![] };
            if variants.is_empty() {
                let g = *g;
                job = Some(Box::new(move || if kind == Kind::Vehicle { spawn_vehicle_picked(&g, &name, hash, size) } else { spawn_entry(&g, kind, &name, hash, size) }));
            } else {
                m.var = Some((i, variants));
                m.sel.push(0);
                rebuild(m);
            }
        }
        Row::VarGroup(g, _) => {
            m.var_group = Some(g);
            m.sel.push(0);
            rebuild(m);
        }
        Row::Var(k) => {
            if let Some((i, l)) = m.var.clone() {
                let e = &m.cats[Kind::Vehicle as usize][i];
                let (name, hash, size) = (e.name.clone(), e.hash, e.size);
                let item = k.checked_sub(1).and_then(|j| l.get(j).cloned());
                let g = *g;
                job = Some(Box::new(move || match item {
                    None => spawn_vehicle_picked(&g, &name, hash, size),
                    Some((set, item, preset)) => spawn_unique(&g, &name, hash, size, &set, item, preset),
                }));
            }
        }
        Row::Action(i @ (20 | 21 | 34)) => {
            m.cars = Some((i, owned_cars(g)));
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(160) => {
            let steps = [(0, tr("Next outfit").to_string()), (0, tr("Previous outfit").to_string())];
            m.cars = Some((160, steps.into_iter().chain(crate::outfit::my_outfits(g)).collect()));
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(181) => {
            m.cars = Some((181, emote_page()));
            m.sel.push(0);
            rebuild(m);
        }
        Row::Car(k) if m.cars.as_ref().is_some_and(|c| c.0 == 181) => {
            if k == 0 {
                crate::emote::NEARBY.fetch_xor(true, Ordering::Relaxed);
                m.cars = Some((181, emote_page()));
            } else if k < 3 {
                let g = *g;
                job = Some(Box::new(move || crate::emote::stop(&g, k == 2)));
            } else if let Some(&(group, _)) = m.cars.as_ref().and_then(|c| c.1.get(k)) {
                m.cars = Some((182, crate::emote::rows(group as usize)));
                m.sel.push(0);
                rebuild(m);
            }
        }
        Row::Car(k) if m.cars.as_ref().is_some_and(|c| c.0 == 182) => {
            let Some(&(scenario, _)) = m.cars.as_ref().and_then(|c| c.1.get(k)) else { return None };
            let g = *g;
            let nearby = right || crate::emote::NEARBY.load(Ordering::Relaxed);
            job = Some(Box::new(move || crate::emote::start(&g, scenario, nearby)));
        }
        Row::Action(183) => shape_page(g, m, crate::shape::PAGE),
        Row::Action(202) => shape_page(g, m, crate::custom::PAGE),
        Row::Action(230) => shape_page(g, m, crate::maps::PAGE),
        Row::Action(231) => shape_page(g, m, crate::maps::MINI),
        Row::Car(k) if let Some(p) = open_pages(m) => {
            let id = m.cars.as_ref().and_then(|c| c.1.get(k)).map(|c| c.0)?;
            if p.first == crate::shape::PAGE && let Some(i) = crate::shape::is_delete(id) {
                m.status = crate::shape::delete(i);
                m.sel.pop();
                m.cars = Some((crate::shape::SAVED, crate::shape::rows(g, crate::shape::SAVED)));
                rebuild(m);
                return None;
            }
            match (p.act)(id) {
                crate::shape::Act::Page(t) => shape_page(g, m, t),
                crate::shape::Act::Name(default) => open_entry(m, tr("Name this shape").to_string(), default.clone(), Want::Shape(Box::leak(default.into_boxed_str()))),
                crate::shape::Act::Say(s) => m.status = s,
                crate::shape::Act::Run => {
                    let g = *g;
                    let run = p.run;
                    job = Some(Box::new(move || run(&g, id)));
                }
            }
        }
        Row::Action(173) => {
            m.cars = Some((173, crate::outfit::worn_pieces(g)));
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(175) => {
            m.cars = Some((175, crate::outfit::skin_pieces(g)));
            m.sel.push(0);
            rebuild(m);
        }
        Row::Car(k) if m.cars.as_ref().is_some_and(|c| c.0 == 175) => {
            let Some(&(id, _)) = m.cars.as_ref().and_then(|c| c.1.get(k)) else { return None };
            let g = *g;
            job = Some(Box::new(move || crate::outfit::toggle_skin(&g, id as u32, (id >> 32) as u32)));
        }
        Row::Car(k) if m.cars.as_ref().is_some_and(|c| c.0 == 173) => {
            let Some(&(id, _)) = m.cars.as_ref().and_then(|c| c.1.get(k)) else { return None };
            let g = *g;
            job = Some(Box::new(move || crate::outfit::toggle_variant(&g, id as u32, (id >> 32) as u32)));
        }
        Row::Action(172) => {
            m.cars = Some((172, vec![(0, String::new()); crate::outfit::LOOKS + 2]));
            m.sel.push(0);
            rebuild(m);
        }
        Row::Car(k) if k >= 2 && m.cars.as_ref().is_some_and(|c| c.0 == 172) && (right || !filled(&crate::outfit::look_label(k - 2))) => ask_name(m, Named::Look, k - 2, true),
        Row::Car(k) if m.cars.as_ref().is_some_and(|c| c.0 == 172) => {
            let g = *g;
            job = Some(Box::new(move || match k {
                0 => crate::outfit::step_look(&g, 1),
                1 => crate::outfit::step_look(&g, -1),
                k => crate::outfit::look_activate(&g, k - 2, right),
            }));
        }
        Row::Action(234) => {
            GUARD_PICK.store(true, Ordering::Relaxed);
            let mut l = weapon_entries(g);
            if l.is_empty() {
                m.status = tr("Not done: the game's weapon list is not readable").into();
                return None;
            }
            let mixed = tr("Mixed (each guard his own)").to_string();
            l.insert(0, Entry { name: mixed.clone(), path: vec![mixed], hash: 0, size: 0.0 });
            m.cats[Kind::Weapon as usize] = l;
            m.at = Some(Kind::Weapon);
            m.path.clear();
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(235) => shape_page(g, m, crate::npcs::PAGE),
        Row::Action(242) => shape_page(g, m, crate::animal::PAGE),
        Row::Action(190) => {
            GUARD_PICK.store(false, Ordering::Relaxed);
            m.cats[Kind::Weapon as usize] = weapon_entries(g);
            if m.cats[Kind::Weapon as usize].is_empty() {
                m.status = tr("Not done: the game's weapon list is not readable").into();
                return None;
            }
            m.at = Some(Kind::Weapon);
            m.path.clear();
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(i @ (170 | 171)) => {
            let look = i == 171;
            let Some(fits) = crate::outfit::note_worn(g) else {
                m.status = tr("Not available for this character").into();
                return None;
            };
            m.cats[Kind::Wardrobe as usize + usize::from(look)] = wardrobe_entries(look, fits);
            m.at = Some(if look { Kind::Look } else { Kind::Wardrobe });
            m.path.clear();
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(i @ (50 | 65 | 79)) => {
            m.pick = Some(match i { 50 => 0, 65 => 1, _ => 2 });
            m.sel.push(0);
            rebuild(m);
        }
        Row::Action(7) => {
            m.slots = true;
            m.sel.push(0);
            rebuild(m);
        }
        Row::Slot(k) if right || !filled(&crate::positions::label(k)) => ask_name(m, Named::Place, k, true),
        Row::Saved(k) if right || !filled(&crate::people::saved_label(k)) => ask_name(m, Named::Person, k, true),
        Row::Slot(k) => {
            let g = *g;
            job = Some(Box::new(move || crate::positions::activate(&g, k, right)));
        }
        Row::Action(89) => {
            m.saved = true;
            m.sel.push(0);
            rebuild(m);
        }
        Row::Saved(k) => {
            let g = *g;
            job = Some(Box::new(move || crate::people::saved_activate(&g, k, right)));
        }
        Row::Pick(w, k) => job = Some(Box::new(move || if w == 0 { crate::character::pick_bond(k) } else { crate::character::pick_temper_for(w - 1, k) })),
        Row::Car(k) if m.cars.as_ref().is_some_and(|c| c.0 == 160) => {
            let g = *g;
            job = Some(Box::new(move || match k {
                0 => crate::outfit::step_mine(&g, 1),
                1 => crate::outfit::step_mine(&g, -1),
                k => crate::outfit::wear_mine(&g, k - 2),
            }));
        }
        Row::Car(k) => {
            static ARMED: Mutex<Option<(u64, std::time::Instant)>> = Mutex::new(None);
            if let Some((what, l)) = m.cars.take()
                && let Some((root, label)) = l.get(k).cloned()
                && (what != 21 || ARMED.lock().unwrap().take().is_some_and(|(r, t)| r == root && t.elapsed() < std::time::Duration::from_secs(3)) || {
                    *ARMED.lock().unwrap() = Some((root, std::time::Instant::now()));
                    m.cars = Some((what, l));
                    let ask = format!("remove {label} for good? Enter again to remove (it cannot be undone)");
                    job = Some(Box::new(move || ask));
                    false
                })
            {
                let g = *g;
                job = Some(Box::new(move || {
                    let Ok(ped) = crate::game::player_ped(&g) else { return tr("no player").into() };
                    match what {
                        21 => match crate::garage::remove_car(&g, ped, root) { Ok(n) => tr("removed {label} ({n} items)").replacen("{label}", label.as_str(), 1).replacen("{n}", &n.to_string(), 1), Err(e) => format!("{}: {e}", tr("remove failed")) },
                        34 => crate::garage::call_car(&g, ped, root).unwrap_or_else(|e| format!("{}: {e}", tr("call failed"))),
                        _ => match crate::garage::copy_car(&g, ped, root) { Ok(s) => format!("{label}: {s}"), Err(e) => format!("{}: {e}", tr("copy failed")) },
                    }
                }));
                m.sel.pop();
                rebuild(m);
            }
        }
        Row::Action(i @ crate::director::BASE..crate::director::END) if right && crate::director::slider(i).is_some() => job = Some(Box::new(move || crate::director::slide(i, true).unwrap_or_default())),
        Row::Action(54) if right => job = Some(Box::new(crate::people::cycle_near)),
        Row::Action(i) if FLY_KEYS.iter().any(|f| f.0 == i) && !crate::toggles::is_on(i - TOGGLE) => {
            let g = *g;
            job = Some(Box::new(move || {
                let s = run_action(&g, i);
                if crate::toggles::is_on(i - TOGGLE) {
                    close_with(FLY_KEYS.iter().find(|f| f.0 == i).map_or("", |f| f.1));
                }
                s
            }));
        }
        Row::Action(47) if right => job = Some(Box::new(crate::people::cycle_squad)),
        Row::Action(i) => {
            let g = *g;
            job = Some(Box::new(move || run_action(&g, i)));
        }
    }
    job
}

const FLY_KEYS: [(usize, &str); 3] = [
    (TOGGLE + 35, "Free camera: WASD move, Space/Ctrl up/down, Shift faster, mouse look"),
    (TOGGLE + 39, "Fly: WASD along the camera, Space up, Ctrl down, Shift faster"),
    (TOGGLE + 23, "Noclip: WASD move, Space/Ctrl up/down, Shift faster"),
];

pub(crate) fn pad_back() {
    let root = {
        let m = MENU.lock().unwrap();
        m.at.is_none() && m.section.is_none() && m.pick.is_none() && !m.slots && !m.saved && m.cars.is_none() && m.var.is_none() && m.search.is_none() && m.fine.is_none() && m.entry.is_none()
    };
    remote(if root { "close" } else { "back" });
}

fn close_with(hint: &'static str) {
    let mut m = MENU.lock().unwrap();
    m.open = false;
    OPEN.store(false, Ordering::Relaxed);
    end_search(&mut m);
    KEYS.lock().unwrap().clear();
    *TOAST_CLOSED.lock().unwrap() = Some((tr(hint).to_string(), std::time::Instant::now()));
}

fn help(m: &Menu, r: &Row) -> &'static str {
    tr(help_en(m, r))
}

fn hint_of(m: &Menu, r: &Row) -> String {
    let named = matches!(r, Row::Slot(_) | Row::Saved(_)) || matches!(r, Row::Car(k) if *k >= 2 && m.cars.as_ref().is_some_and(|c| c.0 == 172));
    match r {
        Row::Num(i) => format!("{} {}", crate::values::hint(*i), tr("Left / Right change it; Enter or A: step, typing, reset.")),
        Row::Fine(k) => format!("{}. {}", crate::values::fine_hint(*k), m.fine.map_or(String::new(), crate::values::hint)),
        _ if named => format!("{} {}", help(m, r), tr("F2 renames it (keyboard).")),
        _ => help(m, r).to_string(),
    }
}

fn help_en(m: &Menu, r: &Row) -> &'static str {
    match r {
        Row::Section(k) => SECTIONS[*k].1,
        Row::Action(i) => match *i {
            143 => "Left / Right: the game's own, off, or a black, red, pink, cyan or orange edge (saved)",
            PARTNER_SET => "Saves the closest person (10 m); the game's switch to Lucia then makes you them",
            PARTNER_CLEAR => "Switching to Lucia plays Lucia again",
            t @ crate::director::BASE..crate::director::END => crate::director::help(t),
            t @ crate::actions::BASE..crate::actions::END => crate::actions::help(t),
            t @ crate::dances::BASE..crate::dances::END => crate::dances::help(t),
            t @ crate::moves::BASE..crate::moves::END => crate::moves::help(t),
            t @ crate::height::BASE..crate::height::END => crate::height::help(t),
            t @ crate::robbery::BASE..crate::robbery::END => crate::robbery::help(t),
            t @ crate::racers::BASE..crate::racers::END => crate::racers::help(t),
            t @ crate::storyx::BASE..crate::storyx::END => crate::storyx::help(t),
            t @ crate::combat::BASE..crate::combat::END => crate::combat::help(t),
            t @ crate::worldx::EXT_BASE..crate::worldx::EXT_END => crate::worldx::ext_help(t),
            t @ crate::trainerz::BASE..crate::trainerz::END => crate::trainerz::help(t),
            t @ crate::trainerq::BASE..crate::trainerq::END => crate::trainerq::help(t),
            t @ crate::trainerp::BASE..crate::trainerp::END => crate::trainerp::help(t),
            t @ crate::randevents::BASE..crate::randevents::END => crate::randevents::help(t),
            t @ crate::plugin::BASE..crate::plugin::END => crate::plugin::help(t),
            crate::bodyscale::ACTIONS..crate::bodyscale::RESET => "Left / Right: size of this part, saved for this character",
            crate::bodyscale::RESET => "Sets every part back to the game's size",
            crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => "Left / Right: size of this face feature, saved for this character",
            crate::bodyscale::FACE_RESET => "Sets every face feature back to the game's",
            t if t == crate::bodyscale::CLIP[2] => "Puts back every piece you wore before the hide test",
            t if crate::bodyscale::CLIP.contains(&t) => "Left / Right: shrinks one bone pair to 0.5 to find what clips (temporary)",
            t if crate::bodyscale::SKIN.contains(&t) => crate::bodyscale::skin_help(t),
            crate::race::ID => "Race vehicle menu: every car is accepted, whatever its rating (rental-only races stay rental-only)",
            LOWER_DETAIL => "Clothes off also adds Lucia's lower detail to bodies without one (only added, never replaces; put back removes it)",
            144 => "Left / Right: how wide the camera sees; the game's own is 100% (saved)",
            145 => "The game decides the field of view again; clears the pick above",
            146 => "You vanish from view, the game's own way; again to come back",
            180 => "Control back if the free camera, noclip or a script left you frozen or the view stuck",
            181 => "The game's own dances, cheers, phone poses, workouts, sitting and lying down, on you or the nearby person",
            160 => "The outfits of whoever you play: Jason, Lucia, Mandy, Vicki or anyone you play as",
            170 => "Any clothing piece of the game's wardrobes that fits your body: Enter puts it on, Enter again takes it off",
            171 => "Hair, makeup, nails, tattoos, body hair, skin details and teeth, the Wardrobe's way",
            175 => "Every layer of your body that is not clothing (pubic hair, skin, details): Enter takes it off, again puts it back",
            174 => "Only your clothes show: head, hair and body vanish and the clothes move on their own; off brings you back",
            173 => "Every piece you wear, one row each: Enter takes it off, Enter again puts it back on",
            172 => "20 slots for whole looks: save what you wear, put it back on with one press (saved)",
            148 => "Everything at 40% speed; again for normal speed",
            149 => "The world stands still and the camera flies free: WASD, Space / Ctrl, Shift faster, mouse turns",
            150 => "The game decides its speed again",
            151 => "Left / Right: background blur, 0% to 1000% of the game's (saved)",
            152 => "Left / Right: blur of fast movement, 0% to 1000% of the game's (saved)",
            153 => "Left / Right: the weather's screen filter, 0% (even picture) to 1000% of the game's (saved)",
            154 => "Left / Right: the green cast of stormy weather, 0% to 1000% of the game's (saved)",
            155 => "Left / Right: coloured fringes at the screen edges, from none (0%) to strong; 100% is the game's (saved)",
            156..=158 => "Left / Right: how much of this colour the whole picture keeps, 0% to 1000% (saved)",
            159 => "Colour filter, white balance, chromatic aberration and tint back to the game's; blur and vignette stay",
            161 => "No banner while you play: the F6 offers (unlock, flip upright, clear wanted, tracker) stay off",
            142 => "No black bars at the top and bottom of the picture; off is the game's own",
            203 => "Planes and helicopters you spawn appear high up (Vehicle values), engine running, you in the seat (saved)",
            204 => "Straight into the driver's seat, no door: a jet whose canopy stays shut, a car you can't reach (reach in Vehicle values)",
            205 => "Tyres can't be shot or punctured: the game's own setting, kept with the vehicle you sit in",
            206 => "Lights on all four sides of the vehicle you sit in, in its own colour; shows on vehicles that have them",
            207 => "The vehicle you sit in, and each you get into: strong, no visible damage, unbreakable lights, no engine or tank fire (saved)",
            208 => "One blip on the vehicle you sit in, or the one you drove last; it follows the vehicle",
            209 => "Takes the vehicle mark off the map",
            210 => "Music files from a folder on this PC play as the vehicle radio (saved; restarts with the game)",
            211 => "When the radio is off: a game station pauses it. Over stations: it plays over any station (turn the game's radio volume down)",
            212 => "The next track",
            213 => "The track before",
            214 => "Plays the folder in a random order; off: by name",
            215 => "My music also plays when you are on foot",
            216 => "Reads the folder again (subfolders too): mp3, wav, wma, aiff, au",
            217 => "Enter: the folder whose path is on the clipboard (Explorer: Shift + right click, Copy as path); anything else: the default folder (music in worldsmith's data folder)",
            218 => "The file playing now",
            220 => "Puts the Day, Month and Year above into the game (the value shown is the game's date now); a save keeps it",
            221 => "The date the game had before Set the date was first used; a save keeps it",
            222 => "The weather's lightning flashes once, whatever the weather",
            226 => "Keyboard: type words of a prop's name or group (chair, bottle, sign); up to 100 props",
            227 => "The last 20 props you spawned from this list, newest first",
            228 => "Removes the last prop you spawned",
            229 => "Removes every prop you spawned; the game's own props stay",
            230 => "The game's map parts (IPLs), named where known: switch them on and off, read back from the game",
            232 => "Save first: passes the story mission running now as if you finished it, by the mission's own pass; your story save changes and it cannot be undone",
            231 => "Go to the maps of three of the game's minigames (their map parts load first) and come back",
            219 => "The car you drive flies: W / RT throttle, S / LT brake, Down / stick back climbs, Up / stick forward dives, Left / Right banks; take off fast with the nose up (values: Vehicle values)",
            202 => "The vehicle you sit in, laid out like the customs shop: parts per slot, performance, tuning numbers, presets per model",
            183 => "Every body control of the character you play: breasts, butt, muscle, weight and the rest, groups, random, undo, saved shapes",
            233 => "Full health for your bodyguards, the hurt walk and blood gone; a hurt guard also heals up by himself",
            234 => "The weapon every bodyguard carries, from the whole weapon list (now and for new guards; saved); Mixed: each his own",
            235 => "The living adults around you, nearest first, with their distance: play as one or spawn a copy",
            236 => "Nearby NPCs get a gun and attack you (your bodyguards fight back); may break missions. Off calms them and takes their rounds; never saved",
            237 => "NPCs around you, police too, get a random weapon (reach in Chaos); off takes the rounds back, police keep theirs. Not seen working yet",
            238 => "Now and then a vehicle of a random kind and colour appears ahead; the oldest goes first, never one someone sits in. Not seen working yet",
            239 => "With Random vehicles: aircraft too, high up with the engine running",
            240 => "With Random vehicles: boats too, only where the place ahead is water",
            241 => "Removes only what Chaos made; the one you or an NPC sits in stays",
            242 => "Play as one of the game's animals, by group; Back to yourself returns. Animals carry no weapons, the map may not open, and fish and sea life die on land",
            260..=268 => "Adds this one to your bodyguards (up to 10: then the oldest leaves)",
            270 => "Every bodyguard, now and the ones you bring later, cannot be hurt (saved)",
            269 => "Every model by kind: people (story characters, police, military, gangs, women, men...) and animals; Enter adds that one to your bodyguards",
            243 => "Jason or Lucia (whoever you play) owns every clothing piece the game has for them, as if bought: it all shows in their own wardrobe in the game",
            190 => "Every weapon of the game by kind, its special variants, or All weapons: Enter gives it with the rounds set in Weapons values",
            191 => "Lifts the one-per-kind carry limit (two pistols, every rifle); off may drop extra weapons later",
            192 => "Your shots go exactly where the crosshair points (yours only; pellets still spread, recoil still moves the aim)",
            193 => "Each hit sets off a small nuke (size and gap in Weapons values); keep your distance or use Invincible",
            194 => "Takes soot, dirt and rust off the weapon in hand",
            195 => "The weapon in hand, and each one you fire while on, never wears (saved)",
            196 => "Each shot takes you to where it hit; a vehicle hit puts you in its driver's seat, or a free passenger seat",
            197 => "Remembers every weapon you carry with its rounds, also after a restart",
            198 => "Takes your weapons away, then gives the saved ones back with their rounds",
            199 => "Every weapon you carry to its maximum, the clip in hand too",
            200 => "Takes every weapon away",
            201 => "Left / Right: Off, Fire, Explosion, Water or Firework where each shot hits (saved)",
            247 => "Into the nearest train within the train reach: the driver's seat if nobody drives it, else a free passenger seat; nobody is pulled out",
            248 => "Back to the spot your last teleport left (waypoint, objective, saved position, forward, up, train, teleport gun, minigame map); press again to go forward",
            245 => "Off, logos and intros, or every video (the menu's background videos too): the launcher's own movie skip (Darner, VIctory), from its next start",
            246 => "The opening scenes play at 100 times speed, the game's own switch; it only matters while the opening is ahead (saved)",
            244 => "Your position X / Y / Z, heading, the game's clock and frames per second on one line at the bottom (menu closed; saved)",
            k @ 223..=225 => ["No new trains run on the tracks (the game's own switch); ones already out ride on (saved)", "No new boats sail around you (the game's own switch); ones already out stay (saved)", "The game makes no new police walking or driving around; a wanted level still sends them (saved)" ][k - 223],
            t @ TOGGLE.. => ["The clip never runs dry", "Never fall over", "Falls do not hurt", "Focus meter always full", "Explosions do not hurt you", "People walking around: Left / Right", "Moving cars: Left / Right; parked cars stay", "Nitrous never runs out", "Retired", "The police leave you alone", "Bullets explode", "The car you drive takes no damage", "Repairs the car you drive every second", "Keeps the car you drive spotless", "Everything moves in slow motion", "The clock stops", "Health comes back quickly", "Nobody reacts to you", "Hits, bumps and blasts do not knock you over", "Bullets do not hurt you", "Fire does not hurt you", "The tank of the car you drive stays full", "Clear sky, held", "Fly through anything: WASD, Space up, Ctrl down, Shift faster", "Weapons out where the game holsters them", "Retired: Reputation > Relationship status", "Keeps the suspect stars you have now", "Holds skip while a cutscene plays", "Presses Skip on the mission failed screen (offered from the third fail)", "First-person camera, on foot and in cars", "Cash on hand has no $20,000 cap", "Your speed in km/h and mph while you drive (menu closed)", "Sprint up to half again as fast", "You turn half see-through", "Drivers around you drive fast and hard", "Fly the camera: mouse turns, WASD, Space up, Ctrl down, Shift faster", "No HUD on screen", "Bullets set people on fire (the game's own cheat)", "Your punches and kicks send people flying", "Real flight: WASD along the camera, Space up, Ctrl down, Shift faster; no key hovers", "People within 40 m arm up and fight each other; off calms them", "Story characters around you can be killed (missions may break); off protects them again"].get(t - TOGGLE).copied().unwrap_or(""),
            2 => "Pick any vehicle by name",
            10 => "Sit in the vehicle you spawned last",
            3 => "Brings the closest car to you",
            22 => "The car you sit in becomes your active car",
            34 => "Delivers one of your garage cars to you",
            20 => "Duplicates an owned car into a free garage spot",
            21 => "Deletes an owned car for good",
            32 if TRACKED.load(Ordering::Relaxed) => "This car has an advanced tracker: remove it",
            32 => "Removes a tracker from the car you are in",
            19 => "A random look for the car you are in",
            33 => "Every part slot filled (a random part in each), new paint",
            90 => "Puts back the clothes Take off all clothes took off",
            12 => "Dirt colour of the last spawned vehicle: Left / Right",
            26 => "Nothing can hurt you",
            7 => "10 slots: Enter saves an empty one or takes you to a saved one; Right saves over it",
            5 => "50 m the way you face",
            6 => "Straight up 20 m",
            9 => "Jump to the waypoint you set on the map (your car comes along)",
            53 => "Jump to the end of the mission's GPS route",
            62 => "Skips the current mission stage, as the game's own skip. Game saves are blocked for 3 min (a skip can pass the mission)",
            54 => "Right: next action; Enter: everyone within 30 m",
            55 => "Left / Right: people, vehicles, loot (guns, ammo, cash, drugs) or all: police blue, hostile red, dead grey",
            30 => "Repairs the car you are in or next to",
            36 => "Puts the car back on its wheels",
            37 => "A big push forward",
            38 => "Fills the tank",
            39 => "Every dirt layer maxed: dirt, mud, inside, wet",
            40 => "Locks or unlocks the car you are in or next to",
            41 => "Left / Right: weather, held and saved, snow included; Game hands it back",
            42 => "Where the menu sits on screen: Left / Right",
            80 => "Every toggle off, picks to defaults, Natural reputation, guards gone; saved positions and cars stay",
            83 => "Chest soft-body motion of adult bodies (everyone): Left / Right picks a preset; any number in Jiggle fine tune",
            84 => "Butt soft-body motion of adult bodies (everyone); above Game also more side to side: Left / Right picks a preset; any number in Jiggle fine tune",
            67 => "Starts or stops the engine of the car you are in",
            68 => "Headlights: game, always on, always off",
            69 => "Opens every door, hood and trunk, or shuts them",
            70 => "Both indicators blinking",
            71 => "Your active car, parked in front of you",
            73 => "Everyone within 50 m dies; not you, your bodyguards or story characters",
            74 => "Explosions at the map waypoint (at least 150 m away)",
            75 => "Removes cars and people around you (not yours); again for more",
            76 => "Play the other lead; not in missions, cutscenes or a car",
            77 => "Take over the closest person (10 m); save only as yourself",
            78 => "Back into your own character",
            81 | 82 => "Become her, dressed, beside you; Back to yourself returns and removes her",
            72 => "The car you are in drives you to the map waypoint; again to take over",
            44 => "Spawns Count of the chosen person around you",
            63 => "Count of the chosen person, armed, attack you from ~50 m (law models won't: a local is used)",
            64 => "Left / Right: who spawns and bodyguards are (chosen at once)",
            45 => "Pick who Spawn person and Bodyguards make",
            46 => "How many Spawn person makes: Left / Right",
            66 => "How many bodyguards the Bodyguards row brings: Left / Right",
            47 => "Right: chosen person / Mandy & Vicki; Enter: the armed guards (count on the next row)",
            57 => "Next outfit: the last spawned person (10 m), else whoever is within 3 m",
            58 => "One piece off: the last spawned (10 m), else whoever is within 3 m",
            59 => "Puts back what came off (same person rule)",
            60 => "All your clothes off, or all back on",
            61 => "All clothes off the bodyguards (also new ones), or back on",
            48 => "Sends the bodyguards away",
            49 => "A quick full set: one gun of each kind, thrown and melee, ammo full",
            50 => "Jason & Lucia: pick a status, held until Natural",
            65 => "Jason's Criminal Profile (whoever you play): pick one, held until Natural",
            79 => "Lucia's Criminal Profile (whoever you play): pick one, held until Natural",
            51 => "Puts a vest on if you have none and fills it",
            52 => "How the law knows you (suspect stars): Left / Right",
            31 => "Hour of the day, 00:00 to 23:00: Left / Right",
            29 => "Full health",
            13 => "Tops your wallet up to $20,000, or adds $1,000,000 with No wallet limit on",
            35 => "Tops the bank account up to the game's $400,000 limit",
            85 => "Cash on hand of the two character slots, then the shared bank (Enter reads again)",
            86 => "Removes every dollar in the bank account; press twice",
            87 => "As many stars as the game allows right now",
            88 => "The closest person (10 m) again, same model and outfit, 3 m in front of you",
            91 => "Stops worldsmith and unloads it from the game; press twice",
            92 => "Enter: the next F-key for opening and closing the menu (saved)",
            94 => "Body fat level of the character you play: Left / Right, then Apply",
            95 => "Muscle level of the character you play: Left / Right, then Apply",
            96 => "The game's 17 body types (each sets its weight and muscle): Left / Right, then Apply",
            97 => "Dresses the body now, as waking up does (in a mission: once it lets go)",
            93 => "Enter: the next F-key for doing what a prompt offers (saved)",
            99 => "Left / Right: buttons held together flip first person (saved); each still does its own thing in the game",
            8 => "Left / Right: buttons held together do what a prompt offers, like its key (saved)",
            98 => "Menu language: Left / Right (saved). Translations are made by players: see the project page",
            89 => "10 slots: Enter spawns a saved person (empty: saves the closest); Right saves over it",
            _ => "",
        },
        Row::Search => "Enter, or Tab on any page: type to find any row",
        Row::Slot(_) => "Enter: go there (empty: save here); Right: save here over it (your car comes along)",
        Row::Car(k) if let Some(p) = open_pages(m) => m.cars.as_ref().and_then(|c| c.1.get(*k)).map_or("", |c| (p.hint)(c.0)),
        Row::Car(_) if m.cars.as_ref().is_some_and(|c| c.0 == 175) => "Enter: take this layer off (it stays off); again: put it back on",
        Row::Car(_) if m.cars.as_ref().is_some_and(|c| c.0 == 173) => "Enter: take this piece off; again: put it back on",
        Row::Car(0) if m.cars.as_ref().is_some_and(|c| c.0 == 181) => "Enter switches who the animations below are for: you, or the person next to you (or the one you spawned last)",
        Row::Car(1) if m.cars.as_ref().is_some_and(|c| c.0 == 181) => "Ends your dance or pose the game's way, with its exit; walking off ends it too",
        Row::Car(2) if m.cars.as_ref().is_some_and(|c| c.0 == 181) => "Ends the dance or pose of the person next to you (or the one you spawned last)",
        Row::Car(_) if m.cars.as_ref().is_some_and(|c| c.0 == 181) => "One row per animation of this group",
        Row::Car(_) if m.cars.as_ref().is_some_and(|c| c.0 == 182) => "Enter: start it on whoever Who does it names (page before). Seats and railings look best near one",
        Row::Car(0) if m.cars.as_ref().is_some_and(|c| c.0 == 172) => "Puts on the next saved look; again for the one after",
        Row::Car(1) if m.cars.as_ref().is_some_and(|c| c.0 == 172) => "Puts on the saved look before; again for the one before that",
        Row::Car(_) if m.cars.as_ref().is_some_and(|c| c.0 == 172) => "Enter: wear this look (empty: save what you wear); Right: save what you wear over it",
        Row::Car(0) if m.cars.as_ref().is_some_and(|c| c.0 == 160) => "Puts on the outfit after the one on now; again for the next",
        Row::Car(1) if m.cars.as_ref().is_some_and(|c| c.0 == 160) => "Puts on the outfit before the one on now; again for the one before",
        Row::Car(2) if m.cars.as_ref().is_some_and(|c| c.0 == 160) => "Your whole look from before the first outfit you picked here",
        Row::Car(_) if m.cars.as_ref().is_some_and(|c| c.0 == 160) => "Enter: wear this outfit; the menu stays here to try the next",
        Row::Saved(_) => "Enter: spawn this person 3 m ahead (empty: save the closest); Right: save the closest over it",
        Row::Pick(_, 0) => "The game decides again: what it had is put back",
        Row::Pick(..) => "Forced now and put back whenever it drifts (saved)",
        Row::Leaf(_) if matches!(m.at, Some(Kind::Wardrobe | Kind::Look)) => "Enter: put it on (its wardrobe loads first, up to 6 held); Enter again: take it off",
        Row::Group(..) | Row::Leaf(_) if m.at == Some(Kind::Weapon) => "Select a weapon to get it with ammo (rounds in Weapons values)",
        _ if m.at.is_some() => "",
        _ => "",
    }
}

#[derive(Debug)]
enum Tail {
    None,
    Toggle(bool),
    More(Option<usize>),
    Field(bool),
    Slider(String, Option<usize>, usize),
    Value(String),
    Detail(String),
}

fn row_view(l: String) -> (String, Tail) {
    if let Some((t, d)) = l.split_once('\t') {
        return (t.into(), Tail::Detail(d.into()));
    }
    if let Some(t) = l.strip_suffix(": on") {
        return (t.into(), Tail::Toggle(true));
    }
    if let Some(t) = l.strip_suffix(": off") {
        return (t.into(), Tail::Toggle(false));
    }
    if let Some((t, rest)) = l.split_once("  \u{25b8}") {
        let n = rest.trim().trim_start_matches('(').trim_end_matches(')').parse().ok();
        return (t.into(), Tail::More(n));
    }
    (l, Tail::None)
}

static TOAST: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

static BANNER_BIN: &[u8] = include_bytes!("banner.bin");
static BANNER: std::sync::OnceLock<Vec<(usize, usize, Vec<u32>)>> = std::sync::OnceLock::new();
static BANNER_AT: Mutex<Option<(usize, usize, Vec<u32>)>> = Mutex::new(None);

fn banner_levels() -> &'static [(usize, usize, Vec<u32>)] {
    BANNER.get_or_init(|| unsafe {
        use windows_sys::Win32::Storage::Compression::*;
        // Looked up at run time rather than imported: Wine's cabinet.dll has no Compression API, and
        // calling an import Wine lacks stops the process. Without these the menu just has no banner.
        type Create = unsafe extern "system" fn(COMPRESS_ALGORITHM, *const COMPRESS_ALLOCATION_ROUTINES, *mut DECOMPRESSOR_HANDLE) -> i32;
        type Unpack = unsafe extern "system" fn(DECOMPRESSOR_HANDLE, *const core::ffi::c_void, usize, *mut core::ffi::c_void, usize, *mut usize) -> i32;
        type Close = unsafe extern "system" fn(DECOMPRESSOR_HANDLE) -> i32;
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
        let name: Vec<u16> = "cabinet.dll".encode_utf16().chain(std::iter::once(0)).collect();
        let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if lib.is_null() {
            return Vec::new();
        }
        let (Some(create), Some(unpack), Some(close)) = (
            GetProcAddress(lib, c"CreateDecompressor".as_ptr().cast()),
            GetProcAddress(lib, c"Decompress".as_ptr().cast()),
            GetProcAddress(lib, c"CloseDecompressor".as_ptr().cast()),
        ) else {
            log!("menu: no Compression API in cabinet.dll (Wine?): menu without banner");
            return Vec::new();
        };
        type Proc = unsafe extern "system" fn() -> isize;
        let (create, unpack, close) = (
            std::mem::transmute::<Proc, Create>(create),
            std::mem::transmute::<Proc, Unpack>(unpack),
            std::mem::transmute::<Proc, Close>(close),
        );
        let mut d = std::ptr::null_mut();
        if create(COMPRESS_ALGORITHM_LZMS, std::ptr::null(), &mut d) == 0 {
            return Vec::new();
        }
        let mut n = 0usize;
        unpack(d, BANNER_BIN.as_ptr().cast(), BANNER_BIN.len(), std::ptr::null_mut(), 0, &mut n);
        let mut raw = vec![0u8; n];
        let ok = unpack(d, BANNER_BIN.as_ptr().cast(), BANNER_BIN.len(), raw.as_mut_ptr().cast(), n, &mut n) != 0;
        close(d);
        let u16_at = |i: usize| raw.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let count = if ok { u16_at(0) } else { 0 };
        let mut at = 2 + count * 4;
        let mut v = Vec::new();
        for k in 0..count {
            let (w, h) = (u16_at(2 + k * 4), u16_at(4 + k * 4));
            let Some(b) = raw.get(at..at + w * h * 4) else { break };
            v.push((w, h, b.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect()));
            at += w * h * 4;
        }
        log!("menu: banner levels {:?}", v.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>());
        v
    })
}

fn banner_height(w: i32) -> Option<i32> {
    banner_levels().first().map(|(bw, bh, _)| ((w as usize * bh + bw / 2) / bw) as i32)
}

fn resample(src: &[u32], sw: usize, sh: usize, w: usize, h: usize) -> Vec<u32> {
    if (sw, sh) == (w, h) {
        return src.to_vec();
    }
    let axis = |n_in: usize, n_out: usize| -> Vec<(usize, Vec<f32>)> {
        let scale = n_in as f32 / n_out as f32;
        let r = scale.max(1.0);
        (0..n_out)
            .map(|o| {
                let c = (o as f32 + 0.5) * scale - 0.5;
                let lo = (c - r).ceil().max(0.0) as usize;
                let hi = ((c + r).floor().max(0.0) as usize).min(n_in - 1);
                let mut wt: Vec<f32> = (lo..=hi).map(|i| (1.0 - (i as f32 - c).abs() / r).max(0.0)).collect();
                let sum = wt.iter().sum::<f32>().max(1e-6);
                wt.iter_mut().for_each(|x| *x /= sum);
                (lo, wt)
            })
            .collect()
    };
    let ch = |p: u32| [0, 8, 16, 24].map(|sh| ((p >> sh) & 0xff) as f32);
    let mut tmp = vec![[0f32; 4]; w * sh];
    let ax = axis(sw, w);
    for y in 0..sh {
        for (x, (lo, wt)) in ax.iter().enumerate() {
            let acc = &mut tmp[y * w + x];
            for (j, f) in wt.iter().enumerate() {
                let c = ch(src[y * sw + lo + j]);
                (0..4).for_each(|k| acc[k] += c[k] * f);
            }
        }
    }
    let mut out = vec![0u32; w * h];
    for (y, (lo, wt)) in axis(sh, h).iter().enumerate() {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for (j, f) in wt.iter().enumerate() {
                (0..4).for_each(|k| acc[k] += tmp[(lo + j) * w + x][k] * f);
            }
            out[y * w + x] = (0..4).fold(0, |p, k| p | ((acc[k].round().clamp(0.0, 255.0) as u32) << (k * 8)));
        }
    }
    out
}

fn draw_banner(px: &mut [u32], w: i32, under: u32) -> bool {
    let Some(h) = banner_height(w) else { return false };
    let (w, h) = (w as usize, h as usize);
    let mut at = BANNER_AT.lock().unwrap();
    if at.as_ref().is_none_or(|a| (a.0, a.1) != (w, h)) {
        let levels = banner_levels();
        let (sw, sh, src) = levels.iter().rev().find(|l| l.0 >= w).unwrap_or(&levels[0]);
        *at = Some((w, h, resample(src, *sw, *sh, w, h)));
    }
    let Some((_, _, b)) = at.as_ref() else { return false };
    for (d, &p) in px.iter_mut().zip(b) {
        let a = p >> 24;
        let c = |sh: u32| (((p >> sh) & 0xff) + ((under >> sh) & 0xff) * (255 - a) / 255).min(255) << sh;
        *d = c(16) | c(8) | c(0);
    }
    true
}

const CYAN: u32 = 0x40eeff;
const MAGENTA: u32 = 0xff20d9;
const HOT_PINK: u32 = 0xff2c76;
const ORANGE: u32 = 0xff7406;
const BAR: u32 = 0x150a1f;
const ROW: u32 = 0x0c0612;
const PANEL: u32 = 0x1a0f26;
const DIM: u32 = 0xa898bc;

fn render(client_h: i32) -> Option<(i32, i32, Vec<u32>)> {
    {
        let (title, lines, sel, total, first, win, status, hint, foot_keys) = {
            let m = MENU.lock().unwrap();
            let glow = |r: &Row| matches!(r, Row::Action(32)) && TRACKED.load(Ordering::Relaxed);
            let line = |r: &Row, is_sel: bool| match r {
                Row::Search => (is_sel, String::new(), Tail::Field(false), false),
                &Row::Action(i) if let Some((at, n)) = slider(i) => {
                    let l = row_label(&m, r);
                    let (name, value) = l.rsplit_once(": ").map_or((l.clone(), String::new()), |(a, b)| (a.to_string(), b.to_string()));
                    (is_sel, name, Tail::Slider(value, at, n), false)
                }
                &Row::Num(i) => {
                    let n = crate::values::num(i);
                    let label = n.map_or("", |n| crate::values::label(&n)).to_string();
                    let v = crate::values::shown(i);
                    let mark = format!(" ({})", tr("untested"));
                    let v = if crate::values::untested(i) && label.chars().count() + v.chars().count() + mark.chars().count() <= VALUE_ROOM { v + &mark } else { v };
                    (is_sel, label, Tail::Value(v), false)
                }
                Row::Fine(0) => {
                    let i = m.fine.unwrap_or(0);
                    (is_sel, crate::values::num(i).map_or("", |n| crate::values::label(&n)).to_string(), Tail::Value(crate::values::shown(i)), false)
                }
                _ => {
                    let (l, t) = row_view(row_label(&m, r));
                    (is_sel, l, t, glow(r))
                }
            };
            if let Some(s) = &m.search
                && let Some(p) = crate::teleports::parse_coords(&s.text)
            {
                let lines = vec![(false, s.text.clone(), Tail::Field(true), false), (true, format!("{} {:.1}, {:.1}, {:.1}", tr("Teleport to"), p[0], p[1], p[2]), Tail::None, false)];
                (tr("Search").to_string(), lines, 0, 1, 0, ROWS - 1, m.status.clone(), tr("Enter: go to these coordinates (with your car)").to_string(), 0)
            } else if let Some(s) = &m.search {
                let win = ROWS - 1;
                let first = s.sel.saturating_sub(win / 2).min(s.hits.len().saturating_sub(win));
                let mut lines = vec![(false, s.text.clone(), Tail::Field(true), false)];
                lines.extend(s.hits.iter().enumerate().skip(first).take(win).filter_map(|(i, &h)| {
                    let f = m.index.get(h)?;
                    let (sel, l, t, g) = line(&f.row, i == s.sel);
                    Some((sel, format!("{l}  \u{00b7} {}", section_name(f.section)), t, g))
                }));
                if s.hits.is_empty() && !s.text.trim().is_empty() {
                    lines.push((false, tr("Nothing matches. Try wanted, car, teleport").into(), Tail::None, false));
                }
                let hint = s.hits.get(s.sel).and_then(|&h| m.index.get(h)).map_or(String::new(), |f| hint_of(&m, &f.row));
                let hint = if s.text.is_empty() { tr("Type a few letters: wanted, god, car, teleport, cash").to_string() } else if s.text.starts_with("tp ") { tr("Type x y z, e.g. tp 100 -250.5 30").to_string() } else { hint };
                (tr("Search").to_string(), lines, s.sel, s.hits.len(), first, win, m.status.clone(), hint, 0)
            } else if let Some(e) = &m.entry {
                let lines = vec![(false, e.text.clone(), Tail::Field(true), false), (e.sel == 0, tr("OK").to_string(), Tail::None, false), (e.sel == 1, tr("Cancel").to_string(), Tail::None, false)];
                let hint = match e.what {
                    Want::Num(i) => format!("{} {}", tr("Type a number; empty puts the default back."), crate::values::hint(i)),
                    Want::Name(..) | Want::Shape(_) => tr("Enter or A keeps this name; type to change it (keyboard).").to_string(),
                    Want::PropSearch => tr("Type words of a prop's name or group, then Enter").to_string(),
                };
                (e.title.clone(), lines, e.sel + 1, 3, 0, ROWS, m.status.clone(), hint, 3)
            } else {
                let sel = *m.sel.last().unwrap_or(&0);
                let first = sel.saturating_sub(ROWS / 2).min(m.rows.len().saturating_sub(ROWS));
                let lines: Vec<(bool, String, Tail, bool)> = m.rows.iter().enumerate().skip(first).take(ROWS).map(|(i, r)| line(r, i == sel)).collect();
                let title = match (m.at, m.section) {
                    _ if m.slots => tr(ROOT[7]).to_string(),
                    _ if m.saved => tr(ROOT[89]).to_string(),
                    _ if m.cars.as_ref().is_some_and(|c| c.0 == 160) => tr("Outfits").to_string(),
                    _ if m.cars.as_ref().is_some_and(|c| c.0 == 172) => tr("Saved looks").to_string(),
                    _ if m.cars.as_ref().is_some_and(|c| c.0 == 173) => tr("What you wear").to_string(),
                    _ if m.cars.as_ref().is_some_and(|c| c.0 == 175) => tr("Skin pieces").to_string(),
                    _ if m.cars.as_ref().is_some_and(|c| c.0 == 181) => tr("Dances & emotes").to_string(),
                    _ if m.fine.is_none() && let Some(p) = open_pages(&m) => (p.title)(m.cars.as_ref().map_or(0, |c| c.0)),
                    _ if m.cars.as_ref().is_some_and(|c| c.0 == 182) => {
                        let group = m.cars.as_ref().and_then(|c| c.1.first()).and_then(|r| crate::emote::group_of(r.0)).unwrap_or(0);
                        let who = if crate::emote::NEARBY.load(Ordering::Relaxed) { tr("nearby person") } else { tr("you") };
                        format!("{}  /  {}  ({who})", tr("Dances & emotes"), tr(crate::emote::GROUPS[group]))
                    }
                    _ if m.fine.is_some() => m.fine.and_then(crate::values::num).map_or(String::new(), |n| crate::values::label(&n).to_string()),
                    _ if m.pick.is_some() => match m.pick.unwrap_or(0) % 3 { 0 => tr(ROOT[50]).to_string(), w => format!("{}: {}", tr("Criminal status"), ["Jason", "Lucia"][w - 1]) },
                    (Some(k), _) => std::iter::once(match k { Kind::Wardrobe => tr("Wardrobe"), Kind::Look => tr("Appearance"), Kind::Weapon if GUARD_PICK.load(Ordering::Relaxed) => tr("Bodyguards' weapon"), Kind::Person if GUARD_MODEL.load(Ordering::Relaxed) => tr("Bodyguards"), Kind::Weapon => tr("Pick a weapon"), _ => tr(ROOT[k as usize]) }.to_string()).chain(m.path.iter().map(|p| group_label(p))).collect::<Vec<_>>().join("  /  "),
                    (None, Some(k)) => chain(k).iter().map(|&j| tr(SECTIONS[j].0)).collect::<Vec<_>>().join("  /  "),
                    _ => tr("Main menu").to_string(),
                };
                let hint = m.rows.get(sel).map_or(String::new(), |r| hint_of(&m, r));
                let keys = if matches!(m.rows.get(sel), Some(&Row::Action(i)) if m.at.is_none() && slider(i).is_some()) || matches!(m.rows.get(sel), Some(Row::Num(_) | Row::Fine(0))) { 2 } else { 1 };
                (title, lines, sel, m.rows.len(), first, ROWS, m.status.clone(), hint, keys)
            }
        };
        let toast = {
            let mut t = TOAST.lock().unwrap();
            if t.as_ref().is_none_or(|(s, _)| *s != status) {
                *t = Some((status.clone(), std::time::Instant::now()));
            }
            t.as_ref().filter(|(s, at)| !s.is_empty() && (s == "working..." || at.elapsed().as_secs() < 4 + (s.chars().count() / 40) as u64)).map(|(s, _)| s.clone())
        };
        // Everything the picture depends on. The overlay asks for a frame every 50 ms while the
        // menu is open; most of those frames are the same picture, and painting it is a device
        // context, fonts, a DIB and a per-pixel pass. Same key: the last picture, no GDI work.
        let key = format!(
            "{title:?}{lines:?}{sel}/{total}/{first}/{win}{status:?}{hint:?}{foot_keys}{toast:?}{client_h}/{}/{}/{}",
            KEY_OPEN.load(Ordering::Relaxed),
            crate::padmenu::active(),
            crate::lang::code()
        );
        static FRAME: Mutex<Option<(String, (i32, i32, Vec<u32>))>> = Mutex::new(None);
        if let Some((k, f)) = FRAME.lock().unwrap().as_ref()
            && *k == key
        {
            return Some(f.clone());
        }
        let out = paint_menu(client_h, title, lines, sel, total, first, win, hint, foot_keys, toast);
        *FRAME.lock().unwrap() = out.clone().map(|f| (key, f));
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_menu(client_h: i32, title: String, lines: Vec<(bool, String, Tail, bool)>, sel: usize, total: usize, first: usize, win: usize, hint: String, foot_keys: i32, toast: Option<String>) -> Option<(i32, i32, Vec<u32>)> {
    unsafe {

        let k = (client_h as f32 / 1080.0).clamp(0.7, 2.5);
        let s = |v: i32| (v as f32 * k).round() as i32;
        let pw = s(440);
        let (head, bar, rh, foot, gap, toast_h) = (banner_height(pw).unwrap_or(s(96)), s(36), s(38), s(34), s(10), s(46));
        // a line break starts a new line (the first run tip has three)
        let wrap_lines = |t: &str, per: usize| t.split('\n').map(|l| l.chars().count().max(1).div_ceil(per)).sum::<usize>();
        let hint_h = if hint.is_empty() { 0 } else { s(12) + s(20) * wrap_lines(&hint, 54) as i32 };
        let toast_h = match &toast { Some(t) => s(18) + s(26) * wrap_lines(t, 38) as i32, None => toast_h };
        let rows_h = rh * (lines.len().max(1) as i32) + hint_h;
        let list_h = rows_h - hint_h;
        let panel_h = head + bar + rows_h + foot;
        let (w, hh) = (pw, panel_h + gap + toast_h);

        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -hh;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            return None;
        }
        let old_bmp = SelectObject(dc, bmp);
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * hh) as usize);
        let mut alpha: Vec<(RECT, u8)> = Vec::new();
        let rect = |l: i32, t: i32, r: i32, b: i32| RECT { left: l, top: t, right: r, bottom: b };
        let fill = |px: &mut [u32], r: &RECT, c: u32, c2: u32| {
            let span = (r.right - r.left).max(1) as f32;
            for x in r.left.max(0)..r.right.min(w) {
                let f = (x - r.left) as f32 / span;
                let mix = |sh: u32| {
                    let (a, b) = ((c >> sh) & 0xff, (c2 >> sh) & 0xff);
                    ((a as f32 + (b as f32 - a as f32) * f) as u32) << sh
                };
                let col = mix(16) | mix(8) | mix(0);
                for y in r.top.max(0)..r.bottom.min(hh) {
                    px[(y * w + x) as usize] = col;
                }
            }
        };

        let rh_ = rect(0, 0, w, head);
        let banner = draw_banner(px, w, BAR);
        if !banner {
            fill(px, &rh_, MAGENTA, ORANGE);
        }
        alpha.push((rh_, 255));
        let rb = rect(0, head, w, head + bar);
        fill(px, &rb, BAR, BAR);
        alpha.push((rb, 238));
        let rr = rect(0, head + bar, w, head + bar + rows_h);
        fill(px, &rr, ROW, ROW);
        alpha.push((rr, 205));
        for (i, (is_sel, _, tail, glow)) in lines.iter().enumerate() {
            let y = head + bar + rh * i as i32;
            let r = rect(0, y, w, y + rh);
            if matches!(tail, Tail::Field(_)) {
            } else if *is_sel {
                fill(px, &r, MAGENTA, ORANGE);
                alpha.push((r, 250));
            } else if *glow {
                fill(px, &r, 0x7a0f3a, 0x7a0f3a);
                alpha.push((r, 225));
            }
            if let Tail::Slider(_, at, n) = tail {
                let right = w - s(20) - if total > win { s(4) } else { 0 };
                let bx = right - s(SLIDER_VALUE) - s(8) - s(SLIDER_BAR);
                let step = s(SLIDER_BAR) as f32 / *n as f32;
                for j in 0..*n {
                    let x0 = bx + (step * j as f32).round() as i32;
                    let x1 = (bx + (step * (j + 1) as f32).round() as i32 - s(2)).max(x0 + 1);
                    let cur = *at == Some(j);
                    let hgt = if cur { s(14) } else { s(6) };
                    let c = match (cur, *is_sel) {
                        (true, true) => 0xffffff,
                        (true, false) => CYAN,
                        (false, true) => 0x8a2a5e,
                        (false, false) => 0x3a2a4c,
                    };
                    let nr = rect(x0, y + (rh - hgt) / 2, x1, y + (rh + hgt) / 2);
                    fill(px, &nr, c, c);
                    alpha.push((nr, 255));
                }
            }
        }
        if total > win {
            let track = rect(w - s(4), head + bar, w, head + bar + list_h);
            let th = (list_h as usize * win / total).max(s(16) as usize) as i32;
            let ty = head + bar + ((list_h - th) as usize * first / (total - win).max(1)) as i32;
            fill(px, &track, 0x2c2038, 0x2c2038);
            let thumb = rect(w - s(4), ty, w, ty + th);
            fill(px, &thumb, CYAN, CYAN);
            alpha.push((track, 240));
            alpha.push((thumb, 255));
        }
        if hint_h > 0 {
            let rhint = rect(0, head + bar + list_h, w, head + bar + rows_h);
            fill(px, &rhint, PANEL, PANEL);
            alpha.push((rhint, 238));
        }
        let rf = rect(0, head + bar + rows_h, w, panel_h);
        fill(px, &rf, BAR, BAR);
        alpha.push((rf, 238));
        let accent = rect(0, head + bar + rows_h, w, head + bar + rows_h + s(2));
        fill(px, &accent, MAGENTA, ORANGE);
        alpha.push((accent, 255));
        if toast.is_some() {
            let rt = rect(0, panel_h + gap, w, hh);
            fill(px, &rt, PANEL, PANEL);
            alpha.push((rt, 232));
            let st = rect(0, panel_h + gap, s(5), hh);
            fill(px, &st, MAGENTA, ORANGE);
            alpha.push((st, 255));
        }

        let bgr = |c: u32| ((c & 0xff) << 16) | (c & 0xff00) | ((c >> 16) & 0xff);
        let font = |size: i32, weight: i32, italic: bool, face: &'static str| { let face = if face == "Segoe UI" { crate::lang::font(face) } else { face }; CreateFontW(-s(size), 0, 0, 0, weight, italic as u32, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide(face).as_ptr()) };
        let f_title = font(46, 900, true, "Segoe UI Black");
        let f_bar = font(15, 700, false, "Segoe UI");
        let f_row = font(19, 600, false, "Segoe UI");
        let f_small = font(13, 700, false, "Segoe UI");
        let f_foot = font(14, 500, false, "Segoe UI");
        let f_arrow = font(28, 600, false, "Segoe UI");
        let f_credit = font(15, 700, false, "Segoe UI");
        SetBkMode(dc, TRANSPARENT as i32);
        let text = |s_: &str, mut r: RECT, col: u32, f: HFONT, fmt: u32| {
            let t = wide(s_);
            SelectObject(dc, f);
            SetTextColor(dc, bgr(col));
            DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, fmt | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        };
        let wrap_text = |s_: &str, mut r: RECT, col: u32, f: HFONT| {
            let t = wide(s_);
            SelectObject(dc, f);
            SetTextColor(dc, bgr(col));
            DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
        };
        let pad = s(20);
        if !banner {
            text("WORLDSMITH", rect(s(2), s(3), w + s(2), head + s(3)), 0x6a1040, f_title, DT_CENTER);
            text("WORLDSMITH", rect(0, 0, w, head), 0xffffff, f_title, DT_CENTER);
        } else {
            text("art by Cavs", rect(0, head - s(19), w - s(5), head), 0x3a0a2a, f_credit, DT_RIGHT);
            text("art by Cavs", rect(0, head - s(20), w - s(6), head - s(1)), 0xffffff, f_credit, DT_RIGHT);
        }
        text(&title.to_uppercase(), rect(pad, head, w - pad - s(70), head + bar), CYAN, f_bar, DT_LEFT);
        text(&format!("{} / {}", (sel + 1).min(total), total), rect(pad, head, w - pad, head + bar), DIM, f_bar, DT_RIGHT);
        for (i, (is_sel, l, tail, glow)) in lines.iter().enumerate() {
            let y = head + bar + rh * i as i32;
            let (fg, dim) = if *is_sel { (0xffffff, 0xffe6f4) } else if *glow { (0xffffff, 0xffc0d8) } else { (0xf0eaf4, DIM) };
            let right = w - pad - if total > win { s(4) } else { 0 };
            let mut label_end = right;
            match tail {
                Tail::Toggle(on) => {
                    let (pw_, ph) = (s(50), s(22));
                    let (l, t) = (right - pw_, y + (rh - ph) / 2);
                    let (c, tc) = if *on { (CYAN, 0x08202a) } else if *is_sel { (0xf6e6f2, 0x6a1a4a) } else { (0x30223e, DIM) };
                    let br = CreateSolidBrush(bgr(c));
                    let pen = CreatePen(PS_NULL, 0, 0);
                    let (ob, op) = (SelectObject(dc, br), SelectObject(dc, pen));
                    RoundRect(dc, l, t, l + pw_, t + ph, ph, ph);
                    SelectObject(dc, ob);
                    SelectObject(dc, op);
                    DeleteObject(br);
                    DeleteObject(pen);
                    text(if *on { tr("ON") } else { tr("OFF") }, rect(l, t, l + pw_, t + ph), tc, f_small, DT_CENTER);
                    label_end = l - s(10);
                }
                Tail::More(n) => {
                    text("\u{203a}", rect(right - s(16), y - s(2), right, y + rh - s(2)), fg, f_arrow, DT_RIGHT);
                    if let Some(n) = n {
                        text(&n.to_string(), rect(right - s(90), y, right - s(22), y + rh), dim, f_small, DT_RIGHT);
                    }
                    label_end = right - s(96);
                }
                Tail::Field(typing) => {
                    let active = *typing || *is_sel;
                    let (bl, bt, br_, bb) = (s(10), y + s(4), w - s(10) - if total > win { s(4) } else { 0 }, y + rh - s(4));
                    let brush = CreateSolidBrush(bgr(if active { 0x261836 } else { PANEL }));
                    let pen = CreatePen(PS_SOLID, if active { s(2) } else { 1 }, bgr(if active { MAGENTA } else { 0x5a4670 }));
                    let (ob, op) = (SelectObject(dc, brush), SelectObject(dc, pen));
                    RoundRect(dc, bl, bt, br_, bb, bb - bt, bb - bt);
                    let (cx, cy, rr) = (bl + s(20), y + rh / 2 - s(2), s(6));
                    let ring = CreatePen(PS_SOLID, s(2), bgr(if active { 0xffffff } else { DIM }));
                    SelectObject(dc, ring);
                    SelectObject(dc, GetStockObject(NULL_BRUSH));
                    Ellipse(dc, cx - rr, cy - rr, cx + rr, cy + rr);
                    MoveToEx(dc, cx + rr * 7 / 10, cy + rr * 7 / 10, std::ptr::null_mut());
                    LineTo(dc, cx + rr * 7 / 10 + s(5), cy + rr * 7 / 10 + s(5));
                    SelectObject(dc, ob);
                    SelectObject(dc, op);
                    DeleteObject(brush);
                    DeleteObject(pen);
                    DeleteObject(ring);
                    let tx = bl + s(38);
                    if *typing {
                        text(&format!("{l}|"), rect(tx, y, br_ - s(12), y + rh), 0xffffff, f_row, DT_LEFT);
                    } else {
                        text(tr("type to find anything, e.g. wanted"), rect(tx, y, br_ - s(56), y + rh), DIM, f_foot, DT_LEFT);
                        text("Tab", rect(br_ - s(52), y, br_ - s(14), y + rh), if active { CYAN } else { DIM }, f_small, DT_RIGHT);
                    }
                    continue;
                }
                Tail::Detail(v) => {
                    text(v, rect(right - s(VALUE_W), y, right, y + rh), DIM, f_small, DT_RIGHT);
                    label_end = right - s(VALUE_W) - s(10);
                }
                Tail::Value(v) => {
                    let vr = rect(right - s(VALUE_W), y, right, y + rh);
                    if *is_sel {
                        text(&format!("\u{2039} {v} \u{203a}"), vr, 0xffffff, f_small, DT_RIGHT);
                    } else {
                        text(v, vr, CYAN, f_small, DT_RIGHT);
                    }
                    label_end = right - s(VALUE_W) - s(10);
                }
                Tail::Slider(v, ..) => {
                    let vr = rect(right - s(SLIDER_VALUE), y, right, y + rh);
                    if *is_sel {
                        text(&format!("\u{2039} {v} \u{203a}"), vr, 0xffffff, f_small, DT_RIGHT);
                    } else {
                        text(v, vr, CYAN, f_small, DT_RIGHT);
                    }
                    label_end = right - s(SLIDER_VALUE) - s(16) - s(SLIDER_BAR);
                }
                Tail::None => {}
            }
            text(l, rect(pad, y, label_end, y + rh), fg, f_row, DT_LEFT);
        }
        if hint_h > 0 {
            wrap_text(&hint, rect(pad, head + bar + list_h + s(6), w - pad, head + bar + rows_h), 0xc4b8d4, f_foot);
        }
        let close = key_name(KEY_OPEN.load(Ordering::Relaxed));
        let keys = match foot_keys {
            1 | 2 if crate::padmenu::active() => format!("\u{2191}\u{2193} {}   \u{2190}\u{2192} {}   A {}   B {}   Y {}   RB + \u{2190} {}", tr("Move"), tr("Change"), tr("Select"), tr("Back"), tr("Search"), tr("Close")),
            2 => format!("\u{2191}\u{2193} {}   \u{2190}\u{2192} {}   Bksp {}   Tab {}   {close} {}", tr("Move"), tr("Change"), tr("Back"), tr("Search"), tr("Close")),
            3 if crate::padmenu::active() => format!("A {}   B {}", tr("OK"), tr("Cancel")),
            3 => format!("{}   Enter {}   Esc {}", tr("Type"), tr("OK"), tr("Cancel")),
            1 => format!("\u{2191}\u{2193} {}   \u{2192} {}   \u{2190} {}   Tab {}   {close} {}", tr("Move"), tr("Select"), tr("Back"), tr("Search"), tr("Close")),
            _ => format!("{}   \u{2191}\u{2193} {}   Enter {}   Esc {}", tr("Type to search"), tr("Move"), tr("Run"), tr("Cancel")),
        };
        text(&keys, rect(0, head + bar + rows_h + s(2), w, panel_h), DIM, f_foot, DT_CENTER);
        if let Some(t) = &toast {
            wrap_text(t, rect(pad, panel_h + gap + s(9), w - pad, hh), 0xf0f0f4, f_row);
        }
        GdiFlush();
        // the last font drawn is still selected: swap in the stock font first, or DeleteObject fails
        // on it and one font leaks per menu frame
        SelectObject(dc, GetStockObject(SYSTEM_FONT));
        for f in [f_title, f_bar, f_row, f_small, f_foot, f_arrow, f_credit] {
            DeleteObject(f);
        }

        let mut a_map = vec![0u8; (w * hh) as usize];
        for (r, a) in &alpha {
            for y in r.top.max(0)..r.bottom.min(hh) {
                for x in r.left.max(0)..r.right.min(w) {
                    a_map[(y * w + x) as usize] = *a;
                }
            }
        }
        for (p, &a) in px.iter_mut().zip(&a_map) {
            let m = |sh: u32| (((*p >> sh) & 0xff) * a as u32 / 255) << sh;
            *p = ((a as u32) << 24) | m(16) | m(8) | m(0);
        }

        let out = px.to_vec();
        SelectObject(dc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        Some((w, hh, out))
    }
}

const VALUE_W: i32 = 170;
const VALUE_ROOM: usize = 38;
const HINT_LINE: i32 = 58;

const SLIDER_VALUE: i32 = 118;
const SLIDER_BAR: i32 = 64;

/// The banner is one picture for as long as it is up (six seconds for a prompt, three for a toast),
/// but the overlay window ticks every 50 ms: rendering it anew each tick was a device context, three
/// fonts, two bitmaps and an UpdateLayeredWindow twenty times a second, which the game feels as a
/// hitch the moment a prompt appears. Painted once per text, key set and height instead, and `draw`
/// uploads it again only when the picture or its place on screen changed.
fn render_prompt(client_h: i32, text: &str, keys: bool) -> Option<(i32, i32, Arc<Vec<u32>>)> {
    static FRAME: Mutex<Option<(String, bool, i32, Option<(i32, i32, Arc<Vec<u32>>)>)>> = Mutex::new(None);
    let id = format!("{text}\u{1}{}\u{1}{}\u{1}{}", KEY_ACT.load(Ordering::Relaxed), KEY_OPEN.load(Ordering::Relaxed), crate::lang::code());
    let mut frame = FRAME.lock().unwrap();
    if let Some((t, k, h, f)) = frame.as_ref() && *t == id && *k == keys && *h == client_h && f.is_some() {
        return f.clone();
    }
    let f = paint_prompt(client_h, text, keys).map(|(w, h, px)| (w, h, Arc::new(px)));
    *frame = Some((id, keys, client_h, f.clone()));
    f
}

fn paint_prompt(client_h: i32, text: &str, keys: bool) -> Option<(i32, i32, Vec<u32>)> {
    unsafe {
        let k = (client_h as f32 / 1080.0).clamp(0.7, 2.5);
        let s = |v: i32| (v as f32 * k).round() as i32;
        let (w, h) = (s(if keys { 470 } else { (36 + text.chars().count() as i32 * 10).max(380) }), s(52));
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            return None;
        }
        let old = SelectObject(dc, bmp);
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                px[(y * w + x) as usize] = if x < s(5) {
                    let f = y as f32 / h as f32;
                    let mix = |a: u32, b: u32| (a as f32 + (b as f32 - a as f32) * f) as u32;
                    let ch = |sh: u32| mix((MAGENTA >> sh) & 0xff, (ORANGE >> sh) & 0xff) << sh;
                    ch(16) | ch(8) | ch(0)
                } else {
                    PANEL
                };
            }
        }
        let badges = [(RECT { left: w - s(206), top: s(14), right: w - s(170), bottom: h - s(14) }, key_name(KEY_ACT.load(Ordering::Relaxed)), tr("do it")), (RECT { left: w - s(104), top: s(14), right: w - s(68), bottom: h - s(14) }, key_name(KEY_OPEN.load(Ordering::Relaxed)), tr("menu"))];
        if keys {
            let br = CreateSolidBrush(0x00f4_f4f4);
            let pen = CreatePen(PS_NULL, 0, 0);
            let (ob, op) = (SelectObject(dc, br), SelectObject(dc, pen));
            for (b, ..) in &badges {
                RoundRect(dc, b.left, b.top, b.right, b.bottom, s(8), s(8));
            }
            SelectObject(dc, ob);
            SelectObject(dc, op);
            DeleteObject(br);
            DeleteObject(pen);
        }
        SetBkMode(dc, TRANSPARENT as i32);
        let font = |size: i32, weight: i32| CreateFontW(-s(size), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide(crate::lang::font("Segoe UI")).as_ptr());
        let (fk, ft) = (font(16, 800), font(18, 600));
        let draw_text = |t: &str, mut r: RECT, col: u32, f: HFONT, fmt: u32| {
            let t = wide(t);
            SelectObject(dc, f);
            SetTextColor(dc, col);
            DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, fmt | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        };
        let fs = font(14, 600);
        if keys {
            for (b, key, what) in &badges {
                draw_text(key, *b, 0x0014_1010, fk, DT_CENTER);
                draw_text(what, RECT { left: b.right + s(6), top: 0, right: b.right + s(64), bottom: h }, 0x00b0_aaaa, fs, DT_LEFT);
            }
        }
        draw_text(text, RECT { left: s(22), top: 0, right: if keys { w - s(214) } else { w - s(14) }, bottom: h }, 0x00f4_f0f0, ft, DT_LEFT);
        GdiFlush();
        // the last font drawn is still selected: swap in the stock font first, or DeleteObject fails
        // and one HFONT leaks per prompt render
        SelectObject(dc, GetStockObject(SYSTEM_FONT));
        DeleteObject(fk);
        DeleteObject(ft);
        DeleteObject(fs);
        for y in 0..h {
            for x in 0..w {
                let p = &mut px[(y * w + x) as usize];
                let a: u32 = if x < s(5) { 255 } else { 232 };
                let m = |sh: u32| (((*p >> sh) & 0xff) * a / 255) << sh;
                *p = (a << 24) | m(16) | m(8) | m(0);
            }
        }
        let out = px.to_vec();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        Some((w, h, out))
    }
}

fn dial_colour(f: f32) -> u32 {
    let stops = [(0.0, CYAN), (0.4, MAGENTA), (0.7, HOT_PINK), (1.0, ORANGE)];
    let k = stops.windows(2).position(|w| f <= w[1].0).unwrap_or(2);
    let ((f0, a), (f1, b)) = (stops[k], stops[k + 1]);
    let t = ((f - f0) / (f1 - f0)).clamp(0.0, 1.0);
    let ch = |sh: u32| (((a >> sh) & 0xff) as f32 + (((b >> sh) & 0xff) as f32 - ((a >> sh) & 0xff) as f32) * t) as u32 & 0xff;
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// What is the same on every tick at one size: the distance of every pixel from the centre, its
/// angle as a fraction of the dial and the dial colour there. A hypot, an atan2 and two colour
/// mixes per pixel were most of the gauge's cost per tick; they are worked out once per size and kept.
struct Dial {
    w: i32,
    r0: f32,
    r: Vec<f32>,
    f: Vec<f32>,
    col: Vec<u32>,
}

fn dial(w: i32) -> std::sync::Arc<Dial> {
    static KEPT: Mutex<Option<std::sync::Arc<Dial>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    if let Some(d) = kept.as_ref().filter(|d| d.w == w) {
        return d.clone();
    }
    let (cx, cy, r0) = (w as f32 / 2.0, w as f32 / 2.0, w as f32 / 2.0 - 1.0);
    let mut d = Dial { w, r0, r: vec![0.0; (w * w) as usize], f: vec![0.0; (w * w) as usize], col: vec![0; (w * w) as usize] };
    for y in 0..w {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - cx, cy - (y as f32 + 0.5));
            let i = (y * w + x) as usize;
            let r = dx.hypot(dy);
            d.r[i] = r;
            if r > r0 + 1.0 {
                continue;
            }
            let mut u = 225.0 - dy.atan2(dx).to_degrees();
            if u < 0.0 {
                u += 360.0;
            }
            let f = u / 270.0;
            d.f[i] = f;
            d.col[i] = if f <= 1.0 { dial_colour(f) } else { MAGENTA };
        }
    }
    let d = std::sync::Arc::new(d);
    *kept = Some(d.clone());
    d
}

fn render_gauge(client_h: i32, kmh: f32, top_kmh: f32) -> Option<(i32, i32, Vec<u32>)> {
    // Controls > Speedometer units (trainerz.rs): the number and dial in km/h or mph
    let (speed, top, unit, second) = crate::trainerz::dial(kmh, top_kmh);
    static NEEDLE: Mutex<f32> = Mutex::new(0.0);
    let shown = {
        let mut n = NEEDLE.lock().unwrap();
        *n += (speed.clamp(0.0, top) - *n) * 0.3;
        *n
    };
    let k = (client_h as f32 / 1080.0).clamp(0.7, 2.5);
    let s = |v: f32| v * k;
    let w = s(230.0).round() as i32;
    let d = dial(w);
    let (cx, cy, r0) = (w as f32 / 2.0, w as f32 / 2.0, d.r0);
    let step = if top <= 260.0 { 20.0 } else { 40.0 };
    let ang = |f: f32| (225.0 - 270.0 * f).to_radians();
    let at = |f: f32, r: f32| (cx + r * ang(f).cos(), cy - r * ang(f).sin());
    let mut cover = vec![0u32; (w * w) as usize];
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -w;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            return None;
        }
        let old = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ff_ffff);
        let font = |size: f32, weight: i32| CreateFontW(-(s(size).round() as i32), 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
        let (big, small) = (font(46.0, 800), font(13.0, 600));
        let put = |t: &str, x: f32, y: f32, f: HFONT| {
            let t = wide(t);
            SelectObject(dc, f);
            let mut r = RECT { left: (x - s(60.0)) as i32, top: (y - s(30.0)) as i32, right: (x + s(60.0)) as i32, bottom: (y + s(30.0)) as i32 };
            DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        };
        let mut v = 0.0;
        while v <= top + 0.1 {
            let (x, y) = at(v / top, r0 * 0.62);
            put(&format!("{v:.0}"), x, y, small);
            v += step * if top >= 320.0 { 2.0 } else { 1.0 };
        }
        put(&format!("{speed:.0}"), cx, cy + r0 * 0.30, big);
        put(unit, cx, cy + r0 * 0.56, small);
        if let Some(t) = &second {
            put(t, cx, cy + r0 * 0.74, small);
        }
        GdiFlush();
        let n = cover.len();
        cover.copy_from_slice(std::slice::from_raw_parts(bits as *const u32, n));
        SelectObject(dc, old);
        // `small` is still selected: deselect it, or DeleteObject fails and the speedometer leaks
        // one HFONT per frame until the GDI handle limit
        SelectObject(dc, GetStockObject(SYSTEM_FONT));
        DeleteObject(big);
        DeleteObject(small);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    let needle = shown / top;
    let (nx, ny) = at(needle, r0 * 0.80);
    let (vx, vy) = (nx - cx, -(ny - cy));
    let len2 = vx * vx + vy * vy;
    let half = s(2.2) + 0.5;
    // The needle runs from a little behind the centre to its tip. A pixel outside the box around
    // those two points, widened by half the needle's width, is further than that from all of it.
    let (sx, sy) = ((cx - vx * 0.12).min(nx) - half, (cy + vy * 0.12).min(ny) - half);
    let (ex, ey) = ((cx - vx * 0.12).max(nx) + half, (cy + vy * 0.12).max(ny) + half);
    let (x0, x1) = ((sx.floor() as i32 - 1).max(0), (ex.ceil() as i32 + 1).min(w - 1));
    let (y0, y1) = ((sy.floor() as i32 - 1).max(0), (ey.ceil() as i32 + 1).min(w - 1));
    let mut px = vec![0u32; (w * w) as usize];
    for y in 0..w {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let r = d.r[i];
            if r > r0 + 1.0 {
                continue;
            }
            let (dx, dy) = (x as f32 + 0.5 - cx, cy - (y as f32 + 0.5));
            let f = d.f[i];
            let on_dial = f <= 1.0;
            let edge = (r0 - r + 0.5).clamp(0.0, 1.0);
            let (mut c, mut a) = (BAR, 0.82 * edge);
            let mut over = |col: u32, cov: f32| {
                if cov > 0.0 {
                    let mix = |sh: u32| ((((c >> sh) & 0xff) as f32 * (1.0 - cov) + ((col >> sh) & 0xff) as f32 * cov) as u32) << sh;
                    c = mix(16) | mix(8) | mix(0);
                    a = a + (1.0 - a) * cov;
                }
            };
            let band = |lo: f32, hi: f32| ((r - lo + 0.5).min(hi - r + 0.5)).clamp(0.0, 1.0);
            over(d.col[i], band(r0 - s(4.0), r0 - s(1.5)) * edge);
            if on_dial {
                over(if f <= needle { d.col[i] } else { 0x3a2a4a }, band(r0 * 0.83, r0 * 0.88));
                let along = |stp: f32| {
                    let t = f * top / stp;
                    (t - t.round()).abs() * stp / top * 270f32.to_radians() * r
                };
                let tick = |stp: f32, inner: f32, half: f32| (half + 0.5 - along(stp)).clamp(0.0, 1.0) * band(r0 * inner, r0 * 0.88);
                over(0xf4f0f0, tick(step, 0.74, s(1.4)));
                over(DIM, tick(step / 2.0, 0.79, s(0.8)));
            }
            let tc = (cover[i] >> 8 & 0xff) as f32 / 255.0;
            over(if dx.abs() < r0 * 0.38 && dy < -r0 * 0.05 { 0xffffff } else { DIM }, tc);
            if (x0..=x1).contains(&x) && (y0..=y1).contains(&y) {
                let t = ((dx * vx + dy * vy) / len2).clamp(-0.12, 1.0);
                let d = (dx - vx * t).hypot(dy - vy * t);
                over(HOT_PINK, (half - d).clamp(0.0, 1.0));
            }
            over(ORANGE, (s(7.0) + 0.5 - r).clamp(0.0, 1.0));
            let a8 = (a.clamp(0.0, 1.0) * 255.0) as u32;
            let pm = |sh: u32| (((c >> sh) & 0xff) * a8 / 255) << sh;
            px[(y * w + x) as usize] = a8 << 24 | pm(16) | pm(8) | pm(0);
        }
    }
    Some((w, w, px))
}

unsafe fn draw(h: HWND, origin: POINT, client_w: i32, client_h: i32) {
    let t0 = std::time::Instant::now();
    unsafe { draw_inner(h, origin, client_w, client_h) };
    crate::perf::OVERLAY.add(t0.elapsed().as_nanos() as u64);
}

unsafe fn draw_inner(h: HWND, origin: POINT, client_w: i32, client_h: i32) {
    unsafe {
        let open = MENU.lock().unwrap().open;
        if !open && let Some((w, hh, pixels)) = crate::plugin::render(client_w, client_h) {
            return upload(h, origin, w, hh, pixels);
        }
        let banner = if open { None } else { closed_banner() };
        let gauge = (!open && banner.is_none()).then(crate::toggles::gauge).flatten();
        let chat = !open && crate::chat::visible();
        let line = (!open && !chat && banner.is_none()).then(crate::toggles::info_line).flatten();
        let hud_only = !open && banner.is_none() && gauge.is_none() && line.is_none();
        let frame = if open {
            render(client_h).map(|(w, hh, px)| (w, hh, Arc::new(px)))
        } else if chat {
            crate::chat::render(client_h).map(|(w, hh, px)| (w, hh, Arc::new(px)))
        } else if let Some((t, keys)) = banner {
            render_prompt(client_h, &t, keys)
        } else {
            let dial = gauge.and_then(|(v, top)| render_gauge(client_h, v, top)).map(|(w, hh, px)| (w, hh, Arc::new(px)));
            let line = line.as_ref().and_then(|t| render_prompt(client_h, t, false));
            match (dial, line) {
                (Some(d), Some(l)) => Some(stack(&d, &l)),
                (d, l) => d.or(l),
            }
            .or_else(|| crate::hud::render(client_h).map(|(w, hh, px)| (w, hh, Arc::new(px))))
        };
        // plugin HUD layers (not over the open menu): one full-client picture with ours inside
        let huds = if open { Vec::new() } else { crate::plugin::render_huds(client_w, client_h) };
        let Some((w, hh, pixels)) = frame else {
            if !huds.is_empty() {
                upload(h, origin, client_w, client_h, Arc::new(crate::plugin::compose(client_w, client_h, None, &huds)));
            } else if crate::plugin::overlay_visible() {
                // a HUD layer with nothing to show: clear what it showed before
                upload(h, origin, 1, 1, Arc::new(vec![0]));
            }
            return;
        };
        let m = (client_h as f32 / 1080.0 * 48.0) as i32;
        let c = CORNER.load(Ordering::Relaxed) % 4;
        let c = if chat { 2 } else if gauge.is_some() || line.is_some() { 3 } else if hud_only { 0 } else { c };
        let dst = POINT { x: if c & 1 == 1 { origin.x + client_w - w - m } else { origin.x + m }, y: if c & 2 == 2 { origin.y + client_h - hh - m } else { origin.y + m } };
        if !huds.is_empty() {
            let base = (dst.x - origin.x, dst.y - origin.y, w, hh, &pixels[..]);
            return upload(h, origin, client_w, client_h, Arc::new(crate::plugin::compose(client_w, client_h, Some(base), &huds)));
        }
        upload(h, dst, w, hh, pixels);
    }
}

/// Gives the layered window a new picture or place (nothing when both are what it has).
unsafe fn upload(h: HWND, dst: POINT, w: i32, hh: i32, pixels: Arc<Vec<u32>>) {
    unsafe {
        let size = SIZE { cx: w, cy: hh };
        // A layered window keeps the picture it was given: upload a new one or a new place only.
        let mut uploaded = UPLOADED.lock().unwrap();
        // same place and the same picture (the same Arc, or a fresh render with equal pixels: the
        // chat box, HUD and menu re-render each tick; comparing is far cheaper than the upload)
        if let Some((p, at, sz)) = uploaded.as_mut()
            && (at.x, at.y, sz.cx, sz.cy) == (dst.x, dst.y, size.cx, size.cy)
            && (Arc::ptr_eq(p, &pixels) || **p == *pixels)
        {
            *p = pixels;
            return;
        }
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -hh;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
            let old = SelectObject(dc, bmp);
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(h, screen, &dst, &size, dc, &src, 0, &blend, ULW_ALPHA);
            *uploaded = Some((pixels.clone(), dst, size));
            SelectObject(dc, old);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}

fn stack(top: &(i32, i32, Arc<Vec<u32>>), low: &(i32, i32, Arc<Vec<u32>>)) -> (i32, i32, Arc<Vec<u32>>) {
    let (w, h) = (top.0.max(low.0), top.1 + low.1);
    let mut px = vec![0u32; (w * h) as usize];
    for (y0, (pw, ph, p)) in [(0, top), (top.1, low)] {
        for y in 0..*ph {
            let at = ((y0 + y) * w + w - pw) as usize;
            px[at..at + *pw as usize].copy_from_slice(&p[(y * pw) as usize..((y + 1) * pw) as usize]);
        }
    }
    (w, h, Arc::new(px))
}

pub fn snapshot(name: &str, client_h: i32) -> String {
    let Some((w, h, px)) = render(client_h) else { return "render failed".into() };
    let mut rgb = Vec::with_capacity(px.len() * 3);
    for p in px {
        let a = p >> 24;
        let c = |sh: u32| (((p >> sh) & 0xff) + 0x50 * (255 - a) / 255) as u8;
        rgb.extend([c(16), c(8), c(0)]);
    }
    let Some(out) = crate::log::beside(&format!("{name}.png")) else { return "no log folder".into() };
    crate::shot::save(&out, w as usize, h as usize, &rgb);
    out.display().to_string()
}

pub fn search_remote(text: &str) -> String {
    let mut m = MENU.lock().unwrap();
    if m.index.is_empty() {
        rebuild(&mut m);
    }
    if m.sel.is_empty() {
        m.sel = vec![0];
    }
    if m.open {
        start_search(&mut m);
    }
    set_search(&mut m, text.to_string());
    let s = m.search.as_ref().unwrap();
    let out: Vec<String> = s
        .hits
        .iter()
        .enumerate()
        .filter_map(|(i, &h)| m.index.get(h).map(|f| format!("{}{}  \u{00b7} {}", if i == s.sel { "> " } else { "" }, row_label(&m, &f.row), section_name(f.section))))
        .collect();
    if !m.open {
        m.search = None;
    }
    if out.is_empty() { tr("Nothing matches. Try wanted, car, teleport").into() } else { out.join(" | ") }
}

/// What devcmd takes (also `/help menu`).
pub(crate) const DEV_USAGE: &str = "menu up|down|left|right|select|back|open|close|rows | menu goto <section> [row | #id]";

/// devcmd `menu <key>`: up | down | left | right | select | back | open | close | rows, any key
/// `remote` takes, or `menu goto <section> [row]` (case-insensitive English labels, or `#<id>`
/// for a row by its number). Lets testers drive HUD, FOV, Cheats and handling Extras rows by script.
pub fn devcmd(g: &Game, w: &[&str]) -> String {
    match w {
        ["goto", rest @ ..] if !rest.is_empty() => goto(g, rest),
        ["select"] => remote("run"),
        [k] => remote(k),
        _ => format!("usage: {DEV_USAGE}"),
    }
}

/// Lower case, single spaces: how `menu goto` compares names (a devcmd line arrives as words).
fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// `menu goto` words: the section they start with and the row words left over. Section names
/// have up to five words ("Vehicle tuning", "Money & Jason & Lucia"): the longest run of leading
/// words that is a section's whole name wins, then the longest that starts one, then the longest
/// that is part of one. (Taking only the first word sent `menu goto vehicle tuning flip` to
/// Vehicles and looked for a row "tuning flip" there.)
fn goto_target(words: &[&str]) -> Option<(usize, String)> {
    let names: Vec<String> = SECTIONS.iter().map(|x| plain(x.0)).collect();
    let tiers: [&dyn Fn(&str, &str) -> bool; 3] = [&|n, q| n == q, &|n, q| n.starts_with(q), &|n, q| n.contains(q)];
    for hit in tiers {
        for n in (1..=words.len()).rev() {
            let q = plain(&words[..n].join(" "));
            if let Some(k) = names.iter().position(|name| hit(name, &q)) {
                return Some((k, words[n..].join(" ")));
            }
        }
    }
    None
}

/// The row a typed name names exactly, among English labels: the whole label, then the label
/// without its value ("Time scale: game" is "time scale", a section row is its name without the
/// arrow).
fn pick_exact(labels: &[String], query: &str) -> Option<usize> {
    let q = plain(query);
    let full: Vec<String> = labels.iter().map(|l| plain(l)).collect();
    let bare: Vec<String> = labels.iter().map(|l| plain(&row_view(l.clone()).0)).collect();
    let name: Vec<&str> = bare.iter().map(|l| l.split(':').next().unwrap_or(l).trim()).collect();
    full.iter().position(|l| *l == q).or_else(|| bare.iter().position(|l| *l == q)).or_else(|| name.iter().position(|l| *l == q))
}

/// The first label that starts with the typed words, else the first that contains them.
fn pick_loose(labels: &[String], query: &str) -> Option<usize> {
    let q = plain(query);
    let full: Vec<String> = labels.iter().map(|l| plain(l)).collect();
    full.iter().position(|l| l.starts_with(&q)).or_else(|| full.iter().position(|l| l.contains(&q)))
}

fn pick_row(labels: &[String], query: &str) -> Option<usize> {
    pick_exact(labels, query).or_else(|| pick_loose(labels, query))
}

/// Why a section's row is not shown right now (`applies`).
fn why_hidden(i: usize) -> &'static str {
    match i {
        32 => "no advanced tracker in this car",
        30 => "needs a damaged car you are in or beside",
        36 => "needs a car on its side or roof",
        37 | 38 | 39 | 40 | 12 | 14..=19 | 33 | 121 => "needs a car you are in or beside",
        67..=70 | 72 => "get in a vehicle first",
        23 => "you are not wanted",
        29 => "you are not hurt",
        53 => "no mission route",
        74 => "no waypoint on the map",
        78 => "you are not playing as someone else",
        90 => "your clothes are on",
        48 => "you have no bodyguards",
        t if (crate::weaponmods::SLOT0..crate::weaponmods::END).contains(&t) => "the weapon in your hand has no such attachment",
        t if (crate::plugin::BASE..crate::plugin::END).contains(&t) => "no plugin row there",
        t if (crate::trainerq::BASE..crate::trainerq::END).contains(&t) => "nothing saved there",
        t if (crate::trainerp::BASE..crate::trainerp::END).contains(&t) => "nothing saved there",
        _ => "not shown here",
    }
}

fn goto(g: &Game, words: &[&str]) -> String {
    let Some((k, row)) = goto_target(words) else { return format!("no section {}", words.join(" ")) };
    // which rows a section shows follows where you are (in a car, wanted, hurt); the menu looks
    // once a second while open and every 2 s while shut, so a `goto` right after getting into a
    // car missed that car's rows: look now
    if let Some(h) = sense(g) {
        *HERE.lock().unwrap() = h;
    }
    if !is_open() {
        remote("open");
    }
    let mut m = MENU.lock().unwrap();
    goto_in(&mut m, k, &row)
}

/// Opens section `k` in the menu and selects the row `row` names (empty: the first row).
fn goto_in(m: &mut Menu, k: usize, row: &str) -> String {
    end_search(m);
    go_to(m, parent(k), Row::Section(k));
    m.section = Some(k);
    rebuild(m);
    m.sel.push(0);
    let english = |m: &Menu, r: &Row| crate::lang::english(|| row_label(m, r));
    if !row.trim().is_empty() {
        let all = SECTIONS[k].2;
        let shown: Vec<String> = m.rows.iter().map(|r| english(m, r)).collect();
        let every: Vec<String> = all.iter().map(|&i| english(m, &item_row(i))).collect();
        let by_id = row.trim().strip_prefix('#').and_then(|n| n.parse::<usize>().ok());
        // a row named exactly wins over one that only contains the words, also when it is hidden
        // right now ("heal" is Heal, hidden at full health, not "Fast health regen")
        let (at, hidden) = match by_id {
            Some(id) => (m.rows.iter().position(|r| row_id(r) == id), all.iter().position(|&i| i == id)),
            None => match (pick_exact(&shown, row), pick_exact(&every, row)) {
                (Some(i), _) => (Some(i), None),
                (None, Some(n)) => (None, Some(n)),
                (None, None) => (pick_loose(&shown, row), pick_loose(&every, row)),
            },
        };
        match (at, hidden) {
            (Some(i), _) => *m.sel.last_mut().unwrap() = i,
            (None, Some(n)) => return format!("{}: row {} is hidden right now ({})", SECTIONS[k].0, row_view(every[n].clone()).0, why_hidden(all[n])),
            (None, None) => return format!("{}: no row {row}", SECTIONS[k].0),
        }
    }
    let sel = *m.sel.last().unwrap();
    format!("{} > {}", SECTIONS[k].0, m.rows.get(sel).map_or(String::new(), |r| row_label(m, r)))
}

/// A row's number as SECTIONS lists it (a section row is SUB + its section).
fn row_id(r: &Row) -> usize {
    match r {
        Row::Section(k) => SUB + k,
        Row::Num(i) => NUMBER + i,
        r => row_key(r),
    }
}

pub fn remote(what: &str) -> String {
    let key = match what {
        "open" | "close" => {
            let mut m = MENU.lock().unwrap();
            m.open = what == "open";
            OPEN.store(m.open, Ordering::Relaxed);
            end_search(&mut m);
            if m.open && m.cats[0].is_empty() {
                load_all(&mut m);
            }
            if m.rows.is_empty() {
                m.sel = vec![0];
                rebuild(&mut m);
            }
            return what.into();
        }
        "prompt" => {
            *PROMPT.lock().unwrap() = Some((tr("Car on its side"), Some(15), 36, std::time::Instant::now()));
            return "prompt shown".into();
        }
        "rows" => {
            let m = MENU.lock().unwrap();
            let sel = *m.sel.last().unwrap_or(&0);
            return m.rows.iter().enumerate().map(|(i, r)| format!("{}{}", if i == sel { "> " } else { "" }, row_label(&m, r))).collect::<Vec<_>>().join(" | ");
        }
        "up" => Key::Move(1),
        "down" => Key::Move(2),
        "back" => Key::Move(6),
        "left" => Key::Move(3),
        "right" => Key::Move(4),
        "enter" => Key::Move(4),
        "run" => Key::Move(5),
        "tab" => Key::Tab,
        "esc" => Key::Esc,
        "bksp" => Key::Bksp,
        "pgup" => Key::Jump(-10),
        "pgdn" => Key::Jump(10),
        "home" => Key::Jump(i32::MIN),
        "end" => Key::Jump(i32::MAX),
        "rename" => Key::Rename,
        t if t.starts_with("type:") => {
            KEYS.lock().unwrap().extend(t[5..].chars().map(|c| if c == '\u{8}' { Key::Bksp } else { Key::Char(c) }));
            return what.into();
        }
        _ => return "menu open|close|up|down|left|right|back|enter|run|tab|esc|bksp|pgup|pgdn|home|end|rows|search <text>|shot [name] [height]".into(),
    };
    KEYS.lock().unwrap().push_back(key);
    what.into()
}

/// How often the overlay window looks at the game while it has something to show, and how often
/// while it has not: in between those slower ticks the game thread wakes it (see `wake`).
const TICK: u32 = 50;
const IDLE_TICK: u32 = 100;
/// The message `wake` posts to the overlay window.
const WM_WAKE: u32 = WM_APP + 1;
/// Whether the overlay window is on [`TICK`]; it drops to [`IDLE_TICK`] on the first tick with nothing to show.
static FAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the overlay window has anything to show: the menu, a prompt or the speedometer.
fn showing(open: bool) -> bool {
    open || crate::plugin::overlay_visible() || crate::chat::visible() || closed_banner().is_some() || crate::toggles::gauge().is_some() || crate::hud::on() || crate::toggles::info_line().is_some()
}

/// Wakes the overlay window the moment there is something to show: at [`IDLE_TICK`] it would
/// notice an opened menu or a new prompt up to that late, which is too slow for a key press.
/// Posted once per stretch of having something to show, not on every tick.
pub(crate) fn poke() {
    wake(false);
}

fn wake(open: bool) {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !showing(open) {
        ASKED.store(false, Ordering::Relaxed);
    } else if !ASKED.swap(true, Ordering::Relaxed) {
        let h = HWND_.load(Ordering::Relaxed);
        if h != 0 {
            unsafe { PostMessageW(h as HWND, WM_WAKE, 0, 0) };
        }
    }
}
unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::guard("menu window", || unsafe { wndproc_inner(h, msg, wp, lp) })
}

unsafe fn wndproc_inner(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER | WM_WAKE => {
                let open = showing(MENU.lock().unwrap().open) && crate::game_focused();
                if open && let Some(gw) = crate::shot::game_window() {
                    if !FAST.swap(true, Ordering::Relaxed) {
                        SetTimer(h, 1, TICK, None);
                    }
                    let mut r: RECT = std::mem::zeroed();
                    GetClientRect(gw, &mut r);
                    let mut o = POINT { x: 0, y: 0 };
                    ClientToScreen(gw, &mut o);
                    SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
                    draw(h, o, r.right, r.bottom);
                    ShowWindow(h, SW_SHOWNOACTIVATE);
                } else {
                    // Nothing to show any more: look at the game less often until `wake` is
                    // posted or one of those ticks finds something again.
                    if FAST.swap(false, Ordering::Relaxed) {
                        SetTimer(h, 1, IDLE_TICK, None);
                    }
                    ShowWindow(h, SW_HIDE);
                    *UPLOADED.lock().unwrap() = None;
                }
                0
            }
            WM_CLOSE => {
                DestroyWindow(h);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

pub fn install() {
    QUIT.store(false, Ordering::SeqCst);
    let t = std::thread::spawn(|| unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let h = CreateWindowExW(ex, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 640, 480, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
        if h.is_null() {
            // the class's window procedure is in this DLL: it must not outlive an unload
            UnregisterClassW(class.as_ptr(), inst);
            return log!("menu: overlay window not created");
        }
        SetTimer(h, 1, IDLE_TICK, None);
        HWND_.store(h as usize, Ordering::SeqCst);
        // unload began before the window existed. Whoever takes HWND_ back to 0 closes the
        // window: `remove` (it posts WM_CLOSE, handled by the loop below) or this thread here.
        if QUIT.load(Ordering::SeqCst) && HWND_.compare_exchange(h as usize, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            DestroyWindow(h);
            UnregisterClassW(class.as_ptr(), inst);
            return log!("menu: overlay window made after unload began; closed");
        }
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), inst, 0);
        if hook.is_null() {
            log!("menu: keyboard hook not set: menu keys also reach the game");
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        OPEN.store(false, Ordering::Relaxed);
        TYPING.store(false, Ordering::Relaxed);
        UnregisterClassW(class.as_ptr(), inst);
    });
    *THREAD.lock().unwrap() = Some(t);
    log!("menu: F8 opens the menu (arrows or numpad: up/down move, right/Enter/5 open or run (right/6 also: more on a slider), left/4 back or less on a slider, Backspace or numpad 0 back, PgUp/PgDn 10 rows, Home/End, Tab search)");
}

pub fn remove() {
    let Some(t) = THREAD.lock().unwrap().take() else { return };
    // set before HWND_ is read: a window made after this point is closed by the thread itself
    QUIT.store(true, Ordering::SeqCst);
    // an unload right after install: the window may not exist yet, and without the WM_CLOSE the
    // message loop never ends and the join below would hang the unload
    wait_for(&t, std::time::Duration::from_secs(3), || HWND_.load(Ordering::SeqCst) != 0);
    let h = HWND_.swap(0, Ordering::SeqCst);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
    } else if !t.is_finished() {
        // review12: no window yet. QUIT makes the thread close it as soon as it is made, so it
        // ends on its own; wait for that rather than unmapping code it still runs
        wait_for(&t, std::time::Duration::from_secs(10), || false);
    }
    if h != 0 || t.is_finished() {
        let _ = t.join();
    } else {
        log!("menu: overlay thread stuck before its window for 13 s; left running");
    }
}

/// Wait up to `most` until `done` or the thread has ended.
fn wait_for(t: &JoinHandle<()>, most: std::time::Duration, done: impl Fn() -> bool) {
    let end = std::time::Instant::now() + most;
    while !done() && !t.is_finished() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn prop_parts_and_search() {
        let mut t = String::from("# header\n");
        for k in 0..450 {
            t += &format!("{k:016x}\tprop_{k:03}\t1.00\tFood\n");
        }
        t += "ffff\tchair_red\t0.50\tFurniture\nffff\tdup\t1\tFurniture\n";
        let v = super::prop_entries(&t);
        assert_eq!(v.len(), 451);
        let furn = v.iter().find(|e| e.name == "chair_red").unwrap();
        assert_eq!(furn.path, ["Furniture", "chair_red"]);
        let food: Vec<_> = v.iter().filter(|e| e.path[0] == "Food").collect();
        assert_eq!(food[0].path[1], "1: prop_000 \u{2026} prop_199");
        assert_eq!(food[449].path[1], "3: prop_400 \u{2026} prop_449");
        assert_eq!(super::prop_search(&v, "furn RED").len(), 1);
        assert_eq!(super::prop_search(&v, "prop").len(), 100);
        assert!(super::prop_search(&v, "  ").is_empty());
    }

    use super::*;

    #[test]
    fn unload_wait_ends_with_the_thread_or_the_condition() {
        // review12: remove waits for the overlay thread with wait_for; it must not sit out the
        // whole wait once the thread has ended or the window is there
        let t = std::thread::spawn(|| {});
        let s = std::time::Instant::now();
        wait_for(&t, std::time::Duration::from_secs(5), || false);
        assert!(s.elapsed() < std::time::Duration::from_secs(2));
        let t = std::thread::spawn(|| std::thread::sleep(std::time::Duration::from_secs(3)));
        let s = std::time::Instant::now();
        wait_for(&t, std::time::Duration::from_secs(5), || true);
        assert!(s.elapsed() < std::time::Duration::from_secs(1));
        wait_for(&t, std::time::Duration::from_millis(50), || false);
        assert!(!t.is_finished(), "the wait is bounded");
        let _ = t.join();
    }

    #[test]
    fn tracker_flag_follows_the_car_you_are_in() {
        // review11 (Review 10 open #2): in your car the car beside you is never the one asked about
        assert_eq!(tracker_car(true, Some(1), Some(2)), Some(1));
        assert_eq!(tracker_car(true, None, Some(2)), None, "in a car not matched: not the neighbour");
        assert_eq!(tracker_car(false, None, Some(2)), Some(2), "on foot: the nearest car");
        assert_eq!(tracker_car(false, None, None), None);
    }

    #[test]
    fn banner_unpacks_and_resizes() {
        let l = banner_levels();
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), [1000, 750, 562, 422, 316]);
        assert!(l.iter().all(|(w, h, p)| p.len() == w * h && p.iter().all(|&c| c >> 24 == 255)));
        let flat = vec![0xff40_eeffu32; 20 * 4];
        assert!(resample(&flat, 20, 4, 13, 3).iter().chain(&resample(&flat, 20, 4, 31, 6)).all(|&c| c == 0xff40_eeff));
        let mut px = vec![0u32; 308 * 70];
        assert!(draw_banner(&mut px, 308, BAR) && banner_height(308) == Some(62) && banner_height(440) == Some(88));
    }

    #[test]
    #[ignore]
    fn menu_pngs() {
        let dir = std::path::PathBuf::from(std::env::var("WS_SHOT_DIR").unwrap_or(".".into()));
        crate::lang::set_code(&std::env::var("WS_SHOT_LANG").unwrap_or_default());
        let shots = [("menu-player", 0, Row::Action(26)), ("menu-vehicles", 2, Row::Section(14)), ("menu-values", 55, Row::Num(crate::values::GAME_SPEED)), ("menu-world-slider", 5, Row::Action(41)), ("menu-all-values", ALL_VALUES, Row::Section(55))];
        for (name, section, row) in shots.into_iter().chain([("menu-fine", 27, Row::Fine(0)), ("menu-entry", 27, Row::Fine(2))]) {
            {
                let mut m = MENU.lock().unwrap();
                go_to(&mut m, Some(section), row.clone());
                if let Row::Fine(k) = row {
                    open_fine(&mut m, crate::values::FLY);
                    *m.sel.last_mut().unwrap() = k;
                    if k == 2 {
                        open_entry(&mut m, "Noclip / fly speed (m/s)".into(), "12.5".into(), Want::Num(crate::values::FLY));
                    }
                }
            }
            let (w, h, px) = render(1080).unwrap();
            let rgb: Vec<u8> = px.iter().flat_map(|p| {
                let a = p >> 24;
                let c = |sh: u32| (((p >> sh) & 0xff) + 0x50 * (255 - a) / 255) as u8;
                [c(16), c(8), c(0)]
            }).collect();
            assert!(crate::shot::save(&dir.join(format!("{name}.png")), w as usize, h as usize, &rgb));
        }
    }

    #[test]
    fn sections_nest_and_keep_every_row() {
        let old = [26, 29, 51, 28, 103, 116, 132, 133, 129, 135, 136, 123, 43, 83, 84, 76, 77, 78, 138, 139, 81, 82, 50, 65, 79, 119, 120, 104, 101, 118, 102, 49, 27, 100, 110, 137, 124, 23, 24, 25, 109, 117, 52, 126, 64, 45, 46, 44, 63, 47, 66, 48, 61, 57, 58, 59, 54, 2, 10, 3, 40, 67, 68, 69, 70, 131, 4, 11, 71, 72, 22, 34, 20, 21, 32, 30, 36, 37, 38, 121, 111, 112, 107, 113, 39, 19, 33, 14, 15, 18, 16, 17, 12, 55, 56, 41, 122, 31, 115, 105, 106, 134, 75, 73, 74, 0, 1, 53, 62, 128, 127, 9, 5, 6, 7, 13, 130, 35, 60];
        let all: Vec<usize> = SECTIONS.iter().flat_map(|x| x.2.iter().copied()).collect();
        let old: Vec<usize> = old.into_iter().filter(|i| ![43, 56, 14, 15, 19, 33, 47, 66].contains(i)).collect();
        assert!(all.contains(&202));
        assert!([NUMBER + crate::values::FLY, NUMBER + crate::values::ESP_RANGE, NUMBER + crate::values::GAME_SPEED].iter().all(|i| all.contains(i)));
        assert!([85, 86, 87, 88, 89, 92, 93, 99, TOGGLE + 40, TOGGLE + 41, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 170, 171, 172, 173, 174, 175].iter().all(|i| all.contains(i)));
        assert!(old.iter().all(|i| all.contains(i)), "{:?}", old.iter().filter(|i| !all.contains(i)).collect::<Vec<_>>());
        assert!((0..TOP).all(|k| parent(k).is_none()));
        let own: Vec<usize> = SECTIONS.iter().enumerate().filter(|x| x.0 != ALL_VALUES).flat_map(|x| x.1.2.iter().copied()).collect();
        assert!((TOP..SECTIONS.len()).all(|k| own.iter().filter(|&&i| i == SUB + k).count() == 1 && chain(k)[0] < TOP));
        assert_eq!((parent(54), parent(55), parent(ALL_VALUES)), (Some(0), Some(5), Some(11)));
        assert!([(0, 54), (5, 55), (11, ALL_VALUES), (20, 58)].iter().all(|&(s, k)| SECTIONS[s].2.last() == Some(&(SUB + k))));
        assert_eq!(chain(15), [2, 15]);
        assert_eq!(SECTIONS[15].0, "Vehicle tuning");
        assert_eq!((SECTIONS[MONEY].0, SECTIONS[24].0, parent(24)), ("Money", "Keys", Some(11)));
        assert_eq!((SECTIONS[2].0, SECTIONS[6].0), ("Vehicles", "Police"));
        assert!([105, 106, 143, 41, 55, 46, 83, 84, 52, 31, 12, 64].iter().all(|i| all.contains(i) || *i == 42));
        assert_eq!((step1(0, 4, true), step1(0, 4, false), step1(4, 4, true), step1(1, 4, false), step1(3, 4, false)), (1, 4, 1, 4, 2));
        assert!(slider(29).is_none() && slider(31) == Some((None, HOURS)));
    }

    #[test]
    fn goto_finds_sections_with_several_words() {
        let at = |w: &[&str]| goto_target(w).map(|(k, row)| (SECTIONS[k].0, row));
        assert_eq!(at(&["vehicle", "tuning", "flip", "upright"]), Some(("Vehicle tuning", "flip upright".into())), "not Vehicles > tuning flip upright");
        assert_eq!(at(&["Vehicles", "vehicle", "tuning"]), Some(("Vehicles", "vehicle tuning".into())));
        assert_eq!(at(&["money", "&", "jason", "&", "lucia", "jason"]), Some(("Money & Jason & Lucia", "jason".into())));
        assert_eq!(at(&["body", "sizes"]), Some(("Body sizes", String::new())), "the longest name wins");
        assert_eq!(at(&["Body", "weight"]), Some(("Body", "weight".into())));
        assert_eq!(at(&["tuning"]), Some(("Vehicle tuning", String::new())), "part of a name still works");
        assert_eq!(at(&["tele", "sky"]), Some(("Teleport", "sky".into())));
        assert_eq!(at(&["nowhere", "x"]), None);
        for (k, s) in SECTIONS.iter().enumerate() {
            let words: Vec<&str> = s.0.split_whitespace().collect();
            assert_eq!(goto_target(&words).map(|t| t.0), Some(k), "{}", s.0);
        }
    }

    #[test]
    fn goto_picks_the_named_row() {
        let l: Vec<String> = ["Sky: 300 m up with a parachute", "Sky in vehicle: 300 m up", "Vehicle tuning  \u{25b8}", "Vehicle looks  \u{25b8}", "Time scale: game", "Noclip: off", "Heal"].map(String::from).to_vec();
        assert_eq!(pick_row(&l, "sky in vehicle"), Some(1), "the name before the value");
        assert_eq!(pick_row(&l, "SKY"), Some(0));
        assert_eq!(pick_row(&l, "vehicle looks"), Some(3));
        assert_eq!(pick_row(&l, "time scale: game"), Some(4), "the whole label");
        assert_eq!(pick_row(&l, "noclip"), Some(5));
        assert_eq!(pick_row(&l, "parachute"), Some(0), "part of a label");
        assert_eq!(pick_row(&l, "veh"), Some(2), "the first that starts with it");
        assert_eq!(pick_row(&l, "boat"), None);
    }

    /// Every row of every section, by its English label and by its number: `menu goto` lands on
    /// it when the section shows it, and says it is hidden when it does not.
    #[test]
    fn goto_reaches_every_row() {
        let mut m = MENU.lock().unwrap();
        let (mut shown, mut hidden) = (0, 0);
        for (k, (name, _, rows)) in SECTIONS.iter().enumerate() {
            assert!(goto_in(&mut m, k, "").starts_with(&format!("{name} > ")), "{name}");
            assert_eq!(m.section, Some(k));
            for &i in rows.iter() {
                let label = crate::lang::english(|| row_label(&m, &item_row(i)));
                let here = *HERE.lock().unwrap();
                for query in [label.clone(), format!("#{i}")] {
                    if query.trim().is_empty() {
                        continue;
                    }
                    let out = goto_in(&mut m, k, &query);
                    if applies(i, &here) {
                        let landed = m.rows.get(*m.sel.last().unwrap());
                        let at = landed.map(row_id);
                        // two rows of one section can share a label: by label, the first one counts
                        let same = query.starts_with('#') || landed.map(|r| crate::lang::english(|| row_label(&m, r))) != Some(label.clone());
                        if same {
                            assert_eq!((m.section, at), (Some(k), Some(i)), "menu goto {name} {query} -> {out}");
                        } else {
                            assert_eq!(m.section, Some(k), "menu goto {name} {query} -> {out}");
                        }
                        shown += 1;
                    } else {
                        assert!(out.contains("hidden right now"), "menu goto {name} {query} -> {out}");
                        hidden += 1;
                    }
                }
            }
        }
        assert!(shown > 600 && hidden > 20, "{shown} shown, {hidden} hidden");
        // a row no section has
        assert_eq!(goto_in(&mut m, 0, "no such row"), "Player: no row no such row");
        assert_eq!(goto_in(&mut m, 0, "#99999"), "Player: no row #99999");
        go_to(&mut m, None, Row::Search);
    }

    /// Every block of row numbers a module owns: none overlaps another, and every row a section
    /// lists falls in exactly one (a row in two blocks would get the wrong module's label and action).
    #[test]
    fn row_number_blocks_do_not_overlap() {
        use crate::*;
        // rows ported from upstream keep its plain numbers, 144 to 270, each matched by its number in this file
        const UPSTREAM: usize = 144;
        const UPSTREAM_END: usize = 271;
        let mut blocks = vec![
            ("root rows", 0, ROOT.len()),
            // toggles from HIDE_PROMPTS on have no row of their own number: the upstream rows start there
            ("toggles", TOGGLE, TOGGLE + toggles::HIDE_PROMPTS),
            ("upstream rows", UPSTREAM, UPSTREAM_END),
            ("body sizes", bodyscale::ACTIONS, bodyscale::RESET + 4),
            ("skin", bodyscale::SKIN[0], bodyscale::SKIN[bodyscale::SKIN.len() - 1] + 1),
            ("race", race::ID, race::ID + 1),
            ("director", director::BASE, director::END),
            ("mouse and keys", MNK, MNK + 1),
            ("partner", PARTNER_SET, PARTNER_CLEAR + 1),
            ("lower detail", LOWER_DETAIL, LOWER_DETAIL + 1),
            ("handling page", 7910, 7920),
            ("values", NUMBER, NUMBER + 1000),
            ("sections", SUB, SUB + SECTIONS.len()),
            ("actions", actions::BASE, actions::END),
            ("moves", moves::BASE, moves::END),
            ("height", height::BASE, height::END),
            ("story", storyx::BASE, storyx::END),
            ("robbery", robbery::BASE, robbery::END),
            ("combat", combat::BASE, combat::END),
            ("racers", racers::BASE, racers::END),
            ("extras", worldx::EXT_BASE, worldx::EXT_END),
            ("trainer extras 3", trainerz::BASE, trainerz::END),
            ("trainer extras 4", trainerq::BASE, trainerq::END),
            ("trainer extras 5", trainerp::BASE, trainerp::END),
            ("face", bodyscale::FACE_BASE, bodyscale::FACE_END),
            ("dances", dances::BASE, dances::END),
            ("events", randevents::BASE, randevents::END),
            ("plugins", plugin::BASE, plugin::END),
        ];
        blocks.sort_by_key(|b| b.1);
        for w in blocks.windows(2) {
            assert!(w[0].1 < w[0].2 && w[0].2 <= w[1].1, "{:?} runs into {:?}", w[0], w[1]);
        }
        assert!(bodyscale::CLIP.iter().all(|&i| (bodyscale::ACTIONS..bodyscale::RESET + 4).contains(&i)));
        for (name, _, rows) in SECTIONS.iter() {
            for &i in rows.iter() {
                let n = blocks.iter().filter(|b| (b.1..b.2).contains(&i)).count();
                assert_eq!(n, 1, "{name}: row {i} is in {n} blocks");
            }
        }
        // an upstream row under the end of the toggle names is its own row, not the toggle of that number,
        // and a value row is a value that exists
        let m = MENU.lock().unwrap();
        for &i in SECTIONS.iter().flat_map(|s| s.2.iter()) {
            if (UPSTREAM..TOGGLE + toggles::NAMES.len()).contains(&i) {
                let label = lang::english(|| row_label(&m, &item_row(i)));
                assert!(!label.starts_with(toggles::NAMES[i - TOGGLE]), "row {i} shows the toggle {label}");
            }
            if (NUMBER..NUMBER + 1000).contains(&i) {
                assert!(i - NUMBER < values::BUILTIN.len(), "row {i} is no value");
            }
        }
        drop(m);
        // inside the extras block each module's own block is checked in worldx; the ids each module lists are its own
        for (ids, lo, hi) in [(&trainerx::IDS[..], trainerx::BASE, trainerx::END), (&trainerfx::IDS[..], trainerfx::BASE, trainerfx::END), (&tpx::IDS[..], tpx::BASE, tpx::END), (&racers::IDS[..], racers::BASE, racers::END), (&storyx::IDS[..], storyx::BASE, storyx::END), (&dances::IDS[..], dances::BASE, dances::END), (&trainerz::IDS[..], trainerz::BASE, trainerz::END), (&trainerq::IDS[..], trainerq::BASE, trainerq::END), (&trainerp::IDS[..], trainerp::BASE, trainerp::END)] {
            assert!(ids.iter().all(|i| (lo..hi).contains(i)) && ids.len() == hi - lo, "{lo}..{hi}");
        }
    }

    #[test]
    fn names_values_and_search() {
        set_name(Named::Look, 2, "Beach");
        assert_eq!(named(Named::Look, 2, "Look 3".into()), "Beach");
        assert_eq!(named(Named::Look, 2, "Look 3: empty".into()), "Look 3: empty");
        set_name(Named::Look, 2, "Look 3");
        assert_eq!(name(Named::Look, 2), None);
        set_name(Named::Place, 0, "Home=x");
        assert_eq!(names_to_settings(), "name.slot1=Homex
");
        names_from_settings("name.person4=Bob
other=1
");
        assert_eq!(named(Named::Person, 3, "Person 4: cs_bob".into()), "Bob: cs_bob");
        let mut m = MENU.lock().unwrap();
        rebuild(&mut m);
        let f = m.index.iter().find(|f| matches!(f.row, Row::Num(i) if i == crate::values::FLY)).map(|f| f.section);
        assert_eq!(f, Some(Some(54)));
        open_fine(&mut m, crate::values::ESP_RANGE);
        assert!(matches!(m.rows.as_slice(), [Row::Fine(0), Row::Fine(1), Row::Fine(2), Row::Fine(3)]));
        assert_eq!(row_label(&m, &Row::Fine(1)), "Step: 10");
        m.fine = None;
        go_to(&mut m, Some(ALL_VALUES), Row::Section(54));
        activate(&crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] }, &mut m, Row::Section(54), false);
        assert_eq!((m.section, m.trail.last().copied()), (Some(54), Some(Some(ALL_VALUES))));
    }

    #[test]
    fn keys_cycle_and_skip_the_other() {
        use std::sync::atomic::AtomicU16;
        let (a, b) = (AtomicU16::new(0x7a), AtomicU16::new(0x7b));
        assert_eq!(super::next_key(&a, &b), 0x70);
        assert_eq!(super::next_key(&b, &a), 0x71);
        assert_eq!(super::key_name(0x77), "F8");
    }

    #[test]
    fn search_matches_words_synonyms_and_sections() {
        let rows = [("clear wanted level and heat", "police"), ("god mode", "player"), ("spawn a vehicle", "vehicles"), ("fix car", "car tuning"), ("to map waypoint", "teleport")];
        let find = |q: &str| search_hits(rows.iter().copied(), q);
        assert_eq!(find("WANTED"), [0]);
        assert_eq!(find("wanted clear"), [0]);
        assert_eq!(find("police"), [0]);
        assert_eq!(find("car"), [2, 3]);
        assert_eq!(find("tp"), [4]);
        assert_eq!(find("teleport"), [4]);
        assert!(find("xyzzy").is_empty());
        assert!(find("  ").is_empty());
        assert_eq!(jump(3, 20, 10), 13);
        assert_eq!(jump(3, 20, -10), 0);
        assert_eq!(jump(3, 20, i32::MAX), 19);
        assert_eq!(jump(3, 20, i32::MIN), 0);
    }

    /// The keys of en.toml. In English whatever language another test has switched to meanwhile:
    /// the modules' own help and label functions call `tr`.
    fn english_keys() -> std::collections::BTreeSet<String> {
        crate::lang::english(english_keys_now)
    }

    fn english_keys_now() -> std::collections::BTreeSet<String> {
        use crate::{esp, jiggle, people, toggles};
        let mut v: Vec<&str> = Vec::new();
        v.extend(SECTIONS.iter().flat_map(|s| [s.0, s.1]));
        v.extend(ROOT.iter().copied().filter(|r| !["Jason", "Lucia"].contains(r)));
        v.extend(toggles::NAMES);
        v.extend(crate::scene::tr_labels());
        v.extend(["Go to scene spot"]);
        v.extend(crate::handling::names());
        v.extend(crate::values::english());
        v.extend(["Field of view", "Reset field of view", "Hide me", "Game speed", "Stop time", "Reset speed", "Unstick me"]);
        v.extend(toggles::GRAPHICS.iter().map(|g| g.0).chain(["Reset colours", "Colours back to the game's"]));
        v.extend(VEHICLE_CLASSES.iter().map(|c| c.1).chain(["Other", "D-pad down"]));
        v.extend(VAR_GROUPS.iter().chain(&CORNERS).chain(&jiggle::NAMES).chain(&jiggle::PART).chain(&people::NEAR_ACTIONS).chain(&crate::bodyscale::PARTS).chain(&crate::bodyscale::FACE).chain(&crate::bodyscale::WHO));
        // Labels picked at run time and passed to tr as a variable, so the tr("...") scan misses them.
        v.extend(["natural", "implant", "between", "Weight", "Muscle", "Body type"]);
        v.extend(crate::hotkey::PAD_CHOICES.iter().flat_map(|p| [p.1, p.2]).filter(|s| !s.is_empty()));
        v.extend(crate::bodyscale::SKIN.iter().map(|&i| crate::bodyscale::skin_label(i)).filter(|s| !s.contains(':')).map(|s| &*s.leak()));
        v.extend(["game"].into_iter().chain(DIRTS.iter().map(|d| d.0)).chain(FLY_KEYS.iter().map(|f| f.1)));
        v.extend(PEOPLE_WORDS);
        v.extend(crate::people::GUARD_PRESETS.iter().map(|p| p.0).filter(|n| !n.contains("Mandy") && !n.contains("Vicki")).chain(["woman", "Bodyguards", "Presets or any model, one at a time (up to 10), weapon, invincible, heal, no clothes, dismiss", "Pick from every model", "Bodyguards invincible", "Presets", "One bodyguard each: soldier, SWAT, Mandy, Vicki, both, bear, panther, attack dog, alligator", "Bodyguards added:"]));
        v.extend(crate::plugin::PLUGIN_STRINGS);
        v.extend(toggles::WEATHERS.iter().map(|w| w.0).chain(toggles::VIGNETTES.iter().map(|w| w.0)).chain(esp::MODES.iter().map(|m| m.0)));
        {
            let mut m = MENU.lock().unwrap();
            let was = m.cars.replace((160, Vec::new()));
            v.extend([help_en(&m, &Row::Car(0)), help_en(&m, &Row::Car(1)), help_en(&m, &Row::Car(2)), help_en(&m, &Row::Car(3))]);
            m.cars = Some((172, Vec::new()));
            v.extend([help_en(&m, &Row::Car(0)), help_en(&m, &Row::Car(1)), help_en(&m, &Row::Car(2))]);
            m.cars = Some((173, Vec::new()));
            v.push(help_en(&m, &Row::Car(0)));
            m.cars = Some((175, Vec::new()));
            v.push(help_en(&m, &Row::Car(0)));
            m.cars = Some((181, Vec::new()));
            v.extend([help_en(&m, &Row::Car(0)), help_en(&m, &Row::Car(1)), help_en(&m, &Row::Car(2)), help_en(&m, &Row::Car(3))]);
            m.cars = Some((182, Vec::new()));
            v.push(help_en(&m, &Row::Car(0)));
            v.extend(crate::shape::english());
            v.extend(crate::custom::english());
            v.extend(crate::music::english());
            v.extend(["Flying car", "Flying car:", "Flying car: on (drive fast, hold the throttle, pull back)"]);
            v.extend(crate::emote::GROUPS);
            m.cars = was;
            let was = m.at.replace(Kind::Wardrobe);
            v.push(help_en(&m, &Row::Leaf(0)));
            m.at = Some(Kind::Weapon);
            v.push(help_en(&m, &Row::Leaf(0)));
            m.at = was;
            v.extend(crate::weapons::KINDS.iter().map(|k| k.1).chain(crate::weapons::FUN_KINDS.iter().map(|k| k.0)).chain(["All weapons", "Special variants", "Variant", "Stock"]).chain(crate::weapons::CATEGORIES.iter().map(|c| c.1)));
            v.extend(crate::outfit::WORDS);
            v.extend(PROP_GROUPS);
            v.extend(crate::maps::english());
            v.extend(crate::npcs::english());
            v.extend(crate::animal::english());
            v.extend(crate::owned::english());
            v.extend(["Mixed", "Mixed (each guard his own)"]);
            let rows = (0..SECTIONS.len()).map(Row::Section).chain((0..TOGGLE + toggles::NAMES.len()).chain([144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 170, 171, 172, 173, 174, 175, 180, 181, 183, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219, 220, 221, 222, 223, 224, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 260, 261, 262, 263, 264, 265, 266, 267, 268, 269, 270]).chain(crate::bodyscale::ACTIONS..=crate::bodyscale::RESET).chain(crate::bodyscale::FACE_BASE..=crate::bodyscale::FACE_RESET).map(Row::Action));
            for r in rows.chain([Row::Search, Row::Slot(0), Row::Saved(0), Row::Pick(0, 0), Row::Pick(0, 1)]) {
                v.push(help_en(&m, &r));
            }
            // Every action id a module can own (the module ranges go up to the 4000s), not only the root rows.
            for i in TOGGLE + toggles::NAMES.len()..8000 {
                v.push(help_en(&m, &Row::Action(i)));
            }
            TRACKED.store(true, Ordering::Relaxed);
            v.push(help_en(&m, &Row::Action(32)));
            TRACKED.store(false, Ordering::Relaxed);
        }
        let retired = |s: &str| s.is_empty() || s.starts_with("Retired") || s.starts_with("(retired");
        let mut keys: std::collections::BTreeSet<String> = v.into_iter().filter(|s| !retired(s)).map(String::from).collect();
        for e in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let text = std::fs::read_to_string(e.unwrap().path()).unwrap_or_default();
            let src: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "
"]).collect();
            for (i, _) in src.match_indices("tr(\"") {
                if src[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let (mut s, mut it) = (String::new(), src[i + 4..].chars());
                while let Some(c) = it.next() {
                    match c {
                        '"' => break,
                        '\\' => s.extend(it.next()),
                        c => s.push(c),
                    }
                }
                keys.insert(s);
            }
        }
        keys
    }

    fn translations_dir() -> std::path::PathBuf {
        std::env::var_os("WORLDSMITH_TRANSLATIONS").map(std::path::PathBuf::from).unwrap_or_else(|| {
            let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            [core.join("../translations"), core.join("../../worldsmith-public/translations")].into_iter().find(|d| d.is_dir()).unwrap_or_else(|| core.join("../translations"))
        })
    }

    #[test]
    fn person_names() {
        assert_eq!(super::person_name("cs_mandy", 1), "Mandy");
        assert_eq!(super::person_name("s_m_x_aa_navycombat_00", 1), "Navycombat");
        assert_eq!(super::person_name("a_f_o_aa_retireeparty_swim_mixed_mid_01", 1), "Retireeparty swim mid 2");
        assert_eq!(super::person_name("g_m_m_cmp_chop_grd_00", 1), "Cmp chop grd");
        assert_eq!(super::person_name("?", 0xab), "00000000000000ab");
    }

    #[test]
    fn every_language_has_every_string() {
        let keys = english_keys();
        let mut missing = Vec::new();
        for e in std::fs::read_dir(translations_dir()).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if !name.ends_with(".toml") || name == "en.toml" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let have: std::collections::BTreeSet<String> = text.lines().filter_map(toml_pair).filter(|(_, v)| !v.trim().is_empty()).map(|(k, _)| k).collect();
            let gone: Vec<&str> = keys.iter().map(String::as_str).filter(|k| !have.contains(*k)).collect();
            if !gone.is_empty() {
                missing.push(format!("{name}: {} missing: {gone:?}", gone.len()));
            }
        }
        assert!(missing.is_empty(), "translate every new string into every language:
{}", missing.join("
"));
    }

    /// One `"key" = "value"` line of a translations file, with the \\ and \" escapes undone.
    fn toml_pair(line: &str) -> Option<(String, String)> {
        fn quoted(it: &mut std::str::Chars) -> Option<String> {
            let mut s = String::new();
            loop {
                match it.next()? {
                    '"' => return Some(s),
                    '\\' => s.push(it.next()?),
                    c => s.push(c),
                }
            }
        }
        let mut it = line.strip_prefix('"')?.chars();
        let k = quoted(&mut it)?;
        let mut it = it.as_str().trim_start().strip_prefix('=')?.trim_start().strip_prefix('"')?.chars();
        Some((k, quoted(&mut it)?))
    }

    /// `{0}`, `{name}`, `{}` and similar: they must survive translation unchanged.
    fn placeholders(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s.match_indices('{').filter_map(|(i, _)| s[i..].find('}').map(|j| &s[i..=i + j])).collect();
        v.sort_unstable();
        v
    }

    /// The street racer, story and height rows read in every language: their labels and help were
    /// in the files as copies of the English (and the height labels were not looked up at all).
    #[test]
    fn racers_story_and_height_rows_are_translated() {
        use crate::{height, racers, storyx};
        let mut want: Vec<String> = crate::lang::english(|| {
            let m = MENU.lock().unwrap();
            let rows = (racers::BASE..racers::END).chain(storyx::BASE..storyx::END).chain(height::BASE..height::END);
            let mut v: Vec<String> = rows.clone().map(|i| help_en(&m, &Row::Action(i)).to_string()).collect();
            // the label's own words: what stands before the value
            v.extend(rows.map(|i| row_label(&m, &Row::Action(i))).map(|l| l.split(':').next().unwrap_or("").trim().to_string()));
            v
        });
        want.retain(|s| !s.is_empty());
        want.sort();
        want.dedup();
        assert!(want.len() >= 20 && want.iter().any(|s| s == "Height (you)") && want.iter().any(|s| s == "Freeroam"), "{want:?}");
        let mut bad = Vec::new();
        for e in std::fs::read_dir(translations_dir()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".toml") || name == "en.toml" {
                continue;
            }
            let have: std::collections::BTreeMap<String, String> = std::fs::read_to_string(e.path()).unwrap().lines().filter_map(toml_pair).collect();
            for k in &want {
                if have.get(k).is_none_or(|v| v.trim().is_empty() || v == k) {
                    bad.push(format!("{name}: {k:?}"));
                }
            }
        }
        assert!(bad.is_empty(), "still English:\n{}", bad.join("\n"));
    }

    #[test]
    fn translation_files_are_clean() {
        let keys = english_keys();
        let mut bad = Vec::new();
        for e in std::fs::read_dir(translations_dir()).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if !name.ends_with(".toml") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let crlf = text.matches("\r\n").count();
            if crlf != 0 && crlf != text.matches('\n').count() {
                bad.push(format!("{name}: mixed CRLF and LF line endings"));
            }
            let mut seen = std::collections::BTreeSet::new();
            for (n, line) in text.lines().enumerate() {
                if ["<<<<<<<", "=======", ">>>>>>>", "|||||||"].iter().any(|m| line.starts_with(m)) {
                    bad.push(format!("{name}:{}: git conflict marker", n + 1));
                }
                if !line.starts_with('"') {
                    continue;
                }
                let Some((k, v)) = toml_pair(line) else {
                    bad.push(format!("{name}:{}: not a \"key\" = \"value\" line", n + 1));
                    continue;
                };
                if !seen.insert(k.clone()) {
                    bad.push(format!("{name}:{}: {k:?} twice", n + 1));
                }
                if !keys.contains(&k) {
                    bad.push(format!("{name}:{}: {k:?} is no longer in the menu (remove it)", n + 1));
                } else if !v.is_empty() && placeholders(&k) != placeholders(&v) {
                    bad.push(format!("{name}:{}: {k:?} placeholders {:?} became {:?}", n + 1, placeholders(&k), placeholders(&v)));
                }
            }
        }
        assert!(bad.is_empty(), "translation files:\n{}", bad.join("\n"));
    }

    /// Lines whose value is the English key (left untranslated), per language file, except keys
    /// with nothing to translate (key names, numbers, units: no run of two lowercase letters).
    fn untranslated(text: &str) -> Vec<String> {
        let words = |k: &str| k.as_bytes().windows(2).any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_lowercase());
        text.lines().filter(|l| l.starts_with('"')).filter_map(toml_pair).filter(|(k, v)| k == v && words(k)).map(|(k, _)| k).collect()
    }

    #[test]
    fn translations_are_not_english_copies() {
        // words a language writes as English does (Normal, Menu, Drift, Aimbot...): a few per file
        const ALLOWED: usize = 24;
        let mut bad = Vec::new();
        for e in std::fs::read_dir(translations_dir()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".toml") || name == "en.toml" {
                continue;
            }
            let same = untranslated(&std::fs::read_to_string(e.path()).unwrap());
            if same.len() > ALLOWED {
                bad.push(format!("{name}: {} lines are still the English text (at most {ALLOWED}): {same:?}", same.len()));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn untranslated_lines_are_counted() {
        let text = "language = \"x\"\n\"L3\" = \"L3\"\n\"+300 m\" = \"+300 m\"\n\"Radio off\" = \"Radio off\"\n\"Radio on\" = \"Rádio ligado\"\n\"{n} min\" = \"{n} min\"\n";
        assert_eq!(untranslated(text), ["Radio off", "{n} min"]);
    }

    #[test]
    fn placeholder_check_works() {
        assert_eq!(toml_pair(r#""a {0} \"b\" \\ c" = "x {0}""#), Some(("a {0} \"b\" \\ c".into(), "x {0}".into())));
        assert_eq!(placeholders("{name} and {0}"), ["{0}", "{name}"]);
        assert_ne!(placeholders("{name}"), placeholders("{имя}"));
    }

    fn no_language_keeps_a_gone_string() {
        fn sources(dir: &std::path::Path, out: &mut String) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    sources(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
                }
            }
        }
        let mut exported = String::new();
        sources(&translations_dir().join("../core/src"), &mut exported);
        let mut keys = english_keys();
        keys.extend(exported.lines().flat_map(|l| l.split('"').skip(1).step_by(2)).map(String::from));
        let mut stale = Vec::new();
        for e in std::fs::read_dir(translations_dir()).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if !name.ends_with(".toml") || name == "en.toml" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let gone: Vec<&str> = text.lines().filter(|l| l.starts_with('"')).filter_map(|l| l[1..].split('"').next()).filter(|k| !k.contains('\\') && !keys.contains(*k)).collect();
            if !gone.is_empty() {
                stale.push(format!("{name}: {} not in the code: {gone:?}", gone.len()));
            }
        }
        assert!(stale.is_empty(), "take these out of every language (the code no longer has them):
{}", stale.join("
"));
    }

    #[test]
    fn en_toml() {
        let keys = english_keys();
        assert!(keys.len() > 300 && keys.contains("Invincible (god mode)") && keys.contains("Language") && keys.contains("ON"));
        assert!(!keys.contains("Jason") && !keys.contains("Psycho") && !keys.contains("Mandy"), "game names are not ours to translate");
        let q = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        let mut out = String::from(concat!(
            "# worldsmith menu text: the English originals. Written from the mod's code: do not edit by hand.\n",
            "#\n",
            "# To translate: copy this file to <language code>.toml (zh-CN.toml, de.toml, pt-BR.toml, ...),\n",
            "# set `language` to the language's own name, and translate the right-hand side of each line.\n",
            "# Keep the left-hand side exactly as it is. A line left out or empty shows the English.\n",
            "# Names from the game (people, vehicles, places) are not in here: they stay as the game has them.\n",
            "# How to send it: CONTRIBUTING.md.\n",
            "\n",
            "language = \"English\"\n",
            "# A Windows font for scripts Segoe UI lacks, e.g. \"Microsoft YaHei UI\" (Chinese), \"Yu Gothic UI\" (Japanese),\n",
            "# \"Malgun Gothic\" (Korean). Leave it out for Latin, Cyrillic or Greek.\n",
            "# font = \"\"\n",
            "\n",
            "[strings]\n",
        ));
        for k in &keys {
            out += &format!("{} = {}\n", q(k), q(k));
        }
        let dir = translations_dir();
        let path = dir.join("en.toml");
        // A Windows checkout (core.autocrlf) has CRLF: compare without CRs, and write a changed
        // file with the line endings it had, so a test run leaves an unchanged file alone.
        let old = std::fs::read_to_string(&path).ok();
        const CRLF: &str = concat!('\r', '\n');
        if old.as_deref().map(|t| t.replace(CRLF, "\n")).as_deref() != Some(out.as_str()) {
            let out = if old.is_some_and(|t| t.contains(CRLF)) { out.replace('\n', CRLF) } else { out };
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &out).unwrap();
            println!("{} written ({} strings): commit it", path.display(), keys.len());
        }
    }
}
#[cfg(test)]
mod item_rows {
    /// Module ids at or above SUB must stay actions: only SUB..SUB + SECTIONS.len() open a section.
    #[test]
    fn every_listed_row_has_a_label() {
        let m = super::MENU.lock().unwrap();
        for s in super::SECTIONS.iter() {
            for &i in s.2 {
                let r = super::item_row(i);
                if let super::Row::Section(k) = r {
                    assert!(k < super::SECTIONS.len(), "{i}");
                }
                let _ = super::row_label(&m, &r);
            }
        }
        assert!(matches!(super::item_row(crate::combat::AIMBOT), super::Row::Action(_)));
    }
}
