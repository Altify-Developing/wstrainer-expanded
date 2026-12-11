// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::locate::Game;
use crate::log;
use crate::mem::read;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

pub const PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
pub const IS_WAYPOINT_ACTIVE: u64 = 0x3954_A11B_DFD4_E440;
pub const GET_WAYPOINT_COORDS: u64 = 0x3C08_78C4_D64C_F2F8;
pub const GET_CLOSEST_VEHICLE: u64 = 0xC9BA_E7E4_AD0B_A2FC;
pub const GET_VEHICLE_ENGINE_HEALTH: u64 = 0xBC4D_DF7E_6F24_0053;
pub const GET_VEHICLE_PETROL_TANK_HEALTH: u64 = 0x92AF_6741_E1A5_64CA;
pub const SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D;
pub const SET_VEHICLE_ON_GROUND_PROPERLY: u64 = 0xFE1F_80AD_8D9C_CCDA;
pub const ACTIVATE_PHYSICS: u64 = 0x0F1D_F8CF_8EFC_EE52;
pub const IS_VEHICLE_DRIVEABLE: u64 = 0xF09D_8C86_4792_D64E;
pub const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
pub const SET_ENTITY_COORDS: u64 = 0xF9F5_FD94_F97B_C258;
pub const GET_ID_OF_THIS_THREAD: u64 = 0x9410_969F_AAAD_A3CB;

const EXPECT: u64 = u64::from_le_bytes([0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83]);
const PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30];

static HANDLERS: OnceLock<HashMap<u64, u64>> = OnceLock::new();
static GAME_BASE: AtomicU64 = AtomicU64::new(0);

pub fn game_base() -> u64 {
    GAME_BASE.load(Ordering::SeqCst)
}

type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

/// (thread id or 0, want, job number, job). The job number lets a timed-out call_in take back
/// only its own job, never another caller's queued for the same thread and want.
type Affine = (u64, fn() -> bool, u64, Box<dyn FnOnce(u64) + Send>);
static AFFINE_NEXT: AtomicU64 = AtomicU64::new(1);
static AFFINE: Mutex<Vec<Affine>> = Mutex::new(Vec::new());
static AT: AtomicU64 = AtomicU64::new(0);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static ELECTED: AtomicU64 = AtomicU64::new(u64::MAX);
static ELECTED_SEEN: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// When the elected script thread last ran our hook, in ms on `clock_ms` (0 = never).
static SEEN_MS: AtomicU64 = AtomicU64::new(0);
/// After this long without a script frame the game is not running scripts at all (title screen,
/// a loading screen, a prompt that pauses the game): `call_for` then answers None at once.
const SILENT_MS: u64 = 3000;

fn clock_ms() -> u64 {
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// Whether a job that may be dropped should not even be queued: no script frame for `SILENT_MS`
/// (or none yet). `seen` and `now` are on `clock_ms`.
pub(crate) fn silent(seen: u64, now: u64) -> bool {
    seen == 0 || now.saturating_sub(seen) >= SILENT_MS
}

thread_local! {
    /// Set while this thread is inside our hook (queued jobs and the per-frame work run there).
    static ON_SCRIPT: Cell<bool> = const { Cell::new(false) };
}

#[repr(C)]
struct Ctx {
    args: *mut u64,
    ret: *mut u64,
    argc: i32,
    retc: i32,
}

fn scan(base: u64) -> HashMap<u64, u64> {
    let mut ids: HashMap<u64, u64> = HashMap::new();
    let mut dup = std::collections::HashSet::new();
    let Some((t0, t1)) = crate::natives::text_range(base) else { return ids };
    let Some(pe) = read::<u32>(base + 0x3c).map(u64::from) else { return ids };
    let (Some(pd), Some(size)) = (read::<u32>(base + pe + 24 + 112 + 24), read::<u32>(base + pe + 24 + 112 + 28)) else { return ids };
    let Some(table) = crate::mem::read_bytes(base + u64::from(pd), size as usize) else { return ids };
    for e in table.chunks_exact(12) {
        let (b, end) = (base + u64::from(u32::from_le_bytes(e[0..4].try_into().unwrap())), base + u64::from(u32::from_le_bytes(e[4..8].try_into().unwrap())));
        if b < t0 || end > t1 || end - b < 0x10 {
            continue;
        }
        let Some(f) = crate::mem::read_bytes(b, (end - b).min(0x50) as usize) else { continue };
        let Some(q) = f.windows(4).position(|w| w == [0x83, 0x79, 0x10, 0x00]) else { continue };
        let mut tgt = None;
        for k in q + 4..(q + 16).min(f.len().saturating_sub(6)) {
            if f[k] == 0x78 {
                tgt = Some((b + k as u64 + 2).wrapping_add(f[k + 1] as i8 as i64 as u64));
                break;
            }
            if f[k] == 0x0f && f[k + 1] == 0x88 {
                tgt = Some((b + k as u64 + 6).wrapping_add(i32::from_le_bytes(f[k + 2..k + 6].try_into().unwrap()) as i64 as u64));
                break;
            }
        }
        let Some(t) = tgt.filter(|&t| t >= t0 && t + 24 <= t1) else { continue };
        let Some(c) = crate::mem::read_bytes(t, 24) else { continue };
        if let Some(k) = (0..14).find(|&k| (c[k] == 0x48 || c[k] == 0x49) && (0xb8..=0xbf).contains(&c[k + 1])) {
            let id = u64::from_le_bytes(c[k + 2..k + 10].try_into().unwrap());
            if ids.insert(id, b).is_some() {
                dup.insert(id);
            }
        }
    }
    for d in dup {
        ids.remove(&d);
    }
    ids
}

extern "system" fn on_tick() {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    if OPEN.load(Ordering::SeqCst) && BUSY.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        ON_SCRIPT.with(|c| c.set(true));
        let t0 = std::time::Instant::now();
        crate::guard("script thread tick", || {
            if elected() {
                let jobs = QUEUE.try_lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
                for j in jobs {
                    j();
                }
                crate::toggles::tick();
                crate::combat::frame();
                crate::padmenu::frame();
                crate::character::tick();
                crate::worldx::frame();
                crate::freeroam::frame();
                crate::guard("plugin frame", crate::plugin::frame);
            }
            run_affine();
            crate::people::tick();
        });
        crate::perf::SCRIPT_FRAME.add(t0.elapsed().as_nanos() as u64);
        ON_SCRIPT.with(|c| c.set(false));
        BUSY.store(false, Ordering::SeqCst);
    }
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
}

fn run_affine() {
    let (id, mine) = {
        let Ok(mut q) = AFFINE.try_lock() else { return };
        if q.is_empty() {
            return;
        }
        let Some(id) = native(GET_ID_OF_THIS_THREAD, &[]).map(|r| r[0] as u32 as u64) else { return };
        let all = std::mem::take(&mut *q);
        let (mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(t, want, _, _)| *t == id || (*t == 0 && want()));
        *q = rest;
        (id, mine.into_iter().map(|(_, _, _, j)| j).collect::<Vec<_>>())
    };
    for j in mine {
        j(id);
    }
}

pub fn call_in<R: Send + 'static>(thread: u64, want: fn() -> bool, wait: Duration, f: impl FnOnce() -> R + Send + 'static) -> Option<(R, u64)> {
    if !OPEN.load(Ordering::SeqCst) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let n = AFFINE_NEXT.fetch_add(1, Ordering::Relaxed);
    AFFINE.lock().unwrap().push((thread, want, n, Box::new(move |id| {
        let _ = tx.send((f(), id));
    })));
    let r = rx.recv_timeout(wait).ok();
    if r.is_none() {
        // only our own job: another caller's job for the same thread and want stays queued
        AFFINE.lock().unwrap().retain(|(_, _, k, _)| *k != n);
    }
    r
}

fn elected() -> bool {
    let Some(id) = native(GET_ID_OF_THIS_THREAD, &[]).map(|r| r[0] as u32 as u64) else { return false };
    let Ok(mut seen) = ELECTED_SEEN.try_lock() else { return false };
    let now = std::time::Instant::now();
    let cur = ELECTED.load(Ordering::SeqCst);
    if cur == id || cur == u64::MAX || seen.is_none_or(|t| now - t > Duration::from_secs(1)) {
        if cur != id {
            log!("scriptthread: running in game script thread {id}");
        }
        ELECTED.store(id, Ordering::SeqCst);
        *seen = Some(now);
        SEEN_MS.store(clock_ms(), Ordering::Relaxed);
        return true;
    }
    false
}

fn trampoline(back: u64) -> Vec<u8> {
    let mut c = vec![0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53];
    c.extend([0x48, 0x83, 0xec, 0x60]);
    for n in 0..6u8 {
        c.extend([0xf3, 0x0f, 0x7f, 0x44 | (n << 3), 0x24, n * 0x10]);
    }
    c.extend([0x48, 0x83, 0xec, 0x20]);
    c.extend([0x48, 0xb8]);
    c.extend((on_tick as extern "system" fn() as usize as u64).to_le_bytes());
    c.extend([0xff, 0xd0]);
    c.extend([0x48, 0x83, 0xc4, 0x20]);
    for n in 0..6u8 {
        c.extend([0xf3, 0x0f, 0x6f, 0x44 | (n << 3), 0x24, n * 0x10]);
    }
    c.extend([0x48, 0x83, 0xc4, 0x60]);
    c.extend([0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58]);
    c.extend(PROLOGUE);
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    c
}

pub fn install(g: &Game) {
    GAME_BASE.store(g.base, Ordering::SeqCst);
    POOL_TABLE.store(g.base + g.build.offsets.entity_pools, Ordering::SeqCst);
    let h = HANDLERS.get_or_init(|| scan(g.base));
    let Some(&site) = h.get(&PLAYER_PED_ID) else { return log!("scriptthread: {} commands bound, PLAYER_PED_ID not among them", h.len()) };
    if crate::vmhook::patch(site, EXPECT, trampoline, 2) {
        AT.store(site, Ordering::SeqCst);
        OPEN.store(true, Ordering::SeqCst);
    }
    log!("scriptthread: {} commands bound, hook {}", h.len(), OPEN.load(Ordering::SeqCst));
}

/// stress.rs: whether the code hook is in.
pub fn hooked() -> bool {
    AT.load(Ordering::SeqCst) != 0
}

pub fn remove() {
    OPEN.store(false, Ordering::SeqCst);
    let site = AT.swap(0, Ordering::SeqCst);
    if site != 0 {
        unsafe { crate::vmhook::store_code(site, EXPECT) };
    }
    std::thread::sleep(Duration::from_millis(200));
    while IN_FLIGHT.load(Ordering::SeqCst) != 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    // nothing can be in the stub now: its page may be freed at the end of the unload
    crate::vmhook::retire(site);
    QUEUE.lock().unwrap().clear();
    AFFINE.lock().unwrap().clear();
}

/// True while the hook is installed and takes jobs (false before install, after remove, in tests).
pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

/// Unload nudge: jobs run only on the elected game script thread, and another thread takes over
/// only after the elected one has been silent for 1 s. Forgetting the election lets the next
/// script thread that reaches the hook run the queue at once (the per-frame work moves with it,
/// as on a normal takeover). It cannot make an idle game run scripts.
pub fn reelect() {
    ELECTED.store(u64::MAX, Ordering::SeqCst);
}

pub fn call<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    if !OPEN.load(Ordering::SeqCst) {
        return None;
    }
    if let Some(want) = ROUTE.with(Cell::get) {
        return call_in(0, want, Duration::from_secs(5), f).map(|r| r.0);
    }
    let (tx, rx) = mpsc::channel();
    QUEUE.lock().unwrap().push(Box::new(move || {
        let _ = tx.send(f());
    }));
    rx.recv_timeout(Duration::from_secs(5)).ok()
}

thread_local! {
    /// While set on this (non-script) thread, `call` runs its jobs on the script thread that
    /// `want` picks instead of ours (see `routed`).
    static ROUTE: Cell<Option<fn() -> bool>> = const { Cell::new(None) };
}

/// Runs `f` with every `call` it makes routed to the script thread `want` picks: for code that
/// tasks a ped another script thread owns (the game ignores tasks from any other thread).
pub fn routed<R>(want: fn() -> bool, f: impl FnOnce() -> R) -> R {
    let old = ROUTE.with(|c| c.replace(Some(want)));
    let r = f();
    ROUTE.with(|c| c.set(old));
    r
}

/// True on a game script thread inside our hook: a job queued with `call` from here would only
/// run on a later frame, after `call` had given up waiting for it.
pub fn on_script_thread() -> bool {
    ON_SCRIPT.with(Cell::get)
}

/// Tests: act as if on (or off) the script thread on this thread.
#[cfg(test)]
pub(crate) fn pretend_script_thread(on: bool) {
    ON_SCRIPT.with(|c| c.set(on));
}

/// As `call`, but runs `f` at once when already on the script thread instead of queueing it and
/// waiting (up to 5 s) for a frame that cannot come while this one is still running.
pub fn run<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    if on_script_thread() {
        return Some(f());
    }
    call(f)
}

/// Wait for repeating worker-tick reads (menu context, ESP, HUD, larp context, world ticks): the
/// next tick asks again, so a stalled script thread costs the menu at most this, not 5 s.
pub const POLL: Duration = Duration::from_secs(1);

/// Queues `f` for the next script frame and returns at once, without its answer: for reads whose
/// answer can wait for a later tick. False when no script runs to take it (nothing queued).
pub fn post(f: impl FnOnce() + Send + 'static) -> bool {
    if !OPEN.load(Ordering::SeqCst) || silent(SEEN_MS.load(Ordering::Relaxed), clock_ms()) {
        return false;
    }
    QUEUE.lock().unwrap().push(Box::new(f));
    true
}

/// As `call`, but waits at most `wait`. A job not started by then is dropped instead of
/// running later (its inputs, e.g. ped pointers, may be stale by then).
pub fn call_for<R: Send + 'static>(wait: Duration, f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    if !OPEN.load(Ordering::SeqCst) {
        return None;
    }
    // the game runs no scripts right now: waiting would only hold the caller (the worker's
    // sections each waited their full time on the title screen, a tick took up to 8 s)
    if silent(SEEN_MS.load(Ordering::Relaxed), clock_ms()) {
        return None;
    }
    let live = std::sync::Arc::new(AtomicBool::new(true));
    let alive = live.clone();
    let (tx, rx) = mpsc::channel();
    QUEUE.lock().unwrap().push(Box::new(move || {
        if alive.swap(false, Ordering::SeqCst) {
            let _ = tx.send(f());
        }
    }));
    let r = rx.recv_timeout(wait).ok();
    if r.is_none() && !live.swap(false, Ordering::SeqCst) {
        // it started just as we gave up: take its answer
        return rx.recv_timeout(Duration::from_secs(5)).ok();
    }
    r
}

pub fn native(id: u64, args: &[u64]) -> Option<[u64; 4]> {
    let &h = HANDLERS.get()?.get(&id)?;
    let mut a = [0u64; 32];
    a[..args.len()].copy_from_slice(args);
    let mut ret = [0u64; 16];
    let mut ctx = Ctx { args: a.as_mut_ptr(), ret: ret.as_mut_ptr(), argc: args.len() as i32, retc: 4 };
    let f: unsafe extern "system" fn(*mut Ctx) = unsafe { std::mem::transmute(h) };
    unsafe { f(&mut ctx) };
    Some([ret[0], ret[1], ret[2], ret[3]])
}

/// The command id whose bound handler sits at game rva `rva` (the decompiler's `rva_XXXXXXXX`
/// names are handler addresses), or None if no bound command has that handler.
pub fn id_at_rva(rva: u64) -> Option<u64> {
    let at = game_base().checked_add(rva)?;
    HANDLERS.get()?.iter().find(|&(_, &h)| h == at).map(|(&id, _)| id)
}

pub fn cmd(id: u64, args: &[u64]) -> Option<[u64; 4]> {
    let args = args.to_vec();
    call(move || native(id, &args)).flatten()
}

pub fn entity_cmd(base: u64, ent: u64, id: u64, rest: &[u64]) -> Option<[u64; 4]> {
    let rest = rest.to_vec();
    call(move || {
        let h = handle_of(base, ent);
        if h[0] == 0 {
            return None;
        }
        native(id, &[&h[..], &rest].concat())
    })
    .flatten()
}

pub fn v3(p: [f32; 3]) -> [u64; 2] {
    [u64::from(p[0].to_bits()) | (u64::from(p[1].to_bits()) << 32), u64::from(p[2].to_bits())]
}

pub fn to_v3(r: &[u64]) -> [f32; 3] {
    [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)]
}

/// Address of the game's entity pool table (entity_pools[0]); 0 until install.
static POOL_TABLE: AtomicU64 = AtomicU64::new(0);
/// The vehicle (2), ped (3) and object (4) pools: same header layout (people::PedPool).
const CHECKED_POOLS: [u64; 3] = [2, 3, 4];
/// Stale addresses refused by handle_of (logged for the first few).
static REFUSED: AtomicUsize = AtomicUsize::new(0);

/// Where `ent` falls in a pool of `cap` slots of `stride` bytes at `storage`: None = outside the
/// pool, Some(None) = inside but not on a slot start, Some(Some(i)) = slot i.
fn slot_index(storage: u64, stride: u64, cap: u32, ent: u64) -> Option<Option<u64>> {
    if storage == 0 || stride == 0 || ent < storage || ent >= storage + stride * u64::from(cap) {
        return None;
    }
    let off = ent - storage;
    Some((off % stride == 0).then_some(off / stride))
}

/// False when `ent` lies in the vehicle, ped or object pool's storage but its slot is free (the
/// entity was deleted or streamed out) or it is not a slot start. True otherwise, including
/// addresses outside every pool (the check only refuses what it can prove stale).
pub fn slot_live(ent: u64) -> bool {
    let table = POOL_TABLE.load(Ordering::Relaxed);
    if table == 0 {
        return true;
    }
    let ptr = |a: u64| read::<u64>(a).filter(|&v| crate::mem::ptr_ok(v)).unwrap_or(0);
    for n in CHECKED_POOLS {
        let pool = ptr(table + n * 8);
        if pool == 0 {
            continue;
        }
        let (storage, stride, cap) = (ptr(pool), u64::from(read::<u32>(pool + 8).unwrap_or(0)), read::<u32>(pool + 0xc).unwrap_or(0));
        match slot_index(storage, stride, cap, ent) {
            None => continue,
            Some(None) => return false,
            Some(Some(i)) => {
                let (flags, occ) = (ptr(pool + 0x28), read::<u32>(pool + 0x30).unwrap_or(0));
                return flags != 0 && occ != 0 && read::<u32>(flags + i * 4).is_some_and(|f| f & occ == occ);
            }
        }
    }
    true
}

/// Script handle of the entity at `ent`, or [0, 0] when the address is 0 or names a freed pool
/// slot. A stale address made the game's handle lookup return a dead object, and the next native
/// on it (GET_ENTITY_MODEL in the partner scans) crashed in its type check at larp-image+0xc5169d.
pub fn handle_of(base: u64, ent: u64) -> [u64; 2] {
    if ent == 0 || !slot_live(ent) {
        let n = REFUSED.fetch_add(1, Ordering::Relaxed);
        if ent != 0 && (n < 10 || n % 500 == 0) {
            log!("scriptthread: handle_of({ent:#x}) refused, the entity is gone (stale address #{})", n + 1);
        }
        return [0, 0];
    }
    let mut h = [0u64; 2];
    let f: unsafe extern "system" fn(u64, *mut [u64; 2], i32) = unsafe { std::mem::transmute(base + 0x002a_6520) };
    unsafe { f(ent, &mut h, 2) };
    h
}

pub const SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER: u64 = 0x12C6_863A_44A5_C057;
pub const SET_VEHICLE_DOORS_LOCKED: u64 = 0xF8A2_AA26_6908_7595;
pub const SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS: u64 = 0x56B7_0723_DC7E_6882;
pub const SET_VEHICLE_TINT_RGB: u64 = 0xF572_D40E_6E37_C972;
pub const IS_PED_IN_VEHICLE: u64 = 0xD864_4624_5C11_B5F8;
pub const IS_PED_SITTING_IN_ANY_VEHICLE: u64 = 0x1246_0107_7D95_5A79;

#[cfg(test)]
mod tests {
    #[test]
    fn droppable_jobs_are_not_queued_while_the_game_runs_no_scripts() {
        assert!(super::silent(0, 5), "no script frame yet");
        assert!(!super::silent(1000, 1000 + super::SILENT_MS - 1), "a hitch");
        assert!(super::silent(1000, 1000 + super::SILENT_MS));
        assert!(!super::silent(2000, 1000), "the clock read before the frame's stamp");
    }

    use super::*;

    #[test]
    fn slot_index_finds_slot_starts_only() {
        assert_eq!(slot_index(0x1000, 0x100, 4, 0x0fff), None);
        assert_eq!(slot_index(0x1000, 0x100, 4, 0x1400), None, "one past the last slot");
        assert_eq!(slot_index(0x1000, 0x100, 4, 0x1000), Some(Some(0)));
        assert_eq!(slot_index(0x1000, 0x100, 4, 0x1300), Some(Some(3)));
        assert_eq!(slot_index(0x1000, 0x100, 4, 0x1340), Some(None));
        assert_eq!(slot_index(0, 0x100, 4, 0x40), None);
        assert_eq!(slot_index(0x1000, 0, 4, 0x1000), None);
    }

    #[test]
    fn handle_of_refuses_null() {
        assert_eq!(handle_of(0, 0), [0, 0]);
    }

    #[test]
    fn post_queues_nothing_without_the_hook() {
        assert!(!post(|| {}), "no hook in tests: nothing would take it");
        assert!(QUEUE.lock().unwrap().is_empty());
    }

    /// cargo test --release -- --ignored --nocapture worker_wait_for_a_script_read (alone: it
    /// opens the queue): what the worker waits for one script thread read with the game's script
    /// frames 33 ms apart (30 fps), waited for as larp's context check did and posted as now.
    #[test]
    #[ignore]
    fn worker_wait_for_a_script_read() {
        OPEN.store(true, Ordering::SeqCst);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let frames = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(33));
                    SEEN_MS.store(clock_ms(), Ordering::Relaxed);
                    let jobs = std::mem::take(&mut *QUEUE.lock().unwrap());
                    jobs.into_iter().for_each(|j| j());
                }
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        let n = 20;
        let t = std::time::Instant::now();
        for _ in 0..n {
            assert_eq!(call_for(POLL, || 7), Some(7));
        }
        let waited = t.elapsed().as_secs_f64() * 1e3 / f64::from(n);
        let t = std::time::Instant::now();
        for _ in 0..n {
            assert!(post(|| {}));
        }
        let posted = t.elapsed().as_secs_f64() * 1e3 / f64::from(n);
        stop.store(true, Ordering::SeqCst);
        frames.join().unwrap();
        OPEN.store(false, Ordering::SeqCst);
        println!("worker time for one script read: {waited:.1} ms waited, {posted:.4} ms posted");
        assert!(posted < 1.0 && waited > 5.0);
    }

    #[test]
    fn run_on_the_script_thread_does_not_queue() {
        // tests have no hook: off the script thread a job cannot run, on it it runs at once
        assert!(!on_script_thread());
        assert_eq!(run(|| 5), None);
        ON_SCRIPT.with(|c| c.set(true));
        assert_eq!(run(|| 5), Some(5));
        assert!(QUEUE.lock().unwrap().is_empty());
        ON_SCRIPT.with(|c| c.set(false));
    }
}
