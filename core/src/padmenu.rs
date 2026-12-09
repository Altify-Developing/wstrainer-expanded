// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::hotkey::{PAD_A, PAD_B, PAD_DPAD_DOWN, PAD_DPAD_LEFT, PAD_DPAD_RIGHT, PAD_DPAD_UP, PAD_RB, PAD_Y};
use crate::locate::Game;
use crate::log;
use crate::mem::read;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const WRITE_BUTTON: u64 = 0x0439_eeb0;
const WRITE_TRIGGER: u64 = 0x0439_eef0;
const WRITE_LEFT_STICK: u64 = 0x001f_ec90;

#[derive(Clone, Copy)]
enum Kind {
    Button,
    Trigger,
    Stick,
}

const SITES: [(u64, u64, Kind); 17] = [
    (0x007a_4339, WRITE_BUTTON, Kind::Button),
    (0x007a_4350, WRITE_BUTTON, Kind::Button),
    (0x007a_4364, WRITE_BUTTON, Kind::Button),
    (0x007a_4378, WRITE_BUTTON, Kind::Button),
    (0x007a_438c, WRITE_BUTTON, Kind::Button),
    (0x007a_43a0, WRITE_BUTTON, Kind::Button),
    (0x007a_43b4, WRITE_BUTTON, Kind::Button),
    (0x007a_43cb, WRITE_BUTTON, Kind::Button),
    (0x007a_43e2, WRITE_BUTTON, Kind::Button),
    (0x007a_43f6, WRITE_BUTTON, Kind::Button),
    (0x007a_440a, WRITE_BUTTON, Kind::Button),
    (0x007a_4421, WRITE_BUTTON, Kind::Button),
    (0x007a_4438, WRITE_BUTTON, Kind::Button),
    (0x007a_444e, WRITE_BUTTON, Kind::Button),
    (0x007a_4494, WRITE_TRIGGER, Kind::Trigger),
    (0x007a_44dd, WRITE_TRIGGER, Kind::Trigger),
    (0x007a_4671, WRITE_LEFT_STICK, Kind::Stick),
];

const CLOCK: u64 = 0x7ffe_0008;
const SECOND: u64 = 10_000_000;
const STUB: u64 = 0x40;
const FIRST: u64 = 0x40;
static PAGE: AtomicU64 = AtomicU64::new(0);
static BASE: AtomicU64 = AtomicU64::new(0);
static ENGAGED: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

fn clock() -> u64 {
    unsafe { std::ptr::read_volatile(CLOCK as *const u64) }
}

fn stub(kind: Kind, at: u64, deadline: u64, to: u64) -> Vec<u8> {
    let mut c: Vec<u8> = vec![0x48, 0xa1];
    c.extend(CLOCK.to_le_bytes());
    c.extend([0x48, 0x3b, 0x05]);
    let next = at + c.len() as u64 + 4;
    c.extend(((deadline as i64 - next as i64) as i32).to_le_bytes());
    match kind {
        Kind::Button => c.extend([0x73, 0x03, 0x45, 0x31, 0xc0]),
        Kind::Trigger => c.extend([0x73, 0x04, 0xc5, 0xe8, 0x57, 0xd2]),
        Kind::Stick => c.extend([0x73, 0x08, 0xc5, 0xf0, 0x57, 0xc9, 0xc5, 0xe8, 0x57, 0xd2]),
    }
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(to.to_le_bytes());
    c
}

fn call_target(site: u64) -> Option<u64> {
    (read::<u8>(site)? == 0xe8).then(|| (site + 5).wrapping_add(read::<i32>(site + 1).unwrap_or(0) as i64 as u64))
}

fn set_call(site: u64, to: u64) -> bool {
    let Ok(rel) = i32::try_from(to as i64 - (site as i64 + 5)) else { return false };
    let mut old = 0;
    unsafe {
        if VirtualProtect((site + 1) as *const _, 4, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        std::ptr::write_unaligned((site + 1) as *mut i32, rel);
        VirtualProtect((site + 1) as *const _, 4, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), (site + 1) as *const _, 4);
    }
    true
}

fn push_deadline() {
    let page = PAGE.load(Ordering::Relaxed);
    if page != 0 {
        unsafe { std::ptr::write_volatile(page as *mut u64, clock() + 3 * SECOND) };
    }
}

fn engage() {
    if ENGAGED.load(Ordering::Relaxed) {
        return push_deadline();
    }
    let base = BASE.load(Ordering::Relaxed);
    if base == 0 || FAILED.load(Ordering::Relaxed) {
        return;
    }
    if let Some((s, _, _)) = SITES.iter().find(|(s, f, _)| call_target(base + s) != Some(base + f)) {
        FAILED.store(true, Ordering::Relaxed);
        return log!("pad: the game's pad update at {s:#x} is not as expected; the game keeps the controller while the menu is open");
    }
    let mut page = PAGE.load(Ordering::Relaxed);
    if page == 0 {
        let Some(p) = crate::vmhook::alloc_near(base + SITES[0].0) else {
            FAILED.store(true, Ordering::Relaxed);
            return log!("pad: no memory near the game's code for the input gate");
        };
        for (i, (_, f, kind)) in SITES.iter().enumerate() {
            let at = p + FIRST + i as u64 * STUB;
            let c = stub(*kind, at, p, base + f);
            unsafe { std::ptr::copy_nonoverlapping(c.as_ptr(), at as *mut u8, c.len()) };
        }
        PAGE.store(p, Ordering::Relaxed);
        page = p;
    }
    push_deadline();
    for (i, (s, _, _)) in SITES.iter().enumerate() {
        set_call(base + s, page + FIRST + i as u64 * STUB);
    }
    ENGAGED.store(true, Ordering::Relaxed);
}

fn release() {
    if !ENGAGED.swap(false, Ordering::Relaxed) {
        return;
    }
    let (base, page) = (BASE.load(Ordering::Relaxed), PAGE.load(Ordering::Relaxed));
    unsafe { std::ptr::write_volatile(page as *mut u64, 0) };
    for (i, (s, f, _)) in SITES.iter().enumerate() {
        if call_target(base + s) == Some(page + FIRST + i as u64 * STUB) {
            set_call(base + s, base + f);
        }
    }
}

const DISABLE_CONTROL_ACTION: u64 = 0xf863_0943_0166_4992;

const BLOCKED: [&str; 16] = [
    "INPUT_FRONTEND_UP", "INPUT_FRONTEND_DOWN", "INPUT_FRONTEND_LEFT", "INPUT_FRONTEND_RIGHT",
    "INPUT_FRONTEND_ACCEPT", "INPUT_FRONTEND_CANCEL", "INPUT_FRONTEND_LB", "INPUT_FRONTEND_RB",
    "INPUT_SCRIPT_PAD_UP", "INPUT_SCRIPT_PAD_DOWN", "INPUT_SCRIPT_PAD_LEFT", "INPUT_SCRIPT_PAD_RIGHT",
    "INPUT_SCRIPT_RDOWN", "INPUT_SCRIPT_RRIGHT", "INPUT_PHONE", "INPUT_JUMP",
];

pub fn frame() {
    if !active() {
        return;
    }
    for name in BLOCKED {
        crate::scriptthread::native(DISABLE_CONTROL_ACTION, &[0, u64::from(crate::garage::joaat(name)), 1]);
    }
}

pub fn start(g: &Game) {
    BASE.store(g.base, Ordering::Relaxed);
    *THREAD.lock().unwrap() = Some(std::thread::spawn(run));
}

pub fn stop() {
    if let Some(t) = THREAD.lock().unwrap().take() {
        let _ = t.join();
    }
    ACTIVE.store(false, Ordering::Relaxed);
    release();
    // the stubs only jump on into the game, so once no call site leads to the page a thread
    // can be in it for a few instructions at most; it is freed at the end of the unload
    let (base, page) = (BASE.load(Ordering::Relaxed), PAGE.load(Ordering::Relaxed));
    if page != 0 && SITES.iter().all(|(s, _, _)| call_target(base + s).is_none_or(|t| !(page..page + 0x1000).contains(&t))) {
        crate::vmhook::retire(base + SITES[0].0);
    }
}

const DELAY: Duration = Duration::from_millis(300);
const REPEAT: Duration = Duration::from_millis(100);
const GRACE: Duration = Duration::from_secs(1);

fn run() {
    let (mut prev, mut repeat_at, mut grace_until) = (0u32, Instant::now(), Instant::now());
    let mut stale = 0u32;
    while crate::nap(Duration::from_millis(15)) {
        let held = crate::hotkey::pad_buttons();
        let down = held & !prev;
        prev = held;
        stale &= held;
        let now = Instant::now();
        let open = crate::menu::is_open();
        if held & PAD_RB != 0 && down & PAD_DPAD_LEFT != 0 {
            if open && active() {
                crate::menu::remote("close");
                log!("pad: RB + D-pad left closes the menu");
            } else {
                if !open {
                    crate::menu::remote("open");
                }
                ACTIVE.store(true, Ordering::Relaxed);
                log!("pad: RB + D-pad left: the controller drives the menu");
            }
            grace_until = now + GRACE;
            stale = held;
            continue;
        }
        if active() && !open {
            ACTIVE.store(false, Ordering::Relaxed);
            grace_until = now + GRACE;
        }
        if !active() {
            if ENGAGED.load(Ordering::Relaxed) && (now >= grace_until || held == 0) {
                release();
            } else if ENGAGED.load(Ordering::Relaxed) {
                push_deadline();
            }
            continue;
        }
        engage();
        let (held, down) = (held & !stale, down & !stale);
        let dirs = [(PAD_DPAD_UP, "up"), (PAD_DPAD_DOWN, "down"), (PAD_DPAD_LEFT, "left"), (PAD_DPAD_RIGHT, "right")];
        if let Some(&(_, k)) = dirs.iter().find(|d| down & d.0 != 0) {
            crate::menu::remote(k);
            repeat_at = now + DELAY;
        } else if let Some(&(_, k)) = dirs.iter().find(|d| held & d.0 != 0)
            && now >= repeat_at
        {
            crate::menu::remote(k);
            repeat_at = now + REPEAT;
        }
        for (bit, k) in [(PAD_A, if crate::menu::on_number() { "run" } else { "enter" }), (PAD_Y, "tab")] {
            if down & bit != 0 {
                crate::menu::remote(k);
            }
        }
        if down & PAD_B != 0 {
            crate::menu::pad_back();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stubs_fit() {
        for kind in [super::Kind::Button, super::Kind::Trigger, super::Kind::Stick] {
            let c = super::stub(kind, 0x1000_0040, 0x1000_0000, 0x1400_0000);
            assert!(c.len() as u64 <= super::STUB);
            assert_eq!(&c[..2], &[0x48, 0xa1]);
            assert_eq!(&c[c.len() - 14..c.len() - 8], &[0xff, 0x25, 0, 0, 0, 0]);
        }
    }
}
