// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const NAMES: [&str; 56] = [
    "No reload",
    "No ragdoll",
    "No fall damage",
    "Infinite focus",
    "Explosion-proof",
    "People",
    "Traffic",
    "Unlimited nitrous",
    "Retired: more power",
    "Police ignore me",
    "Explosive ammo",
    "Invincible vehicle",
    "Auto-repair vehicle",
    "Always clean vehicle",
    "Slow motion",
    "Freeze time of day",
    "Fast health regen",
    "Everyone ignores me",
    "Stagger-proof",
    "Bulletproof",
    "Fireproof",
    "Infinite fuel",
    "No rain",
    "Noclip",
    "Weapons anywhere",
    "Lock relationship (max)",
    "Lock suspect stars",
    "Skip cutscenes",
    "Auto-skip checkpoint on fail",
    "First person",
    "No wallet limit",
    "Speedometer",
    "Fast run",
    "See-through me",
    "Aggressive traffic",
    "Free camera",
    "Hide HUD",
    "Fire ammo",
    "Super strength",
    "Fly (jetpack)",
    "Riot",
    "Anyone can die",
    "No black bars",
    "Vignette",
    "Hide prompts",
    "No trains",
    "No boats",
    "No random police",
    "NPCs hostile and armed",
    "Random NPC weapons",
    "Random vehicles",
    "Also aircraft",
    "Also boats",
    "Position & FPS",
    "Fast-forward the opening",
    "No lower detail",
];
pub(crate) const AMMO: usize = 0;
/// Set = do not add Lucia's lower detail on clothes-off (the menu shows it inverted: "Add lower detail").
pub const NO_LOWER: usize = 55;
const RAGDOLL: usize = 1;
const FALL: usize = 2;
const FOCUS: usize = 3;
const PROOFS: usize = 4;
const GHOST: usize = 5;
const TRAFFIC: usize = 6;
const NITROUS: usize = 7;
pub const POWER: usize = 8;
const WANTED: usize = 9;
const EXPLOSIVE: usize = 10;
const CAR_GOD: usize = 11;
const CAR_FIX: usize = 12;
const CAR_CLEAN: usize = 13;
pub const SLOWMO: usize = 14;
pub(crate) const FREEZE: usize = 15;
const REGEN: usize = 16;
const IGNORED: usize = 17;
const STAGGER: usize = 18;
const BULLET: usize = 19;
const FIRE: usize = 20;
const FUEL: usize = 21;
const NO_RAIN: usize = 22;
pub const NOCLIP: usize = 23;
const ARMED: usize = 24;
pub const BOND: usize = 25;
const CRIME: usize = 26;
const SKIP: usize = 27;
const FAIL_SKIP: usize = 28;
pub(crate) const FIRST_PERSON: usize = 29;
pub const WALLET: usize = 30;
const SPEEDO: usize = 31;
pub const FAST_RUN: usize = 32;
pub const SEE_THROUGH: usize = 33;
pub const AGGRO: usize = 34;
const FREECAM: usize = 35;
const HIDE_HUD: usize = 36;
const FIRE_AMMO: usize = 37;
const STRENGTH: usize = 38;
pub const JETPACK: usize = 39;
pub const RIOT: usize = 40;
pub const ANYONE_DIES: usize = 41;
const NO_BARS: usize = 42;
pub const VIGNETTE_BIT: usize = 43;
pub const HIDE_PROMPTS: usize = 44;
pub const NO_TRAINS: usize = 45;
const NO_BOATS: usize = 46;
const NO_COPS: usize = 47;
pub const HOSTILE: usize = 48;
pub const CHAOS_WEAPONS: usize = 49;
pub const CHAOS_CARS: usize = 50;
pub const CHAOS_AIR: usize = 51;
pub const CHAOS_BOATS: usize = 52;
pub const POS_FPS: usize = 53;
pub const FAST_OPENING: usize = 54;
pub static DEV_OFF: AtomicU32 = AtomicU32::new(0);
pub const DEV_SPEEDO: u32 = 1;
pub const DEV_ALPHA: u32 = 2;
pub const DEV_TRAFFIC: u32 = 4;
pub const DEV_CAM: u32 = 8;
pub const DEV_HUD: u32 = 16;
pub const DEV_LOOT: u32 = 32;
pub const DEV_STRENGTH: u32 = 128;
pub const DEV_JET: u32 = 256;
pub const DEV_JIGGLE: u32 = 512;
pub const DEV_RIOT: u32 = 1024;
pub const DEV_DIE: u32 = 2048;
pub const DEV_BARS: u32 = 8192;
pub const DEV_VIGNETTE: u32 = 16384;
pub fn dev_off(bit: u32) -> bool {
    DEV_OFF.load(Ordering::Relaxed) & bit != 0
}
const GET_ENTITY_SPEED: u64 = 0x5ACC_207E_0494_5AEF;
const SET_ENTITY_ALPHA: u64 = 0xE261_8458_F208_96D4;
const RESET_ENTITY_ALPHA: u64 = 0xB886_2654_8BB4_610B;
const SEE_THROUGH_ALPHA: u64 = 110;
pub static SPEED: AtomicU32 = AtomicU32::new(0x7fc0_0000);
static INFO: std::sync::Mutex<Option<(String, Instant, u32)>> = std::sync::Mutex::new(None);
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const GET_CLOCK_MINUTES: u64 = 0x47DC_2440_B1E9_DDCE;
static TOP_SPEED: AtomicU32 = AtomicU32::new(0);
static GAME_FIRST_PERSON: AtomicBool = AtomicBool::new(false);
const GET_VEHICLE_ESTIMATED_MAX_SPEED: u64 = 0x6EAD_60F4_01AD_0CBB;
const IS_FIRST_PERSON_CAMERA_ACTIVE: u64 = 0xE391_F2AC_5DB3_E2CB;
const CAM_SETTINGS: u64 = 0x0507_3C20;
const CAM_REQUEST_VIEW: u64 = 0x041F_8D60;
const IS_IN_GAMEPLAY_CAM_VIEW_MODE: u64 = 0xBCEC_0400_5EA6_1048;
const CLEAR_GAMEPLAY_CAM_SCRIPT_STATE: u64 = 0x94C7_B901_D0D1_98CD;
const SET_GAMEPLAY_CAM_BASE_VIEW_MODE: u64 = 0x9A7E_E6A1_D666_1AD0;
static VIEW_MODE: AtomicU32 = AtomicU32::new(1);
pub static FIRST_PERSON_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const IS_CUTSCENE_PLAYING: u64 = 0x5729_0336_25ED_A6F2;
const SET_CONTROL_VALUE_NEXT_FRAME: u64 = 0x045C_4FA1_175D_A798;
const INPUT_SKIP_CUTSCENE: u64 = 0xCDC4_E4E9;
static SCENE_AT: AtomicU64 = AtomicU64::new(0);
const IS_WEAPON_SELECTION_DISABLED: u64 = 0x1DCC_2C16_FEAF_F6BF;
const ENABLE_WEAPON_SELECTION: u64 = 0xF3EC_1BE5_8156_9450;
const DISABLE_PLAYER_FIRING: u64 = 0x2A06_0376_D68F_6D60;

const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const SET_PED_INFINITE_AMMO_CLIP: u64 = 0x4943_58BE_0455_E1F9;
const SET_PED_CAN_RAGDOLL: u64 = 0xA95A_B1D5_4ED7_C88F;
const SET_PLAYER_DEFENSE_TYPE_MODIFIER: u64 = 0x1AC0_32FA_6C0B_6635;
const SET_PED_FALL_DAMAGE_SCALE: u64 = 0x904A_2993_EA9F_3327;
const SET_SPECIAL_ABILITY_METER: u64 = 0x74C5_D2DA_F356_C98E;
const SET_ENTITY_PROOFS: u64 = 0x9076_F447_0511_F663;
const EXPLOSION_PROOF: u64 = 4;
const BULLET_PROOF: u64 = 1;
const FIRE_PROOF: u64 = 2;
const PED_DENSITY: [u64; 3] = [0x20E1_0293_D13A_DD21, 0x1DF5_91DA_54F2_AAC0, 0x5E3F_C767_85AA_9EBC];
const TRAFFIC_DENSITY: [u64; 3] = [0x03D8_4ECC_9F9C_8B14, 0x6F1E_15F3_E06E_2BBB, 0x48E2_4B32_73B0_167D];
const SET_RANDOM_TRAINS: u64 = 0x817D_5675_EEA9_3911;
const SET_RANDOM_BOATS: u64 = 0xB1C9_2478_0BB2_BB92;
const SET_CREATE_RANDOM_COPS: u64 = 0xFDB2_AC92_EFD1_974D;
const HAS_NITROUS: u64 = 0xCAC4_3A3D_F623_52DD;
const FIT_NITROUS: u64 = 0xF8D9_720A_B963_3C40;
const SET_NITROUS_LEVEL: u64 = 0xF860_8BD9_6BB7_A1E7;
const SET_FIRE_AMMO: u64 = 0x080F_FE81_EDA3_499E;
const ABSOLVE_PED_BY_FACTION: u64 = 0xF617_1953_0675_1EC8;
const SET_WANTED_ACTION_INHIBITED: u64 = 0xC6E0_04E4_798B_2EC7;
const SET_ENTITY_INVINCIBLE: u64 = 0x3BD9_0347_5A3C_78C9;
const SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D;
// auto-repair skips a car whose door you opened while it is not damaged (SET_VEHICLE_FIXED shuts
// every door: /door and the door rows were undone within a second, round 26)
const GET_VEHICLE_DOOR_ANGLE_RATIO: u64 = 0x098A_5D55_219F_EBD4;
const GET_VEHICLE_BODY_HEALTH: u64 = 0x81CC_3E91_BDEE_C47A;
/// GTA VI reads engine and body health as a share: 1.0 is whole (read live in round 26).
const VEHICLE_FULL_HEALTH: f32 = 0.999;
const DOOR_OPEN_RATIO: f32 = 0.1;
const SET_VEHICLE_DIRT_LEVEL: u64 = 0x116E_A2F5_8A73_CB9F;
const SET_VEHICLE_MUD_LEVEL: u64 = 0x9B34_CD75_B2EA_1B68;
const SET_INTERIOR_DIRT_LEVEL: u64 = 0x5575_CDEB_38C8_B5A0;
const SET_VEHICLE_WET_LEVEL: u64 = 0x9042_E078_A554_4F60;
const TRIGGER_LOCALIZED_DIRT_AT_COORD: u64 = 0xB9B3_74CC_2F03_0170;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const RESET_ALL_VEHICLE_DIRT: u64 = 0x64F3_F111_0638_A77E;
const REMOVE_DECALS_FROM_VEHICLE: u64 = 0x28D1_EA2E_EAD3_4512;
const SET_VEHICLE_STRONG: u64 = 0x3607_7FC2_54CE_AAEA;
const SET_VEHICLE_TYRES_CAN_BURST: u64 = 0xCAEF_901A_142F_5B16;
const SET_TIME_SCALE: u64 = 0xAF7A_B7A9_697D_509F;
const PAUSE_CLOCK: u64 = 0x6D40_C881_B2E5_A6F3;
const SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER: u64 = 0x1430_8F21_7766_3DBB;
const SET_EVERYONE_IGNORE_PLAYER: u64 = 0x76DA_47AD_CB9C_F589;
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const SET_VEHICLE_ON_GROUND_PROPERLY: u64 = 0xFE1F_80AD_8D9C_CCDA;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const SET_PETROL_LEVEL_FRACTION: u64 = 0x27AF_2B2C_B362_AC7B;
pub(crate) const GET_PETROL_CAPACITY_AND_LEVEL: u64 = 0x9D38_25FF_88C2_ACF0;
const SET_WEATHER_TYPE: u64 = 0x01F6_A4A5_A6E8_B0E5;
const SET_WEATHER_TYPE_FROZEN: u64 = 0x247E_EB50_28B5_3208;
const CLEAR_WEATHER_TYPE_PERSIST: u64 = 0xECE1_B516_27A2_01A3;
const CLEAR_OVERRIDE_WEATHER: u64 = 0x9001_C33C_7F5C_670E;
const GET_RAIN_LEVEL: u64 = 0x3ECF_DDB4_6CE4_A0B3;
pub const WEATHERS: [(&str, &str); 20] = [
    ("Game", ""),
    ("Sunny", "am_sunny"),
    ("Clear", "am_clear"),
    ("Clouds", "am_clouds"),
    ("Light overcast", "am_overcast_light"),
    ("Overcast", "am_overcast"),
    ("Misty", "am_misty"),
    ("Fog", "am_fog"),
    ("Drizzle", "am_drizzle"),
    ("Light rain", "am_rain"),
    ("Rain", "am_heavyrain"),
    ("Hail", "am_hail"),
    ("Thunder", "am_thunder"),
    ("Storm", "thunderstorm"),
    ("Hurricane", "am_hurricane"),
    ("Sandstorm", "sandstorm"),
    ("Sleet", "sleet"),
    ("Light snow", "snowlight"),
    ("Snow", "snow"),
    ("Blizzard", "blizzard"),
];
pub static WEATHER: AtomicU32 = AtomicU32::new(0);
static WEATHER_SEEN: AtomicU32 = AtomicU32::new(0);
static NEXT_WEATHER_CHECK: AtomicU64 = AtomicU64::new(0);
const WEATHER_NOW: u64 = 0x09D5_557C_AEFD_E2C9;
pub const LEVELS: [f32; 4] = [1.0, 0.5, 0.25, 0.0];
pub static LEVEL: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
const SET_RAGDOLL_BLOCKING_FLAGS: u64 = 0x988D_727B_D996_A138;
const CLEAR_RAGDOLL_BLOCKING_FLAGS: u64 = 0x302F_F5B4_2792_EFE0;
const SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT: u64 = 0x16F5_45DA_2066_C11A;
const ALL_RAGDOLL_BLOCKS: u64 = 0x2_F7F7;
const SET_EXPLOSIVE_AMMO: u64 = 0xFC2F_B742_A0E6_A6F3;

const NITROUS_KIT: u64 = 0x587B_20F4;
const FALL_DAMAGE_TYPE: u64 = 10;
const FALL_SCALE_DEFAULT: f32 = 15.0;
const SLOWMO_SCALE: f32 = 0.4;
const REGEN_MULT: f32 = 8.0;

pub const FLIP: u32 = 1;
pub const BOOST: u32 = 2;
pub const REFUEL: u32 = 4;
pub const FILTHY: u32 = 8;
static ONCE: AtomicU32 = AtomicU32::new(0);

/// Asked every worker tick (larp context, height, handling editor): bounded so a stalled script
/// thread does not freeze the menu; no answer counts as on foot.
pub fn in_vehicle() -> bool {
    crate::scriptthread::call_for(crate::scriptthread::POLL, || {
        let p = native(PLAYER_PED_ID, &[])?;
        native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).map(|r| r[0] != 0)
    })
    .flatten()
    .unwrap_or(false)
}

pub fn once(what: u32) {
    ONCE.fetch_or(what, Ordering::Relaxed);
}

static ON: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(1 << EXPLOSIVE | 1 << FIRE_AMMO);
static NEXT_SLOW: AtomicU64 = AtomicU64::new(0);

pub fn is_on(i: usize) -> bool {
    i < NAMES.len() && ON.load(Ordering::Relaxed) >> i & 1 == 1
}

pub fn toggle(i: usize) -> bool {
    if i >= NAMES.len() {
        return false;
    }
    ON.fetch_xor(1 << i, Ordering::Relaxed) >> i & 1 == 0
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn ent(id: u64, h: [u64; 2], rest: &[u64]) {
    native(id, &[&h[..], rest].concat());
}

fn read_f32(id: u64, a: &[u64]) -> Option<f32> {
    native(id, a).map(|r| f32::from_bits(r[0] as u32)).filter(|x| x.is_finite())
}

/// Auto-repair is due unless a door stands open on a car whose engine and body are whole: the
/// repair shuts every door, so a door you opened would not stay open. A health that cannot be
/// read counts as damaged (repaired as before).
fn repair_wanted(door_open: bool, engine: Option<f32>, body: Option<f32>) -> bool {
    let whole = |h: Option<f32>| h.is_some_and(|h| h >= VEHICLE_FULL_HEALTH);
    !door_open || !whole(engine) || !whole(body)
}

/// When the trainer last opened a door (ms of now_ms, 0 never): a door swings open over about a
/// second, so the angle alone still reads shut when the next repair comes.
static DOOR_OPENED_MS: AtomicU64 = AtomicU64::new(0);
const DOOR_SWING_MS: u64 = 3000;

/// A door row or command opened a door: auto-repair waits for it (see repair_due).
pub fn door_opened() {
    DOOR_OPENED_MS.store(now_ms().max(1), Ordering::Relaxed);
}

fn repair_due(v: [u64; 2]) -> bool {
    let at = DOOR_OPENED_MS.load(Ordering::Relaxed);
    let swinging = at != 0 && now_ms().saturating_sub(at) < DOOR_SWING_MS;
    let door_open = swinging || (0..6u64).any(|d| read_f32(GET_VEHICLE_DOOR_ANGLE_RATIO, &[v[0], v[1], d]).is_some_and(|r| r > DOOR_OPEN_RATIO));
    repair_wanted(door_open, read_f32(crate::scriptthread::GET_VEHICLE_ENGINE_HEALTH, &v), read_f32(GET_VEHICLE_BODY_HEALTH, &v))
}

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn slow_due() -> bool {
    let now = now_ms();
    if now < NEXT_SLOW.load(Ordering::Relaxed) {
        return false;
    }
    NEXT_SLOW.store(now + Duration::from_secs(1).as_millis() as u64, Ordering::Relaxed);
    true
}

struct Ctx {
    ped: [u64; 2],
    player: u64,
    veh: Option<[u64; 2]>,
    proofs: u64,
}

fn level(k: usize) -> f32 {
    LEVELS[LEVEL[k].load(Ordering::Relaxed) as usize % LEVELS.len()]
}

pub fn cycle_level(k: usize) -> String {
    let n = (LEVEL[k].load(Ordering::Relaxed) + 1) % LEVELS.len() as u32;
    set_level(k, n);
    level_label(k)
}

pub fn prev_level(k: usize) -> String {
    let n = LEVELS.len() as u32;
    set_level(k, (LEVEL[k].load(Ordering::Relaxed) + n - 1) % n);
    level_label(k)
}

pub fn set_level(k: usize, n: u32) {
    LEVEL[k].store(n % LEVELS.len() as u32, Ordering::Relaxed);
    let bit = 1 << [GHOST, TRAFFIC][k];
    if n % LEVELS.len() as u32 == 0 { ON.fetch_and(!bit, Ordering::Relaxed) } else { ON.fetch_or(bit, Ordering::Relaxed) };
}

pub fn level_label(k: usize) -> String {
    format!("{}: {:.0}%", tr(NAMES[[GHOST, TRAFFIC][k]]), level(k) * 100.0)
}

fn clear_sky() {
    native(SET_WEATHER_TYPE, &[u64::from(crate::garage::joaat("am_clear")), 1, 1, 0, f(0.0), 0, 1]);
    native(SET_WEATHER_TYPE_FROZEN, &[1]);
}

pub fn next_weather() -> String {
    let i = (WEATHER.load(Ordering::Relaxed) as usize + 1) % WEATHERS.len();
    WEATHER.store(i as u32, Ordering::Relaxed);
    set_weather(i)
}

pub fn prev_weather() -> String {
    let n = WEATHERS.len();
    let i = (WEATHER.load(Ordering::Relaxed) as usize + n - 1) % n;
    WEATHER.store(i as u32, Ordering::Relaxed);
    set_weather(i)
}

fn weather_now() -> u32 {
    native(WEATHER_NOW, &[]).map_or(0, |r| r[0] as u32)
}

fn force_weather(ty: &str) -> u32 {
    native(SET_WEATHER_TYPE, &[u64::from(crate::garage::joaat(ty)), 1, 1, 0, f(0.0), 0, 1]);
    native(SET_WEATHER_TYPE_FROZEN, &[1]);
    weather_now()
}

pub fn set_weather(i: usize) -> String {
    let (name, ty) = WEATHERS[i % WEATHERS.len()];
    if !ty.is_empty() {
        ON.fetch_and(!(1 << NO_RAIN), Ordering::Relaxed);
    }
    WEATHER_SEEN.store(0, Ordering::Relaxed);
    crate::scriptthread::call(move || {
        if ty.is_empty() {
            native(SET_WEATHER_TYPE_FROZEN, &[0]);
            native(CLEAR_WEATHER_TYPE_PERSIST, &[]);
            native(CLEAR_OVERRIDE_WEATHER, &[]);
            return format!("{}: {name}", tr("weather"));
        }
        let before = weather_now();
        let now = force_weather(ty);
        WEATHER_SEEN.store(now, Ordering::Relaxed);
        crate::log!("weather: {ty} set, the game reads {now:#x} (was {before:#x})");
        if now == crate::garage::joaat(ty) || (now != before && now != 0) { format!("{}: {name}", tr("weather")) } else { tr("weather: {name} did not take ({now})").replacen("{name}", name, 1).replacen("{now}", &format!("{now:#x}"), 1) }
    })
    .unwrap_or_else(|| tr("script thread not ready").into())
}

fn hold_weather() {
    let i = WEATHER.load(Ordering::Relaxed) as usize % WEATHERS.len();
    if i == 0 {
        return;
    }
    let t = now_ms();
    if t < NEXT_WEATHER_CHECK.load(Ordering::Relaxed) {
        return;
    }
    NEXT_WEATHER_CHECK.store(t + 1000, Ordering::Relaxed);
    let seen = WEATHER_SEEN.load(Ordering::Relaxed);
    if seen == 0 || weather_now() != seen {
        let now = force_weather(WEATHERS[i].1);
        if seen == 0 {
            crate::log!("weather: {} put in, the game reads {now:#x}", WEATHERS[i].1);
        }
        WEATHER_SEEN.store(now, Ordering::Relaxed);
    }
}

pub fn weather_key() -> &'static str {
    WEATHERS[WEATHER.load(Ordering::Relaxed) as usize % WEATHERS.len()].1
}

pub fn weather_from_key(key: &str) {
    let i = WEATHERS.iter().position(|w| !key.is_empty() && w.1 == key).unwrap_or(0);
    WEATHER.store(i as u32, Ordering::Relaxed);
    WEATHER_SEEN.store(0, Ordering::Relaxed);
}

pub fn gauge() -> Option<(f32, f32)> {
    let s = f32::from_bits(SPEED.load(Ordering::Relaxed));
    let top = f32::from_bits(TOP_SPEED.load(Ordering::Relaxed)) * 3.6;
    let fp = FIRST_PERSON_ON.load(Ordering::Relaxed) || GAME_FIRST_PERSON.load(Ordering::Relaxed);
    (is_on(SPEEDO) && s.is_finite() && !fp).then(|| (s * 3.6, dial_top(top.max(s * 3.6))))
}

fn pos_fps(c: &Ctx) {
    let mut info = INFO.lock().unwrap();
    let now = Instant::now();
    let (text, at, frames) = info.get_or_insert_with(|| (String::new(), now, 0));
    *frames += 1;
    let dt = (now - *at).as_secs_f32();
    if dt < 0.25 && !text.is_empty() {
        return;
    }
    let Some(p) = native(GET_ENTITY_COORDS, &[c.ped[0], c.ped[1], 0]) else { return };
    let p = vec_of(&p);
    let h = native(GET_ENTITY_HEADING, &c.ped).map_or(0.0, |r| f32::from_bits(r[0] as u32)).to_degrees().rem_euclid(360.0);
    let clock = native(GET_CLOCK_HOURS, &[]).zip(native(GET_CLOCK_MINUTES, &[])).map_or(String::new(), |(h, m)| format!("{:02}:{:02}", h[0] as u32, m[0] as u32));
    let fps = if text.is_empty() { 0.0 } else { *frames as f32 / dt };
    *text = format!("X {:.1}  Y {:.1}  Z {:.1}   {:.0}\u{00b0}   {clock}   {:.0} FPS", p[0], p[1], p[2], h, fps);
    *at = now;
    *frames = 0;
}

pub fn info_line() -> Option<String> {
    if !is_on(POS_FPS) {
        return None;
    }
    INFO.lock().unwrap().as_ref().map(|i| i.0.clone()).filter(|t| !t.is_empty())
}

fn dial_top(kmh: f32) -> f32 {
    [160.0, 200.0, 260.0, 320.0, 400.0].into_iter().find(|&m| m >= kmh * 1.05).unwrap_or(400.0)
}

fn tank(v: [u64; 2]) -> Option<(f32, f32)> {
    let (mut cap, mut lvl) = (0f32, 0f32);
    native(GET_PETROL_CAPACITY_AND_LEVEL, &[v[0], v[1], &mut cap as *mut f32 as u64, &mut lvl as *mut f32 as u64])?;
    Some((lvl, cap))
}

pub fn fuel() -> Option<String> {
    crate::scriptthread::call(|| {
        let p = native(PLAYER_PED_ID, &[])?;
        let v = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).filter(|r| r[0] != 0)?;
        tank([v[0], v[1]]).map(|(l, c)| format!("{l:.1} / {c:.1}"))
    })
    .flatten()
}

/// The proofs the damage-proof toggles hold (what playerx puts back after its melee blast shield).
pub fn proof_bits() -> u64 {
    proof_bits_of(ON.load(Ordering::Relaxed))
}

fn proof_bits_of(on: u64) -> u64 {
    [(PROOFS, EXPLOSION_PROOF), (BULLET, BULLET_PROOF), (FIRE, FIRE_PROOF)].iter().filter(|(i, _)| on >> i & 1 == 1).fold(0, |a, (_, b)| a | b)
}

pub fn bits() -> u64 {
    ON.load(Ordering::Relaxed)
}

pub fn set_bits(b: u64) {
    ON.store(b & ((1 << NAMES.len()) - 1) & !(1 << FREECAM) & !(1 << POWER) & !(1 << JETPACK) & !(1 << RIOT) & !(1 << ANYONE_DIES) & !(1 << SLOWMO) & !(0x1f << HOSTILE), Ordering::Relaxed);
}

fn law() -> u64 {
    u64::from(crate::garage::joaat("law"))
}

fn apply(i: usize, c: &Ctx, first: bool, slow: bool) {
    let sticky = first || slow;
    match i {
        RAGDOLL if sticky => ent(SET_PED_CAN_RAGDOLL, c.ped, &[0]),
        FALL if sticky => {
            native(SET_PLAYER_DEFENSE_TYPE_MODIFIER, &[c.player, FALL_DAMAGE_TYPE, f(0.0)]);
            ent(SET_PED_FALL_DAMAGE_SCALE, c.ped, &[f(-1.0)]);
        }
        ARMED => {
            if native(IS_WEAPON_SELECTION_DISABLED, &[c.ped[0], c.ped[1], 0]).is_some_and(|r| r[0] & 0xff != 0) {
                ent(ENABLE_WEAPON_SELECTION, c.ped, &[0]);
            }
            native(DISABLE_PLAYER_FIRING, &[c.player, 0]);
            crate::weapons::keep_armed(c.ped);
        }
        CRIME if first => crate::wanted::CRIME_LOCK.store(crate::wanted::crime_tier(c.ped), Ordering::Relaxed),
        CRIME if sticky => {
            let want = crate::wanted::CRIME_LOCK.load(Ordering::Relaxed);
            if crate::wanted::crime_tier(c.ped) != want {
                crate::wanted::set_crime_tier(c.ped, want);
            }
        }
        SKIP => skip_cutscene(),
        FAIL_SKIP => crate::mission::fail_tick(c.ped),
        FIRST_PERSON => {
            if first {
                let m = (0..3).find(|&m| native(IS_IN_GAMEPLAY_CAM_VIEW_MODE, &[m]).is_some_and(|r| r[0] & 0xff != 0));
                VIEW_MODE.store(m.unwrap_or(1) as u32, Ordering::Relaxed);
                FIRST_PERSON_ON.store(true, Ordering::Relaxed);
            }
        }
        FOCUS => ent(SET_SPECIAL_ABILITY_METER, c.ped, &[0, f(1.0)]),
        PROOFS | BULLET | FIRE if sticky => ent(SET_ENTITY_PROOFS, c.ped, &[c.proofs, 0]),
        FUEL if slow => c.veh.into_iter().for_each(|v| ent(SET_PETROL_LEVEL_FRACTION, v, &[f(1.0)])),
        NO_RAIN if first => clear_sky(),
        NO_RAIN if slow && native(GET_RAIN_LEVEL, &[]).is_some_and(|r| f32::from_bits(r[0] as u32) > 0.01) => clear_sky(),
        GHOST => PED_DENSITY.iter().for_each(|&id| {
            native(id, &[f(level(0))]);
        }),
        TRAFFIC => {
            TRAFFIC_DENSITY.iter().for_each(|&id| {
                native(id, &[f(level(1))]);
            });
            if sticky {
                native(SET_RANDOM_TRAINS, &[u64::from(level(1) > 0.0 && !is_on(NO_TRAINS))]);
            }
        }
        NO_TRAINS if sticky => {
            native(SET_RANDOM_TRAINS, &[0]);
        }
        NO_BOATS if sticky => {
            native(SET_RANDOM_BOATS, &[0]);
        }
        NO_COPS if sticky => {
            native(SET_CREATE_RANDOM_COPS, &[0]);
        }
        NITROUS => {
            if let Some(v) = c.veh {
                if native(HAS_NITROUS, &v).is_none_or(|r| r[0] & 0xff == 0) {
                    ent(FIT_NITROUS, v, &[NITROUS_KIT]);
                }
                ent(SET_NITROUS_LEVEL, v, &[f(1.0)]);
            }
        }
        FIRE_AMMO if sticky => {
            native(SET_FIRE_AMMO, &[c.player, 1]);
        }
        WANTED if sticky => {
            ent(ABSOLVE_PED_BY_FACTION, c.ped, &[law(), 1]);
            ent(SET_WANTED_ACTION_INHIBITED, c.ped, &[1]);
        }
        EXPLOSIVE if sticky => {
            native(SET_EXPLOSIVE_AMMO, &[c.player, 1]);
        }
        CAR_GOD if sticky => c.veh.into_iter().for_each(|v| {
            ent(SET_ENTITY_INVINCIBLE, v, &[1]);
            ent(SET_VEHICLE_STRONG, v, &[1]);
            ent(SET_VEHICLE_TYRES_CAN_BURST, v, &[0]);
        }),
        SLOWMO => {
            native(SET_TIME_SCALE, &[f(SLOWMO_SCALE)]);
        }
        FREEZE if first => {
            native(PAUSE_CLOCK, &[1, 0]);
        }
        REGEN if sticky => {
            native(SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER, &[c.player, f(REGEN_MULT)]);
        }
        IGNORED if sticky => ent(SET_EVERYONE_IGNORE_PLAYER, c.ped, &[1]),
        STAGGER if sticky => {
            ent(SET_RAGDOLL_BLOCKING_FLAGS, c.ped, &[ALL_RAGDOLL_BLOCKS]);
            ent(SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT, c.ped, &[0]);
        }
        SPEEDO => {
            let car = c.veh.filter(|_| !dev_off(DEV_SPEEDO));
            let v = car.and_then(|v| native(GET_ENTITY_SPEED, &v));
            SPEED.store(v.map_or(f32::NAN, |r| f32::from_bits(r[0] as u32)).to_bits(), Ordering::Relaxed);
            if let Some(car) = car {
                if sticky {
                    TOP_SPEED.store(native(GET_VEHICLE_ESTIMATED_MAX_SPEED, &car).map_or(0, |r| r[0] as u32), Ordering::Relaxed);
                }
                GAME_FIRST_PERSON.store(native(IS_FIRST_PERSON_CAMERA_ACTIVE, &[1, 0, 0]).is_some_and(|r| r[0] & 0xff != 0), Ordering::Relaxed);
            }
        }
        POS_FPS => pos_fps(c),
        FAST_OPENING if first => crate::mission::set_opening(true),
        SEE_THROUGH if sticky && !dev_off(DEV_ALPHA) => ent(SET_ENTITY_ALPHA, c.ped, &[SEE_THROUGH_ALPHA, 0]),
        FREECAM => free_cam(c, first),
        STRENGTH if !dev_off(DEV_STRENGTH) => strength(c),
        JETPACK if !dev_off(DEV_JET) => jetpack(c, sticky),
        HIDE_HUD if !dev_off(DEV_HUD) => {
            native(PHOTO_MODE_THIS_FRAME, &[]);
        }
        NO_BARS if !dev_off(DEV_BARS) => no_bars(),
        VIGNETTE_BIT => vignette(!dev_off(DEV_VIGNETTE)),
        CAR_FIX if slow => c.veh.into_iter().filter(|&v| repair_due(v)).for_each(|v| ent(SET_VEHICLE_FIXED, v, &[])),
        CAR_CLEAN if sticky => c.veh.into_iter().for_each(|v| {
            ent(RESET_ALL_VEHICLE_DIRT, v, &[]);
            ent(REMOVE_DECALS_FROM_VEHICLE, v, &[]);
            for id in [SET_VEHICLE_DIRT_LEVEL, SET_VEHICLE_MUD_LEVEL, SET_INTERIOR_DIRT_LEVEL, SET_VEHICLE_WET_LEVEL] {
                ent(id, v, &[f(0.0)]);
            }
        }),
        _ => {}
    }
}

pub(crate) fn skip_cutscene() {
    if !native(IS_CUTSCENE_PLAYING, &[]).is_some_and(|r| r[0] & 0xff != 0) {
        SCENE_AT.store(0, Ordering::Relaxed);
        return;
    }
    let now = now_ms();
    let at = match SCENE_AT.load(Ordering::Relaxed) {
        0 => {
            SCENE_AT.store(now, Ordering::Relaxed);
            crate::log!("toggles: cutscene playing, holding skip");
            now
        }
        t => t,
    };
    if (now - at) % 2500 < 2000 {
        native(SET_CONTROL_VALUE_NEXT_FRAME, &[0, INPUT_SKIP_CUTSCENE, f(1.0)]);
    }
}

pub fn request_view(state: u32) {
    let b = crate::scriptthread::game_base();
    unsafe {
        let get: unsafe extern "system" fn() -> u64 = std::mem::transmute(b + CAM_SETTINGS);
        let c = get();
        if c != 0 {
            let req: unsafe extern "system" fn(u64, u32) = std::mem::transmute(b + CAM_REQUEST_VIEW);
            req(c, state);
        }
    }
}

const LETTERBOX_OFF: u64 = 0x0323_8F10;
const LETTERBOX_KILL: u64 = 0x0801_2A29;

fn no_bars() {
    static OK: OnceLock<bool> = OnceLock::new();
    let b = crate::scriptthread::game_base();
    let ok = *OK.get_or_init(|| {
        let code = crate::mem::read::<[u8; 8]>(b + LETTERBOX_OFF);
        let ok = code.is_some_and(|c| c[..2] == [0xc6, 0x05] && c[6..] == [1, 0xc3] && LETTERBOX_OFF + 7 + i32::from_le_bytes([c[2], c[3], c[4], c[5]]) as i64 as u64 == LETTERBOX_KILL);
        if !ok {
            crate::log!("toggles: no black bars off, unexpected code at {:#x}", b + LETTERBOX_OFF);
        }
        ok
    });
    if ok {
        unsafe { ((b + LETTERBOX_KILL) as *mut u8).write_volatile(1) };
    }
}

const TC_TASK: u64 = 0x0049_4C90;
const TC_UPDATE: u64 = 0x052A_9590;
const TC_KEYFRAME: u64 = 0x0AB4_8D40;
const TC_TASK_CODE: [u8; 16] = [0x48, 0x83, 0xec, 0x28, 0xe8, 0xf7, 0x48, 0xe1, 0x04, 0xb0, 0x01, 0x48, 0x83, 0xc4, 0x28, 0xc3];
pub const VIGNETTES: [(&str, [f32; 4]); 8] = [
    ("Game", [0.0; 4]),
    ("Off", [0.0, 0.0, 0.0, 0.0]),
    ("Black", [0.0, 0.0, 0.0, 0.6]),
    ("Strong black", [0.0, 0.0, 0.0, 1.0]),
    ("Red", [1.0, 0.0, 0.0, 0.6]),
    ("Pink", [1.0, 0.173, 0.463, 0.6]),
    ("Cyan", [0.251, 0.933, 1.0, 0.6]),
    ("Orange", [1.0, 0.455, 0.024, 0.6]),
];
const VIGNETTE_VARS: [u32; 4] = [0x2e2, 0x2e3, 0x2e4, 0x2e5];
pub static VIGNETTE: AtomicU32 = AtomicU32::new(0);
pub const GRAPHICS: [(&str, &[(u32, f32)]); 8] = [
    ("Depth of field", &[(0x298, 0.0), (0x29b, 0.0), (0x29f, 0.0), (0x2a0, 0.0), (0x2a1, 0.0)]),
    ("Motion blur", &[(0x291, 0.0), (0x293, 0.0), (0x2a6, 0.0)]),
    ("Colour filter", &[
        (0x2bb, 1.0), (0x2bc, 1.0), (0x2bd, 1.0),
        (0x2c2, 0.0), (0x2c3, 0.0), (0x2c4, 0.0), (0x2d8, 0.0), (0x2d9, 0.0), (0x2da, 0.0), (0x2db, 0.0),
    ]),
    ("White balance tint", &[(0x436, 0.0)]),
    ("Chromatic aberration", &[(0x336, 0.0), (0x337, 0.0)]),
    ("Tint red", &[(0x2a7, 0.0)]),
    ("Tint green", &[(0x2a8, 0.0)]),
    ("Tint blue", &[(0x2a9, 0.0)]),
];
const DOF: usize = 0;
const CHROMA: usize = 4;
pub const GRAPHICS_MAX: u32 = 1000;
pub static GRAPHICS_PCT: [AtomicU32; 8] = [const { AtomicU32::new(100) }; 8];
const LIST: usize = 0x80;
const ENTRIES: usize = 4 + 5 + 3 + 10 + 1 + 2 + 3;
const SKIP_VAR: u32 = 1 << 31;
/// Threads inside the picture stub (lock inc on entry, lock dec before ret), so vignette_off
/// knows when its page may be retired. Between the code and LIST.
const BUSY: usize = 0x78;
static VIGNETTE_AT: AtomicU64 = AtomicU64::new(0);
static VIGNETTE_LIST: AtomicU64 = AtomicU64::new(0);
/// The vignette stub page (kept after vignette_off, for retiring it).
static VIGNETTE_PAGE: AtomicU64 = AtomicU64::new(0);
static VIGNETTE_FAILED: AtomicBool = AtomicBool::new(false);
static PICKS: AtomicU64 = AtomicU64::new(0);
static LISTED: AtomicU64 = AtomicU64::new(u64::MAX);

fn sync_picture_bit() {
    PICKS.fetch_add(1, Ordering::Relaxed);
    let game = VIGNETTE.load(Ordering::Relaxed) == 0 && GRAPHICS_PCT.iter().all(|p| p.load(Ordering::Relaxed) == 100);
    if game { ON.fetch_and(!(1 << VIGNETTE_BIT), Ordering::Relaxed) } else { ON.fetch_or(1 << VIGNETTE_BIT, Ordering::Relaxed) };
}
/// Vignette stub pages whose hook is out but which are not retired yet: turned off on the script
/// thread (which must not wait), or still busy after 1 s. Retired by the next vignette_off off
/// the script thread, at the latest at unload (lib.rs ws_stop), so free_retired can free them.
static VIGNETTE_PENDING: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

fn vignette_pending() -> std::sync::MutexGuard<'static, Vec<u64>> {
    VIGNETTE_PENDING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn set_vignette(k: usize) {
    VIGNETTE.store((k % VIGNETTES.len()) as u32, Ordering::Relaxed);
    sync_picture_bit();
}

pub fn step_vignette(fwd: bool) -> String {
    let n = VIGNETTES.len();
    set_vignette((VIGNETTE.load(Ordering::Relaxed) as usize + if fwd { 1 } else { n - 1 }) % n);
    vignette_label()
}

pub fn vignette_label() -> String {
    format!("{}: {}", tr("Vignette"), tr(VIGNETTES[VIGNETTE.load(Ordering::Relaxed) as usize % VIGNETTES.len()].0))
}

pub fn set_graphics(k: usize, pct: u32) {
    GRAPHICS_PCT[k].store(pct.min(GRAPHICS_MAX), Ordering::Relaxed);
    sync_picture_bit();
}

pub fn graphics_pct(k: usize) -> u32 {
    GRAPHICS_PCT[k].load(Ordering::Relaxed)
}

pub fn graphics_next(p: u32, fwd: bool) -> u32 {
    let step = |p: u32| if p < 200 { 5 } else if p < 500 { 25 } else { 50 };
    match (fwd, p) {
        (true, GRAPHICS_MAX..) => 0,
        (true, p) => (p / step(p) + 1) * step(p),
        (false, 0) => GRAPHICS_MAX,
        (false, p) => (p - 1) / step(p - 1) * step(p - 1),
    }
}

pub fn graphics_at(k: usize) -> (usize, usize) {
    let (now, mut p, mut i, mut at) = (graphics_pct(k), 0, 0, 0);
    loop {
        if p <= now {
            at = i;
        }
        p = graphics_next(p, true);
        if p == 0 {
            return (at, i + 1);
        }
        i += 1;
    }
}

pub fn step_graphics(k: usize, fwd: bool) -> String {
    set_graphics(k, graphics_next(graphics_pct(k), fwd));
    graphics_label(k)
}

pub fn graphics_label(k: usize) -> String {
    match graphics_pct(k) {
        100 => format!("{}: {}", tr(GRAPHICS[k].0), tr("Game")),
        p => format!("{}: {p}%", tr(GRAPHICS[k].0)),
    }
}

pub fn reset_graphics() -> String {
    GRAPHICS_PCT[2..].iter().for_each(|p| p.store(100, Ordering::Relaxed));
    sync_picture_bit();
    tr("Colours back to the game's").into()
}

fn fixed(k: usize, pct: u32) -> Option<[(u32, f32); 5]> {
    match k {
        DOF => {
            let f = if pct == 0 { 64.0 } else { (800.0 / pct as f32).min(64.0) };
            Some([(0x298, 1.0), (0x29b, f), (0x29f, 0.0), (0x2a0, if pct == 0 { 0.0 } else { 500.0 }), (0x2a1, if pct == 0 { 10000.0 } else { 1000.0 })])
        }
        CHROMA => {
            let c = 0.05 * pct as f32 / 100.0;
            Some([(0x336, c), (0x337, c), (0, 0.0), (0, 0.0), (0, 0.0)])
        }
        _ => None,
    }
}

fn picture_list(v: usize, pct: [u32; 8]) -> [[u32; 4]; ENTRIES] {
    let e = |var: u32, n: f32, k: f32, on: bool| [if on { var } else { var | SKIP_VAR }, n.to_bits(), k.to_bits(), 0];
    let mut l = [[0; 4]; ENTRIES];
    let p = VIGNETTES[v % VIGNETTES.len()].1;
    for i in 0..4 {
        l[i] = e(VIGNETTE_VARS[i], p[i], 0.0, v % VIGNETTES.len() != 0);
    }
    let mut i = 4;
    for (k, g) in GRAPHICS.iter().enumerate() {
        let on = pct[k] != 100;
        let fx = fixed(k, pct[k]);
        for (j, &(var, n)) in g.1.iter().enumerate() {
            l[i] = match fx {
                Some(f) => e(f[j].0, f[j].1, 0.0, on),
                None => e(var, n, pct[k] as f32 / 100.0, on),
            };
            i += 1;
        }
    }
    l
}

fn vignette(on: bool) {
    if !on {
        return vignette_off();
    }
    let pct = std::array::from_fn(graphics_pct);
    let list = picture_list(VIGNETTE.load(Ordering::Relaxed) as usize, pct);
    if VIGNETTE_AT.load(Ordering::SeqCst) == 0 && !VIGNETTE_FAILED.load(Ordering::Relaxed) && !crate::STOP.load(Ordering::Relaxed) {
        let b = crate::scriptthread::game_base();
        let site = b + TC_TASK;
        adopt_leftover(b, site);
        let ok = crate::mem::read::<[u8; 16]>(site) == Some(TC_TASK_CODE)
            && crate::vmhook::patch_with(site, u64::from_le_bytes(TC_TASK_CODE[..8].try_into().unwrap()), |t, _| {
                VIGNETTE_LIST.store(t + LIST as u64, Ordering::SeqCst);
                VIGNETTE_PAGE.store(t, Ordering::SeqCst);
                picture_stub(b, t, &list)
            }, 3);
        if ok {
            VIGNETTE_AT.store(site, Ordering::SeqCst);
            crate::log!("toggles: picture vars held (timecycle task hooked)");
        } else {
            VIGNETTE_LIST.store(0, Ordering::SeqCst);
            VIGNETTE_FAILED.store(true, Ordering::Relaxed);
            crate::log!("toggles: vignette and graphics stay the game's, unexpected code at {site:#x}");
        }
    }
    let at = VIGNETTE_LIST.load(Ordering::SeqCst);
    let now = PICKS.load(Ordering::Relaxed);
    if at != 0 && LISTED.swap(now, Ordering::Relaxed) != now {
        for (i, x) in list.iter().enumerate() {
            for f in [1, 2, 0] {
                unsafe { (*((at + 16 * i as u64 + 4 * f) as *const AtomicU32)).store(x[f as usize], Ordering::SeqCst) };
            }
        }
    }
}

fn adopt_leftover(b: u64, site: u64) {
    let Some(j) = crate::mem::read::<[u8; 5]>(site).filter(|j| j[0] == 0xe9) else { return };
    let to = (site + 5).wrapping_add_signed(i64::from(i32::from_le_bytes(j[1..5].try_into().unwrap())));
    let mut head = [0x48, 0x83, 0xec, 0x28, 0x48, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0];
    head[6..].copy_from_slice(&(b + TC_UPDATE).to_le_bytes());
    // a stub from before the busy count starts with the head; a newer one has its lock inc first
    if crate::mem::read::<[u8; 14]>(to) == Some(head) || crate::mem::read::<[u8; 14]>(to + 8) == Some(head) {
        unsafe { crate::vmhook::store_code(site, u64::from_le_bytes(TC_TASK_CODE[..8].try_into().unwrap())) };
        crate::log!("toggles: an earlier core's picture stub was still hooked; taken over");
    }
}

/// `lock inc` (0x05) / `lock dec` (0x0d) qword [rip + to BUSY], appended to `c`.
fn busy_count(c: &mut Vec<u8>, op: u8) {
    c.extend([0xf0, 0x48, 0xff, op]);
    let next = c.len() + 4;
    c.extend(((BUSY as i64 - next as i64) as i32).to_le_bytes());
}

fn picture_stub(b: u64, t: u64, list: &[[u32; 4]; ENTRIES]) -> Vec<u8> {
    let mut c = vec![];
    busy_count(&mut c, 0x05);
    c.extend([0x48, 0x83, 0xec, 0x28, 0x48, 0xb8]);
    c.extend((b + TC_UPDATE).to_le_bytes());
    c.extend([0xff, 0xd0, 0x48, 0xb9]);
    c.extend((b + TC_KEYFRAME).to_le_bytes());
    c.extend([0x48, 0xba]);
    c.extend((t + LIST as u64).to_le_bytes());
    c.extend([0x41, 0xb8]);
    c.extend((ENTRIES as u32).to_le_bytes());
    c.extend([
        0x8b, 0x02, 0x85, 0xc0, 0x78, 0x1c,
        0xf3, 0x0f, 0x10, 0x04, 0x81, 0xf3, 0x0f, 0x10, 0x4a, 0x04, 0xf3, 0x0f, 0x5c, 0xc1, 0xf3, 0x0f, 0x59, 0x42, 0x08,
        0xf3, 0x0f, 0x58, 0xc1, 0xf3, 0x0f, 0x11, 0x04, 0x81,
        0x48, 0x83, 0xc2, 0x10, 0x41, 0xff, 0xc8, 0x75, 0xd5,
        0xb0, 0x01,
    ]);
    busy_count(&mut c, 0x0d);
    c.extend([0x48, 0x83, 0xc4, 0x28, 0xc3]);
    c.resize(BUSY, 0xcc);
    // BUSY starts at 0
    c.resize(LIST, 0);
    c.extend(list.iter().flatten().flat_map(|x| x.to_le_bytes()));
    c
}

pub fn vignette_off() {
    let site = VIGNETTE_AT.swap(0, Ordering::SeqCst);
    if site != 0 {
        VIGNETTE_LIST.store(0, Ordering::SeqCst);
        LISTED.store(u64::MAX, Ordering::Relaxed);
        unsafe { crate::vmhook::store_code(site, u64::from_le_bytes(TC_TASK_CODE[..8].try_into().unwrap())) };
        crate::log!("toggles: vignette and graphics back to the game's (timecycle task restored)");
        let page = VIGNETTE_PAGE.load(Ordering::SeqCst);
        if page != 0 {
            let mut p = vignette_pending();
            if !p.contains(&page) {
                p.push(page);
            }
        }
    }
    // the script thread must not wait here (the timecycle task may wait on it): its pages wait
    // in VIGNETTE_PENDING for the next call off the script thread (at the latest, the unload)
    if !crate::scriptthread::on_script_thread() {
        retire_vignette_pages();
    }
}

/// The pending pages to look at now: each once, never the page the hook currently jumps into
/// (`active`, after the vignette was turned on again and reused that page).
fn pages_to_retire(pending: Vec<u64>, active: Option<u64>) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::with_capacity(pending.len());
    for p in pending {
        if p != 0 && Some(p) != active && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn active_vignette_page() -> Option<u64> {
    (VIGNETTE_AT.load(Ordering::SeqCst) != 0).then(|| VIGNETTE_PAGE.load(Ordering::SeqCst))
}

/// Retires every pending vignette page once no thread is inside it (waits up to 1 s per page,
/// counted by the stub's BUSY slot). A page still busy stays pending (logged).
fn retire_vignette_pages() {
    let list = pages_to_retire(std::mem::take(&mut *vignette_pending()), active_vignette_page());
    if list.is_empty() {
        return;
    }
    // a thread that has just taken the jump has not counted itself yet
    std::thread::sleep(std::time::Duration::from_millis(50));
    let mut kept = Vec::new();
    for page in list {
        let busy = unsafe { &*((page + BUSY as u64) as *const AtomicU64) };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let mut idle = true;
        while busy.load(Ordering::SeqCst) != 0 {
            if std::time::Instant::now() > end {
                idle = false;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if !idle {
            crate::log!("toggles: vignette stub still busy after 1 s; its page is kept");
            kept.push(page);
        } else if active_vignette_page() != Some(page) {
            // (turned on again meanwhile and reusing this page: it is in use, leave it)
            crate::vmhook::retire_page(page);
        }
    }
    vignette_pending().extend(kept);
}

fn restore(i: usize, c: &Ctx) {
    match i {
        VIGNETTE_BIT => vignette_off(),
        AMMO => ent(SET_PED_INFINITE_AMMO_CLIP, c.ped, &[0]),
        RAGDOLL => ent(SET_PED_CAN_RAGDOLL, c.ped, &[1]),
        FALL => {
            ent(SET_PED_FALL_DAMAGE_SCALE, c.ped, &[f(FALL_SCALE_DEFAULT)]);
            native(SET_PLAYER_DEFENSE_TYPE_MODIFIER, &[c.player, FALL_DAMAGE_TYPE, f(1.0)]);
        }
        PROOFS | BULLET | FIRE => ent(SET_ENTITY_PROOFS, c.ped, &[c.proofs, 0]),
        NO_RAIN => {
            native(SET_WEATHER_TYPE_FROZEN, &[0]);
        }
        TRAFFIC => {
            native(SET_RANDOM_TRAINS, &[u64::from(!is_on(NO_TRAINS))]);
        }
        NO_TRAINS => {
            native(SET_RANDOM_TRAINS, &[u64::from(!is_on(TRAFFIC))]);
        }
        NO_BOATS => {
            native(SET_RANDOM_BOATS, &[1]);
        }
        NO_COPS => {
            native(SET_CREATE_RANDOM_COPS, &[1]);
        }
        FIRE_AMMO => {
            native(SET_FIRE_AMMO, &[c.player, 0]);
        }
        WANTED => {
            ent(ABSOLVE_PED_BY_FACTION, c.ped, &[law(), 0]);
            ent(SET_WANTED_ACTION_INHIBITED, c.ped, &[0]);
        }
        EXPLOSIVE => {
            native(SET_EXPLOSIVE_AMMO, &[c.player, 0]);
        }
        CAR_GOD => c.veh.into_iter().for_each(|v| {
            ent(SET_ENTITY_INVINCIBLE, v, &[0]);
            ent(SET_VEHICLE_STRONG, v, &[0]);
            ent(SET_VEHICLE_TYRES_CAN_BURST, v, &[1]);
        }),
        SLOWMO => {
            native(SET_TIME_SCALE, &[f(1.0)]);
        }
        // Lock time at (worldx) holds the clock too: it lets it run when it goes off
        FREEZE if crate::worldx::clock_may_run(false, crate::worldx::time_locked()) => {
            native(PAUSE_CLOCK, &[0, 0]);
        }
        REGEN => {
            native(SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER, &[c.player, f(1.0)]);
        }
        IGNORED => ent(SET_EVERYONE_IGNORE_PLAYER, c.ped, &[0]),
        FIRST_PERSON => {
            FIRST_PERSON_ON.store(false, Ordering::Relaxed);
            native(CLEAR_GAMEPLAY_CAM_SCRIPT_STATE, &[]);
            native(SET_GAMEPLAY_CAM_BASE_VIEW_MODE, &[u64::from(VIEW_MODE.load(Ordering::Relaxed))]);
        }
        SPEEDO => SPEED.store(f32::NAN.to_bits(), Ordering::Relaxed),
        POS_FPS => *INFO.lock().unwrap() = None,
        FAST_OPENING => crate::mission::set_opening(false),
        SEE_THROUGH => ent(RESET_ENTITY_ALPHA, c.ped, &[]),
        FREECAM => cam_off(),
        JETPACK => jet_off(c.ped),
        STAGGER => {
            ent(CLEAR_RAGDOLL_BLOCKING_FLAGS, c.ped, &[ALL_RAGDOLL_BLOCKS]);
            ent(SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT, c.ped, &[1]);
        }
        _ => {}
    }
}

pub fn tick() {
    crate::flycar::frame();
    hold_weather();
    let (on, done) = (ON.load(Ordering::Relaxed), DONE.load(Ordering::Relaxed));
    if on == 0 && done == 0 && ONCE.load(Ordering::Relaxed) == 0 {
        return;
    }
    let Some(p) = native(PLAYER_PED_ID, &[]) else { return };
    let ped = [p[0], p[1]];
    let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
    let veh = native(GET_VEHICLE_PED_IS_USING, &[ped[0], ped[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0);
    let proofs = proof_bits_of(on);
    let c = Ctx { ped, player, veh, proofs };
    let once = ONCE.swap(0, Ordering::Relaxed);
    if let Some(v) = c.veh {
        if once & FLIP != 0 {
            if let Some(r) = native(GET_ENTITY_ROTATION, &[v[0], v[1], 2]) {
                ent(SET_ENTITY_ROTATION, v, &[0, r[1] & 0xffff_ffff, 2, 1]);
            }
            ent(SET_VEHICLE_ON_GROUND_PROPERLY, v, &[0, 0, 0]);
        }
        if once & BOOST != 0 {
            ent(SET_VEHICLE_FORWARD_SPEED, v, &[f(45.0), 0]);
        }
        if once & FILTHY != 0 {
            for id in [SET_VEHICLE_DIRT_LEVEL, SET_VEHICLE_MUD_LEVEL, SET_INTERIOR_DIRT_LEVEL, SET_VEHICLE_WET_LEVEL] {
                ent(id, v, &[f(1.0)]);
            }
            if let Some(p) = native(GET_ENTITY_COORDS, &[v[0], v[1], 0]) {
                ent(TRIGGER_LOCALIZED_DIRT_AT_COORD, v, &[p[0], p[1], f(10.0), 0]);
            }
            splatter(v);
        }
        if once & REFUEL != 0 {
            ent(SET_PETROL_LEVEL_FRACTION, v, &[f(1.0)]);
        }
    }
    if on >> NOCLIP & 1 == 1 {
        fly(&c);
    } else if done >> NOCLIP & 1 == 1 {
        land(c.ped);
    }
    let slow = slow_due();
    for i in 0..NAMES.len() {
        let (want, have) = (on >> i & 1 == 1, done >> i & 1 == 1);
        if want {
            apply(i, &c, !have, slow);
        } else if have {
            restore(i, &c);
        }
    }
    DONE.store(on, Ordering::Relaxed);
}

const GET_ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
const GET_MODEL_DIMENSIONS: u64 = 0x2FAB_5818_2347_222A;
const GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS: u64 = 0x4F1E_D7B7_E766_0CD7;
const REQUEST_SCRIPTED_DECAL_TEXTURES: u64 = 0xC402_7749_4565_3AA1;
const ADD_DECAL_WITH_PARAMS: u64 = 0xD5FD_8059_A5AD_D7F7;
const DECALS: [u32; 14] = [
    0x1E52_3A91, 0xDA59_3ADF, 0xE460_02F3, 0xA5FB_168A, 0x6369_4EE5, 0xD7D2_0E11, 0x3F48_EE5B, 0x49BB_48AC,
    0xFB7C_BAE9, 0x94AD_7EE9, 0xBF73_69A1, 0x7549_1AE1, 0x15C3_FB77, 0x1E52_3A91,
];
const TINTS: [[f32; 3]; 4] = [[0.69, 0.518, 0.192], [0.35, 0.25, 0.15], [0.45, 0.38, 0.28], [0.25, 0.2, 0.14]];

fn rnd() -> f32 {
    (crate::spawn::random() >> 40) as f32 / (1u64 << 24) as f32
}

fn vec_of(r: &[u64]) -> [f32; 3] {
    crate::scriptthread::to_v3(r)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dims(e: [u64; 2]) -> Option<([f32; 3], [f32; 3])> {
    let m = native(GET_ENTITY_MODEL, &e)?[0];
    let (mut lo, mut hi) = ([0u64; 2], [0u64; 2]);
    native(GET_MODEL_DIMENSIONS, &[m, lo.as_mut_ptr() as u64, hi.as_mut_ptr() as u64])?;
    Some((vec_of(&lo), vec_of(&hi)))
}

fn world(e: [u64; 2], local: [f32; 3]) -> [f32; 3] {
    let l = crate::scriptthread::v3(local);
    native(GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS, &[e[0], e[1], l[0], l[1]]).map_or([0.0; 3], |r| vec_of(&r))
}

fn splatter(v: [u64; 2]) {
    let Some((lo, hi)) = dims(v) else { return };
    #[repr(C, align(16))]
    struct P([u8; 0x80]);
    for _ in 0..8 + crate::spawn::random() % 7 {
        let ty = DECALS[crate::spawn::random() as usize % DECALS.len()];
        let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;
        let (x, y, z) = (lerp(lo[0] * 0.9, hi[0] * 0.9, rnd()), lerp(lo[1] * 0.85, hi[1] * 0.85, rnd()), lerp(lo[2] + 0.2, hi[2] * 0.8, rnd()));
        let (at, dir, side) = match crate::spawn::random() % 6 {
            0 => ([lo[0] - 0.2, y, z], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            1 => ([hi[0] + 0.2, y, z], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            2 => ([x, hi[1] + 0.2, z], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
            3 => ([x, lo[1] - 0.2, z], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            4 => ([lo[0] - 0.2, y * 0.7, lo[2] + 0.3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            _ => ([x * 0.7, y * 0.7, hi[2] + 0.2], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        };
        let add = |a: [f32; 3], b: [f32; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        let p0 = world(v, at);
        let d = sub(world(v, add(at, dir)), p0);
        let s = sub(world(v, add(at, side)), p0);
        let size = lerp(0.5, 1.2, rnd());
        let tint = TINTS[crate::spawn::random() as usize % TINTS.len()];
        let mut p = P([0; 0x80]);
        let put = |p: &mut P, off: usize, x: &[f32]| x.iter().enumerate().for_each(|(i, x)| p.0[off + 4 * i..off + 4 * i + 4].copy_from_slice(&x.to_le_bytes()));
        p.0[0..4].copy_from_slice(&ty.to_le_bytes());
        p.0[4..12].copy_from_slice(&v[0].to_le_bytes());
        p.0[12..20].copy_from_slice(&v[1].to_le_bytes());
        put(&mut p, 0x20, &p0);
        put(&mut p, 0x30, &d);
        put(&mut p, 0x40, &s);
        put(&mut p, 0x50, &[size, size * lerp(0.6, 1.0, rnd()), 2.5]);
        put(&mut p, 0x5C, &tint);
        put(&mut p, 0x68, &[1.0, -1.0, 1.0]);
        p.0[0x74] = 1;
        p.0[0x76] = 1;
        native(REQUEST_SCRIPTED_DECAL_TEXTURES, &[u64::from(ty)]);
        native(ADD_DECAL_WITH_PARAMS, &[p.0.as_ptr() as u64]);
    }
}

const GET_GAMEPLAY_CAM_ROT: u64 = 0xA7D6_A859_FDAD_2D4A;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
const SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6;
const SET_ENTITY_COORDS_NO_OFFSET: u64 = 0x53E2_5C7A_DC65_CCAE;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
const GET_GROUND_Z_AND_NORMAL: u64 = 0x9CE6_1954_D5D6_3565;
pub static FLY_MPS: crate::values::F32 = crate::values::F32::new(12.0);
static FLYING: std::sync::Mutex<Option<[u64; 2]>> = std::sync::Mutex::new(None);

fn hold(e: [u64; 2], on: bool) {
    ent(FREEZE_ENTITY_POSITION, e, &[u64::from(on)]);
    ent(SET_ENTITY_COLLISION, e, &[u64::from(!on), 0, 0]);
}

fn fly(c: &Ctx) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let now = Instant::now();
    let dt = LAST.lock().unwrap().replace(now).map_or(0.0, |t| (now - t).as_secs_f32()).min(0.1);
    let e = c.veh.unwrap_or(c.ped);
    let mut last = FLYING.lock().unwrap();
    if *last != Some(e) {
        if let Some(old) = *last {
            hold(old, false);
        }
        *last = Some(e);
    }
    hold(e, true);
    let Some(r) = native(GET_GAMEPLAY_CAM_ROT, &[2]) else { return };
    let [pitch, _, yaw] = vec_of(&r);
    ent(SET_ENTITY_HEADING, e, &[f(yaw)]);
    if crate::menu::is_open() {
        return;
    }
    let k = |vk: u16| if crate::pressed(vk) { 1.0 } else { 0.0 };
    let (fwd, right, up) = (k(0x57) - k(0x53), k(0x44) - k(0x41), k(0x20) - k(0x11));
    if fwd == 0.0 && right == 0.0 && up == 0.0 {
        return;
    }
    let step = FLY_MPS.get() * dt * if crate::pressed(0x10) { 3.0 } else { 1.0 };
    let (f3, r3) = ([-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin()], [yaw.cos(), yaw.sin(), 0.0]);
    let Some(p) = native(GET_ENTITY_COORDS, &[e[0], e[1], 0]) else { return };
    let p = vec_of(&p);
    let to: [f32; 3] = std::array::from_fn(|i| p[i] + step * (f3[i] * fwd + r3[i] * right + if i == 2 { up } else { 0.0 }));
    let at = crate::scriptthread::v3(to);
    ent(SET_ENTITY_COORDS_NO_OFFSET, e, &[at[0], at[1], 0, 1, 1, f(-1.0)]);
}

fn land(ped: [u64; 2]) {
    let Some(e) = FLYING.lock().unwrap().take() else { return };
    hold(e, false);
    let Some(p) = native(GET_ENTITY_COORDS, &[e[0], e[1], 0]) else { return };
    let p = vec_of(&p);
    let ground = |from: f32| {
        let (mut z, mut n) = (0f32, [0u64; 2]);
        let at = crate::scriptthread::v3([p[0], p[1], from]);
        native(GET_GROUND_Z_AND_NORMAL, &[at[0], at[1], &mut z as *mut f32 as u64, n.as_mut_ptr() as u64]).filter(|r| r[0] & 0xff != 0).map(|_| z)
    };
    let Some(z) = ground(p[2] + 1.0).or_else(|| ground(1000.0)) else { return };
    let lift = dims(e).map_or(1.0, |(lo, _)| -lo[2]) + 0.1;
    let at = crate::scriptthread::v3([p[0], p[1], z + lift]);
    ent(SET_ENTITY_COORDS_NO_OFFSET, e, &[at[0], at[1], 0, 1, 1, f(-1.0)]);
    if e != ped {
        ent(SET_VEHICLE_ON_GROUND_PROPERLY, e, &[0, 0, 0]);
    }
}

const PED_COMPONENT_51: u64 = 0x04DA_6540;
const PED_COMPONENT_51_CODE: [u8; 8] = [0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d];
const RUN_MULTIPLIER: u64 = 0x1C0;
static RUN_HELD: std::sync::Mutex<Option<(u64, f32)>> = std::sync::Mutex::new(None);
static RUN_NEXT: AtomicU64 = AtomicU64::new(0);
static RUN_GAME: std::sync::Mutex<Option<crate::locate::Game>> = std::sync::Mutex::new(None);

fn run_slot(g: &crate::locate::Game) -> Option<u64> {
    let ped = crate::game::player_ped(g).ok()?;
    let id = crate::mem::read::<u32>(ped + 0x9c)?;
    let f = g.base + PED_COMPONENT_51;
    if crate::mem::read::<[u8; 8]>(f) != Some(PED_COMPONENT_51_CODE) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            crate::log!("toggles: fast run off, unexpected code at {f:#x}");
        }
        return None;
    }
    let comp = crate::gamethread::call(move || unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u32) -> u64>(f)(id) })?;
    crate::mem::ptr_ok(comp).then_some(comp + RUN_MULTIPLIER)
}

fn put_run(at: u64, v: f32) {
    crate::gamethread::call(move || unsafe { (at as *mut f32).write_unaligned(v) });
}

pub fn run_tick(g: &crate::locate::Game) {
    let now = now_ms();
    if now < RUN_NEXT.load(Ordering::Relaxed) {
        return;
    }
    RUN_NEXT.store(now + 1000, Ordering::Relaxed);
    *RUN_GAME.lock().unwrap() = Some(*g);
    if !is_on(FAST_RUN) {
        restore_run(g);
        return;
    }
    let Some(at) = run_slot(g) else { return };
    let Some(cur) = crate::mem::read::<f32>(at) else { return };
    let mut held = RUN_HELD.lock().unwrap();
    if held.is_none_or(|(a, _)| a != at) {
        *held = Some((at, cur));
    }
    // the speed is the Fast run speed slider's (trainerq.rs), 1.1 to 2.0
    let want = crate::trainerq::run_mult();
    if cur != want {
        put_run(at, want);
    }
}

pub fn restore_run(g: &crate::locate::Game) {
    let Some((at, old)) = *RUN_HELD.lock().unwrap() else { return };
    if run_slot(g) == Some(at) {
        put_run(at, old.clamp(0.0, 2.0));
    }
    *RUN_HELD.lock().unwrap() = None;
}

pub fn shutdown() {
    let g = *RUN_GAME.lock().unwrap();
    if let Some(g) = g {
        restore_run(&g);
    }
    if CAM.load(Ordering::Relaxed) != 0 {
        crate::scriptthread::call(cam_off);
    }
    if is_on(SEE_THROUGH) {
        crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).map(|p| native(RESET_ENTITY_ALPHA, &[p[0], p[1]])));
    }
    if DONE.load(Ordering::Relaxed) >> JETPACK & 1 == 1 {
        crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).map(|p| jet_off([p[0], p[1]])));
    }
}

const GET_MELEE_TARGET_FOR_PED: u64 = 0xED68_02C6_E75C_1611;
const HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY: u64 = 0xEEBC_5379_8491_8413;
const GET_ENTITY_HEALTH: u64 = 0x158C_3F08_7DC9_7878;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
const APPLY_FORCE_TO_ENTITY_CENTER_OF_MASS: u64 = 0xACCB_24C8_CE25_8313;
const SET_PED_GRAVITY: u64 = 0x4952_69F5_600B_B849;
const PUSH: f32 = 18.0;
const LIFT: f32 = 7.0;
static STRUCK: std::sync::Mutex<([u64; 2], u32)> = std::sync::Mutex::new(([0; 2], 0));

fn strength(c: &Ctx) {
    let Some(t) = native(GET_MELEE_TARGET_FOR_PED, &c.ped).map(|r| [r[0], r[1]]).filter(|t| t[0] != 0) else { return };
    let hp = native(GET_ENTITY_HEALTH, &t).map_or(0, |r| r[0] as u32);
    let mut s = STRUCK.lock().unwrap();
    let hit = s.0 == t && hp < s.1;
    *s = (t, hp);
    drop(s);
    if !hit || !native(HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY, &[t[0], t[1], c.ped[0], c.ped[1], 1, 1]).is_some_and(|r| r[0] & 0xff != 0) {
        return;
    }
    let (Some(a), Some(b)) = (native(GET_ENTITY_COORDS, &[c.ped[0], c.ped[1], 0]), native(GET_ENTITY_COORDS, &[t[0], t[1], 0])) else { return };
    let (a, b) = (vec_of(&a), vec_of(&b));
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let n = dx.hypot(dy).max(0.01);
    let v = crate::scriptthread::v3([dx / n * PUSH, dy / n * PUSH, LIFT]);
    ent(SET_PED_CAN_RAGDOLL, t, &[1]);
    ent(SET_ENTITY_VELOCITY, t, &v);
    ent(APPLY_FORCE_TO_ENTITY_CENTER_OF_MASS, t, &[1, v[0], v[1], 0, 0, 1, 0]);
}

fn jetpack(c: &Ctx, sticky: bool) {
    if c.veh.is_some() || is_on(NOCLIP) {
        return;
    }
    if sticky {
        ent(SET_PED_GRAVITY, c.ped, &[0]);
        ent(SET_PED_CAN_RAGDOLL, c.ped, &[0]);
    }
    let Some(r) = native(GET_GAMEPLAY_CAM_ROT, &[2]) else { return };
    let [pitch, _, yaw] = vec_of(&r);
    let k = |vk: u16| if crate::pressed(vk) && !crate::menu::is_open() { 1.0 } else { 0.0 };
    let (fwd, right, up) = (k(0x57) - k(0x53), k(0x44) - k(0x41), k(0x20) - k(0x11));
    let speed = FLY_MPS.get() * if crate::pressed(0x10) { 3.0 } else { 1.0 };
    let (f3, r3) = ([-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin()], [yaw.cos(), yaw.sin(), 0.0]);
    let v: [f32; 3] = std::array::from_fn(|i| speed * (f3[i] * fwd + r3[i] * right + if i == 2 { up } else { 0.0 }));
    if fwd != 0.0 {
        ent(SET_ENTITY_HEADING, c.ped, &[f(yaw)]);
    }
    ent(SET_ENTITY_VELOCITY, c.ped, &crate::scriptthread::v3(v));
}

fn jet_off(ped: [u64; 2]) {
    ent(SET_PED_GRAVITY, ped, &[1]);
    ent(SET_PED_CAN_RAGDOLL, ped, &[u64::from(!is_on(RAGDOLL))]);
}

const PHOTO_MODE_THIS_FRAME: u64 = 0x21A3_A404_2A77_F3DC;
const CREATE_CAMERA: u64 = 0x15B9_93B9_A832_0786;
const DEFAULT_SCRIPTED_CAMERA: u64 = 0x0192_86A9;
const SET_CAM_ACTIVE: u64 = 0x9EC7_FF37_78D6_A435;
const RENDER_SCRIPT_CAMS: u64 = 0x1B6B_D1B0_CCD7_EE98;
const SET_CAM_COORD: u64 = 0x611B_6219_0611_82BE;
const SET_CAM_ROT: u64 = 0xF528_78E6_9C20_597E;
const SET_FOCUS_POS_AND_VEL: u64 = 0x99BA_BF1D_DA09_1077;
const GET_GAMEPLAY_CAM_COORD: u64 = 0xF467_A691_A6AC_DFDF;
const ADD_CONTROL_REQUEST: u64 = 0xFCF5_21AB_E199_E7EF;
const NO_PLAYER_CONTROL: u64 = 0x250A_2665;
static CAM_CONTROL: AtomicU64 = AtomicU64::new(0);
static CAM: AtomicU64 = AtomicU64::new(0);
static CAM_FOV: AtomicU32 = AtomicU32::new(0);
const GET_GAMEPLAY_CAM_FOV: u64 = 0x3113_91AF_0956_91A5;
const SET_CAM_FOV: u64 = 0x7726_2BD6_D899_91A6;
static CAM_AT: std::sync::Mutex<([f32; 3], Option<[u64; 2]>)> = std::sync::Mutex::new(([0.0; 3], None));

fn free_cam(c: &Ctx, first: bool) {
    if dev_off(DEV_CAM) {
        return;
    }
    let mut cam = CAM.load(Ordering::Relaxed);
    if first || cam == 0 {
        let Some(at) = native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| vec_of(&r)) else { return };
        let fov = native(GET_GAMEPLAY_CAM_FOV, &[]).map_or(0.0, |r| f32::from_bits(r[0] as u32)) / fov_factor();
        CAM_FOV.store(fov.to_bits(), Ordering::Relaxed);
        crate::unstick::drop_cams();
        cam = native(CREATE_CAMERA, &[DEFAULT_SCRIPTED_CAMERA, 0]).map_or(0, |r| r[0] & 0xffff_ffff);
        if cam == 0 || cam == 0xffff_ffff {
            ON.fetch_and(!(1 << FREECAM), Ordering::Relaxed);
            return crate::log!("toggles: free camera not created, turned off");
        }
        CAM.store(cam, Ordering::Relaxed);
        crate::unstick::remember_cam(cam);
        let e = c.veh.unwrap_or(c.ped);
        ent(FREEZE_ENTITY_POSITION, e, &[1]);
        if let Some(h) = native(ADD_CONTROL_REQUEST, &[NO_PLAYER_CONTROL, 2, 0]).map(|r| r[0] & 0xffff_ffff).filter(|&h| h != 0) {
            CAM_CONTROL.store(h, Ordering::Relaxed);
        }
        *CAM_AT.lock().unwrap() = (at, Some(e));
        let v = crate::scriptthread::v3(at);
        native(SET_CAM_COORD, &[cam, v[0], v[1], 0]);
        native(SET_CAM_ACTIVE, &[cam, 1]);
        native(RENDER_SCRIPT_CAMS, &[1, 0, 3000, 1, 0, 0]);
        crate::log!("toggles: free camera {cam:#x} at {at:?}");
    }
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let now = Instant::now();
    let dt = LAST.lock().unwrap().replace(now).map_or(0.0, |t| (now - t).as_secs_f32()).min(0.1);
    let Some(r) = native(GET_GAMEPLAY_CAM_ROT, &[2]) else { return };
    let rot = vec_of(&r);
    let rv = crate::scriptthread::v3(rot);
    native(SET_CAM_ROT, &[cam, rv[0], rv[1], 2, 0]);
    let mut at = CAM_AT.lock().unwrap();
    if !crate::menu::is_open() {
        let [pitch, _, yaw] = rot;
        let k = |vk: u16| if crate::pressed(vk) { 1.0 } else { 0.0 };
        let (fwd, right, up) = (k(0x57) - k(0x53), k(0x44) - k(0x41), k(0x20) - k(0x11));
        let step = FLY_MPS.get() * CAM_SPEED * dt * if crate::pressed(0x10) { 3.0 } else { 1.0 };
        let (f3, r3) = ([-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin()], [yaw.cos(), yaw.sin(), 0.0]);
        for i in 0..3 {
            at.0[i] += step * (f3[i] * fwd + r3[i] * right + if i == 2 { up } else { 0.0 });
        }
    }
    let v = crate::scriptthread::v3(at.0);
    native(SET_CAM_COORD, &[cam, v[0], v[1], 0]);
    native(SET_FOCUS_POS_AND_VEL, &[v[0], v[1], 0, 0]);
    let fov = f32::from_bits(CAM_FOV.load(Ordering::Relaxed));
    if fov > 0.0 {
        native(SET_CAM_FOV, &[cam, u64::from((fov * fov_factor()).clamp(1.0, 130.0).to_bits())]);
    }
}

fn fov_factor() -> f32 {
    crate::fov::STEPS[crate::fov::PICK.load(Ordering::Relaxed) % crate::fov::STEPS.len()] as f32 / 100.0
}

const CAM_SPEED: f32 = 0.33;

fn cam_off() {
    CAM.store(0, Ordering::Relaxed);
    if let Some(e) = CAM_AT.lock().unwrap().1.take() {
        ent(FREEZE_ENTITY_POSITION, e, &[0]);
    }
    CAM_CONTROL.store(0, Ordering::Relaxed);
    crate::unstick::here();
}

#[cfg(test)]
mod tests {
    #[test]
    fn auto_repair_leaves_an_open_door_on_a_whole_car() {
        use super::repair_wanted;
        assert!(!repair_wanted(true, Some(1.0), Some(1.0)));
        assert!(repair_wanted(false, Some(1.0), Some(1.0)));
        assert!(repair_wanted(true, Some(0.64), Some(1.0)));
        assert!(repair_wanted(true, Some(1.0), Some(0.98)));
        assert!(repair_wanted(true, None, Some(1.0)));
    }

    #[test]
    fn pending_vignette_pages_skip_the_active_one() {
        use super::pages_to_retire;
        assert_eq!(pages_to_retire(vec![], None), Vec::<u64>::new());
        assert_eq!(pages_to_retire(vec![0x1000, 0x2000], None), vec![0x1000, 0x2000]);
        assert_eq!(pages_to_retire(vec![0x1000, 0x2000], Some(0x2000)), vec![0x1000], "hooked again on that page");
        assert_eq!(pages_to_retire(vec![0x1000, 0, 0x1000], Some(0x3000)), vec![0x1000], "zero and repeats dropped");
    }

    #[test]
    fn picture_stub_counts_threads_in_and_out() {
        let l = super::picture_list(2, [100; 8]);
        let c = super::picture_stub(0x1_4000_0000, 0x1_3000_0000, &l);
        // both lock inc / lock dec address BUSY, relative to the next instruction
        let locks: Vec<usize> = (0..super::BUSY - 8).filter(|&i| c[i..i + 3] == [0xf0, 0x48, 0xff]).collect();
        assert_eq!(locks.len(), 2);
        assert_eq!((c[locks[0] + 3], c[locks[1] + 3]), (0x05, 0x0d));
        for i in locks {
            let disp = i32::from_le_bytes(c[i + 4..i + 8].try_into().unwrap()) as i64;
            assert_eq!(i as i64 + 8 + disp, super::BUSY as i64);
        }
        // returns 1 in al after the count goes down, as the game's own code does
        let ret = c.iter().position(|&b| b == 0xc3).unwrap();
        assert_eq!(c[ret - 14..ret - 9], [0xb0, 0x01, 0xf0, 0x48, 0xff]);
        assert_eq!(c[ret - 4..=ret], [0x48, 0x83, 0xc4, 0x28, 0xc3]);
        assert!(ret < super::BUSY);
        assert_eq!(c[super::BUSY..super::BUSY + 8], [0; 8]);
    }

    #[test]
    fn picture_stub_layout() {
        use super::{BUSY, ENTRIES, GRAPHICS, LIST, SKIP_VAR, VIGNETTES};
        assert_eq!(ENTRIES, 4 + GRAPHICS.iter().map(|g| g.1.len()).sum::<usize>());
        let (b, t) = (0x7ff0_0000_0000, 0x7fef_0000_0000);
        let l = super::picture_list(5, [0, 50, 100, 100, 200, 100, 100, 100]);
        let c = super::picture_stub(b, t, &l);
        let q = |at: usize| u64::from_le_bytes(c[at..at + 8].try_into().unwrap());
        assert_eq!(c[..8], [0xf0, 0x48, 0xff, 0x05, 0x70, 0, 0, 0], "lock inc qword [rip + 0x70] = BUSY");
        assert_eq!(c[8..14], [0x48, 0x83, 0xec, 0x28, 0x48, 0xb8]);
        assert_eq!(q(14), b + 0x052a_9590);
        assert_eq!(q(0x1a), b + 0x0ab4_8d40);
        assert_eq!(q(0x24), t + LIST as u64);
        assert_eq!(u32::from_le_bytes(c[0x2e..0x32].try_into().unwrap()) as usize, ENTRIES);
        assert_eq!(c[0x5b..0x5f], [0x75, 0xd5, 0xb0, 0x01]);
        assert_eq!(c[0x5f..0x67], [0xf0, 0x48, 0xff, 0x0d, 0x11, 0, 0, 0], "lock dec qword [rip + 0x11] = BUSY");
        assert_eq!(c[0x67..0x6c], [0x48, 0x83, 0xc4, 0x28, 0xc3]);
        assert!(c[0x6c..BUSY].iter().all(|&x| x == 0xcc));
        assert!(c[BUSY..LIST].iter().all(|&x| x == 0));
        assert_eq!(c.len(), LIST + 16 * ENTRIES);
        let e = |i: usize| {
            let w = |f: usize| u32::from_le_bytes(c[LIST + 16 * i + 4 * f..][..4].try_into().unwrap());
            (w(0), f32::from_bits(w(1)), f32::from_bits(w(2)))
        };
        assert_eq!((VIGNETTES[5].0, e(0), e(3)), ("Pink", (0x2e2, 1.0, 0.0), (0x2e5, 0.6, 0.0)));
        assert_eq!((e(4), e(5), e(8)), ((0x298, 1.0, 0.0), (0x29b, 64.0, 0.0), (0x2a1, 10000.0, 0.0)));
        assert_eq!((GRAPHICS[1].0, e(10)), ("Motion blur", (0x293, 0.0, 0.5)));
        assert_eq!(e(12).0, 0x2bb | SKIP_VAR);
        assert_eq!((GRAPHICS[4].0, e(23), e(24)), ("Chromatic aberration", (0x336, 0.1, 0.0), (0x337, 0.1, 0.0)));
        assert_eq!((GRAPHICS[7].0, e(27)), ("Tint blue", (0x2a9 | SKIP_VAR, 0.0, 1.0)));
        assert!(super::picture_list(0, [100; 8]).iter().all(|x| x[0] & SKIP_VAR != 0));
        use super::graphics_next as n;
        assert_eq!((n(100, true), n(195, true), n(200, true), n(475, true), n(500, true), n(1000, true)), (105, 200, 225, 500, 550, 0));
        assert_eq!((n(105, false), n(200, false), n(225, false), n(500, false), n(550, false), n(0, false)), (100, 195, 200, 475, 500, 1000));
        let mut p = 0;
        let mut seen = 1;
        while n(p, true) != 0 {
            assert_eq!(n(n(p, true), false), p);
            p = n(p, true);
            seen += 1;
        }
        assert_eq!(seen, 41 + 12 + 10);
    }
}

pub const RESET_ENTITY_ALPHA_ID: u64 = 0xB886_2654_8BB4_610B;
