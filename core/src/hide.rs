// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use std::sync::atomic::{AtomicU64, Ordering};

const ADD_STATE_REQUEST: u64 = 0xD9EE_36D7_A7D5_5161;
const CLEAR_STATE_REQUEST: u64 = 0xCCFB_5B18_4D93_61EA;
const GET_CURRENT_PLAYER_ID: u64 = 0x726F_FB79_50D1_EB82;
const HIDDEN: u64 = 3;
static HIDDEN_ON: AtomicU64 = AtomicU64::new(0);

fn owner() -> u64 {
    u64::from(crate::garage::joaat("worldsmith_hide"))
}

fn show() {
    let p = HIDDEN_ON.swap(0, Ordering::Relaxed);
    if p != 0 {
        crate::scriptthread::native(CLEAR_STATE_REQUEST, &[p, HIDDEN, owner()]);
    }
}

pub fn toggle() -> String {
    crate::scriptthread::call(|| {
        if HIDDEN_ON.load(Ordering::Relaxed) != 0 {
            show();
        } else if let Some(p) = crate::scriptthread::native(GET_CURRENT_PLAYER_ID, &[]).map(|r| r[0] & 0xffff_ffff).filter(|&p| p != 0) {
            crate::scriptthread::native(ADD_STATE_REQUEST, &[p, HIDDEN, owner()]);
            HIDDEN_ON.store(p, Ordering::Relaxed);
        }
    })
    .map_or_else(|| "script thread not ready".into(), |()| label())
}

pub fn label() -> String {
    format!("{}: {}", tr("Hide me"), if HIDDEN_ON.load(Ordering::Relaxed) != 0 { tr("on") } else { tr("off") })
}

pub fn remove() {
    if HIDDEN_ON.load(Ordering::Relaxed) != 0 {
        crate::scriptthread::call(show);
    }
}
