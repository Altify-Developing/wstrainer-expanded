// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

#![allow(dead_code)]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};

pub static KEY_FP: AtomicU16 = AtomicU16::new(0x74);
pub static PAD_FP: AtomicU32 = AtomicU32::new(0);
pub static PAD_ACT: AtomicU32 = AtomicU32::new(0);

pub const PAD_CHOICES: [(u32, &str, &str); 6] = [
    (0, "Off", ""),
    (PAD_LB | PAD_DPAD_DOWN, "LB", "D-pad down"),
    (PAD_RB | PAD_DPAD_DOWN, "RB", "D-pad down"),
    (PAD_L3 | PAD_DPAD_DOWN, "L3", "D-pad down"),
    (PAD_R3 | PAD_DPAD_DOWN, "R3", "D-pad down"),
    (PAD_LB | PAD_RB, "LB", "RB"),
];

fn choice(m: &AtomicU32) -> usize {
    let m = m.load(Ordering::Relaxed);
    PAD_CHOICES.iter().position(|c| c.0 == m).unwrap_or(0)
}

pub fn pad_choice() -> usize {
    choice(&PAD_FP)
}

pub fn act_choice() -> usize {
    choice(&PAD_ACT)
}

fn step(m: &AtomicU32, other: &AtomicU32, fwd: bool) -> String {
    let n = PAD_CHOICES.len();
    let mut k = choice(m);
    loop {
        k = (k + if fwd { 1 } else { n - 1 }) % n;
        if k == 0 || PAD_CHOICES[k].0 != other.load(Ordering::Relaxed) {
            break;
        }
    }
    m.store(PAD_CHOICES[k].0, Ordering::Relaxed);
    pad_label(k)
}

pub fn step_pad(fwd: bool) -> String {
    step(&PAD_FP, &PAD_ACT, fwd)
}

pub fn step_act(fwd: bool) -> String {
    step(&PAD_ACT, &PAD_FP, fwd)
}

pub fn act_down() -> bool {
    !crate::padmenu::active() && pad_held(PAD_ACT.load(Ordering::Relaxed))
}

pub fn pad_label(k: usize) -> String {
    let (_, a, b) = PAD_CHOICES[k];
    if b.is_empty() { crate::lang::tr(a).to_string() } else { format!("{a} + {}", crate::lang::tr(b)) }
}

pub const PAD_DPAD_UP: u32 = 0x0001;
pub const PAD_DPAD_DOWN: u32 = 0x0002;
pub const PAD_DPAD_LEFT: u32 = 0x0004;
pub const PAD_DPAD_RIGHT: u32 = 0x0008;
pub const PAD_START: u32 = 0x0010;
pub const PAD_BACK: u32 = 0x0020;
pub const PAD_L3: u32 = 0x0040;
pub const PAD_R3: u32 = 0x0080;
pub const PAD_LB: u32 = 0x0100;
pub const PAD_RB: u32 = 0x0200;
pub const PAD_A: u32 = 0x1000;
pub const PAD_B: u32 = 0x2000;
pub const PAD_X: u32 = 0x4000;
pub const PAD_Y: u32 = 0x8000;
pub const PAD_LT: u32 = 0x1_0000;
pub const PAD_RT: u32 = 0x2_0000;

const TRIGGER_ON: u8 = 60;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Gamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct State {
    packet: u32,
    gamepad: Gamepad,
}

type GetState = unsafe extern "system" fn(u32, *mut State) -> u32;

fn xinput() -> Option<GetState> {
    static FOUND: OnceLock<Option<GetState>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        for dll in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
            let name: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
            let lib = unsafe { LoadLibraryW(name.as_ptr()) };
            if lib.is_null() {
                continue;
            }
            let proc = unsafe { GetProcAddress(lib, c"XInputGetState".as_ptr() as *const u8) };
            if let Some(p) = proc {
                return Some(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(p) });
            }
        }
        None
    })
}

fn pad_held(mask: u32) -> bool {
    mask != 0 && pad_buttons() & mask == mask
}

pub fn pad_buttons() -> u32 {
    let Some(get) = xinput() else { return 0 };
    let mut all = 0;
    for slot in 0..4 {
        let mut st = State::default();
        if unsafe { get(slot, &mut st) } != 0 {
            continue;
        }
        let mut down = u32::from(st.gamepad.buttons);
        if st.gamepad.left_trigger > TRIGGER_ON {
            down |= PAD_LT;
        }
        if st.gamepad.right_trigger > TRIGGER_ON {
            down |= PAD_RT;
        }
        all |= down;
    }
    all
}

pub fn pad_axes() -> (f32, f32, f32, f32) {
    let Some(get) = xinput() else { return (0.0, 0.0, 0.0, 0.0) };
    let mut st = State::default();
    if (0..4).all(|slot| unsafe { get(slot, &mut st) } != 0) {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let axis = |v: i16| if v.unsigned_abs() < 7849 { 0.0 } else { f32::from(v) / 32767.0 };
    let g = &st.gamepad;
    (axis(g.thumb_lx), axis(g.thumb_ly), f32::from(g.left_trigger) / 255.0, f32::from(g.right_trigger) / 255.0)
}

pub fn down() -> Option<&'static str> {
    let key = KEY_FP.load(Ordering::Relaxed);
    if key != 0 && !crate::menu::is_open() && crate::pressed(key) {
        return Some("key");
    }
    (!crate::padmenu::active() && pad_held(PAD_FP.load(Ordering::Relaxed))).then_some("controller")
}
