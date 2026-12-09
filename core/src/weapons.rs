// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::read;
use crate::scriptthread::{PLAYER_PED_ID, native};
use crate::values::F32;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const WEAPON_INFO_FIND: (u64, [u8; 8]) = (0x0008_1790, [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57]);
const NAME_LABEL: (u64, [u8; 8]) = (0x0306_1EF0, [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x44]);
const TEXT_GET_STRING: (u64, [u8; 8]) = (0x010F_BF80, [0x48, 0x83, 0xec, 0x28, 0x41, 0x89, 0xd0, 0x89]);
const INVENTORY_GET: (u64, [u8; 8]) = (0x050A_B0D0, [0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00]);
const SPREAD_CALL: u64 = 0x0252_A548;
const SPREAD_ORIG: [u8; 5] = [0xe8, 0xf3, 0x73, 0x76, 0xfe];
const SPREAD_ZERO: [u8; 5] = [0xc5, 0xf8, 0x57, 0xc0, 0x90];

const ITEM_TYPE_WEAPON: u32 = 0xE68A_4A98;
const INFO_GROUP: u64 = 0x98;
const HIDDEN: [u32; 4] = [0x86C4_F67D, 0x0621_0773, 0x3858_6BE1, 0x5595_784F];

pub const KINDS: [(&[u32], &str); 14] = [
    (&[0x18D5_FA97], "Pistols"),
    (&[0xBE5B_8969], "Revolvers"),
    (&[0xC6E9_A5C5], "SMGs"),
    (&[0x39D5_C192], "Assault rifles"),
    (&[0x3343_1399], "Shotguns"),
    (&[0xB7BB_D827], "Sniper rifles"),
    (&[0xA27A_4F9F, 0x451B_04BC], "Machine guns"),
    (&[0x9928_27F7], "Launchers"),
    (&[0x5C4C_5883], "Thrown"),
    (&[0x2926_8262], "Stun guns"),
    (&[0xD493_21D4], "Melee"),
    (&[0xC715_F939], "Tools"),
    (&[0xDCE4_BB7D], "Balls and toys"),
    (&[], "Other"),
];

fn kind_of_class(class: &str, name: &str) -> usize {
    let k = match (class, name) {
        ("pistol", _) | ("special", "flaregun") => "Pistols",
        ("revolver", _) => "Revolvers",
        ("smg", _) => "SMGs",
        ("autorifle" | "tacrifle", _) => "Assault rifles",
        ("shotgun", _) => "Shotguns",
        ("sniper", _) => "Sniper rifles",
        ("heavy", _) => "Machine guns",
        ("launched", _) => "Launchers",
        ("thrown", _) => "Thrown",
        ("special", "stungun") => "Stun guns",
        ("melee", _) | ("sports", "golfclub") => "Melee",
        ("tool", _) => "Tools",
        ("sports", _) => "Balls and toys",
        _ => "Other",
    };
    KINDS.iter().position(|x| x.1 == k).unwrap_or(KINDS.len() - 1)
}

pub fn kind_of(group: u32) -> usize {
    KINDS.iter().position(|k| k.0.contains(&group)).unwrap_or(KINDS.len() - 1)
}

#[derive(Clone)]
pub struct Weapon {
    pub hash: u32,
    pub kind: usize,
    pub name: String,
}

static LIST: Mutex<Vec<Weapon>> = Mutex::new(Vec::new());

fn code_ok(b: u64, f: &(u64, [u8; 8])) -> bool {
    read::<[u8; 8]>(b + f.0) == Some(f.1)
}

pub fn list(g: &Game) -> Vec<Weapon> {
    if let Some(l) = Some(LIST.lock().unwrap().clone()).filter(|l| !l.is_empty()) {
        return l;
    }
    let b = g.base;
    if ![WEAPON_INFO_FIND, NAME_LABEL, TEXT_GET_STRING].iter().all(|f| code_ok(b, f)) {
        log!("weapons: list off, unexpected code");
        return Vec::new();
    }
    let ptr = |a: u64| read::<u64>(a).filter(|&v| crate::mem::ptr_ok(v));
    let Some(reg) = ptr(b + g.build.offsets.item_db) else { return Vec::new() };
    let (Some(entries), Some(n)) = (ptr(reg + 0x58), read::<u16>(reg + 0x60)) else { return Vec::new() };
    let hashes: Vec<u32> = (0..u64::from(n))
        .map(|i| entries + 104 * i + 8)
        .filter(|&r| read::<u32>(r + 0x10) == Some(ITEM_TYPE_WEAPON))
        .filter_map(|r| read::<u32>(r + 8))
        .filter(|h| !HIDDEN.contains(h))
        .collect();
    let mut v = crate::gamethread::call(move || unsafe {
        let find: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(b + WEAPON_INFO_FIND.0);
        let label: unsafe extern "system" fn(u32, *mut u32, u8) -> u8 = std::mem::transmute(b + NAME_LABEL.0);
        let text: unsafe extern "system" fn(u32, u8) -> *const std::ffi::c_char = std::mem::transmute(b + TEXT_GET_STRING.0);
        hashes
            .into_iter()
            .filter_map(|h| {
                let info = find(h);
                let group = if info != 0 { read::<u32>(info + INFO_GROUP).unwrap_or(0) } else { 0 };
                let mut l = h;
                label(h, &mut l, 0);
                let s = text(l, 1);
                let name = if s.is_null() { String::new() } else { std::ffi::CStr::from_ptr(s).to_string_lossy().trim().to_string() };
                Some(Weapon { hash: h, kind: kind_of(group), name })
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let presets = if v.iter().any(|w| w.name.is_empty()) { variants(g) } else { Vec::new() };
    let names = preset_names();
    v.retain_mut(|w| {
        if !w.name.is_empty() {
            return true;
        }
        let Some(words) = presets.iter().filter(|p| p.weapon == w.hash).find_map(|p| names.get(&p.preset)).map(|s| s.split('_').skip(1).take(2).map(str::to_string).collect::<Vec<_>>()) else {
            return false;
        };
        if w.kind == KINDS.len() - 1 {
            w.kind = kind_of_class(&words[0], words.get(1).map_or("", String::as_str));
        }
        let s = words.join(" ");
        w.name = s[..1].to_uppercase() + &s[1..];
        true
    });
    v.sort_by(|a, c| (a.kind, &a.name).cmp(&(c.kind, &c.name)));
    let base: Vec<String> = v.iter().map(|w| w.name.clone()).collect();
    for (i, w) in v.iter_mut().enumerate() {
        if base.iter().filter(|b| **b == base[i]).count() > 1 {
            w.name = format!("{} ({})", base[i], base[..i].iter().filter(|b| **b == base[i]).count() + 1);
        }
    }
    log!("weapons: {} in the game's list", v.len());
    *LIST.lock().unwrap() = v.clone();
    v
}

const PRESET_STORE: u64 = 0x0AAE_38B8;
const PRESET_STORE_VT: u64 = 0x063E_A040;
const DEF_POOL: u64 = 0x0AB8_3EC0;

#[derive(Clone)]
pub struct Variant {
    pub weapon: u32,
    pub preset: u32,
    pub label: Option<String>,
    pub special: bool,
}

const SPECIAL: [&str; 4] = ["reward", "character", "bonus", "mission"];
pub const CATEGORIES: [(&str, &str); 9] = [
    ("reward", "Reward"),
    ("character", "Character"),
    ("bonus", "Bonus"),
    ("mission", "Mission"),
    ("standard", "Standard"),
    ("ambient", "NPC"),
    ("shop", "Shop"),
    ("short", "Short"),
    ("debug", "Debug"),
];

fn preset_names() -> std::collections::HashMap<u32, String> {
    crate::props::data_text("weapon-presets.txt")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once(' ').and_then(|(h, n)| Some((u32::from_str_radix(h, 16).ok()?, n.trim().to_string()))))
        .collect()
}

pub fn variants(g: &Game) -> Vec<Variant> {
    let b = g.base;
    let ptr = |a: u64| read::<u64>(a).filter(|&v| crate::mem::ptr_ok(v));
    let Some(store) = ptr(b + PRESET_STORE).filter(|&s| read::<u64>(s) == Some(b + PRESET_STORE_VT)) else {
        log!("weapons: preset store not as expected");
        return Vec::new();
    };
    let (Some(n), Some(offs), Some(pool)) = (read::<u32>(store + 0x14), ptr(store + 0x18), ptr(b + DEF_POOL)) else { return Vec::new() };
    let names = preset_names();
    let mut v = Vec::new();
    for i in 0..u64::from(n.min(4096)) {
        let Some(def) = read::<u32>(offs + 4 * i).map(|o| pool + u64::from(o)) else { continue };
        if read::<u8>(def + 0x19) == Some(0) {
            continue;
        }
        let Some(data) = ptr(def + 0x10) else { continue };
        let (Some(preset), Some(weapon), own) = (read::<u32>(data + 8), read::<u32>(data + 0xC), read::<u32>(data + 0x10).is_some_and(|x| x != 0)) else { continue };
        let name = names.get(&preset);
        let label = name.and_then(|s| {
            let t: Vec<&str> = s.split('_').collect();
            let first = *t.get(3)?;
            let rest: Vec<String> = t[4..].iter().map(|w| w.trim_start_matches('0').to_string()).filter(|w| !w.is_empty()).collect();
            let first = CATEGORIES.iter().find(|c| c.0 == first).map_or_else(|| first[..1].to_uppercase() + &first[1..], |c| tr(c.1).to_string());
            Some(format!("{first} {}", rest.join(" ")).trim().to_string())
        });
        let special = own || name.is_some_and(|s| s.split('_').nth(3).is_some_and(|c| SPECIAL.contains(&c)));
        v.push(Variant { weapon, preset, label, special });
    }
    v
}

pub fn item_text(g: &Game, h: u32) -> String {
    let b = g.base;
    if ![NAME_LABEL, TEXT_GET_STRING].iter().all(|f| code_ok(b, f)) {
        return String::new();
    }
    crate::gamethread::call(move || unsafe {
        let label: unsafe extern "system" fn(u32, *mut u32, u8) -> u8 = std::mem::transmute(b + NAME_LABEL.0);
        let text: unsafe extern "system" fn(u32, u8) -> *const std::ffi::c_char = std::mem::transmute(b + TEXT_GET_STRING.0);
        let mut l = h;
        let ok = label(h, &mut l, 0);
        let s = text(l, 1);
        format!("ok {ok} label {l:08x} '{}'", if s.is_null() { String::new() } else { std::ffi::CStr::from_ptr(s).to_string_lossy().into_owned() })
    })
    .unwrap_or_default()
}

fn name(g: &Game, w: u32) -> String {
    list(g).into_iter().find(|x| x.hash == w).map_or(format!("{w:08x}"), |x| x.name)
}

const HAS_PED_GOT_WEAPON: u64 = 0x770B_D743_7213_4FD0;
const GET_PED_AMMO_TYPE_FROM_WEAPON: u64 = 0xCD94_608B_8015_2C74;
const GET_PED_AMMO_BY_TYPE: u64 = 0xAA86_B93E_C62D_DFCE;
const SET_PED_AMMO_BY_TYPE: u64 = 0xEE18_9281_A02E_1E0F;
const GET_MAX_AMMO: u64 = 0x85DF_36CC_23E9_EDD3;
const REMOVE_WEAPON_FROM_PED: u64 = 0xFF80_3F19_DF75_E777;
const GET_CURRENT_PED_WEAPON: u64 = 0x465F_E2AB_C578_1BB4;
const SET_WEAPON_SOOT: u64 = 0x1327_1B19_192B_EE83;
const SET_WEAPON_DIRT: u64 = 0x7340_6ED1_1F40_30B6;
const SET_WEAPON_RUST: u64 = 0xD24B_F2C8_F2E8_7588;
const SET_WEAPON_NEVER_DEGRADE: u64 = 0x778A_1EDA_835E_6355;
const START_SHAPE_TEST_LOS_PROBE_SYNC: u64 = 0x5CE1_AA79_C886_F927;
const GET_SHAPE_TEST_RESULT: u64 = 0xAEF7_04E2_1217_5383;
const ADD_EXPLOSION: u64 = 0x6256_DACF_8290_A709;
const AMMO_REASON: u64 = 0x4EB1_D11A;

fn me() -> Option<[u64; 2]> {
    native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn ammo_type(p: [u64; 2], w: u32) -> u64 {
    native(GET_PED_AMMO_TYPE_FROM_WEAPON, &[p[0], p[1], u64::from(w)]).map_or(0, |r| r[0] & 0xffff_ffff)
}

fn set_rounds(p: [u64; 2], w: u32, rounds: Option<u32>) {
    let ty = ammo_type(p, w);
    let mut max = 0u64;
    native(GET_MAX_AMMO, &[p[0], p[1], &raw mut max as u64, u64::from(w)]);
    let n = rounds.unwrap_or(max as u32);
    if ty != 0 && n > 0 {
        native(SET_PED_AMMO_BY_TYPE, &[p[0], p[1], ty, u64::from(n), AMMO_REASON]);
    }
}

fn carried(g: &Game) -> Vec<u32> {
    let all: Vec<u32> = list(g).iter().map(|w| w.hash).collect();
    crate::scriptthread::call(move || {
        let Some(p) = me() else { return Vec::new() };
        all.into_iter().filter(|&w| native(HAS_PED_GOT_WEAPON, &[p[0], p[1], u64::from(w), 0xffff_ffff, 0]).is_some_and(|r| r[0] & 0xff != 0)).collect()
    })
    .unwrap_or_default()
}

pub static CARRY: AtomicBool = AtomicBool::new(false);
const CARRY_FIELDS: [u64; 7] = [0x244, 0x238, 0x234, 0x240, 0x23C, 0x250, 0x24C];
const LIFT: i32 = 0x100;

fn lift(g: &Game, on: bool) -> bool {
    let (b, Some(ped)) = (g.base, crate::game::player_ped(g).ok()) else { return false };
    if !code_ok(b, &INVENTORY_GET) {
        return false;
    }
    let id = read::<u32>(ped + 0x9c).unwrap_or(0);
    crate::gamethread::call(move || unsafe {
        let get: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(b + INVENTORY_GET.0);
        let inv = get(id);
        if !crate::mem::ptr_ok(inv) {
            return false;
        }
        for f in CARRY_FIELDS {
            let at = (inv + 0x190 + f) as *mut i32;
            let v = *at;
            let base = match v {
                0..LIFT => v,
                LIFT..0x200 => v - LIFT,
                _ => continue,
            };
            *at = if on { base + LIFT } else { base };
        }
        true
    })
    .unwrap_or(false)
}

pub fn toggle_carry(g: &Game) -> String {
    let on = !CARRY.load(Ordering::Relaxed);
    if !lift(g, on) {
        return tr("The weapon limit was not changed (no inventory)").into();
    }
    CARRY.store(on, Ordering::Relaxed);
    if on { tr("Carry every weapon: on").into() } else { tr("Carry every weapon: off (the game's limit again)").into() }
}

fn ensure_carry(g: &Game) -> Option<&'static str> {
    let first = !CARRY.swap(true, Ordering::Relaxed);
    lift(g, true);
    first.then(|| tr("Carry limit lifted so every weapon fits"))
}

pub static ROUNDS: F32 = F32::new(250.0);

fn give_with(g: &Game, w: u32, preset: u32, rounds: Option<u32>) -> bool {
    let ok = crate::people::give_one(g, w, preset, 0).is_some_and(|r| r != 0) || crate::people::give_one(g, w, preset, 2 << 32).is_some_and(|r| r != 0);
    let n = rounds.unwrap_or(ROUNDS.get() as u32);
    crate::scriptthread::call(move || {
        if let Some(p) = me() {
            set_rounds(p, w, Some(n));
        }
    });
    ok
}

pub fn pick(g: &Game, w: u32, preset: u32) -> String {
    let first = ensure_carry(g);
    let ok = give_with(g, w, preset, None);
    crate::people::equip(w);
    let n = name(g, w);
    let msg = if ok { tr("{name}: {n} rounds").replacen("{name}", &n, 1).replacen("{n}", &(ROUNDS.get() as u32).to_string(), 1) } else { tr("Not done: the game did not give {name}").replacen("{name}", &n, 1) };
    log!("weapons: pick {w:08x} preset {preset:08x} {n}: {ok}");
    first.map_or(msg.clone(), |t| format!("{msg}. {t}"))
}

static SAVED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

pub fn saved_count() -> usize {
    SAVED.lock().unwrap().len()
}

pub fn save(g: &Game) -> String {
    let have = carried(g);
    if have.is_empty() {
        return tr("You carry no weapons; what was saved before is kept").into();
    }
    let set = crate::scriptthread::call(move || {
        let Some(p) = me() else { return Vec::new() };
        have.into_iter().map(|w| (w, native(GET_PED_AMMO_BY_TYPE, &[p[0], p[1], ammo_type(p, w)]).map_or(0, |r| r[0] as u32))).collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let n = set.len();
    *SAVED.lock().unwrap() = set;
    crate::settings::save();
    tr("Saved {n} weapons").replacen("{n}", &n.to_string(), 1)
}

pub fn restore(g: &Game) -> String {
    let set = SAVED.lock().unwrap().clone();
    if set.is_empty() {
        return tr("No saved weapons yet: use Save my weapons first").into();
    }
    remove_all(g);
    ensure_carry(g);
    let mut left = usize::MAX;
    for _ in 0..10 {
        crate::nap(std::time::Duration::from_millis(300));
        let now = carried(g).len();
        if now >= left {
            break;
        }
        left = now;
    }
    let have = carried(g);
    for &(w, r) in &set {
        if have.contains(&w) {
            crate::scriptthread::call(move || me().map(|p| set_rounds(p, w, Some(r.max(1)))));
        } else {
            give_with(g, w, 0, Some(r.max(1)));
        }
    }
    let now = carried(g);
    let given = set.iter().filter(|(w, _)| now.contains(w)).count();
    log!("weapons: gave back {given} of {}", set.len());
    if given == set.len() {
        tr("Gave back {n} saved weapons").replacen("{n}", &given.to_string(), 1)
    } else {
        tr("Gave back {n} of {m} saved weapons").replacen("{n}", &given.to_string(), 1).replacen("{m}", &set.len().to_string(), 1)
    }
}

pub fn refill(g: &Game) -> String {
    let have = carried(g);
    let n = have.len();
    crate::scriptthread::call(move || {
        if let Some(p) = me() {
            for w in have {
                set_rounds(p, w, None);
            }
        }
    });
    crate::player::top_up(g);
    tr("Refilled {n} weapons").replacen("{n}", &n.to_string(), 1)
}

pub fn remove_all(g: &Game) -> String {
    let have = carried(g);
    let n = have.len();
    crate::scriptthread::call(move || {
        if let Some(p) = me() {
            for w in have {
                native(REMOVE_WEAPON_FROM_PED, &[p[0], p[1], u64::from(w)]);
            }
        }
    });
    tr("Took {n} weapons away").replacen("{n}", &n.to_string(), 1)
}

pub fn clean() -> String {
    let ok = crate::scriptthread::call(|| {
        let p = me()?;
        let mut w = [0u64; 4];
        native(GET_CURRENT_PED_WEAPON, &[p[0], p[1], w.as_mut_ptr() as u64, 0, 0]).filter(|r| r[0] & 0xff != 0 && w[0] as u32 != 0x5595_784F)?;
        for c in [SET_WEAPON_SOOT, SET_WEAPON_DIRT, SET_WEAPON_RUST] {
            native(c, &[p[0], p[1], f(0.0)]);
        }
        Some(())
    })
    .flatten();
    if ok.is_some() { tr("Weapon cleaned").into() } else { tr("Hold a weapon first").into() }
}

pub static NO_WEAR: AtomicBool = AtomicBool::new(false);
static MARKED: AtomicU64 = AtomicU64::new(0);

pub fn toggle_wear() -> String {
    let on = !NO_WEAR.fetch_xor(true, Ordering::Relaxed);
    MARKED.store(0, Ordering::Relaxed);
    crate::scriptthread::call(move || {
        if let Some(p) = me() {
            native(SET_WEAPON_NEVER_DEGRADE, &[p[0], p[1], u64::from(on)]);
        }
    });
    if on { tr("No weapon wear: on").into() } else { tr("No weapon wear: off").into() }
}

pub static NO_SPREAD: AtomicBool = AtomicBool::new(false);

fn patch_spread(b: u64, on: bool) -> bool {
    let at = b + SPREAD_CALL;
    let Some(now) = read::<u64>(at) else { return false };
    let mut bytes = now.to_le_bytes();
    let (from, to) = if on { (SPREAD_ORIG, SPREAD_ZERO) } else { (SPREAD_ZERO, SPREAD_ORIG) };
    if bytes[..5] == to {
        return true;
    }
    if bytes[..5] != from {
        log!("weapons: no spread off, unexpected code {:02x?}", &bytes[..5]);
        return false;
    }
    bytes[..5].copy_from_slice(&to);
    unsafe { crate::vmhook::store_code(at, u64::from_le_bytes(bytes)) }
}

pub fn toggle_spread(g: &Game) -> String {
    let on = !NO_SPREAD.load(Ordering::Relaxed);
    if !patch_spread(g.base, on) {
        return tr("Not done: the game's code is not as expected").into();
    }
    NO_SPREAD.store(on, Ordering::Relaxed);
    if on { tr("No bullet spread: on").into() } else { tr("No bullet spread: off").into() }
}

pub static TELEPORT: AtomicBool = AtomicBool::new(false);
pub static NUKE: AtomicBool = AtomicBool::new(false);
pub static FUN: AtomicUsize = AtomicUsize::new(0);
pub const FUN_KINDS: [(&str, u64); 5] = [("Off", 0), ("Fire", 2), ("Explosion", 0), ("Water", 10), ("Firework", 21)];

pub static REACH: F32 = F32::new(250.0);
pub static NUKE_SIZE: F32 = F32::new(1.0);
pub static NUKE_GAP: F32 = F32::new(1.5);
pub static FUN_GAP: F32 = F32::new(0.25);
pub static FUN_NEAR: F32 = F32::new(6.0);
const NUKE_KIND: u64 = 55;
const NUKE_MIN: f32 = 30.0;
static NEXT_NUKE: AtomicU64 = AtomicU64::new(0);
static NEXT_FUN: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

pub fn toggle_teleport() -> String {
    let on = !TELEPORT.fetch_xor(true, Ordering::Relaxed);
    if on { tr("Teleport gun: on").into() } else { tr("Teleport gun: off").into() }
}

pub fn toggle_nuke() -> String {
    let on = !NUKE.fetch_xor(true, Ordering::Relaxed);
    if on { tr("Nuke bullets: on. Shoot far away, or switch Invincible on: the blast reaches far.").into() } else { tr("Nuke bullets: off").into() }
}

pub fn step_fun(up: bool) -> String {
    let n = FUN_KINDS.len();
    let k = (FUN.load(Ordering::Relaxed) + if up { 1 } else { n - 1 }) % n;
    FUN.store(k, Ordering::Relaxed);
    format!("{}: {}", tr("Fun guns"), tr(FUN_KINDS[k].0))
}

pub fn fun_label() -> String {
    format!("{}: {}", tr("Fun guns"), tr(FUN_KINDS[FUN.load(Ordering::Relaxed) % FUN_KINDS.len()].0))
}

#[repr(C, align(16))]
struct V4([f32; 4]);

fn probe(p: [u64; 2], from: [f32; 3], to: [f32; 3]) -> Option<([f32; 3], [u64; 2])> {
    let (a, b) = (crate::scriptthread::v3(from), crate::scriptthread::v3(to));
    let test = native(START_SHAPE_TEST_LOS_PROBE_SYNC, &[a[0], a[1], b[0], b[1], 0xffff_ffff, p[0], p[1], 0])?[0] & 0xffff_ffff;
    let (mut hit, mut end, mut normal, mut ent) = (0u64, V4([0.0; 4]), V4([0.0; 4]), [0u64; 2]);
    let r = native(GET_SHAPE_TEST_RESULT, &[test, &raw mut hit as u64, &raw mut end as u64, &raw mut normal as u64, ent.as_mut_ptr() as u64, 0])?;
    (r[0] as u32 == 2 && hit & 0xff != 0).then(|| ([end.0[0], end.0[1], end.0[2]], ent))
}

pub fn aim(g: &Game) -> String {
    let Some((from, dir)) = crate::esp::view(g) else { return "no camera".into() };
    let to = [from[0] + dir[0] * 250.0, from[1] + dir[1] * 250.0, from[2] + dir[2] * 250.0];
    let hit = crate::scriptthread::call(move || me().and_then(|p| probe(p, from, to)).map(|(at, e)| (at, e, e[0] != 0 && native(IS_ENTITY_A_VEHICLE, &e).is_some_and(|r| r[0] & 0xff != 0)))).flatten();
    format!("camera {from:?} dir {dir:?} hit {hit:x?} me {:?}", crate::game::player_ped(g).ok().and_then(crate::game::world_position))
}

pub fn seat_near(g: &Game, out: bool) -> String {
    if out {
        return format!("{:?}", crate::scriptthread::call(|| me().map(|p| native(0xC090_DDB8_AFB2_AB20, &[p[0], p[1], 0, 0]))));
    }
    let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return "no player".into() };
    let Some(v) = crate::spawn::vehicles_near(g, [p[0], p[1]], 6.0).into_iter().next() else { return "no vehicle within 6 m".into() };
    let base = g.base;
    crate::scriptthread::call(move || me().map(|p| format!("{:?}", seat_in(p, crate::scriptthread::handle_of(base, v))))).flatten().unwrap_or_default()
}

pub fn aim_seat(g: &Game) -> String {
    let Some((from, dir)) = crate::esp::view(g) else { return "no camera".into() };
    let to = [from[0] + dir[0] * 250.0, from[1] + dir[1] * 250.0, from[2] + dir[2] * 250.0];
    crate::scriptthread::call(move || {
        let p = me()?;
        let (_, e) = probe(p, from, to)?;
        (e[0] != 0 && native(IS_ENTITY_A_VEHICLE, &e).is_some_and(|r| r[0] & 0xff != 0)).then(|| format!("{:?}", seat_in(p, e)))
    })
    .flatten()
    .unwrap_or_else(|| "no vehicle in view".into())
}

const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const SET_PED_KEEP_TASK: u64 = 0xF043_FD10_68E2_C789;
const IS_ENTITY_A_VEHICLE: u64 = 0xA033_13B3_3C26_950B;
const VEHICLE_SEAT_OCCUPANT: u64 = 0x8F49_AC99_44BF_22DD;
const GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS: u64 = 0xEA19_D1F9_563A_A0E3;
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;

#[derive(Debug)]
enum Seat {
    Driver,
    Passenger,
    Full,
}

fn seat_in(p: [u64; 2], v: [u64; 2]) -> Seat {
    let empty = |s: u64| native(VEHICLE_SEAT_OCCUPANT, &[v[0], v[1], s]).is_some_and(|r| r[0] == 0);
    let passengers = native(GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS, &v).map_or(0, |r| (r[0] as u32 as i32).clamp(0, 16) as u64);
    for s in std::iter::once(u64::from(u32::MAX)).chain(0..passengers) {
        if let Some(o) = native(VEHICLE_SEAT_OCCUPANT, &[v[0], v[1], s]).filter(|r| r[0] != 0) {
            native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[o[0], o[1], 1]);
            native(SET_PED_KEEP_TASK, &[o[0], o[1], 1]);
        }
    }
    let inside = || native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).is_some_and(|r| r[1] == v[1] && r[1] != 0);
    for (seat, kind) in std::iter::once((u64::from(u32::MAX), Seat::Driver)).chain((0..passengers).map(|s| (s, Seat::Passenger))) {
        if !empty(seat) {
            continue;
        }
        native(SET_PED_INTO_VEHICLE, &[p[0], p[1], v[0], v[1], seat]);
        if inside() {
            return kind;
        }
    }
    Seat::Full
}

fn on_shot(g: &Game) {
    let (tp, nuke, fun, wear) = (TELEPORT.load(Ordering::Relaxed), NUKE.load(Ordering::Relaxed), FUN.load(Ordering::Relaxed), NO_WEAR.load(Ordering::Relaxed));
    if !(tp || nuke || fun != 0 || wear) {
        return;
    }
    let now = now_ms();
    let nuke = nuke && now >= NEXT_NUKE.load(Ordering::Relaxed);
    let fun = if fun != 0 && now >= NEXT_FUN.load(Ordering::Relaxed) { fun } else { 0 };
    let view = if tp || nuke || fun != 0 { crate::esp::view(g) } else { None };
    let (reach, size, near) = (REACH.get().clamp(1.0, 5000.0), NUKE_SIZE.get().max(0.05), FUN_NEAR.get());
    let mine = crate::game::player_ped(g).ok().and_then(crate::game::world_position);
    let hit = crate::scriptthread::call(move || {
        let p = me()?;
        if wear {
            let mut w = [0u64; 4];
            native(GET_CURRENT_PED_WEAPON, &[p[0], p[1], w.as_mut_ptr() as u64, 0, 0]);
            if w[0] != 0 && MARKED.swap(w[0], Ordering::Relaxed) != w[0] {
                native(SET_WEAPON_NEVER_DEGRADE, &[p[0], p[1], 1]);
            }
        }
        let (from, dir) = view?;
        let to = [from[0] + dir[0] * reach, from[1] + dir[1] * reach, from[2] + dir[2] * reach];
        let (at, ent) = probe(p, from, to)?;
        let boom = |at: [f32; 3], kind: u64, shake: f32| {
            let v = crate::scriptthread::v3(at);
            native(ADD_EXPLOSION, &[v[0], v[1], kind, f(1.0), 1, 0, f(shake)]);
        };
        let d = mine.map_or(f32::MAX, |m: [f32; 3]| ((at[0] - m[0]).powi(2) + (at[1] - m[1]).powi(2) + (at[2] - m[2]).powi(2)).sqrt());
        if nuke && d > NUKE_MIN * size {
            NEXT_NUKE.store(now + (NUKE_GAP.get().max(0.0) * 1000.0) as u64, Ordering::Relaxed);
            boom(at, NUKE_KIND, 1.0);
            for k in 0..8 {
                let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                boom([at[0] + 12.0 * size * c, at[1] + 12.0 * size * s, at[2]], NUKE_KIND, 0.5);
            }
        }
        if fun != 0 && d > near {
            NEXT_FUN.store(now + (FUN_GAP.get().max(0.0) * 1000.0) as u64, Ordering::Relaxed);
            boom(at, FUN_KINDS[fun % FUN_KINDS.len()].1, 0.2);
        }
        let car = (tp && ent[0] != 0 && native(IS_ENTITY_A_VEHICLE, &ent).is_some_and(|r| r[0] & 0xff != 0)).then(|| seat_in(p, ent));
        Some((at, dir, car))
    })
    .flatten();
    let hit = match hit {
        Some((at, dir, None)) if tp && let Some((from, _)) = view => {
            let till = ((at[0] - from[0]).powi(2) + (at[1] - from[1]).powi(2) + (at[2] - from[2]).powi(2)).sqrt() + 3.0;
            let mid = [from[0] + dir[0] * till / 2.0, from[1] + dir[1] * till / 2.0];
            let near = crate::spawn::vehicles_near(g, mid, till / 2.0 + 3.0)
                .into_iter()
                .filter_map(|v| {
                    let q = crate::game::world_position(v)?;
                    let d = [q[0] - from[0], q[1] - from[1], q[2] - from[2]];
                    let along = d[0] * dir[0] + d[1] * dir[1] + d[2] * dir[2];
                    let off = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] - along * along).max(0.0).sqrt();
                    let mine = mine.is_some_and(|m| (q[0] - m[0]).hypot(q[1] - m[1]) < 4.0);
                    (along > 0.0 && along < till && off < 2.5 && !mine).then_some((v, along))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0);
            let base = g.base;
            let seat = near.and_then(|v| crate::scriptthread::call(move || me().map(|p| seat_in(p, crate::scriptthread::handle_of(base, v)))).flatten());
            Some((at, dir, seat))
        }
        h => h,
    };
    if let Some((_, _, Some(seat))) = &hit {
        log!("weapons: teleport gun hit a vehicle: {seat:?}");
        match seat {
            Seat::Driver => crate::menu::toast(tr("Teleport gun: in the driver's seat")),
            Seat::Passenger => crate::menu::toast(tr("Teleport gun: in a passenger seat")),
            Seat::Full => crate::menu::toast(tr("Teleport gun: no free seat in that vehicle, so next to it")),
        }
        if !matches!(seat, Seat::Full) {
            return;
        }
    }
    if tp && let Some((at, dir, _)) = hit {
        let to = [at[0] - dir[0], at[1] - dir[1], at[2] + 0.5];
        if let Ok(ped) = crate::game::player_ped(g) {
            let (ent, _) = crate::menu::carried(g, ped);
            let z = crate::spawn::ground_z(g, to[0], to[1], to[2] + 2.0).filter(|z| (z - to[2]).abs() < 3.0).map_or(to[2], |z| z + 0.1);
            crate::menu::left(g, ent);
            crate::spawn::teleport(g, ent, [to[0], to[1], z]);
        }
    }
}

const WEAPON_MGR: (u64, [u8; 8]) = (0x04F3_A1D0, [0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d]);
const SET_WEAPONS_ENABLED: (u64, [u8; 8]) = (0x04AA_44C0, [0x53, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8b, 0x01]);
static GAME: Mutex<Option<Game>> = Mutex::new(None);

pub fn keep_armed(ped: [u64; 2]) {
    let Some(g) = *GAME.lock().unwrap() else { return };
    let b = g.base;
    let Ok(p) = crate::game::player_ped(&g) else { return };
    if !code_ok(b, &WEAPON_MGR) || !code_ok(b, &SET_WEAPONS_ENABLED) {
        return;
    }
    unsafe {
        let wm_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(b + WEAPON_MGR.0);
        let wm = wm_of(read::<u32>(p + 0x9c).unwrap_or(0));
        if wm == 0 || read::<u8>(wm + 0x1454).is_none_or(|v| v & 0x20 != 0) {
            return;
        }
        let set: unsafe extern "system" fn(*const [u64; 2], u64) = std::mem::transmute(b + SET_WEAPONS_ENABLED.0);
        set(&ped, 1);
    }
    log!("weapons: weapons were disabled for the player; enabled again (Weapons anywhere)");
}

pub fn install(g: &Game) {
    *GAME.lock().unwrap() = Some(*g);
    BASE.store(g.base, Ordering::Relaxed);
    crate::events::on(g, crate::events::Event::PlayerShot, on_shot);
    if NO_SPREAD.load(Ordering::Relaxed) && !patch_spread(g.base, true) {
        NO_SPREAD.store(false, Ordering::Relaxed);
    }
}

static BASE: AtomicU64 = AtomicU64::new(0);

pub fn remove() {
    let b = BASE.load(Ordering::Relaxed);
    if b != 0 && NO_SPREAD.load(Ordering::Relaxed) {
        patch_spread(b, false);
    }
}

pub fn reset() {
    remove();
    for s in [&NO_SPREAD, &NO_WEAR, &TELEPORT, &NUKE] {
        s.store(false, Ordering::Relaxed);
    }
    FUN.store(0, Ordering::Relaxed);
}

pub fn to_settings() -> String {
    let saved = SAVED.lock().unwrap().iter().map(|(w, r)| format!("{w:08x}:{r}")).collect::<Vec<_>>().join(",");
    format!("weapons.saved={saved}\nweapons.no_spread={}\nweapons.no_wear={}\nweapons.fun={}\n", u8::from(NO_SPREAD.load(Ordering::Relaxed)), u8::from(NO_WEAR.load(Ordering::Relaxed)), FUN.load(Ordering::Relaxed))
}

pub fn from_settings(text: &str) {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    *SAVED.lock().unwrap() = get("weapons.saved")
        .unwrap_or("")
        .split(',')
        .filter_map(|x| x.split_once(':').and_then(|(w, r)| Some((u32::from_str_radix(w, 16).ok()?, r.parse().ok()?))))
        .collect();
    NO_SPREAD.store(get("weapons.no_spread") == Some("1"), Ordering::Relaxed);
    NO_WEAR.store(get("weapons.no_wear") == Some("1"), Ordering::Relaxed);
    FUN.store(get("weapons.fun").and_then(|v| v.parse().ok()).filter(|&k| k < FUN_KINDS.len()).unwrap_or(0), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        *SAVED.lock().unwrap() = vec![(0x6390_0e61, 250), (0x1fef_3cbd, 3)];
        FUN.store(3, Ordering::Relaxed);
        let s = to_settings();
        SAVED.lock().unwrap().clear();
        FUN.store(0, Ordering::Relaxed);
        from_settings(&s);
        assert_eq!(*SAVED.lock().unwrap(), vec![(0x6390_0e61, 250), (0x1fef_3cbd, 3)]);
        assert_eq!(FUN.load(Ordering::Relaxed), 3);
        assert_eq!(kind_of(0x451B_04BC), 6);
        assert_eq!(kind_of(1), KINDS.len() - 1);
    }
}
