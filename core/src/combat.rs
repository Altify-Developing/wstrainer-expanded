// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Weapons > Combat: aimbot, triggerbot, one-shot kill, damage multiplier, rapid fire, no camera shake,
//! gravity / delete / force / teleport guns. Single player only. The per-frame work runs
//! on the script thread (`frame`, called from scriptthread.rs); the worker tick keeps a copy
//! of the Game and polls mods\worldsmith\combatcmd.txt in dev mode. See mod-src/COMBAT.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, handle_of, native, to_v3, v3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

// natives (natives-gta6-merged.json)
const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;
const IS_PLAYER_FREE_AIMING: u64 = 0xB41E_3162_6C90_6982;
const GET_ENTITY_PLAYER_IS_FREE_AIMING_AT: u64 = 0xF47C_F152_597E_83EE;
const GET_PED_BONE_COORDS: u64 = 0xBF17_94B1_E83F_8039;
const SHOOT_SINGLE_BULLET_BETWEEN_COORDS: u64 = 0x389F_90D3_7989_AB34;
const SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER: u64 = 0xEE48_4EF5_2885_1B79;
const CAM_SET_GAMEPLAY_RELATIVE_HEADING_AND_PITCH: u64 = 0x9DE5_429C_2D9A_B686;
const GET_GAMEPLAY_CAM_COORD: u64 = 0xF467_A691_A6AC_DFDF;
const GET_GAMEPLAY_CAM_ROT: u64 = 0xA7D6_A859_FDAD_2D4A;
const GET_GAMEPLAY_CAM_RELATIVE_HEADING: u64 = 0xFB76_6755_3B54_0AC9;
const GET_GAMEPLAY_CAM_RELATIVE_PITCH: u64 = 0x57FC_07D8_6655_2144;
const IS_GAMEPLAY_CAM_SHAKING: u64 = 0x5F5B_2410_15B3_A0B5;
const STOP_GAMEPLAY_CAM_SHAKING: u64 = 0x6F04_9A06_1F21_BC2D;
const SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE: u64 = 0x3B5B_B7C7_A8F1_CA0A;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const SET_ENTITY_COORDS: u64 = 0xF9F5_FD94_F97B_C258;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
const SET_ENTITY_HEALTH: u64 = 0x7420_54EA_53D8_9812;
const APPLY_FORCE_TO_ENTITY: u64 = 0xCCC0_F63B_0EA1_70A2;
const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const DELETE_ENTITY: u64 = 0x42E6_5B68_B32C_7387; // ENTITY::DELETE_ENTITY, 1 cell (natives-gta6-merged.json)
const DELETE_PED: u64 = 0x066C_9A3A_33F1_0EBF; // as people.rs
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_ENTITY_A_MISSION_ENTITY: u64 = 0xB24B_442E_EC7E_6F09; // as world.rs, 2 cells
const IS_PED_A_PLAYER: u64 = 0x7393_4974_EDAC_B3CB; // as world.rs
const IS_ENTITY_A_PED: u64 = 0xD225_B15A_307E_896E;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2; // as people.rs / scene.rs
const IS_ENTITY_VISIBLE: u64 = 0x805B_FB35_0036_9134; // as esp.rs
const IS_ENTITY_ATTACHED: u64 = 0x40A6_3F48_1195_29C5; // as esp.rs
const IS_PED_A_COP: u64 = 0xCC53_2654_BF7A_E433;
const IS_PED_IN_COMBAT: u64 = 0x9959_D871_B7A6_0E03;
const GET_RELATIONSHIP_BETWEEN_PEDS: u64 = 0xF150_8EDE_145A_52C5;
const HAS_ENTITY_CLEAR_LOS_TO_ENTITY: u64 = 0xD2DC_5E53_0320_0848;
const IS_PED_SHOOTING: u64 = 0x32F8_0E5E_CB9E_97D7;
const GET_SELECTED_PED_WEAPON: u64 = 0xA8FE_D254_7BDA_3A0F;
const GET_PED_LAST_WEAPON_IMPACT_COORD: u64 = 0x6C87_037D_8038_A882;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const IS_CONTROL_PRESSED: u64 = 0x6A8D_A5B5_0C5D_E432;
const IS_CONTROL_JUST_PRESSED: u64 = 0xE224_B6D0_A7FB_E8EF;
const SET_CONTROL_VALUE_NEXT_FRAME: u64 = 0x045C_4FA1_175D_A798;
// PLAYER::_SET_MODIFIER_FOR_AI_WEAPON_DAMAGE (exe-ghidra-medium): (float 0..1) stores a global the damage
// code reads; its getter _GET_MODIFIER_FOR_AI_WEAPON_DAMAGE (exe-behaviour-medium). arcadegamesurvivor saves
// the getter, sets 0, and restores it: we do the same.
const SET_AI_WEAPON_DAMAGE_MODIFIER: u64 = 0x78ED_A361_3BAC_C1C1;
const GET_AI_WEAPON_DAMAGE_MODIFIER: u64 = 0x5EB8_5DCA_9490_F214;
// PED::SET_PED_ACCURACY (listing, handlers.tsv): (ped, int 0..100). Was 0xE2B6_2149_851E_47A3, a typo
// of this hash that no handler answers.
const SET_PED_ACCURACY: u64 = 0xE2B6_2149_8510_47A3;
// PED::GET_PED_ACCURACY (listing, handlers.tsv): (ped) -> int
const GET_PED_ACCURACY: u64 = 0x1343_F329_C80B_52A9;
/// Peds remembered with their own accuracy; past this the oldest is forgotten (not restored).
const MAX_CALMED: usize = 256;
const INPUT_ATTACK: u64 = joaat("INPUT_ATTACK") as u64;
const BONES: [(&str, u32, f32); 2] = [("head", joaat("SKEL_Head"), 0.65), ("chest", joaat("SKEL_Spine3"), 0.3)];

// menu rows
pub const BASE: usize = 3600;
pub const AIMBOT: usize = BASE;
pub const BONE: usize = BASE + 1;
pub const TARGET: usize = BASE + 2;
pub const COPS: usize = BASE + 3;
pub const FOV: usize = BASE + 4;
pub const SMOOTH: usize = BASE + 5;
pub const TRIGGER: usize = BASE + 6;
pub const ONE_SHOT: usize = BASE + 7;
pub const RAPID: usize = BASE + 8;
pub const NO_RECOIL: usize = BASE + 9;
pub const GRAVITY: usize = BASE + 10;
pub const DELETE: usize = BASE + 11;
pub const FORCE: usize = BASE + 12;
pub const TELEPORT: usize = BASE + 13;
/// Weapon damage multiplier (a slider, listed in Weapons, not in IDS: its index is saved apart).
pub const DAMAGE: usize = BASE + 14;
/// Damage AI weapons do (a slider; its index is saved apart).
pub const AI_DAMAGE: usize = BASE + 15;
/// Enemies fighting you get accuracy 0 (a switch).
pub const BAD_AIM: usize = BASE + 16;
pub const END: usize = BASE + 17;
pub const IDS: [usize; 16] = [AIMBOT, BONE, TARGET, COPS, FOV, SMOOTH, TRIGGER, ONE_SHOT, RAPID, NO_RECOIL, GRAVITY, DELETE, FORCE, TELEPORT, AI_DAMAGE, BAD_AIM];

/// Aimbot target choices: hostiles only, all people.
const TARGETS: usize = 2;
const FOVS: [f32; 5] = [5.0, 10.0, 20.0, 45.0, 90.0];
const SMOOTHS: [f32; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
/// Weapon damage multiplier steps; index 0 is the game's (1.0). One-shot kill (100x) overrides it.
const DAMAGES: [(f32, &str); 6] = [(1.0, ""), (1.5, "1.5x"), (2.0, "2x"), (3.0, "3x"), (5.0, "5x"), (10.0, "10x")];
/// Damage AI weapons do; index 0 leaves the game's value alone. The native accepts 0..1 only.
const AI_DAMAGES: [(f32, &str); 5] = [(1.0, ""), (0.5, "50%"), (0.25, "25%"), (0.1, "10%"), (0.0, "0%")];
/// Bad enemy aim: frames between passes over the people near you.
const BAD_AIM_EVERY: u32 = 30;
const ONE_SHOT_DAMAGE: f32 = 100.0;
const RANGE_M: f32 = 120.0;
/// Teleport gun: frames to wait for this shot's impact before giving up.
const TP_WAIT: u32 = 30;

/// Switch bits (bit = row - BASE).
static ON: AtomicU32 = AtomicU32::new(0);
static BONE_I: AtomicUsize = AtomicUsize::new(0);
static TARGET_I: AtomicUsize = AtomicUsize::new(0);
static FOV_I: AtomicUsize = AtomicUsize::new(2);
static SMOOTH_I: AtomicUsize = AtomicUsize::new(1);
static DAMAGE_I: AtomicUsize = AtomicUsize::new(0);
static AI_DAMAGE_I: AtomicUsize = AtomicUsize::new(0);
static GAME: Mutex<Option<Game>> = Mutex::new(None);

struct State {
    peds: Vec<[u64; 2]>,
    scanned: Option<Instant>,
    held: Option<([u64; 2], f32)>,
    was_shooting: bool,
    rapid_frame: u32,
    /// damage modifier last set on the player (1.0 = the game's, nothing to put back)
    boosted: f32,
    /// frames since the modifier was last re-sent
    boost_frame: u32,
    /// teleport gun: last frame's impact coordinate (outer None = not sampled yet)
    tp_seen: Option<Option<[f32; 3]>>,
    /// teleport gun: frames left to wait for a new impact after a shot
    tp_left: u32,
    /// AI damage modifier: the game's value read before we first changed it (None = untouched)
    ai_orig: Option<f32>,
    /// AI damage modifier last set (None = the game's)
    ai_set: Option<f32>,
    /// bad enemy aim: peds already given accuracy 0 with their accuracy before, and the frame counter
    calmed: Vec<([u64; 2], u64)>,
    aim_frame: u32,
}
static STATE: Mutex<State> = Mutex::new(State { peds: Vec::new(), scanned: None, held: None, was_shooting: false, rapid_frame: 0, boosted: 1.0, boost_frame: 0, tp_seen: None, tp_left: 0, ai_orig: None, ai_set: None, calmed: Vec::new(), aim_frame: 0 });

fn on(row: usize) -> bool {
    ON.load(Ordering::Relaxed) >> (row - BASE) & 1 == 1
}

fn set(row: usize, v: bool) {
    let b = 1 << (row - BASE);
    if v { ON.fetch_or(b, Ordering::Relaxed) } else { ON.fetch_and(!b, Ordering::Relaxed) };
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn ff(r: u64) -> f32 {
    f32::from_bits(r as u32)
}

fn yes(id: u64, a: &[u64]) -> bool {
    native(id, a).is_some_and(|r| r[0] & 0xff != 0)
}

fn wrap(a: f32) -> f32 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// (heading, pitch) in degrees of a direction, game convention (heading 0 = +Y, counter-clockwise).
fn angles(d: [f32; 3]) -> (f32, f32) {
    (f32::atan2(-d[0], d[1]).to_degrees(), f32::atan2(d[2], d[0].hypot(d[1])).to_degrees())
}

fn dir_of(heading: f32, pitch: f32) -> [f32; 3] {
    let (h, p) = (heading.to_radians(), pitch.to_radians());
    [-h.sin() * p.cos(), h.cos() * p.cos(), p.sin()]
}

// ---------- menu ----------

pub fn label(t: usize) -> String {
    let st = |v: bool| if v { tr("on") } else { tr("off") };
    match t {
        BONE => format!("{}: {}", tr("Aim at"), if BONE_I.load(Ordering::Relaxed) % 2 == 0 { tr("head") } else { tr("chest") }),
        TARGET => format!("{}: {}", tr("Aimbot targets"), if TARGET_I.load(Ordering::Relaxed) % 2 == 0 { tr("hostiles only") } else { tr("all people") }),
        FOV => tr("Aimbot field of view: {n} deg").replacen("{n}", &format!("{:.0}", FOVS[FOV_I.load(Ordering::Relaxed) % FOVS.len()]), 1),
        SMOOTH => match SMOOTH_I.load(Ordering::Relaxed) % SMOOTHS.len() {
            0 => format!("{}: {}", tr("Aimbot smoothing"), tr("off (snap)")),
            i => format!("{}: {}", tr("Aimbot smoothing"), [tr("light"), tr("medium"), tr("strong"), tr("very strong")][i - 1]),
        },
        DAMAGE => match DAMAGE_I.load(Ordering::Relaxed) % DAMAGES.len() {
            0 => format!("{}: {}", tr("Weapon damage"), tr("game")),
            i => format!("{}: {}", tr("Weapon damage"), DAMAGES[i].1),
        },
        AI_DAMAGE => match AI_DAMAGE_I.load(Ordering::Relaxed) % AI_DAMAGES.len() {
            0 => format!("{}: {}", tr("Damage enemies do"), tr("game")),
            i => format!("{}: {}", tr("Damage enemies do"), AI_DAMAGES[i].1),
        },
        BAD_AIM => format!("{}: {}", tr("Enemies miss (accuracy 0)"), st(on(BAD_AIM))),
        t => switch_name(t).map_or_else(String::new, |n| format!("{n}: {}", st(on(t)))),
    }
}

fn switch_name(t: usize) -> Option<&'static str> {
    Some(match t {
        AIMBOT => tr("Aimbot"),
        COPS => tr("Aimbot / triggerbot: include police"),
        TRIGGER => tr("Triggerbot"),
        ONE_SHOT => tr("One-shot kill"),
        RAPID => tr("Rapid fire"),
        NO_RECOIL => tr("No recoil (camera shake)"),
        GRAVITY => tr("Gravity gun"),
        DELETE => tr("Delete gun"),
        FORCE => tr("Force gun"),
        TELEPORT => tr("Teleport gun"),
        _ => return None,
    })
}

pub fn help(t: usize) -> &'static str {
    match t {
        AIMBOT => "While you aim, the camera locks onto the nearest target in the field of view",
        BONE => "Left / Right: head or chest",
        TARGET => "Left / Right: people fighting you, or everyone (police only with the switch below)",
        COPS => "Lets the aimbot and triggerbot pick police officers",
        FOV => "Left / Right: how far from the crosshair a target may be",
        SMOOTH => "Left / Right: snap, or turn the camera onto the target more slowly",
        TRIGGER => "Fires by itself while the crosshair is on a target",
        ONE_SHOT => "Your weapons do 100x damage; who you shoot while aiming at them dies",
        RAPID => "Holding fire while aiming sends extra bullets of your weapon",
        NO_RECOIL => "Removes the camera shake when shooting (the game has no spread switch)",
        GRAVITY => "Aim at a thing and fire to grab it; it floats ahead while you aim; fire again to throw, stop aiming to drop",
        DELETE => "Removes what you shoot (people, cars, props); never you",
        FORCE => "Whatever you shoot flies away",
        TELEPORT => "You land where your bullet hits",
        DAMAGE => tr("Left / Right: your weapons do 1.5x to 10x damage (One-shot kill overrides it; experimental)"),
        AI_DAMAGE => tr("Left / Right: AI weapons do 50% to 0% of their damage (experimental)"),
        BAD_AIM => tr("People fighting you get accuracy 0; switching it off gives them their own accuracy back (experimental)"),
        _ => "",
    }
}

pub fn slider(t: usize) -> Option<(Option<usize>, usize)> {
    let at = |a: &AtomicUsize, n: usize| Some((Some(a.load(Ordering::Relaxed) % n), n));
    match t {
        BONE => at(&BONE_I, BONES.len()),
        TARGET => at(&TARGET_I, TARGETS),
        FOV => at(&FOV_I, FOVS.len()),
        SMOOTH => at(&SMOOTH_I, SMOOTHS.len()),
        DAMAGE => at(&DAMAGE_I, DAMAGES.len()),
        AI_DAMAGE => at(&AI_DAMAGE_I, AI_DAMAGES.len()),
        _ => None,
    }
}

pub fn step(t: usize, up: bool) -> String {
    let (a, n) = match t {
        BONE => (&BONE_I, BONES.len()),
        TARGET => (&TARGET_I, TARGETS),
        FOV => (&FOV_I, FOVS.len()),
        SMOOTH => (&SMOOTH_I, SMOOTHS.len()),
        DAMAGE => (&DAMAGE_I, DAMAGES.len()),
        AI_DAMAGE => (&AI_DAMAGE_I, AI_DAMAGES.len()),
        _ => return String::new(),
    };
    let v = a.load(Ordering::Relaxed) % n;
    a.store(if up { (v + 1) % n } else { (v + n - 1) % n }, Ordering::Relaxed);
    label(t)
}

pub fn activate(_g: &Game, t: usize) -> String {
    if slider(t).is_some() {
        return step(t, true);
    }
    if !(BASE..END).contains(&t) {
        return String::new();
    }
    set(t, !on(t));
    if t == GRAVITY && !on(t) {
        STATE.lock().unwrap().held = None;
    }
    if t == TELEPORT {
        let mut s = STATE.lock().unwrap();
        (s.tp_seen, s.tp_left) = (None, 0);
    }
    label(t)
}

// ---------- settings ----------

pub fn to_settings() -> String {
    format!(
        "combat={:x},{},{},{},{},{},{}\n",
        ON.load(Ordering::Relaxed),
        BONE_I.load(Ordering::Relaxed),
        TARGET_I.load(Ordering::Relaxed),
        FOV_I.load(Ordering::Relaxed),
        SMOOTH_I.load(Ordering::Relaxed),
        DAMAGE_I.load(Ordering::Relaxed),
        AI_DAMAGE_I.load(Ordering::Relaxed)
    )
}

pub fn from_settings(v: Option<&str>) {
    let Some(v) = v else { return };
    let p: Vec<&str> = v.split(',').map(str::trim).collect();
    if let Some(b) = p.first().and_then(|s| u32::from_str_radix(s, 16).ok()) {
        ON.store(b & ((1 << (END - BASE)) - 1), Ordering::Relaxed);
    }
    for (i, (a, n)) in [(&BONE_I, BONES.len()), (&TARGET_I, TARGETS), (&FOV_I, FOVS.len()), (&SMOOTH_I, SMOOTHS.len()), (&DAMAGE_I, DAMAGES.len()), (&AI_DAMAGE_I, AI_DAMAGES.len())].into_iter().enumerate() {
        if let Some(x) = p.get(i + 1).and_then(|s| s.parse::<usize>().ok()).filter(|&x| x < n) {
            a.store(x, Ordering::Relaxed);
        }
    }
}

pub fn reset_all() {
    ON.store(0, Ordering::Relaxed);
    BONE_I.store(0, Ordering::Relaxed);
    TARGET_I.store(0, Ordering::Relaxed);
    FOV_I.store(2, Ordering::Relaxed);
    SMOOTH_I.store(1, Ordering::Relaxed);
    DAMAGE_I.store(0, Ordering::Relaxed);
    AI_DAMAGE_I.store(0, Ordering::Relaxed);
    let mut s = STATE.lock().unwrap();
    s.held = None;
    // calmed stays: the next frame() puts their accuracy back (BAD_AIM is off now)
}

/// The damage modifier the switches ask for: one-shot kill, else the multiplier.
fn damage_wanted() -> f32 {
    if on(ONE_SHOT) { ONE_SHOT_DAMAGE } else { DAMAGES[DAMAGE_I.load(Ordering::Relaxed) % DAMAGES.len()].0 }
}

/// The AI damage modifier the slider asks for (None = leave the game's).
fn ai_damage_wanted() -> Option<f32> {
    match AI_DAMAGE_I.load(Ordering::Relaxed) % AI_DAMAGES.len() {
        0 => None,
        i => Some(AI_DAMAGES[i].0),
    }
}

/// What to send to the AI damage native this frame: (want, last set, game's original, frame) ->
/// Some(value) on a change, a re-send every 60 frames, or the original when the slider goes back.
fn ai_damage_send(want: Option<f32>, set: Option<f32>, orig: Option<f32>, frame: u32) -> Option<f32> {
    match (want, set) {
        (Some(w), s) if s != Some(w) || frame % 60 == 0 => Some(w.clamp(0.0, 1.0)),
        (None, Some(_)) => Some(orig.filter(|o| (0.0..=1.0).contains(o)).unwrap_or(1.0)),
        _ => None,
    }
}

/// Unload: the frame no longer runs, so put the damage modifiers back now.
pub fn shutdown() {
    let (ai, calmed) = {
        let mut s = STATE.lock().unwrap();
        (s.ai_set.take().map(|_| s.ai_orig.filter(|o| (0.0..=1.0).contains(o)).unwrap_or(1.0)), std::mem::take(&mut s.calmed))
    };
    // Enemies miss: the frame that would give them their accuracy back no longer runs
    if !calmed.is_empty() {
        crate::scriptthread::call(move || {
            for (p, acc) in calmed {
                if yes(DOES_ENTITY_EXIST, &p) {
                    native(SET_PED_ACCURACY, &[p[0], p[1], acc]);
                }
            }
        });
    }
    if let Some(v) = ai {
        crate::scriptthread::call(move || {
            native(SET_AI_WEAPON_DAMAGE_MODIFIER, &[f(v)]);
        });
    }
    if std::mem::replace(&mut STATE.lock().unwrap().boosted, 1.0) != 1.0 {
        crate::scriptthread::call(|| {
            if let Some(me) = native(PLAYER_PED_ID, &[]) {
                native(SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER, &[me[0], me[1], f(1.0)]);
            }
        });
    }
}

// ---------- worker tick ----------

/// Worker tick: keeps the Game for the script-thread frame; dev command file.
pub fn tick(g: &Game) {
    {
        let mut s = GAME.lock().unwrap();
        if s.is_none() {
            *s = Some(*g);
        }
    }
    if crate::log::dev() {
        devcmd_file();
    }
}

const NAMES: [(&str, usize); 10] = [("aimbot", AIMBOT), ("cops", COPS), ("trigger", TRIGGER), ("oneshot", ONE_SHOT), ("rapid", RAPID), ("norecoil", NO_RECOIL), ("gravity", GRAVITY), ("delete", DELETE), ("force", FORCE), ("teleport", TELEPORT)];

/// Dev commands from mods\worldsmith\combatcmd.txt (one per line, file removed after):
/// `combat status` | `combat on|off <name>` | `combat bone head|chest` | `combat targets hostile|all`
/// | `combat fov <0-4>` | `combat smooth <0-4>` | `combat aim` (one-off: nearest target and bone now).
/// Names: aimbot cops trigger oneshot rapid norecoil gravity delete force teleport.
pub fn devcmd_file() {
    let Some(path) = crate::log::beside("combatcmd.txt") else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let _ = std::fs::remove_file(&path);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let out = run_line(line);
        crate::log!("combatcmd: {line} -> {out}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What run_line takes (also `/help combat`).
pub(crate) const USAGE: &str = "combat status | on|off <aimbot|cops|trigger|oneshot|rapid|norecoil|gravity|delete|force|teleport> | bone head|chest | targets hostile|all | fov <0-4> | smooth <0-4> | aim";

/// One command line, as the file channel and the chat box run it.
pub(crate) fn run_line(line: &str) -> String {
    let w: Vec<&str> = line.split_whitespace().collect();
    let row = |n: &str| NAMES.iter().find(|x| x.0 == n).map(|x| x.1);
    match w.as_slice() {
        ["combat", "status"] => status(),
        ["combat", v @ ("on" | "off"), n] => match row(n) {
            Some(r) => {
                set(r, *v == "on");
                label(r)
            }
            None => format!("unknown switch {n}"),
        },
        ["combat", "bone", b] => {
            BONE_I.store(usize::from(*b == "chest"), Ordering::Relaxed);
            label(BONE)
        }
        ["combat", "targets", t] => {
            TARGET_I.store(usize::from(*t == "all"), Ordering::Relaxed);
            label(TARGET)
        }
        ["combat", "fov", n] => {
            FOV_I.store(n.parse::<usize>().unwrap_or(2).min(FOVS.len() - 1), Ordering::Relaxed);
            label(FOV)
        }
        ["combat", "smooth", n] => {
            SMOOTH_I.store(n.parse::<usize>().unwrap_or(1).min(SMOOTHS.len() - 1), Ordering::Relaxed);
            label(SMOOTH)
        }
        ["combat", "aim"] => crate::scriptthread::call(probe).unwrap_or_else(|| "script thread not ready".into()),
        _ => format!("usage: {USAGE}"),
    }
}

fn status() -> String {
    let mut v: Vec<String> = IDS.iter().map(|&t| label(t)).collect();
    v.push(format!("candidates {}", STATE.lock().unwrap().peds.len()));
    v.join(" | ")
}

/// One-off read for testing: camera, aim state and the best target (script thread).
fn probe() -> String {
    let Some(me) = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]) else { return "no player".into() };
    let pid = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0] & 0xffff_ffff);
    let aiming = yes(IS_PLAYER_FREE_AIMING, &[pid]);
    let cam = native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| to_v3(&r)).unwrap_or_default();
    let rot = native(GET_GAMEPLAY_CAM_ROT, &[2]).map(|r| to_v3(&r)).unwrap_or_default();
    let rel = (native(GET_GAMEPLAY_CAM_RELATIVE_HEADING, &[]).map_or(0.0, |r| ff(r[0])), native(GET_GAMEPLAY_CAM_RELATIVE_PITCH, &[]).map_or(0.0, |r| ff(r[0])));
    refresh(me, true);
    let peds = STATE.lock().unwrap().peds.clone();
    let best = pick(me, &peds, cam, rot, 180.0);
    format!(
        "aiming {aiming}, cam ({:.1}, {:.1}, {:.1}) rot ({:.1}, {:.1}) rel ({:.1}, {:.1}), {} people near, best {}",
        cam[0], cam[1], cam[2], rot[0], rot[2], rel.0, rel.1, peds.len(),
        best.map_or("none".into(), |(p, at, d)| format!("{:x}:{:x} bone ({:.1}, {:.1}, {:.1}) {:.1} deg off", p[0], p[1], at[0], at[1], at[2], d))
    )
}

// ---------- script-thread frame ----------

fn refresh(me: [u64; 2], force: bool) {
    {
        let s = STATE.lock().unwrap();
        if !force && s.scanned.is_some_and(|t| t.elapsed() < Duration::from_millis(150)) {
            return;
        }
    }
    let Some(g) = *GAME.lock().unwrap() else { return };
    let Ok(me_ptr) = crate::game::player_ped(&g) else { return };
    let Some(at) = native(GET_ENTITY_COORDS, &[me[0], me[1], 0]).map(|r| to_v3(&r)) else { return };
    // The pool holds every occupied slot (dead, hidden, attached, animals, story peds parked out of view),
    // and peds_near filters by 2D distance only. Keep what people.rs / scene.rs / esp.rs accept as a live
    // person: valid handle, exists, not dead, human, visible, not attached, within RANGE_M in 3D.
    let peds: Vec<[u64; 2]> = crate::people::peds_near(&g, me_ptr, at, RANGE_M)
        .into_iter()
        .filter(|&e| crate::game::world_position(e).is_some_and(|q| near3(q, at)))
        .map(|e| handle_of(g.base, e))
        .filter(|&h| live_person(me, h))
        .collect();
    let mut s = STATE.lock().unwrap();
    s.peds = peds;
    s.scanned = Some(Instant::now());
}

fn near3(q: [f32; 3], at: [f32; 3]) -> bool {
    let d = sub(q, at);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < RANGE_M
}

fn live_person(me: [u64; 2], h: [u64; 2]) -> bool {
    h[0] != 0 && h != me && alive(h) && yes(IS_PED_HUMAN, &h) && yes(IS_ENTITY_VISIBLE, &h) && !yes(IS_ENTITY_ATTACHED, &h)
}

fn alive(p: [u64; 2]) -> bool {
    p[0] != 0 && yes(DOES_ENTITY_EXIST, &p) && !yes(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1])
}

fn wanted_target(me: [u64; 2], p: [u64; 2]) -> bool {
    let cop = yes(IS_PED_A_COP, &p);
    if cop && !on(COPS) {
        return false;
    }
    if TARGET_I.load(Ordering::Relaxed) % 2 == 1 || cop {
        return true;
    }
    yes(IS_PED_IN_COMBAT, &[p[0], p[1], me[0], me[1]]) || native(GET_RELATIONSHIP_BETWEEN_PEDS, &[p[0], p[1], me[0], me[1]]).is_some_and(|r| matches!(r[0] as u32, 4 | 5))
}

fn bone_at(p: [u64; 2]) -> Option<[f32; 3]> {
    let (_, id, up) = BONES[BONE_I.load(Ordering::Relaxed) % 2];
    let [a, b] = v3([0.0; 3]);
    let at = native(GET_PED_BONE_COORDS, &[p[0], p[1], u64::from(id), a, b]).map(|r| to_v3(&r)).filter(|v| v.iter().any(|c| *c != 0.0) && v.iter().all(|c| c.is_finite()));
    at.or_else(|| native(GET_ENTITY_COORDS, &[p[0], p[1], 0]).map(|r| to_v3(&r)).map(|v| [v[0], v[1], v[2] + up]))
}

/// Best target: (ped, aim point, degrees off the camera direction).
fn pick(me: [u64; 2], peds: &[[u64; 2]], cam: [f32; 3], rot: [f32; 3], fov: f32) -> Option<([u64; 2], [f32; 3], f32)> {
    let mut best: Option<([u64; 2], [f32; 3], f32)> = None;
    for &p in peds {
        if !alive(p) || !wanted_target(me, p) {
            continue;
        }
        let Some(at) = bone_at(p) else { continue };
        let (h, pi) = angles(sub(at, cam));
        let off = wrap(h - rot[2]).hypot(pi - rot[0]);
        if off > fov || best.is_some_and(|b| b.2 <= off) {
            continue;
        }
        if !yes(HAS_ENTITY_CLEAR_LOS_TO_ENTITY, &[me[0], me[1], p[0], p[1], 17, 0]) {
            continue;
        }
        best = Some((p, at, off));
    }
    best
}

fn aimed_at(pid: u64) -> Option<[u64; 2]> {
    let mut buf = [0u64; 2];
    yes(GET_ENTITY_PLAYER_IS_FREE_AIMING_AT, &[pid, buf.as_mut_ptr() as u64]).then_some(buf).filter(|b| b[0] != 0)
}

/// Every script frame (scriptthread.rs on_tick).
pub fn frame() {
    let bits = ON.load(Ordering::Relaxed);
    let boosted = STATE.lock().unwrap().boosted;
    let want = damage_wanted();
    let ai_want = ai_damage_wanted();
    let ai_set = STATE.lock().unwrap().ai_set;
    // Enemies miss switched off: give the peds we changed their own accuracy back (those still there)
    if !on(BAD_AIM) {
        let back = std::mem::take(&mut STATE.lock().unwrap().calmed);
        if !back.is_empty() {
            let mut n = 0;
            for (p, acc) in back {
                if yes(DOES_ENTITY_EXIST, &p) {
                    native(SET_PED_ACCURACY, &[p[0], p[1], acc]);
                    n += 1;
                }
            }
            crate::log!("combat: accuracy restored on {n} ped(s)");
        }
    }
    if bits == 0 && boosted == 1.0 && want == 1.0 && ai_want.is_none() && ai_set.is_none() {
        return;
    }
    // AI damage modifier (a global): remember the game's value before the first change, put it back
    // when the slider returns to "game"
    {
        let mut s = STATE.lock().unwrap();
        if let Some(v) = ai_damage_send(ai_want, s.ai_set, s.ai_orig, s.boost_frame) {
            if s.ai_set.is_none() && ai_want.is_some() {
                s.ai_orig = native(GET_AI_WEAPON_DAMAGE_MODIFIER, &[]).map(|r| ff(r[0]));
                crate::log!("combat: AI weapon damage modifier was {:?}, setting {v}", s.ai_orig);
            }
            native(SET_AI_WEAPON_DAMAGE_MODIFIER, &[f(v)]);
            s.ai_set = ai_want;
            if ai_want.is_none() {
                crate::log!("combat: AI weapon damage modifier back to {v}");
                s.ai_orig = None;
            }
        }
    }
    let Some(me) = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]) else { return };
    if me[0] == 0 {
        return;
    }
    // one-shot kill (100x) or the damage multiplier: set on change, re-sent every 60 frames,
    // back to 1.0 when both are off
    {
        let mut s = STATE.lock().unwrap();
        s.boost_frame = s.boost_frame.wrapping_add(1);
        if want != s.boosted || (want != 1.0 && s.boost_frame % 60 == 0) {
            native(SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER, &[me[0], me[1], f(want)]);
            s.boosted = want;
        }
    }
    if bits == 0 {
        return;
    }
    // bad enemy aim: every BAD_AIM_EVERY frames, accuracy 0 on people fighting you (once per ped)
    if on(BAD_AIM) {
        let due = {
            let mut s = STATE.lock().unwrap();
            s.aim_frame = s.aim_frame.wrapping_add(1);
            s.aim_frame % BAD_AIM_EVERY == 0
        };
        if due {
            refresh(me, false);
            let (peds, done) = {
                let s = STATE.lock().unwrap();
                (s.peds.clone(), s.calmed.iter().map(|c| c.0).collect::<Vec<_>>())
            };
            let mut newly = Vec::new();
            for p in fresh(&peds, &done) {
                if yes(IS_PED_IN_COMBAT, &[p[0], p[1], me[0], me[1]]) {
                    let Some(acc) = native(GET_PED_ACCURACY, &[p[0], p[1]]).map(|r| r[0] & 0xffff_ffff) else { continue };
                    native(SET_PED_ACCURACY, &[p[0], p[1], 0]);
                    newly.push((p, acc));
                }
            }
            if !newly.is_empty() {
                crate::log!("combat: accuracy 0 on {} ped(s) fighting you", newly.len());
            }
            // keep peds that left the scan range too: dropping them would re-read 0 as "their own"
            // accuracy when they come back, and they could not be restored
            let gone: Vec<[u64; 2]> = done.iter().copied().filter(|p| !yes(DOES_ENTITY_EXIST, p)).collect();
            let mut s = STATE.lock().unwrap();
            remember_calmed(&mut s.calmed, &gone, newly);
        }
    }
    let in_car = native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).is_some_and(|r| r[0] != 0);
    let pid = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0] & 0xffff_ffff);
    let aiming = !in_car && yes(IS_PLAYER_FREE_AIMING, &[pid]);
    let shooting = yes(IS_PED_SHOOTING, &me);
    let fire_held = yes(IS_CONTROL_PRESSED, &[0, INPUT_ATTACK]);
    let fire_now = yes(IS_CONTROL_JUST_PRESSED, &[0, INPUT_ATTACK]);
    let shot_start = {
        let mut s = STATE.lock().unwrap();
        s.rapid_frame = s.rapid_frame.wrapping_add(1);
        let edge = shooting && !s.was_shooting;
        s.was_shooting = shooting;
        edge
    };
    let cam = native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| to_v3(&r)).unwrap_or_default();
    let rot = native(GET_GAMEPLAY_CAM_ROT, &[2]).map(|r| to_v3(&r)).unwrap_or_default();
    let dir = dir_of(rot[2], rot[0]);

    // aimbot
    if on(AIMBOT) && aiming {
        refresh(me, false);
        let peds = STATE.lock().unwrap().peds.clone();
        if let Some((_, at, _)) = pick(me, &peds, cam, rot, FOVS[FOV_I.load(Ordering::Relaxed) % FOVS.len()]) {
            let (h, p) = angles(sub(at, cam));
            let ped_h = native(GET_ENTITY_HEADING, &me).map_or(0.0, |r| ff(r[0]));
            let (want_h, want_p) = (wrap(h - ped_h), p);
            let cur_h = native(GET_GAMEPLAY_CAM_RELATIVE_HEADING, &[]).map_or(want_h, |r| ff(r[0]));
            let cur_p = native(GET_GAMEPLAY_CAM_RELATIVE_PITCH, &[]).map_or(want_p, |r| ff(r[0]));
            let k = 1.0 / SMOOTHS[SMOOTH_I.load(Ordering::Relaxed) % SMOOTHS.len()];
            let (nh, np) = (wrap(cur_h + wrap(want_h - cur_h) * k), cur_p + (want_p - cur_p) * k);
            native(CAM_SET_GAMEPLAY_RELATIVE_HEADING_AND_PITCH, &[f(nh), f(np), f(1.0)]);
        }
    }

    let target = if aiming { aimed_at(pid) } else { None };
    let target_ped = target.filter(|&t| yes(IS_ENTITY_A_PED, &t) && alive(t));

    // triggerbot
    if on(TRIGGER) && aiming && target_ped.is_some_and(|t| wanted_target(me, t)) {
        native(SET_CONTROL_VALUE_NEXT_FRAME, &[0, INPUT_ATTACK, f(1.0)]);
    }

    // one-shot kill: whoever you shoot while aiming at them
    if on(ONE_SHOT) && shooting && let Some(t) = target_ped {
        native(SET_ENTITY_HEALTH, &[t[0], t[1], 0, me[0], me[1], 0, 0]);
    }

    // rapid fire: an extra bullet every other frame along the camera ray
    if on(RAPID) && aiming && fire_held && STATE.lock().unwrap().rapid_frame % 2 == 0 {
        let w = native(GET_SELECTED_PED_WEAPON, &me).map_or(0, |r| r[0] & 0xffff_ffff);
        if w != 0 {
            let from = [cam[0] + dir[0] * 2.0, cam[1] + dir[1] * 2.0, cam[2] + dir[2] * 2.0];
            let to = [cam[0] + dir[0] * 500.0, cam[1] + dir[1] * 500.0, cam[2] + dir[2] * 500.0];
            let (a, b) = (v3(from), v3(to));
            // from, to, damage, accuracy, weapon, owner ped, audible, invisible, speed (12 cells)
            native(SHOOT_SINGLE_BULLET_BETWEEN_COORDS, &[a[0], a[1], b[0], b[1], 40, 1, w, me[0], me[1], 1, 0, f(-1.0)]);
        }
    }

    // no recoil: only the camera shake can go
    if on(NO_RECOIL) && (shooting || fire_held) && yes(IS_GAMEPLAY_CAM_SHAKING, &[]) {
        native(STOP_GAMEPLAY_CAM_SHAKING, &[1]);
        native(SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE, &[f(0.0)]);
    }

    // gravity gun
    if on(GRAVITY) {
        let held = STATE.lock().unwrap().held;
        match held {
            Some((e, _)) if !yes(DOES_ENTITY_EXIST, &e) || !aiming => STATE.lock().unwrap().held = None,
            Some((e, _)) if fire_now => {
                let [a, b] = v3([dir[0] * 60.0, dir[1] * 60.0, dir[2] * 60.0]);
                native(SET_ENTITY_VELOCITY, &[e[0], e[1], a, b]);
                STATE.lock().unwrap().held = None;
            }
            Some((e, dist)) => {
                if let Some(pos) = native(GET_ENTITY_COORDS, &[e[0], e[1], 0]).map(|r| to_v3(&r)) {
                    let want = [cam[0] + dir[0] * dist, cam[1] + dir[1] * dist, cam[2] + dir[2] * dist];
                    let d = sub(want, pos);
                    let [a, b] = v3([d[0] * 8.0, d[1] * 8.0, d[2] * 8.0]);
                    native(SET_ENTITY_VELOCITY, &[e[0], e[1], a, b]);
                }
            }
            None if fire_now => {
                if let Some(t) = target.filter(|&t| t != me)
                    && let Some(pos) = native(GET_ENTITY_COORDS, &[t[0], t[1], 0]).map(|r| to_v3(&r))
                {
                    let d = sub(pos, cam);
                    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().clamp(4.0, 15.0);
                    STATE.lock().unwrap().held = Some((t, dist));
                }
            }
            None => {}
        }
    }

    // teleport gun: the impact coordinate is only written when this shot's bullet lands, often a
    // frame or more after the shot starts. Wait (up to TP_WAIT frames) for it to differ from the
    // one seen the frame before, so we never land where the previous bullet hit.
    if on(TELEPORT) {
        let mut buf = [0u64; 2];
        let now = yes(GET_PED_LAST_WEAPON_IMPACT_COORD, &[me[0], me[1], buf.as_mut_ptr() as u64]).then(|| to_v3(&buf));
        let go = {
            let mut s = STATE.lock().unwrap();
            if shot_start {
                s.tp_left = TP_WAIT;
            }
            let fresh = s.tp_left > 0 && s.tp_seen.is_some_and(|seen| seen != now);
            s.tp_seen = Some(now);
            s.tp_left = if fresh { 0 } else { s.tp_left.saturating_sub(1) };
            if fresh { now } else { None }
        };
        if let Some(at) = go.filter(|at| at.iter().any(|c| *c != 0.0) && at.iter().all(|c| c.is_finite())) {
            let w = v3([at[0], at[1], at[2] + 0.5]);
            native(SET_ENTITY_COORDS, &[me[0], me[1], w[0], w[1], 0, 1, 1, 0, f(-1.0)]);
        }
    } else {
        let mut s = STATE.lock().unwrap();
        (s.tp_seen, s.tp_left) = (None, 0);
    }

    if !shot_start {
        return;
    }
    // shot-triggered guns, once per shot
    if let Some(t) = target.filter(|&t| t != me) {
        if on(FORCE) && yes(DOES_ENTITY_EXIST, &t) {
            let [a, b] = v3([dir[0] * 80.0, dir[1] * 80.0, dir[2] * 80.0 + 10.0]);
            let [z0, z1] = v3([0.0; 3]);
            native(APPLY_FORCE_TO_ENTITY, &[t[0], t[1], 1, a, b, z0, z1, 0, 0, 1, 1, 0, 1]);
            let [va, vb] = v3([dir[0] * 40.0, dir[1] * 40.0, dir[2] * 40.0 + 5.0]);
            native(SET_ENTITY_VELOCITY, &[t[0], t[1], va, vb]);
        }
        // never mission / story entities (that includes what Director placed: delete those from
        // its menu), other players, or the vehicle you are using
        let mine = native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).is_some_and(|r| r[0] != 0 && [r[0], r[1]] == t);
        let guarded = mine || yes(IS_ENTITY_A_MISSION_ENTITY, &t) || (yes(IS_ENTITY_A_PED, &t) && yes(IS_PED_A_PLAYER, &t));
        if on(DELETE) && !guarded && yes(DOES_ENTITY_EXIST, &t) {
            let mut h = t;
            native(SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 1, 1]);
            native(if yes(IS_ENTITY_A_PED, &t) { DELETE_PED } else { DELETE_ENTITY }, &[h.as_mut_ptr() as u64]);
        }
    }
}

/// Adds newly calmed peds (with their accuracy before), forgets `gone` ones, keeps at most MAX_CALMED.
fn remember_calmed(calmed: &mut Vec<([u64; 2], u64)>, gone: &[[u64; 2]], newly: Vec<([u64; 2], u64)>) {
    calmed.retain(|c| !gone.contains(&c.0));
    for n in newly {
        if !calmed.iter().any(|c| c.0 == n.0) {
            calmed.push(n);
        }
    }
    let over = calmed.len().saturating_sub(MAX_CALMED);
    calmed.drain(..over);
}

/// Peds in `peds` not yet in `done`.
fn fresh(peds: &[[u64; 2]], done: &[[u64; 2]]) -> Vec<[u64; 2]> {
    peds.iter().copied().filter(|p| !done.contains(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calmed_peds_keep_their_first_accuracy() {
        let mut c = Vec::new();
        remember_calmed(&mut c, &[], vec![([1, 0], 60), ([2, 0], 40)]);
        // a second sighting never replaces the saved accuracy (it would be our 0)
        remember_calmed(&mut c, &[[2, 0]], vec![([1, 0], 0), ([3, 0], 50)]);
        assert_eq!(c, vec![([1, 0], 60), ([3, 0], 50)]);
        let many: Vec<([u64; 2], u64)> = (10..10 + MAX_CALMED as u64).map(|i| ([i, 0], 1)).collect();
        remember_calmed(&mut c, &[], many);
        assert_eq!(c.len(), MAX_CALMED);
        // the two oldest are forgotten
        assert_eq!(c[0].0, [10, 0]);
        assert_eq!(SET_PED_ACCURACY, 0xE2B6_2149_8510_47A3);
    }

    #[test]
    fn ai_damage_logic() {
        // untouched: nothing sent
        assert_eq!(ai_damage_send(None, None, None, 0), None);
        // first set, then quiet until the 60-frame re-send
        assert_eq!(ai_damage_send(Some(0.5), None, None, 1), Some(0.5));
        assert_eq!(ai_damage_send(Some(0.5), Some(0.5), Some(0.8), 1), None);
        assert_eq!(ai_damage_send(Some(0.5), Some(0.5), Some(0.8), 60), Some(0.5));
        assert_eq!(ai_damage_send(Some(0.0), Some(0.5), Some(0.8), 7), Some(0.0));
        // back to the game's: the saved original, or 1.0 if it was unreadable / out of range
        assert_eq!(ai_damage_send(None, Some(0.5), Some(0.8), 3), Some(0.8));
        assert_eq!(ai_damage_send(None, Some(0.5), None, 3), Some(1.0));
        assert_eq!(ai_damage_send(None, Some(0.5), Some(f32::NAN), 3), Some(1.0));
        assert!(AI_DAMAGES.iter().all(|d| (0.0..=1.0).contains(&d.0)));
    }

    #[test]
    fn unload_takes_the_calmed_peds_to_restore() {
        STATE.lock().unwrap().calmed = vec![([7, 0], 55)];
        // no script thread in tests: the restore job is not run, but the list is handed over
        shutdown();
        assert!(STATE.lock().unwrap().calmed.is_empty(), "the peds go to the restore job, not left for a frame that never comes");
    }

    #[test]
    fn fresh_skips_done() {
        let (a, b, c) = ([1, 0], [2, 0], [3, 0]);
        assert_eq!(fresh(&[a, b, c], &[b]), vec![a, c]);
        assert!(fresh(&[], &[a]).is_empty());
    }

    #[test]
    fn hashes() {
        assert_eq!(INPUT_ATTACK, 0x07CE_1E61);
        assert_eq!(joaat("INPUT_SKIP_CUTSCENE"), 0xCDC4_E4E9);
        assert_eq!(BONES[0].1, 0x34C5_3E77);
    }

    #[test]
    fn aim_math_round_trips() {
        for a in [-720.0f32, -540.0, -180.0, -0.5, 0.0, 179.9, 180.0, 359.0, 1e4] {
            let w = wrap(a);
            assert!((-180.0..180.0).contains(&w), "{a} -> {w}");
            assert!(((w - a).rem_euclid(360.0)).min((a - w).rem_euclid(360.0)) < 1e-2, "{a} -> {w}: same direction");
        }
        // a direction and its angles agree both ways (heading -170..170, pitch -80..80)
        for h in (-170..=170).step_by(34) {
            for p in (-80..=80).step_by(20) {
                let (h2, p2) = angles(dir_of(h as f32, p as f32));
                assert!(wrap(h2 - h as f32).abs() < 1e-2 && (p2 - p as f32).abs() < 1e-2, "{h} {p}: {h2} {p2}");
            }
        }
        // the rows' tables: every step has a label, the multipliers grow, the AI ones stay in 0..1
        assert!(DAMAGES.windows(2).all(|w| w[0].0 < w[1].0) && DAMAGES[1..].iter().all(|d| !d.1.is_empty()));
        assert!(AI_DAMAGES.windows(2).all(|w| w[0].0 > w[1].0) && AI_DAMAGES[1..].iter().all(|d| !d.1.is_empty()));
        assert!(FOVS.windows(2).all(|w| w[0] < w[1]) && SMOOTHS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(IDS.len(), END - BASE - 1, "every row but the damage slider is a listed id");
        assert!(!IDS.contains(&DAMAGE) && IDS.iter().all(|&i| (BASE..END).contains(&i)));
        assert!(NAMES.iter().all(|n| switch_name(n.1).is_some()));
    }

    #[test]
    fn near3_is_3d() {
        assert!(near3([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]));
        assert!(!near3([0.0, 0.0, 0.0], [100.0, 0.0, 100.0]));
    }

    #[test]
    fn angle_math() {
        let (h, p) = angles([0.0, 1.0, 0.0]);
        assert!(h.abs() < 1e-4 && p.abs() < 1e-4);
        let (h, _) = angles([-1.0, 0.0, 0.0]);
        assert!((h - 90.0).abs() < 1e-3);
        let d = dir_of(90.0, 0.0);
        assert!((d[0] + 1.0).abs() < 1e-4);
        assert!((wrap(350.0) + 10.0).abs() < 1e-4);
    }

    #[test]
    fn settings_round_trip() {
        set(AIMBOT, true);
        set(DELETE, true);
        FOV_I.store(3, Ordering::Relaxed);
        DAMAGE_I.store(4, Ordering::Relaxed);
        let s = to_settings();
        reset_all();
        from_settings(s.trim().strip_prefix("combat="));
        assert!(on(AIMBOT) && on(DELETE) && !on(RAPID));
        assert_eq!(FOV_I.load(Ordering::Relaxed), 3);
        assert_eq!(DAMAGE_I.load(Ordering::Relaxed), 4);
        assert_eq!(damage_wanted(), 5.0);
        set(ONE_SHOT, true);
        assert_eq!(damage_wanted(), ONE_SHOT_DAMAGE);
        AI_DAMAGE_I.store(3, Ordering::Relaxed);
        set(BAD_AIM, true);
        let s = to_settings();
        reset_all();
        assert_eq!(ai_damage_wanted(), None);
        from_settings(s.trim().strip_prefix("combat="));
        assert_eq!(ai_damage_wanted(), Some(0.1));
        assert!(on(BAD_AIM) && on(ONE_SHOT));
        reset_all();
        assert_eq!(damage_wanted(), 1.0);
        // settings written before the multiplier existed keep it at the game's
        from_settings(Some("1,0,0,2,1"));
        assert_eq!(DAMAGE_I.load(Ordering::Relaxed), 0);
        reset_all();
    }
}
