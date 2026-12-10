// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Cheap timing counters: calls, total and worst time per hook and per worker tick section.
//! Two clock reads and three relaxed atomic adds per timed call. `perf` (chat or devcmd) prints
//! the averages in microseconds; `perf reset` starts a new window.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub struct Counter {
    pub name: &'static str,
    calls: AtomicU64,
    ns: AtomicU64,
    max: AtomicU64,
}

impl Counter {
    const fn new(name: &'static str) -> Self {
        Self { name, calls: AtomicU64::new(0), ns: AtomicU64::new(0), max: AtomicU64::new(0) }
    }

    pub fn add(&self, ns: u64) {
        // the clock `perf` measures its window on starts with the first timed call, not with the
        // first `perf` typed: that one divided an hour of counts by a window of 0.001 s
        START.get_or_init(Instant::now);
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.ns.fetch_add(ns, Ordering::Relaxed);
        self.max.fetch_max(ns, Ordering::Relaxed);
    }

    fn reset(&self) {
        self.calls.store(0, Ordering::Relaxed);
        self.ns.store(0, Ordering::Relaxed);
        self.max.store(0, Ordering::Relaxed);
    }
}

pub static POSE_HOOK: Counter = Counter::new("hook: skeleton update (all of it)");
pub static POSE_OURS: Counter = Counter::new("hook: skeleton update (our part)");
pub static JIGGLE_HOOK: Counter = Counter::new("hook: body physics (our part)");
pub static SCRIPT_FRAME: Counter = Counter::new("script thread frame (jobs + per-frame work)");
pub static WORKER: Counter = Counter::new("worker tick (all sections)");
pub static OVERLAY: Counter = Counter::new("overlay window draw (menu, chat, hud, plugin)");
pub static ESP: Counter = Counter::new("esp overlay frame");

/// Worker tick sections, in lib.rs order.
pub static SECTIONS: [Counter; 25] = [
    Counter::new("menu"),
    Counter::new("chat"),
    Counter::new("esp"),
    Counter::new("garage"),
    Counter::new("wanted"),
    Counter::new("combat"),
    Counter::new("wallet"),
    Counter::new("resume"),
    Counter::new("toggles run"),
    Counter::new("traffic"),
    Counter::new("chaos"),
    Counter::new("player"),
    Counter::new("larp context"),
    Counter::new("director"),
    Counter::new("robbery"),
    Counter::new("racers"),
    Counter::new("plugin"),
    Counter::new("nosave"),
    Counter::new("events"),
    Counter::new("spawn trim"),
    Counter::new("worldx"),
    Counter::new("settings save"),
    Counter::new("freeroam"),
    Counter::new("body sizes tick"),
    Counter::new("height tick"),
];
pub const S_BODY: usize = 23;
pub const S_HEIGHT: usize = 24;

/// Steps inside the worker's `player` section (player::tick and the partner swap it runs), so a
/// slow tick there shows which step it was.
pub static PLAYER_STEPS: [Counter; 7] = [
    Counter::new("player > partner swap (all of it)"),
    Counter::new("player > swap: hidden lead check"),
    Counter::new("player > swap: clear partner cleanup"),
    Counter::new("player > swap: partner model key"),
    Counter::new("player > swap: dress partner"),
    Counter::new("player > god / ammo / stamina"),
    Counter::new("player > (off the worker) swap model searches"),
];
pub const P_SWAP: usize = 0;
pub const P_HIDDEN: usize = 1;
pub const P_CLEAN: usize = 2;
pub const P_APPLY: usize = 3;
pub const P_DRESS: usize = 4;
pub const P_TOGGLES: usize = 5;
/// The leftover swap search and the cached model reference scans: background jobs, timed so
/// their cost stays visible now that the worker no longer waits for them.
pub const P_SEARCH: usize = 6;

/// Start of the window `perf` reports on, in ns since START (0: since the first timed call).
static SINCE: AtomicU64 = AtomicU64::new(0);
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn now_ns() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Runs `f` and adds its time to `c`.
#[inline]
pub fn time<R>(c: &Counter, f: impl FnOnce() -> R) -> R {
    let t = Instant::now();
    let r = f();
    c.add(t.elapsed().as_nanos() as u64);
    r
}

fn all() -> impl Iterator<Item = &'static Counter> {
    [&POSE_HOOK, &POSE_OURS, &JIGGLE_HOOK, &SCRIPT_FRAME, &WORKER, &OVERLAY, &ESP].into_iter().chain(SECTIONS.iter()).chain(PLAYER_STEPS.iter())
}

fn line(c: &Counter, secs: f64) -> Option<String> {
    let n = c.calls.load(Ordering::Relaxed);
    if n == 0 {
        return None;
    }
    let ns = c.ns.load(Ordering::Relaxed);
    Some(format!(
        "{}: {:.1} us avg, {:.0} us max, {:.0} calls/s, {:.2} ms/s",
        c.name,
        ns as f64 / n as f64 / 1000.0,
        c.max.load(Ordering::Relaxed) as f64 / 1000.0,
        n as f64 / secs,
        ns as f64 / 1e6 / secs
    ))
}

/// `perf` prints every counter that ran since the last reset; `perf reset` zeroes them.
pub fn command(w: &[&str]) -> String {
    if w.first() == Some(&"reset") {
        all().for_each(Counter::reset);
        SINCE.store(now_ns(), Ordering::Relaxed);
        return "perf: counters reset".into();
    }
    let secs = (now_ns().saturating_sub(SINCE.load(Ordering::Relaxed)) as f64 / 1e9).max(0.001);
    let mut out = vec![format!("perf: last {secs:.1} s")];
    out.extend(all().filter_map(|c| line(c, secs)));
    let text = out.join("\n");
    crate::log!("{}", text.replace('\n', " | "));
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_and_resets() {
        let c = &super::SECTIONS[0];
        super::time(c, || std::thread::sleep(std::time::Duration::from_millis(2)));
        let out = super::command(&[]);
        assert!(out.contains("menu: "), "{out}");
        super::command(&["reset"]);
        assert!(!super::command(&[]).contains("menu: "));
    }

    #[test]
    fn player_steps_are_reported() {
        // (not through command: another test may reset the counters meanwhile)
        for c in &super::PLAYER_STEPS {
            assert!(super::all().any(|a| std::ptr::eq(a, c)), "{} is not printed by perf", c.name);
        }
        static C: super::Counter = super::Counter::new("player > test step");
        C.add(1500);
        assert!(super::line(&C, 1.0).is_some_and(|l| l.starts_with("player > test step: 1.5 us avg")));
    }

    #[test]
    fn the_window_starts_with_the_first_timed_call() {
        static C: super::Counter = super::Counter::new("test");
        C.add(1);
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(super::now_ns() >= 30_000_000, "the first perf would report rates over a window of 0 s");
    }
}

/// A fast hasher for the pose hooks' maps (pointer, bone hash and small tuple keys): std's SipHash
/// costs more than the work it guards when it runs per bone per skeleton update. Not DoS-safe,
/// which does not matter for keys the game hands us.
#[derive(Default, Clone, Copy)]
pub struct Fx(u64);

impl std::hash::Hasher for Fx {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            self.write_u64(u64::from_le_bytes(b));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.write_u64(u64::from(i));
    }
    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.write_u64(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        // spread the high bits down: hashbrown takes its control bits from the top
        self.0 ^ (self.0 >> 29)
    }
}

pub type FastHash = std::hash::BuildHasherDefault<Fx>;
pub type FastMap<K, V> = std::collections::HashMap<K, V, FastHash>;
pub type FastSet<K> = std::collections::HashSet<K, FastHash>;
