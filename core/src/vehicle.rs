// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{handle_of, native};
use crate::values::F32;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const SET_VEHICLE_ENGINE_ON: u64 = 0x3465_D187_49B3_05EB;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const VEHICLE_SEAT_OCCUPANT: u64 = 0x8F49_AC99_44BF_22DD;
const GET_VEHICLE_TYRES_CAN_BURST: u64 = 0x04A1_1805_2839_F2CC;
const SET_VEHICLE_TYRES_CAN_BURST: u64 = 0xCAEF_901A_142F_5B16;
const SET_VEHICLE_STRONG: u64 = 0x3607_7FC2_54CE_AAEA;
const SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED: u64 = 0x17EE_ABE3_B407_ECE5;
const SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS: u64 = 0xFD75_FA0D_36FC_7AA1;
const SET_DISABLE_VEHICLE_ENGINE_FIRES: u64 = 0xD4F9_46A1_2EB9_11A0;
const SET_DISABLE_VEHICLE_PETROL_TANK_FIRES: u64 = 0xE64F_B500_48F6_7954;
const BLIP_ADD_FOR_ENTITY: u64 = 0x2591_839E_DC08_B3D0;
const REMOVE_BLIP: u64 = 0xB855_5AB5_0D3C_3625;
const BLIP_ANCHOR: u64 = 0xEA2B_E367;

pub static AIR: AtomicBool = AtomicBool::new(false);
pub static NO_DENTS: AtomicBool = AtomicBool::new(false);
pub static AIR_HEIGHT: F32 = F32::new(150.0);
pub static REACH: F32 = F32::new(30.0);
pub static TRAIN_REACH: F32 = F32::new(400.0);
const GET_ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
const IS_THIS_MODEL_A_TRAIN: u64 = 0x3E12_0E8B_03F7_3707;
const IS_VEHICLE_SEAT_FREE: u64 = 0x355B_131B_1FAD_3E4E;
const GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS: u64 = 0xEA19_D1F9_563A_A0E3;
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;

static LAST_CAR: AtomicU64 = AtomicU64::new(0);
static TYRES_HELD: AtomicBool = AtomicBool::new(false);
static PROTECTED: AtomicU64 = AtomicU64::new(0);
static MARK: Mutex<Option<(u64, u64)>> = Mutex::new(None);

pub fn install(g: &Game) {
    crate::events::on(g, crate::events::Event::VehicleChanged, on_change);
}

fn my_car(g: &Game) -> Option<u64> {
    crate::toggles::in_vehicle().then(|| crate::spawn::nearest_vehicle(g, 3.0)).flatten()
}

fn on_change(g: &Game) {
    let Some(v) = my_car(g) else {
        TYRES_HELD.store(false, Ordering::Relaxed);
        return;
    };
    if LAST_CAR.swap(v, Ordering::Relaxed) == v && PROTECTED.load(Ordering::Relaxed) == v {
        return;
    }
    let base = g.base;
    let held = crate::scriptthread::call(move || native(GET_VEHICLE_TYRES_CAN_BURST, &handle_of(base, v)).is_some_and(|r| r[0] & 0xff == 0)).unwrap_or(false);
    TYRES_HELD.store(held, Ordering::Relaxed);
    if NO_DENTS.load(Ordering::Relaxed) {
        protect(g, v, true);
    }
}

fn protect(g: &Game, v: u64, on: bool) {
    let base = g.base;
    crate::scriptthread::call(move || {
        let h = handle_of(base, v);
        for (id, x) in [(SET_VEHICLE_STRONG, on), (SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED, !on), (SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS, on), (SET_DISABLE_VEHICLE_ENGINE_FIRES, on), (SET_DISABLE_VEHICLE_PETROL_TANK_FIRES, on)] {
            native(id, &[h[0], h[1], u64::from(x)]);
        }
    });
    PROTECTED.store(if on { v } else { 0 }, Ordering::Relaxed);
}

pub fn toggle_dents(g: &Game) -> String {
    let on = !NO_DENTS.fetch_xor(true, Ordering::Relaxed);
    if on {
        if let Some(v) = my_car(g) {
            protect(g, v, true);
        }
    } else if let v @ 1.. = PROTECTED.load(Ordering::Relaxed) {
        if crate::spawn::is_live_vehicle(g, v) {
            protect(g, v, false);
        }
        PROTECTED.store(0, Ordering::Relaxed);
    }
    format!("{} {}", tr("No dents or fires:"), if on { tr("on") } else { tr("off") })
}

pub fn dents_label() -> String {
    format!("{}: {}", tr("No dents or fires"), if NO_DENTS.load(Ordering::Relaxed) { "on" } else { "off" })
}

pub fn toggle_tyres(g: &Game) -> String {
    let Some(v) = my_car(g) else { return tr("Sit in a vehicle first").into() };
    let base = g.base;
    let held = crate::scriptthread::call(move || {
        let h = handle_of(base, v);
        let held = native(GET_VEHICLE_TYRES_CAN_BURST, &h).is_some_and(|r| r[0] & 0xff == 0);
        native(SET_VEHICLE_TYRES_CAN_BURST, &[h[0], h[1], u64::from(held)]);
        native(GET_VEHICLE_TYRES_CAN_BURST, &h).is_some_and(|r| r[0] & 0xff == 0)
    });
    let Some(held) = held else { return tr("script thread not ready").into() };
    TYRES_HELD.store(held, Ordering::Relaxed);
    format!("{} {}", tr("Tyres can't burst:"), if held { tr("on") } else { tr("off") })
}

pub fn tyres_label() -> String {
    format!("{}: {}", tr("Tyres can't burst"), if TYRES_HELD.load(Ordering::Relaxed) { "on" } else { "off" })
}

pub fn air_label() -> String {
    format!("{}: {}", tr("Spawn aircraft in the air"), if AIR.load(Ordering::Relaxed) { "on" } else { "off" })
}

pub fn toggle_air() -> String {
    let on = !AIR.fetch_xor(true, Ordering::Relaxed);
    format!("{} {}", tr("Spawn aircraft in the air:"), if on { tr("on") } else { tr("off") })
}

pub fn air_start(g: &Game, veh: u64, model: u32) -> bool {
    let class = crate::spawn::vehicle_class(g, model);
    if !AIR.load(Ordering::Relaxed) || !matches!(class, Some(15 | 16)) {
        return false;
    }
    let (Ok(ped), Some(p)) = (crate::game::player_ped(g), crate::game::world_position(veh)) else { return false };
    if !crate::spawn::teleport(g, veh, [p[0], p[1], p[2] + AIR_HEIGHT.get()]) {
        return false;
    }
    crate::spawn::seat_driver(g, ped, veh);
    let (base, plane) = (g.base, class == Some(16));
    crate::scriptthread::call(move || {
        let h = handle_of(base, veh);
        native(SET_VEHICLE_ENGINE_ON, &[h[0], h[1], 1, 1, 0]);
        if plane {
            native(SET_VEHICLE_FORWARD_SPEED, &[h[0], h[1], u64::from(50f32.to_bits()), 0]);
        }
    });
    true
}

pub fn get_in(g: &Game) -> String {
    if crate::toggles::in_vehicle() {
        return tr("You are in a vehicle already").into();
    }
    let Ok(ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    let Some(p) = crate::game::world_position(ped) else { return tr("no player").into() };
    let reach = REACH.get();
    let near = crate::spawn::vehicles_near(g, [p[0], p[1]], reach)
        .into_iter()
        .filter_map(|v| crate::game::world_position(v).map(|q| (v, (q[0] - p[0]).hypot(q[1] - p[1]))))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((v, _)) = near else { return tr("No vehicle within {n} m").replacen("{n}", &format!("{reach:.0}"), 1) };
    let base = g.base;
    let taken = crate::scriptthread::call(move || {
        let h = handle_of(base, v);
        native(VEHICLE_SEAT_OCCUPANT, &[h[0], h[1], u64::from(u32::MAX)]).is_some_and(|r| r[0] != 0)
    })
    .unwrap_or(false);
    if taken {
        return tr("Seat refused: someone is in the driver's seat").into();
    }
    crate::spawn::seat_driver(g, ped, v);
    crate::nap(std::time::Duration::from_millis(600));
    if crate::toggles::in_vehicle() { tr("In the driver's seat").into() } else { tr("Seat refused by the game (the vehicle may not be set up yet, or nobody may get in it)").into() }
}

pub fn into_train(g: &Game) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    let Some(p) = crate::game::world_position(ped) else { return tr("no player").into() };
    let reach = TRAIN_REACH.get();
    let mut near: Vec<(u64, f32)> = crate::spawn::vehicles_near(g, [p[0], p[1]], reach).into_iter().filter_map(|v| crate::game::world_position(v).map(|q| (v, (q[0] - p[0]).hypot(q[1] - p[1])))).collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    let base = g.base;
    let pick = crate::scriptthread::call(move || {
        near.iter().find_map(|&(v, _)| {
            let h = handle_of(base, v);
            let model = native(GET_ENTITY_MODEL, &h)?[0] & 0xffff_ffff;
            native(IS_THIS_MODEL_A_TRAIN, &[model]).filter(|r| r[0] & 0xff != 0)?;
            let driver_free = native(VEHICLE_SEAT_OCCUPANT, &[h[0], h[1], u64::from(u32::MAX)]).is_some_and(|r| r[0] == 0);
            let seats = native(GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS, &h).map_or(0, |r| r[0] as u32 as i32);
            let free = |s: i32| native(IS_VEHICLE_SEAT_FREE, &[h[0], h[1], s as u32 as u64, 0]).is_some_and(|r| r[0] & 0xff != 0);
            let seat = if driver_free { Some(-1) } else { (0..seats).find(|&s| free(s)) };
            seat.map(|s| (v, s))
        })
    })
    .flatten();
    let Some((v, seat)) = pick else { return tr("No train with a free seat within {n} m").replacen("{n}", &format!("{reach:.0}"), 1) };
    crate::menu::left(g, ped);
    let ok = crate::scriptthread::call(move || {
        let (pp, vv) = (handle_of(base, ped), handle_of(base, v));
        native(SET_PED_INTO_VEHICLE, &[pp[0], pp[1], vv[0], vv[1], seat as u32 as u64]).is_some()
    })
    .unwrap_or(false);
    crate::log!("vehicle: into train {v:#x}, seat {seat}: {ok}");
    match (ok, seat) {
        (false, _) => tr("Seat refused by the game (the vehicle may not be set up yet, or nobody may get in it)").into(),
        (true, -1) => tr("In the train, in the driver's seat").into(),
        _ => tr("In the train, as a passenger").into(),
    }
}

pub fn mark(g: &Game) -> String {
    let Some(v) = my_car(g).or_else(|| Some(LAST_CAR.load(Ordering::Relaxed)).filter(|&v| v != 0 && crate::spawn::is_live_vehicle(g, v))) else {
        return tr("No vehicle to mark: get into one first").into();
    };
    unmark();
    let base = g.base;
    let made = crate::scriptthread::call(move || {
        let thread = native(crate::scriptthread::GET_ID_OF_THIS_THREAD, &[]).map_or(0, |r| r[0] as u32 as u64);
        let h = handle_of(base, v);
        let at = crate::scriptthread::v3([0.0; 3]);
        let b = native(BLIP_ADD_FOR_ENTITY, &[u64::from(crate::garage::joaat("blip_style_friendly")), h[0], h[1], BLIP_ANCHOR, 0, at[0], at[1], 1]).map_or(0, |r| r[0] & 0xffff_ffff);
        (thread, b)
    });
    match made {
        Some((t, b)) if b != 0 => {
            *MARK.lock().unwrap() = Some((t, b));
            let d = crate::game::player_ped(g).ok().and_then(crate::game::world_position).zip(crate::game::world_position(v)).map_or(0.0, |(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]));
            if d > 5.0 { tr("Vehicle marked on the map, {d} m away").replacen("{d}", &format!("{d:.0}"), 1) } else { tr("Vehicle marked on the map").into() }
        }
        _ => tr("The game did not make the mark").into(),
    }
}

pub fn unmark() -> String {
    let Some((thread, mut b)) = MARK.lock().unwrap().take() else { return tr("No vehicle mark to remove").into() };
    crate::scriptthread::call_in(thread, || false, std::time::Duration::from_secs(1), move || {
        native(REMOVE_BLIP, &[&mut b as *mut u64 as u64]);
    });
    tr("Vehicle mark removed").into()
}

pub fn stop() {
    if MARK.lock().unwrap().is_some() {
        unmark();
    }
}

pub fn to_settings() -> String {
    format!("vehicle.air={}\nvehicle.no_dents={}\n", u8::from(AIR.load(Ordering::Relaxed)), u8::from(NO_DENTS.load(Ordering::Relaxed)))
}

pub fn from_settings(text: &str) {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    AIR.store(get("vehicle.air") == Some("1"), Ordering::Relaxed);
    NO_DENTS.store(get("vehicle.no_dents") == Some("1"), Ordering::Relaxed);
}

pub fn reset(g: &Game) {
    AIR.store(false, Ordering::Relaxed);
    if NO_DENTS.load(Ordering::Relaxed) {
        toggle_dents(g);
    }
    AIR_HEIGHT.put(150.0);
    REACH.put(30.0);
    stop();
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_round_trip() {
        use std::sync::atomic::Ordering;
        super::AIR.store(true, Ordering::Relaxed);
        let s = super::to_settings();
        super::AIR.store(false, Ordering::Relaxed);
        super::from_settings(&s);
        assert!(super::AIR.load(Ordering::Relaxed));
        assert!(!super::NO_DENTS.load(Ordering::Relaxed));
        super::AIR.store(false, Ordering::Relaxed);
    }
}
