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
}

static KEYS: Mutex<std::collections::VecDeque<Key>> = Mutex::new(std::collections::VecDeque::new());
static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TYPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

fn nav(vk: u16) -> Option<usize> {
    (0..6).find(|&k| NUM[k] == vk || ARROWS[k].contains(&vk)).map(|k| k + 1)
}

fn key_of(vk: u16, typing: bool) -> Option<Key> {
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
        _ => nav(vk).map(Key::Move),
    }
}

/// Keys the menu saw go down and not yet up: a second key down for one of them is the keyboard's
/// auto repeat, not a new press.
static HELD_VK: [std::sync::atomic::AtomicBool; 256] = [const { std::sync::atomic::AtomicBool::new(false) }; 256];
/// Whether the key event the hook is handling is an auto repeat (the hook runs on one thread).
static REPEAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Notes a key going down or up; true for a down of a key already down (auto repeat).
fn held(vk: u16, down: bool) -> bool {
    let Some(h) = HELD_VK.get(usize::from(vk)) else { return false };
    if down { h.swap(true, Ordering::Relaxed) } else { h.store(false, Ordering::Relaxed); false }
}

/// Whether a key down joins the queue. A held key repeats about 30 times a second while the
/// worker takes keys about 10 times a second: queued repeats came out for seconds after the key
/// was let go (a body size slider kept stepping 3 s after it hit its end). A repeat now only
/// joins an empty queue, so holding a key steps as fast as the menu can and stops when let go;
/// separate presses still queue, up to a few.
fn admit(q: &std::collections::VecDeque<Key>, repeat: bool) -> bool {
    if repeat { q.is_empty() } else { q.len() < 8 }
}

/// Whether the menu has a key press waiting (the worker cuts its nap short for it).
pub(crate) fn key_waiting() -> bool {
    OPEN.load(Ordering::Relaxed) && KEYS.try_lock().is_ok_and(|q| !q.is_empty())
}

unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(|| unsafe { keyboard_inner(code, wp, lp) }) {
        Ok(r) => r,
        Err(_) => unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) },
    }
}

unsafe fn keyboard_inner(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // every key's up and down, whoever takes it: a key let go while the chat or a plugin had it
    // must not look held to the menu later
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
        REPEAT.store(held(k.vkCode as u16, down), Ordering::Relaxed);
    }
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
        let repeat = REPEAT.load(Ordering::Relaxed);
        if let Some(m) = key_of(vk, typing).filter(|_| !alt) {
            if down && let Ok(mut q) = KEYS.try_lock() && admit(&q, repeat) {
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
}

struct Entry {
    name: String,
    hash: u64,
    size: f32,
    path: Vec<String>,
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
const PARTNER_SET: usize = 800;
const PARTNER_CLEAR: usize = 801;

const SUB: usize = 900;
const TOP: usize = 13;

const SECTIONS: [(&str, &str, &[usize]); 57] = [
    ("Player", "Invincible, damage proofs, stamina, focus, fast run, strength, no ragdoll, noclip, fly, heal, armor, super jump, fast swim, invisible, opacity, explosive melee, low gravity", &[26, SUB + 38, 28, TOGGLE + 3, TOGGLE + 32, crate::trainerq::RUN_SPEED, TOGGLE + 38, TOGGLE + 1, TOGGLE + 23, TOGGLE + 39, 43, 29, 51, TOGGLE + 16, crate::playerx::SUPER_JUMP, crate::playerx::FAST_SWIM, crate::trainerq::SWIM_SPEED, crate::playerx::INVISIBLE, crate::playerx::ALPHA, crate::playerx::MELEE_BLAST, crate::playerx::MOON, crate::trainerx::FORCE_FIELD, crate::trainerx::KILL_ME, crate::trainerfx::RAGDOLL, SUB + 46, SUB + 47]),
    ("Weapons", "Give all weapons, infinite ammo, no reload, bullets, weapons anywhere, damage multiplier, one-shot kill, rapid fire, delete gun, no recoil", &[49, crate::trainerz::AMMO, 27, TOGGLE, SUB + 13, SUB + 44, TOGGLE + 24, crate::combat::DAMAGE, crate::combat::ONE_SHOT, crate::combat::RAPID, crate::combat::DELETE, crate::combat::NO_RECOIL, crate::weaponmods::TINT, crate::weaponmods::LIGHT, crate::weaponmods::PART, crate::weaponmods::PART_TOGGLE, crate::trainerx::LOADOUT_SLOT, crate::trainerx::LOADOUT_SAVE, crate::trainerx::LOADOUT_LOAD, crate::trainerx::AIRSTRIKE, SUB + ATTACHMENTS]),
    ("Vehicles", "My vehicles, tuning, looks, controls; spawn, bring, lock, remove; saved vehicles", &[SUB + 14, SUB + 15, SUB + 16, SUB + 25, SUB + 17, 2, crate::trainerz::SPAWN_INSIDE, crate::trainerz::SPAWN_UPGRADED, crate::trainerz::SPAWN_REPLACE, 10, 3, 40, 4, 11, crate::race::ID, crate::vehx::SLOT, crate::vehx::SAVE, crate::vehx::LOAD, SUB + 54, crate::vehx::CALLBACK]),
    ("Character & body", "Switch character, play as someone else, phone off, your clothes, body", &[76, 77, PARTNER_SET, PARTNER_CLEAR, crate::phone::PHONE_OFF, SUB + 18, SUB + 19, SUB + 20, SUB + 26, SUB + 37]),
    ("People", "Spawn people and enemies, copy someone, saved people, bodyguards (formation, weapons), nearby", &[SUB + 27, 64, 45, 46, 44, 88, 89, 63, 47, 66, crate::guardx::IDS[0], crate::guardx::IDS[1], crate::guardx::IDS[2], crate::guardx::IDS[3], crate::guardx::IDS[4], crate::guardx::IDS[5], 48, 61, 54]),
    ("World", "ESP, weather, time, slow motion, traffic and people, riot, anyone can die, spawn props, wind, blackout, calm water", &[55, 56, 41, TOGGLE + 22, 31, crate::trainerq::CLOCK_FWD, crate::trainerq::CLOCK_BACK, TOGGLE + 15, crate::worldx::TIME_LOCK, TOGGLE + 14, SUB + 21, SUB + 22, TOGGLE + 40, TOGGLE + 41, SUB + 43, crate::worldx::WIND, crate::worldx::WIND_DIR, crate::worldx::BLACKOUT, crate::worldx::WAVES, crate::trainerx::TIME_SCALE, crate::trainerx::SNOW, crate::trainerx::LIGHTNING, crate::trainerfx::TIMECYCLE, crate::trainerfx::POSTFX, crate::trainerfx::WAVE, crate::racers::IDS[0], crate::racers::IDS[1], crate::racers::IDS[2], crate::racers::IDS[3], crate::racers::IDS[4]]),
    ("Police", "Wanted level, heat, suspect stars", &[23, 24, 87, crate::trainerz::WANTED_HOLD, 25, TOGGLE + 9, TOGGLE + 17, 52, TOGGLE + 26]),
    ("Teleport", "Waypoint, mission objective, nuke, forward, up, 10 saved positions, landmarks, typed coordinates", &[9, 53, 74, 5, 6, 7, SUB + 45, SUB + 53, crate::teleports::TYPE, crate::trainerx::INTO_NEAREST, crate::trainerz::LAST_CAR, crate::tpx::SKY, crate::tpx::SKY_CAR, crate::tpx::WAYPOINT_CAR, crate::tpx::NEAREST, crate::tpx::MAP, crate::tpx::MAP_KEY, crate::tpx::LUA, crate::tpx::LUA_KEY]),
    ("Money & Jason & Lucia", "Money; relationship status; Jason's and Lucia's criminal profile", &[SUB + 23, 50, 65, 79]),
    ("Story", "Skip checkpoint, pass mission, auto-skip on fail, skip cutscenes, reveal map, max skills, block saves", &[62, crate::storyx::PASS, TOGGLE + 28, TOGGLE + 27, crate::storyx::MAP, crate::storyx::SKILLS, crate::storyx::BLOCK_SAVES, crate::storyx::FREEROAM, SUB + 42]),
    ("Camera & GUI", "First person, free camera, hide HUD, hide prompts, see-through me, no black bars, vignette off or a colour", &[8, TOGGLE + 29, TOGGLE + 35, TOGGLE + 36, TOGGLE + crate::toggles::HIDE_PROMPTS, TOGGLE + 33, TOGGLE + 42, TOGGLE + 43, crate::hud::COORDS, crate::camerafov::FOV, crate::camerafov::SHAKE]),
    ("Menu", "Menu position, language, keys, plugins, reset everything, unload worldsmith", &[42, 98, SUB + 24, crate::trainerz::BINDS_ROW, crate::trainerq::MACROS_ROW, SUB + 56, SUB + 52, crate::trainerq::PANIC, 80, 91]),
    ("Director", "Place people, props, buildings and vehicles; move, rotate, freeze; actions, scenes, poses; free camera; save / load", &DIRECTOR),
    ("Bullets", "Fire bullets, explosive bullets", &[TOGGLE + 37, TOGGLE + 10]),
    ("My vehicles", "Your own cars: bring, claim, call, copy, remove, tracker, autopilot", &[71, crate::vehx::CALLBACK, 22, 34, 20, 21, 32, 72]),
    ("Vehicle tuning", "Repair, flip, max out, boost, refuel, fuel, invincible, auto-repair, nitrous, drift, seat belt, drive on water, horn boost", &[30, 36, 33, 37, 38, TOGGLE + 21, TOGGLE + 11, TOGGLE + 12, TOGGLE + 7, crate::vehx::DRIFT, crate::vehx::BELT, crate::vehx::WATER, crate::vehx::HORN, crate::trainerx::AUTO_FLIP, crate::trainerz::CRUISE, crate::trainerx::STOP_CAR, crate::trainerx::CAR_HOP, crate::trainerfx::VEH_GUNS, crate::trainerfx::VEH_GUN_WEAPON]),
    ("Vehicle looks", "Clean or filthy, random looks, paint, rainbow paint, finish, unique looks, variants, dirt colour", &[TOGGLE + 13, 39, 19, 14, crate::vehx::RAINBOW, 15, 18, 16, 17, 12, crate::vehlooks::IDS[0], crate::vehlooks::IDS[1], crate::vehlooks::IDS[2], crate::vehlooks::IDS[3], crate::vehlooks::IDS[4]]),
    ("Controls", "Engine, lights, doors, hazard lights, speedometer", &[67, 68, 69, 70, crate::trainerz::SEAT, crate::trainerz::DOOR, crate::trainerz::DOOR_GO, crate::trainerx::WINDOWS, crate::trainerfx::RADIO, crate::trainerfx::RADIO_SKIP, TOGGLE + 31, crate::trainerz::SPEED_UNITS]),
    ("Playable characters", "Play as Vicki, Mandy, or back to yourself; phone off", &[81, 82, 78, crate::phone::PHONE_OFF]),
    ("Clothes", "Take off / put back; outfit next, remove piece, put piece back", &[60, 90, 57, 58, 59, 144, SUB + 55]),
    ("Body", "Chest and butt jiggle, muscle, weight, body type, apply", &[83, 84, 95, 94, 96, 97]),
    ("Traffic", "Remove people, remove traffic, aggressive, kill near, clear area", &[TOGGLE + 5, TOGGLE + 6, TOGGLE + 34, 73, 75]),
    ("Spawn", "Props and buildings", &[0, 1]),
    ("Money", "Cash, bank, wallet & bank status, no wallet limit, empty the bank", &[85, 13, TOGGLE + 30, 35, 86]),
    ("Keys", "Rebind the menu keys", &[92, 93, 99]),
    ("Handling", "Mass, drive force, top speed, brakes, grip, suspension of the car you are in; reset to stock; engine power, top speed boost, speed limit, gravity, top gear, livery, gearbox info", &[150, 151, 152, 153, 154, 155, 156, 157, 158, 159, crate::vehtune::IDS[0], crate::vehtune::IDS[1], crate::vehtune::IDS[2], crate::vehtune::IDS[3], crate::vehtune::IDS[4], crate::vehtune::IDS[5], crate::vehtune::IDS[6], crate::vehtune::IDS[7], crate::vehtune::IDS[8]]),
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
    ("Random events", "Start the game's random events on demand: street race challenger, chases, crashes, ambushes, encounters; stop", &crate::events::IDS),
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
    // plugin.rs: section 52, listed in Menu
    ("Plugins", "Plugin DLLs loaded from the plugins folder and their versions", &crate::plugin::IDS),
    // trainerq.rs: section 53, listed in Teleport
    ("Named positions", "Places you saved by name: go there (with your car), save where you stand; /pos save, go, rename, del, list", &crate::trainerq::POS_IDS),
    // trainerq.rs: section 54, listed in Vehicles
    ("Favourite vehicles", "Cars you keep with their paint, parts and plate: spawn one, add the car you are in; /fav add, spawn, del, list", &crate::trainerq::FAV_IDS),
    // trainerp.rs: section 55, listed in Clothes
    ("Named outfits", "Clothes you saved by name, kept per character: wear one, save what you wear; /outfit save, load, rename, del, list", &crate::trainerp::OUTFIT_IDS),
    // trainerp.rs: section 56, listed in Menu
    ("Settings profiles", "Vehicle switches, speedometer, HUD, spawn options, speeds, field of view and key bindings saved by name; body, god mode, saves, language and plugins stay out", &crate::trainerp::PROFILE_IDS),
];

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
    SECTIONS.iter().position(|x| x.2.contains(&(SUB + k)))
}

fn chain(k: usize) -> Vec<usize> {
    let mut v = vec![k];
    while let Some(p) = parent(v[0]) {
        v.insert(0, p);
    }
    v
}

fn item_row(i: usize) -> Row {
    // Only SUB..SUB + SECTIONS.len() are sections; the module ids above (actions 2000, moves 2700,
    // height 2900, robbery 3200, combat 3600, extras 4000..4400 incl. playerx 4240, vehx 4260, guardx 4280, phone 4290, trainerz 4400, trainerq 4440, trainerp 4600, dances 5000, events 6000) are actions.
    if (SUB..SUB + SECTIONS.len()).contains(&i) { Row::Section(i - SUB) } else { Row::Action(i) }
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
    "Props", "Buildings", "Spawn a vehicle", "Bring nearest vehicle", "Remove last spawn", "50 m forward", "20 m up", "Saved positions", "Mouse & keyboard", "To map waypoint", "Get in last spawned vehicle", "Remove spawned vehicles", "Dirt colour", "Give cash (fill wallet)", "Paint (next colour)", "Paint finish (next)", "Respawn as next variant", "Respawn with next upgrade", "Unique look (next)", "Randomize looks", "Copy an owned car to a free garage", "Remove an owned car", "Make this vehicle mine", "Clear wanted level and heat", "Wanted level +1", "Never wanted",
    "Invincible (god mode)", "Infinite ammo", "Infinite stamina", "Heal", "Fix vehicle", "Time of day",
    "Remove tracker", "Max out upgrades", "Call a vehicle from a garage", "Fill the bank",
    "Flip upright", "Boost forward", "Refuel", "Make vehicle filthy",
    "Lock", "Weather", "Menu position", "Fly speed",
    "Spawn person", "Person", "Count", "Bodyguards", "Dismiss bodyguards", "Give weapons",
    "Relationship status", "Armor", "Suspect stars", "To mission objective", "Nearby people", "ESP", "ESP range",
    "Outfit: next", "Clothes: remove next piece", "Clothes: put back",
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
    cats: [Vec<Entry>; 4],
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
}

static MENU: Mutex<Menu> = Mutex::new(Menu {
    open: false,
    at: None,
    path: Vec::new(),
    sel: Vec::new(),
    rows: Vec::new(),
    cats: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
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
    m.cats[0] = load("names.txt", Kind::Prop, |n, s| no_parts(n) && s > 0.05);
    m.cats[1] = load("names2.txt", Kind::Building, |n, s| no_parts(n) && s > 0.5);
    m.cats[2] = load("vehicles.txt", Kind::Vehicle, |_, _| true);
    m.cats[3] = people();
    log!("menu: {} props, {} buildings, {} vehicles, {} people", m.cats[0].len(), m.cats[1].len(), m.cats[2].len(), m.cats[3].len());
}

const PEOPLE_GROUPS: [(&str, &str); 6] = [("cs_", "Story characters"), ("s_", "Service people"), ("a_", "Ambient"), ("g_", "Gangs"), ("cr", "Animals"), ("", "Other")];

fn people() -> Vec<Entry> {
    let mut v: Vec<(usize, Entry)> = crate::people::models()
        .iter()
        .map(|(k, n)| {
            let (gi, rest, name) = if n == "?" {
                (PEOPLE_GROUPS.len(), format!("{k:016x}"), format!("{k:016x}"))
            } else {
                let gi = PEOPLE_GROUPS.iter().position(|g| n.starts_with(g.0)).unwrap_or(PEOPLE_GROUPS.len() - 1);
                (gi, n[PEOPLE_GROUPS[gi].0.len()..].to_string(), n.clone())
            };
            let letter = rest.split('_').find(|t| t.len() > 1).and_then(|t| t.chars().next()).unwrap_or('?').to_ascii_uppercase().to_string();
            (gi, Entry { path: vec![group_label(PEOPLE_GROUPS.get(gi).map_or("Unnamed", |g| g.1)), letter, name.clone()], name, hash: *k, size: 0.0 })
        })
        .collect();
    v.sort_by(|a, b| (a.0, &a.1.path).cmp(&(b.0, &b.1.path)));
    v.into_iter().map(|x| x.1).collect()
}

const MONEY: usize = 23;
static MONEY_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn rebuild(m: &mut Menu) {
    m.index = build_index(m);
    if m.section == Some(MONEY) {
        MONEY_DIRTY.store(true, Ordering::Relaxed);
    }
    if let Some(w) = m.pick {
        m.rows = (0..5).map(|k| Row::Pick(w, k)).collect();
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
    if let Some((_, l)) = &m.cars {
        m.rows = (0..l.len()).map(Row::Car).collect();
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
    m.rows = groups.into_iter().map(|(t, n, i)| if n == 1 { Row::Leaf(i) } else { Row::Group(t, n) }).chain(leaves.into_iter().map(Row::Leaf)).collect();
}

/// Path components that name a group (vehicle class, people group, "Other") are translated; model names stay as they are.
fn group_label(t: &str) -> String {
    VEHICLE_CLASSES.iter().map(|c| c.1).chain(["Other"]).chain(PEOPLE_GROUPS.iter().map(|g| g.1)).find(|c| c == &t).map_or_else(|| t.to_string(), |c| tr(c).to_string())
}

fn row_label(m: &Menu, r: &Row) -> String {
    match r {
        Row::Group(t, n) => format!("{}  \u{25b8}  ({n})", group_label(t)),
        Row::Leaf(i) => m.at.and_then(|k| m.cats[k as usize].get(*i)).map_or(String::new(), |e| {
            if m.at == Some(Kind::Vehicle) && crate::spawn::has_unique_variants(e.hash) { format!("{}  +", e.name) } else { e.name.clone() }
        }),
        Row::Var(0) => tr("Default (traffic look)").into(),
        Row::Var(k) => m.var.as_ref().and_then(|v| v.1.get(k - 1)).map_or(String::new(), |v| v.0.trim_start_matches("decal: ").trim_start_matches("paint: ").replace('_', " ")),
        Row::VarGroup(g, n) => format!("{}  \u{25b8}  ({n})", tr(g)),
        Row::Section(k) => format!("{}  \u{25b8}", tr(SECTIONS[*k].0)),
        Row::Search => tr("Search").into(),
        Row::Slot(k) => crate::positions::label(*k),
        Row::Saved(k) => crate::people::saved_label(*k),
        Row::Car(k) => m.cars.as_ref().and_then(|c| c.1.get(*k)).map_or(String::new(), |c| c.1.clone()),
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
            25 => format!("{}: {}", tr(ROOT[25]), if crate::wanted::NEVER.load(std::sync::atomic::Ordering::Relaxed) { "on" } else { "off" }),
            26..=28 => {
                let f = [&crate::player::GOD, &crate::player::AMMO, &crate::player::STAMINA][*i - 26];
                format!("{}: {}", tr(ROOT[*i]), if f.load(std::sync::atomic::Ordering::Relaxed) { "on" } else { "off" })
            }
            h @ 150..=159 => crate::handling::label(h),
            t @ (105 | 106) => crate::toggles::level_label(t - 105),
            143 => crate::toggles::vignette_label(),
            crate::race::ID => crate::race::label(),
            144 => format!("{}: {}", tr("Add lower detail"), if crate::outfit::lower_add() { "on" } else { "off" }),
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
            t @ crate::events::BASE..crate::events::END => crate::events::label(t),
            t @ crate::plugin::BASE..crate::plugin::END => crate::plugin::label(t),
            t @ crate::bodyscale::ACTIONS..crate::bodyscale::RESET => crate::bodyscale::label(t),
            crate::bodyscale::RESET => tr("Reset body sizes").into(),
            t @ crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => crate::bodyscale::face_label(t),
            crate::bodyscale::FACE_RESET => tr("Reset face").into(),
            t if t == crate::bodyscale::CLIP[2] => "Restore all worn pieces".into(),
            t if crate::bodyscale::CLIP.contains(&t) => crate::bodyscale::clip_label(t),
            t if crate::bodyscale::SKIN.contains(&t) => crate::bodyscale::skin_label(t),
            k @ TOGGLE.. => format!("{}: {}", tr(crate::toggles::NAMES[k - TOGGLE]), if crate::toggles::is_on(k - TOGGLE) { "on" } else { "off" }),
            40 => if HERE.lock().unwrap().locked { tr("Unlock car") } else { tr("Lock car") }.into(),
            41 => format!("{}: {}", tr(ROOT[41]), tr(crate::toggles::WEATHERS[crate::toggles::WEATHER.load(Ordering::Relaxed) as usize % crate::toggles::WEATHERS.len()].0)),
            43 => crate::toggles::fly_label(),
            31 => format!("{}: {}", tr(ROOT[31]), time_label()),
            12 => format!("{}: {}", tr(ROOT[12]), tr(DIRTS.get(DIRT.load(Ordering::Relaxed).wrapping_sub(1)).map_or("game", |d| d.0))),
            90 => tr("Put your clothes back on").into(),
            8 => crate::larp::mnk_label(),
            83 => crate::jiggle::label(0),
            84 => crate::jiggle::label(1),
            94..=96 => crate::body::label(*i - 94),
            92 => format!("{}: {}", tr(ROOT[92]), key_name(KEY_OPEN.load(Ordering::Relaxed))),
            93 => format!("{}: {}", tr(ROOT[93]), key_name(KEY_ACT.load(Ordering::Relaxed))),
            99 => format!("{}: {}", tr(ROOT[99]), crate::hotkey::pad_label(crate::hotkey::pad_choice())),
            85 => match crate::wallet::BALANCES.lock().unwrap().as_str() {
                "" => format!("{}: {}", tr(ROOT[85]), tr("reading...")),
                b => format!("{}: {b}", tr(ROOT[85])),
            },
            68 => crate::car::lights_label(),
            72 => format!("{}: {}", tr(ROOT[72]), if crate::car::AUTOPILOT.load(Ordering::Relaxed) { "on" } else { "off" }),
            70 => format!("{}: {}", tr(ROOT[70]), if crate::car::HAZARDS.load(Ordering::Relaxed) { "on" } else { "off" }),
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
            60 => format!("{}: {}", tr(ROOT[60]), if crate::outfit::active() { "on" } else { "off" }),
            61 => format!("{}: {}", tr(ROOT[61]), if crate::outfit::guards_bare() { "on" } else { "off" }),
            56 => crate::esp::range_label(),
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
    let Some(model) = crate::spawn::model_by_hash(g, hash) else { return tr("{name}: not in this build").replacen("{name}", name, 1) };
    let ahead = match kind {
        Kind::Prop => 1.5 + size / 2.0,
        Kind::Building => 6.0 + size / 2.0,
        Kind::Vehicle | Kind::Person => 2.5 + size / 2.0,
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
            return tr("spawned {name} (drivable)").replacen("{name}", name, 1);
        }
    }
    let dir = if kind == Kind::Vehicle { [-f[1], f[0]] } else { [-f[0], -f[1]] };
    match crate::spawn::spawn_centered(g, model, centre, p[2] - 1.0, dir) {
        Some(o) => {
            crate::props::remember(o);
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
        h @ 150..=159 => crate::handling::step(g, h, true),
        t @ (105 | 106) => crate::toggles::cycle_level(t - 105),
        143 => crate::toggles::step_vignette(true),
        crate::race::ID => format!("{} {}", tr("Race: accept any car"), if crate::race::toggle() { tr("on") } else { tr("off") }),
        144 => format!("{} {}", tr("Add lower detail"), if crate::toggles::toggle(crate::toggles::NO_LOWER) { tr("off") } else { tr("on") }),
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
        t @ crate::events::BASE..crate::events::END => crate::events::activate(g, t),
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
        43 => crate::toggles::cycle_fly(),
        8 => crate::larp::toggle_mnk(),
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
        56 => crate::esp::cycle_range(),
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

// Time of day, hour by hour: TIME 0 = not set yet (the game's), k = hour k - 1.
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
        150..=158 => Some((None, 1)),
        43 => at(toggles::FLY_SPEED.load(Ordering::Relaxed) as usize, toggles::FLY.len()),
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
        t @ crate::events::BASE..crate::events::END => crate::events::slider(t),
        41 => at(toggles::WEATHER.load(Ordering::Relaxed) as usize, toggles::WEATHERS.len()),
        55 => at(esp::MODE.load(Ordering::Relaxed), esp::MODES.len()),
        56 => at(esp::RANGE.load(Ordering::Relaxed), 4),
        46 => at(people::COUNT.load(Ordering::Relaxed), people::COUNTS.len()),
        66 => at(people::GUARD_COUNT.load(Ordering::Relaxed), people::GUARD_SIZES.len()),
        83 | 84 => at(jiggle::LEVEL[i - 83].load(Ordering::Relaxed), jiggle::LEVELS[i - 83]),
        94..=96 => Some(crate::body::slider(i - 94)),
        42 => at(CORNER.load(Ordering::Relaxed), CORNERS.len()),
        98 => Some((Some(crate::lang::slider().0), crate::lang::slider().1)),
        99 => at(crate::hotkey::pad_choice(), crate::hotkey::PAD_CHOICES.len()),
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
        h @ 150..=158 => crate::handling::step(g, h, false),
        43 => toggles::prev_fly(),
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
        t @ crate::events::BASE..crate::events::END => crate::events::step(t, false),
        t if t == crate::bodyscale::CLIP[2] => crate::outfit::restore_all(g),
        t if crate::bodyscale::CLIP.contains(&t) => crate::bodyscale::clip_step(t, false),
        41 => toggles::prev_weather(),
        55 => esp::prev(),
        56 => esp::prev_range(),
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

fn teleport_xy(g: &Game, ped: u64, x: f32, y: f32, what: &str) -> String {
    let z = crate::spawn::ground_z(g, x, y, 1000.0).unwrap_or(100.0);
    let (e, car) = carried(g, ped);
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
    crate::outfit::note_player(g);
    crate::perf::time(&crate::perf::SECTIONS[crate::perf::S_BODY], || crate::bodyscale::tick(g));
    crate::perf::time(&crate::perf::SECTIONS[crate::perf::S_HEIGHT], || crate::height::tick(g));
    crate::race::tick();
    refresh_here(g);
    watch(g);
    {
        static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let down = crate::pressed(KEY_ACT.load(Ordering::Relaxed));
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
    // every press waiting, not one a tick: a tick is 60 to 100 ms and longer while a section
    // waits on the game, so taking one let presses wait behind each other for seconds
    for _ in 0..MAX_PRESSES {
        if !press_tick(g, now) {
            wake(false);
            return;
        }
        if !key_waiting() {
            break;
        }
    }
    if MONEY_DIRTY.swap(false, Ordering::Relaxed) {
        crate::wallet::refresh(g);
    }
    wake(MENU.lock().unwrap().open);
}

/// Most presses one worker tick takes (each may run a job).
const MAX_PRESSES: usize = 8;

/// The worker between its ticks (lib.rs naps): takes the presses waiting in the open menu at
/// once instead of at the next tick, without running the rest of the tick.
pub fn keys_between(g: &Game) {
    let mut took = false;
    for _ in 0..MAX_PRESSES {
        if !key_waiting() {
            break;
        }
        let keys = MENU.lock().unwrap().keys;
        if !press_tick(g, keys) {
            break;
        }
        took = true;
    }
    if took {
        wake(MENU.lock().unwrap().open);
    }
}

/// Takes one waiting press (and the open key's edge); false when the menu is closed.
fn press_tick(g: &Game, now: [bool; 6]) -> bool {
    let press = KEYS.lock().unwrap().pop_front();
    let mut job: Option<Box<dyn FnOnce() -> String>> = None;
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
            return false;
        }
        if m.search.is_some() {
            job = search_key(g, &mut m, press);
        } else {
            let n = m.rows.len().max(1);
            let level = m.sel.len() - 1;
            if edge[1] { m.sel[level] = (m.sel[level] + n - 1) % n }
            if edge[2] { m.sel[level] = (m.sel[level] + 1) % n }
            if let Some(Key::Jump(d)) = press { m.sel[level] = jump(m.sel[level], n, d) }
            if press == Some(Key::Tab) { start_search(&mut m) }
            let on_slider = match m.rows.get(m.sel[level]) {
                Some(&Row::Action(i)) if m.at.is_none() && slider(i).is_some() => Some(i),
                _ => None,
            };
            if edge[2 + 1] && let Some(i) = on_slider {
                let g = *g;
                job = Some(Box::new(move || slide_back(&g, i)));
            } else if (edge[2 + 1] || back_key) && level > 0 {
                m.sel.pop();
                if m.pick.take().is_some() || m.cars.take().is_some() || std::mem::take(&mut m.slots) || std::mem::take(&mut m.saved) {
                } else if m.var_group.take().is_some() {
                } else if m.var.take().is_none() && m.path.pop().is_none() && m.at.take().is_none() {
                    m.section = m.section.and_then(parent);
                }
                rebuild(&mut m);
            }
            if (edge[4] || edge[5]) && let Some(r) = m.rows.get(m.sel[level]).cloned() {
                job = activate(g, &mut m, r, edge[4]);
            }
        }
    }
    if let Some(job) = job {
        MENU.lock().unwrap().status = tr("working...").into();
        let s = job();
        log!("menu: {s}");
        MENU.lock().unwrap().status = s;
    }
    true
}

fn start_search(m: &mut Menu) {
    m.search = Some(Search { text: String::new(), hits: Vec::new(), sel: 0 });
    TYPING.store(true, Ordering::Relaxed);
}

fn end_search(m: &mut Menu) {
    m.search = None;
    TYPING.store(false, Ordering::Relaxed);
}

fn set_search(m: &mut Menu, text: String) {
    let hits = search_hits(m.index.iter().map(|f| (f.hay.as_str(), f.sec.as_str())), &text);
    m.search = Some(Search { text, hits, sel: 0 });
}

fn go_to(m: &mut Menu, section: Option<usize>, row: Row) {
    (m.at, m.var, m.var_group, m.cars, m.pick, m.slots, m.saved) = (None, None, None, None, None, false, false);
    m.path.clear();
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
        m.section = Some(k);
        rebuild(m);
        m.sel.push(0);
    }
    select(m, &row);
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
            let opens = matches!(row, Row::Section(_) | Row::Action(0..=2 | 7 | 45 | 20 | 21 | 34 | 50 | 65 | 79 | 89));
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
    match row {
        Row::Search => start_search(m),
        Row::Action(crate::teleports::TYPE) => {
            start_search(m);
            set_search(m, "tp ".into());
        }
        Row::Action(i) if i < 3 || i == 45 => {
            let i = if i == 45 { 3 } else { i };
            if i == 2 {
                crate::spawn::appearance(g);
            }
            m.at = Some([Kind::Prop, Kind::Building, Kind::Vehicle, Kind::Person][i]);
            m.path.clear();
            m.sel.push(0);
            rebuild(m);
        }
        Row::Section(k) => {
            m.section = Some(k);
            m.sel.push(0);
            rebuild(m);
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
            if kind == Kind::Person {
                m.status = crate::people::choose(hash, &name);
                return None;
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
        Row::Car(k) => {
            if let Some((what, l)) = m.cars.take()
                && let Some((root, label)) = l.get(k).cloned()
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
        m.at.is_none() && m.section.is_none() && m.pick.is_none() && !m.slots && !m.saved && m.cars.is_none() && m.var.is_none() && m.search.is_none()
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
            t @ crate::events::BASE..crate::events::END => crate::events::help(t),
            t @ crate::plugin::BASE..crate::plugin::END => crate::plugin::help(t),
            crate::bodyscale::ACTIONS..crate::bodyscale::RESET => "Left / Right: size of this part, saved for this character",
            crate::bodyscale::RESET => "Sets every part back to the game's size",
            crate::bodyscale::FACE_BASE..crate::bodyscale::FACE_RESET => "Left / Right: size of this face feature, saved for this character",
            crate::bodyscale::FACE_RESET => "Sets every face feature back to the game's",
            t if t == crate::bodyscale::CLIP[2] => "Puts back every piece you wore before the hide test",
            t if crate::bodyscale::CLIP.contains(&t) => "Left / Right: shrinks one bone pair to 0.5 to find what clips (temporary)",
            t if crate::bodyscale::SKIN.contains(&t) => crate::bodyscale::skin_help(t),
            crate::race::ID => "Race vehicle menu: every car is accepted, whatever its rating (rental-only races stay rental-only)",
            144 => "Clothes off also adds Lucia's lower detail to bodies without one (only added, never replaces; put back removes it)",
            t if t == TOGGLE + crate::toggles::HIDE_PROMPTS => "No banner while you play: the F6 offers (unlock, flip upright, clear wanted, tracker) stay off",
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
            56 => "How far ESP looks: Left / Right",
            30 => "Repairs the car you are in or next to",
            36 => "Puts the car back on its wheels",
            37 => "A big push forward",
            38 => "Fills the tank",
            39 => "Every dirt layer maxed: dirt, mud, inside, wet",
            40 => "Locks or unlocks the car you are in or next to",
            41 => "Left / Right: weather, held and saved, snow included; Game hands it back",
            42 => "Where the menu sits on screen: Left / Right",
            80 => "Every toggle off, picks to defaults, Natural reputation, guards gone; saved positions and cars stay",
            43 => "Noclip and fly speed: Left / Right",
            83 => "Chest soft-body motion of adult bodies (everyone): Left / Right",
            84 => "Butt soft-body motion of adult bodies (everyone); above Game also more side to side: Left / Right",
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
            49 => "A full set of guns, ammo full",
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
            98 => "Menu language: Left / Right (saved). Translations are made by players: see the project page",
            89 => "10 slots: Enter spawns a saved person (empty: saves the closest); Right saves over it",
            _ => "",
        },
        Row::Search => "Enter, or Tab on any page: type to find any row",
        Row::Slot(_) => "Enter: go there (empty: save here); Right: save here over it (your car comes along)",
        Row::Saved(_) => "Enter: spawn this person 3 m ahead (empty: save the closest); Right: save the closest over it",
        Row::Pick(_, 0) => "The game decides again: what it had is put back",
        Row::Pick(..) => "Forced now and put back whenever it drifts (saved)",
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
}

fn row_view(l: String) -> (String, Tail) {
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

fn render(client_h: i32) -> Option<(i32, i32, Arc<Vec<u32>>)> {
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
                _ => {
                    let (l, t) = row_view(row_label(&m, r));
                    (is_sel, l, t, glow(r))
                }
            };
            if let Some(s) = &m.search
                && let Some(p) = crate::teleports::parse_coords(&s.text)
            {
                let lines = vec![(false, s.text.clone(), Tail::Field(true), false), (true, format!("{} {:.1}, {:.1}, {:.1}", tr("Teleport to"), p[0], p[1], p[2]), Tail::None, false)];
                (tr("Search").to_string(), lines, 0, 1, 0, ROWS - 1, m.status.clone(), tr("Enter: go to these coordinates (with your car)"), 0)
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
                let hint = s.hits.get(s.sel).and_then(|&h| m.index.get(h)).map_or("", |f| help(&m, &f.row));
                let hint = if s.text.is_empty() { tr("Type a few letters: wanted, god, car, teleport, cash") } else if s.text.starts_with("tp ") { tr("Type x y z, e.g. tp 100 -250.5 30") } else { hint };
                (tr("Search").to_string(), lines, s.sel, s.hits.len(), first, win, m.status.clone(), hint, 0)
            } else {
                let sel = *m.sel.last().unwrap_or(&0);
                let first = sel.saturating_sub(ROWS / 2).min(m.rows.len().saturating_sub(ROWS));
                let lines: Vec<(bool, String, Tail, bool)> = m.rows.iter().enumerate().skip(first).take(ROWS).map(|(i, r)| line(r, i == sel)).collect();
                let title = match (m.at, m.section) {
                    _ if m.slots => tr(ROOT[7]).to_string(),
                    _ if m.saved => tr(ROOT[89]).to_string(),
                    _ if m.pick.is_some() => match m.pick.unwrap_or(0) % 3 { 0 => tr(ROOT[50]).to_string(), w => format!("{}: {}", tr("Criminal status"), ["Jason", "Lucia"][w - 1]) },
                    (Some(k), _) => std::iter::once(tr(ROOT[k as usize]).to_string()).chain(m.path.iter().map(|p| group_label(p))).collect::<Vec<_>>().join("  /  "),
                    (None, Some(k)) => chain(k).iter().map(|&j| tr(SECTIONS[j].0)).collect::<Vec<_>>().join("  /  "),
                    _ => tr("Main menu").to_string(),
                };
                let hint = m.rows.get(sel).map_or("", |r| help(&m, r));
                let keys = if matches!(m.rows.get(sel), Some(&Row::Action(i)) if m.at.is_none() && slider(i).is_some()) { 2 } else { 1 };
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
        // The same picture is handed back shared, not copied: at 4K the menu is about 1.5 million
        // pixels, and the copy plus `upload` comparing it with the last one pixel by pixel cost
        // about 2 ms a frame; `upload` now sees the same Arc and stops at once.
        static FRAME: Mutex<Option<(String, (i32, i32, Arc<Vec<u32>>))>> = Mutex::new(None);
        if let Some((k, f)) = FRAME.lock().unwrap().as_ref()
            && *k == key
        {
            return Some(f.clone());
        }
        let out = paint_menu(client_h, title, lines, sel, total, first, win, hint, foot_keys, toast).map(|(w, h, px)| (w, h, Arc::new(px)));
        *FRAME.lock().unwrap() = out.clone().map(|f| (key, f));
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_menu(client_h: i32, title: String, lines: Vec<(bool, String, Tail, bool)>, sel: usize, total: usize, first: usize, win: usize, hint: &'static str, foot_keys: i32, toast: Option<String>) -> Option<(i32, i32, Vec<u32>)> {
    unsafe {

        let k = (client_h as f32 / 1080.0).clamp(0.7, 2.5);
        let s = |v: i32| (v as f32 * k).round() as i32;
        let pw = s(440);
        let (head, bar, rh, foot, gap, toast_h) = (banner_height(pw).unwrap_or(s(96)), s(36), s(38), s(34), s(10), s(46));
        // a line break starts a new line (the first run tip has three)
        let wrap_lines = |t: &str, per: usize| t.split('\n').map(|l| l.chars().count().max(1).div_ceil(per)).sum::<usize>();
        let hint_h = if hint.is_empty() { 0 } else { s(12) + s(20) * wrap_lines(hint, 54) as i32 };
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
            wrap_text(hint, rect(pad, head + bar + list_h + s(6), w - pad, head + bar + rows_h), 0xc4b8d4, f_foot);
        }
        let close = key_name(KEY_OPEN.load(Ordering::Relaxed));
        let keys = match foot_keys {
            1 | 2 if crate::padmenu::active() => format!("\u{2191}\u{2193} {}   \u{2190}\u{2192} {}   A {}   B {}   Y {}   RB + \u{2190} {}", tr("Move"), tr("Change"), tr("Select"), tr("Back"), tr("Search"), tr("Close")),
            2 => format!("\u{2191}\u{2193} {}   \u{2190}\u{2192} {}   Bksp {}   Tab {}   {close} {}", tr("Move"), tr("Change"), tr("Back"), tr("Search"), tr("Close")),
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
        let (w, h) = (s(if keys { 470 } else { 380 }), s(52));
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
        let hud_only = !open && banner.is_none() && gauge.is_none();
        let chat = !open && crate::chat::visible();
        let frame = if open {
            render(client_h)
        } else if chat {
            crate::chat::render(client_h).map(|(w, hh, px)| (w, hh, Arc::new(px)))
        } else if let Some((t, keys)) = banner {
            render_prompt(client_h, &t, keys)
        } else {
            gauge.and_then(|(v, top)| render_gauge(client_h, v, top)).or_else(|| crate::hud::render(client_h)).map(|(w, hh, px)| (w, hh, Arc::new(px)))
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
        let c = if chat { 2 } else if gauge.is_some() { 3 } else if hud_only { 0 } else { c };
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

pub fn snapshot(name: &str, client_h: i32) -> String {
    let Some((w, h, px)) = render(client_h) else { return "render failed".into() };
    let mut rgb = Vec::with_capacity(px.len() * 3);
    for &p in px.iter() {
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
    open || crate::plugin::overlay_visible() || crate::chat::visible() || closed_banner().is_some() || crate::toggles::gauge().is_some() || crate::hud::on()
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
    use super::*;

    /// A key held 2 s with the keyboard repeating 30 times a second, taken by a worker ticking
    /// every `tick` seconds: how long the menu keeps stepping after the key is let go.
    fn after_release(drain_all: bool, coalesce: bool, tick: f64) -> f64 {
        let mut q: std::collections::VecDeque<Key> = std::collections::VecDeque::new();
        let (mut t, mut last_step) = (0.0f64, 0.0f64);
        let mut next_key = 0.0;
        let mut next_tick = 0.0;
        while t < 30.0 {
            if t >= next_key && t < 2.0 {
                let repeat = next_key > 0.0;
                if if coalesce { admit(&q, repeat) } else { q.len() < 32 } {
                    q.push_back(Key::Move(4));
                }
                next_key += 1.0 / 30.0;
            }
            if t >= next_tick {
                while q.pop_front().is_some() {
                    last_step = t;
                    if !drain_all {
                        break;
                    }
                }
                next_tick += tick;
            }
            t += 0.001;
        }
        last_step - 2.0
    }

    #[test]
    fn a_held_key_stops_stepping_when_let_go() {
        for tick in [0.1, 0.5] {
            let old = after_release(false, false, tick);
            let new = after_release(true, true, tick);
            println!("worker tick {tick} s: steps after the key is let go {old:.2} s before, {new:.2} s now");
            assert!(old > 30.0 * tick, "the old queue kept stepping {old} s");
            assert!(new <= tick + 0.01, "now one tick at most: {new}");
        }
    }

    /// cargo test --release -- --ignored --nocapture menu_frame_cost: what one overlay frame of
    /// the open menu costs at 4K (2160 high) on every page, when nothing changed (the common case:
    /// the overlay asks every 50 ms) and when the picture is painted anew.
    #[test]
    #[ignore]
    fn menu_frame_cost() {
        let t = std::time::Instant::now;
        {
            let mut m = MENU.lock().unwrap();
            m.sel = vec![0];
            rebuild(&mut m);
        }
        let mut worst = (0.0f64, String::new());
        let (mut sum, mut old_sum) = (0.0, 0.0);
        let mut labels_worst = (0.0f64, String::new());
        for k in 0..SECTIONS.len() {
            {
                let mut m = MENU.lock().unwrap();
                m.section = Some(k);
                m.sel = vec![0, 0];
                rebuild(&mut m);
            }
            let a = t();
            render(2160);
            let paint = a.elapsed().as_secs_f64() * 1e3;
            // what draw + upload did with an unchanged frame before: a copy of the cached picture,
            // then a pixel by pixel compare with the one the window has
            let mut last = render(2160).unwrap().2;
            let a = t();
            for _ in 0..10 {
                let f = Arc::new((*render(2160).unwrap().2).clone());
                assert!(Arc::ptr_eq(&last, &f) || *last == *f);
                last = f;
            }
            let old = a.elapsed().as_secs_f64() * 1e3 / 10.0;
            let mut last = render(2160).unwrap().2;
            let a = t();
            let mut px = 0;
            for _ in 0..10 {
                let f = render(2160).unwrap().2;
                assert!(Arc::ptr_eq(&last, &f) || *last == *f);
                px = f.len();
                last = f;
            }
            let hit = a.elapsed().as_secs_f64() * 1e3 / 10.0;
            old_sum += old;
            let a = t();
            {
                let m = MENU.lock().unwrap();
                for r in &m.rows {
                    let _ = row_label(&m, r);
                }
            }
            let labels = a.elapsed().as_secs_f64() * 1e3;
            let name = SECTIONS[k].0;
            println!("{name:32} paint {paint:6.2} ms  unchanged frame {old:5.2} ms before, {hit:5.3} ms now  row labels {labels:5.2} ms  ({px} px)");
            sum += hit;
            if hit > worst.0 {
                worst = (hit, name.into());
            }
            if labels > labels_worst.0 {
                labels_worst = (labels, name.into());
            }
        }
        let n = SECTIONS.len() as f64;
        println!("unchanged frame: {:.2} ms average before, {:.3} ms now (worst now {:.3} ms, {}); worst row labels {:.2} ms ({})", old_sum / n, sum / n, worst.0, worst.1, labels_worst.0, labels_worst.1);
    }

    #[test]
    fn repeats_join_only_an_empty_queue() {
        held(0x27, false);
        assert!(!held(0x27, true), "first down is a press");
        assert!(held(0x27, true), "second down without an up is a repeat");
        assert!(!held(0x27, false));
        assert!(!held(0x27, true), "down after up is a press again");
        held(0x27, false);
        let mut q = std::collections::VecDeque::new();
        assert!(admit(&q, true));
        q.push_back(Key::Move(4));
        assert!(!admit(&q, true), "a repeat waits for the queue to empty");
        assert!(admit(&q, false), "a separate press still queues");
        q.extend([Key::Move(4); 7]);
        assert!(!admit(&q, false), "at most 8 presses wait");
    }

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
        for (name, section, row) in [("menu-player", 0, Row::Action(26)), ("menu-vehicles", 2, Row::Section(14)), ("menu-slider", 0, Row::Action(43)), ("menu-world-slider", 5, Row::Action(41))] {
            go_to(&mut MENU.lock().unwrap(), Some(section), row);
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
        let old = [26, 29, 51, 28, 103, 116, 132, 133, 129, 135, 136, 123, 43, 83, 84, 76, 77, 78, 138, 139, 81, 82, 50, 65, 79, 119, 120, 104, 101, 118, 102, 49, 27, 100, 110, 137, 124, 23, 24, 25, 109, 117, 52, 126, 64, 45, 46, 44, 63, 47, 66, 48, 61, 57, 58, 59, 54, 2, 10, 3, 40, 67, 68, 69, 70, 131, 4, 11, 71, 72, 22, 34, 20, 21, 32, 30, 36, 37, 38, 121, 111, 112, 107, 113, 39, 19, 33, 14, 15, 18, 16, 17, 12, 55, 56, 41, 122, 31, 115, 114, 105, 106, 134, 75, 73, 74, 0, 1, 53, 62, 128, 127, 9, 5, 6, 7, 13, 130, 35, 60];
        let all: Vec<usize> = SECTIONS.iter().flat_map(|x| x.2.iter().copied()).collect();
        assert!([85, 86, 87, 88, 89, 92, 93, 99, TOGGLE + 40, TOGGLE + 41, TOGGLE + crate::toggles::HIDE_PROMPTS].iter().all(|i| all.contains(i)));
        assert!(old.iter().all(|i| all.contains(i)), "{:?}", old.iter().filter(|i| !all.contains(i)).collect::<Vec<_>>());
        assert!((0..TOP).all(|k| parent(k).is_none()));
        assert!((TOP..SECTIONS.len()).all(|k| all.iter().filter(|&&i| i == SUB + k).count() == 1 && chain(k)[0] < TOP));
        assert_eq!(chain(15), [2, 15]);
        assert_eq!(SECTIONS[15].0, "Vehicle tuning");
        assert_eq!((SECTIONS[MONEY].0, SECTIONS[24].0, parent(24)), ("Money", "Keys", Some(11)));
        assert_eq!((SECTIONS[2].0, SECTIONS[6].0), ("Vehicles", "Police"));
        assert!([43, 105, 106, 143, 41, 55, 56, 46, 66, 83, 84, 52, 31, 12, 64].iter().all(|i| all.contains(i) || *i == 42));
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
                        let at = m.rows.get(*m.sel.last().unwrap()).map(row_id);
                        assert_eq!((m.section, at), (Some(k), Some(i)), "menu goto {name} {query} -> {out}");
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
        let mut blocks = vec![
            ("root rows", 0, ROOT.len()),
            ("toggles", TOGGLE, TOGGLE + toggles::NAMES.len()),
            ("handling page", 150, 160),
            ("body sizes", bodyscale::ACTIONS, bodyscale::RESET + 4),
            ("skin", bodyscale::SKIN[0], bodyscale::SKIN[bodyscale::SKIN.len() - 1] + 1),
            ("race", race::ID, race::ID + 1),
            ("director", director::BASE, director::END),
            ("partner", PARTNER_SET, PARTNER_CLEAR + 1),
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
            ("events", events::BASE, events::END),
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
        // inside the extras block each module's own block is checked in worldx; the ids each module lists are its own
        for (ids, lo, hi) in [(&trainerx::IDS[..], trainerx::BASE, trainerx::END), (&trainerfx::IDS[..], trainerfx::BASE, trainerfx::END), (&tpx::IDS[..], tpx::BASE, tpx::END), (&racers::IDS[..], racers::BASE, racers::END), (&storyx::IDS[..], storyx::BASE, storyx::END), (&dances::IDS[..], dances::BASE, dances::END), (&trainerz::IDS[..], trainerz::BASE, trainerz::END), (&trainerq::IDS[..], trainerq::BASE, trainerq::END), (&trainerp::IDS[..], trainerp::BASE, trainerp::END)] {
            assert!(ids.iter().all(|i| (lo..hi).contains(i)) && ids.len() == hi - lo, "{lo}..{hi}");
        }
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
        v.extend(crate::scenespot::tr_labels().chain(["Go to scene spot"]));
        v.extend(crate::handling::names());
        v.extend(VEHICLE_CLASSES.iter().map(|c| c.1).chain(["Other", "D-pad down"]));
        v.extend(VAR_GROUPS.iter().chain(&CORNERS).chain(&jiggle::NAMES).chain(&jiggle::PART).chain(&people::NEAR_ACTIONS).chain(&crate::bodyscale::PARTS).chain(&crate::bodyscale::FACE).chain(&crate::bodyscale::WHO));
        // Labels picked at run time and passed to tr as a variable, so the tr("...") scan misses them.
        v.extend(["natural", "implant", "between", "Weight", "Muscle", "Body type"]);
        v.extend(crate::hotkey::PAD_CHOICES.iter().flat_map(|p| [p.1, p.2]).filter(|s| !s.is_empty()));
        v.extend(crate::bodyscale::SKIN.iter().map(|&i| crate::bodyscale::skin_label(i)).filter(|s| !s.contains(':')).map(|s| &*s.leak()));
        v.extend(["game"].into_iter().chain(DIRTS.iter().map(|d| d.0)).chain(FLY_KEYS.iter().map(|f| f.1)));
        v.extend(PEOPLE_GROUPS.iter().map(|g| g.1).chain(["Unnamed"]));
        v.extend(crate::plugin::PLUGIN_STRINGS);
        v.extend(toggles::WEATHERS.iter().map(|w| w.0).chain(toggles::VIGNETTES.iter().map(|w| w.0)).chain(toggles::FLY.iter().map(|w| w.0)).chain(esp::MODES.iter().map(|m| m.0)));
        {
            let m = MENU.lock().unwrap();
            let rows = (0..SECTIONS.len()).map(Row::Section).chain((0..TOGGLE + toggles::NAMES.len()).chain(crate::bodyscale::ACTIONS..=crate::bodyscale::RESET).chain(crate::bodyscale::FACE_BASE..=crate::bodyscale::FACE_RESET).map(Row::Action));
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
