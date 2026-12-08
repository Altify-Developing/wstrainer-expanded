// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Phone off (id 4290, worldx.rs dispatch): the phone button (INPUT_PHONE) is disabled every
//! script frame, as padmenu.rs does while the pad menu is open. It is also on, by itself, while
//! you play as someone else (swap.rs Play as): the phone must not be used in a borrowed body
//! (GUIDE.md). The game has no "disable phone" command (V's DESTROY_MOBILE_PHONE /
//! CAN_PHONE_BE_SEEN_ON_SCREEN are absent), so a phone a story script opens (a call) is not
//! stopped; that case is only logged. Nothing to put back: the block lasts one frame.
//! Experimental: not tested in game.

use crate::lang::tr;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// natives (natives-gta6-merged.json)
const DISABLE_CONTROL_ACTION: u64 = 0xF863_0943_0166_4992;
const IS_PED_RUNNING_MOBILE_PHONE_TASK: u64 = 0x7D0D_A88A_D501_AD08;
/// joaat("INPUT_PHONE"), hash-slot in names-text.tsv
const INPUT_PHONE: u64 = crate::actions::joaat("INPUT_PHONE") as u64;

pub const BASE: usize = 4290;
pub const PHONE_OFF: usize = BASE;
pub const END: usize = BASE + 1;
pub const IDS: [usize; 1] = [PHONE_OFF];

static ON: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU32 = AtomicU32::new(0);
static SEEN_UP: AtomicBool = AtomicBool::new(false);

/// Off, on, or on by itself because you play as someone else.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum State {
    Off,
    On,
    Auto,
}

pub fn state(on: bool, borrowed: bool) -> State {
    match (on, borrowed) {
        (true, _) => State::On,
        (false, true) => State::Auto,
        _ => State::Off,
    }
}

fn now() -> State {
    state(ON.load(Ordering::Relaxed), crate::swap::is_borrowed())
}

pub fn label(i: usize) -> String {
    if i != PHONE_OFF {
        return String::new();
    }
    let s = match now() {
        State::On => tr("on"),
        State::Auto => tr("on while you play as someone else"),
        State::Off => tr("off"),
    };
    format!("{}: {s}", tr("Phone off"))
}

pub fn help(i: usize) -> &'static str {
    if i == PHONE_OFF { tr("Blocks the phone button; always on while you play as someone else (story calls can still open it; experimental)") } else { "" }
}

pub fn activate(i: usize) -> String {
    if i == PHONE_OFF {
        ON.fetch_xor(true, Ordering::Relaxed);
    }
    label(i)
}

pub fn reset() {
    ON.store(false, Ordering::Relaxed);
}

/// Every script frame (worldx::frame).
pub fn frame() {
    if now() == State::Off {
        SEEN_UP.store(false, Ordering::Relaxed);
        return;
    }
    native(DISABLE_CONTROL_ACTION, &[0, INPUT_PHONE, 1]);
    // twice a second: note a phone that came up anyway (a story call), once each time
    if FRAMES.fetch_add(1, Ordering::Relaxed) % 30 != 0 {
        return;
    }
    let Some(me) = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0) else { return };
    let up = native(IS_PED_RUNNING_MOBILE_PHONE_TASK, &[me[0], me[1], 0]).is_some_and(|r| r[0] & 0xff != 0);
    if up != SEEN_UP.swap(up, Ordering::Relaxed) && up {
        crate::log!("phone: the phone is up although Phone off is on ({:?})", now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_while_playing_as() {
        assert_eq!(state(false, false), State::Off);
        assert_eq!(state(true, false), State::On);
        assert_eq!(state(false, true), State::Auto);
        assert_eq!(state(true, true), State::On);
        assert_eq!(INPUT_PHONE, 0x4CF8_71D0);
        assert_eq!(END - BASE, IDS.len());
    }
}
