// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const SET_TIME_SCALE: u64 = 0xAF7A_B7A9_697D_509F;
const GAME: f32 = 100.0;
const SLOW: f32 = 40.0;
static PCT: crate::values::F32 = crate::values::F32::new(GAME);
pub static MENU: crate::values::F32 = crate::values::F32::new(1.0);
static HELD: AtomicBool = AtomicBool::new(false);
static STOP_WANTED: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
const PAUSE_ON: u64 = 0x0222_6A50;
const PAUSE_THREADS: u64 = 0x029D_5E60;
const PAUSE_OFF: u64 = 0x0222_6A60;
const UNPAUSE_THREADS: u64 = 0x029D_5EB0;
const CAM_STATE_PTR: u64 = 0x0A02_D000;
const CAMERA: u64 = 0x0A02_CF40;
static FLIGHT: std::sync::Mutex<Option<([f32; 3], u32, std::time::Instant)>> = std::sync::Mutex::new(None);
const FLY: f32 = 3.0;
const SITE: u64 = 0x00C6_CB18;
const SITE_CODE: [u8; 8] = [0x48, 0x8d, 0x8c, 0x24, 0xd0, 0x01, 0x00, 0x00];
static PAGE: AtomicU64 = AtomicU64::new(0);
const ON_AT: usize = 48;
const POS_AT: usize = 64;

fn stub(back: u64) -> Vec<u8> {
    let mut c = vec![0x83, 0x3d];
    c.extend(((ON_AT - (c.len() + 5)) as i32).to_le_bytes());
    c.extend([0x00, 0x74, 17, 0xc5, 0xf8, 0x10, 0x05]);
    c.extend(((POS_AT - (c.len() + 4)) as i32).to_le_bytes());
    c.extend([0xc5, 0xf8, 0x11, 0x84, 0x24, 0x00, 0x02, 0x00, 0x00]);
    c.extend(SITE_CODE);
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    c.resize(POS_AT + 16, 0);
    c
}

fn place(at: Option<[f32; 3]>) {
    let mut page = PAGE.load(Ordering::SeqCst);
    if page == 0 && at.is_some() {
        let ok = crate::vmhook::patch_with(base() + SITE, u64::from_le_bytes(SITE_CODE), |t, back| {
            page = t;
            stub(back)
        }, 3);
        if !ok {
            return crate::log!("speed: unexpected camera code, the camera stays");
        }
        PAGE.store(page, Ordering::SeqCst);
    }
    if page == 0 {
        return;
    }
    unsafe {
        if let Some(w) = at {
            ((page + POS_AT as u64) as *mut [f32; 4]).write_volatile(crate::spawn::pack(w));
        }
        ((page + ON_AT as u64) as *mut u32).write_volatile(u32::from(at.is_some()));
    }
}

fn base() -> u64 {
    crate::scriptthread::game_base()
}

fn cam_state() -> Option<*mut u32> {
    crate::mem::read::<u64>(base() + CAM_STATE_PTR).filter(|&p| p != 0 && crate::mem::read::<u32>(p).is_some()).map(|p| p as *mut u32)
}

fn camera_at() -> Option<[f32; 3]> {
    let p = crate::mem::read::<[f32; 4]>(base() + CAMERA + 0x30)?;
    let cell = p[3].to_bits();
    Some([p[0] + f32::from(cell as u16 as i16) * 32.0, p[1] + f32::from((cell >> 16) as u16 as i16) * 32.0, p[2]])
}

fn game(rva: u64, arg: u64) {
    let f: extern "system" fn(u64) = unsafe { std::mem::transmute(base() + rva) };
    f(arg);
}

fn stop_on() {
    let (Some(state), Some(at)) = (cam_state(), camera_at()) else {
        STOP_WANTED.store(false, Ordering::Relaxed);
        return crate::log!("speed: no camera state, time not stopped");
    };
    let was = unsafe { state.read_volatile() };
    game(PAUSE_ON, 0);
    game(PAUSE_THREADS, 0);
    *FLIGHT.lock().unwrap() = Some((at, was, std::time::Instant::now()));
    STOPPED.store(true, Ordering::Relaxed);
}

fn stop_off() {
    if !STOPPED.swap(false, Ordering::Relaxed) {
        return;
    }
    place(None);
    if let Some((_, was, _)) = FLIGHT.lock().unwrap().take()
        && let Some(state) = cam_state()
    {
        unsafe { state.write_volatile(was) };
    }
    game(PAUSE_OFF, 0);
    game(UNPAUSE_THREADS, 0);
}

fn fly() {
    if let Some(state) = cam_state() {
        unsafe { state.write_volatile(2) };
    }
    let rows = crate::mem::read::<[[f32; 4]; 2]>(base() + CAMERA);
    let mut f = FLIGHT.lock().unwrap();
    let Some((at, _, last)) = f.as_mut() else { return };
    let now = std::time::Instant::now();
    let dt = (now - *last).as_secs_f32().min(0.1);
    *last = now;
    if let Some([r3, f3]) = rows
        && !crate::menu::is_open()
    {
        let k = |vk: u16| if crate::pressed(vk) { 1.0 } else { 0.0 };
        let (fwd, right, up) = (k(0x57) - k(0x53), k(0x44) - k(0x41), k(0x20) - k(0x11));
        let step = FLY * dt * if crate::pressed(0x10) { 4.0 } else { 1.0 };
        for i in 0..3 {
            at[i] += step * (f3[i] * fwd + r3[i] * right + if i == 2 { up } else { 0.0 });
        }
    }
    place(Some(*at));
}

pub fn game_frame() {
    match (STOP_WANTED.load(Ordering::Relaxed), STOPPED.load(Ordering::Relaxed)) {
        (true, false) => stop_on(),
        (false, true) => stop_off(),
        (true, true) => fly(),
        _ => {}
    }
}

pub fn frame() {
    let p = held();
    if p < GAME {
        crate::scriptthread::native(SET_TIME_SCALE, &[u64::from((p / 100.0).to_bits())]);
        HELD.store(true, Ordering::Relaxed);
    } else if HELD.swap(false, Ordering::Relaxed) {
        crate::scriptthread::native(SET_TIME_SCALE, &[u64::from(1.0f32.to_bits())]);
    }
}

fn held() -> f32 {
    let p = PCT.get();
    let m = MENU.get() * 100.0;
    if m < GAME && crate::menu::is_open() && !STOP_WANTED.load(Ordering::Relaxed) { p.min(m.max(1.0)) } else { p }
}

pub fn percent() -> Option<f32> {
    let p = PCT.get();
    (p < GAME).then_some(p)
}

pub fn set(p: Option<f32>) {
    PCT.put(p.map_or(GAME, |p| p.clamp(1.0, GAME)));
}

pub fn slow_motion() -> String {
    set(if PCT.get() == SLOW { None } else { Some(SLOW) });
    slow_label()
}

pub fn slow_label() -> String {
    format!("{}: {}", tr("Slow motion"), if PCT.get() == SLOW { tr("on") } else { tr("off") })
}

pub fn stop() -> String {
    STOP_WANTED.fetch_xor(true, Ordering::Relaxed);
    stop_label()
}

pub fn stop_label() -> String {
    format!("{}: {}", tr("Stop time"), if STOP_WANTED.load(Ordering::Relaxed) { tr("on") } else { tr("off") })
}

pub fn reset() -> String {
    STOP_WANTED.store(false, Ordering::Relaxed);
    set(None);
    format!("{}: {}", tr("Game speed"), tr("game"))
}

pub fn remove() {
    STOP_WANTED.store(false, Ordering::Relaxed);
    if STOPPED.load(Ordering::Relaxed) {
        crate::gamethread::call(stop_off);
    }
    let held = percent().is_some();
    set(None);
    if held || HELD.load(Ordering::Relaxed) {
        crate::scriptthread::call(frame);
    }
    if PAGE.swap(0, Ordering::SeqCst) != 0 {
        unsafe { crate::vmhook::store_code(base() + SITE, u64::from_le_bytes(SITE_CODE)) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stub_shape() {
        let c = super::stub(0x1122_3344_5566_7788);
        assert_eq!(c.len(), super::POS_AT + 16);
        assert_eq!(i32::from_le_bytes(c[2..6].try_into().unwrap()), super::ON_AT as i32 - 7);
        assert_eq!(c[8], 17);
        assert_eq!(i32::from_le_bytes(c[13..17].try_into().unwrap()), super::POS_AT as i32 - 17);
        assert_eq!(&c[26..34], &super::SITE_CODE);
        assert_eq!(&c[40..48], &0x1122_3344_5566_7788u64.to_le_bytes());
    }
}
