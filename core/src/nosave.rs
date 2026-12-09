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

/// Main tick: drops the guard once its time is up (unless held by the menu switch).
pub fn tick() {
    let n = BLOCKED.load(Ordering::Relaxed);
    if LOGGED.swap(n, Ordering::Relaxed) != n {
        log!("nosave: blocked save, reported success ({n} so far)");
    }
    if BLOCK.load(Ordering::Relaxed) == 0 || HOLD.load(Ordering::Relaxed) || HOLD_FREEROAM.load(Ordering::Relaxed) {
        return;
    }
    let mut u = UNTIL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if u.is_none_or(|t| Instant::now() >= t) {
        *u = None;
        BLOCK.store(0, Ordering::SeqCst);
        log!("nosave: guard down ({} save requests blocked so far)", BLOCKED.load(Ordering::Relaxed));
    }
}

pub fn held() -> bool {
    HOLD.load(Ordering::Relaxed)
}

/// Freeroam on: saves blocked with no deadline. Off: the guard stays up `grace` more seconds
/// (a save queued as the story programs come back is still refused), then drops unless held.
pub fn hold_for_freeroam(on: bool, grace: u64) -> Result<(), String> {
    if on {
        guard(0)?;
        HOLD_FREEROAM.store(true, Ordering::SeqCst);
    } else if HOLD_FREEROAM.swap(false, Ordering::SeqCst) {
        guard(grace)?;
    }
    Ok(())
}

/// Sets the "Block game saves" switch (settings load). Off just drops the hold; on puts the hooks in.
pub fn set_hold(on: bool) {
    if on != HOLD.load(Ordering::Relaxed) {
        let r = toggle_hold();
        crate::log!("nosave: hold from settings: {r}");
    }
}

pub fn toggle_hold() -> String {
    let on = !HOLD.load(Ordering::Relaxed);
    if on {
        if let Err(e) = guard(0) {
            return e;
        }
    }
    HOLD.store(on, Ordering::Relaxed);
    status()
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
