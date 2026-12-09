// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! More teleports (Teleport section, chat, devcmd):
//! - `tpv x y z`: go there in the car you are in; passengers stay in their seats.
//! - `sky`: 300 m straight up on foot, with a parachute if the game has one to give, and opens it.
//! - `skyv`: the car (or plane, helicopter) you are in 300 m up, moving forward.
//! - `tpwpv`: to the map waypoint, only in a vehicle (the car and passengers come along).
//! - `tpnear <category>`: the nearest place of a category of locations.json (locations.rs).
//! Menu rows also open Altify M.A.P and the Altify Lua Executor and choose their keys: both are
//! plugins now (plugin.rs); without them installed the rows say which DLL to install.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use std::sync::atomic::{AtomicUsize, Ordering};

const TASK_PARACHUTE: u64 = 0x6811_7E54_2D0E_3AC3;
const SET_VEHICLE_FORWARD_SPEED: u64 = 0x60ED_0918_0606_D50B;
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
/// How far above the ground `tpv` puts the car.
const TPV_LIFT: f32 = 1.0;
/// How far `sky` and `skyv` lift you.
pub const SKY_UP: f32 = 300.0;

pub const BASE: usize = 4391;
pub const SKY: usize = BASE;
pub const SKY_CAR: usize = BASE + 1;
pub const WAYPOINT_CAR: usize = BASE + 2;
pub const NEAREST: usize = BASE + 3;
pub const MAP: usize = BASE + 4;
pub const MAP_KEY: usize = BASE + 5;
pub const LUA: usize = BASE + 6;
pub const LUA_KEY: usize = BASE + 7;
pub const END: usize = BASE + 8;
pub const IDS: [usize; 8] = [SKY, SKY_CAR, WAYPOINT_CAR, NEAREST, MAP, MAP_KEY, LUA, LUA_KEY];

/// Teleport > Nearest of: the category picked with Left / Right (index into altmap::categories()).
static NEAR_CAT: AtomicUsize = AtomicUsize::new(0);

fn cats() -> Vec<String> {
    crate::locations::categories()
}

pub const MAP_DLL: &str = "altify_map.dll";
pub const LUA_DLL: &str = "altify_lua.dll";

/// A plugin's chat verb, or which DLL to install when no plugin answers it.
pub fn via_plugin(line: &str, dll: &str) -> String {
    crate::plugin::verb(false, line).unwrap_or_else(|| format!("{}: {dll} -> mods\\worldsmith\\plugins", tr("Install the plugin")))
}

fn near_cat() -> Option<String> {
    let c = cats();
    (!c.is_empty()).then(|| c[NEAR_CAT.load(Ordering::Relaxed) % c.len()].clone())
}

pub fn label(i: usize) -> String {
    match i {
        SKY => tr("Sky: 300 m up with a parachute").into(),
        SKY_CAR => tr("Sky in vehicle: 300 m up").into(),
        WAYPOINT_CAR => tr("Waypoint in vehicle").into(),
        NEAREST => format!("{}: {}", tr("Nearest of"), near_cat().unwrap_or_else(|| "-".into())),
        MAP => "Altify M.A.P".into(),
        MAP_KEY => via_plugin("mapkey", MAP_DLL),
        LUA => tr("Lua console").into(),
        LUA_KEY => via_plugin("luakey", LUA_DLL),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        SKY => tr("Lifts you 300 m straight up, gives a parachute if the game has one and opens it (chat /sky)"),
        SKY_CAR => tr("Lifts the vehicle you are in 300 m up, moving forward: for planes and skydives (chat /skyv)"),
        WAYPOINT_CAR => tr("Goes to the map waypoint with your vehicle and its passengers (chat /tpv)"),
        NEAREST => tr("Left: next category of the map data; Enter / Right: go to the nearest one (chat /tpnear <category>)"),
        MAP => tr("Opens the map overlay: layers, search, pins, teleports (chat /map)"),
        MAP_KEY => tr("Enter / Right: the next free F key for the map; Left: off"),
        LUA => tr("Opens the Lua console: scripts, a code editor and the output (chat /luaconsole)"),
        LUA_KEY => tr("Enter / Right: the next free F key for the Lua console (not the menu or map keys); Left: off"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        NEAREST => {
            let n = cats().len().max(1);
            Some((Some(NEAR_CAT.load(Ordering::Relaxed) % n), n))
        }
        MAP_KEY | LUA_KEY => Some((None, 1)),
        _ => None,
    }
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match (i, fwd) {
        (SKY, _) => sky(g, false),
        (SKY_CAR, _) => sky(g, true),
        (WAYPOINT_CAR, _) => waypoint_car(g),
        (NEAREST, true) => match near_cat() {
            Some(c) => nearest(g, &c),
            None => tr("no map data: locations.json beside the log").into(),
        },
        (NEAREST, false) => {
            let n = cats().len().max(1);
            NEAR_CAT.store((NEAR_CAT.load(Ordering::Relaxed) + n - 1) % n, Ordering::Relaxed);
            label(i)
        }
        (MAP, _) => via_plugin("map", MAP_DLL),
        (MAP_KEY, fwd) => via_plugin(if fwd { "mapkey next" } else { "mapkey off" }, MAP_DLL),
        (LUA, _) => via_plugin("luaconsole", LUA_DLL),
        (LUA_KEY, fwd) => via_plugin(if fwd { "luakey next" } else { "luakey off" }, LUA_DLL),
        _ => String::new(),
    }
}

/// `tpv x y z`: to a point in the vehicle you are in (passengers stay seated).
pub fn tpv(g: &Game, p: [f32; 3], what: &str) -> String {
    let Some(veh) = crate::vehx::my_vehicle(g) else { return tr("not in a vehicle").into() };
    let z = crate::spawn::ground_z(g, p[0], p[1], p[2] + 1.5).unwrap_or(p[2]) +TPV_LIFT;
    if !crate::spawn::teleport(g, veh, [p[0], p[1], z]) {
        return tr("teleport failed").into();
    }
    // upright like Vehicle tuning > Flip upright (keep the heading, zero pitch and roll), no motion
    let base = g.base;
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        if let Some(r) = crate::scriptthread::native(GET_ENTITY_ROTATION, &[h[0], h[1], 2]) {
            crate::scriptthread::native(SET_ENTITY_ROTATION, &[h[0], h[1], 0, r[1] & 0xffff_ffff, 2, 1]);
        }
        crate::scriptthread::native(crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[h[0], h[1], 0, 0, 0]);
        crate::scriptthread::native(SET_ENTITY_VELOCITY, &[h[0], h[1], 0, 0]);
    });
    log!("tpx: tpv {what} {:.0}, {:.0}, {z:.1}", p[0], p[1]);
    format!("{} {what}", tr("at"))
}

/// `sky` / `skyv`: 300 m up from where you are.
pub fn sky(g: &Game, car: bool) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    let veh = crate::vehx::my_vehicle(g);
    if car && veh.is_none() {
        return tr("not in a vehicle").into();
    }
    let e = if car { veh.unwrap_or(ped) } else { ped };
    let Some(p) = crate::game::world_position(e) else { return "no player".into() };
    let to = [p[0], p[1], p[2] + SKY_UP];
    if !crate::spawn::teleport(g, e, to) {
        return tr("teleport failed").into();
    }
    if car {
        crate::scriptthread::entity_cmd(g.base, e, SET_VEHICLE_FORWARD_SPEED, &[u64::from(45.0f32.to_bits()), 0]);
        log!("tpx: skyv to {:.0}, {:.0}, {:.0}", to[0], to[1], to[2]);
        return tr("300 m up in your vehicle").into();
    }
    let chute = give_parachute(g);
    crate::scriptthread::call(|| {
        if let Some(p) = crate::scriptthread::native(crate::scriptthread::PLAYER_PED_ID, &[]) {
            crate::scriptthread::native(TASK_PARACHUTE, &[p[0], p[1], 1, 0]);
        }
    });
    log!("tpx: sky to {:.0}, {:.0}, {:.0} (parachute given {chute})", to[0], to[1], to[2]);
    if chute { tr("300 m up, parachute given").into() } else { tr("300 m up").into() }
}

/// The parachute gadget, if the game knows it (best effort: false if not given).
fn give_parachute(g: &Game) -> bool {
    let w = crate::garage::joaat("gadget_parachute");
    crate::people::give_one(g, w, 0, 2 << 32).is_some_and(|r| r != 0)
}

/// To the map waypoint in the vehicle you are in.
pub fn waypoint_car(g: &Game) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    if crate::vehx::my_vehicle(g).is_none() {
        return tr("not in a vehicle").into();
    }
    crate::menu::teleport_waypoint(g, ped)
}

/// The nearest location of a category (name match: exact, then prefix).
pub fn nearest(g: &Game, cat: &str) -> String {
    let Some(me) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return "no player".into() };
    let Some(cat) = crate::locations::match_category(cat) else {
        return format!("{}: {}", tr("categories"), cats().join(", "));
    };
    match crate::locations::nearest(&cat, [me[0], me[1]]) {
        Some((name, p)) => crate::teleports::to_point(g, p, &name),
        None => format!("{} {cat}", tr("nothing in")),
    }
}

/// devcmd and chat words: tpv x y z | sky | skyv | tpwpv | tpnear <category> | map.
pub fn run_line(g: &Game, w: &[&str]) -> String {
    match w {
        ["tpv"] | ["tpwpv"] => waypoint_car(g),
        ["tpv", rest @ ..] => match crate::teleports::parse_coords(&rest.join(" ")) {
            Some(p) => tpv(g, p, &format!("{:.1}, {:.1}, {:.1}", p[0], p[1], p[2])),
            None => tr("type three numbers: tpv x y z").into(),
        },
        ["sky", ..] => sky(g, false),
        ["skyv", ..] => sky(g, true),
        ["tpnear"] => format!("{}: {}", tr("categories"), cats().join(", ")),
        ["tpnear", c, ..] => nearest(g, c),
        ["map", ..] => via_plugin("map", MAP_DLL),
        _ => "unknown".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rows_have_labels_and_help() {
        for i in super::IDS {
            assert!(!super::label(i).is_empty() && !super::help(i).is_empty(), "{i}");
        }
        assert_eq!(super::END - super::BASE, super::IDS.len());
    }
}
