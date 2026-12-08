// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Weapons: tint and flashlight on the weapon in your hand. Other attachments (scopes,
//! suppressors, grips) are inventory items in GTA VI with no known add command yet. Experimental.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicUsize, Ordering};

const GET_CURRENT_PED_WEAPON_ENTITY_INDEX: u64 = 0x650F_4A03_C4C6_F56C;
const SET_OBJECT_TINT_INDEX: u64 = 0xACDB_2FCC_68E2_5FFA;
const SET_FLASHLIGHT_ON_WEAPON_OBJECT: u64 = 0xF293_FF17_8DF6_CD4B;
const IS_FLASHLIGHT_ON_WEAPON_OBJECT: u64 = 0x0EDA_F24C_4F42_011D;

pub const BASE: usize = 4220;
pub const TINT: usize = BASE;
pub const LIGHT: usize = BASE + 1;
pub const END: usize = BASE + 2;
pub const IDS: [usize; 2] = [TINT, LIGHT];

const TINTS: usize = 8;
static K: AtomicUsize = AtomicUsize::new(0);

pub fn label(i: usize) -> String {
    match i {
        TINT => format!("{}: {}", tr("Weapon tint"), K.load(Ordering::Relaxed)),
        _ => tr("Weapon flashlight on / off").into(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        TINT => tr("Left / Right: tint 0 to 7 on the weapon in your hand (0 is the standard look; experimental)"),
        _ => tr("Turns the light on the weapon in your hand on or off, if it can take one"),
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    (i == TINT).then(|| (Some(K.load(Ordering::Relaxed)), TINTS))
}

/// The weapon object in the player's hand, on the script thread.
fn weapon() -> Option<[u64; 2]> {
    let p = native(PLAYER_PED_ID, &[])?;
    native(GET_CURRENT_PED_WEAPON_ENTITY_INDEX, &[p[0], p[1], 0]).map(|r| [r[0], r[1]]).filter(|w| w[0] != 0)
}

pub fn activate(_g: &Game, i: usize, fwd: bool) -> String {
    if i == TINT {
        let k = (K.load(Ordering::Relaxed) + if fwd { 1 } else { TINTS - 1 }) % TINTS;
        K.store(k, Ordering::Relaxed);
        let ok = crate::scriptthread::call(move || weapon().map(|w| native(SET_OBJECT_TINT_INDEX, &[w[0], w[1], k as u64]))).flatten();
        return if ok.is_some() { label(i) } else { tr("take a weapon out first").into() };
    }
    if !fwd {
        return String::new();
    }
    let r = crate::scriptthread::call(|| {
        let w = weapon()?;
        let on = native(IS_FLASHLIGHT_ON_WEAPON_OBJECT, &w).is_some_and(|r| r[0] & 0xff != 0);
        native(SET_FLASHLIGHT_ON_WEAPON_OBJECT, &[w[0], w[1], u64::from(!on)]);
        Some(!on)
    })
    .flatten();
    match r {
        Some(on) => format!("{}: {}", tr("Weapon flashlight"), crate::worldx::on_off(on)),
        None => tr("take a weapon out first").into(),
    }
}
