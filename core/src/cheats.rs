// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Cheats: the game's own cheat list (the `unlock_cheat_*` texts in names-text.tsv) as menu rows.
//! How the game turns its cheats on is not known, so each row runs worldsmith's own version:
//! a menu action, a toggle, a vehicle spawn, or (drunk, parachute) a game command.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicBool, Ordering};

const SET_PED_DRUNKNESS: u64 = 0xA4FB_052C_BF93_30AA;
const RESET_PED_DRUNKNESS: u64 = 0x11F9_F41C_1A1C_8E20;
const SET_PED_IS_DRUNK: u64 = 0xFB20_B8A5_825E_7177;
const TASK_PARACHUTE: u64 = 0x6811_7E54_2D0E_3AC3;
/// menu.rs TOGGLE: toggle k is menu action TOGGLE + k.
const TOGGLE: usize = 100;

enum Cheat {
    /// A menu action (menu.rs run_action id).
    Run(usize),
    /// A vehicle from vehicles.txt: (name, model hash, length).
    Car(&'static str, u64, f32),
    Drunk,
    Parachute,
}

const LIST: [Cheat; 41] = [
    Cheat::Run(26),
    Cheat::Run(27),
    Cheat::Run(49),
    Cheat::Run(51),
    Cheat::Run(29),
    Cheat::Run(13),
    Cheat::Run(24),
    Cheat::Run(23),
    Cheat::Run(30),
    Cheat::Run(41),
    Cheat::Run(31),
    Cheat::Run(TOGGLE + 15),
    Cheat::Run(TOGGLE + 14),
    Cheat::Run(TOGGLE + 10),
    Cheat::Run(TOGGLE + 37),
    Cheat::Run(TOGGLE + 38),
    Cheat::Run(TOGGLE + 2),
    Cheat::Run(TOGGLE + 7),
    Cheat::Run(TOGGLE + 3),
    Cheat::Drunk,
    Cheat::Parachute,
    Cheat::Car("ambulance", 0x3b06_70be_a710_2573, 7.36),
    Cheat::Car("banshee", 0x4892_be1f_9e76_de37, 4.91),
    Cheat::Car("bmx", 0x70d5_4e4d_4361_6bcb, 1.65),
    Cheat::Car("bulldozer", 0xdb43_99e4_3a1c_19de, 6.61),
    Cheat::Car("carbonrs", 0x736d_0698_0a83_4213, 2.16),
    Cheat::Car("dominatorclassic", 0x5c47_1045_99aa_0b25, 4.86),
    Cheat::Car("emerus", 0x9132_b1fa_6b15_6c7c, 5.12),
    Cheat::Car("firetruk2", 0x9f17_4535_f077_6a5b, 9.94),
    Cheat::Car("inflatableflamingo", 0x3b2b_1267_72b9_9471, 2.26),
    // 3.14 m is this cart's length, not pi (clippy stops the whole build on it otherwise)
    #[allow(clippy::approx_constant)]
    Cheat::Car("golfcarthotrod", 0xb59f_fda0_14cf_5c1a, 3.14),
    Cheat::Car("mallard", 0xf9c6_1f0e_9075_2bed, 8.15),
    Cheat::Car("mobilityscooter", 0x3cbd_42c5_0f14_6e14, 1.46),
    Cheat::Car("lazer", 0x6c00_88be_0b14_40a1, 14.0),
    Cheat::Car("rhino", 0x833f_7939_ecb6_a4e3, 10.64),
    Cheat::Car("sanchez", 0x10d3_23d5_55ac_74db, 2.35),
    Cheat::Car("seasparrow", 0xa71a_14de_62ab_c578, 12.77),
    Cheat::Car("speeder700gt", 0xeed9_24e1_31e0_f119, 10.50),
    Cheat::Car("stanierg2", 0xbf0a_70c5_2349_c98f, 5.46),
    Cheat::Car("thrax", 0x9861_6824_b640_027a, 4.67),
    Cheat::Car("zombieb", 0xabc6_a0af_403d_7b74, 2.37),
];

pub const BASE: usize = 4300;
pub const END: usize = BASE + LIST.len();
pub const IDS: [usize; LIST.len()] = {
    let mut a = [0; LIST.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

static DRUNK: AtomicBool = AtomicBool::new(false);

fn get(i: usize) -> Cheat {
    match &LIST[i - BASE] {
        Cheat::Run(a) => Cheat::Run(*a),
        Cheat::Car(n, h, s) => Cheat::Car(n, *h, *s),
        Cheat::Drunk => Cheat::Drunk,
        Cheat::Parachute => Cheat::Parachute,
    }
}

fn run_name(a: usize) -> &'static str {
    match a {
        26 => tr("Cheat: invincibility"),
        27 => tr("Cheat: infinite ammo"),
        49 => tr("Cheat: all weapons and ammo"),
        51 => tr("Cheat: body armor"),
        29 => tr("Cheat: full health"),
        13 => tr("Cheat: cash"),
        24 => tr("Cheat: raise wanted level"),
        23 => tr("Cheat: lower wanted level"),
        30 => tr("Cheat: repair vehicle"),
        41 => tr("Cheat: change weather"),
        31 => tr("Cheat: set time"),
        115 => tr("Cheat: stop time"),
        114 => tr("Cheat: slow motion"),
        110 => tr("Cheat: explosive ammo"),
        137 => tr("Cheat: incendiary ammo"),
        138 => tr("Cheat: ultra force"),
        102 => tr("Cheat: no fall damage"),
        107 => tr("Cheat: infinite vehicle boost"),
        103 => tr("Cheat: infinite special ability"),
        _ => "",
    }
}

fn state(a: usize) -> Option<bool> {
    match a {
        26 => Some(crate::player::GOD.load(Ordering::Relaxed)),
        27 => Some(crate::player::AMMO.load(Ordering::Relaxed)),
        t @ TOGGLE..200 => Some(crate::toggles::is_on(t - TOGGLE)),
        _ => None,
    }
}

pub fn label(i: usize) -> String {
    match get(i) {
        Cheat::Run(a) => match state(a) {
            Some(on) => format!("{}: {}", run_name(a), crate::worldx::on_off(on)),
            None => run_name(a).into(),
        },
        Cheat::Car(n, ..) => format!("{}: {n}", tr("Cheat: spawn vehicle")),
        Cheat::Drunk => format!("{}: {}", tr("Cheat: drunk"), crate::worldx::on_off(DRUNK.load(Ordering::Relaxed))),
        Cheat::Parachute => tr("Cheat: skyfall with a parachute").into(),
    }
}

pub fn help(i: usize) -> &'static str {
    match get(i) {
        Cheat::Run(_) => tr("The game's cheat, done with worldsmith's own command (same as its row elsewhere in the menu)"),
        Cheat::Car(..) => tr("Spawns the vehicle from the game's cheat in front of you"),
        Cheat::Drunk => tr("You stagger and sway like the game's drunk cheat (experimental)"),
        Cheat::Parachute => tr("Lifts you 300 m up and opens a parachute (experimental)"),
    }
}

/// Reset everything / unload: sober again.
pub fn reset() {
    if DRUNK.swap(false, Ordering::Relaxed) {
        crate::scriptthread::call(|| {
            if let Some(p) = native(PLAYER_PED_ID, &[]) {
                native(RESET_PED_DRUNKNESS, &[p[0], p[1]]);
                native(SET_PED_IS_DRUNK, &[p[0], p[1], 0]);
            }
        });
    }
}

pub fn activate(g: &Game, i: usize) -> String {
    match get(i) {
        Cheat::Run(a) => crate::menu::run_action(g, a),
        Cheat::Car(n, h, s) => crate::menu::spawn_entry(g, crate::menu::Kind::Vehicle, n, h, s),
        Cheat::Drunk => {
            let on = !DRUNK.fetch_xor(true, Ordering::Relaxed);
            crate::scriptthread::call(move || {
                let Some(p) = native(PLAYER_PED_ID, &[]) else { return };
                if on {
                    native(SET_PED_DRUNKNESS, &[p[0], p[1], 1, u64::from(1.0f32.to_bits())]);
                } else {
                    native(RESET_PED_DRUNKNESS, &[p[0], p[1]]);
                }
                native(SET_PED_IS_DRUNK, &[p[0], p[1], u64::from(on)]);
            });
            label(i)
        }
        Cheat::Parachute => {
            let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
            let Some(p) = crate::game::world_position(ped) else { return "no player".into() };
            if crate::toggles::in_vehicle() {
                return tr("get out of the car first").into();
            }
            if !crate::spawn::teleport(g, ped, [p[0], p[1], p[2] + 300.0]) {
                return "teleport failed".into();
            }
            crate::scriptthread::call(|| {
                if let Some(p) = native(PLAYER_PED_ID, &[]) {
                    native(TASK_PARACHUTE, &[p[0], p[1], 1, 0]);
                }
            });
            label(i)
        }
    }
}
