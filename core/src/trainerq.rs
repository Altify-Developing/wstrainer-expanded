// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 4 (ids 4440..4480, its own block; menu.rs dispatch): run and swim speed
//! sliders for the existing Fast run and Fast swim switches; the clock set to the minute, stepped
//! by the hour and frozen from chat.
//! Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` so chat commands can call it.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::native;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const BASE: usize = 4440;
/// Fast run speed (slider; saved): how fast the Fast run switch (toggles.rs) makes you run.
pub const RUN_SPEED: usize = BASE;
/// Fast swim speed (slider; saved): how fast the Fast swim switch (playerx.rs) makes you swim.
pub const SWIM_SPEED: usize = BASE + 1;
/// The clock one hour forward / back.
pub const CLOCK_FWD: usize = BASE + 2;
pub const CLOCK_BACK: usize = BASE + 3;
pub const END: usize = BASE + 4;
pub const IDS: [usize; 4] = [RUN_SPEED, SWIM_SPEED, CLOCK_FWD, CLOCK_BACK];

// natives (natives-gta6-merged.json), all already used in worldx.rs / player.rs
const SET_CLOCK_TIME: u64 = 0x04D2_1127_C5AD_3A60;
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const GET_CLOCK_MINUTES: u64 = 0x47DC_2440_B1E9_DDCE;
/// A typed step is at most a day.
const DAY_MIN: i32 = 24 * 60;

/// Run multipliers Fast run writes. The game's own is 1.0; the put-back on off and unload clamps
/// to 0..2, so 2.0 is the most the slider gives. 1.5 is what Fast run always used.
const RUN_SPEEDS: [f32; 5] = [1.1, 1.25, 1.5, 1.75, 2.0];
const RUN_DEFAULT: usize = 2;
/// Swim move rates Fast swim sets while you swim. 1.8 is what Fast swim always used.
const SWIM_SPEEDS: [f32; 5] = [1.2, 1.5, 1.8, 2.1, 2.4];
const SWIM_DEFAULT: usize = 2;
static RUN_K: AtomicUsize = AtomicUsize::new(RUN_DEFAULT);
static SWIM_K: AtomicUsize = AtomicUsize::new(SWIM_DEFAULT);

// ---------- run and swim speed ----------

/// The run multiplier Fast run writes (toggles.rs run_tick).
pub(crate) fn run_mult() -> f32 {
    RUN_SPEEDS[RUN_K.load(Ordering::Relaxed) % RUN_SPEEDS.len()]
}

/// The move rate Fast swim sets (playerx.rs frame).
pub(crate) fn swim_rate() -> f32 {
    SWIM_SPEEDS[SWIM_K.load(Ordering::Relaxed) % SWIM_SPEEDS.len()]
}

fn times(x: f32) -> String {
    let s = format!("{x:.2}");
    format!("{}x", s.trim_end_matches('0').trim_end_matches('.'))
}

/// The step a typed speed picks: `1.5`, `1.5x`; only a speed inside the slider's range (a little
/// slack for rounding) counts, then the nearest step.
fn speed_step(steps: &[f32], arg: &str) -> Option<usize> {
    let x = arg.trim().trim_end_matches(['x', 'X']).trim().parse::<f32>().ok().filter(|x| x.is_finite())?;
    let (lo, hi) = (steps[0], steps[steps.len() - 1]);
    if x < lo - 0.01 || x > hi + 0.01 {
        return None;
    }
    (0..steps.len()).min_by(|&a, &b| (steps[a] - x).abs().total_cmp(&(steps[b] - x).abs()))
}

/// `/runspeed [x]` and `/swimspeed [x]`: nothing shows the speed.
pub fn speed_cmd(swim: bool, arg: &str) -> String {
    let (steps, k, row) = if swim { (&SWIM_SPEEDS[..], &SWIM_K, SWIM_SPEED) } else { (&RUN_SPEEDS[..], &RUN_K, RUN_SPEED) };
    if arg.trim().is_empty() {
        return label(row);
    }
    match speed_step(steps, arg) {
        Some(i) => {
            k.store(i, Ordering::Relaxed);
            label(row)
        }
        None => format!("usage: /{} [{}-{}]", if swim { "swimspeed" } else { "runspeed" }, times(steps[0]), times(steps[steps.len() - 1])),
    }
}

// ---------- clock ----------

#[derive(Debug, PartialEq)]
enum Clock {
    Show,
    /// hour, minute
    Set(u32, u32),
    /// minutes forward (negative: back)
    Step(i32),
    Freeze(bool),
}

/// `/time` words: nothing shows the time; `7`, `7:30`, `07:05` set it; `+1h`, `-2h`, `+30m`,
/// `-1h30m` step it; `freeze on|off`.
fn parse_clock(args: &[&str]) -> Option<Clock> {
    match args {
        [] => Some(Clock::Show),
        ["freeze" | "stop" | "pause", w] => match *w {
            "on" | "1" => Some(Clock::Freeze(true)),
            "off" | "0" => Some(Clock::Freeze(false)),
            _ => None,
        },
        [w] if w.starts_with(['+', '-']) => parse_step(w).map(Clock::Step),
        [w] => {
            let (h, m) = w.split_once(':').unwrap_or((w, "0"));
            let digits = |t: &str| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
            if !digits(h) || !digits(m) {
                return None;
            }
            let h = h.parse::<u32>().ok().filter(|&h| h < 24)?;
            let m = m.parse::<u32>().ok().filter(|&m| m < 60)?;
            Some(Clock::Set(h, m))
        }
        _ => None,
    }
}

/// `+1h`, `-2h`, `+30m`, `+1h30m` (also `+1`, read as hours): signed minutes, at most a day.
fn parse_step(w: &str) -> Option<i32> {
    let (sign, t) = match w.split_at(1) {
        ("+", t) => (1, t),
        ("-", t) => (-1, t),
        _ => return None,
    };
    let (mut total, mut num, mut any) = (0i32, String::new(), false);
    for c in t.chars() {
        match c {
            '0'..='9' => num.push(c),
            'h' | 'm' if !num.is_empty() => {
                let n = num.parse::<i32>().ok()?;
                total = total.checked_add(if c == 'h' { n.checked_mul(60)? } else { n })?;
                num.clear();
                any = true;
            }
            _ => return None,
        }
    }
    if !num.is_empty() {
        // a bare number at the end: hours when it is the only part, else not understood
        if any {
            return None;
        }
        total = num.parse::<i32>().ok()?.checked_mul(60)?;
    } else if !any {
        return None;
    }
    (total > 0 && total <= DAY_MIN).then_some(sign * total)
}

/// The clock `delta` minutes on from h:m, going round the day.
fn add_minutes(h: u32, m: u32, delta: i32) -> (u32, u32) {
    let t = (i64::from(h % 24) * 60 + i64::from(m % 60) + i64::from(delta)).rem_euclid(i64::from(DAY_MIN)) as u32;
    (t / 60, t % 60)
}

fn hhmm(h: u32, m: u32) -> String {
    format!("{h:02}:{m:02}")
}

/// The game's clock now (script thread), if it answers.
fn clock_now() -> Option<(u32, u32)> {
    crate::scriptthread::call(|| {
        let at = |id| native(id, &[]).map(|r| r[0] as u32);
        Some((at(GET_CLOCK_HOURS)?, at(GET_CLOCK_MINUTES)?))
    })
    .flatten()
    .filter(|&(h, m)| h < 24 && m < 60)
}

/// Sets the clock to h:m (or steps it from the time now). Lock time at holds the clock at its
/// hour, so nothing is set while it is on.
fn set_clock(g: &Game, to: Result<(u32, u32), i32>) -> String {
    if crate::worldx::time_locked() {
        return tr("Lock time at holds the clock: set it to off first (World)").into();
    }
    let (h, m) = match to {
        Ok(hm) => hm,
        Err(delta) => match clock_now() {
            Some((h, m)) => add_minutes(h, m, delta),
            None => return tr("could not read the clock").into(),
        },
    };
    let ok = crate::scriptthread::call(move || native(SET_CLOCK_TIME, &[u64::from(h), u64::from(m), 0, 0]).is_some()).unwrap_or(false);
    if !ok {
        // the menu's hour row's way when the command does not run (whole hours only)
        crate::player::set_time(g, h as i32);
        return format!("{}: {}", tr("Clock"), hhmm(h, 0));
    }
    format!("{}: {}", tr("Clock"), hhmm(h, m))
}

/// `/time [<hh[:mm]>|+1h|-1h|freeze on|off]`.
pub fn time_cmd(g: &Game, args: &[&str]) -> String {
    let Some(c) = parse_clock(args) else { return "usage: /time <hh[:mm]> | +1h | -1h | +30m | freeze on|off (nothing shows the time)".into() };
    match c {
        Clock::Show => {
            let now = clock_now().map_or_else(|| "?".into(), |(h, m)| hhmm(h, m));
            format!("{}: {now}; {}: {}", tr("Clock"), tr("Freeze time of day"), crate::worldx::on_off(crate::toggles::is_on(crate::toggles::FREEZE)))
        }
        Clock::Set(h, m) => set_clock(g, Ok((h, m))),
        Clock::Step(d) => set_clock(g, Err(d)),
        Clock::Freeze(on) => {
            if crate::toggles::is_on(crate::toggles::FREEZE) != on {
                crate::toggles::toggle(crate::toggles::FREEZE);
            }
            format!("{}: {}", tr("Freeze time of day"), crate::worldx::on_off(on))
        }
    }
}

// ---------- settings ----------

pub fn to_settings() -> String {
    format!("run_speed={}\nswim_speed={}\n", RUN_K.load(Ordering::Relaxed), SWIM_K.load(Ordering::Relaxed))
}

pub fn from_settings(get: &dyn Fn(&str) -> Option<String>) {
    let n = |k: &str, len: usize, def: usize| get(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|&i| i < len).unwrap_or(def);
    RUN_K.store(n("run_speed", RUN_SPEEDS.len(), RUN_DEFAULT), Ordering::Relaxed);
    SWIM_K.store(n("swim_speed", SWIM_SPEEDS.len(), SWIM_DEFAULT), Ordering::Relaxed);
}

// ---------- menu glue ----------

pub fn label(i: usize) -> String {
    match i {
        RUN_SPEED => format!("{}: {}", tr("Fast run speed"), times(run_mult())),
        SWIM_SPEED => format!("{}: {}", tr("Fast swim speed"), times(swim_rate())),
        CLOCK_FWD => tr("Clock: one hour forward").into(),
        CLOCK_BACK => tr("Clock: one hour back").into(),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        RUN_SPEED => tr("Left / Right: how fast Fast run makes you run, 1.1x to 2x; saved (/runspeed)"),
        SWIM_SPEED => tr("Left / Right: how fast Fast swim makes you swim, 1.2x to 2.4x; saved (/swimspeed)"),
        CLOCK_FWD => tr("Moves the time of day one hour on, to the minute (/time +1h; /time 7:30 sets it)"),
        CLOCK_BACK => tr("Moves the time of day one hour back, to the minute (/time -1h)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        RUN_SPEED => Some((Some(RUN_K.load(Ordering::Relaxed) % RUN_SPEEDS.len()), RUN_SPEEDS.len())),
        SWIM_SPEED => Some((Some(SWIM_K.load(Ordering::Relaxed) % SWIM_SPEEDS.len()), SWIM_SPEEDS.len())),
        _ => None,
    }
}

/// One step of a slider, going round.
fn step(a: &AtomicUsize, n: usize, fwd: bool) {
    let k = (a.load(Ordering::Relaxed) % n + if fwd { 1 } else { n - 1 }) % n;
    a.store(k, Ordering::Relaxed);
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        RUN_SPEED => {
            step(&RUN_K, RUN_SPEEDS.len(), fwd);
            label(i)
        }
        SWIM_SPEED => {
            step(&SWIM_K, SWIM_SPEEDS.len(), fwd);
            label(i)
        }
        _ if !fwd => String::new(),
        CLOCK_FWD => set_clock(g, Err(60)),
        CLOCK_BACK => set_clock(g, Err(-60)),
        _ => String::new(),
    }
}

/// Menu > Reset everything: the sliders back to their first value.
pub fn reset() {
    RUN_K.store(RUN_DEFAULT, Ordering::Relaxed);
    SWIM_K.store(SWIM_DEFAULT, Ordering::Relaxed);
}

/// Unload. The run multiplier and the swim rate themselves are put back by toggles.rs and
/// playerx.rs, which wrote them.
pub fn shutdown() {}

/// Worker tick (worldx::tick).
pub fn tick(_g: &Game) {}

/// Every script frame (worldx::frame).
pub fn frame() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Tests that change this module's sliders (Reset everything clears them all) run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn speeds_stay_in_safe_bounds() {
        // the run put-back clamps to 0..2: no step may be above it, none below the game's 1.0
        assert!(RUN_SPEEDS.iter().all(|&x| x > 1.0 && x <= 2.0));
        assert!(SWIM_SPEEDS.iter().all(|&x| x > 1.0 && x <= 2.5));
        assert!(RUN_SPEEDS.windows(2).all(|w| w[0] < w[1]) && SWIM_SPEEDS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(RUN_SPEEDS[RUN_DEFAULT], 1.5, "the old Fast run speed stays the default");
        assert_eq!(SWIM_SPEEDS[SWIM_DEFAULT], 1.8, "the old Fast swim rate stays the default");
    }

    #[test]
    fn typed_speeds_pick_the_nearest_step_inside_the_range() {
        assert_eq!(speed_step(&RUN_SPEEDS, "1.5"), Some(2));
        assert_eq!(speed_step(&RUN_SPEEDS, " 2x "), Some(4));
        assert_eq!(speed_step(&RUN_SPEEDS, "1.3"), Some(1));
        assert_eq!(speed_step(&RUN_SPEEDS, "1.1"), Some(0));
        for bad in ["2.5", "1", "0", "-1.5", "nan", "inf", "fast", ""] {
            assert_eq!(speed_step(&RUN_SPEEDS, bad), None, "{bad}");
        }
        assert_eq!(speed_step(&SWIM_SPEEDS, "2.4"), Some(4));
        assert_eq!(speed_step(&SWIM_SPEEDS, "3"), None);
        assert_eq!(times(1.25), "1.25x");
        assert_eq!(times(2.0), "2x");
    }

    #[test]
    fn speed_sliders_save_step_and_reset() {
        let _s = serial();
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        reset();
        assert!(speed_cmd(false, "2").ends_with("2x"));
        assert_eq!(run_mult(), 2.0);
        assert!(speed_cmd(true, "1.2").ends_with("1.2x"));
        assert!(speed_cmd(false, "9").starts_with("usage: /runspeed [1.1x-2x]"));
        assert_eq!(run_mult(), 2.0, "a refused speed changes nothing");
        assert_eq!(to_settings(), "run_speed=4\nswim_speed=0\n");
        activate(&g, RUN_SPEED, true);
        assert_eq!(run_mult(), 1.1, "the slider goes round");
        activate(&g, SWIM_SPEED, false);
        assert_eq!(swim_rate(), 2.4);
        from_settings(&|k| match k {
            "run_speed" => Some("3".into()),
            "swim_speed" => Some("99".into()),
            _ => None,
        });
        assert_eq!(run_mult(), 1.75);
        assert_eq!(swim_rate(), 1.8, "a bad saved value falls back to the default");
        reset();
        assert_eq!((run_mult(), swim_rate()), (1.5, 1.8));
        assert_eq!(slider(RUN_SPEED), Some((Some(RUN_DEFAULT), RUN_SPEEDS.len())));
    }

    #[test]
    fn clock_words() {
        assert_eq!(parse_clock(&[]), Some(Clock::Show));
        assert_eq!(parse_clock(&["7"]), Some(Clock::Set(7, 0)));
        assert_eq!(parse_clock(&["7:30"]), Some(Clock::Set(7, 30)));
        assert_eq!(parse_clock(&["07:05"]), Some(Clock::Set(7, 5)));
        assert_eq!(parse_clock(&["23:59"]), Some(Clock::Set(23, 59)));
        for bad in ["24", "7:60", "-3:00", "7:", "x", "7:5:1", "07:005"] {
            assert_eq!(parse_clock(&[bad]), None, "{bad}");
        }
        assert_eq!(parse_clock(&["+1h"]), Some(Clock::Step(60)));
        assert_eq!(parse_clock(&["-1h"]), Some(Clock::Step(-60)));
        assert_eq!(parse_clock(&["+30m"]), Some(Clock::Step(30)));
        assert_eq!(parse_clock(&["-1h30m"]), Some(Clock::Step(-90)));
        assert_eq!(parse_clock(&["+2"]), Some(Clock::Step(120)), "a bare number is hours");
        for bad in ["+", "+0h", "+25h", "+1x", "+h", "+1h30", "++1h"] {
            assert_eq!(parse_clock(&[bad]), None, "{bad}");
        }
        assert_eq!(parse_clock(&["freeze", "on"]), Some(Clock::Freeze(true)));
        assert_eq!(parse_clock(&["freeze", "off"]), Some(Clock::Freeze(false)));
        assert_eq!(parse_clock(&["freeze"]), None);
        assert_eq!(parse_clock(&["7", "30"]), None);
    }

    #[test]
    fn clock_steps_go_round_the_day() {
        assert_eq!(add_minutes(23, 30, 60), (0, 30));
        assert_eq!(add_minutes(0, 15, -60), (23, 15));
        assert_eq!(add_minutes(12, 0, -DAY_MIN), (12, 0));
        assert_eq!(add_minutes(6, 45, 30), (7, 15));
        assert_eq!(hhmm(7, 5), "07:05");
    }

    #[test]
    fn rows_have_labels_and_help() {
        assert!(IDS.iter().all(|&i| !label(i).is_empty() && !help(i).is_empty()));
        assert!(IDS.iter().all(|&i| (BASE..END).contains(&i)) && IDS.len() == END - BASE);
    }
}
