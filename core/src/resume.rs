// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//
// Resume where you saved: each time the game writes a save slot, the player's last position, facing
// and the vehicle they were in are recorded in resume.txt beside the log. After a save is loaded (the
// player's ped is replaced), an F6 prompt offers to put the player back there, in a new copy of that
// vehicle when they were driving one.

use crate::locate::Game;
use crate::mem::{ptr_ok, read};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Prompt action number, handled before the menu's own actions.
pub const ACTION: usize = 9001;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    p: [f32; 3],
    f: [f32; 2],
    car: u64,
}

struct State {
    last: Option<Spot>,
    ped: u64,
    missing: u32,
    slots: Option<HashMap<String, u32>>,
    next_sample: Option<Instant>,
    next_scan: Option<Instant>,
    quiet_until: Option<Instant>,
    /// Where the player was first seen after the load.
    loaded_at: Option<[f32; 3]>,
}

static STATE: Mutex<State> = Mutex::new(State { last: None, ped: 0, missing: 0, slots: None, next_sample: None, next_scan: None, quiet_until: None, loaded_at: None });

/// Inside the quiet window after a load, a save counts once the player is this far from where the load put them.
const MOVED: f32 = 15.0;

fn file() -> Option<PathBuf> {
    crate::log::beside("resume.txt")
}

fn data_root() -> Option<PathBuf> {
    // <launcher>\mods\worldsmith\resume.txt -> <launcher>\data
    Some(file()?.parent()?.parent()?.parent()?.join("data"))
}

fn version_of(dir: &Path) -> u32 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_prefix('v')).and_then(|n| n.parse::<u32>().ok()))
        .max()
        .unwrap_or(0)
}

fn scan_slots() -> HashMap<String, u32> {
    let mut out = HashMap::new();
    let Some(root) = data_root() else { return out };
    let rd = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>();
    for title in rd(&root) {
        for user in rd(&title.join("saves")) {
            for container in rd(&user) {
                for slot in rd(&container) {
                    let Some(name) = slot.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
                    if name.starts_with("SARC") {
                        let key = name.split('~').next().unwrap_or(&name).to_string();
                        out.insert(key, version_of(&slot));
                    }
                }
            }
        }
    }
    out
}

fn car_hash(veh: u64) -> u64 {
    // the model info's own key (the partner swap makes one report Lucia's)
    read::<u64>(veh + 0x20).filter(|&mi| ptr_ok(mi)).and_then(|mi| read::<u64>(mi + 0x60).map(|k| crate::swap::true_key(mi, k))).unwrap_or(0)
}

fn sample(g: &Game) -> Option<(u64, Spot)> {
    let ped = crate::game::player_ped(g).ok()?;
    let (e, in_car) = crate::menu::carried(g, ped);
    let p = crate::game::world_position(e)?;
    if !p.iter().all(|v| v.is_finite()) || (p[0] == 0.0 && p[1] == 0.0) {
        return None;
    }
    let rot = read::<[[f32; 4]; 3]>(e + 0x40)?;
    let car = if in_car { car_hash(e) } else { 0 };
    Some((ped, Spot { p, f: [rot[1][0], rot[1][1]], car }))
}

fn record(slot: &str, s: Spot) {
    let Some(path) = file() else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = format!("{slot} {} {} {} {} {} {:#x} {now}\n", s.p[0], s.p[1], s.p[2], s.f[0], s.f[1], s.car);
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_string).collect();
    lines.push(line.trim_end().to_string());
    let keep = lines.len().saturating_sub(200);
    let _ = std::fs::write(&path, lines[keep..].join("\n") + "\n");
    crate::log!("resume: {slot} saved at {:.0}, {:.0}, {:.0}{}", s.p[0], s.p[1], s.p[2], if s.car != 0 { " in a vehicle" } else { "" });
}

fn parse(line: &str) -> Option<(String, Spot)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if w.len() < 7 {
        return None;
    }
    let n = |i: usize| w[i].parse::<f32>().ok().filter(|v| v.is_finite());
    let car = u64::from_str_radix(w[6].trim_start_matches("0x"), 16).ok()?;
    Some((w[0].to_string(), Spot { p: [n(1)?, n(2)?, n(3)?], f: [n(4)?, n(5)?], car }))
}

fn latest() -> Option<(String, Spot)> {
    std::fs::read_to_string(file()?).ok()?.lines().rev().find_map(parse)
}

/// The save slot a load most likely came from: the slot whose newest recorded spot is where the
/// load put the player (within MOVED), the nearest if several.
fn loaded_slot(p: [f32; 3]) -> Option<String> {
    let text = std::fs::read_to_string(file()?).ok()?;
    slot_at(&text, p)
}

fn slot_at(text: &str, p: [f32; 3]) -> Option<String> {
    let mut newest: HashMap<String, Spot> = HashMap::new();
    for (slot, s) in text.lines().filter_map(parse) {
        newest.insert(slot, s);
    }
    newest
        .into_iter()
        .map(|(slot, s)| ((s.p[0] - p[0]).hypot(s.p[1] - p[1]), slot))
        .filter(|(d, _)| *d <= MOVED)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, slot)| slot)
}

fn offer() {
    if latest().is_some() {
        crate::menu::offer_prompt("F6: back to where you saved", ACTION, Duration::from_secs(40));
        crate::log!("resume: a save was loaded; offering the saved spot");
    }
}

/// Called from the worker loop.
pub fn tick(g: &Game) {
    let now = Instant::now();
    let mut st = STATE.lock().unwrap();
    if st.next_sample.is_some_and(|t| now < t) {
        return;
    }
    st.next_sample = Some(now + Duration::from_secs(1));
    match sample(g) {
        Some((ped, spot)) => {
            // a new ped, a gap without one, or the first sight of the player (the game's start) = a load
            let loaded = st.ped == 0 || ped != st.ped || st.missing >= 2;
            let gap = st.missing >= 2;
            st.ped = ped;
            st.missing = 0;
            if loaded {
                // the loaded save's spot: do not record it as where the player was
                st.last = None;
                // the game may save right after a load: that is not where the player was
                st.quiet_until = Some(now + Duration::from_secs(30));
                st.loaded_at = Some(spot.p);
                drop(st);
                // spawned cars stay only through a load of the same save (pegasus.rs)
                crate::pegasus::on_load(g, loaded_slot(spot.p), gap);
                offer();
                return;
            }
            st.last = Some(spot);
        }
        None => st.missing += 1,
    }
    if st.next_scan.is_some_and(|t| now < t) {
        return;
    }
    st.next_scan = Some(now + Duration::from_secs(2));
    let slots = scan_slots();
    // the game's own save right after a load is not where the player was; a save the player makes in
    // those 30 s after moving away from the loaded spot is
    let moved = |spot: &Spot| st.loaded_at.is_none_or(|a| (spot.p[0] - a[0]).hypot(spot.p[1] - a[1]) > MOVED);
    let quiet = st.quiet_until.is_some_and(|t| now < t) && !st.last.as_ref().is_some_and(moved);
    if let (false, Some(before), Some(spot)) = (quiet, st.slots.as_ref(), st.last) {
        for (name, v) in &slots {
            if before.get(name).is_none_or(|old| v > old) {
                record(name, spot);
            }
        }
    }
    st.slots = Some(slots);
}

fn heading(f: [f32; 2]) -> f32 {
    (-f[0]).atan2(f[1]).to_degrees().rem_euclid(360.0)
}

/// Puts the player back where the newest save was made, in that vehicle.
pub fn go(g: &Game) -> String {
    let Some((slot, s)) = latest() else { return "no saved spot yet".into() };
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    if !crate::spawn::teleport(g, ped, [s.p[0], s.p[1], s.p[2] + 1.0]) {
        return "teleport failed".into();
    }
    crate::scriptthread::entity_cmd(g.base, ped, SET_ENTITY_HEADING, &[u64::from(heading(s.f).to_bits())]);
    if s.car == 0 {
        crate::log!("resume: back at {slot}'s spot");
        return format!("back where {slot} was saved");
    }
    // let the world stream in around the spot before the vehicle is made there
    crate::nap(Duration::from_millis(2500));
    let Some(model) = crate::spawn::model_by_hash(g, s.car) else {
        crate::log!("resume: vehicle {:#x} unknown, player placed on foot", s.car);
        return "back at the spot; the vehicle could not be found".into();
    };
    let dir = [-s.f[1], s.f[0]];
    let at = [s.p[0], s.p[1], s.p[2] + 0.3];
    let Some(v) = crate::spawn::spawn_vehicle_real(g, model, at, dir) else {
        crate::log!("resume: vehicle {:#x} could not be made", s.car);
        return "back at the spot; the vehicle could not be made".into();
    };
    crate::nap(Duration::from_millis(1500));
    crate::spawn::vehicle_to_world(g, v, at, dir);
    crate::pegasus::adopt(g, v, &crate::garage::model_name(v).unwrap_or_else(|| format!("{:x}", s.car)));
    crate::scriptthread::entity_cmd(g.base, v, crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[0, 0, 0]);
    let seated = crate::spawn::seat_driver(g, ped, v);
    crate::log!("resume: back at {slot}'s spot in vehicle {:#x} (seated {seated})", s.car);
    if seated { format!("back where {slot} was saved, in your car") } else { format!("back where {slot} was saved; the car is beside you") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_line() {
        let (slot, s) = super::parse("SARC0015 10.5 -20 3 0 1 0x1a2b 1796700000").unwrap();
        assert_eq!(slot, "SARC0015");
        assert_eq!((s.p, s.f, s.car), ([10.5, -20.0, 3.0], [0.0, 1.0], 0x1a2b));
        assert!(super::parse("SARC0001 1 2").is_none());
        assert!((super::heading([0.0, 1.0]) - 0.0).abs() < 1e-3);
        assert!((super::heading([-1.0, 0.0]) - 90.0).abs() < 1e-3);
    }

    #[test]
    fn slot_of_a_load_is_the_newest_spot_there() {
        let t = "SARC0001 0 0 0 0 1 0x0 1\nSARC0002 500 0 0 0 1 0x0 2\nSARC0001 900 0 0 0 1 0x0 3\n";
        assert_eq!(super::slot_at(t, [501.0, 2.0, 0.0]).as_deref(), Some("SARC0002"));
        assert_eq!(super::slot_at(t, [0.0, 0.0, 0.0]), None, "slot 1 was saved again elsewhere");
        assert_eq!(super::slot_at(t, [899.0, 0.0, 0.0]).as_deref(), Some("SARC0001"));
    }
}
