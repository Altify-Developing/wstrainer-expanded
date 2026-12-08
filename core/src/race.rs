// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Vehicles > Race: accept any car.
//!
//! The race menu's vehicle list is built by a script program; one function of it packs each car's
//! flags, and bit 2 ("accepted") is set only when the car's rating tier passes. The flag is
//! pushed from that function's third parameter twice: once in the "rental only" early return and
//! once before `flags |= 2`. Both pushes are swapped for a constant 1 while the toggle is on, and
//! put back when it is off. The program is found by a byte signature in memory (the loaded code is the file's stored, still enciphered words), rechecked while on
//! because the program is loaded with the race menu.

use crate::log;
use crate::vmhook::store_code;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_READONLY, PAGE_READWRITE, VirtualQuery,
};

/// The menu row (outside the toggle and body-size ranges).
pub const ID: usize = 700;

pub static ON: AtomicBool = AtomicBool::new(false);
static SCANNING: AtomicBool = AtomicBool::new(false);

/// Code words: the stored word of opcode `o` is `o * 0x843d`.
const fn word(op: u16) -> [u8; 2] {
    op.wrapping_mul(0x843d).to_le_bytes()
}
const PUSH_PARAM_2: [u8; 2] = word(4);
const PUSH_1: [u8; 2] = word(34);

/// `push_local_0, push_1, or_i32, store_local_0, push_param_2, brz_short ?, push_local_0, push_2, or_i32, store_local_0`
const SIG: [Option<u8>; 21] = {
    let ops = [13u16, 34, 290, 24, 4, 160];
    let tail = [13u16, 35, 290, 24];
    let mut s = [None; 21];
    let mut k = 0;
    while k < 6 {
        let w = word(ops[k]);
        s[2 * k] = Some(w[0]);
        s[2 * k + 1] = Some(w[1]);
        k += 1;
    }
    let mut k = 0;
    while k < 4 {
        let w = word(tail[k]);
        s[13 + 2 * k] = Some(w[0]);
        s[13 + 2 * k + 1] = Some(w[1]);
        k += 1;
    }
    s
};
/// Where the signature starts, and the two pushes, as offsets from the signature.
const AT_FLAG: u64 = 8;
const AT_RENTAL: u64 = 8u64.wrapping_sub(0xdb69 - 0xdab7);

struct State {
    sites: Vec<u64>,
    last: Option<Instant>,
}
static S: Mutex<State> = Mutex::new(State { sites: Vec::new(), last: None });
/// The memory scan thread (tick); joined in remove so it never runs past the DLL's unload.
static SCAN: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// stress.rs: how many places are patched now.
pub fn sites() -> usize {
    S.lock().map_or(0, |s| s.sites.len())
}

fn set2(at: u64, from: [u8; 2], to: [u8; 2]) -> bool {
    let Some(mut b) = crate::mem::read::<[u8; 8]>(at) else { return false };
    if b[..2] != from {
        return b[..2] == to;
    }
    b[..2].copy_from_slice(&to);
    unsafe { store_code(at, u64::from_le_bytes(b)) }
}

fn find() -> Vec<u64> {
    let mut out = Vec::new();
    let mut at = 0x1_0000u64;
    while at < 0x7fff_ffff_0000 && ON.load(Ordering::Relaxed) && !crate::stopping() {
        let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { VirtualQuery(at as *const _, &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        let (base, size) = (m.BaseAddress as u64, m.RegionSize as u64);
        if m.State == MEM_COMMIT && (m.Type == MEM_PRIVATE || m.Type == MEM_MAPPED) && (m.Protect == PAGE_READWRITE || m.Protect == PAGE_READONLY) && size <= 0x1000_0000 {
            if let Some(buf) = crate::mem::read_bytes(base, size as usize) {
                let lead = word(13);
                for i in 0..buf.len().saturating_sub(SIG.len()) {
                    if buf[i] == lead[0] && buf[i + 1] == lead[1] && SIG.iter().zip(&buf[i..]).all(|(s, b)| s.is_none_or(|s| s == *b)) {
                        out.push(base + i as u64);
                    }
                }
            }
        }
        at = base + size.max(0x1000);
    }
    out
}

fn sig_matches(sig: u64) -> bool {
    crate::mem::read_bytes(sig, SIG.len()).is_some_and(|w| {
        SIG.iter().zip(&w).enumerate().all(|(k, (s, b))| k == AT_FLAG as usize || k == AT_FLAG as usize + 1 || s.is_none_or(|s| s == *b))
    })
}

/// Called from the menu tick: keeps the patch on the loaded program while the toggle is on.
pub fn tick() {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mut s = S.lock().unwrap();
    s.sites.retain(|&sig| sig_matches(sig) && crate::mem::read::<[u8; 2]>(sig + AT_FLAG) == Some(PUSH_1));
    if !s.sites.is_empty() || s.last.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
        return;
    }
    if SCANNING.swap(true, Ordering::SeqCst) {
        return;
    }
    s.last = Some(Instant::now());
    drop(s);
    let h = std::thread::spawn(|| {
        let found = find();
        SCANNING.store(false, Ordering::SeqCst);
        let mut s = S.lock().unwrap();
        for sig in found {
            if !ON.load(Ordering::Relaxed) || s.sites.contains(&sig) {
                continue;
            }
            let rental = sig.wrapping_add(AT_RENTAL);
            let ok = crate::mem::read::<[u8; 2]>(rental) == Some(PUSH_PARAM_2) && set2(rental, PUSH_PARAM_2, PUSH_1) && set2(sig + AT_FLAG, PUSH_PARAM_2, PUSH_1);
            log!("race: accept any car at {sig:#x}: {ok}");
            if ok {
                s.sites.push(sig);
            }
        }
    });
    // the previous scan has ended (SCANNING was false): join it so no handle piles up
    if let Some(old) = SCAN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(h) {
        let _ = old.join();
    }
}

fn revert() {
    let mut s = S.lock().unwrap();
    for sig in s.sites.drain(..) {
        if sig_matches(sig) {
            set2(sig + AT_FLAG, PUSH_1, PUSH_PARAM_2);
            set2(sig.wrapping_add(AT_RENTAL), PUSH_1, PUSH_PARAM_2);
        }
    }
    s.last = None;
}

pub fn toggle() -> bool {
    let on = !ON.load(Ordering::Relaxed);
    ON.store(on, Ordering::Relaxed);
    if on { tick() } else { revert() }
    on
}

pub fn label() -> String {
    format!("{}: {}", crate::lang::tr("Race: accept any car"), if ON.load(Ordering::Relaxed) { "on" } else { "off" })
}


pub fn remove() {
    ON.store(false, Ordering::Relaxed);
    // a scan still running would patch and touch memory after the DLL is gone: let it end first
    let scan = SCAN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    if let Some(t) = scan {
        let _ = t.join();
    }
    revert();
}
