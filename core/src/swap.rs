// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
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
const GET_OFFSET_FROM_ENTITY_IN_WORLD_COORDS: u64 = 0x4F1E_D7B7_E766_0CD7;
const SET_ENTITY_COORDS: u64 = crate::scriptthread::SET_ENTITY_COORDS;

static ORIGINAL: Mutex<Option<[u64; 2]>> = Mutex::new(None);
static BORROWED: Mutex<Option<[u64; 2]>> = Mutex::new(None);

fn yes(id: u64, args: &[u64]) -> bool {
    native(id, args).is_some_and(|r| r[0] & 0xff != 0)
}

pub(crate) fn busy(me: [u64; 2]) -> Option<&'static str> {
    if yes(IS_PLAYER_SWITCH_IN_PROGRESS, &[]) || yes(CHARACTER_IS_SWITCHING, &[]) {
        Some("a switch is already going on")
    } else if yes(IS_CUTSCENE_PLAYING, &[]) || yes(IS_SCREEN_FADED_OUT, &[]) {
        Some("not during a cutscene")
    } else if crate::spawn::MISSION_GPS_SLOTS.iter().any(|&s| yes(HAS_ROUTE_IN_GPS_SLOT, &[s])) {
        Some("not during a mission")
    } else if native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).is_some_and(|r| r[0] != 0) {
        Some("get out of the car first")
    } else {
        None
    }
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
        Some(if ok { "switched".to_string() } else { "the game did not switch".to_string() })
    })
    .flatten()
    .unwrap_or_else(|| "your partner is not available here".into())
}

pub fn play_nearest(g: &Game) -> String {
    let Ok(me_e) = crate::game::player_ped(g) else { return "no player".into() };
    let Some(at) = crate::game::world_position(me_e) else { return "no player".into() };
    let mut near: Vec<(f32, u64)> = crate::people::peds_near(g, me_e, at, 10.0).into_iter().filter_map(|e| crate::game::world_position(e).map(|q| ((q[0] - at[0]).hypot(q[1] - at[1]), e))).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let base = g.base;
    let r = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        if let Some(why) = busy(me) {
            return Some(Err(why.to_string()));
        }
        let p = near.into_iter().map(|(_, e)| crate::scriptthread::handle_of(base, e)).find(|&p| {
            p[0] != 0 && yes(DOES_ENTITY_EXIST, &p) && !yes(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1]) && yes(IS_PED_HUMAN, &p) && !story_character(p)
        })?;
        Some(if become_ped(me, p) { Ok(me) } else { Err("the game did not switch".to_string()) })
    })
    .flatten();
    match r {
        Some(Ok(me)) => {
            ORIGINAL.lock().unwrap().get_or_insert(me);
            log!("swap: playing as a nearby person");
            "you are them now (Back to yourself to return)".into()
        }
        Some(Err(e)) => e,
        None => "nobody within 10 m".into(),
    }
}

pub fn play_as(g: &Game, key: u64, name: &str) -> String {
    play_as_dressed(g, key, name, 0)
}

fn play_as_dressed(g: &Game, key: u64, name: &str, outfit: u32) -> String {
    if ORIGINAL.lock().unwrap().is_some() {
        return "go back to yourself first".into();
    }
    let why = crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).and_then(|r| busy([r[0], r[1]]))).flatten();
    if let Some(why) = why {
        return why.into();
    }
    let p = match crate::people::spawn_story_uncapped(g, key) {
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
        Some(if become_ped(me, p) { Ok(me) } else { Err("the game did not switch") })
    })
    .flatten();
    match r {
        Some(Ok(me)) => {
            *ORIGINAL.lock().unwrap() = Some(me);
            *BORROWED.lock().unwrap() = Some(p);
            log!("swap: playing as {name} {p:x?}");
            format!("you are {name} now (Back to yourself to return)")
        }
        other => {
            crate::people::delete(p);
            other.map_or("script thread not ready", |e| e.err().unwrap_or("")).into()
        }
    }
}

pub fn is_borrowed() -> bool {
    ORIGINAL.lock().unwrap().is_some()
}

const SET_ENTITY_ALPHA: u64 = 0xE261_8458_F208_96D4;
const RESET_ENTITY_ALPHA: u64 = crate::toggles::RESET_ENTITY_ALPHA_ID;
const SET_ENTITY_COLLISION_ID: u64 = 0xF6BA_C473_0990_7DF6;
const FREEZE_ENTITY_POSITION_ID: u64 = 0x294E_68AB_8261_0485;

/// Hides the lead the partner replaces (invisible, no collision, frozen) or brings her back.
/// Runs on the script thread.
fn hide_lead(own: [u64; 2], hide: bool) {
    if hide {
        native(SET_ENTITY_ALPHA, &[own[0], own[1], 0, 0]);
    } else {
        native(RESET_ENTITY_ALPHA, &[own[0], own[1]]);
    }
    native(SET_ENTITY_COLLISION_ID, &[own[0], own[1], u64::from(!hide), 0, 0]);
    native(FREEZE_ENTITY_POSITION_ID, &[own[0], own[1], u64::from(hide)]);
}

pub fn back_to_me() -> String {
    let Some(own) = *ORIGINAL.lock().unwrap() else { return "you are yourself".into() };
    let r = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        if !yes(DOES_ENTITY_EXIST, &own) {
            return Some(Err("your own ped is gone"));
        }
        if let Some(why) = busy(me) {
            return Some(Err(why));
        }
        hide_lead(own, false);
        Some(if become_ped(me, own) { Ok(()) } else { Err("the game did not switch") })
    })
    .flatten();
    match r {
        Some(Ok(())) => {
            PARTNER_ON.store(false, Ordering::Relaxed);
            *ORIGINAL.lock().unwrap() = None;
            if let Some(b) = BORROWED.lock().unwrap().take() {
                crate::people::delete(b);
            }
            "back to yourself".into()
        }
        Some(Err(e)) => {
            if e == "your own ped is gone" {
                *ORIGINAL.lock().unwrap() = None;
                *BORROWED.lock().unwrap() = None;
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

fn model_info_of(g: &Game, index: u32) -> Option<u64> {
    let idx = index & 0x3f_ffff;
    (idx != 0x3f_ffff).then_some(())?;
    crate::spawn::model_info(g, idx)
}

/// Points Lucia's key at the partner's model (and back with `None`). Idempotent.
fn apply(g: &Game, partner: Option<u64>) -> Result<bool, String> {
    let mut st = APPLIED.lock().unwrap();
    if let Some(a) = *st {
        if partner == Some(a.partner) && crate::mem::read::<u32>(a.lucia_slot) == model_index_at(g, a.partner) && crate::mem::read::<u64>(a.partner_mi + 0x60) == Some(LUCIA_KEY) {
            return Ok(false);
        }
        // undo (also when the partner changed); the slot and model info are the game's and stay put
        patch_cached(g, a.partner_index, a.lucia_index);
        if crate::mem::read::<u32>(a.lucia_slot).is_some() {
            unsafe { (a.lucia_slot as *mut u32).write_volatile(a.lucia_index) };
        }
        if crate::mem::read::<u64>(a.partner_mi + 0x60) == Some(LUCIA_KEY) {
            unsafe { ((a.partner_mi + 0x60) as *mut u64).write_volatile(a.partner) };
        }
        *st = None;
        log!("swap: Lucia's model key restored");
    }
    let Some(partner) = partner.filter(|&p| p != LUCIA_KEY) else { return Ok(true) };
    let lucia_slot = map_slot(g, LUCIA_KEY).ok_or("Lucia's model key not found")?;
    let partner_slot = map_slot(g, partner).ok_or("the partner's model key not found")?;
    let lucia_index = crate::mem::read::<u32>(lucia_slot).ok_or("unreadable")?;
    let partner_index = crate::mem::read::<u32>(partner_slot).ok_or("unreadable")?;
    let partner_mi = model_info_of(g, partner_index).ok_or("the partner's model is not registered")?;
    let tag = crate::mem::read::<u64>(partner_mi + 0x60);
    if tag == Some(LUCIA_KEY) && lucia_index == partner_index {
        // already swapped by an earlier load of this mod (a hot-reload resets the statics): adopt it,
        // finding Lucia's own model info (still tagged with her key) for the undo
        let own = find_tagged(g, LUCIA_KEY, partner_mi).ok_or("swapped earlier, Lucia's own model not found")?;
        let lucia_index = (partner_index & !0x3f_ffff) | own;
        patch_cached(g, lucia_index, partner_index);
        *st = Some(Applied { partner, lucia_slot, lucia_index, partner_mi, partner_index });
        log!("swap: Lucia's key already uses {partner:016x} (adopted; her own index {own:#x})");
        return Ok(true);
    }
    if tag == Some(LUCIA_KEY) {
        // a different earlier partner state: only the tag is left; take it back and continue
        unsafe { ((partner_mi + 0x60) as *mut u64).write_volatile(partner) };
    } else if tag != Some(partner) {
        return Err(format!("the partner's model info does not match its key ({tag:x?})"));
    }
    if lucia_index & 0x3f_ffff == partner_index & 0x3f_ffff {
        return Err("Lucia's slot already holds the partner but the tag does not".into());
    }
    model_info_of(g, lucia_index).ok_or("Lucia's model is not registered")?;
    unsafe {
        ((partner_mi + 0x60) as *mut u64).write_volatile(LUCIA_KEY);
        (lucia_slot as *mut u32).write_volatile(partner_index);
    }
    patch_cached(g, lucia_index, partner_index);
    *st = Some(Applied { partner, lucia_slot, lucia_index, partner_mi, partner_index });
    log!("swap: Lucia's key now uses {partner:016x} (index {lucia_index:#x} -> {partner_index:#x}, mi {partner_mi:#x})");
    Ok(true)
}

/// Model references resolved at boot (vtable 0x62f89e0, built at 0x13b0f10: +0x30 u32 model index,
/// +0x50 u64 key). The lead's reference is resolved before the mod runs, so the map write alone never
/// reaches her: rewrite the cached index of every Lucia reference. One heap pass; returns the count.
const MODEL_REF_VT: u64 = 0x62f_89e0;

fn patch_cached(g: &Game, from: u32, to: u32) -> usize {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_PRIVATE, PAGE_READWRITE, VirtualQuery};
    let vt = g.base + MODEL_REF_VT;
    let mut n = 0;
    let mut at = 0x1_0000u64;
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    while at < 1 << 47 && unsafe { VirtualQuery(at as *const _, &mut mbi, size_of::<MEMORY_BASIC_INFORMATION>()) } != 0 {
        let (base, size) = (mbi.BaseAddress as u64, mbi.RegionSize as u64);
        if mbi.State == MEM_COMMIT && mbi.Type == MEM_PRIVATE && mbi.Protect == PAGE_READWRITE && size < 1 << 30 {
            let mut off = 0;
            while off < size {
                let len = (size - off).min(1 << 20);
                if let Some(buf) = crate::mem::read_bytes(base + off, len as usize) {
                    for i in (0..buf.len().saturating_sub(0x58)).step_by(8) {
                        if u64::from_le_bytes(buf[i..i + 8].try_into().unwrap()) != vt {
                            continue;
                        }
                        let obj = base + off + i as u64;
                        if crate::mem::read::<u64>(obj + 0x50) == Some(LUCIA_KEY) && crate::mem::read::<u32>(obj + 0x30) == Some(from) {
                            unsafe { ((obj + 0x30) as *mut u32).write_volatile(to) };
                            n += 1;
                        }
                    }
                }
                off += len;
            }
        }
        at = base + size.max(0x1000);
    }
    log!("swap: {n} cached Lucia model reference(s) {from:#x} -> {to:#x}");
    n
}

/// The model index (low 22 bits) whose model info carries `key` at +0x60, other than `skip`.
fn find_tagged(g: &Game, key: u64, skip: u64) -> Option<u32> {
    (0..0x4_0000u32).find(|&i| model_info_of(g, i).is_some_and(|mi| mi != skip && crate::mem::read::<u64>(mi + 0x60) == Some(key)))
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
    format!("{name} replaces Lucia; {r}")
}

pub fn clear_partner() -> String {
    if let Some(g) = crate::locate::find_game() {
        let _ = apply(&g, None);
    }
    if PARTNER.lock().unwrap().take().is_none() {
        return "no partner replacement set".into();
    }
    crate::settings::save();
    "partner replacement cleared (Lucia's own body returns the next time she is created)".into()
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
    // once per core start: make sure the player's own body is visible, solid and free (a hidden
    // lead from an older partner swap must never be left behind as the player)
    static FREED: AtomicBool = AtomicBool::new(false);
    static LAST_LEAD: AtomicU32 = AtomicU32::new(0);
    static DRESSED: AtomicU64 = AtomicU64::new(0);
    let lead = crate::scriptthread::cmd(GET_CURRENT_PLAYER_ID, &[]).map_or(0, |r| r[0] as u32);
    let changed = LAST_LEAD.swap(lead, Ordering::Relaxed) != lead;
    if (!FREED.swap(true, Ordering::Relaxed) || changed) && ORIGINAL.lock().unwrap().is_none() {
        crate::scriptthread::call(|| {
            if let Some(r) = native(PLAYER_PED_ID, &[]) {
                hide_lead([r[0], r[1]], false);
            }
        });
    }
    let partner = *PARTNER.lock().unwrap();
    match apply(g, partner.map(|p| p.0)) {
        Ok(true) => log!("swap: partner replacement {}", if partner.is_some() { "applied" } else { "off" }),
        Ok(false) => {}
        Err(e) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                log!("swap: partner replacement not applied yet: {e}");
            }
        }
    }
    let Some((model, saved)) = partner else { return };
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
    if let Some(me) = crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])).flatten() {
        let ok = crate::outfit::wear_hash(g, me, outfit);
        log!("swap: partner-bodied Lucia wore {foreign} foreign item(s), dressed in {outfit:08x}: {ok}");
    }
}

#[cfg(test)]
mod tests {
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
