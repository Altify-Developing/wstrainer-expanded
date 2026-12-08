// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//
// The host program's own switches, through functions a patched larp exports (larp_set_option,
// larp_mnk_enabled). A larp without them leaves these rows saying so.

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

type SetOption = unsafe extern "C" fn(*const u8, *const u8) -> i32;
type MnkEnabled = unsafe extern "C" fn() -> i32;

fn export(name: &std::ffi::CStr) -> Option<usize> {
    let exe = unsafe { GetModuleHandleW(std::ptr::null()) };
    if exe.is_null() {
        return None;
    }
    unsafe { GetProcAddress(exe, name.as_ptr().cast()) }.map(|f| f as usize)
}

/// Mouse and keyboard on (Some(true)), off, or None when the host cannot say.
pub fn mnk() -> Option<bool> {
    let f: MnkEnabled = unsafe { std::mem::transmute(export(c"larp_mnk_enabled")?) };
    Some(unsafe { f() } != 0)
}

type LoadBindings = unsafe extern "C" fn(*const u8) -> i32;

static LAYOUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(6);

fn load_layout(v: u8) -> bool {
    let Some(f) = export(c"larp_load_bindings") else { return false };
    let Some(root) = crate::log::beside("x").and_then(|p| p.parent()?.parent()?.parent().map(|r| r.to_path_buf())) else { return false };
    let path = root.join(format!("bindings-gta{v}.ini"));
    let Ok(c) = std::ffi::CString::new(path.to_string_lossy().as_bytes()) else { return false };
    let f: LoadBindings = unsafe { std::mem::transmute(f) };
    let ok = unsafe { f(c.as_ptr().cast()) } != 0;
    if ok {
        LAYOUT.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    ok
}

pub fn mnk_label() -> String {
    match mnk() {
        Some(true) => format!("Mouse & keyboard: on, GTA {} keys", LAYOUT.load(std::sync::atomic::Ordering::Relaxed)),
        Some(false) => "Mouse & keyboard: off (controller)".into(),
        None => "Mouse & keyboard: needs the patched larp".into(),
    }
}

/// Off -> on with GTA 6 keys -> on with GTA 5 keys -> off. Turning it on asks which layout.
pub fn toggle_mnk() -> String {
    let Some(on) = mnk() else { return "this larp has no switch for mods (needs the patched larp)".into() };
    if on && LAYOUT.load(std::sync::atomic::Ordering::Relaxed) == 6 {
        return if load_layout(5) { "GTA 5 keys: Tab weapon wheel, Ctrl crouch".into() } else { "bindings-gta5.ini not loaded".into() };
    }
    let msg = set_mnk(!on);
    if !on {
        load_layout(6);
        crate::menu::offer_prompt("Keyboard: F6 for GTA 5 keys (now GTA 6)", SWITCH_ACTION, std::time::Duration::from_secs(15));
    }
    msg
}

/// Prompt action: switch the keyboard layout between GTA 6 and GTA 5.
pub const SWITCH_ACTION: usize = 9002;

pub fn switch_layout() -> String {
    let to = if LAYOUT.load(std::sync::atomic::Ordering::Relaxed) == 5 { 6 } else { 5 };
    if load_layout(to) { format!("GTA {to} keys") } else { format!("bindings-gta{to}.ini not loaded") }
}

fn set_mnk(turn_on: bool) -> String {
    let Some(f) = export(c"larp_set_option") else { return "this larp has no switch for mods".into() };
    let f: SetOption = unsafe { std::mem::transmute(f) };
    let value: &std::ffi::CStr = if turn_on { c"on" } else { c"off" };
    if unsafe { f(c"darner_mouse".as_ptr().cast(), value.as_ptr().cast()) } == 0 {
        return "the host refused the switch".into();
    }
    crate::log!("larp: mouse and keyboard {}", if turn_on { "on" } else { "off" });
    if turn_on { "Mouse & keyboard on".into() } else { "Controller: PlayStation buttons".into() }
}
