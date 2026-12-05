//! A hotkey for the first person switch, so it can be flipped without opening the menu.
//!
//! Two values in `settings.txt` drive it:
//!
//! * `key_fp`  - keyboard virtual-key code, hex. `73` is F4 (the default), `0` turns it off.
//! * `pad_fp`  - gamepad button mask, hex. Every button in the mask has to be held at the
//!               same time, so a combination is just the bits added together. `0` turns it off.
//!
//! The mask uses the XInput button bits plus two bits of our own for the triggers:
//!
//! ```text
//! 0001 dpad up      0002 dpad down    0004 dpad left    0008 dpad right
//! 0010 start        0020 back         0040 L3           0080 R3
//! 0100 LB           0200 RB           1000 A            2000 B
//! 4000 X            8000 Y            10000 LT          20000 RT
//! ```
//!
//! So `LB+RB` is `300` (the default), `LT+RT` is `30000`, `LB+A` is `1100`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};

pub static KEY_FP: AtomicU16 = AtomicU16::new(0x73);
pub static PAD_FP: AtomicU32 = AtomicU32::new(PAD_LB | PAD_RB);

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

/// A trigger counts as pressed past this point, so resting a finger on it does nothing.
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

/// `XInputGetState` from whichever XInput the machine has, or `None` when there is none.
/// Loaded by hand so the mod still starts on a box without a controller stack.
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
                return Some(unsafe { std::mem::transmute::<_, GetState>(p) });
            }
        }
        None
    })
}

fn pad_held(mask: u32) -> bool {
    if mask == 0 {
        return false;
    }
    let Some(get) = xinput() else { return false };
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
        if down & mask == mask {
            return true;
        }
    }
    false
}

/// True while the keyboard key or the gamepad combination is held.
pub fn down() -> bool {
    let key = KEY_FP.load(Ordering::Relaxed);
    if key != 0 && crate::pressed(key) {
        return true;
    }
    pad_held(PAD_FP.load(Ordering::Relaxed))
}
