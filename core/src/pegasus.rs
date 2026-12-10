// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Spawned cars count as the player's own for the session, like delivered cheat cars: no tracker,
//! not stolen, not wanted, no hot wiring, no police interest, kept as mission entities so the
//! world does not despawn them, and callable back (Vehicles > Call back my spawned car, /callcar).
//!
//! Nothing here touches the player's inventory or garage records, so these cars are never written
//! into a save; they go when the game closes or when a different save is loaded (resume.rs reports
//! loads). The story scripts give the player a car with the same natives (owned by player, alarm
//! off, out of the tracking trails); the racers' and scenes' cars never come here.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::native;
use std::sync::Mutex;

const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER: u64 = 0x12C6_863A_44A5_C057;
const SET_VEHICLE_IS_STOLEN: u64 = 0x200D_A365_93CD_037E;
const SET_VEHICLE_IS_WANTED: u64 = 0x61DE_A2C9_752A_9062;
const SET_VEHICLE_NEEDS_TO_BE_HOTWIRED: u64 = 0xE645_C633_8528_5F13;
const SET_VEHICLE_INFLUENCES_WANTED_LEVEL: u64 = 0x02AF_E25D_3E7B_D0BF;
const SET_VEHICLE_ALARM: u64 = 0xAF1B_44AD_E11A_2AB3;
const REMOVE_ENTITY_FROM_TRACKING_TRAILS: u64 = 0x28C3_B21A_A7D9_1029;
const IS_VEHICLE_STOLEN: u64 = 0x14E9_193C_DDCC_A2CF;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
const IS_SPHERE_VISIBLE: u64 = 0x05D6_7639_D16B_E4A0;

/// A car closer than this is already "here".
const HERE: f32 = 15.0;
/// How far from the player the call back looks for a road, behind and to the sides.
const AWAY: f32 = 35.0;

#[derive(Clone, Debug, PartialEq)]
struct Car {
    veh: u64,
    model: u64,
    name: String,
}

static CARS: Mutex<Vec<Car>> = Mutex::new(Vec::new());
/// The save this session's cars belong to (as resume.rs recognised it), once one is known.
static SESSION_SAVE: Mutex<Option<String>> = Mutex::new(None);

/// Makes `veh` the player's own for the session and remembers it for the call back. Safe to run
/// again on the same car (after parts were installed, after a call back).
pub fn adopt(g: &Game, veh: u64, name: &str) -> bool {
    if veh == 0 || !crate::spawn::is_live_vehicle(g, veh) {
        return false;
    }
    // a part in the tracker slot (the advanced tracker) is what "remove tracker" takes off
    let trackers = crate::spawn::clear_slot(g, veh, crate::spawn::TRACKER_SLOT);
    let base = g.base;
    let r = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        if h[0] == 0 {
            return None;
        }
        let set = |id: u64, v: u64| native(id, &[h[0], h[1], v]).is_some();
        let mission = native(SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 1, 1]).is_some();
        let owned = set(SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER, 1);
        set(SET_VEHICLE_IS_STOLEN, 0);
        set(SET_VEHICLE_IS_WANTED, 0);
        set(SET_VEHICLE_NEEDS_TO_BE_HOTWIRED, 0);
        set(SET_VEHICLE_INFLUENCES_WANTED_LEVEL, 0);
        set(SET_VEHICLE_ALARM, 0);
        native(REMOVE_ENTITY_FROM_TRACKING_TRAILS, &[h[0], h[1]]);
        let stolen = native(IS_VEHICLE_STOLEN, &[h[0], h[1]]).map(|r| r[0] & 0xff != 0);
        Some((mission, owned, stolen))
    })
    .flatten();
    crate::log!("pegasus: {name} {veh:#x} adopted: {r:?} (mission, owned, still stolen), {trackers} tracker part(s) removed");
    let model = crate::spawn::vehicle_model_hash(veh).unwrap_or(0);
    let mut cars = CARS.lock().unwrap();
    cars.retain(|c| c.veh != veh);
    cars.push(Car { veh, model, name: name.to_string() });
    r.is_some()
}

/// The remembered cars that are still the same live car (a freed slot can hold another one).
fn live(g: &Game) -> Vec<Car> {
    let mut cars = CARS.lock().unwrap();
    cars.retain(|c| crate::spawn::is_live_vehicle(g, c.veh) && crate::spawn::vehicle_model_hash(c.veh).unwrap_or(0) == c.model);
    cars.clone()
}

/// Whether a load means the session's cars must go: a real load (the loading screen left the
/// player without a ped) of anything but the session's own, recognised save. A character switch
/// (no gap) keeps them.
fn must_go(session: Option<&str>, loaded: Option<&str>, gap: bool) -> bool {
    gap && !matches!((session, loaded), (Some(a), Some(b)) if a == b)
}

/// resume.rs: a save was loaded (`gap`: after a stretch without a player), recognised as `slot`.
pub fn on_load(g: &Game, slot: Option<String>, gap: bool) {
    let mut session = SESSION_SAVE.lock().unwrap();
    let go = must_go(session.as_deref(), slot.as_deref(), gap);
    if slot.is_some() {
        session.clone_from(&slot);
    }
    drop(session);
    if !go {
        live(g);
        return;
    }
    let cars: Vec<u64> = std::mem::take(&mut *CARS.lock().unwrap()).into_iter().map(|c| c.veh).collect();
    let mine = cars.iter().copied().filter(|&v| crate::spawn::is_live_vehicle(g, v)).collect::<Vec<_>>();
    let n = crate::spawn::delete_vehicles(g, &mine);
    crate::log!("pegasus: another save was loaded ({slot:?}); {n} of {} spawned cars deleted", cars.len());
}

/// Which car `arg` names: empty = the newest, else its number in the list (1 = oldest).
fn pick(n: usize, arg: &str) -> Option<usize> {
    match arg.trim() {
        "" => n.checked_sub(1),
        a => a.parse::<usize>().ok().filter(|&k| (1..=n).contains(&k)).map(|k| k - 1),
    }
}

/// game heading in degrees of a unit forward vector (racers::heading_dir the other way).
fn heading_of(d: [f32; 2]) -> f32 {
    (-d[0]).atan2(d[1]).to_degrees()
}

/// Places to look for a road: behind the player first (out of the camera's view), then the sides.
fn spots(p: [f32; 3], f: [f32; 2]) -> [[f32; 2]; 4] {
    let at = |a: f32, b: f32| [p[0] + f[0] * a - f[1] * b, p[1] + f[1] * a + f[0] * b];
    [at(-AWAY, 0.0), at(0.0, AWAY), at(0.0, -AWAY), at(-AWAY * 1.7, 0.0)]
}

fn visible(q: [f32; 3]) -> bool {
    let at = crate::scriptthread::v3(q);
    crate::scriptthread::cmd(IS_SPHERE_VISIBLE, &[at[0], at[1], u64::from(3.0f32.to_bits())]).is_some_and(|r| r[0] & 0xff != 0)
}

/// `/callcar list`: the session's spawned cars, numbered.
pub fn list(g: &Game) -> String {
    let cars = live(g);
    if cars.is_empty() {
        return tr("no spawned car to call back").into();
    }
    let p = crate::game::player_ped(g).ok().and_then(crate::game::world_position).unwrap_or([0.0; 3]);
    let rows: Vec<String> = cars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let d = crate::game::world_position(c.veh).map_or(0.0, |q| (q[0] - p[0]).hypot(q[1] - p[1]));
            format!("{} {} ({d:.0} m)", i + 1, c.name)
        })
        .collect();
    format!("/callcar <n>: {}", rows.join(", "))
}

/// Brings a spawned car back: onto the nearest road out of sight (behind or beside you), or in
/// front of you when no road is near.
pub fn call_back(g: &Game, arg: &str) -> String {
    let cars = live(g);
    if cars.is_empty() {
        return tr("no spawned car to call back").into();
    }
    let Some(k) = pick(cars.len(), arg) else { return list(g) };
    let car = cars[k].clone();
    let Ok(ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    let (Some(p), Some(rot)) = (crate::game::world_position(ped), crate::mem::read::<[[f32; 4]; 3]>(ped + 0x40)) else { return tr("no player").into() };
    // read from game memory: made a unit vector, or north, so a bad matrix cannot send the car to NaN
    let f = crate::racers::flat_forward(Some([rot[1][0], rot[1][1]]));
    if crate::game::world_position(car.veh).is_some_and(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < HERE) {
        return tr("your spawned car is right here").into();
    }
    let roads: Vec<([f32; 3], [f32; 2])> = spots(p, f).iter().filter_map(|&xy| crate::racers::road_node(g, xy, p[2], f)).collect();
    let (at, dir, road) = match roads.iter().find(|r| !visible(r.0)).or(roads.first()) {
        Some(&(q, d)) => ([q[0], q[1], q[2] + 0.5], d, true),
        None => ([p[0] + f[0] * 6.0, p[1] + f[1] * 6.0, p[2] + 0.5], [-f[1], f[0]], false),
    };
    if !crate::spawn::teleport(g, car.veh, at) {
        return tr("could not move your spawned car").into();
    }
    crate::scriptthread::entity_cmd(g.base, car.veh, SET_ENTITY_HEADING, &[u64::from(heading_of(dir).to_bits())]);
    crate::scriptthread::entity_cmd(g.base, car.veh, crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[0, 0, 0]);
    adopt(g, car.veh, &car.name);
    crate::log!("pegasus: called back {} {:#x} to {at:?} (road {road})", car.name, car.veh);
    let d = (at[0] - p[0]).hypot(at[1] - p[1]);
    if road {
        tr("{name} is waiting on the road {d} m away").replacen("{name}", &car.name, 1).replacen("{d}", &format!("{d:.0}"), 1)
    } else {
        tr("{name} is in front of you").replacen("{name}", &car.name, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_load_of_another_save_removes_the_cars() {
        assert!(!must_go(Some("SARC0001"), Some("SARC0001"), true), "the same save");
        assert!(must_go(Some("SARC0001"), Some("SARC0002"), true), "another save");
        assert!(must_go(None, Some("SARC0002"), true), "cars from before any known save");
        assert!(must_go(Some("SARC0001"), None, true), "an unknown save");
        assert!(!must_go(Some("SARC0001"), Some("SARC0002"), false), "a character switch, no loading screen");
    }

    #[test]
    fn pick_newest_or_numbered() {
        assert_eq!(pick(3, ""), Some(2));
        assert_eq!(pick(3, "1"), Some(0));
        assert_eq!(pick(3, "4"), None);
        assert_eq!(pick(3, "x"), None);
        assert_eq!(pick(0, ""), None);
    }

    #[test]
    fn heading_turns_back_into_the_forward_vector() {
        for h in [0.0f32, 45.0, 90.0, -135.0] {
            let d = crate::racers::heading_dir(h);
            assert!((heading_of(d) - h).abs() < 1e-3, "{h}");
        }
    }

    #[test]
    fn first_spot_is_behind() {
        let s = spots([0.0, 0.0, 0.0], [0.0, 1.0]);
        assert!(s[0][1] < 0.0 && s[0][0].abs() < 1e-3);
    }

    #[test]
    fn spots_stay_finite_and_away_for_a_bad_matrix() {
        // what call_back now does with a forward vector read from a broken or tilted matrix
        for raw in [[f32::NAN, f32::NAN], [0.0, 0.0], [0.0, 0.2], [3.0, 4.0]] {
            let f = crate::racers::flat_forward(Some(raw));
            for s in spots([10.0, 20.0, 5.0], f) {
                assert!(s.iter().all(|c| c.is_finite()), "{raw:?}");
                let d = (s[0] - 10.0).hypot(s[1] - 20.0);
                assert!((AWAY - 0.01..=AWAY * 1.7 + 0.01).contains(&d), "{raw:?}: {d}");
            }
        }
    }
}
