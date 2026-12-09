// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const SITE: u64 = 0x0420_D4CA;
const SITE_CODE: [u8; 8] = [0x48, 0x8b, 0x86, 0x28, 0x09, 0x00, 0x00, 0x8b];
pub const STEPS: [u32; 28] = [2, 5, 10, 15, 20, 25, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200, 225, 250, 275, 300];
const GAME: usize = 13;
pub static PICK: AtomicUsize = AtomicUsize::new(GAME);
static AT: AtomicU64 = AtomicU64::new(0);
static FACTOR: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicBool = AtomicBool::new(false);
const FACTOR_AT: usize = 96;
const CAP_AT: usize = FACTOR_AT + 4;
const FLOOR_AT: usize = CAP_AT + 4;
const MOVE_ON_AT: usize = FLOOR_AT + 4;
const MOVE_AT: usize = MOVE_ON_AT + 4;
static PAGE: AtomicU64 = AtomicU64::new(0);
const CAP: f32 = 130.0;
const FLOOR: f32 = 1.0;

fn stub(back: u64, factor: f32) -> Vec<u8> {
    let mut c = vec![0x48, 0x83, 0xec, 0x10, 0xc5, 0xfa, 0x7f, 0x04, 0x24, 0xc5, 0xfa, 0x10, 0x46, 0x70];
    c.extend([0xc5, 0xfa, 0x59, 0x05]);
    c.extend(((FACTOR_AT - (c.len() + 4)) as i32).to_le_bytes());
    c.extend([0xc5, 0xfa, 0x5d, 0x05]);
    c.extend(((CAP_AT - (c.len() + 4)) as i32).to_le_bytes());
    c.extend([0xc5, 0xfa, 0x5f, 0x05]);
    c.extend(((FLOOR_AT - (c.len() + 4)) as i32).to_le_bytes());
    c.extend([0xc5, 0xfa, 0x11, 0x46, 0x70]);
    c.extend([0x83, 0x3d]);
    c.extend(((MOVE_ON_AT - (c.len() + 5)) as i32).to_le_bytes());
    c.extend([0x00, 0x74, 13, 0xc5, 0xf8, 0x10, 0x05]);
    c.extend(((MOVE_AT - (c.len() + 4)) as i32).to_le_bytes());
    c.extend([0xc5, 0xf8, 0x11, 0x46, 0x50]);
    c.extend([0xc5, 0xfa, 0x6f, 0x04, 0x24, 0x48, 0x83, 0xc4, 0x10]);
    c.extend(&SITE_CODE[..7]);
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    assert!(c.len() <= FACTOR_AT);
    c.resize(FACTOR_AT, 0xcc);
    c.extend(factor.to_le_bytes());
    c.extend(CAP.to_le_bytes());
    c.extend(FLOOR.to_le_bytes());
    c.extend([0u8; 4 + 16]);
    c
}

pub fn set(base: u64, k: usize) {
    let k = k.min(STEPS.len() - 1);
    PICK.store(k, Ordering::Relaxed);
    let factor = STEPS[k] as f32 / 100.0;
    if AT.load(Ordering::SeqCst) == 0 && (k == GAME || !hook(base, factor)) {
        return;
    }
    let at = FACTOR.load(Ordering::SeqCst);
    if at != 0 {
        unsafe { (at as *mut f32).write_volatile(factor) };
    }
}

fn hook(base: u64, factor: f32) -> bool {
    if FAILED.load(Ordering::Relaxed) || base == 0 {
        return false;
    }
    let site = base + SITE;
    let ok = crate::vmhook::patch_with(site, u64::from_le_bytes(SITE_CODE), |t, back| {
        PAGE.store(t, Ordering::SeqCst);
        FACTOR.store(t + FACTOR_AT as u64, Ordering::SeqCst);
        stub(back, factor)
    }, 2);
    if !ok {
        FACTOR.store(0, Ordering::SeqCst);
        PAGE.store(0, Ordering::SeqCst);
        FAILED.store(true, Ordering::Relaxed);
        crate::log!("fov: the game's camera stays, unexpected code at {site:#x}");
        return false;
    }
    AT.store(site, Ordering::SeqCst);
    crate::log!("fov: camera hooked");
    true
}

pub fn set_position(base: u64, at: Option<[f32; 3]>) {
    if AT.load(Ordering::SeqCst) == 0 && (at.is_none() || !hook(base, STEPS[PICK.load(Ordering::Relaxed) % STEPS.len()] as f32 / 100.0)) {
        return;
    }
    let page = PAGE.load(Ordering::SeqCst);
    if page == 0 {
        return;
    }
    unsafe {
        match at {
            Some(w) => {
                ((page + MOVE_AT as u64) as *mut [f32; 4]).write_volatile(crate::spawn::pack(w));
                ((page + MOVE_ON_AT as u64) as *mut u32).write_volatile(1);
            }
            None => ((page + MOVE_ON_AT as u64) as *mut u32).write_volatile(0),
        }
    }
}

pub fn step(base: u64, fwd: bool) -> String {
    let n = STEPS.len();
    set(base, (PICK.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n);
    label()
}

pub fn label() -> String {
    let k = PICK.load(Ordering::Relaxed) % STEPS.len();
    if k == GAME { format!("{}: {}", tr("Field of view"), tr("game")) } else { format!("{}: {}%", tr("Field of view"), STEPS[k]) }
}

pub fn percent() -> u32 {
    STEPS[PICK.load(Ordering::Relaxed) % STEPS.len()]
}

pub fn pick_of(percent: u32) -> usize {
    STEPS.iter().position(|&s| s == percent).unwrap_or(GAME)
}

pub fn reset() -> String {
    PICK.store(GAME, Ordering::Relaxed);
    FAILED.store(false, Ordering::Relaxed);
    remove();
    label()
}

pub fn remove() {
    let site = AT.swap(0, Ordering::SeqCst);
    FACTOR.store(0, Ordering::SeqCst);
    PAGE.store(0, Ordering::SeqCst);
    if site != 0 {
        unsafe { crate::vmhook::store_code(site, u64::from_le_bytes(SITE_CODE)) };
        crate::log!("fov: camera given back");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stub_shape() {
        let c = super::stub(0x1122_3344_5566_7788, 1.25);
        assert_eq!(c.len(), super::MOVE_AT + 16);
        assert_eq!(&c[super::FACTOR_AT..super::CAP_AT], &1.25f32.to_le_bytes());
        assert_eq!(&c[22..26], &[0xc5, 0xfa, 0x5d, 0x05]);
        assert_eq!(30 + i32::from_le_bytes(c[26..30].try_into().unwrap()) as usize, super::CAP_AT);
        assert_eq!(&c[30..34], &[0xc5, 0xfa, 0x5f, 0x05]);
        assert_eq!(38 + i32::from_le_bytes(c[34..38].try_into().unwrap()) as usize, super::FLOOR_AT);
        assert_eq!(&c[14..18], &[0xc5, 0xfa, 0x59, 0x05]);
        assert_eq!(22 + i32::from_le_bytes(c[18..22].try_into().unwrap()) as usize, super::FACTOR_AT);
        let j = c.iter().position(|&b| b == 0xff).unwrap();
        assert_eq!(&c[j..j + 6], &[0xff, 0x25, 0, 0, 0, 0]);
        assert_eq!(u64::from_le_bytes(c[j + 6..j + 14].try_into().unwrap()), 0x1122_3344_5566_7788);
    }
}
