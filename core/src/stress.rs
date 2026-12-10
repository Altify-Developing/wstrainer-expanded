// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//! Long-session stress test (dev command `stress`), for finding leaks and crashes in a live round.
//!
//! `stress spawn [n] [seconds]`: each cycle spawns n ambient people (cap 64), n props (cap 200)
//! and n/8 vehicles (at least 1, cap 8) around you through the mod's own spawn paths, holds them
//! a moment and deletes them all again.
//! `stress toggle [n] [seconds]`: each cycle runs n rounds (cap 50) of existing features on and
//! off: freeze time, a weather, a body size slider on you, clothes off / on, wet skin on / clear,
//! a Director prop placed / deleted. Everything is put back at the end of a round.
//! `stress reload [n] [seconds]`: spawns nothing; samples every n seconds (1..60) so a hot reload
//! done meanwhile shows up as `unload` / `load` rows with their thread, hook and handle counts.
//! `stress status`, `stress stop`.
//!
//! One row per cycle in stress.tsv beside the log (HEADER). Everything the run spawned is deleted
//! on stop, at the end, on unload (lib.rs ws_stop) and when a step panics. The run stops by itself
//! when the process working set grows more than GROWTH_LIMIT_MB over its start.

use crate::locate::Game;
use crate::log;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_PEDS: usize = 64;
pub const MAX_PROPS: usize = 200;
pub const MAX_VEHICLES: usize = 8;
pub const MAX_ROUNDS: usize = 50;
pub const MAX_SECS: u64 = 4 * 3600;
pub const DEFAULT_N: usize = 8;
pub const DEFAULT_SECS: u64 = 600;
/// Working-set growth over the run's start that stops the run.
pub const GROWTH_LIMIT_MB: u64 = 3072;
/// Entities made or deleted per worker tick.
const BATCH: usize = 8;
const TICK: Duration = Duration::from_millis(250);
const HOLD: Duration = Duration::from_secs(3);
const LOG_FILE: &str = "stress.tsv";
pub(crate) const USAGE: &str = "stress spawn|toggle|reload [n] [seconds] | status | stop";

pub const HEADER: [&str; 12] = ["time", "scenario", "cycle", "entities", "own", "mod_threads", "proc_threads", "handles", "hooks", "ws_mb", "private_mb", "errors"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scenario {
    Spawn,
    Toggle,
    Reload,
}

impl Scenario {
    pub fn word(self) -> &'static str {
        match self {
            Scenario::Spawn => "spawn",
            Scenario::Toggle => "toggle",
            Scenario::Reload => "reload",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Start { sc: Scenario, n: usize, secs: u64 },
    Status,
    Stop,
}

/// The words after `stress`. n and seconds are clamped to their caps (n at least 1).
pub fn parse(w: &[&str]) -> Result<Cmd, String> {
    let sc = match w.first().copied() {
        Some("status") if w.len() == 1 => return Ok(Cmd::Status),
        Some("stop") if w.len() == 1 => return Ok(Cmd::Stop),
        Some("spawn") => Scenario::Spawn,
        Some("toggle") => Scenario::Toggle,
        Some("reload") => Scenario::Reload,
        _ => return Err(USAGE.into()),
    };
    if w.len() > 3 {
        return Err(USAGE.into());
    }
    let n = match w.get(1) {
        Some(s) => s.parse::<usize>().map_err(|_| format!("stress: bad n {s}"))?,
        None => DEFAULT_N,
    };
    let secs = match w.get(2) {
        Some(s) => s.parse::<u64>().map_err(|_| format!("stress: bad seconds {s}"))?,
        None => DEFAULT_SECS,
    };
    Ok(Cmd::Start { sc, n: cap_n(sc, n), secs: secs.clamp(1, MAX_SECS) })
}

/// n within the scenario's cap: people per cycle (spawn), rounds per cycle (toggle), seconds
/// between samples (reload).
pub fn cap_n(sc: Scenario, n: usize) -> usize {
    match sc {
        Scenario::Spawn => n.clamp(1, MAX_PROPS),
        Scenario::Toggle => n.clamp(1, MAX_ROUNDS),
        Scenario::Reload => n.clamp(1, 60),
    }
}

/// How many of each kind one spawn cycle makes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plan {
    pub peds: usize,
    pub props: usize,
    pub vehicles: usize,
}

pub fn plan(sc: Scenario, n: usize) -> Plan {
    match sc {
        Scenario::Spawn => Plan { peds: n.clamp(1, MAX_PEDS), props: n.clamp(1, MAX_PROPS), vehicles: n.div_ceil(8).clamp(1, MAX_VEHICLES) },
        _ => Plan { peds: 0, props: 0, vehicles: 0 },
    }
}

pub fn over_limit(base_ws: u64, now_ws: u64) -> bool {
    now_ws > base_ws.saturating_add(GROWTH_LIMIT_MB << 20)
}

/// Vehicle model hashes of a vehicles.txt text (`hash name|...` per line).
pub fn parse_vehicles(text: &str) -> Vec<u64> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| u64::from_str_radix(l.split(' ').next()?.trim().trim_start_matches("0x"), 16).ok())
        .filter(|&h| h != 0)
        .collect()
}

/// What one row reports about the process and the mod.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Sample {
    pub entities: usize,
    pub own: usize,
    pub mod_threads: usize,
    pub proc_threads: usize,
    pub handles: u32,
    pub hooks: usize,
    pub ws: u64,
    pub private: u64,
}

fn clean(s: &str) -> String {
    let s = s.replace(['\t', '\r', '\n'], " ");
    if s.chars().count() > 300 { s.chars().take(297).collect::<String>() + "..." } else { s }
}

/// One stress.tsv line, HEADER columns.
pub fn row(time: u64, scenario: &str, cycle: u64, s: &Sample, errors: &[String]) -> String {
    let mb = |b: u64| format!("{:.1}", b as f64 / (1024.0 * 1024.0));
    let err = if errors.is_empty() { "-".to_string() } else { clean(&errors.join("; ")) };
    [
        time.to_string(),
        clean(scenario),
        cycle.to_string(),
        s.entities.to_string(),
        s.own.to_string(),
        s.mod_threads.to_string(),
        s.proc_threads.to_string(),
        s.handles.to_string(),
        s.hooks.to_string(),
        mb(s.ws),
        mb(s.private),
        err,
    ]
    .join("\t")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn write_line(text: &str) {
    use std::io::Write;
    let Some(p) = crate::log::beside(LOG_FILE) else { return };
    let new = !p.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        if new {
            let _ = writeln!(f, "{}", HEADER.join("\t"));
        }
        let _ = writeln!(f, "{text}");
    }
}

// ---- process numbers (Win32) ----

/// Working set and private bytes of this process.
pub fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb) };
    if ok == 0 { (0, 0) } else { (c.WorkingSetSize as u64, c.PrivateUsage as u64) }
}

fn handle_count() -> u32 {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let mut n = 0u32;
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
    n
}

/// Address range of the module this code is in (the mod's DLL; the test exe under cargo test).
fn own_module() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW};
    let mut h = std::ptr::null_mut();
    let at = own_module as *const () as *const u16;
    if unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, at, &mut h) } == 0 || h.is_null() {
        return None;
    }
    let base = h as u64;
    // our own mapped image: its PE header is readable
    let nt = base + u64::from(unsafe { *((base + 0x3c) as *const u32) });
    let size = u64::from(unsafe { *((nt + 0x50) as *const u32) });
    Some((base, base + size))
}

/// Threads of this process, and how many of them start inside the mod's module.
fn threads() -> (usize, usize) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next};
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenThread, THREAD_QUERY_INFORMATION};
    type QueryFn = unsafe extern "system" fn(*mut core::ffi::c_void, u32, *mut core::ffi::c_void, u32, *mut u32) -> i32;
    const THREAD_QUERY_SET_WIN32_START_ADDRESS: u32 = 9;
    let range = own_module();
    let query: Option<QueryFn> = unsafe {
        let nt = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        if nt.is_null() { None } else { GetProcAddress(nt, c"NtQueryInformationThread".as_ptr().cast()).map(|f| std::mem::transmute::<_, QueryFn>(f)) }
    };
    let pid = unsafe { GetCurrentProcessId() };
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return (0, 0);
    }
    let (mut all, mut mine) = (0, 0);
    let mut e: THREADENTRY32 = unsafe { std::mem::zeroed() };
    e.dwSize = size_of::<THREADENTRY32>() as u32;
    let mut more = unsafe { Thread32First(snap, &mut e) } != 0;
    while more {
        if e.th32OwnerProcessID == pid {
            all += 1;
            if let (Some((lo, hi)), Some(q)) = (range, query) {
                let h = unsafe { OpenThread(THREAD_QUERY_INFORMATION, 0, e.th32ThreadID) };
                if !h.is_null() {
                    let mut start = 0u64;
                    let st = unsafe { q(h, THREAD_QUERY_SET_WIN32_START_ADDRESS, (&raw mut start).cast(), 8, std::ptr::null_mut()) };
                    if st >= 0 && (lo..hi).contains(&start) {
                        mine += 1;
                    }
                    unsafe { CloseHandle(h) };
                }
            }
        }
        more = unsafe { Thread32Next(snap, &mut e) } != 0;
    }
    unsafe { CloseHandle(snap) };
    (all, mine)
}

/// Code hooks the mod has in the game right now.
fn hooks() -> usize {
    [crate::gamethread::hooked(), crate::scriptthread::hooked(), crate::bodyscale::hooked(), crate::jiggle::hooked()].iter().filter(|&&b| b).count() + crate::race::sites()
}

/// Entities the mod keeps track of: Director items, spawn records, bodyguards, plus `own`.
fn sample(own: usize) -> Sample {
    let (ws, private) = memory();
    let (proc_threads, mod_threads) = threads();
    let tracked = crate::director::item_count() + crate::spawn::ours().len() + crate::people::guards().len();
    Sample { entities: tracked + own, own, mod_threads, proc_threads, handles: handle_count(), hooks: hooks(), ws, private }
}

/// Load / unload rows (lib.rs ws_start / ws_stop, dev only): a hot reload shows up as an
/// `unload` row (after every thread is joined and hook removed: mod_threads and hooks should be
/// 0) followed by a `load` row.
pub fn mark(what: &str) {
    if crate::log::dev() {
        write_line(&row(now_secs(), what, 0, &sample(0), &[]));
    }
}

// ---- the run ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Peds,
    Props,
    Vehicles,
    Hold,
    Delete,
    Toggle(usize),
    Row,
}

/// Toggle scenario: one step per tick, in this order; each pair leaves things as they were.
const TOGGLE_STEPS: usize = 11;

#[derive(Default)]
struct Own {
    peds: Vec<[u64; 2]>,
    props: Vec<u64>,
    vehicles: Vec<u64>,
    /// Freeze time of day as it was before we flipped it.
    freeze_was: Option<bool>,
    weather: bool,
    clothes_were: Option<bool>,
    /// Body slider position before we moved it.
    body_was: Option<usize>,
    skin: bool,
    dir_ent: Option<u64>,
}

impl Own {
    fn count(&self) -> usize {
        self.peds.len() + self.props.len() + self.vehicles.len() + usize::from(self.dir_ent.is_some())
    }
}

struct Run {
    g: Game,
    sc: Scenario,
    n: usize,
    plan: Plan,
    cycle: u64,
    stage: Stage,
    next: Instant,
    start: Instant,
    end: Instant,
    base_ws: u64,
    own: Own,
    errors: Vec<String>,
    ped_models: Vec<u64>,
    prop_models: Vec<u64>,
    veh_models: Vec<u64>,
    made: usize,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

fn run_lock() -> std::sync::MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// devcmd `stress ...`.
pub fn devcmd(g: &Game, w: &[&str]) -> String {
    match parse(w) {
        Ok(Cmd::Stop) => stop("stopped"),
        Ok(Cmd::Status) => match &*run_lock() {
            Some(r) => format!("stress: {} cycle {} ({:?}), {} own entities, {} s left", r.sc.word(), r.cycle, r.stage, r.own.count(), r.end.saturating_duration_since(Instant::now()).as_secs()),
            None => "stress: not running".into(),
        },
        Ok(Cmd::Start { sc, n, secs }) => start(g, sc, n, secs),
        Err(e) => e,
    }
}

fn start(g: &Game, sc: Scenario, n: usize, secs: u64) -> String {
    if run_lock().is_some() {
        return "stress: already running (stress stop)".into();
    }
    if crate::pedtest::running() {
        return "stress: pedtest is running".into();
    }
    let ped_models: Vec<u64> = crate::props::data_text("ped-models.tsv").map(|t| crate::pedtest::parse_models(&t).into_iter().map(|m| m.key).collect()).unwrap_or_default();
    let prop_models: Vec<u64> = crate::props::list().into_iter().map(|p| p.1).collect();
    let veh_models = crate::props::data_text("vehicles.txt").map(|t| parse_vehicles(&t)).unwrap_or_default();
    if sc == Scenario::Spawn && (ped_models.is_empty() || prop_models.is_empty()) {
        return "stress: no ped-models.tsv or props.txt to spawn from".into();
    }
    let now = Instant::now();
    let (base_ws, _) = memory();
    let plan = plan(sc, n);
    let first = match sc {
        Scenario::Spawn => Stage::Peds,
        Scenario::Toggle => Stage::Toggle(0),
        Scenario::Reload => Stage::Row,
    };
    *run_lock() = Some(Run { g: *g, sc, n, plan, cycle: 0, stage: first, next: now, start: now, end: now + Duration::from_secs(secs), base_ws, own: Own::default(), errors: Vec::new(), ped_models, prop_models, veh_models, made: 0 });
    log!("stress: start {} n {n} for {secs} s, plan {plan:?}", sc.word());
    format!("stress: {} n {n} for {secs} s (caps {MAX_PEDS} people, {MAX_PROPS} props, {MAX_VEHICLES} vehicles), log {LOG_FILE}", sc.word())
}

pub fn running() -> bool {
    run_lock().is_some()
}

/// Ends the run: deletes and puts back everything it made, writes a last row.
fn stop(why: &str) -> String {
    let Some(mut r) = run_lock().take() else { return "stress: not running".into() };
    let mut errs = std::mem::take(&mut r.errors);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cleanup(&r.g, &mut r.own))) {
        Ok(e) => errs.extend(e),
        Err(_) => errs.push("cleanup panicked (see log)".into()),
    }
    errs.push(why.to_string());
    write_line(&row(now_secs(), r.sc.word(), r.cycle, &sample(r.own.count()), &errs));
    log!("stress: {why} after {} cycles in {} s", r.cycle, r.start.elapsed().as_secs());
    format!("stress: {why} after {} cycles, {} left over", r.cycle, r.own.count())
}

/// Unload (lib.rs ws_stop, before the script thread closes).
pub fn shutdown() {
    if run_lock().is_some() {
        log!("unload: {}", stop("unload"));
    }
}

/// Deletes everything in `own` and undoes every toggle; returns what failed.
fn cleanup(g: &Game, o: &mut Own) -> Vec<String> {
    let mut errs = Vec::new();
    for p in o.peds.drain(..) {
        let out = crate::people::delete(p);
        if !out.contains("deleted") || out.contains("still") {
            errs.push(format!("ped delete: {out}"));
        }
    }
    let props = std::mem::take(&mut o.props);
    crate::spawn::release_many(&props);
    for v in o.vehicles.drain(..) {
        crate::spawn::delete_one(g, v);
    }
    undo_toggles(g, o, &mut errs);
    errs
}

fn undo_toggles(g: &Game, o: &mut Own, errs: &mut Vec<String>) {
    if let Some(was) = o.freeze_was.take()
        && crate::toggles::is_on(FREEZE_TIME) != was
    {
        crate::toggles::toggle(FREEZE_TIME);
    }
    if std::mem::take(&mut o.weather) {
        crate::toggles::set_weather(crate::toggles::WEATHER.load(std::sync::atomic::Ordering::Relaxed) as usize);
    }
    if let Some(was) = o.clothes_were.take()
        && crate::outfit::active() != was
    {
        crate::outfit::toggle(g);
    }
    if let Some(was) = o.body_was.take() {
        put_body_back(g, was);
    }
    if std::mem::take(&mut o.skin) {
        crate::bodyscale::skin(g, &["clear"]);
    }
    if let Some(e) = o.dir_ent.take()
        && !crate::director::delete_ent(g, e)
    {
        errs.push(format!("director item {e:#x} not found to delete"));
    }
}

const FREEZE_TIME: usize = 15;
/// Thighs, on you.
const BODY: usize = crate::bodyscale::ACTIONS + 3;

fn body_now() -> usize {
    crate::bodyscale::slider(BODY).0.unwrap_or(0)
}

fn put_body_back(g: &Game, was: usize) {
    for _ in 0..4 {
        let now = body_now();
        if now == was {
            break;
        }
        crate::bodyscale::step(g, BODY, now < was);
    }
}

/// Worker tick (dev): one step of the run when due. A panicking step ends the run and deletes
/// what it made right here instead of being retried every tick.
pub fn tick(_g: &Game) {
    let mut s = run_lock();
    let Some(r) = s.as_mut() else { return };
    if Instant::now() < r.next {
        return;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step(r))) {
        // a step may have set a later time itself (HOLD, the reload interval): keep that
        Ok(None) => r.next = later(r.next, Instant::now() + TICK),
        Ok(Some(why)) => {
            drop(s);
            stop(&why);
        }
        Err(e) => {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            r.errors.push(format!("panic in {:?}: {msg}", r.stage));
            drop(s);
            log!("stress: a step panicked: {}", stop("panic"));
        }
    }
}

/// The later of the time a step asked for and the next tick.
fn later(asked: Instant, tick: Instant) -> Instant {
    asked.max(tick)
}

/// Where the k-th entity of a cycle goes: a ring 8..20 m around you.
fn spot(p: [f32; 3], k: usize) -> [f32; 2] {
    let a = k as f32 * 2.399_963;
    let d = 8.0 + (k % 5) as f32 * 3.0;
    [p[0] + a.cos() * d, p[1] + a.sin() * d]
}

fn me(g: &Game) -> Option<[f32; 3]> {
    crate::game::player_ped(g).ok().and_then(crate::game::world_position)
}

/// Runs the due stage; Some(reason) ends the run.
fn step(r: &mut Run) -> Option<String> {
    let g = r.g;
    match r.stage {
        Stage::Peds => {
            let Some(p) = me(&g) else {
                r.errors.push("no player".into());
                // the next cycle starts its counts from 0 again
                r.made = 0;
                r.stage = Stage::Row;
                return None;
            };
            for _ in 0..BATCH {
                if r.made >= r.plan.peds {
                    break;
                }
                let k = r.made;
                let key = r.ped_models[(r.cycle as usize * r.plan.peds + k) % r.ped_models.len()];
                let xy = spot(p, k);
                let z = crate::spawn::ground_z(&g, xy[0], xy[1], p[2] + 3.0).map_or(p[2], |z| z + 1.0);
                let heading = (p[1] - xy[1]).atan2(p[0] - xy[0]).to_degrees() - 90.0;
                match crate::people::spawn_at(&g, key, [xy[0], xy[1], z], heading, 0) {
                    Ok(ped) => r.own.peds.push(ped),
                    Err(e) => r.errors.push(format!("ped {key:016x}: {e}")),
                }
                r.made += 1;
            }
            if r.made >= r.plan.peds {
                r.made = 0;
                r.stage = Stage::Props;
            }
        }
        Stage::Props => {
            let p = me(&g).unwrap_or([0.0; 3]);
            for _ in 0..BATCH {
                if r.made >= r.plan.props {
                    break;
                }
                let k = r.made;
                let hash = r.prop_models[(r.cycle as usize * r.plan.props + k) % r.prop_models.len()];
                let xy = spot(p, k + 3);
                match crate::spawn::model_by_hash(&g, hash) {
                    Some(model) => match crate::spawn::spawn_model(&g, model, [xy[0], xy[1], p[2] - 1.0], [0.0, 1.0]) {
                        Some(o) => r.own.props.push(o),
                        None => r.errors.push(format!("prop {hash:#x}: spawn failed")),
                    },
                    None => r.errors.push(format!("prop {hash:#x}: not in this build")),
                }
                r.made += 1;
            }
            if r.made >= r.plan.props {
                r.made = 0;
                if r.veh_models.is_empty() {
                    r.stage = Stage::Hold;
                    r.next = Instant::now() + HOLD;
                } else {
                    r.stage = Stage::Vehicles;
                }
            }
        }
        Stage::Vehicles => {
            if r.made < r.plan.vehicles {
                let p = me(&g).unwrap_or([0.0; 3]);
                let k = r.made;
                let hash = r.veh_models[(r.cycle as usize * r.plan.vehicles + k) % r.veh_models.len()];
                let xy = spot(p, k * 2 + 1);
                match crate::spawn::model_by_hash(&g, hash) {
                    Some(model) => match crate::spawn::spawn_vehicle_real(&g, model, [xy[0], xy[1], p[2] + 0.5], [1.0, 0.0]) {
                        Some(v) => r.own.vehicles.push(v),
                        None => r.errors.push(format!("vehicle {hash:#x}: spawn failed")),
                    },
                    None => r.errors.push(format!("vehicle {hash:#x}: not in this build")),
                }
                r.made += 1;
            } else {
                r.made = 0;
                r.stage = Stage::Hold;
                r.next = Instant::now() + HOLD;
            }
        }
        Stage::Hold => r.stage = Stage::Delete,
        Stage::Delete => {
            for _ in 0..BATCH {
                let Some(p) = r.own.peds.pop() else { break };
                let out = crate::people::delete(p);
                if !out.contains("deleted") || out.contains("still") {
                    r.errors.push(format!("ped delete: {out}"));
                }
            }
            if r.own.peds.is_empty() {
                let props = std::mem::take(&mut r.own.props);
                crate::spawn::release_many(&props);
                if let Some(v) = r.own.vehicles.pop() {
                    crate::spawn::delete_one(&g, v);
                }
                if r.own.vehicles.is_empty() {
                    r.stage = Stage::Row;
                }
            }
        }
        Stage::Toggle(k) => {
            toggle_step(&g, &mut r.own, &mut r.errors, k, r.cycle as usize);
            r.stage = if k + 1 < TOGGLE_STEPS * r.n { Stage::Toggle(k + 1) } else { Stage::Row };
        }
        Stage::Row => {
            let s = sample(r.own.count());
            let errs = std::mem::take(&mut r.errors);
            write_line(&row(now_secs(), r.sc.word(), r.cycle, &s, &errs));
            r.cycle += 1;
            if over_limit(r.base_ws, s.ws) {
                return Some(format!("working set {} MB grew over {GROWTH_LIMIT_MB} MB past the start", s.ws >> 20));
            }
            if Instant::now() >= r.end {
                return Some("done".into());
            }
            r.stage = match r.sc {
                Scenario::Spawn => Stage::Peds,
                Scenario::Toggle => Stage::Toggle(0),
                Scenario::Reload => {
                    r.next = Instant::now() + Duration::from_secs(r.n as u64);
                    return None;
                }
            };
        }
    }
    None
}

/// The k-th toggle step (k counts across the cycle's rounds).
fn toggle_step(g: &Game, o: &mut Own, errs: &mut Vec<String>, k: usize, cycle: usize) {
    match k % TOGGLE_STEPS {
        0 => {
            o.freeze_was.get_or_insert(crate::toggles::is_on(FREEZE_TIME));
            crate::toggles::toggle(FREEZE_TIME);
        }
        1 => {
            crate::toggles::toggle(FREEZE_TIME);
        }
        2 => {
            o.weather = true;
            let out = crate::toggles::set_weather(1 + (cycle + k / TOGGLE_STEPS) % (crate::toggles::WEATHERS.len() - 1));
            if out.contains("not") {
                errs.push(out);
            }
        }
        3 => {
            o.body_was.get_or_insert_with(body_now);
            crate::bodyscale::step(g, BODY, true);
        }
        4 => {
            if let Some(was) = o.body_was.take() {
                put_body_back(g, was);
            }
            // weather back to the one picked in the menu
            if std::mem::take(&mut o.weather) {
                crate::toggles::set_weather(crate::toggles::WEATHER.load(std::sync::atomic::Ordering::Relaxed) as usize);
            }
        }
        5 => {
            o.clothes_were.get_or_insert(crate::outfit::active());
            crate::outfit::toggle(g);
        }
        6 => {
            if let Some(was) = o.clothes_were.take()
                && crate::outfit::active() != was
            {
                crate::outfit::toggle(g);
            }
            if let Some(was) = o.freeze_was.take()
                && crate::toggles::is_on(FREEZE_TIME) != was
            {
                crate::toggles::toggle(FREEZE_TIME);
            }
        }
        7 => {
            o.skin = true;
            let out = crate::bodyscale::skin(g, &["wet", "1"]);
            if !out.contains("ok=true") {
                errs.push(format!("skin wet: {out}"));
            }
        }
        8 => {
            o.skin = false;
            crate::bodyscale::skin(g, &["clear"]);
        }
        9 => match crate::props::list().first() {
            Some((_, h)) => {
                let out = crate::director::devcmd(g, &["spawn", "prop", &format!("{h:016x}")]);
                match crate::director::last_ent() {
                    Some(e) if out.starts_with("placed") => o.dir_ent = Some(e),
                    _ => errs.push(format!("director place: {out}")),
                }
            }
            None => errs.push("director place: no props.txt".into()),
        },
        _ => {
            if let Some(e) = o.dir_ent.take()
                && !crate::director::delete_ent(g, e)
            {
                errs.push(format!("director item {e:#x} not found to delete"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_scenarios_and_defaults() {
        assert_eq!(parse(&["status"]), Ok(Cmd::Status));
        assert_eq!(parse(&["stop"]), Ok(Cmd::Stop));
        assert_eq!(parse(&["spawn"]), Ok(Cmd::Start { sc: Scenario::Spawn, n: DEFAULT_N, secs: DEFAULT_SECS }));
        assert_eq!(parse(&["toggle", "3"]), Ok(Cmd::Start { sc: Scenario::Toggle, n: 3, secs: DEFAULT_SECS }));
        assert_eq!(parse(&["reload", "5", "120"]), Ok(Cmd::Start { sc: Scenario::Reload, n: 5, secs: 120 }));
        for bad in [&[][..], &["nope"], &["spawn", "x"], &["spawn", "4", "-1"], &["spawn", "1", "2", "3"], &["status", "x"], &["stop", "now"]] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn caps_hold() {
        assert_eq!(parse(&["spawn", "100000", "999999"]), Ok(Cmd::Start { sc: Scenario::Spawn, n: MAX_PROPS, secs: MAX_SECS }));
        assert_eq!(parse(&["spawn", "0", "0"]), Ok(Cmd::Start { sc: Scenario::Spawn, n: 1, secs: 1 }));
        assert_eq!(cap_n(Scenario::Toggle, 1000), MAX_ROUNDS);
        assert_eq!(cap_n(Scenario::Reload, 1000), 60);
        assert_eq!(plan(Scenario::Spawn, 200), Plan { peds: MAX_PEDS, props: MAX_PROPS, vehicles: MAX_VEHICLES });
        assert_eq!(plan(Scenario::Spawn, 9), Plan { peds: 9, props: 9, vehicles: 2 });
        assert_eq!(plan(Scenario::Spawn, 1), Plan { peds: 1, props: 1, vehicles: 1 });
        assert_eq!(plan(Scenario::Toggle, 9), Plan { peds: 0, props: 0, vehicles: 0 });
        let base = 10u64 << 30;
        assert!(!over_limit(base, base + (GROWTH_LIMIT_MB << 20)));
        assert!(over_limit(base, base + (GROWTH_LIMIT_MB << 20) + 1));
        assert!(!over_limit(base, base / 2));
        assert!(!over_limit(u64::MAX, u64::MAX));
    }

    #[test]
    fn row_matches_header() {
        let s = Sample { entities: 12, own: 4, mod_threads: 3, proc_threads: 90, handles: 1500, hooks: 4, ws: 3 << 20, private: (1 << 20) + (1 << 19) };
        let line = row(1700000000, "spawn", 7, &s, &[]);
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), HEADER.len());
        assert_eq!(cols, ["1700000000", "spawn", "7", "12", "4", "3", "90", "1500", "4", "3.0", "1.5", "-"]);
        let line = row(1, "toggle", 0, &s, &["a\tb\nc".to_string(), "d".to_string()]);
        assert_eq!(line.split('\t').count(), HEADER.len());
        assert!(line.ends_with("a b c; d"));
        let long = row(1, "x", 0, &s, &["e".repeat(1000)]);
        assert!(long.split('\t').next_back().unwrap().chars().count() <= 300);
    }

    #[test]
    fn vehicles_parse() {
        assert_eq!(parse_vehicles("# c\n00000000deadbeef car|x\nzz bad\n0 zero\n0x10 y\n"), vec![0xdead_beef, 0x10]);
    }

    #[test]
    fn process_numbers_read() {
        let (ws, private) = memory();
        assert!(ws > 0 && private > 0);
        let (all, _mine) = threads();
        assert!(all >= 1);
        assert!(handle_count() > 0);
        assert!(own_module().is_some_and(|(lo, hi)| hi > lo));
    }

    #[test]
    fn spots_are_around_you() {
        for k in 0..64 {
            let s = spot([100.0, 200.0, 0.0], k);
            let d = (s[0] - 100.0).hypot(s[1] - 200.0);
            assert!((7.9..20.1).contains(&d), "{k} {d}");
        }
    }

    #[test]
    fn a_step_set_wait_is_not_cut_short() {
        // review11: tick used to overwrite HOLD and the reload interval with TICK
        let now = Instant::now();
        let asked = now + Duration::from_secs(5);
        assert_eq!(later(asked, now + TICK), asked);
        // a step that set nothing (next is in the past): the next tick
        assert_eq!(later(now - Duration::from_secs(1), now + TICK), now + TICK);
    }

    #[test]
    fn scenario_words_parse_back() {
        for sc in [Scenario::Spawn, Scenario::Toggle, Scenario::Reload] {
            assert_eq!(parse(&[sc.word(), "2", "9"]), Ok(Cmd::Start { sc, n: 2, secs: 9 }));
            assert!(USAGE.contains(sc.word()), "usage names {}", sc.word());
        }
        // reload: n is seconds between samples, at least 1 and at most 60; it plans no entities
        assert_eq!(parse(&["reload", "0"]), Ok(Cmd::Start { sc: Scenario::Reload, n: 1, secs: DEFAULT_SECS }));
        assert_eq!(plan(Scenario::Reload, 50), Plan { peds: 0, props: 0, vehicles: 0 });
        // spawn caps each kind on its own: people stop at MAX_PEDS while props go on
        assert_eq!(plan(Scenario::Spawn, MAX_PEDS + 1), Plan { peds: MAX_PEDS, props: MAX_PEDS + 1, vehicles: MAX_VEHICLES });
        assert_eq!(plan(Scenario::Spawn, 8), Plan { peds: 8, props: 8, vehicles: 1 });
    }

    #[test]
    fn clean_keeps_300_characters_and_one_line() {
        let s300 = "x".repeat(300);
        assert_eq!(clean(&s300), s300, "exactly 300 is kept whole");
        let c = clean(&"y".repeat(301));
        assert_eq!((c.chars().count(), c.ends_with("...")), (300, true));
        // counted in characters, not bytes: no cut inside a multi-byte character
        let wide = clean(&"\u{00e9}".repeat(400));
        assert_eq!(wide.chars().count(), 300);
        assert_eq!(clean("a\r\nb\tc"), "a  b c");
        // a scenario name with a tab cannot shift the columns
        let line = row(1, "sp\tawn", 0, &Sample::default(), &[]);
        assert_eq!(line.split('\t').count(), HEADER.len());
        assert_eq!(line.split('\t').nth(1), Some("sp awn"));
    }

    #[test]
    fn spots_spread_out() {
        // consecutive entities of a cycle never land on the same spot
        let p = [0.0, 0.0, 0.0];
        for k in 0..63 {
            let (a, b) = (spot(p, k), spot(p, k + 1));
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 1.0, "{k}");
        }
    }

    #[test]
    fn stop_and_shutdown_without_a_run() {
        assert_eq!(stop("x"), "stress: not running");
        shutdown();
    }
}
