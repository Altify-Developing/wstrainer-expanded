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

// Partner replacement: when the game's own character switch lands on Lucia, play a saved person instead.
/// F6 prompt action: swap Lucia for the partner now.
pub const PARTNER_ACTION: usize = 9003;
static PARTNER_GO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const SET_PLAYER_MODEL: u64 = 0x895C_EAF9_12BF_C7FF;
static LUCIA_MODEL: AtomicU64 = AtomicU64::new(0);

fn player_model(g: &Game) -> u64 {
    crate::game::player_ped(g).ok().and_then(|p| crate::mem::read::<u64>(p + 0x20)).filter(|&mi| crate::mem::ptr_ok(mi)).and_then(|mi| crate::mem::read::<u64>(mi + 0x60)).unwrap_or(0)
}

/// Wraps Lucia in the partner's model: the player stays Lucia (the game's switch, Jason's
/// interactions and missions keep working), only the body changes. A copy of the partner is
/// made first so the model is loaded, then removed.
fn wrap(g: &Game, model: u64, outfit: u32) -> Result<String, String> {
    let before = player_model(g);
    if before == model {
        return Ok("already your partner".into());
    }
    let donor = crate::people::spawn_story_uncapped(g, model)?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    // the 64-bit key left an empty player: the command takes the model's 32-bit name hash
    let name32 = crate::spawn::model_by_hash(g, model).and_then(|m| crate::spawn::model_info(g, m)).and_then(|mi| crate::mem::read::<u32>(mi + 0x68)).unwrap_or(0);
    if name32 == 0 {
        crate::people::delete(donor);
        return Err("model name hash not found".into());
    }
    let ok = crate::scriptthread::call(move || {
        let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
        native(SET_PLAYER_MODEL, &[player, u64::from(name32), 0]);
        Some(())
    })
    .flatten()
    .is_some();
    std::thread::sleep(std::time::Duration::from_millis(400));
    crate::people::delete(donor);
    let after = player_model(g);
    log!("swap: wrap {before:016x} -> {after:016x} (wanted {model:016x}, call {ok})");
    if after != model {
        // undo: put the lead's own model back so no empty body is left
        let before32 = crate::spawn::model_by_hash(g, before).and_then(|m| crate::spawn::model_info(g, m)).and_then(|mi| crate::mem::read::<u32>(mi + 0x68)).unwrap_or(0);
        if before32 != 0 {
            crate::scriptthread::call(move || {
                let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
                native(SET_PLAYER_MODEL, &[player, u64::from(before32), 0]);
            });
        }
        return Err(format!("the game kept the body ({after:016x})"));
    }
    if LUCIA_MODEL.load(Ordering::Relaxed) == 0 {
        LUCIA_MODEL.store(before, Ordering::Relaxed);
    }
    if outfit != 0 {
        if let Some(me) = crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])).flatten() {
            crate::outfit::wear_hash(g, me, outfit);
        }
    }
    Ok("you are Lucia in your partner's body".into())
}

fn unwrap_lucia(g: &Game) -> Option<String> {
    let lucia = LUCIA_MODEL.swap(0, Ordering::Relaxed);
    if lucia == 0 {
        return None;
    }
    let lucia32 = crate::spawn::model_by_hash(g, lucia).and_then(|m| crate::spawn::model_info(g, m)).and_then(|mi| crate::mem::read::<u32>(mi + 0x68)).unwrap_or(0);
    let donor = crate::people::spawn_story_uncapped(g, lucia).ok();
    crate::scriptthread::call(move || {
        let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
        native(SET_PLAYER_MODEL, &[player, u64::from(lucia32), 0]);
    });
    std::thread::sleep(std::time::Duration::from_millis(400));
    if let Some(d) = donor {
        crate::people::delete(d);
    }
    Some("Lucia's own body is back".into())
}

pub fn partner_go(g: &Game) -> String {
    let Some((model, outfit)) = *PARTNER.lock().unwrap() else { return "no partner set".into() };
    // SET_PLAYER_MODEL left an empty, invisible player in game (wrong hash type?): disabled
    let _ = outfit;
    match wrap(g, model, outfit) {
        Ok(m) => m,
        Err(e) => {
            // fall back to taking over a copy
            log!("swap: wrap failed ({e}), playing a copy instead");
            PARTNER_GO.store(true, Ordering::Relaxed);
            PARTNER_TRIED.store(0, Ordering::Relaxed);
            tick_now(g);
            format!("wrap failed ({e}); playing a copy")
        }
    }
}

pub const PARTNER_SET_LABEL: &str = "Set nearest person as my partner";
pub const PARTNER_CLEAR_LABEL: &str = "Clear partner replacement";
const GET_CURRENT_PLAYER_ID: u64 = 0x726F_FB79_50D1_EB82;
const PARTNER_TRIES: u32 = 5;

static PARTNER: Mutex<Option<(u64, u32)>> = Mutex::new(None);
static PARTNER_ON: AtomicBool = AtomicBool::new(false);
static PARTNER_DONE: AtomicBool = AtomicBool::new(false);
static PARTNER_TRIED: AtomicU32 = AtomicU32::new(0);

pub fn set_partner(g: &Game) -> String {
    let Some((model, outfit)) = crate::people::nearest_model(g) else { return "nobody within 10 m".into() };
    *PARTNER.lock().unwrap() = Some((model, outfit));
    PARTNER_DONE.store(false, Ordering::Relaxed);
    PARTNER_TRIED.store(0, Ordering::Relaxed);
    let name = crate::people::name_of(g, model);
    log!("swap: partner replacement set to {model:016x} outfit {outfit:08x}");
    crate::settings::save();
    format!("{name} replaces Lucia when you switch to her")
}

pub fn clear_partner() -> String {
    if let Some(g) = crate::locate::find_game() {
        if let Some(m) = unwrap_lucia(&g) {
            *PARTNER.lock().unwrap() = None;
            return format!("partner replacement cleared; {m}");
        }
    }
    if PARTNER.lock().unwrap().take().is_none() {
        return "no partner replacement set".into();
    }
    crate::settings::save();
    "partner replacement cleared".into()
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

fn transitioning() -> bool {
    yes(IS_PLAYER_SWITCH_IN_PROGRESS, &[]) || yes(CHARACTER_IS_SWITCHING, &[]) || yes(IS_SCREEN_FADED_OUT, &[])
}

/// Called every ~2 s: watches the game's current lead and swaps Lucia for the saved partner.
pub fn tick(g: &Game) {
    tick_now(g);
}

fn tick_now(g: &Game) {
    // once per core start: make sure the player's own body is visible, solid and free (a hidden
    // lead from a partner swap must never be left behind as the player)
    static FREED: AtomicBool = AtomicBool::new(false);
    static LAST_LEAD: AtomicU32 = AtomicU32::new(0);
    let lead = crate::scriptthread::cmd(GET_CURRENT_PLAYER_ID, &[]).map_or(0, |r| r[0] as u32);
    let changed = LAST_LEAD.swap(lead, Ordering::Relaxed) != lead;
    if (!FREED.swap(true, Ordering::Relaxed) || changed) && ORIGINAL.lock().unwrap().is_none() {
        crate::scriptthread::call(|| {
            if let Some(r) = native(PLAYER_PED_ID, &[]) {
                hide_lead([r[0], r[1]], false);
            }
        });
        log!("swap: player body made visible and free on start (not an error)");
    }
    let Some((model, outfit)) = *PARTNER.lock().unwrap() else { return };
    let [jason, lucia] = crate::character::LEADS;
    let id_now = crate::scriptthread::cmd(GET_CURRENT_PLAYER_ID, &[]).map(|r| r[0] as u32);
    let dbg = |m: &str| if let Some(p) = crate::log::beside("partner-debug.txt") { let _ = std::fs::OpenOptions::new().create(true).append(true).open(p).and_then(|mut f| std::io::Write::write_all(&mut f, format!("id {id_now:x?} jason {jason:x} lucia {lucia:x} done {} tried {} borrowed {} | {m}
", PARTNER_DONE.load(Ordering::Relaxed), PARTNER_TRIED.load(Ordering::Relaxed), is_borrowed()).as_bytes())); };
    dbg("tick");
    let Some(id) = id_now else { return };
    if id == jason {
        PARTNER_DONE.store(false, Ordering::Relaxed);
        PARTNER_TRIED.store(0, Ordering::Relaxed);
        if PARTNER_ON.swap(false, Ordering::Relaxed) {
            forget_borrowed();
        }
        return;
    }
    // the game's own switch keeps scripting the arriving lead (walking her to a car, a scene) for a
    // while after the id changes: only swap once she has been the lead for 12 s
    static LUCIA_SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let mut since = LUCIA_SINCE.lock().unwrap();
        if id != lucia {
            *since = None;
        } else if since.get_or_insert_with(std::time::Instant::now).elapsed() < std::time::Duration::from_secs(12) {
            dbg("settling after the switch");
            return;
        }
    }
    if id != lucia || PARTNER_DONE.load(Ordering::Relaxed) || is_borrowed() || PARTNER_TRIED.load(Ordering::Relaxed) >= PARTNER_TRIES {
        return;
    }
    let wait = crate::scriptthread::call(|| transitioning() || native(PLAYER_PED_ID, &[]).is_none_or(|r| busy([r[0], r[1]]).is_some()));
    if wait != Some(false) {
        dbg(&format!("waiting {wait:?}"));
        return;
    }
    // the game's switch may still be scripting Lucia (walking her to a car for minutes): ask instead
    // of taking over, and swap only when the player presses F6
    if !PARTNER_GO.swap(false, Ordering::Relaxed) {
        static OFFERED: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if now >= OFFERED.load(Ordering::Relaxed) + 30 {
            OFFERED.store(now, Ordering::Relaxed);
            crate::menu::offer_prompt("F6: become your partner (replaces Lucia)", PARTNER_ACTION, std::time::Duration::from_secs(30));
        }
        dbg("offered");
        return;
    }
    PARTNER_TRIED.fetch_add(1, Ordering::Relaxed);
    let msg = play_as_dressed(g, model, "your partner", outfit);
    if is_borrowed() {
        PARTNER_DONE.store(true, Ordering::Relaxed);
        PARTNER_ON.store(true, Ordering::Relaxed);
        if let Some(own) = *ORIGINAL.lock().unwrap() {
            crate::scriptthread::call(move || hide_lead(own, true));
        }
    }
    dbg(&format!("tried: {msg}"));
    log!("swap: switched to Lucia, partner replacement: {msg}");
}

// The game switched away (to Jason) while the partner body was played: drop it.
fn forget_borrowed() {
    let me = crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])).flatten();
    let b = *BORROWED.lock().unwrap();
    if b.is_some() && b == me {
        PARTNER_ON.store(true, Ordering::Relaxed);
        return;
    }
    if let Some(own) = ORIGINAL.lock().unwrap().take() {
        crate::scriptthread::call(move || hide_lead(own, false));
    }
    if let Some(b) = BORROWED.lock().unwrap().take() {
        crate::people::delete(b);
    }
    log!("swap: left Lucia, partner body removed");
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
