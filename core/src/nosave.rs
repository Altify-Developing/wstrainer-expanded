// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Save guard: while it is up, the game's two save-request commands do nothing.
//!
//! Every script save goes through MISC::_REQUEST_AUTO_SAVE (0x84760FFBBA83E5AF, handler rva
//! 0x04460FB0) or MISC::_REQUEST_SAVE (0xC558FB942845F764, handler rva 0x04461180). In the
//! scripts only the shared library program calls them (a save-service class, Method_8 = autosave,
//! Method_4 = save); the engine functions behind them (0x28BB740 / 0x28BB500) have no other
//! direct caller. Both handlers open with the same 6 bytes (push rsi; push rdi; sub rsp, 0x28):
//! a 5-byte jump replaces them. The stub reads BLOCK; while set it answers "request accepted"
//! (1, so the script does not retry the request the moment the guard drops) and never calls the
//! game; otherwise it runs the 6 bytes and goes back.
//!
//! The stub alone was not enough: the save service's "last save ok" (SCRIPT 0x3CFB9100DA269303,
//! handler rva 0x04461D20, the service's Method_6 and bit 1 of Method_7) then read 0 and the game
//! put up its modal "couldn't save" screen. So that native and "save in progress" (MISC
//! 0xF5B05E48C919637E, rva 0x044600C0, Method_5) are hooked too: from a blocked request until the
//! next real one goes through, they answer "ok" (1) and "not in progress" (0), the same answers
//! the game's own offline save service (no storage) gives. No save, no dialog.
//!
//! Mission skips and unlocks call `guard(secs)` first and refuse to run if the hooks are not in.
//! A request queued before the guard went up is not undone.

use crate::log;
use crate::mem::read;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};

const REQUEST_AUTO_SAVE: (u64, u64) = (0x0446_0FB0, 0x8476_0FFB_BA83_E5AF);
const REQUEST_SAVE: (u64, u64) = (0x0446_1180, 0xC558_FB94_2845_F764);
const SITES: [(u64, u64); 2] = [REQUEST_AUTO_SAVE, REQUEST_SAVE];
/// Status natives answered while FAKED: (rva, hash, answer). Same prologue and hash spot.
const LAST_SAVE_OK: (u64, u64, u64) = (0x0446_1D20, 0x3CFB_9100_DA26_9303, 1);
const SAVE_IN_PROGRESS: (u64, u64, u64) = (0x0446_00C0, 0xF5B0_5E48_C919_637E, 0);
const STATUS: [(u64, u64, u64); 2] = [LAST_SAVE_OK, SAVE_IN_PROGRESS];
/// push rsi; push rdi; sub rsp, 0x28; cmp dword [rcx+0x10], ... (first 8 bytes of both handlers)
const EXPECT: u64 = u64::from_le_bytes([0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79]);
/// The handler's error path stores its own hash with `movabs rcx, hash` at +0x3e: checked so a
/// different build never gets a hook on some other command with the same prologue.
const HASH_AT: u64 = 0x40;

static BLOCK: AtomicU8 = AtomicU8::new(0);
static BLOCKED: AtomicU64 = AtomicU64::new(0);
/// Set by a blocked request, cleared by a real one: the status natives then report success.
static FAKED: AtomicU8 = AtomicU8::new(0);
static LOGGED: AtomicU64 = AtomicU64::new(0);
static AT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static SITE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// The menu's "Block game saves" switch: the guard stays up with no deadline.
static HOLD: AtomicBool = AtomicBool::new(false);
/// Freeroam mode's own hold (freeroam.rs): separate from the menu switch, so leaving freeroam
/// never drops a hold the player set, and the player's switch never drops freeroam's.
static HOLD_FREEROAM: AtomicBool = AtomicBool::new(false);
/// Events' and robberies' own holds, one bit each (EVENT_INSTANCE, EVENT_PROGRAMS,
/// ROBBERY_PROGRAMS): saves stay blocked while an event or robbery we forced or hold is alive, so
/// a half finished one is never written into the save.
static HOLD_EVENT: AtomicU8 = AtomicU8::new(0);
/// eventlaunch.rs: an `event start` arming or holding an instance.
pub const EVENT_INSTANCE: u8 = 1;
/// events.rs: event programs we started that still run.
pub const EVENT_PROGRAMS: u8 = 2;
/// robbery.rs: robbery programs we started that still run (the same kind of hold as events).
pub const ROBBERY_PROGRAMS: u8 = 4;
static UNTIL: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

fn stub(back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend((&BLOCK as *const AtomicU8 as u64).to_le_bytes());
    c.extend([0x80, 0x38, 0x00]); // cmp byte [rax], 0
    c.extend([0x75, 0x1f]); // jne blocked
    c.extend([0x48, 0xb8]);
    c.extend((&FAKED as *const AtomicU8 as u64).to_le_bytes());
    c.extend([0xc6, 0x00, 0x00]); // mov byte [rax], 0: a real save, real status from now
    c.extend([0x56, 0x57, 0x48, 0x83, 0xec, 0x28]); // the 6 bytes the jump replaced
    c.extend([0x48, 0xb8]);
    c.extend(back.to_le_bytes());
    c.extend([0xff, 0xe0]); // jmp rax
    // blocked:
    c.extend([0x48, 0xb8]);
    c.extend((&BLOCKED as *const AtomicU64 as u64).to_le_bytes());
    c.extend([0xf0, 0x48, 0xff, 0x00]); // lock inc qword [rax]
    c.extend([0x48, 0xb8]);
    c.extend((&FAKED as *const AtomicU8 as u64).to_le_bytes());
    c.extend([0xc6, 0x00, 0x01]); // mov byte [rax], 1
    c.extend([0x48, 0x8b, 0x41, 0x08]); // mov rax, [rcx+8] (the result cell)
    c.extend([0x48, 0xc7, 0x00, 0x01, 0x00, 0x00, 0x00]); // mov qword [rax], 1
    c.push(0xc3);
    c
}

/// Status native stub: while FAKED, stores `answer` in the result cell and returns.
fn status_stub(back: u64, answer: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend((&FAKED as *const AtomicU8 as u64).to_le_bytes());
    c.extend([0x80, 0x38, 0x00]); // cmp byte [rax], 0
    c.extend([0x75, 0x12]); // jne faked
    c.extend([0x56, 0x57, 0x48, 0x83, 0xec, 0x28]);
    c.extend([0x48, 0xb8]);
    c.extend(back.to_le_bytes());
    c.extend([0xff, 0xe0]);
    // faked:
    c.extend([0x48, 0x8b, 0x41, 0x08]); // mov rax, [rcx+8]
    c.extend([0x48, 0xc7, 0x00]); // mov qword [rax], imm32
    c.extend((answer as u32).to_le_bytes());
    c.push(0xc3);
    c
}

/// Puts the hooks in (once). False if either could not go in: callers then refuse to act.
pub fn install() -> bool {
    if AT.iter().all(|a| a.load(Ordering::SeqCst) != 0) {
        return true;
    }
    let base = crate::scriptthread::game_base();
    if base == 0 {
        return false;
    }
    // status hooks first: a request stub must never set FAKED with nothing reading it
    let all = STATUS.iter().map(|&(r, h, a)| (r, h, Some(a))).chain(SITES.iter().map(|&(r, h)| (r, h, None)));
    for (k, (rva, hash, answer)) in all.enumerate() {
        if AT[k].load(Ordering::SeqCst) != 0 {
            continue;
        }
        let site = base + rva;
        if read::<u64>(site + HASH_AT) != Some(hash) {
            log!("nosave: {rva:#x} is not the save native this build expects; not hooking");
            return false;
        }
        let ok = match answer {
            Some(a) => crate::vmhook::patch_with(site, EXPECT, |_, back| status_stub(back, a), 1),
            None => crate::vmhook::patch_with(site, EXPECT, |_, back| stub(back), 1),
        };
        if !ok {
            log!("nosave: could not hook {rva:#x}");
            return false;
        }
        AT[k].store(site, Ordering::SeqCst);
        SITE[k].store(site, Ordering::SeqCst);
    }
    log!("nosave: save requests hooked");
    true
}

/// Blocks every save request from now for at least `secs` seconds. Err when the hooks are not in.
pub fn guard(secs: u64) -> Result<(), String> {
    if !install() {
        return Err(crate::lang::tr("not done: the save blocker could not be installed, so nothing was changed").into());
    }
    let mut u = UNTIL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let end = Instant::now() + Duration::from_secs(secs);
    if u.is_none_or(|t| t < end) {
        *u = Some(end);
    }
    BLOCK.store(1, Ordering::SeqCst);
    Ok(())
}

/// Whether save requests should be refused right now: a hold is on, or a timed guard has time left.
fn want_block(hold: bool, until: Option<Instant>, now: Instant) -> bool {
    hold || until.is_some_and(|t| now < t)
}

fn hooked() -> bool {
    AT.iter().all(|a| a.load(Ordering::SeqCst) != 0)
}

/// Brings the guard in line with the holds and the deadline: down once nothing asks for it, and
/// back up when a hold is on and it is down. A hold used to be set after its `guard(0)`; a tick
/// between the two saw a guard with no time left and no hold, dropped it, and from then on left
/// it down (it only ever looked at a guard that was up): the switch said on and saves went through.
fn settle() {
    let hold = any_hold();
    let mut u = UNTIL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let want = want_block(hold, *u, Instant::now());
    let up = BLOCK.load(Ordering::SeqCst) != 0;
    if want && !up && hooked() {
        BLOCK.store(1, Ordering::SeqCst);
        log!("nosave: guard back up (a hold is on)");
    } else if !want && up {
        *u = None;
        BLOCK.store(0, Ordering::SeqCst);
        log!("nosave: guard down ({} save requests blocked so far)", BLOCKED.load(Ordering::Relaxed));
    }
}

/// Main tick: drops the guard once its time is up (unless held by the menu switch or freeroam).
pub fn tick() {
    let n = BLOCKED.load(Ordering::Relaxed);
    if LOGGED.swap(n, Ordering::Relaxed) != n {
        log!("nosave: blocked save, reported success ({n} so far)");
    }
    settle();
}

pub fn held() -> bool {
    HOLD.load(Ordering::Relaxed)
}

/// Whether anything holds the guard up with no deadline: the menu switch, freeroam or an event.
fn any_hold() -> bool {
    HOLD.load(Ordering::SeqCst) || HOLD_FREEROAM.load(Ordering::SeqCst) || HOLD_EVENT.load(Ordering::SeqCst) != 0
}

/// Whether an event's hold (`part`, or any with 0xff) is on.
pub fn event_held(part: u8) -> bool {
    HOLD_EVENT.load(Ordering::SeqCst) & part != 0
}

/// An event's hold. On: saves blocked with no deadline (Err, and no hold, when the hooks cannot
/// go in: the caller then does not start). Off: the guard stays up `grace` more seconds (the
/// game may still be taking the event down), then drops unless something else holds it. Letting
/// go never puts the hooks in, so it is safe after unload took them out.
pub fn hold_for_event(part: u8, on: bool, grace: u64) -> Result<(), String> {
    if on {
        // the hold first: the tick must never see this guard without it
        let was = HOLD_EVENT.fetch_or(part, Ordering::SeqCst);
        if let Err(e) = guard(0) {
            if was & part == 0 {
                HOLD_EVENT.fetch_and(!part, Ordering::SeqCst);
            }
            return Err(e);
        }
    } else if HOLD_EVENT.fetch_and(!part, Ordering::SeqCst) & part != 0 {
        if hooked() {
            let mut u = UNTIL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let end = Instant::now() + Duration::from_secs(grace);
            if u.is_none_or(|t| t < end) {
                *u = Some(end);
            }
        }
        log!("nosave: event hold {part} let go, saves stay blocked {grace} s more");
    }
    Ok(())
}

/// Freeroam on: saves blocked with no deadline. Off: the guard stays up `grace` more seconds
/// (a save queued as the story programs come back is still refused), then drops unless held.
pub fn hold_for_freeroam(on: bool, grace: u64) -> Result<(), String> {
    if on {
        // the hold first: the tick must never see this guard without it
        HOLD_FREEROAM.store(true, Ordering::SeqCst);
        if let Err(e) = guard(0) {
            HOLD_FREEROAM.store(false, Ordering::SeqCst);
            return Err(e);
        }
    } else if HOLD_FREEROAM.swap(false, Ordering::SeqCst) {
        guard(grace)?;
    }
    Ok(())
}

/// Sets the "Block game saves" switch (settings load). Off just drops the hold; on puts the hooks
/// in. When they cannot go in the switch still stays on: it is what settings.txt keeps, and a
/// session without the hooks must not turn the saved default into "saves allowed".
pub fn set_hold(on: bool) {
    if on == HOLD.load(Ordering::SeqCst) {
        return;
    }
    if !on {
        let r = toggle_hold();
        crate::log!("nosave: hold from settings: {r}");
        return;
    }
    HOLD.store(true, Ordering::SeqCst);
    match guard(0) {
        Ok(()) => crate::log!("nosave: hold from settings: {}", status()),
        Err(e) => crate::log!("nosave: hold from settings: {e}; game saves are NOT blocked this session (the switch stays on in settings.txt)"),
    }
}

pub fn toggle_hold() -> String {
    let on = !HOLD.load(Ordering::SeqCst);
    if on {
        // the hold first: the tick must never see this guard without it
        HOLD.store(true, Ordering::SeqCst);
        if let Err(e) = guard(0) {
            HOLD.store(false, Ordering::SeqCst);
            return e;
        }
    } else {
        HOLD.store(false, Ordering::SeqCst);
        // now, not on the next tick: the answer below says whether saves are still blocked
        settle();
    }
    status()
}

/// Sets the "Block game saves" switch to `on` and says how things stand. Already so, it changes
/// nothing (`/nosave` used to toggle blindly: typed while saves were blocked, it allowed them).
/// On without the hooks is refused; a switch already on (from settings) then stays on, as set_hold.
pub fn set_switch(on: bool) -> String {
    if on {
        let was = HOLD.swap(true, Ordering::SeqCst);
        if let Err(e) = guard(0) {
            if !was {
                HOLD.store(false, Ordering::SeqCst);
            }
            return e;
        }
    } else if HOLD.swap(false, Ordering::SeqCst) {
        settle();
    }
    report()
}

/// The switch and whether saves are blocked right now (a timed guard or an event can block them
/// with the switch off).
pub fn report() -> String {
    format!("{}: {}; {}", crate::lang::tr("Block game saves"), if held() { crate::lang::tr("on") } else { crate::lang::tr("off") }, status())
}

pub const USAGE: &str = "usage: /nosave on|off|status";

/// `/nosave [on|off|status]` (words in lower case). Nothing or `status` only reports.
pub fn command(args: &[&str]) -> String {
    match args {
        [] => format!("{}\n{USAGE}", report()),
        ["status"] => report(),
        ["on" | "1"] => set_switch(true),
        ["off" | "0"] => set_switch(false),
        _ => USAGE.into(),
    }
}

pub fn status() -> String {
    let up = BLOCK.load(Ordering::Relaxed) != 0;
    format!(
        "{}: {} ({} {})",
        crate::lang::tr("Game saves"),
        if up { crate::lang::tr("blocked") } else { crate::lang::tr("allowed") },
        BLOCKED.load(Ordering::Relaxed),
        crate::lang::tr("blocked so far")
    )
}

/// Unload: the game's bytes back, then wait out any thread still in a stub.
pub fn remove() {
    let mut any = false;
    HOLD_EVENT.store(0, Ordering::SeqCst);
    FAKED.store(0, Ordering::SeqCst);
    for a in AT.iter().rev() {
        let site = a.swap(0, Ordering::SeqCst);
        if site != 0 {
            unsafe { crate::vmhook::store_code(site, EXPECT) };
            any = true;
        }
    }
    if any {
        std::thread::sleep(Duration::from_millis(200));
        log!("nosave: unhooked");
    }
    for s in &SITE {
        crate::vmhook::retire(s.load(Ordering::SeqCst));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hold_keeps_the_guard_wanted() {
        use super::want_block;
        use std::time::{Duration, Instant};
        let now = Instant::now();
        assert!(!want_block(false, None, now));
        assert!(want_block(false, Some(now + Duration::from_secs(5)), now), "a timed guard with time left");
        assert!(!want_block(false, Some(now), now), "its time is up");
        assert!(want_block(true, Some(now), now), "guard(0) with the hold set: the tick keeps it");
        assert!(want_block(true, None, now));
    }

    #[test]
    fn the_saved_switch_survives_a_session_without_the_hooks() {
        // no game here, so the hooks cannot go in: the switch from settings.txt still stays on
        // (settings.txt is written from it), and turning it off by hand answers at once
        super::set_hold(true);
        assert!(super::held());
        assert_eq!(super::BLOCK.load(std::sync::atomic::Ordering::SeqCst), 0);
        let said = super::toggle_hold();
        assert!(!super::held());
        assert!(said.contains(crate::lang::tr("allowed")), "{said}");
        // by hand, without the hooks: refused and left off
        let said = super::toggle_hold();
        assert!(!super::held(), "{said}");

        // `/nosave`: nothing, status and a stray word only answer; on and off set, never flip
        use super::command;
        let said = command(&[]);
        assert!(said.contains("usage: /nosave on|off|status") && !super::held(), "{said}");
        super::set_hold(true);
        for args in [&[][..], &["status"], &["bogus"], &["on"]] {
            let said = command(args);
            assert!(super::held(), "/nosave {args:?} turned the switch off: {said}");
        }
        assert!(command(&["off"]).contains(crate::lang::tr("allowed")));
        assert!(!super::held());
        let _ = command(&["off"]);
        assert!(!super::held(), "off twice stays off");
        // on without the hooks: refused, left off
        let said = command(&["on"]);
        assert!(!super::held() && said.contains(crate::lang::tr("not done: the save blocker could not be installed, so nothing was changed")), "{said}");
    }

    #[test]
    fn an_event_hold_needs_the_hooks_and_lets_go_cleanly() {
        use super::{EVENT_INSTANCE, EVENT_PROGRAMS, HOLD_EVENT, event_held, hold_for_event};
        use std::sync::atomic::Ordering;
        // no game here: the hooks cannot go in, so the hold is refused and not left on
        assert!(hold_for_event(EVENT_PROGRAMS, true, 0).is_err());
        assert!(!event_held(EVENT_PROGRAMS));
        // letting go of a hold that is not on does nothing, and never tries to put the hooks in
        assert!(hold_for_event(EVENT_PROGRAMS, false, 60).is_ok());
        // a hold on keeps the guard wanted with no deadline, and each part lets go of its own bit
        HOLD_EVENT.fetch_or(EVENT_INSTANCE | EVENT_PROGRAMS, Ordering::SeqCst);
        assert!(super::any_hold());
        assert!(hold_for_event(EVENT_INSTANCE, false, 0).is_ok());
        assert!(event_held(EVENT_PROGRAMS) && !event_held(EVENT_INSTANCE));
        assert!(hold_for_event(EVENT_PROGRAMS, false, 0).is_ok());
        assert!(!event_held(0xff));
        // unload clears them too
        HOLD_EVENT.store(EVENT_INSTANCE, Ordering::SeqCst);
        super::remove();
        assert!(!event_held(0xff));
    }

    #[test]
    fn stub_jump_skips_the_original_path() {
        let c = super::stub(0x1234);
        // jne at 13..15 jumps over 10 + 3 + 6 + 10 + 2 bytes to the blocked path (movabs rax at 33)
        assert_eq!(&c[13..15], &[0x75, 0x1f]);
        assert_eq!(&c[15 + 0x1f..15 + 0x21], &[0x48, 0xb8]);
        // the blocked path sets FAKED before answering
        let faked = (&super::FAKED as *const _ as u64).to_le_bytes();
        let tail = &c[15 + 0x1f..];
        let at = tail.windows(8).position(|w| w == faked).unwrap();
        assert_eq!(&tail[at + 8..at + 11], &[0xc6, 0x00, 0x01]);
        assert_eq!(*c.last().unwrap(), 0xc3);
    }

    #[test]
    fn status_stub_answers_success_when_faked() {
        for (_, _, answer) in super::STATUS {
            let c = super::status_stub(0x1234, answer);
            assert_eq!(&c[13..15], &[0x75, 0x12]);
            let f = &c[15 + 0x12..];
            assert_eq!(&f[..7], &[0x48, 0x8b, 0x41, 0x08, 0x48, 0xc7, 0x00]);
            assert_eq!(u32::from_le_bytes(f[7..11].try_into().unwrap()) as u64, answer);
            assert_eq!(f[11], 0xc3);
            assert_eq!(f.len(), 12);
        }
        assert_eq!(super::LAST_SAVE_OK.2, 1);
        assert_eq!(super::SAVE_IN_PROGRESS.2, 0);
    }
}
