// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
use crate::lang::tr;

use crate::locate::Game;
use crate::log;
use crate::mem::{ptr_ok, read, read_bytes};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

const EXPECT: u64 = u64::from_le_bytes([0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48]);
/// Left breast and its mirror (bones 495 / 502 on Lucia's skeleton).
const CHEST_BONES: [u32; 2] = [0xB9F6_05FE, 0x9588_B38E];
/// Left butt bones (77 MH_L_Butt, 76) and their mirrors (83, 82).
const BUTT: [u32; 4] = [0x3082_960E, 0xB2A7_CDA2, 0xA6CB_B422, 0x3BCC_5A51];
const MAX_RECS: usize = 8;

pub const NAMES: [&str; 6] = ["Off", "Half", "Game", "1.5x", "2x", "3x"];
const FACTORS: [f32; 6] = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0];
const GAME: usize = 2;
pub static LEVEL: [AtomicUsize; 2] = [AtomicUsize::new(GAME), AtomicUsize::new(GAME)];
pub const PART: [&str; 2] = ["Chest physics", "Butt physics"];
static SCALED: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

static AT: AtomicU64 = AtomicU64::new(0);
/// The site last hooked (kept after unhook): remove retires its stub page.
static SITE: AtomicU64 = AtomicU64::new(0);
static GATEWAY: AtomicU64 = AtomicU64::new(0);
static FACTOR: [AtomicU32; 2] = [AtomicU32::new(0x3f80_0000), AtomicU32::new(0x3f80_0000)];
static SIDE: AtomicU32 = AtomicU32::new(0x3f80_0000);
pub fn tune(k: usize) -> f32 {
    f32::from_bits(if k < 2 { FACTOR[k].load(Ordering::Relaxed) } else { SIDE.load(Ordering::Relaxed) })
}
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static KIND: Mutex<Option<HashMap<u64, u8>>> = Mutex::new(None);

#[derive(Default)]
struct Saved {
    w: Option<(u64, u32, u32)>,
    gains: [(u64, u32, u32); MAX_RECS],
    n: usize,
}

fn scaled(w: f32, f: f32) -> Option<f32> {
    (w.is_finite() && (0.0..=1.0).contains(&w)).then(|| (w * f).clamp(0.0, 50.0))
}

fn lateral(g: f32, s: f32) -> Option<f32> {
    (g.is_finite() && (0.0..=16.0).contains(&g)).then_some(g * s)
}

fn preset(p: usize, k: usize) -> (f32, f32) {
    let f = FACTORS[k];
    match p {
        0 => (f, 1.0),
        _ if f > 1.0 => (1.0 + (f - 1.0) * 0.5, f.sqrt()),
        _ => (f, 1.0),
    }
}

fn preset_now(p: usize) -> Option<usize> {
    let close = |a: f32, b: f32| (a - b).abs() < 0.005;
    (0..LEVELS[p]).find(|&k| {
        let (a, s) = preset(p, k);
        close(a, tune(p)) && (p == 0 || close(s, tune(2)))
    })
}

fn classify(list: impl IntoIterator<Item = u32>, sec: [Option<u32>; 2], butt: [Option<u32>; 4]) -> u8 {
    let mut k = 0;
    for b in list {
        if sec.contains(&Some(b)) {
            return 2;
        }
        if butt.contains(&Some(b)) {
            k = 1;
        }
    }
    k
}

pub fn label(p: usize) -> String {
    format!("{}: {}", tr(PART[p]), preset_now(p).map_or(tr("Custom"), |k| tr(NAMES[k])))
}

pub fn cycle(g: &Game, p: usize) -> String {
    set(g, p, preset_now(p).map_or(GAME, |k| (k + 1) % LEVELS[p]));
    label(p)
}

pub const LEVELS: [usize; 2] = [6, 5];

pub fn prev(g: &Game, p: usize) -> String {
    set(g, p, preset_now(p).map_or(GAME, |k| (k + LEVELS[p] - 1) % LEVELS[p]));
    label(p)
}

pub fn set(g: &Game, p: usize, k: usize) {
    let k = k.min(LEVELS[p] - 1);
    let (a, side) = preset(p, k);
    FACTOR[p].store(a.to_bits(), Ordering::SeqCst);
    if p == 1 {
        SIDE.store(side.to_bits(), Ordering::SeqCst);
    }
    apply(g);
}

pub fn set_tune(g: &Game, k: usize, v: f32) {
    let v = if v.is_finite() { v.max(0.0) } else { 1.0 };
    if k < 2 { FACTOR[k].store(v.to_bits(), Ordering::SeqCst) } else { SIDE.store(v.to_bits(), Ordering::SeqCst) }
    apply(g);
}

fn apply(g: &Game) {
    for p in 0..2 {
        if let Some(k) = preset_now(p) {
            LEVEL[p].store(k, Ordering::Relaxed);
        }
    }
    if AT.load(Ordering::SeqCst) != 0 {
        let [c, b] = SCALED.each_ref().map(|a| a.swap(0, Ordering::Relaxed));
        log!("body physics: scaled {c} chest and {b} butt node calls since the last change");
    }
    if (0..3).all(|k| tune(k) == 1.0) {
        unhook();
    } else if AT.load(Ordering::SeqCst) == 0 {
        install(g);
    }
}

fn install(g: &Game) {
    let site = g.base + g.build.offsets.body_node_eval;
    *KIND.lock().unwrap() = None;
    let ok = crate::vmhook::patch_with(site, EXPECT, |t, back| {
        GATEWAY.store(t + 16, Ordering::SeqCst);
        stub(detour as extern "system" fn(u64, u64, u64, u64, u64) -> u64 as usize as u64, back)
    }, 2);
    if ok {
        AT.store(site, Ordering::SeqCst);
        SITE.store(site, Ordering::SeqCst);
        log!("body physics: hooked ({} / {})", label(0), label(1));
    } else {
        log!("body physics: not hooked");
    }
}

fn stub(detour: u64, back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend(detour.to_le_bytes());
    c.extend([0xff, 0xe0, 0xcc, 0xcc, 0xcc, 0xcc]);
    c.extend(&EXPECT.to_le_bytes()[..7]);
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    c
}

fn unhook() {
    let site = AT.swap(0, Ordering::SeqCst);
    if site != 0 {
        unsafe { crate::vmhook::store_code(site, EXPECT) };
        log!("body physics: unhooked");
    }
}

/// stress.rs: whether the code hook is in.
pub fn hooked() -> bool {
    AT.load(Ordering::SeqCst) != 0
}

pub fn remove() {
    unhook();
    std::thread::sleep(std::time::Duration::from_millis(200));
    while IN_FLIGHT.load(Ordering::SeqCst) != 0 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // also covers a page from an earlier runtime unhook: the detour count is drained too
    crate::vmhook::retire(SITE.load(Ordering::SeqCst));
}

extern "system" fn detour(node: u64, a2: u64, a3: u64, a4: u64, ctx: u64) -> u64 {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    let original: extern "system" fn(u64, u64, u64, u64, u64) -> u64 = unsafe { std::mem::transmute(GATEWAY.load(Ordering::SeqCst) as usize) };
    let t0 = std::time::Instant::now();
    let saved = crate::guard("body physics", || before(node, ctx));
    crate::perf::JIGGLE_HOOK.add(t0.elapsed().as_nanos() as u64);
    let r = original(node, a2, a3, a4, ctx);
    if let Some(s) = saved {
        for (at, old, new) in s.w.into_iter().chain(s.gains.into_iter().take(s.n)) {
            let _ = unsafe { &*(at as *const AtomicU32) }.compare_exchange(new, old, Ordering::SeqCst, Ordering::SeqCst);
        }
    }
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    r
}

fn before(node: u64, ctx: u64) -> Option<Saved> {
    let f = FACTOR.each_ref().map(|a| f32::from_bits(a.load(Ordering::Relaxed)));
    // Bigger body parts move proportionally more: the physics gain times sqrt(size).
    let size = read::<u64>(ctx + 0xd0).filter(|_| ptr_ok(ctx)).map_or([1.0; 2], crate::bodyscale::physics_gain);
    let f = [f[0] * size[0], f[1] * size[1]];
    let side = f32::from_bits(SIDE.load(Ordering::Relaxed));
    if (f == [1.0, 1.0] && side == 1.0) || crate::toggles::dev_off(crate::toggles::DEV_JIGGLE) || !ptr_ok(node) {
        return None;
    }
    let n = read_bytes(node, 0x140)?;
    let q = |o: usize| u64::from_le_bytes(n[o..o + 8].try_into().unwrap());
    if n[0x134] & 0x20 == 0 {
        return None;
    }
    let def = q(0x80);
    let known = KIND.try_lock().ok()?.as_ref().and_then(|m| m.get(&def).copied());
    let kind = match known {
        Some(b) => b,
        None => {
            let b = kind(&n, ctx)?;
            let mut m = KIND.try_lock().ok()?;
            let m = m.get_or_insert_with(HashMap::new);
            if m.len() >= 1024 {
                m.clear();
            }
            m.insert(def, b);
            b
        }
    };
    let f = match kind {
        2 => f[0],
        1 => f[1],
        _ => return None,
    };
    let side = if kind == 1 { side } else { 1.0 };
    if f == 1.0 && side == 1.0 {
        return None;
    }
    let old = u32::from_le_bytes(n[0xcc..0xd0].try_into().unwrap());
    let new = scaled(f32::from_bits(old), f)?.to_bits();
    let at = node + 0xcc;
    unsafe { &*(at as *const AtomicU32) }.compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).ok()?;
    SCALED[usize::from(kind == 1)].fetch_add(1, Ordering::Relaxed);
    let mut s = Saved { w: Some((at, old, new)), ..Saved::default() };
    if side != 1.0 {
        boost_sideways(&n, side, &mut s);
    }
    Some(s)
}

fn boost_sideways(n: &[u8], f: f32, s: &mut Saved) {
    let blob = u64::from_le_bytes(n[0x98..0xa0].try_into().unwrap());
    let off = u64::from(u16::from_le_bytes([n[0xec], n[0xed]]));
    let count = usize::from(u16::from_le_bytes([n[0xee], n[0xef]]));
    let first = blob.wrapping_add(off);
    if count == 0 || count > MAX_RECS || !ptr_ok(blob) || first % 4 != 0 {
        return;
    }
    let Some(recs) = read_bytes(first, count * 0x14) else { return };
    for (i, r) in recs.chunks_exact(0x14).enumerate() {
        let old = u32::from_le_bytes(r[8..12].try_into().unwrap());
        let Some(g) = lateral(f32::from_bits(old), f) else { continue };
        let at = first + 0x14 * i as u64 + 8;
        if unsafe { &*(at as *const AtomicU32) }.compare_exchange(old, g.to_bits(), Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            s.gains[s.n] = (at, old, g.to_bits());
            s.n += 1;
        }
    }
}

fn kind(n: &[u8], ctx: u64) -> Option<u8> {
    if !ptr_ok(ctx) || read::<u64>(ctx + 0xd8)? == 0 {
        return None;
    }
    let s = read::<u64>(ctx + 0xc8)?;
    let sec = [bone_index(s, CHEST_BONES[0])?, bone_index(s, CHEST_BONES[1])?];
    if sec == [None, None] {
        return Some(0);
    }
    let butt = [bone_index(s, BUTT[0])?, bone_index(s, BUTT[1])?, bone_index(s, BUTT[2])?, bone_index(s, BUTT[3])?];
    let blob = u64::from_le_bytes(n[0x98..0xa0].try_into().unwrap());
    let off = u64::from(u16::from_le_bytes([n[0x108], n[0x109]]));
    let count = usize::from(u16::from_le_bytes([n[0x10a], n[0x10b]]));
    if !ptr_ok(blob) || count > 256 {
        return None;
    }
    let list = read_bytes(blob + off, count * 2)?;
    Some(classify(list.chunks_exact(2).map(|c| u32::from(u16::from_le_bytes([c[0], c[1]]))), sec, butt))
}

fn bone_index(s: u64, hash: u32) -> Option<Option<u32>> {
    if !ptr_ok(s) {
        return None;
    }
    let datas = read::<u32>(s + 0x14)?;
    if datas > 16 {
        return None;
    }
    let mut base = 0u32;
    for k in 0..u64::from(datas) {
        let sd = read::<u64>(s + 0x18 + 8 * k)?;
        if !ptr_ok(sd) {
            return None;
        }
        let (size, used, tab) = (read::<u32>(sd + 0x18)?, read::<u32>(sd + 0x1c)?, read::<u64>(sd + 0x20)?);
        if used != 0 && size != 0 {
            if !size.is_power_of_two() || size > 0x1_0000 || !ptr_ok(tab) {
                return None;
            }
            let mut i = hash & (size - 1);
            for _ in 0..size {
                let [h, v] = read::<[u32; 2]>(tab + 8 * u64::from(i))?;
                if h == u32::MAX {
                    break;
                }
                if h == hash {
                    return Some(Some(base + v));
                }
                i = (i + 1) & (size - 1);
            }
        }
        base += u32::from(read::<u16>(sd + 0x6c)?);
    }
    Some(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factors_and_clamp() {
        assert_eq!(NAMES[GAME], "Game");
        assert_eq!(FACTORS[GAME], 1.0);
        assert_eq!(scaled(0.6, 0.0), Some(0.0));
        assert_eq!(scaled(0.6, 0.5), Some(0.3));
        assert_eq!(scaled(0.5, 4.0), Some(2.0));
        assert_eq!(scaled(1.0, 60.0), Some(50.0));
        assert_eq!(scaled(1.5, 2.0), None);
        assert_eq!(scaled(-0.1, 2.0), None);
        assert_eq!(scaled(f32::NAN, 2.0), None);
    }

    #[test]
    fn sideways_gain_and_parts() {
        assert_eq!(lateral(3.0, 2.0), Some(6.0));
        assert_eq!(lateral(1.0, 1.5), Some(1.5));
        assert_eq!((preset(0, GAME), preset(1, GAME)), ((1.0, 1.0), (1.0, 1.0)));
        assert_eq!(preset(1, 4), (1.5, 2.0f32.sqrt()));
        assert_eq!(preset(0, 0), (0.0, 1.0));
        assert_eq!(lateral(-1.0, 2.0), None);
        assert_eq!(lateral(100.0, 2.0), None);
        assert_eq!(lateral(f32::NAN, 2.0), None);
        let butt = [Some(0x4c), Some(0x52), None, None];
        assert_eq!(classify([0x1ef, 0x1f0], [Some(0x1ef), None], butt), 2);
        assert_eq!(classify([0x10, 0x52, 0x53], [Some(0x1ef), None], butt), 1);
        assert_eq!(classify([0x139, 0x200], [Some(0x1ef), None], butt), 0);
        assert_eq!(classify([0x4c], [Some(0x1ef), None], [None; 4]), 0);
        assert_eq!(classify([], [Some(0x1ef), None], butt), 0);
    }

    #[test]
    fn stub_layout() {
        let c = stub(0x1122_3344_5566_7788, 0xaabb);
        assert_eq!(&c[2..10], &0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(&c[16..23], &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53]);
        assert_eq!(&c[29..37], &0xaabbu64.to_le_bytes());
    }

    #[test]
    fn entry_bytes_match_exe() {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW};
        let Some(exe) = std::env::var_os("WORLDSMITH_GAME_EXE") else { return };
        let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str()).chain([0]).collect();
        let h = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_IMAGE_RESOURCE) };
        assert!(!h.is_null());
        let base = h as u64 & !3;
        let b = &crate::build::BUILDS[0];
        let got = read::<u64>(base + b.offsets.body_node_eval);
        unsafe { windows_sys::Win32::Foundation::FreeLibrary(h) };
        assert_eq!(got, Some(EXPECT));
    }
}
