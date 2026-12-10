// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;
const CHANGE_PLAYER_TO_PED: u64 = 0x0AB7_68C9_0340_657C;
const GET_PARTNER_CHARACTER_HASH: u64 = 0xD619_914E_19AA_62DD;
const QUERY_PERSCHAR_INDEX_FROM_HASH: u64 = 0xCFF4_391A_EED2_20A9;
const GET_PERSCHAR_PED_INDEX: u64 = 0x9351_E011_CE38_F58E;
const GET_PERSCHAR_INDEX_FROM_PED_INDEX: u64 = 0xC2AF_EF69_CD5E_1C47;
const GET_PERSCHAR_INFO_HASH: u64 = 0xE14D_40F7_F7B2_B95D;
const IS_PLAYER_SWITCH_IN_PROGRESS: u64 = 0xAD68_86E2_12DF_34E0;
const CHARACTER_IS_SWITCHING: u64 = 0xDDDB_538E_4C47_4272;
const IS_CUTSCENE_PLAYING: u64 = 0x5729_0336_25ED_A6F2;
const IS_SCREEN_FADED_OUT: u64 = 0x20D0_07B8_0AB8_D37F;
const HAS_ROUTE_IN_GPS_SLOT: u64 = 0xA622_71C0_366E_CBA9;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;
const SET_ENTITY_INVINCIBLE: u64 = 0x3BD9_0347_5A3C_78C9;
const GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS: u64 = 0x4F1E_D7B7_E766_0CD7;
const SET_ENTITY_COORDS: u64 = crate::scriptthread::SET_ENTITY_COORDS;

static ORIGINAL: Mutex<Option<[u64; 2]>> = Mutex::new(None);
static BORROWED: Mutex<Option<[u64; 2]>> = Mutex::new(None);

fn yes(id: u64, args: &[u64]) -> bool {
    native(id, args).is_some_and(|r| r[0] & 0xff != 0)
}

pub(crate) fn busy(me: [u64; 2]) -> Option<&'static str> {
    if yes(IS_PLAYER_SWITCH_IN_PROGRESS, &[]) || yes(CHARACTER_IS_SWITCHING, &[]) {
        Some(tr("a switch is already going on"))
    } else if yes(IS_CUTSCENE_PLAYING, &[]) || yes(IS_SCREEN_FADED_OUT, &[]) {
        Some(tr("not during a cutscene"))
    } else if crate::spawn::MISSION_GPS_SLOTS.iter().any(|&s| yes(HAS_ROUTE_IN_GPS_SLOT, &[s])) {
        Some(tr("not during a mission"))
    } else if native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).is_some_and(|r| r[0] != 0) {
        Some(tr("get out of the car first"))
    } else {
        None
    }
}

pub(crate) fn played_character() -> u32 {
    crate::scriptthread::call(|| {
        let me = native(PLAYER_PED_ID, &[])?;
        let i = native(GET_PERSCHAR_INDEX_FROM_PED_INDEX, &[me[0], me[1]]).filter(|r| r[0] != 0)?;
        native(GET_PERSCHAR_INFO_HASH, &[i[0], i[1]]).map(|r| r[0] as u32)
    })
    .flatten()
    .unwrap_or(0)
}

fn story_character(p: [u64; 2]) -> bool {
    native(GET_PERSCHAR_INDEX_FROM_PED_INDEX, &p).filter(|r| r[0] != 0).and_then(|i| native(GET_PERSCHAR_INFO_HASH, &[i[0], i[1]])).is_some_and(|r| r[0] as u32 != 0)
}

fn become_ped(me: [u64; 2], p: [u64; 2]) -> bool {
    let side = crate::scriptthread::v3([1.5, 0.0, 0.0]);
    if let Some(w) = native(GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS, &[me[0], me[1], side[0], side[1]]) {
        native(SET_ENTITY_COORDS, &[p[0], p[1], w[0], w[1], 0, 1, 1, 0, u64::from((-1.0f32).to_bits())]);
    }
    let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
    native(CHANGE_PLAYER_TO_PED, &[player, p[0], p[1], 0, 0, 0]);
    native(PLAYER_PED_ID, &[]).is_some_and(|r| [r[0], r[1]] == p)
}

pub fn switch_lead() -> String {
    if ORIGINAL.lock().unwrap().is_some() {
        // playing the partner (or anyone): return to the lead first, then switch as usual
        let back = back_to_me();
        if ORIGINAL.lock().unwrap().is_some() {
            return back;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    crate::scriptthread::call(|| {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        if let Some(why) = busy(me) {
            return Some(why.to_string());
        }
        let partner = native(GET_PARTNER_CHARACTER_HASH, &[])?[0] as u32;
        let e = native(QUERY_PERSCHAR_INDEX_FROM_HASH, &[u64::from(partner)]).filter(|r| r[0] != 0)?;
        let p = native(GET_PERSCHAR_PED_INDEX, &[e[0], e[1]]).map(|r| [r[0], r[1]]).filter(|p| p[0] != 0 && yes(DOES_ENTITY_EXIST, p))?;
        let ok = become_ped(me, p);
        log!("swap: lead switch to {partner:#x}: {ok}");
        Some(if ok { tr("switched").to_string() } else { tr("the game did not switch").to_string() })
    })
    .flatten()
    .unwrap_or_else(|| tr("your partner is not available here").into())
}

pub fn play_nearest(g: &Game) -> String {
    let Ok(me_e) = crate::game::player_ped(g) else { return tr("no player").into() };
    let Some(at) = crate::game::world_position(me_e) else { return tr("no player").into() };
    let mut near: Vec<(f32, u64)> = crate::people::peds_near(g, me_e, at, 10.0).into_iter().filter_map(|e| crate::game::world_position(e).map(|q| ((q[0] - at[0]).hypot(q[1] - at[1]), e))).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    play_from(g, near.into_iter().map(|x| x.1).collect(), tr("nobody within 10 m"))
}

pub fn play_from(g: &Game, near: Vec<u64>, none: &str) -> String {
    let base = g.base;
    let r = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        if let Some(why) = busy(me) {
            return Some(Err(why.to_string()));
        }
        let p = near.into_iter().map(|e| crate::scriptthread::handle_of(base, e)).find(|&p| {
            p[0] != 0 && yes(DOES_ENTITY_EXIST, &p) && !yes(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1]) && yes(IS_PED_HUMAN, &p) && !story_character(p)
        })?;
        Some(if become_ped(me, p) { Ok(me) } else { Err(tr("the game did not switch").to_string()) })
    })
    .flatten();
    match r {
        Some(Ok(me)) => {
            ORIGINAL.lock().unwrap().get_or_insert(me);
            save_playas();
            log!("swap: playing as a nearby person");
            tr("you are them now (Back to yourself to return)").into()
        }
        Some(Err(e)) => e,
        None => none.into(),
    }
}

pub fn play_as(g: &Game, key: u64, name: &str) -> String {
    play_as_dressed(g, key, name, 0)
}

fn play_as_dressed(g: &Game, key: u64, name: &str, outfit: u32) -> String {
    adopt_playas();
    if ORIGINAL.lock().unwrap().is_some() {
        // still someone else (a previous Play-as): go back first, else the new body would be
        // refused and the player would stay the previous one
        let back = back_to_me();
        if ORIGINAL.lock().unwrap().is_some() {
            return back;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    play_spawned(g, name, Some(key), outfit, |g| crate::people::spawn_story_uncapped(g, key))
}

pub fn play_animal(g: &Game, key: u64, name: &str) -> String {
    if is_borrowed() {
        let r = back_to_me();
        if is_borrowed() {
            return r;
        }
    }
    play_spawned(g, name, None, 0, |g| {
        crate::people::spawn_beside(g, key).inspect(|&p| {
            crate::scriptthread::call(move || native(SET_ENTITY_INVINCIBLE, &[p[0], p[1], 1]));
        })
    })
}

/// `key`: the model the player must end up as (checked, and undone if the game did not switch).
fn play_spawned(g: &Game, name: &str, key: Option<u64>, outfit: u32, spawn: impl FnOnce(&Game) -> Result<[u64; 2], String>) -> String {
    let why = crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).and_then(|r| busy([r[0], r[1]]))).flatten();
    if let Some(why) = why {
        return why.into();
    }
    let p = match spawn(g) {
        Ok(p) => p,
        Err(e) => return format!("{name}: {e}"),
    };
    if outfit != 0 && !crate::outfit::wear_hash(g, p, outfit) {
        log!("swap: outfit {outfit:08x} not applied to {name}");
    }
    let r = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        if let Some(why) = busy(me) {
            return Some(Err(why));
        }
        Some(if become_ped(me, p) { Ok(me) } else { Err(tr("the game did not switch")) })
    })
    .flatten();
    match r {
        Some(Ok(me)) => {
            *ORIGINAL.lock().unwrap() = Some(me);
            *BORROWED.lock().unwrap() = Some(p);
            save_playas();
            log!("swap: playing as {name} {p:x?}");
            let Some(key) = key else { return tr("you are {name} now (Back to yourself to return)").replacen("{name}", name, 1) };
            match confirm_model(g, key) {
                Ok(got) => {
                    log!("swap: playas {name} confirmed, player model {got:016x}");
                    tr("you are {name} now (Back to yourself to return)").replacen("{name}", name, 1)
                }
                Err(got) => {
                    log!("swap: playas {name} NOT confirmed: wanted {key:016x}, player model {got:016x?}; going back");
                    back_to_me();
                    format!("{name}: {}", tr("the game did not switch"))
                }
            }
        }
        other => {
            crate::people::delete(p);
            other.map_or("script thread not ready", |e| e.err().unwrap_or("")).into()
        }
    }
}

/// Your own ped while you play as someone else (kept for Back to yourself).
pub fn original() -> Option<[u64; 2]> {
    *ORIGINAL.lock().unwrap()
}

pub fn is_borrowed() -> bool {
    ORIGINAL.lock().unwrap().is_some()
}

pub fn not_human() -> bool {
    crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).is_some_and(|r| !yes(IS_PED_HUMAN, &[r[0], r[1]]))) == Some(true)
}

const SET_ENTITY_ALPHA: u64 = 0xE261_8458_F208_96D4;
const RESET_ENTITY_ALPHA: u64 = crate::toggles::RESET_ENTITY_ALPHA_ID;
const SET_ENTITY_COLLISION_ID: u64 = 0xF6BA_C473_0990_7DF6;
const FREEZE_ENTITY_POSITION_ID: u64 = 0x294E_68AB_8261_0485;

/// "pid handle0 handle1" of a lead this mod hid, beside the log, so a reloaded core knows what
/// it (and only it) has to bring back.
fn hidden_file() -> Option<std::path::PathBuf> {
    crate::log::beside("lead-hidden.txt")
}

/// The lead this mod hid in this game process, if any.
fn hidden_by_us() -> Option<[u64; 2]> {
    let text = std::fs::read_to_string(hidden_file()?).ok()?;
    let w: Vec<u64> = text.split_whitespace().filter_map(|x| u64::from_str_radix(x, 16).ok()).collect();
    (w.len() == 3 && w[0] == u64::from(std::process::id())).then(|| [w[1], w[2]])
}

/// Hides the lead the partner replaces (invisible, no collision, frozen) or brings her back.
/// Bringing back only undoes this mod's own hiding (recorded in `lead-hidden.txt`): a ped a
/// mission or cutscene froze or hid is left alone. Runs on the script thread.
fn hide_lead(own: [u64; 2], hide: bool) {
    if hide {
        if let Some(f) = hidden_file() {
            let _ = std::fs::write(f, format!("{:x} {:x} {:x}", std::process::id(), own[0], own[1]));
        }
        native(SET_ENTITY_ALPHA, &[own[0], own[1], 0, 0]);
    } else {
        if hidden_by_us() != Some(own) {
            return;
        }
        if let Some(f) = hidden_file() {
            let _ = std::fs::remove_file(f);
        }
        native(RESET_ENTITY_ALPHA, &[own[0], own[1]]);
    }
    native(SET_ENTITY_COLLISION_ID, &[own[0], own[1], u64::from(!hide), 0, 0]);
    native(FREEZE_ENTITY_POSITION_ID, &[own[0], own[1], u64::from(hide)]);
}

/// The model key of the ped the game now treats as the player (entity +0x20 model info, +0x60 key).
fn player_model_key(g: &Game) -> Option<u64> {
    let e = crate::game::current_player_ped(g).ok()?;
    let mi = crate::mem::read::<u64>(e + 0x20).filter(|&v| crate::mem::ptr_ok(v))?;
    crate::mem::read::<u64>(mi + 0x60)
}

/// Waits (up to 3 s) until the player ped is built from `key`. Ok(key) or Err(last key seen).
fn confirm_model(g: &Game, key: u64) -> Result<u64, Option<u64>> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let got = player_model_key(g);
        if got == Some(key) {
            return Ok(key);
        }
        if std::time::Instant::now() >= until {
            return Err(got);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// "pid own0 own1 borrowed0 borrowed1" of a Play-as in place, beside the log, so a reloaded core
/// still knows it is someone else and Back to yourself works.
fn playas_file() -> Option<std::path::PathBuf> {
    crate::log::beside("playas.txt")
}

fn save_playas() {
    let Some(f) = playas_file() else { return };
    let o = *ORIGINAL.lock().unwrap();
    let b = BORROWED.lock().unwrap().unwrap_or([0, 0]);
    let _ = match o {
        Some(o) => std::fs::write(f, format!("{:x} {:x} {:x} {:x} {:x}", std::process::id(), o[0], o[1], b[0], b[1])),
        None => std::fs::remove_file(f),
    };
}

fn parse_playas(text: &str, pid: u32) -> Option<([u64; 2], Option<[u64; 2]>)> {
    let w: Vec<u64> = text.split_whitespace().filter_map(|x| u64::from_str_radix(x, 16).ok()).collect();
    (w.len() == 5 && w[0] == u64::from(pid)).then(|| ([w[1], w[2]], (w[3] != 0).then_some([w[3], w[4]])))
}

/// After a core reload the statics are empty: take the recorded Play-as back from the file.
fn adopt_playas() {
    if ORIGINAL.lock().unwrap().is_some() {
        return;
    }
    let Some((o, b)) = playas_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| parse_playas(&t, std::process::id())) else { return };
    *ORIGINAL.lock().unwrap() = Some(o);
    *BORROWED.lock().unwrap() = b;
    log!("swap: adopted a Play-as from before the reload (own {o:x?})");
}

pub fn back_to_me() -> String {
    adopt_playas();
    let Some(own) = *ORIGINAL.lock().unwrap() else { return tr("you are yourself").into() };
    let r = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        if !yes(DOES_ENTITY_EXIST, &own) {
            return Some(Err(tr("your own ped is gone")));
        }
        if let Some(why) = busy(me) {
            return Some(Err(why));
        }
        hide_lead(own, false);
        Some(if become_ped(me, own) { Ok(()) } else { Err(tr("the game did not switch")) })
    })
    .flatten();
    match r {
        Some(Ok(())) => {
            PARTNER_ON.store(false, Ordering::Relaxed);
            *ORIGINAL.lock().unwrap() = None;
            if let Some(b) = BORROWED.lock().unwrap().take() {
                crate::people::delete(b);
            }
            save_playas();
            log!("swap: back to yourself {own:x?}");
            tr("back to yourself").into()
        }
        Some(Err(e)) => {
            if e == tr("your own ped is gone") {
                *ORIGINAL.lock().unwrap() = None;
                *BORROWED.lock().unwrap() = None;
                save_playas();
            }
            e.into()
        }
        None => "script thread not ready".into(),
    }
}

// Partner replacement, ported from VI-Patch's "Mandy replaces Lucia" (cave 1, by ZiZc3): the game's
// model registry (a hashed map of 64-bit model keys to u32 model indexes) is changed so that Lucia's
// key resolves to the partner's model, and the partner's model info reports Lucia's key at +0x60. The
// player stays Lucia (switches, missions, Jason's scenes keep working); every Lucia ped created from
// then on (a character switch, a loaded save) is built from the partner's model. Data writes only.
/// F6 prompt action: apply the partner replacement now.
pub const PARTNER_ACTION: usize = 9003;

/// Lucia's player-character model key.
const LUCIA_KEY: u64 = 0x6B13_B6B4_3F95_9856;
/// Model key map (Xbox 1.0.2.1; PS5 0xE561804 / 0xE561808): u32 bucket count, then buckets of 0x58
/// bytes: +4 u32 entries, +8 *u64 keys, +0x18 *u32 model indexes (the lookup at 0xbf810).
const MAP_BUCKETS: u64 = 0x76d_5cd4;
const MAP: u64 = 0x76d_5cd8;

#[derive(Clone, Copy)]
struct Applied {
    partner: u64,
    lucia_slot: u64,
    lucia_index: u32,
    partner_mi: u64,
    partner_index: u32,
}

static APPLIED: Mutex<Option<Applied>> = Mutex::new(None);

/// The address of `key`'s u32 model index in the map; every read guarded.
fn map_slot(g: &Game, key: u64) -> Option<u64> {
    let n = u64::from(crate::mem::read::<u32>(g.base + MAP_BUCKETS)?.min(1 << 24)).max(1);
    let b = g.base + MAP + (key % n) * 0x58;
    let count = crate::mem::read::<u32>(b + 4)?.min(1 << 16);
    let keys = crate::mem::read::<u64>(b + 8).filter(|&p| crate::mem::ptr_ok(p))?;
    let vals = crate::mem::read::<u64>(b + 0x18).filter(|&p| crate::mem::ptr_ok(p))?;
    let i = (0..u64::from(count)).find(|&i| crate::mem::read::<u64>(keys + i * 8) == Some(key))?;
    crate::mem::read::<u32>(vals + i * 4).map(|_| vals + i * 4)
}

/// The key (other than Lucia's) whose map entry holds `index`: a walk of the whole map, for the
/// rare undo of a swap whose partner is no longer known. Each bucket's keys and indexes are read
/// in one go (it was one read per entry, a system call each).
fn map_key_of(g: &Game, index: u32) -> Option<u64> {
    let n = u64::from(crate::mem::read::<u32>(g.base + MAP_BUCKETS)?.min(1 << 24)).max(1);
    (0..n).find_map(|bi| {
        if crate::stopping() {
            return None;
        }
        let b = g.base + MAP + bi * 0x58;
        let count = crate::mem::read::<u32>(b + 4)?.min(1 << 16) as usize;
        if count == 0 {
            return None;
        }
        let keys = crate::mem::read::<u64>(b + 8).filter(|&p| crate::mem::ptr_ok(p))?;
        let vals = crate::mem::read::<u64>(b + 0x18).filter(|&p| crate::mem::ptr_ok(p))?;
        let keys = crate::mem::read_bytes(keys, count * 8)?;
        let vals = crate::mem::read_bytes(vals, count * 4)?;
        key_with_index(&keys, &vals, index)
    })
}

/// In one bucket's key array (u64s) and index array (u32s): the key other than Lucia's whose
/// index is `index`.
fn key_with_index(keys: &[u8], vals: &[u8], index: u32) -> Option<u64> {
    keys.chunks_exact(8).zip(vals.chunks_exact(4)).find_map(|(k, v)| {
        let k = u64::from_le_bytes(k.try_into().ok()?);
        (k != LUCIA_KEY && u32::from_le_bytes(v.try_into().ok()?) == index).then_some(k)
    })
}

fn model_info_of(g: &Game, index: u32) -> Option<u64> {
    let idx = index & 0x3f_ffff;
    (idx != 0x3f_ffff).then_some(())?;
    crate::spawn::model_info(g, idx)
}

/// Compare-and-swap of a u32 the game owns, after a guarded read shows the page is there.
/// Game thread only.
fn cas_u32(at: u64, old: u32, new: u32) -> bool {
    at & 3 == 0 && crate::mem::read::<u32>(at) == Some(old) && unsafe { &*(at as *const AtomicU32) }.compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// As [`cas_u32`] for a u64.
fn cas_u64(at: u64, old: u64, new: u64) -> bool {
    at & 7 == 0 && crate::mem::read::<u64>(at) == Some(old) && unsafe { &*(at as *const AtomicU64) }.compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// "pid partner lucia_index partner_index" of the swap in place, beside the log: a reloaded core
/// (or one whose settings lost the partner) can then adopt and undo it without a model search.
fn record_file() -> Option<std::path::PathBuf> {
    crate::log::beside("partner-swap.txt")
}

fn record(a: Option<&Applied>) {
    let Some(f) = record_file() else { return };
    let _ = match a {
        Some(a) => std::fs::write(f, format!("{:x} {:x} {:x} {:x}", std::process::id(), a.partner, a.lucia_index, a.partner_index)),
        None => std::fs::remove_file(f),
    };
}

/// The recorded swap of this game process: (partner, lucia_index, partner_index).
fn recorded() -> Option<(u64, u32, u32)> {
    let text = std::fs::read_to_string(record_file()?).ok()?;
    let w: Vec<u64> = text.split_whitespace().filter_map(|x| u64::from_str_radix(x, 16).ok()).collect();
    (w.len() == 4 && w[0] == u64::from(std::process::id())).then(|| (w[1], w[2] as u32, w[3] as u32))
}

/// The search for a swap an earlier load of this mod left behind, once per core instance. It
/// walks the whole model map and up to 0x40000 model infos (seconds of guarded reads), so it runs
/// as a background job; the worker only looks at its state. It used to run on the worker inside
/// the `player` section and held the whole tick for seconds after a load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Search {
    Idle,
    Running,
    /// Searched for Lucia's slot holding `index` (model info `mi`): the partner's key and Lucia's
    /// own model index when a leftover swap was found.
    Done { mi: u64, index: u32, found: Option<(u64, u32)> },
}

static SEARCH: Mutex<Search> = Mutex::new(Search::Idle);

enum Leftover {
    None,
    /// The search runs: decide on a later tick.
    Pending,
    /// A swap in place; `true` when its model info lost Lucia's tag and needs it back.
    Found(Applied, bool),
}

/// Whether the leftover search has not finished yet.
fn searching() -> bool {
    *SEARCH.lock().unwrap() == Search::Running
}

/// What the search found, for Lucia's slot holding `index` with model info `mi`; None when it
/// searched for something else.
fn search_result(s: Search, mi: u64, index: u32) -> Option<(u64, u32)> {
    match s {
        Search::Done { mi: m, index: i, found } if m == mi && i == index => found,
        _ => None,
    }
}

/// What the worker does with the search state for Lucia's slot holding `index` (model info `mi`).
#[derive(Debug, PartialEq, Eq)]
enum SearchStep {
    /// Nothing searched for this slot yet: start a background search.
    Start,
    /// A search runs: decide on a later tick.
    Wait,
    /// The search for this very slot is done: its answer.
    Answer(Option<(u64, u32)>),
}

/// One search per slot state. A search done for another slot (Lucia's own model when the core
/// started, then a swap that lost its record) starts a new one: it used to answer None for good,
/// so a swap whose record was lost was never adopted and failed every retry and every reload.
fn search_step(s: Search, mi: u64, index: u32) -> SearchStep {
    match s {
        Search::Running => SearchStep::Wait,
        Search::Idle => SearchStep::Start,
        Search::Done { mi: m, index: i, .. } if m == mi && i == index => SearchStep::Answer(search_result(s, mi, index)),
        Search::Done { .. } => SearchStep::Start,
    }
}

/// What the model info in Lucia's map slot says, from its tag (+0x60) and the map entry of the
/// key in that tag.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum SlotTag {
    /// Tagged with Lucia's key: her own model, or a whole swap (the partner's model retagged).
    Lucia,
    /// A swap that lost its tag: the slot holds the partner's model index and that model info
    /// reports the partner's own key again (an undo that restored only the tag). The game builds
    /// Lucia from the partner's model but nothing here knew it, so every apply failed with "slot
    /// already holds the partner".
    Untagged(u64),
    /// Something else: left alone.
    Other,
}

/// Low 22 bits of a model index: the model itself (the top bits are flags).
fn same_model(a: u32, b: u32) -> bool {
    a & 0x3f_ffff == b & 0x3f_ffff
}

fn slot_tag(tag: u64, tag_index: Option<u32>, index: u32) -> SlotTag {
    if tag == LUCIA_KEY {
        SlotTag::Lucia
    } else if tag != 0 && tag_index.is_some_and(|i| same_model(i, index)) {
        SlotTag::Untagged(tag)
    } else {
        SlotTag::Other
    }
}

/// The recorded swap if it is the one now in Lucia's slot: partner key and Lucia's own index.
/// A record whose partner index has other flag bits still names the same model.
fn record_matches(rec: Option<(u64, u32, u32)>, partner: Option<u64>, index: u32) -> Option<(u64, u32)> {
    let (p, lucia, pi) = rec?;
    (same_model(pi, index) && !same_model(lucia, index) && partner.is_none_or(|k| k == p)).then_some((p, lucia))
}

/// The partner key and Lucia's own model index of a leftover swap with Lucia's slot at `index`.
fn search_leftover(g: &Game, mi: u64, index: u32) -> Option<(u64, u32)> {
    // a swap leaves the partner's own map entry alone, so another key holds the same index; none
    // (Lucia's slot holds her own model, the usual case) skips the long model info walk
    let partner = map_key_of(g, index)?;
    let Some(own) = find_tagged(g, LUCIA_KEY, mi) else {
        log!("swap: key {partner:016x} shares Lucia's index {index:#x} but no second Lucia-tagged model info; left alone");
        return None;
    };
    Some((partner, (index & !0x3f_ffff) | own))
}

/// A swap left in the game by an earlier load of this mod (a hot-reload resets the statics), or
/// one this core lost track of: Lucia's slot holds a model whose info reports her key while her
/// own model info still exists, or holds the partner's model whose tag went back to the partner.
fn leftover(g: &Game) -> Leftover {
    let Some(lucia_slot) = map_slot(g, LUCIA_KEY) else { return Leftover::None };
    let Some(index) = crate::mem::read::<u32>(lucia_slot) else { return Leftover::None };
    let Some(mi) = model_info_of(g, index) else { return Leftover::None };
    let Some(tag) = crate::mem::read::<u64>(mi + 0x60) else { return Leftover::None };
    let tag_index = (tag != LUCIA_KEY && tag != 0).then(|| model_index_at(g, tag)).flatten();
    let (partner, retag) = match slot_tag(tag, tag_index, index) {
        SlotTag::Lucia => (None, false),
        SlotTag::Untagged(p) => (Some(p), true),
        SlotTag::Other => return Leftover::None,
    };
    if let Some((p, lucia_index)) = record_matches(recorded(), partner, index)
        && model_index_at(g, p).is_some_and(|i| same_model(i, index))
        && model_info_of(g, lucia_index).is_some_and(|m| m != mi && crate::mem::read::<u64>(m + 0x60) == Some(LUCIA_KEY))
    {
        return Leftover::Found(Applied { partner: p, lucia_slot, lucia_index, partner_mi: mi, partner_index: index }, retag);
    }
    // nothing recorded: search once per slot state, off the worker
    let mut s = SEARCH.lock().unwrap();
    match search_step(*s, mi, index) {
        SearchStep::Wait => Leftover::Pending,
        SearchStep::Start => {
            *s = Search::Running;
            drop(s);
            let g = *g;
            let started = crate::background(move || {
                let found = crate::perf::time(&crate::perf::PLAYER_STEPS[crate::perf::P_SEARCH], || search_leftover(&g, mi, index));
                // an unload cut the walk short: what it saw is not an answer
                *SEARCH.lock().unwrap() = if crate::stopping() { Search::Idle } else { Search::Done { mi, index, found } };
            });
            if !started {
                *SEARCH.lock().unwrap() = Search::Idle;
                return Leftover::None;
            }
            Leftover::Pending
        }
        SearchStep::Answer(Some((p, own))) if partner.is_none_or(|k| k == p) => Leftover::Found(Applied { partner: p, lucia_slot, lucia_index: own, partner_mi: mi, partner_index: index }, retag),
        SearchStep::Answer(_) => Leftover::None,
    }
}

/// Points Lucia's key at the partner's model (and back with `None`). Idempotent; `Ok(true)` only
/// when something changed. Every write to the game's map, model info and heap runs on the game
/// thread as a compare-and-swap.
fn apply(g: &Game, partner: Option<u64>) -> Result<bool, String> {
    let partner = partner.filter(|&p| p != LUCIA_KEY);
    let mut st = APPLIED.lock().unwrap();
    let mut changed = false;
    let found = if st.is_none() { leftover(g) } else { Leftover::None };
    if let Leftover::Pending = found {
        // no change until the search says whether an earlier swap has to be adopted
        return Ok(false);
    }
    if let Leftover::Found(a, retag) = found {
        if retag && partner == Some(a.partner) {
            // the swap lost Lucia's tag on the partner's model info: put it back, as apply does
            let ok = crate::gamethread::call(move || cas_u64(a.partner_mi + 0x60, a.partner, LUCIA_KEY)).ok_or("game thread not ready")?;
            if !ok {
                return Err("the game changed the partner's model info meanwhile".into());
            }
        }
        log!("swap: Lucia's key already uses {:016x} (adopted{}; her own index {:#x})", a.partner, if retag { ", tag lost" } else { "" }, a.lucia_index);
        record(Some(&a));
        *st = Some(a);
        if partner == Some(a.partner) {
            patch_cached(g, a.lucia_index, a.partner_index);
            return Ok(true);
        }
        changed = true;
    }
    if let Some(mut a) = *st {
        // the map's buckets may move (the slot address kept from the apply then reads something
        // else): an undo through the old address restored only the tag and left Lucia's slot on
        // the partner's model with no record of it, the state "slot already holds the partner"
        let Some(slot) = map_slot(g, LUCIA_KEY) else { return Err("Lucia's model key not found".into()) };
        if slot != a.lucia_slot {
            log!("swap: Lucia's map entry moved {:#x} -> {slot:#x}", a.lucia_slot);
            a.lucia_slot = slot;
            *st = Some(a);
        }
        if partner == Some(a.partner) && crate::mem::read::<u32>(a.lucia_slot) == model_index_at(g, a.partner) && crate::mem::read::<u64>(a.partner_mi + 0x60) == Some(LUCIA_KEY) {
            return Ok(changed);
        }
        // undo (also when the partner changed); the slot and model info are the game's and stay put
        let done = crate::gamethread::call(move || {
            cas_u32(a.lucia_slot, a.partner_index, a.lucia_index);
            cas_u64(a.partner_mi + 0x60, LUCIA_KEY, a.partner);
        });
        if done.is_none() {
            return Err("game thread not ready".into());
        }
        if crate::mem::read::<u32>(a.lucia_slot).is_some_and(|i| same_model(i, a.partner_index)) {
            // the slot still holds the partner: keep the record so the next try undoes it again
            return Err("Lucia's slot did not go back to her own model".into());
        }
        patch_cached(g, a.partner_index, a.lucia_index);
        *st = None;
        record(None);
        changed = true;
        log!("swap: Lucia's model key restored");
    }
    let Some(partner) = partner else { return Ok(changed) };
    let lucia_slot = map_slot(g, LUCIA_KEY).ok_or("Lucia's model key not found")?;
    let partner_slot = map_slot(g, partner).ok_or("the partner's model key not found")?;
    let lucia_index = crate::mem::read::<u32>(lucia_slot).ok_or("unreadable")?;
    let partner_index = crate::mem::read::<u32>(partner_slot).ok_or("unreadable")?;
    let partner_mi = model_info_of(g, partner_index).ok_or("the partner's model is not registered")?;
    let tag = crate::mem::read::<u64>(partner_mi + 0x60).ok_or("unreadable")?;
    if tag != partner && tag != LUCIA_KEY {
        return Err(format!("the partner's model info does not match its key ({tag:x})"));
    }
    if lucia_index & 0x3f_ffff == partner_index & 0x3f_ffff {
        return Err("Lucia's slot already holds the partner but no swap was found".into());
    }
    model_info_of(g, lucia_index).ok_or("Lucia's model is not registered")?;
    let ok = crate::gamethread::call(move || {
        // a different earlier partner state may have left only the tag: either value is taken
        if !cas_u64(partner_mi + 0x60, tag, LUCIA_KEY) {
            return false;
        }
        if !cas_u32(lucia_slot, lucia_index, partner_index) {
            cas_u64(partner_mi + 0x60, LUCIA_KEY, partner);
            return false;
        }
        true
    })
    .ok_or("game thread not ready")?;
    if !ok {
        return Err("the game changed the model map meanwhile".into());
    }
    let a = Applied { partner, lucia_slot, lucia_index, partner_mi, partner_index };
    record(Some(&a));
    *st = Some(a);
    patch_cached(g, lucia_index, partner_index);
    log!("swap: Lucia's key now uses {partner:016x} (index {lucia_index:#x} -> {partner_index:#x}, mi {partner_mi:#x})");
    Ok(true)
}

/// Model references resolved at boot (vtable 0x62f89e0, built at 0x13b0f10: +0x30 u32 model index,
/// +0x50 u64 key). The lead's reference is resolved before the mod runs, so the map write alone never
/// reaches her: rewrite the cached index of every Lucia reference. The heap is scanned from this
/// thread (reads only); the matches are checked again and rewritten with a compare-and-swap on the
/// game thread, so a block freed or reused during the scan is never written. Returns the count.
const MODEL_REF_VT: u64 = 0x62f_89e0;

/// Cached model reference rewrites (from, to) waiting for the heap scan, in the order asked, and
/// whether a background job is working through them. The scan reads every private read-write
/// region of the game (gigabytes, 2.5 s and more in the logs): it ran on the worker and held the
/// whole tick for that long each time the partner swap was applied after a load.
struct Patches {
    todo: std::collections::VecDeque<(u32, u32)>,
    running: bool,
}

static PATCHES: Mutex<Patches> = Mutex::new(Patches { todo: std::collections::VecDeque::new(), running: false });

impl Patches {
    /// Queues a rewrite; true when a job has to be started for it. A rewrite that only undoes
    /// the one still waiting before it (apply then undo before the scan got to it) cancels both.
    fn push(&mut self, from: u32, to: u32) -> bool {
        if from == to {
            return false;
        }
        if self.todo.back() == Some(&(to, from)) {
            self.todo.pop_back();
        } else {
            self.todo.push_back((from, to));
        }
        let start = !self.running && !self.todo.is_empty();
        self.running |= start;
        start
    }

    /// The next rewrite for the job; None ends the job (and lets the next push start one).
    fn next(&mut self) -> Option<(u32, u32)> {
        let n = self.todo.pop_front();
        self.running = n.is_some();
        n
    }

    /// Unload: what is left is dropped.
    fn abandon(&mut self) {
        self.todo.clear();
        self.running = false;
    }
}

/// Rewrites Lucia's cached model references `from` -> `to` from a background job (in order with
/// the ones queued before). The worker returns at once.
fn patch_cached(g: &Game, from: u32, to: u32) {
    if !PATCHES.lock().unwrap().push(from, to) {
        return;
    }
    let base = g.base;
    let started = crate::background(move || {
        loop {
            let next = {
                let mut p = PATCHES.lock().unwrap();
                if crate::stopping() {
                    p.abandon();
                    return;
                }
                p.next()
            };
            let Some((from, to)) = next else { return };
            crate::perf::time(&crate::perf::PLAYER_STEPS[crate::perf::P_SEARCH], || scan_and_patch(base, from, to));
        }
    });
    if !started {
        PATCHES.lock().unwrap().abandon();
    }
}

fn scan_and_patch(base: u64, from: u32, to: u32) -> usize {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_PRIVATE, PAGE_READWRITE, VirtualQuery};
    let vt = base + MODEL_REF_VT;
    let mut found: Vec<u64> = Vec::new();
    let mut at = 0x1_0000u64;
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let rd64 = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    while at < 1 << 47 && !crate::stopping() && unsafe { VirtualQuery(at as *const _, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) } != 0 {
        let (base, size) = (mbi.BaseAddress as u64, mbi.RegionSize as u64);
        if mbi.State == MEM_COMMIT && mbi.Type == MEM_PRIVATE && mbi.Protect == PAGE_READWRITE && size < 1 << 30 {
            let mut off = 0;
            while off < size {
                let len = (size - off).min(1 << 20);
                if let Some(buf) = crate::mem::read_bytes(base + off, len as usize) {
                    for i in (0..buf.len().saturating_sub(0x58)).step_by(8) {
                        if rd64(&buf, i) == vt && rd64(&buf, i + 0x50) == LUCIA_KEY && u32::from_le_bytes(buf[i + 0x30..i + 0x34].try_into().unwrap()) == from {
                            found.push(base + off + i as u64);
                        }
                    }
                }
                off += len;
            }
        }
        at = base + size.max(0x1000);
    }
    let seen = found.len();
    if crate::stopping() {
        return 0;
    }
    let n = crate::gamethread::call(move || found.into_iter().filter(|&o| crate::mem::read::<u64>(o) == Some(vt) && crate::mem::read::<u64>(o + 0x50) == Some(LUCIA_KEY) && cas_u32(o + 0x30, from, to)).count()).unwrap_or(0);
    log!("swap: {n} of {seen} cached Lucia model reference(s) {from:#x} -> {to:#x}");
    n
}

/// The model index (low 22 bits) whose model info carries `key` at +0x60, other than `skip`.
fn find_tagged(g: &Game, key: u64, skip: u64) -> Option<u32> {
    (0..0x4_0000u32).take_while(|_| !crate::stopping()).find(|&i| model_info_of(g, i).is_some_and(|mi| mi != skip && crate::mem::read::<u64>(mi + 0x60) == Some(key)))
}

/// The partner's own model index, read from its (unchanged) map entry.
fn model_index_at(g: &Game, key: u64) -> Option<u32> {
    map_slot(g, key).and_then(crate::mem::read::<u32>)
}

/// Whether the player ped is built from the partner's model info.
fn wearing_partner(g: &Game) -> bool {
    let Some(a) = *APPLIED.lock().unwrap() else { return false };
    crate::game::player_ped(g).ok().and_then(|p| crate::mem::read::<u64>(p + 0x20)) == Some(a.partner_mi)
}

pub fn partner_go(g: &Game) -> String {
    let Some((model, _)) = *PARTNER.lock().unwrap() else { return "no partner set".into() };
    match apply(g, Some(model)) {
        Ok(_) if wearing_partner(g) => "you already are your partner".into(),
        Ok(false) if searching() => "partner replacement starts in a few seconds (checking for one left by an earlier load first)".into(),
        Ok(_) => "partner replaces Lucia: switch to Jason and back (or load a save) to see it".into(),
        Err(e) => {
            log!("swap: partner replacement failed: {e}");
            format!("partner replacement failed: {e}")
        }
    }
}

pub const PARTNER_SET_LABEL: &str = "Set nearest person as my partner";
pub const PARTNER_CLEAR_LABEL: &str = "Clear partner replacement";
const GET_CURRENT_PLAYER_ID: u64 = 0x726F_FB79_50D1_EB82;

static PARTNER: Mutex<Option<(u64, u32)>> = Mutex::new(None);
static PARTNER_ON: AtomicBool = AtomicBool::new(false);

pub fn set_partner(g: &Game) -> String {
    let Some((model, outfit)) = crate::people::nearest_model(g) else { return "nobody within 10 m".into() };
    if model == LUCIA_KEY {
        return "that is Lucia".into();
    }
    *PARTNER.lock().unwrap() = Some((model, outfit));
    let name = crate::people::name_of(g, model);
    log!("swap: partner replacement set to {model:016x} outfit {outfit:08x}");
    crate::settings::save();
    let r = partner_go(g);
    format!("{name} replaces Lucia; {r} (saves made while it is on keep the partner's outfit)")
}

pub fn clear_partner() -> String {
    let g = crate::locate::find_game();
    let partner_mi = APPLIED.lock().unwrap().map(|a| a.partner_mi);
    if let Some(g) = &g {
        let _ = apply(g, None);
    }
    let had = PARTNER.lock().unwrap().take().is_some();
    if !had && partner_mi.is_none() {
        return "no partner replacement set".into();
    }
    crate::settings::save();
    // saves made during the swap hold the partner's outfit as Lucia's look: dress Lucia's own body in
    // her default outfit when it is next created (and now, if she already has it), so the next save
    // is clean again
    *CLEANUP.lock().unwrap() = Some(Cleanup { partner_mi: partner_mi.unwrap_or(0), ped: 0, since: None });
    if let Some(g) = &g {
        clean_tick(g);
    }
    "partner replacement cleared (Lucia's own body and default outfit return the next time she is created: switch to Jason and back)".into()
}

struct Cleanup {
    partner_mi: u64,
    ped: u64,
    since: Option<std::time::Instant>,
}

static CLEANUP: Mutex<Option<Cleanup>> = Mutex::new(None);

/// After "Clear partner": for 20 s after Lucia's own body is created, any worn item not from her
/// default outfit (the partner's kits a save recorded) re-dresses her in it.
fn clean_tick(g: &Game) {
    const WINDOW: std::time::Duration = std::time::Duration::from_secs(20);
    let Ok(ped) = crate::game::player_ped(g) else { return };
    let mi = crate::mem::read::<u64>(ped + 0x20).filter(|&m| crate::mem::ptr_ok(m));
    let lucia = mi.is_some_and(|m| crate::mem::read::<u64>(m + 0x60) == Some(LUCIA_KEY));
    let mut c = CLEANUP.lock().unwrap();
    let Some(cl) = c.as_mut() else { return };
    if !lucia || mi == Some(cl.partner_mi) || APPLIED.lock().unwrap().is_some() {
        return;
    }
    if cl.ped != ped {
        cl.ped = ped;
        cl.since = Some(std::time::Instant::now());
    }
    if cl.since.is_none_or(|t| t.elapsed() > WINDOW) {
        *c = None;
        return;
    }
    drop(c);
    let outfit = crate::outfit::default_of(g, LUCIA_KEY, 0);
    if outfit == 0 || crate::outfit::foreign_items(g, ped, outfit) == 0 {
        return;
    }
    if let Some(me) = crate::scriptthread::call_for(crate::scriptthread::POLL, || native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])).flatten() {
        let ok = crate::outfit::wear_hash(g, me, outfit);
        log!("swap: Lucia's own body wore the partner's look, dressed in her default {outfit:08x}: {ok}");
    }
}

pub fn partner_label() -> String {
    let partner = *PARTNER.lock().unwrap();
    match partner {
        Some((m, _)) => format!("{PARTNER_SET_LABEL} ({})", crate::people::models().iter().find(|x| x.0 == m && x.1 != "?").map_or(format!("{m:016x}"), |x| x.1.clone())),
        None => format!("{PARTNER_SET_LABEL} (none)"),
    }
}

pub fn partner_to_settings() -> String {
    PARTNER.lock().unwrap().map_or(String::new(), |(m, o)| format!("partner={m:x},{o:x}\n"))
}

pub fn partner_from_settings(v: Option<&str>) {
    *PARTNER.lock().unwrap() = v.and_then(parse_partner);
}

fn parse_partner(v: &str) -> Option<(u64, u32)> {
    let (m, o) = v.split_once(',')?;
    Some((u64::from_str_radix(m.trim(), 16).ok().filter(|&m| m != 0)?, u32::from_str_radix(o.trim(), 16).ok()?))
}

/// Called every ~2 s: keeps Lucia's key on the saved partner's model (as VI-Patch does from boot)
/// and dresses a newly created partner-bodied Lucia in the saved outfit once.
pub fn tick(g: &Game) {
    // a lead this mod hid (recorded in lead-hidden.txt) must never be left behind as the player;
    // a ped hidden or frozen by the game's own scripts is not touched
    use crate::perf::{P_APPLY, P_CLEAN, P_DRESS, P_HIDDEN, PLAYER_STEPS, time};
    time(&PLAYER_STEPS[P_HIDDEN], || {
        if ORIGINAL.lock().unwrap().is_none()
            && let Some(own) = hidden_by_us()
        {
            // bounded by POLL (was 5 s): a script thread not running yet after a load held the
            // worker; the next tick asks again
            crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
                if native(PLAYER_PED_ID, &[]).is_some_and(|r| [r[0], r[1]] == own) {
                    hide_lead(own, false);
                }
            });
        }
    });
    time(&PLAYER_STEPS[P_CLEAN], || clean_tick(g));
    let partner = *PARTNER.lock().unwrap();
    time(&PLAYER_STEPS[P_APPLY], || keep_applied(g, partner));
    let Some((model, saved)) = partner else { return };
    time(&PLAYER_STEPS[P_DRESS], || dress_partner(g, model, saved));
}

/// Keeps Lucia's key on the saved partner's model (or off), retrying failures with a back-off.
fn keep_applied(g: &Game, partner: Option<(u64, u32)>) {
    // after a failure, wait longer each time (2 s doubling to 5 min) before trying again
    static RETRY: Mutex<Option<(std::time::Instant, u32)>> = Mutex::new(None);
    static LAST_WANTED: AtomicU64 = AtomicU64::new(0);
    let wanted = partner.map_or(0, |p| p.0);
    if LAST_WANTED.swap(wanted, Ordering::Relaxed) != wanted {
        *RETRY.lock().unwrap() = None;
    }
    if RETRY.lock().unwrap().is_some_and(|(t, _)| std::time::Instant::now() < t) {
        return;
    }
    match apply(g, partner.map(|p| p.0)) {
        Ok(true) => {
            *RETRY.lock().unwrap() = None;
            log!("swap: partner replacement {}", if partner.is_some() { "applied" } else { "off" });
        }
        Ok(false) => *RETRY.lock().unwrap() = None,
        Err(e) => {
            let mut r = RETRY.lock().unwrap();
            let n = r.map_or(0, |x| x.1).saturating_add(1);
            let wait = std::time::Duration::from_secs((2u64 << n.min(8)).min(300));
            *r = Some((std::time::Instant::now() + wait, n));
            if n == 1 || wait.as_secs() >= 300 && n % 12 == 0 {
                log!("swap: partner replacement not applied yet ({n} tries, next in {} s): {e}", wait.as_secs());
            }
        }
    }
}

/// Dresses a newly created partner-bodied Lucia in the saved outfit.
fn dress_partner(g: &Game, model: u64, saved: u32) {
    static DRESSED: AtomicU64 = AtomicU64::new(0);
    if is_borrowed() || !wearing_partner(g) {
        return;
    }
    let Ok(ped) = crate::game::player_ped(g) else { return };
    // Loaded-save look fix (port of VI-Patch cave 2 + swapstream): the scripts dress a new player ped
    // in the SAVED look (Lucia's head, hair, body, clothes) 0.5..4 s after creation. For WINDOW after
    // the player ped changes, any worn item whose set is not the partner's outfit re-dresses her in it.
    const WINDOW: std::time::Duration = std::time::Duration::from_secs(20);
    static SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if DRESSED.swap(ped, Ordering::Relaxed) != ped {
        *SINCE.lock().unwrap() = Some(std::time::Instant::now());
    }
    let Some(t) = *SINCE.lock().unwrap() else { return };
    if t.elapsed() > WINDOW {
        *SINCE.lock().unwrap() = None;
        return;
    }
    let outfit = crate::outfit::default_of(g, model, saved);
    if outfit == 0 {
        return;
    }
    let foreign = crate::outfit::foreign_items(g, ped, outfit);
    if foreign == 0 {
        return;
    }
    if let Some(me) = crate::scriptthread::call_for(crate::scriptthread::POLL, || native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])).flatten() {
        let ok = crate::outfit::wear_hash(g, me, outfit);
        log!("swap: partner-bodied Lucia wore {foreign} foreign item(s), dressed in {outfit:08x}: {ok}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn playas_record_parses() {
        assert_eq!(super::parse_playas("10 557e 200e 1cc2 202e", 0x10), Some(([0x557e, 0x200e], Some([0x1cc2, 0x202e]))));
        assert_eq!(super::parse_playas("10 557e 200e 0 0", 0x10), Some(([0x557e, 0x200e], None)));
        assert_eq!(super::parse_playas("11 557e 200e 0 0", 0x10), None);
    }

    #[test]
    fn cached_reference_rewrites_queue_in_order() {
        let mut p = super::Patches { todo: Default::default(), running: false };
        assert!(p.push(1, 2), "the first rewrite starts a job");
        assert!(!p.push(3, 4), "the job is running: queued only");
        assert!(!p.push(5, 5), "nothing to rewrite");
        assert_eq!(p.next(), Some((1, 2)));
        // apply then undo before the scan reached it: neither is done
        assert!(!p.push(7, 8));
        assert!(!p.push(8, 7));
        assert_eq!(p.next(), Some((3, 4)));
        assert_eq!(p.next(), None);
        assert!(!p.running, "an empty queue ends the job");
        assert!(p.push(2, 1), "the next rewrite starts a new job");
        p.abandon();
        assert!(p.todo.is_empty() && !p.running);
    }

    #[test]
    fn leftover_search_answers_only_what_it_searched() {
        use super::{Search, search_result};
        let done = Search::Done { mi: 0x10, index: 0xb000f0d, found: Some((0x9546, 0xb00122d)) };
        assert_eq!(search_result(done, 0x10, 0xb000f0d), Some((0x9546, 0xb00122d)));
        assert_eq!(search_result(done, 0x20, 0xb000f0d), None);
        assert_eq!(search_result(done, 0x10, 0xb00122d), None);
        assert_eq!(search_result(Search::Running, 0x10, 0xb000f0d), None);
        assert_eq!(search_result(Search::Idle, 0x10, 0xb000f0d), None);
    }

    #[test]
    fn a_search_for_another_slot_starts_a_new_one() {
        use super::{Search, SearchStep, search_step};
        // the core started with Lucia's own model in her slot: nothing found for that slot
        let own = Search::Done { mi: 0x10, index: 0xb00122d, found: None };
        assert_eq!(search_step(own, 0x10, 0xb00122d), SearchStep::Answer(None));
        // later her slot holds the partner's model with no record: search again (it used to answer None for good)
        assert_eq!(search_step(own, 0x20, 0xb000f0d), SearchStep::Start);
        assert_eq!(search_step(Search::Running, 0x20, 0xb000f0d), SearchStep::Wait);
        assert_eq!(search_step(Search::Idle, 0x20, 0xb000f0d), SearchStep::Start);
        let found = Search::Done { mi: 0x20, index: 0xb000f0d, found: Some((0x9546, 0xb00122d)) };
        assert_eq!(search_step(found, 0x20, 0xb000f0d), SearchStep::Answer(Some((0x9546, 0xb00122d))));
    }

    #[test]
    fn slot_tag_tells_a_swap_that_lost_its_tag() {
        use super::{LUCIA_KEY, SlotTag, slot_tag};
        assert_eq!(slot_tag(LUCIA_KEY, None, 0xb00122d), SlotTag::Lucia);
        // the partner's model in Lucia's slot, tagged with the partner's own key again
        assert_eq!(slot_tag(0x9546, Some(0xb000f0d), 0xb000f0d), SlotTag::Untagged(0x9546));
        assert_eq!(slot_tag(0x9546, Some(0xc000f0d), 0xb000f0d), SlotTag::Untagged(0x9546), "flag bits differ, same model");
        // a tag whose own entry is another model, or no entry, or no tag: not a swap of ours
        assert_eq!(slot_tag(0x9546, Some(0xb000f0e), 0xb000f0d), SlotTag::Other);
        assert_eq!(slot_tag(0x9546, None, 0xb000f0d), SlotTag::Other);
        assert_eq!(slot_tag(0, Some(0xb000f0d), 0xb000f0d), SlotTag::Other);
    }

    #[test]
    fn a_record_is_taken_only_for_the_swap_in_the_slot() {
        use super::record_matches;
        let rec = Some((0x9546, 0xb00122d, 0xb000f0d));
        assert_eq!(record_matches(rec, None, 0xb000f0d), Some((0x9546, 0xb00122d)));
        assert_eq!(record_matches(rec, Some(0x9546), 0xb000f0d), Some((0x9546, 0xb00122d)));
        assert_eq!(record_matches(rec, Some(0x7777), 0xb000f0d), None, "the slot's tag names another partner");
        assert_eq!(record_matches(rec, None, 0xb00122d), None, "Lucia's own model is in the slot");
        assert_eq!(record_matches(Some((0x9546, 0xb000f0d, 0xb000f0d)), None, 0xb000f0d), None, "a record of no change");
        assert_eq!(record_matches(None, None, 0xb000f0d), None);
    }

    #[test]
    fn bucket_key_with_index() {
        let keys: Vec<u8> = [super::LUCIA_KEY, 0x1111, 0x2222].iter().flat_map(|k| k.to_le_bytes()).collect();
        let vals: Vec<u8> = [7u32, 9, 7].iter().flat_map(|v| v.to_le_bytes()).collect();
        // Lucia's own entry is skipped
        assert_eq!(super::key_with_index(&keys, &vals, 7), Some(0x2222));
        assert_eq!(super::key_with_index(&keys, &vals, 9), Some(0x1111));
        assert_eq!(super::key_with_index(&keys, &vals, 8), None);
        assert_eq!(super::key_with_index(&keys, &vals[..4], 9), None, "a short index array is not read past");
    }

    #[test]
    fn partner_parses() {
        assert_eq!(super::parse_partner("95460bfdb3907738,1a2b"), Some((0x9546_0bfd_b390_7738, 0x1a2b)));
        assert_eq!(super::parse_partner("0,0"), None);
        assert_eq!(super::parse_partner("x"), None);
    }
}

/// The real model key of the model info `mi`: the partner's own key when the swap made it report Lucia's.
pub(crate) fn true_key(mi: u64, reported: u64) -> u64 {
    match *APPLIED.lock().unwrap() {
        Some(a) if reported == LUCIA_KEY && a.partner_mi == mi => a.partner,
        _ => reported,
    }
}
