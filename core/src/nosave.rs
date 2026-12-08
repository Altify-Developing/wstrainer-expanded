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
//! Mission skips and unlocks call `guard(secs)` first and refuse to run if the hooks are not in.
//! A request queued before the guard went up is not undone.

use crate::log;
use crate::mem::read;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};

const REQUEST_AUTO_SAVE: (u64, u64) = (0x0446_0FB0, 0x8476_0FFB_BA83_E5AF);
const REQUEST_SAVE: (u64, u64) = (0x0446_1180, 0xC558_FB94_2845_F764);
const SITES: [(u64, u64); 2] = [REQUEST_AUTO_SAVE, REQUEST_SAVE];
/// push rsi; push rdi; sub rsp, 0x28; cmp dword [rcx+0x10], ... (first 8 bytes of both handlers)
const EXPECT: u64 = u64::from_le_bytes([0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79]);
/// The handler's error path stores its own hash with `movabs rcx, hash` at +0x3e: checked so a
/// different build never gets a hook on some other command with the same prologue.
const HASH_AT: u64 = 0x40;

static BLOCK: AtomicU8 = AtomicU8::new(0);
static BLOCKED: AtomicU64 = AtomicU64::new(0);
static AT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static SITE: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// The menu's "Block game saves" switch: the guard stays up with no deadline.
static HOLD: AtomicBool = AtomicBool::new(false);
static UNTIL: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

fn stub(back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend((&BLOCK as *const AtomicU8 as u64).to_le_bytes());
    c.extend([0x80, 0x38, 0x00]); // cmp byte [rax], 0
    c.extend([0x75, 0x12]); // jne blocked
    c.extend([0x56, 0x57, 0x48, 0x83, 0xec, 0x28]); // the 6 bytes the jump replaced
    c.extend([0x48, 0xb8]);
    c.extend(back.to_le_bytes());
    c.extend([0xff, 0xe0]); // jmp rax
    // blocked:
    c.extend([0x48, 0xb8]);
    c.extend((&BLOCKED as *const AtomicU64 as u64).to_le_bytes());
    c.extend([0xf0, 0x48, 0xff, 0x00]); // lock inc qword [rax]
    c.extend([0x48, 0x8b, 0x41, 0x08]); // mov rax, [rcx+8] (the result cell)
    c.extend([0x48, 0xc7, 0x00, 0x01, 0x00, 0x00, 0x00]); // mov qword [rax], 1
    c.push(0xc3);
    c
}

/// Puts both hooks in (once). False if either could not go in: callers then refuse to act.
pub fn install() -> bool {
    if AT.iter().all(|a| a.load(Ordering::SeqCst) != 0) {
        return true;
    }
    let base = crate::scriptthread::game_base();
    if base == 0 {
        return false;
    }
    for (k, &(rva, hash)) in SITES.iter().enumerate() {
        if AT[k].load(Ordering::SeqCst) != 0 {
            continue;
        }
        let site = base + rva;
        if read::<u64>(site + HASH_AT) != Some(hash) {
            log!("nosave: {rva:#x} is not the save command this build expects; not hooking");
            return false;
        }
        if !crate::vmhook::patch_with(site, EXPECT, |_, back| stub(back), 1) {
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
    if BLOCK.load(Ordering::Relaxed) == 0 || HOLD.load(Ordering::Relaxed) {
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
    for a in &AT {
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
        // jne at 13..15 jumps over 6 + 10 + 2 bytes to the blocked path (movabs rax at 33)
        assert_eq!(&c[13..15], &[0x75, 0x12]);
        assert_eq!(&c[15 + 0x12..15 + 0x14], &[0x48, 0xb8]);
        assert_eq!(*c.last().unwrap(), 0xc3);
    }
}
