// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::log;
use crate::mem::read;
use crate::scriptthread::{self as st, native};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const EVENT_TYPE: u64 = 0xB73A_81DD_DB2C_9477;
pub const SKIP_STAGE: u32 = 4;
const SUBMIT_SCRIPT_EVENT: u64 = 0xE220_C232_4E22_7F3C;
const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;

fn owns_event() -> bool {
    crate::scriptspawn::owns(EVENT_TYPE)
}

pub fn send(code: u32) -> String {
    match submit(EVENT_TYPE, owns_event, code) {
        Some((Ok(s), t)) => {
            log!("mission: event {code} sent from thread {t}: {s}");
            if code == SKIP_STAGE { tr("skip sent (mission stages only)").into() } else { tr("mission event {code} sent").replacen("{code}", &code.to_string(), 1) }
        }
        Some((Err(e), _)) => format!("{}: {e}", tr("skip failed")),
        None => tr("skip failed: no script thread with the mission event type").into(),
    }
}

pub fn submit(ty: u64, want: fn() -> bool, code: u32) -> Option<(Result<String, String>, u64)> {
    st::call_in(0, want, Duration::from_secs(5), move || {
        let rec = crate::scriptspawn::type_record(ty);
        if rec == 0 {
            return Err(tr("no event type in this script program").to_string());
        }
        let size = read::<u16>(rec + 0x70).unwrap_or(0);
        let id = read::<u32>(rec + 0x18).unwrap_or(0);
        let mut payload = [0u64; 0x1b0 / 8];
        payload[0] = u64::from(code);
        let tyo = [0u64, 0, rec];
        let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
        let mut bits = 1u64 << (player & 63);
        native(SUBMIT_SCRIPT_EVENT, &[payload.as_ptr() as u64, tyo.as_ptr() as u64, &mut bits as *mut u64 as u64]).ok_or(tr("command not bound"))?;
        Ok(format!("record {rec:#x} id {id:#x} size {size}"))
    })
}

/// Skip checkpoint (the game's own pause-menu skip). Event codes, from the mission base
/// class's handler (program 0x0206057F, Method_22): 1 retry_checkpoint, 2 restart_mission,
/// 3 quit_mission, 4 skip_checkpoint. A stage skip can end in a pass and the flow controller's
/// autosave, so the save guard goes up first (and stays 3 min).
pub fn skip() -> String {
    if let Err(e) = crate::nosave::guard(180) {
        return e;
    }
    send(SKIP_STAGE)
}

pub fn skip_unguarded() -> String {
    send(SKIP_STAGE)
}

/// Whether a mission is running. Always false for now, with what the scripts say logged.
///
/// The old check (does the calling thread's program take the mission event) ran on the worker,
/// where it read the worker's own thread storage and once called through a stray pointer: the
/// round 20 crash on `event start`. Asked of the script threads instead, it is no signal either:
/// the story flow, random events, robberies and ambient area programs all take the mission event
/// (round 20: 0x33CD097C at home, 0xAB25EE93 by the strip club), so every event start, `event tp`
/// and `event back` was refused in free roam. Until a real mission signal is found this answers
/// "no mission", as the old check did in practice, and logs when a program outside those lists
/// takes the event, to find one.
pub fn running() -> bool {
    if !st::on_script_thread() {
        let t = st::call_in(0, mission_thread, MISSION_ASK, || ()).map_or(0, |(_, t)| t);
        static LAST: AtomicU64 = AtomicU64::new(0);
        if t != 0 && LAST.swap(t, Ordering::Relaxed) != t {
            log!("mission: script thread {t} takes the mission event (not treated as a mission: no reliable signal yet)");
        }
    }
    false
}

/// The story flow program (`story000`): it runs all the time and takes the mission event too,
/// so it alone says nothing about a mission (round 20: every event start was refused in free roam).
const STORY_FLOW: u32 = 0x5B5E_EFFE;

/// Whether a program that takes the mission event is a mission: not the story flow and not a
/// random event or robbery (an atmmugging nearby made every event start refuse in round 20).
fn is_mission_program(h: u32) -> bool {
    h != STORY_FLOW && !crate::events::is_event_program(h) && !crate::robbery::is_robbery_program(h)
}

/// On a script thread: this thread takes the mission event and runs a mission program.
fn mission_thread() -> bool {
    owns_event() && native(st::GET_ID_OF_THIS_THREAD, &[]).and_then(|r| crate::events::program_of_thread(st::game_base(), r[0] as u32)).is_some_and(is_mission_program)
}

/// How long a worker check waits for a mission script thread to answer.
const MISSION_ASK: Duration = Duration::from_millis(500);

const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PLAYER_BEING_ARRESTED: u64 = 0x9C3A_7C8B_37E7_C516;
const IS_SCREEN_FADED_OUT: u64 = 0x20D0_07B8_0AB8_D37F;
const SET_CONTROL_VALUE_NEXT_FRAME: u64 = 0x045C_4FA1_175D_A798;
const INPUT_GAME_MENU_OPTION: u64 = 0xFBD7_B3E6;
const WINDOW_MS: u64 = 30_000;
static FAIL: AtomicU64 = AtomicU64::new(0);
const FADED: u64 = 1 << 63;

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

pub fn fail_tick(ped: [u64; 2]) {
    let b = |r: Option<[u64; 4]>| r.is_some_and(|r| r[0] & 0xff != 0);
    let failing = b(native(IS_PED_DEAD_OR_DYING, &[ped[0], ped[1], 1])) || b(native(IS_PLAYER_BEING_ARRESTED, &[ped[0], ped[1], 1]));
    let now = now_ms();
    let mut f = FAIL.load(Ordering::Relaxed);
    if f != 0 && now - (f & !FADED) > WINDOW_MS {
        f = 0;
    }
    if f == 0 {
        if failing {
            log!("mission: player down, auto-skip armed");
            f = now;
        }
    } else if f & FADED == 0 && b(native(IS_SCREEN_FADED_OUT, &[])) {
        f |= FADED;
    }
    FAIL.store(f, Ordering::Relaxed);
    if f & FADED == 0 {
        return;
    }
    let t = (now - (f & !FADED)) % 1000;
    if t % 500 < 200 {
        native(SET_CONTROL_VALUE_NEXT_FRAME, &[if t < 500 { 0 } else { 2 }, INPUT_GAME_MENU_OPTION, u64::from(1.0f32.to_bits())]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_mission_check_off_the_script_thread_never_reads_this_threads_context() {
        // no script thread is open in tests: the answer is "no mission" at once, from the queue,
        // not from a script context looked up in this thread's storage
        crate::scriptthread::pretend_script_thread(false);
        let t = std::time::Instant::now();
        assert!(!super::running());
        assert!(t.elapsed() < super::MISSION_ASK);
    }

    #[test]
    fn the_story_flow_and_random_events_are_not_missions() {
        assert!(!super::is_mission_program(super::STORY_FLOW));
        assert!(!super::is_mission_program(0x9055_121A)); // atmmugging
        assert!(!super::is_mission_program(crate::events::program_hash("yardsale")));
        assert!(super::is_mission_program(0x1234_5678));
    }
}
