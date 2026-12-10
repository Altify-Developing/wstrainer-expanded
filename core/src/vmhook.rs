// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::locate::Game;
use crate::log;
use crate::mem::read;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const SITE: u64 = 0x0112_9a48;
const EXPECT: u64 = u64::from_le_bytes([0x48, 0x89, 0xd9, 0xff, 0x50, 0x28, 0x44, 0x89]);

const ENTRY: u64 = 0x0112_7fb0;
const ENTRY_EXPECT: u64 = u64::from_le_bytes([0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]);

static PATCHED_AT: AtomicU64 = AtomicU64::new(0);
static ENTRY_AT: AtomicU64 = AtomicU64::new(0);
static ENTRIES: Mutex<Option<HashMap<u64, u64>>> = Mutex::new(None);

extern "system" fn on_entry(ret: u64) {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut m) = ENTRIES.try_lock() {
        *m.get_or_insert_with(HashMap::new).entry(ret).or_insert(0) += 1;
    }
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
}

fn entry_trampoline(back: u64) -> Vec<u8> {
    let mut c = vec![0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53];
    c.extend([0x48, 0x8b, 0x4c, 0x24, 0x38]);
    c.extend([0x48, 0x83, 0xec, 0x20]);
    c.extend([0x48, 0xb8]);
    c.extend((on_entry as extern "system" fn(u64) as usize as u64).to_le_bytes());
    c.extend([0xff, 0xd0]);
    c.extend([0x48, 0x83, 0xc4, 0x20]);
    c.extend([0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58]);
    c.extend(ENTRY_EXPECT.to_le_bytes());
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    c
}

pub(crate) fn patch(site: u64, expect: u64, code: impl Fn(u64) -> Vec<u8>, nops: usize) -> bool {
    patch_with(site, expect, |_, back| code(back), nops)
}

/// Hooks `site` (which must hold `expect`) with a jump to a stub page near it holding
/// `code(page, back)`. A page this site had before is used again when it is retired (no thread
/// can be in it) or already holds exactly this code (then it is not written at all, so a thread
/// still running it, or data the stub keeps in it, is untouched); otherwise a new page.
pub(crate) fn patch_with(site: u64, expect: u64, mut code: impl FnMut(u64, u64) -> Vec<u8>, nops: usize) -> bool {
    if read::<u64>(site) != Some(expect) {
        log!("vmhook: unexpected bytes at {site:#x}; not hooking");
        return false;
    }
    let back = site + 5 + nops as u64;
    let reuse = {
        let pages = pages();
        pages.iter().filter(|p| p.site == site).find_map(|p| {
            let c = code(p.at, back);
            match reuse_kind(p, &c) {
                Reuse::Same => Some((p.at, None)),
                Reuse::Rewrite => Some((p.at, Some(c))),
                Reuse::No => None,
            }
        })
    };
    let (t, write) = match reuse {
        Some(r) => r,
        None => {
            let Some(t) = alloc_near(site) else { log!("vmhook: no memory near {site:#x}"); return false };
            (t, Some(code(t, back)))
        }
    };
    if let Some(c) = write {
        unsafe { std::ptr::copy_nonoverlapping(c.as_ptr(), t as *mut u8, c.len()) };
        unsafe { FlushInstructionCache(GetCurrentProcess(), t as *const _, c.len()) };
        if let Some(p) = pages().iter_mut().find(|p| p.at == t) {
            p.code = c;
        }
    }
    if let Some(p) = pages().iter_mut().find(|p| p.at == t) {
        p.retired = false;
    }
    let Ok(rel) = i32::try_from(t as i64 - (site as i64 + 5)) else { return false };
    let mut b = expect.to_le_bytes();
    b[0] = 0xe9;
    b[1..5].copy_from_slice(&rel.to_le_bytes());
    for k in 0..nops {
        b[5 + k] = 0x90;
    }
    unsafe { store_code(site, u64::from_le_bytes(b)) }
}

/// A stub page from alloc_near: the game code site it serves, the code last written to it, and
/// whether its owner has said no thread can be inside it any more (`retire`).
struct Page {
    at: u64,
    site: u64,
    code: Vec<u8>,
    retired: bool,
}

static PAGES: Mutex<Vec<Page>> = Mutex::new(Vec::new());
const PAGE: u64 = 0x1000;

fn pages() -> std::sync::MutexGuard<'static, Vec<Page>> {
    PAGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug, PartialEq, Eq)]
enum Reuse {
    /// the page already holds this code: link it again, write nothing
    Same,
    /// retired: no thread can be inside, so it may be rewritten
    Rewrite,
    No,
}

fn reuse_kind(p: &Page, code: &[u8]) -> Reuse {
    if code.len() as u64 > PAGE {
        Reuse::No
    } else if !p.code.is_empty() && p.code == code {
        Reuse::Same
    } else if p.retired {
        Reuse::Rewrite
    } else {
        Reuse::No
    }
}

/// The owner of the hook at `site` has put the game's bytes back and waited until no thread
/// is inside its stub or detour: its pages may be freed (free_retired) or rewritten.
pub(crate) fn retire(site: u64) {
    for p in pages().iter_mut().filter(|p| p.site == site) {
        p.retired = true;
    }
}

/// Like `retire`, for one stub page only (the site may have other pages still in use, such as
/// a newer vignette stub). Returns whether that page was known.
pub(crate) fn retire_page(at: u64) -> bool {
    pages().iter_mut().find(|p| p.at == at).map(|p| p.retired = true).is_some()
}

/// Where a 5-byte jmp (e9) or call (e8) at `site` goes, if that is what it holds.
fn branch_target(site: u64, bytes: [u8; 5]) -> Option<u64> {
    matches!(bytes[0], 0xe8 | 0xe9).then(|| (site + 5).wrapping_add(i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as i64 as u64))
}

/// Pages to free: retired, and their site does not branch into them any more (a restore that
/// failed leaves the hook in: that page is kept).
fn freeable(at: u64, retired: bool, site: u64, site_bytes: Option<[u8; 5]>) -> bool {
    retired && site_bytes.and_then(|b| branch_target(site, b)).is_none_or(|t| !(at..at + PAGE).contains(&t))
}

/// Unload, last step (lib.rs ws_stop, after every hook is removed and drained): frees the
/// retired stub pages, so a hot reload no longer leaks them. Pages not retired stay (logged).
pub fn free_retired() {
    // a thread that took a jump into a stub just before its site was restored has only a few
    // instructions left in it; every remove already waited 200 ms, this is a last margin
    std::thread::sleep(std::time::Duration::from_millis(50));
    let mut pages = pages();
    let (mut freed, mut kept) = (0, 0);
    pages.retain(|p| {
        if freeable(p.at, p.retired, p.site, read::<[u8; 5]>(p.site)) && unsafe { VirtualFree(p.at as *mut _, 0, MEM_RELEASE) } != 0 {
            freed += 1;
            false
        } else {
            kept += 1;
            true
        }
    });
    if freed + kept > 0 {
        log!("vmhook: freed {freed} stub pages, kept {kept} (still in use or not retired)");
    }
}

static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static SEEN: Mutex<Option<HashMap<u64, (u64, [u64; 4], u64)>>> = Mutex::new(None);
/// Distinct objects the call-site probe keeps counts for (new ones past this are not recorded).
const SEEN_MAX: usize = 4096;

extern "system" fn on_call(obj: u64, vtable: u64) {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut m) = SEEN.try_lock()
        && let m = m.get_or_insert_with(HashMap::new)
        && (m.len() < SEEN_MAX || m.contains_key(&obj))
    {
        let e = m.entry(obj).or_insert_with(|| {
            (vtable, read::<[u64; 4]>(obj + 8).unwrap_or([0; 4]), 0)
        });
        e.2 += 1;
    }
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
}

pub(crate) fn alloc_near(target: u64) -> Option<u64> {
    let start = target & !0xffff;
    for k in 1..16_000u64 {
        let at = start.checked_sub(k * 0x1_0000)?;
        let p = unsafe { VirtualAlloc(at as *const _, PAGE as usize, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
        if !p.is_null() {
            pages().push(Page { at: p as u64, site: target, code: Vec::new(), retired: false });
            return Some(p as u64);
        }
    }
    None
}

fn trampoline(back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0x89, 0xd9];
    c.extend([0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53]);
    c.extend([0x48, 0x83, 0xec, 0x28]);
    c.extend([0x48, 0x89, 0xc2]);
    c.extend([0x48, 0xb8]);
    c.extend((on_call as extern "system" fn(u64, u64) as usize as u64).to_le_bytes());
    c.extend([0xff, 0xd0]);
    c.extend([0x48, 0x83, 0xc4, 0x28]);
    c.extend([0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58]);
    c.extend([0xff, 0x50, 0x28]);
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    c
}

pub(crate) unsafe fn store_code(at: u64, value: u64) -> bool {
    let mut old = 0;
    unsafe {
        if VirtualProtect(at as *const _, 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        (*(at as *const AtomicU64)).store(value, Ordering::SeqCst);
        VirtualProtect(at as *const _, 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 8);
    }
    true
}

pub fn install(g: &Game) {
    let site = g.base + SITE;
    if patch(site, EXPECT, trampoline, 1) {
        PATCHED_AT.store(site, Ordering::SeqCst);
    }
    let entry = g.base + ENTRY;
    if patch(entry, ENTRY_EXPECT, entry_trampoline, 3) {
        ENTRY_AT.store(entry, Ordering::SeqCst);
    }
    log!("vmhook: call site {}, entry {}", PATCHED_AT.load(Ordering::SeqCst) != 0, ENTRY_AT.load(Ordering::SeqCst) != 0);
}

pub fn remove() {
    let (site, entry) = (PATCHED_AT.swap(0, Ordering::SeqCst), ENTRY_AT.swap(0, Ordering::SeqCst));
    if site == 0 && entry == 0 {
        return;
    }
    if site != 0 {
        unsafe { store_code(site, EXPECT) };
    }
    if entry != 0 {
        unsafe { store_code(entry, ENTRY_EXPECT) };
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    while IN_FLIGHT.load(Ordering::SeqCst) != 0 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    retire(site);
    retire(entry);
    log!("vmhook: removed");
}

pub fn report(g: &Game, out: &std::path::Path) -> (usize, usize) {
    let m = SEEN.lock().unwrap();
    let empty = HashMap::new();
    let m = m.as_ref().unwrap_or(&empty);
    let mut v: Vec<_> = m.iter().collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.1.2));
    let rva = |x: u64| {
        let r = x.wrapping_sub(g.base);
        if r < u64::from(g.build.size_of_image) { format!("+{r:#x}") } else { format!("{x:#x}") }
    };
    let mut s = String::new();
    for (obj, (vt, f, n)) in &v {
        s += &format!("{n:>8} {obj:#x} vt {} | {} {} {} {}\n", rva(*vt), rva(f[0]), rva(f[1]), rva(f[2]), rva(f[3]));
    }
    if let Some(e) = ENTRIES.lock().unwrap().as_ref() {
        let mut e: Vec<_> = e.iter().collect();
        e.sort_by(|a, b| b.1.cmp(a.1));
        s += "interpreter entries by caller:
";
        for (ret, n) in e {
            s += &format!("{n:>8} from {}
", rva(*ret));
        }
    }
    let _ = std::fs::write(out, s);
    let vts: std::collections::HashSet<u64> = m.values().map(|e| e.0).collect();
    (m.len(), vts.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(code: &[u8], retired: bool) -> Page {
        Page { at: 0x1000, site: 0x9000, code: code.to_vec(), retired }
    }

    #[test]
    fn a_page_is_reused_only_when_safe() {
        assert_eq!(reuse_kind(&page(&[1, 2], false), &[1, 2]), Reuse::Same, "same code: relink, no write");
        assert_eq!(reuse_kind(&page(&[1, 2], true), &[1, 2]), Reuse::Same);
        assert_eq!(reuse_kind(&page(&[1, 2], false), &[1, 3]), Reuse::No, "other code while a thread may be inside");
        assert_eq!(reuse_kind(&page(&[1, 2], true), &[1, 3]), Reuse::Rewrite);
        assert_eq!(reuse_kind(&page(&[], false), &[]), Reuse::No, "never written (padmenu's own page)");
        assert_eq!(reuse_kind(&page(&[], true), &vec![0; 0x1001]), Reuse::No, "does not fit");
    }

    #[test]
    fn branch_targets() {
        assert_eq!(branch_target(0x1000, [0xe9, 0xfb, 0x0f, 0, 0]), Some(0x2000));
        assert_eq!(branch_target(0x2000, [0xe8, 0xfb, 0xef, 0xff, 0xff]), Some(0x1000));
        assert_eq!(branch_target(0x1000, [0x41, 0x57, 0, 0, 0]), None);
    }

    #[test]
    fn only_retired_pages_no_site_jumps_into_are_freed() {
        let into = [0xe9, 0xfb, 0x0f, 0, 0]; // 0x1000 -> 0x2000
        assert!(!freeable(0x2000, true, 0x1000, Some(into)), "hook still in");
        assert!(!freeable(0x2000, false, 0x1000, Some([0x41, 0x57, 0x41, 0x56, 0x41])), "not retired");
        assert!(freeable(0x2000, true, 0x1000, Some([0x41, 0x57, 0x41, 0x56, 0x41])));
        assert!(freeable(0x3000, true, 0x1000, Some(into)), "jumps elsewhere");
        assert!(freeable(0x2000, true, 0x1000, None), "site unreadable");
    }

    #[test]
    fn alloc_retire_free_round_trip() {
        // a real page near a local static, retired and freed
        static HERE: u8 = 0;
        let site = &HERE as *const u8 as u64;
        let Some(at) = alloc_near(site) else { return };
        assert!(pages().iter().any(|p| p.at == at && !p.retired));
        retire(site);
        free_retired();
        assert!(!pages().iter().any(|p| p.at == at));
    }

    #[test]
    fn retire_page_marks_only_that_page() {
        // two real pages for one site: retiring one leaves the other in use
        static HERE2: u8 = 0;
        let site = &HERE2 as *const u8 as u64;
        let (Some(a), Some(b)) = (alloc_near(site), alloc_near(site)) else { return };
        assert_ne!(a, b);
        assert!(retire_page(a));
        assert!(!retire_page(1), "unknown page");
        let state = |at| pages().iter().find(|p| p.at == at).map(|p| p.retired);
        assert_eq!((state(a), state(b)), (Some(true), Some(false)));
        free_retired();
        assert_eq!((state(a), state(b)), (None, Some(false)), "only the retired page is freed");
        retire(site);
        free_retired();
        assert_eq!(state(b), None);
    }
}
