// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//
// The host program's own switches, through functions a patched larp exports (larp_set_option_temp
// or, on older larps, larp_set_option; larp_mnk_enabled). A larp without them leaves these rows saying so.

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

/// Holds pad buttons (A = 0x4, B = 0x8, Menu = 0x1, ...) for `ms` ms through the host's
/// `larp_inject_buttons`; false when the host has no such export.
pub fn press(mask: u32, ms: u32) -> bool {
    let Some(f) = export(c"larp_inject_buttons") else { return false };
    let f: unsafe extern "C" fn(u32, u32) = unsafe { std::mem::transmute(f) };
    unsafe { f(mask, ms) };
    true
}

/// Mouse and keyboard on (Some(true)), off, or None when the host cannot say.
pub fn mnk() -> Option<bool> {
    let f: MnkEnabled = unsafe { std::mem::transmute(export(c"larp_mnk_enabled")?) };
    Some(unsafe { f() } != 0)
}

type LoadBindings = unsafe extern "C" fn(*const u8) -> i32;

/// The keyboard layout larp has (5 or 6); 0 = not asked yet. After a hot-reload this is read back
/// from larp (`larp_bindings_path`, the file it last loaded) instead of assumed.
static LAYOUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

type BindingsPath = unsafe extern "C" fn(*mut u8, u32) -> u32;

fn layout() -> u8 {
    use std::sync::atomic::Ordering::Relaxed;
    let v = LAYOUT.load(Relaxed);
    if v != 0 {
        return v;
    }
    let v = export(c"larp_bindings_path")
        .map(|f| {
            let f: BindingsPath = unsafe { std::mem::transmute(f) };
            let mut buf = [0u8; 1024];
            let n = unsafe { f(buf.as_mut_ptr(), buf.len() as u32) } as usize;
            let path = String::from_utf8_lossy(&buf[..n.min(buf.len() - 1)]).to_ascii_lowercase();
            if path.ends_with("bindings-gta5.ini") { 5 } else { 6 }
        })
        .unwrap_or(6);
    LAYOUT.store(v, Relaxed);
    v
}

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
        Some(true) => format!("Mouse & keyboard: on, GTA {} keys", layout()),
        Some(false) => "Mouse & keyboard: off (controller)".into(),
        None => "Mouse & keyboard: needs the patched larp".into(),
    }
}

/// Off -> on with GTA 6 keys -> on with GTA 5 keys -> off. Turning it on asks which layout.
pub fn toggle_mnk() -> String {
    let Some(on) = mnk() else { return "this larp has no switch for mods (needs the patched larp)".into() };
    if on && layout() == 6 {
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
    let to = if layout() == 5 { 6 } else { 5 };
    if load_layout(to) { format!("GTA {to} keys") } else { format!("bindings-gta{to}.ini not loaded") }
}

/// Which larp export sets an option: `larp_set_option_temp` (newer larp: this run only, the
/// settings file keeps its value) when the exe has it, else `larp_set_option` (older larp:
/// written to the settings file). The bool is true for the run-only one.
fn option_setter(temp: Option<usize>, lasting: Option<usize>) -> Option<(usize, bool)> {
    temp.map(|f| (f, true)).or(lasting.map(|f| (f, false)))
}

fn set_mnk(turn_on: bool) -> String {
    // resolved on every switch: the host exe can be an older or newer larp
    let Some((f, this_run)) = option_setter(export(c"larp_set_option_temp"), export(c"larp_set_option")) else { return "this larp has no switch for mods".into() };
    let f: SetOption = unsafe { std::mem::transmute(f) };
    let value: &std::ffi::CStr = if turn_on { c"on" } else { c"off" };
    if unsafe { f(c"darner_mouse".as_ptr().cast(), value.as_ptr().cast()) } == 0 {
        crate::log!("larp: {} refused darner_mouse {}", if this_run { "larp_set_option_temp" } else { "larp_set_option" }, if turn_on { "on" } else { "off" });
        return "the host refused the switch".into();
    }
    crate::log!("larp: mouse and keyboard {} ({})", if turn_on { "on" } else { "off" }, if this_run { "this run only, larp_set_option_temp" } else { "saved to larp's settings, larp_set_option" });
    if turn_on { "Mouse & keyboard on".into() } else { "Controller: PlayStation buttons".into() }
}

type SetInputContext = unsafe extern "C" fn(i32) -> i32;

/// The context last sent to larp (-1 none yet).
static CONTEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const GET_ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
/// Vehicle classes flown (menu.rs VEHICLE_CLASSES: 15 helicopters, 16 planes).
const AIR_CLASSES: [u8; 2] = [15, 16];

/// 0 on foot, 1 in a vehicle, 2 in a helicopter or plane.
fn input_context(g: &crate::locate::Game) -> i32 {
    // The model of the car is asked for and read back on a later tick instead of waited for:
    // the wait for a script frame was 30 to 60 ms four times a second while driving, the largest
    // part of every worker tick (menu keys wait behind it). An answer at most a tick old.
    use std::sync::atomic::Ordering::Relaxed;
    static MODEL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
    if !crate::toggles::in_vehicle() {
        // the next car is not taken for the last one
        MODEL.store(u64::MAX, Relaxed);
        return 0;
    }
    // when the last question went out and has no answer yet (asked again after 2 s: a queue
    // dropped with the script thread never answers)
    static ASKED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut asked = ASKED.lock().unwrap();
    if asked.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(2))
        && crate::scriptthread::post(|| {
            use crate::scriptthread::{PLAYER_PED_ID, native};
            let m = (|| {
                let p = native(PLAYER_PED_ID, &[])?;
                let v = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).filter(|r| r[0] != 0)?;
                native(GET_ENTITY_MODEL, &[v[0], v[1]]).map(|m| m[0] & 0xffff_ffff)
            })();
            MODEL.store(m.unwrap_or(u64::MAX), Relaxed);
            *ASKED.lock().unwrap() = None;
        })
    {
        *asked = Some(std::time::Instant::now());
    }
    drop(asked);
    let hash = Some(MODEL.load(Relaxed)).filter(|&m| m != u64::MAX);
    let class = hash.and_then(|h| crate::spawn::model_by_hash(g, h)).and_then(|m| crate::spawn::vehicle_class(g, m));
    if class.is_some_and(|c| AIR_CLASSES.contains(&c)) { 2 } else { 1 }
}

/// Tells larp the input context (foot, vehicle, aircraft) when it changes, for the
/// bindings file's [foot]/[vehicle]/[aircraft] sections. Worker tick.
pub fn context_tick(g: &crate::locate::Game) {
    let Some(f) = export(c"larp_set_input_context") else { return };
    // in a vehicle the check costs a script-thread round trip: at most every 250 ms
    static NEXT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let t = std::time::Instant::now();
    let in_vehicle = crate::toggles::in_vehicle();
    if in_vehicle && CONTEXT.load(std::sync::atomic::Ordering::Relaxed) > 0 && NEXT.lock().unwrap().is_some_and(|n| t < n) {
        return;
    }
    *NEXT.lock().unwrap() = Some(t + std::time::Duration::from_millis(250));
    let now = input_context(g);
    if CONTEXT.swap(now, std::sync::atomic::Ordering::Relaxed) != now {
        let f: SetInputContext = unsafe { std::mem::transmute(f) };
        unsafe { f(now) };
        crate::log!("larp: input context {}", ["foot", "vehicle", "aircraft"][now as usize]);
    }
}

#[cfg(test)]
mod tests {
    use super::option_setter;

    #[test]
    fn run_only_setter_is_preferred() {
        assert_eq!(option_setter(Some(0x20), Some(0x10)), Some((0x20, true)));
    }

    #[test]
    fn older_larp_falls_back_to_the_lasting_setter() {
        assert_eq!(option_setter(None, Some(0x10)), Some((0x10, false)));
        assert_eq!(option_setter(None, None), None);
    }

    #[test]
    fn the_test_exe_has_no_larp_exports() {
        assert!(super::export(c"larp_set_option_temp").is_none() && super::export(c"larp_set_option").is_none());
        assert_eq!(super::set_mnk(true), "this larp has no switch for mods");
    }
}
