// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::{ptr_ok, read};
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_A_PLAYER: u64 = 0x7393_4974_EDAC_B3CB;
const IS_ENTITY_A_MISSION_ENTITY: u64 = 0xB24B_442E_EC7E_6F09;
const SET_ENTITY_HEALTH: u64 = 0x7420_54EA_53D8_9812;
const ADD_EXPLOSION: u64 = 0x6256_DACF_8290_A709;
const GET_DRIVER_OF_VEHICLE: u64 = 0x9C81_75D8_D69C_4A3E;
const SET_DRIVER_AGGRESSIVENESS: u64 = 0x35EF_B1C3_58CE_09F7;
const SET_DRIVER_ABILITY: u64 = 0xFBD0_3A3C_4E6A_0057;
const SET_DRIVE_TASK_CRUISE_SPEED: u64 = 0x82CE_26F7_A364_7B42;

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

const KILL_RADIUS: f32 = 50.0;
const KILL_MAX: usize = 40;

pub fn kill_near(g: &Game) -> String {
    let Ok(me) = crate::game::player_ped(g) else { return tr("no player").into() };
    let Some(p) = crate::game::world_position(me) else { return tr("no player").into() };
    let peds = crate::people::peds_near(g, me, p, KILL_RADIUS);
    let (base, guards) = (g.base, crate::people::guards());
    let n = crate::scriptthread::call(move || {
        let mut n = 0;
        for e in peds {
            if n >= KILL_MAX {
                break;
            }
            let h = crate::scriptthread::handle_of(base, e);
            let yes = |id: u64, rest: &[u64]| native(id, &[&h[..], rest].concat()).is_some_and(|r| r[0] & 0xff != 0);
            if h[0] == 0 || guards.contains(&h) || !yes(DOES_ENTITY_EXIST, &[]) || yes(IS_PED_DEAD_OR_DYING, &[1]) || yes(IS_PED_A_PLAYER, &[]) {
                continue;
            }
            if yes(IS_ENTITY_A_MISSION_ENTITY, &[]) {
                continue;
            }
            native(SET_ENTITY_HEALTH, &[h[0], h[1], 0, 0, 0, 1, 1]);
            n += 1;
        }
        n
    })
    .unwrap_or(0);
    log!("world: killed {n} within {KILL_RADIUS} m");
    tr("{n} people down within {r} m").replacen("{n}", &n.to_string(), 1).replacen("{r}", &format!("{KILL_RADIUS:.0}"), 1)
}

const NUKE_MIN: f32 = 150.0;
const NUKE_TYPE: u64 = 55;
const NUKE_SCALE: f32 = 10.0;

pub fn nuke(g: &Game) -> String {
    let Some([x, y]) = crate::spawn::waypoint(g) else { return tr("no waypoint set on the map").into() };
    let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return tr("no player").into() };
    let d = (x - p[0]).hypot(y - p[1]);
    if d < NUKE_MIN {
        return tr("the waypoint is only {d} m away (at least {min} m)").replacen("{d}", &format!("{d:.0}"), 1).replacen("{min}", &format!("{NUKE_MIN:.0}"), 1);
    }
    let z = crate::spawn::ground_z(g, x, y, 1000.0).unwrap_or(p[2]);
    let spots: Vec<[f32; 3]> = std::iter::once([x, y, z]).chain((0..8).map(|k| (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos()).map(|(s, c)| [x + 15.0 * c, y + 15.0 * s, z])).collect();
    crate::scriptthread::call(move || {
        for at in spots {
            let v = crate::scriptthread::v3(at);
            native(ADD_EXPLOSION, &[v[0], v[1], NUKE_TYPE, f(NUKE_SCALE), 1, 0, f(1.0)]);
        }
    });
    log!("world: nuked {x:.0}, {y:.0} ({d:.0} m away)");
    tr("boom at the waypoint, {d} m away").replacen("{d}", &format!("{d:.0}"), 1)
}

const SCRIPT_OWNER: (u64, [u8; 8]) = (0x00B8_2E60, [0x48, 0x83, 0xec, 0x28, 0xe8, 0x37, 0x91, 0x2b]);
const NONRANDOM_OCCUPANT: (u64, [u8; 8]) = (0x002F_AE00, [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83]);
const PED_CAN_BE_DELETED: (u64, [u8; 8]) = (0x004C_8910, [0x48, 0x83, 0xec, 0x28, 0xc5, 0xf9, 0x6e, 0xc2]);
const VEHICLE_DELETE: (u64, [u8; 8]) = (0x009E_A7E0, [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce]);
const PED_DELETE: (u64, [u8; 8]) = (0x0124_D700, [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce]);
const CLEAR_RADIUS: f32 = 60.0;
const CLEAR_CARS: usize = 30;
const CLEAR_PEDS: usize = 10;

fn pool(g: &Game, k: u64) -> Vec<u64> {
    let ptr = |x: u64| read::<u64>(x).filter(|&v| ptr_ok(v)).unwrap_or(0);
    let pool = ptr(g.base + g.build.offsets.entity_pools + k * 8);
    let (storage, elem, n, flags, occ) = (ptr(pool), u64::from(read::<u32>(pool + 8).unwrap_or(0)), read::<u32>(pool + 0xc).unwrap_or(0), ptr(pool + 0x28), read::<u32>(pool + 0x30).unwrap_or(0));
    if storage == 0 || occ == 0 {
        return Vec::new();
    }
    (0..u64::from(n.min(4096))).filter(|&i| crate::spawn::slot_taken(read::<u32>(flags + i * 4), occ)).map(|i| storage + i * elem).collect()
}

pub fn clear_area(g: &Game) -> String {
    let Ok(me) = crate::game::player_ped(g) else { return tr("no player").into() };
    let Some(p) = crate::game::world_position(me) else { return tr("no player").into() };
    let b = g.base;
    if [SCRIPT_OWNER, NONRANDOM_OCCUPANT, PED_CAN_BE_DELETED, VEHICLE_DELETE, PED_DELETE].iter().any(|(rva, code)| read::<[u8; 8]>(b + rva) != Some(*code)) {
        log!("world: clear area off, unexpected code");
        return tr("clear area is off (game code not as expected)").into();
    }
    let mut keep: Vec<u64> = crate::spawn::SPAWNED_VEHICLES.lock().unwrap().clone();
    keep.extend(crate::people::held_cars());
    keep.push(crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed));
    keep.extend(crate::spawn::vehicles_near(g, [p[0], p[1]], 6.0));
    let near = move |e: u64| crate::game::world_position(e).is_some_and(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < CLEAR_RADIUS);
    let g2 = *g;
    let r = crate::gamethread::call(move || unsafe {
        let owner: unsafe extern "system" fn(u64) -> u64 = std::mem::transmute(b + SCRIPT_OWNER.0);
        let occupied: unsafe extern "system" fn(u32) -> bool = std::mem::transmute(b + NONRANDOM_OCCUPANT.0);
        let deletable: unsafe extern "system" fn(u64, u8, u8, u8, u8, u8, u8) -> bool = std::mem::transmute(b + PED_CAN_BE_DELETED.0);
        let del_car: unsafe extern "system" fn(u64, u32) = std::mem::transmute(b + VEHICLE_DELETE.0);
        let del_ped: unsafe extern "system" fn(u64, u8) = std::mem::transmute(b + PED_DELETE.0);
        let ambient = |e: u64| read::<u32>(e + 0xE8).is_some_and(|v| (1..=5).contains(&(v >> 18 & 0xF))) && owner(e) == 0;
        let id = |e: u64| read::<u32>(e + 0x9c).unwrap_or(0);
        let cars: Vec<u64> = pool(&g2, 2).into_iter().filter(|&v| !keep.contains(&v) && near(v) && ambient(v) && !occupied(id(v))).take(CLEAR_CARS).collect();
        for &v in &cars {
            del_car(v, 0);
        }
        let peds: Vec<u64> = pool(&g2, 3).into_iter().filter(|&e| e != me && near(e) && ambient(e) && deletable(e, 0, 0, 0, 0, 0, 0)).take(CLEAR_PEDS).collect();
        for &e in &peds {
            del_ped(e, 0);
        }
        (cars.len(), peds.len())
    });
    match r {
        Some((c, n)) => {
            log!("world: cleared {c} cars, {n} people");
            tr("cleared {c} cars and {n} people (press again for more)").replacen("{c}", &c.to_string(), 1).replacen("{n}", &n.to_string(), 1)
        }
        None => tr("the game did not answer").into(),
    }
}

const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;
const GIVE_WEAPON_COLLECTION: u64 = 0x338D_A2FB_7665_FB50;
const TASK_COMBAT_PED: u64 = 0xF845_3B7B_0E99_1B7B;
const SET_PED_KEEP_TASK: u64 = 0xF043_FD10_68E2_C789;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const GET_PERSCHAR_INDEX_FROM_PED_INDEX: u64 = 0xC2AF_EF69_CD5E_1C47;
const GET_PERSCHAR_INFO_HASH: u64 = 0xE14D_40F7_F7B2_B95D;
const SET_PERSCHAR_CAN_BE_KILLED: u64 = 0x74F8_B4CE_E63F_4C87;

const RIOT_RADIUS: f32 = 40.0;
const RIOT_NEW: usize = 12;
static RIOTERS: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
static KILLABLE: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static NEXT_CHAOS: AtomicU64 = AtomicU64::new(0);

pub fn chaos_tick(g: &Game) {
    use crate::toggles::{ANYONE_DIES, DEV_DIE, DEV_RIOT, RIOT, dev_off, is_on};
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    cars_pass(g, now);
    if now < NEXT_CHAOS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_CHAOS.store(now + 2000, Ordering::Relaxed);
    people_pass(g, is_on(crate::toggles::HOSTILE), is_on(crate::toggles::CHAOS_WEAPONS));
    let riot = is_on(RIOT) && !dev_off(DEV_RIOT);
    let die = is_on(ANYONE_DIES) && !dev_off(DEV_DIE);
    if !riot {
        let calm = std::mem::take(&mut *RIOTERS.lock().unwrap());
        if !calm.is_empty() {
            crate::scriptthread::call(move || {
                for p in calm.iter().filter(|p| native(DOES_ENTITY_EXIST, &p[..]).is_some_and(|r| r[0] & 0xff != 0)) {
                    native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]);
                    native(SET_PED_KEEP_TASK, &[p[0], p[1], 0]);
                }
            });
            log!("world: riot over");
        }
    }
    if !die {
        let back = std::mem::take(&mut *KILLABLE.lock().unwrap());
        if !back.is_empty() {
            crate::scriptthread::call(move || back.iter().for_each(|&h| {
                native(SET_PERSCHAR_CAN_BE_KILLED, &[h, 0]);
            }));
            log!("world: story characters protected again");
        }
    }
    if !riot && !die {
        return;
    }
    let Ok(me_e) = crate::game::player_ped(g) else { return };
    let Some(p) = crate::game::world_position(me_e) else { return };
    let dr = DIE_RADIUS.get();
    let reach = if die { dr.max(RIOT_RADIUS) } else { RIOT_RADIUS };
    let (guards, g2) = (crate::people::guards(), *g);
    let (old, made) = (RIOTERS.lock().unwrap().clone(), KILLABLE.lock().unwrap().clone());
    // bounded, and dropped if not started in time: a late run would change peds whose result
    // (rioters, killable story characters to protect again) nobody records
    let theirs: Vec<[u64; 2]> = HOSTILES.lock().unwrap().iter().map(|x| x.0).collect();
    let r = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        let me = native(PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
        let (mut rioters, mut killable) = (Vec::new(), Vec::new());
        let mut crowd = Vec::new();
        for (e, d) in people_here(&g2, me_e, p, reach) {
            let (close, within) = (d < RIOT_RADIUS, d < dr);
            let h = whole_handle(&g2, e);
            let yes = |id: u64, rest: &[u64]| native(id, &[&h[..], rest].concat()).is_some_and(|r| r[0] & 0xff != 0);
            // The slot can change while the handle is being created.
            if h[0] == 0
                || h == me
                || guards.contains(&h)
                || !yes(DOES_ENTITY_EXIST, &[])
                || yes(IS_PED_DEAD_OR_DYING, &[1])
                || !yes(IS_PED_HUMAN, &[])
                || yes(IS_PED_A_PLAYER, &[])
            {
                continue;
            }
            if die && within {
                let story = native(GET_PERSCHAR_INDEX_FROM_PED_INDEX, &h).filter(|i| i[0] != 0).and_then(|i| native(GET_PERSCHAR_INFO_HASH, &[i[0], i[1]])).map_or(0, |r| r[0] & 0xffff_ffff);
                if story != 0 && !made.contains(&story) && !killable.contains(&story) {
                    native(SET_PERSCHAR_CAN_BE_KILLED, &[story, 1]);
                    killable.push(story);
                }
            }
            if riot && close && !theirs.contains(&h) && !yes(IS_ENTITY_A_MISSION_ENTITY, &[]) {
                crowd.push(h);
            }
        }
        if crowd.len() >= 2 {
            let turn = crate::spawn::random() as usize;
            for (i, &h) in crowd.iter().enumerate().filter(|(_, h)| !old.contains(h)).take(RIOT_NEW) {
                let t = crowd[(i + 1 + turn % (crowd.len() - 1)) % crowd.len()];
                native(GIVE_WEAPON_COLLECTION, &[h[0], h[1], u64::from(crate::garage::joaat("lo_criminal")), u64::from(crate::garage::joaat("loadout"))]);
                native(TASK_COMBAT_PED, &[h[0], h[1], t[0], t[1], 0, 0, 0xffff_ffff, 0]);
                native(SET_PED_KEEP_TASK, &[h[0], h[1], 1]);
                rioters.push(h);
            }
        }
        (rioters, killable)
    });
    let Some((rioters, killable)) = r else { return };
    if !rioters.is_empty() || !killable.is_empty() {
        log!("world: {} more rioters, {} story characters killable", rioters.len(), killable.len());
    }
    let mut all = RIOTERS.lock().unwrap();
    all.extend(rioters);
    let extra = all.len().saturating_sub(200);
    all.drain(..extra);
    KILLABLE.lock().unwrap().extend(killable);
}

static TOUCHED: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(0);
const TRAFFIC_RADIUS: f32 = 150.0;

pub fn traffic_tick(g: &Game) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 2000, Ordering::Relaxed);
    let on = crate::toggles::is_on(crate::toggles::AGGRO) && !crate::toggles::dev_off(crate::toggles::DEV_TRAFFIC);
    if !on {
        let calm = std::mem::take(&mut *TOUCHED.lock().unwrap());
        if !calm.is_empty() {
            crate::scriptthread::call(move || {
                for d in calm {
                    if native(DOES_ENTITY_EXIST, &d).is_some_and(|r| r[0] & 0xff != 0) {
                        native(SET_DRIVER_AGGRESSIVENESS, &[d[0], d[1], f(0.0)]);
                        native(SET_DRIVER_ABILITY, &[d[0], d[1], f(0.5)]);
                        native(SET_DRIVE_TASK_CRUISE_SPEED, &[d[0], d[1], f(20.0)]);
                    }
                }
            });
        }
        return;
    }
    let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return };
    let cars = crate::spawn::vehicles_near(g, [p[0], p[1]], TRAFFIC_RADIUS);
    let (base, guards) = (g.base, crate::people::guards());
    let new = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        let me = native(PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
        let mut v = Vec::new();
        for car in cars {
            let h = crate::scriptthread::handle_of(base, car);
            let Some(d) = native(GET_DRIVER_OF_VEHICLE, &h).map(|r| [r[0], r[1]]).filter(|d| d[0] != 0 && *d != me && !guards.contains(d)) else { continue };
            native(SET_DRIVER_AGGRESSIVENESS, &[d[0], d[1], f(1.0)]);
            native(SET_DRIVER_ABILITY, &[d[0], d[1], f(1.0)]);
            native(SET_DRIVE_TASK_CRUISE_SPEED, &[d[0], d[1], f(40.0)]);
            v.push(d);
        }
        v
    })
    .unwrap_or_default();
    let mut t = TOUCHED.lock().unwrap();
    for d in new {
        if !t.contains(&d) {
            t.push(d);
        }
    }
    let extra = t.len().saturating_sub(300);
    t.drain(..extra);
}

const REGISTER_TARGET: u64 = 0x05CB_045D_D0DA_2651;
const SET_PED_RELATIONSHIP_GROUP_HASH: u64 = 0x7D62_226D_37F5_8B53;
const GET_PED_RELATIONSHIP_GROUP_HASH: u64 = 0x9D26_A0FB_8242_2FB7;
const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const SET_PED_FLEE_ATTRIBUTES: u64 = 0x8371_2836_8F5D_2EEC;
const SET_PED_COMBAT_ABILITY: u64 = 0xC94D_0257_389D_D3F2;
const SET_PED_COMBAT_INFO: u64 = 0x6590_6998_C42C_E8FF;
const GET_BEST_PED_WEAPON: u64 = 0x7477_751D_7B7C_1671;
const SET_CURRENT_PED_WEAPON: u64 = 0xAB68_83F3_5209_6D4D;
const REMOVE_ALL_PED_AMMO: u64 = 0x1434_4DEB_E47C_3F21;
const IS_PED_A_COP: u64 = 0xCC53_2654_BF7A_E433;

pub static HOSTILE_RADIUS: crate::values::F32 = crate::values::F32::new(60.0);
pub static HOSTILE_MAX: crate::values::F32 = crate::values::F32::new(40.0);
pub static DIE_RADIUS: crate::values::F32 = crate::values::F32::new(100.0);
pub static CHAOS_RADIUS: crate::values::F32 = crate::values::F32::new(45.0);
pub static CHAOS_GAP: crate::values::F32 = crate::values::F32::new(4.0);
pub static CHAOS_MAX: crate::values::F32 = crate::values::F32::new(6.0);
pub static CHAOS_AHEAD: crate::values::F32 = crate::values::F32::new(14.0);

const PER_PASS: usize = 12;

static HOSTILES: Mutex<Vec<([u64; 2], u64)>> = Mutex::new(Vec::new());
static ARMED: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
static ERRORS: Mutex<[u8; 3]> = Mutex::new([0; 3]);
pub static NOTICE: Mutex<Option<String>> = Mutex::new(None);

const LOADOUTS: [&str; 6] = ["lo_criminal", "lo_mission_default_pistol", "lo_security_guard", "lo_swat", "lo_police_officer", "lo_mission_default_assault"];

fn joaat(s: &str) -> u64 {
    u64::from(crate::garage::joaat(s))
}

fn outcome(row: usize, toggle: usize, ok: bool) {
    let mut e = ERRORS.lock().unwrap();
    e[row] = if ok { 0 } else { e[row] + 1 };
    if e[row] >= 5 {
        e[row] = 0;
        if crate::toggles::is_on(toggle) {
            crate::toggles::toggle(toggle);
        }
        let label = tr(crate::toggles::NAMES[toggle]);
        log!("world: {label} switched off after errors");
        *NOTICE.lock().unwrap() = Some(tr("{label}: switched off after errors").replacen("{label}", label, 1));
    }
}

fn paused(_g: &Game) -> bool {
    crate::scriptthread::call(|| native(PLAYER_PED_ID, &[]).is_none_or(|p| native(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1]).is_some_and(|r| r[0] & 0xff != 0))).unwrap_or(true)
}

const PASS_LOOK: usize = 40;

fn people_here(g: &Game, me: u64, p: [f32; 3], r: f32) -> Vec<(u64, f32)> {
    let mut v: Vec<(u64, f32)> = crate::people::peds_near(g, me, p, r)
        .into_iter()
        .filter(|&e| crate::people::adult(g, crate::outfit::model_of(e)))
        .filter_map(|e| crate::game::world_position(e).map(|q| (e, (q[0] - p[0]).hypot(q[1] - p[1]))))
        .collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v.truncate(PASS_LOOK);
    v
}

fn whole_handle(g: &Game, e: u64) -> [u64; 2] {
    use crate::people::PedPool;
    let (base, image) = (g.base, u64::from(g.build.size_of_image));
    let pool = PedPool::read(g);
    let Some((slot, id)) = pool.live_slot(e).and_then(|s| Some((s, s.entity_id()?))) else { return [0, 0] };
    match read::<u64>(e) {
        Some(vt) if vt >= base && vt < base + image => {
            let h = crate::scriptthread::handle_of(base, e);
            if PedPool::read(g).validate_slot(pool, slot, id).is_some() { h } else { [0, 0] }
        }
        _ => [0, 0],
    }
}

fn people_pass(g: &Game, hostile: bool, weapons: bool) {
    use crate::toggles::{CHAOS_WEAPONS, HOSTILE};
    if !hostile {
        let back = std::mem::take(&mut *HOSTILES.lock().unwrap());
        if !back.is_empty() {
            crate::scriptthread::call(move || {
                for (h, group) in back.iter().filter(|(h, _)| native(DOES_ENTITY_EXIST, &h[..]).is_some_and(|r| r[0] & 0xff != 0)) {
                    native(CLEAR_PED_TASKS, &[h[0], h[1], 1, 0]);
                    native(SET_PED_KEEP_TASK, &[h[0], h[1], 0]);
                    native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[h[0], h[1], 0]);
                    if *group != 0 {
                        native(SET_PED_RELATIONSHIP_GROUP_HASH, &[h[0], h[1], *group]);
                    }
                    if !native(IS_PED_A_COP, &h[..]).is_some_and(|r| r[0] & 0xff != 0) {
                        native(REMOVE_ALL_PED_AMMO, &h[..]);
                    }
                }
            });
            log!("world: hostiles calmed");
        }
    }
    if !weapons {
        let back = std::mem::take(&mut *ARMED.lock().unwrap());
        if !back.is_empty() {
            crate::scriptthread::call(move || {
                for h in back.iter().filter(|h| native(DOES_ENTITY_EXIST, &h[..]).is_some_and(|r| r[0] & 0xff != 0) && !native(IS_PED_A_COP, &h[..]).is_some_and(|r| r[0] & 0xff != 0)) {
                    native(REMOVE_ALL_PED_AMMO, &h[..]);
                }
            });
            log!("world: chaos weapons taken back");
        }
    }
    if !hostile && !weapons || paused(g) {
        return;
    }
    let Ok(me_e) = crate::game::player_ped(g) else { return };
    let Some(p) = crate::game::world_position(me_e) else { return };
    let r = if hostile { HOSTILE_RADIUS.get() } else { 0.0 }.max(if weapons { CHAOS_RADIUS.get() } else { 0.0 });
    let (guards, g2) = (crate::people::guards(), *g);
    let rioters = RIOTERS.lock().unwrap().clone();
    let old_h: Vec<[u64; 2]> = HOSTILES.lock().unwrap().iter().map(|x| x.0).collect();
    let old_w = ARMED.lock().unwrap().clone();
    let room = (HOSTILE_MAX.get().max(0.0) as usize).saturating_sub(old_h.len()).min(PER_PASS);
    let (hr, cr) = (HOSTILE_RADIUS.get(), CHAOS_RADIUS.get());
    let res = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
        let (mut made_h, mut made_w) = (Vec::new(), Vec::new());
        for (e, d) in people_here(&g2, me_e, p, r) {
            if made_h.len() >= room && made_w.len() >= PER_PASS {
                break;
            }
            let h = whole_handle(&g2, e);
            if rioters.contains(&h) {
                continue;
            }
            let yes = |id: u64, rest: &[u64]| native(id, &[&h[..], rest].concat()).is_some_and(|r| r[0] & 0xff != 0);
            if h[0] == 0 || h == me || guards.contains(&h) || !yes(DOES_ENTITY_EXIST, &[]) || yes(IS_PED_DEAD_OR_DYING, &[1]) || !yes(IS_PED_HUMAN, &[]) || yes(IS_PED_A_PLAYER, &[]) || yes(IS_ENTITY_A_MISSION_ENTITY, &[]) {
                continue;
            }
            let c = |id: u64, rest: &[u64]| {
                native(id, &[&h[..], rest].concat());
            };
            if hostile && d < hr && made_h.len() < room && !old_h.contains(&h) {
                let group = native(GET_PED_RELATIONSHIP_GROUP_HASH, &h[..]).map_or(0, |r| r[0] & 0xffff_ffff);
                c(GIVE_WEAPON_COLLECTION, &[joaat("lo_criminal"), joaat("loadout")]);
                c(SET_PED_RELATIONSHIP_GROUP_HASH, &[joaat("rel_player_enemy")]);
                c(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[1]);
                c(SET_PED_FLEE_ATTRIBUTES, &[0, 0]);
                c(SET_PED_COMBAT_ABILITY, &[2]);
                c(SET_PED_COMBAT_INFO, &[joaat("aggressive")]);
                c(REGISTER_TARGET, &[me[0], me[1], 1]);
                c(TASK_COMBAT_PED, &[me[0], me[1], 0, 0, 0xffff_ffff, 0]);
                c(SET_PED_KEEP_TASK, &[1]);
                if let Some(w) = native(GET_BEST_PED_WEAPON, &[h[0], h[1], 0, 1]).map(|r| r[0] & 0xffff_ffff).filter(|&w| w != 0) {
                    c(SET_CURRENT_PED_WEAPON, &[w, 1, 0, 0, 0, 4]);
                }
                made_h.push((h, group));
            } else if weapons && d < cr && made_w.len() < PER_PASS && !old_w.contains(&h) && !old_h.contains(&h) {
                let l = LOADOUTS[crate::spawn::random() as usize % LOADOUTS.len()];
                c(GIVE_WEAPON_COLLECTION, &[joaat(l), joaat("loadout")]);
                made_w.push(h);
            }
        }
        (made_h, made_w)
    });
    let Some((made_h, made_w)) = res else {
        if hostile {
            outcome(0, HOSTILE, false);
        }
        if weapons {
            outcome(1, CHAOS_WEAPONS, false);
        }
        return;
    };
    if hostile {
        outcome(0, HOSTILE, true);
    }
    if weapons {
        outcome(1, CHAOS_WEAPONS, true);
    }
    if !made_h.is_empty() || !made_w.is_empty() {
        log!("world: {} more hostile, {} more armed", made_h.len(), made_w.len());
    }
    HOSTILES.lock().unwrap().extend(made_h);
    let mut a = ARMED.lock().unwrap();
    a.extend(made_w);
    let extra = a.len().saturating_sub(300);
    a.drain(..extra);
}

static CARS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static PENDING: Mutex<Option<(u64, [f32; 3], [f32; 2], u64)>> = Mutex::new(None);
static NEXT_CAR: AtomicU64 = AtomicU64::new(0);

const GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS: u64 = 0xEA19_D1F9_563A_A0E3;
const IS_VEHICLE_SEAT_FREE: u64 = 0x355B_131B_1FAD_3E4E;
const GET_INTERIOR_FROM_ENTITY: u64 = 0xA89B_909E_4BE8_9767;
const GET_WATER_HEIGHT: u64 = 0xD77E_C096_0357_4DC0;

fn occupied(base: u64, veh: u64) -> bool {
    let h = crate::scriptthread::handle_of(base, veh);
    let n = native(GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS, &h).map_or(0, |r| r[0] as u32).min(16);
    (-1..n as i64).any(|s| native(IS_VEHICLE_SEAT_FREE, &[h[0], h[1], s as u64 & 0xffff_ffff]).is_some_and(|r| r[0] & 0xff == 0))
}

fn random_model(g: &Game, air: bool, boat: bool) -> Option<(u32, u8)> {
    static HASHES: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    let list = HASHES.get_or_init(|| crate::props::data_text("vehicles.txt").unwrap_or_default().lines().filter_map(|l| u64::from_str_radix(l.split_whitespace().next()?, 16).ok()).collect());
    if list.is_empty() {
        return None;
    }
    for _ in 0..40 {
        let Some(m) = crate::spawn::model_by_hash(g, list[crate::spawn::random() as usize % list.len()]) else { continue };
        let class = crate::spawn::vehicle_class(g, m)?;
        let ok = match class {
            13 | 21 => false,
            14 => boat,
            15 | 16 => air,
            _ => true,
        };
        if ok {
            return Some((m, class));
        }
    }
    None
}

fn cars_pass(g: &Game, now: u64) {
    use crate::toggles::{CHAOS_AIR, CHAOS_BOATS, CHAOS_CARS, is_on};
    let pend = PENDING.lock().unwrap().take();
    if let Some((v, at, dir, made)) = pend {
        if now < made + 1500 {
            *PENDING.lock().unwrap() = Some((v, at, dir, made));
            return;
        }
        crate::spawn::vehicle_to_world(g, v, at, dir);
        let colours = crate::spawn::paint_colours(g);
        if !colours.is_empty() {
            crate::spawn::set_paint(g, v, Some(colours[crate::spawn::random() as usize % colours.len()].1));
        }
        if crate::spawn::vehicle_model_hash(v).and_then(|h| crate::spawn::model_by_hash(g, h)).and_then(|m| crate::spawn::vehicle_class(g, m)).is_some_and(|c| c == 15 || c == 16) {
            let base = g.base;
            crate::spawn::teleport(g, v, [at[0], at[1], at[2] + 60.0]);
            crate::scriptthread::call(move || {
                let h = crate::scriptthread::handle_of(base, v);
                native(0x3465_D187_49B3_05EB, &[h[0], h[1], 1, 1, 0]);
            });
        }
        CARS.lock().unwrap().push(v);
        crate::spawn::SPAWNED_VEHICLES.lock().unwrap().push(v);
        return;
    }
    if !is_on(CHAOS_CARS) || now < NEXT_CAR.load(Ordering::Relaxed) {
        return;
    }
    NEXT_CAR.store(now + (CHAOS_GAP.get().max(0.5) * 1000.0) as u64, Ordering::Relaxed);
    if paused(g) {
        return;
    }
    let Ok(me) = crate::game::player_ped(g) else { return };
    let Some(p) = crate::game::world_position(me) else { return };
    let base = g.base;
    if crate::scriptthread::call(move || native(GET_INTERIOR_FROM_ENTITY, &crate::scriptthread::handle_of(base, me)).is_some_and(|r| r[0] as u32 != 0)) != Some(false) {
        return;
    }
    let max = CHAOS_MAX.get().max(1.0) as usize;
    let out = CARS.lock().unwrap().clone();
    if out.len() >= max {
        let free = crate::scriptthread::call(move || out.into_iter().find(|&v| !occupied(base, v))).flatten();
        let Some(v) = free else { return };
        crate::spawn::delete_one(g, v);
        CARS.lock().unwrap().retain(|&x| x != v);
        crate::spawn::SPAWNED_VEHICLES.lock().unwrap().retain(|&x| x != v);
    }
    let fw = read::<[f32; 2]>(me + 0x50).unwrap_or([0.0, 1.0]);
    let (x, y) = (p[0] + fw[0] * CHAOS_AHEAD.get(), p[1] + fw[1] * CHAOS_AHEAD.get());
    let v = crate::scriptthread::v3([x, y, p[2]]);
    let mut wh = 0f32;
    let water = crate::scriptthread::call(move || native(GET_WATER_HEIGHT, &[v[0], v[1], &mut wh as *mut f32 as u64]).is_some_and(|r| r[0] & 0xff != 0)) == Some(true);
    let boat = is_on(CHAOS_BOATS) && water;
    let Some((model, class)) = random_model(g, is_on(CHAOS_AIR), boat) else {
        outcome(2, CHAOS_CARS, false);
        return;
    };
    if class == 14 && !water {
        return;
    }
    let z = if class == 14 { Some(wh + 0.5) } else { crate::spawn::ground_z(g, x, y, p[2] + 5.0) };
    let Some(z) = z else { return };
    let bottom = crate::spawn::model_info(g, model).and_then(|mi| read::<f32>(mi + 0x38)).unwrap_or(-0.5);
    let at = [x, y, z - bottom + 0.05];
    let dir = [-fw[1], fw[0]];
    match crate::spawn::spawn_vehicle_real(g, model, at, dir) {
        Some(v) => {
            *PENDING.lock().unwrap() = Some((v, at, dir, now));
            outcome(2, CHAOS_CARS, true);
        }
        None => outcome(2, CHAOS_CARS, false),
    }
}

pub fn clear_chaos(g: &Game) -> String {
    let out = std::mem::take(&mut *CARS.lock().unwrap());
    if out.is_empty() {
        return tr("No chaos vehicles to remove").into();
    }
    let base = g.base;
    let live: Vec<u64> = out.into_iter().filter(|&v| crate::spawn::is_live_vehicle(g, v)).collect();
    let o2 = live.clone();
    let kept: Vec<u64> = crate::scriptthread::call(move || o2.into_iter().filter(|&v| occupied(base, v)).collect()).unwrap_or_else(|| live.clone());
    let mut n = 0;
    for &v in live.iter().filter(|v| !kept.contains(v)) {
        crate::spawn::delete_one(g, v);
        crate::spawn::SPAWNED_VEHICLES.lock().unwrap().retain(|&x| x != v);
        n += 1;
    }
    CARS.lock().unwrap().extend(&kept);
    let s = tr("Chaos vehicles removed: {n}").replacen("{n}", &n.to_string(), 1);
    if kept.is_empty() { s } else { format!("{s}; {}", tr("the ones someone sits in stay")) }
}

pub fn chaos_cars() -> usize {
    CARS.lock().unwrap().len()
}
