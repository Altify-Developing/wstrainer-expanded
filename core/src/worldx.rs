// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! World extras (wind, wind direction, blackout, calm water (gaps7)) and the menu dispatch for the extra modules:
//! worldx, hud, camerafov, walk, teleports, vehlooks, weaponmods, playerx, vehx, guardx, phone,
//! cheats (ids 4000..4400).
//! Freeze time already exists (toggles "Freeze time of day", World section); gaps4 adds Lock time
//! at an hour (clock paused and put back to that hour every 2 s, so scripts cannot move it on).

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::native;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const SET_WIND_SPEED: u64 = 0x23FB_5660_2FF3_D27D;
const SET_WIND_DIRECTION: u64 = 0xA0A8_2DD5_D52B_BF6E;
const CLEAR_WIND_DIRECTION: u64 = 0xA117_AF47_CF2C_2E11;
const DISABLE_LODLIGHTS: u64 = 0x953D_8116_32D7_B1D0;
const DISABLE_VEHICLE_DISTANTLIGHTS: u64 = 0x2E0E_737B_E238_08C2;
const PAUSE_CLOCK: u64 = 0x6D40_C881_B2E5_A6F3;
const SET_CLOCK_TIME: u64 = 0x04D2_1127_C5AD_3A60;
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const GET_CLOCK_MINUTES: u64 = 0x47DC_2440_B1E9_DDCE;
/// WATER, 1 cell (float), confidence context+layout, 2 script calls; the previous game's default is 1.0.
const SET_CALMED_WAVE_HEIGHT_SCALER: u64 = 0x7231_1B09_CC69_CACF;

pub const EXT_BASE: usize = 4000;
pub const EXT_END: usize = 4400;

pub const BASE: usize = 4000;
pub const WIND: usize = BASE;
pub const WIND_DIR: usize = BASE + 1;
pub const BLACKOUT: usize = BASE + 2;
/// Lock time at: off, or an hour 00..23 (slider value k = hour + 1).
pub const TIME_LOCK: usize = BASE + 3;
/// Calm water (slider): game, flat, low waves.
pub const WAVES: usize = BASE + 4;
pub const END: usize = BASE + 5;
pub const IDS: [usize; 5] = [WIND, WIND_DIR, BLACKOUT, TIME_LOCK, WAVES];
/// Wave height scale per Calm water step; index 0 leaves the game's own.
const WAVE_SCALES: [f32; 3] = [1.0, 0.0, 0.4];
const LOCKS: usize = 25;

/// Wind speeds in m/s; index 0 leaves the game's own wind alone.
const WINDS: [f32; 5] = [-1.0, 0.0, 3.0, 8.0, 12.0];
/// Wind directions in radians (0 = north); index 0 leaves the game's own.
const DIRS: [f32; 5] = [-1.0, 0.0, std::f32::consts::FRAC_PI_2, std::f32::consts::PI, 3.0 * std::f32::consts::FRAC_PI_2];

static WIND_K: AtomicUsize = AtomicUsize::new(0);
static DIR_K: AtomicUsize = AtomicUsize::new(0);
static DARK: AtomicBool = AtomicBool::new(false);
static LOCK_K: AtomicUsize = AtomicUsize::new(0);
static WAVE_K: AtomicUsize = AtomicUsize::new(0);
/// Calm water switched itself off (the native call failed) until the slider moves again.
static WAVE_OFF: AtomicBool = AtomicBool::new(false);
/// Something to undo on the next tick (bit 0 wind direction, bit 1 blackout, bit 2 time lock,
/// bit 3 calm water).
static UNDO: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicU64 = AtomicU64::new(0);

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn wind_name(k: usize) -> &'static str {
    match k {
        1 => tr("Calm"),
        2 => tr("Breeze"),
        3 => tr("Windy"),
        4 => tr("Gale"),
        _ => tr("game"),
    }
}

fn dir_name(k: usize) -> &'static str {
    match k {
        1 => tr("north"),
        2 => tr("east"),
        3 => tr("south"),
        4 => tr("west"),
        _ => tr("game"),
    }
}

/// Lock-time slider value -> hour (None = off).
fn lock_hour(k: usize) -> Option<u64> {
    (1..LOCKS).contains(&k).then(|| (k - 1) as u64)
}

/// Lock time at is set to an hour (it holds the clock with PAUSE_CLOCK).
pub(crate) fn time_locked() -> bool {
    lock_hour(LOCK_K.load(Ordering::Relaxed)).is_some()
}

/// Freeze time of day and Lock time at share PAUSE_CLOCK: turning one off lets the clock run
/// only if the other is not holding it.
pub(crate) fn clock_may_run(freeze_on: bool, locked: bool) -> bool {
    !freeze_on && !locked
}

fn wave_name(k: usize) -> &'static str {
    if WAVE_OFF.load(Ordering::Relaxed) {
        return tr("off (see log)");
    }
    match k {
        1 => tr("flat"),
        2 => tr("low waves"),
        _ => tr("game"),
    }
}

/// Calm water could not be set: off for the session (until the slider moves), logged.
fn wave_fail() {
    if WAVE_K.swap(0, Ordering::Relaxed) != 0 {
        WAVE_OFF.store(true, Ordering::Relaxed);
        crate::log::line("worldx: calm water switched off: SET_CALMED_WAVE_HEIGHT_SCALER did not run");
    }
}

pub(crate) fn on_off(b: bool) -> &'static str {
    if b { tr("on") } else { tr("off") }
}

pub fn label(i: usize) -> String {
    match i {
        WIND => format!("{}: {}", tr("Wind"), wind_name(WIND_K.load(Ordering::Relaxed))),
        WIND_DIR => format!("{}: {}", tr("Wind direction"), dir_name(DIR_K.load(Ordering::Relaxed))),
        BLACKOUT => format!("{}: {}", tr("Blackout (distant lights)"), on_off(DARK.load(Ordering::Relaxed))),
        TIME_LOCK => match lock_hour(LOCK_K.load(Ordering::Relaxed)) {
            Some(h) => format!("{}: {h:02}:00", tr("Lock time at")),
            None => format!("{}: {}", tr("Lock time at"), tr("off")),
        },
        WAVES => format!("{}: {}", tr("Calm water"), wave_name(WAVE_K.load(Ordering::Relaxed))),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        WIND => tr("Left / Right: game, calm, breeze, windy, gale (trees, water, rain; experimental)"),
        WIND_DIR => tr("Left / Right: where the wind blows from (experimental)"),
        TIME_LOCK => tr("Left / Right: off or an hour; the clock stays at that hour (missions cannot move it on) until off"),
        WAVES => tr("Left / Right: game, flat, low waves; scales the sea's wave height (experimental)"),
        _ => tr("Turns off the far-away city and car lights (the game has no full blackout command)"),
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        WIND => Some((Some(WIND_K.load(Ordering::Relaxed)), WINDS.len())),
        WIND_DIR => Some((Some(DIR_K.load(Ordering::Relaxed)), DIRS.len())),
        TIME_LOCK => Some((Some(LOCK_K.load(Ordering::Relaxed)), LOCKS)),
        WAVES => Some((Some(WAVE_K.load(Ordering::Relaxed)), WAVE_SCALES.len())),
        _ => None,
    }
}

fn step(i: usize, fwd: bool) -> String {
    let (k, n) = match i {
        WIND => (&WIND_K, WINDS.len()),
        TIME_LOCK => (&LOCK_K, LOCKS),
        WAVES => (&WAVE_K, WAVE_SCALES.len()),
        _ => (&DIR_K, DIRS.len()),
    };
    let v = (k.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
    k.store(v, Ordering::Relaxed);
    if i == WIND_DIR && v == 0 {
        UNDO.fetch_or(1, Ordering::Relaxed);
    }
    if i == TIME_LOCK && v == 0 {
        UNDO.fetch_or(4, Ordering::Relaxed);
    }
    if i == WAVES {
        WAVE_OFF.store(false, Ordering::Relaxed);
        if v == 0 {
            UNDO.fetch_or(8, Ordering::Relaxed);
        }
    }
    NEXT.store(0, Ordering::Relaxed);
    label(i)
}

pub fn activate(_g: &Game, i: usize) -> String {
    match i {
        WIND | WIND_DIR | TIME_LOCK | WAVES => step(i, true),
        BLACKOUT => {
            let on = !DARK.fetch_xor(true, Ordering::Relaxed);
            if !on {
                UNDO.fetch_or(2, Ordering::Relaxed);
            }
            NEXT.store(0, Ordering::Relaxed);
            label(i)
        }
        _ => String::new(),
    }
}

pub fn slide_back(i: usize) -> String {
    match i {
        WIND | WIND_DIR | TIME_LOCK | WAVES => step(i, false),
        _ => String::new(),
    }
}

/// Worker tick: reapply wind, blackout and the time lock every 2 s (weather changes and scripts
/// reset them), sample the HUD.
pub fn tick(g: &Game) {
    crate::hud::tick(g);
    crate::vehx::tick(g);
    crate::vehtune::tick();
    crate::tpx::tick();
    crate::trainerz::tick(g);
    crate::trainerq::tick(g);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 2000, Ordering::Relaxed);
    let (w, d, dark, undo) = (WIND_K.load(Ordering::Relaxed), DIR_K.load(Ordering::Relaxed), DARK.load(Ordering::Relaxed), UNDO.swap(0, Ordering::Relaxed));
    let lock = lock_hour(LOCK_K.load(Ordering::Relaxed));
    let wv = WAVE_K.load(Ordering::Relaxed);
    if w == 0 && d == 0 && !dark && lock.is_none() && wv == 0 && undo == 0 {
        return;
    }
    apply(w, d, dark, lock, wv, undo);
}

/// Script thread: hold the clock at the locked hour, or (undo) let it run again unless Freeze
/// time of day is on.
fn clock(lock: Option<u64>, undo: bool) {
    if let Some(h) = lock {
        native(PAUSE_CLOCK, &[1, 0]);
        let at = |id| native(id, &[]).map(|r| r[0] & 0xffff_ffff);
        if at(GET_CLOCK_HOURS) != Some(h) || at(GET_CLOCK_MINUTES) != Some(0) {
            native(SET_CLOCK_TIME, &[h, 0, 0, 0]);
        }
    } else if undo && clock_may_run(crate::toggles::is_on(crate::toggles::FREEZE), false) {
        native(PAUSE_CLOCK, &[0, 0]);
    }
}

/// The scale Calm water asks for, None when it is on "game". For the trainer's Waves row
/// (trainerfx.rs), which sets the same scaler and hands it back to this one when it goes off.
pub(crate) fn calm_scale() -> Option<f32> {
    calm_scale_of(WAVE_K.load(Ordering::Relaxed))
}

fn calm_scale_of(k: usize) -> Option<f32> {
    (k != 0).then(|| WAVE_SCALES[k % WAVE_SCALES.len()])
}

/// What Calm water writes to the wave scaler this tick, if anything. The game has one scaler and
/// two rows set it: this one every 2 s, the trainer's Waves row every frame. With both on, the
/// sea jumped to Calm water's height for a frame every 2 s, Waves going off put the game's 1.0
/// back over Calm water, and Calm water going off put 1.0 over Waves for a frame. Now the Waves
/// row owns the scaler while it is on (`trainer_on`): Calm water neither sets nor undoes then.
fn calm_write(wv: usize, undo: bool, trainer_on: bool) -> Option<f32> {
    if trainer_on {
        return None;
    }
    calm_scale_of(wv).or(undo.then_some(1.0))
}

/// Script thread: set the wave scale (or put the game's 1.0 back on undo); a failed call
/// switches Calm water off.
fn waves(wv: usize, undo: bool) {
    let Some(scale) = calm_write(wv, undo, crate::trainerfx::waves_on()) else { return };
    if native(SET_CALMED_WAVE_HEIGHT_SCALER, &[f(scale)]).is_none() {
        wave_fail();
    }
}

/// Bounded (a stalled script thread must not hold the worker for 5 s); a job not started in time
/// is dropped, so its undo bits go back for the next tick.
fn apply(w: usize, d: usize, dark: bool, lock: Option<u64>, wv: usize, undo: usize) {
    let done = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
        waves(wv, undo & 8 != 0);
        clock(lock, undo & 4 != 0);
        if w != 0 {
            native(SET_WIND_SPEED, &[f(WINDS[w])]);
        }
        if d != 0 {
            native(SET_WIND_DIRECTION, &[f(DIRS[d])]);
        } else if undo & 1 != 0 {
            native(CLEAR_WIND_DIRECTION, &[]);
        }
        if dark || undo & 2 != 0 {
            native(DISABLE_LODLIGHTS, &[u64::from(dark)]);
            native(DISABLE_VEHICLE_DISTANTLIGHTS, &[u64::from(dark)]);
        }
    });
    if done.is_none() {
        UNDO.fetch_or(undo, Ordering::Relaxed);
    }
}

/// Menu > Reset everything: wind and distant lights back to the game's (undone by the next tick),
/// HUD box off, FOV and shake back, walk styles and the drunk cheat cleared, player extras off
/// and vehicle extras off (playerx and vehx undo them on the next script frame / worker tick).
pub fn reset_all() {
    reset_world();
    crate::hud::off();
    crate::camerafov::reset();
    crate::walk::reset();
    crate::cheats::reset();
    crate::playerx::reset();
    crate::vehx::reset();
    crate::vehtune::reset();
    crate::guardx::reset();
    crate::phone::reset();
    crate::trainerx::reset();
    crate::trainerfx::reset();
    crate::trainerz::reset();
    crate::trainerq::reset();
}

/// Wind, wind direction, blackout, Lock time at and Calm water back to the game's (undone by the
/// next tick). Part of Reset everything; /panic (trainerq.rs) runs it alone.
pub(crate) fn reset_world() {
    WIND_K.store(0, Ordering::Relaxed);
    if DIR_K.swap(0, Ordering::Relaxed) != 0 {
        UNDO.fetch_or(1, Ordering::Relaxed);
    }
    if DARK.swap(false, Ordering::Relaxed) {
        UNDO.fetch_or(2, Ordering::Relaxed);
    }
    if LOCK_K.swap(0, Ordering::Relaxed) != 0 {
        UNDO.fetch_or(4, Ordering::Relaxed);
    }
    WAVE_OFF.store(false, Ordering::Relaxed);
    if WAVE_K.swap(0, Ordering::Relaxed) != 0 {
        UNDO.fetch_or(8, Ordering::Relaxed);
    }
    NEXT.store(0, Ordering::Relaxed);
}

/// Unload (worker stopped, script thread still open): reset and undo now, not on a later tick.
pub fn shutdown() {
    reset_all();
    crate::playerx::shutdown();
    crate::vehx::shutdown();
    crate::vehtune::shutdown();
    crate::guardx::shutdown();
    crate::trainerx::shutdown();
    crate::trainerfx::shutdown();
    crate::trainerz::shutdown();
    crate::trainerq::shutdown();
    let undo = UNDO.swap(0, Ordering::Relaxed);
    if undo != 0 {
        crate::scriptthread::call(move || {
            if undo & 1 != 0 {
                native(CLEAR_WIND_DIRECTION, &[]);
            }
            if undo & 2 != 0 {
                native(DISABLE_LODLIGHTS, &[0]);
                native(DISABLE_VEHICLE_DISTANTLIGHTS, &[0]);
            }
            clock(None, undo & 4 != 0);
            waves(0, undo & 8 != 0);
        });
    }
}

/// Script-thread frame: the per-frame parts (camera FOV and shake, walk styles).
pub fn frame() {
    crate::camerafov::frame();
    crate::walk::frame();
    crate::playerx::frame();
    crate::vehx::frame();
    crate::guardx::frame();
    crate::phone::frame();
    crate::trainerx::frame();
    crate::trainerfx::frame();
    crate::trainerz::frame();
    crate::trainerq::frame();
    // last: the map camera holds time at 0 after the time scale rows had their say
}

pub fn ext_label(i: usize) -> String {
    match i {
        t @ BASE..END => label(t),
        t @ crate::hud::BASE..crate::hud::END => crate::hud::label(t),
        t @ crate::camerafov::BASE..crate::camerafov::END => crate::camerafov::label(t),
        t @ crate::walk::BASE..crate::walk::END => crate::walk::label(t),
        t @ crate::teleports::BASE..crate::teleports::END => crate::teleports::label(t),
        t @ crate::vehlooks::BASE..crate::vehlooks::END => crate::vehlooks::label(t),
        t @ crate::weaponmods::BASE..crate::weaponmods::END => crate::weaponmods::label(t),
        t @ crate::playerx::BASE..crate::playerx::END => crate::playerx::label(t),
        t @ crate::vehx::BASE..crate::vehx::END => crate::vehx::label(t),
        t @ crate::guardx::BASE..crate::guardx::END => crate::guardx::label(t),
        t @ crate::phone::BASE..crate::phone::END => crate::phone::label(t),
        t @ crate::cheats::BASE..crate::cheats::END => crate::cheats::label(t),
        t @ crate::vehtune::BASE..crate::vehtune::END => crate::vehtune::label(t),
        t @ crate::trainerx::BASE..crate::trainerx::END => crate::trainerx::label(t),
        t @ crate::trainerfx::BASE..crate::trainerfx::END => crate::trainerfx::label(t),
        t @ crate::tpx::BASE..crate::tpx::END => crate::tpx::label(t),
        _ => String::new(),
    }
}

pub fn ext_help(i: usize) -> &'static str {
    match i {
        t @ BASE..END => help(t),
        t @ crate::hud::BASE..crate::hud::END => crate::hud::help(t),
        t @ crate::camerafov::BASE..crate::camerafov::END => crate::camerafov::help(t),
        t @ crate::walk::BASE..crate::walk::END => crate::walk::help(t),
        t @ crate::teleports::BASE..crate::teleports::END => crate::teleports::help(t),
        t @ crate::vehlooks::BASE..crate::vehlooks::END => crate::vehlooks::help(t),
        t @ crate::weaponmods::BASE..crate::weaponmods::END => crate::weaponmods::help(t),
        t @ crate::playerx::BASE..crate::playerx::END => crate::playerx::help(t),
        t @ crate::vehx::BASE..crate::vehx::END => crate::vehx::help(t),
        t @ crate::guardx::BASE..crate::guardx::END => crate::guardx::help(t),
        t @ crate::phone::BASE..crate::phone::END => crate::phone::help(t),
        t @ crate::cheats::BASE..crate::cheats::END => crate::cheats::help(t),
        t @ crate::vehtune::BASE..crate::vehtune::END => crate::vehtune::help(t),
        t @ crate::trainerx::BASE..crate::trainerx::END => crate::trainerx::help(t),
        t @ crate::trainerfx::BASE..crate::trainerfx::END => crate::trainerfx::help(t),
        t @ crate::tpx::BASE..crate::tpx::END => crate::tpx::help(t),
        _ => "",
    }
}

pub fn ext_activate(g: &Game, i: usize) -> String {
    match i {
        t @ BASE..END => activate(g, t),
        t @ crate::hud::BASE..crate::hud::END => crate::hud::activate(t, true),
        t @ crate::camerafov::BASE..crate::camerafov::END => crate::camerafov::activate(t, true),
        t @ crate::walk::BASE..crate::walk::END => crate::walk::step(g, t, true),
        t @ crate::teleports::BASE..crate::teleports::END => crate::teleports::go(g, t),
        t @ crate::vehlooks::BASE..crate::vehlooks::END => crate::vehlooks::step(g, t, true),
        t @ crate::weaponmods::BASE..crate::weaponmods::END => crate::weaponmods::activate(g, t, true),
        t @ crate::playerx::BASE..crate::playerx::END => crate::playerx::activate(t, true),
        t @ crate::vehx::BASE..crate::vehx::END => crate::vehx::activate(g, t, true),
        t @ crate::guardx::BASE..crate::guardx::END => crate::guardx::activate(g, t, true),
        t @ crate::phone::BASE..crate::phone::END => crate::phone::activate(t),
        t @ crate::cheats::BASE..crate::cheats::END => crate::cheats::activate(g, t),
        t @ crate::vehtune::BASE..crate::vehtune::END => crate::vehtune::activate(g, t, true),
        t @ crate::trainerx::BASE..crate::trainerx::END => crate::trainerx::activate(g, t, true),
        t @ crate::trainerfx::BASE..crate::trainerfx::END => crate::trainerfx::activate(t, true),
        t @ crate::tpx::BASE..crate::tpx::END => crate::tpx::activate(g, t, true),
        _ => String::new(),
    }
}

pub fn ext_slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        t @ BASE..END => slider(t),
        t @ crate::hud::BASE..crate::hud::END => crate::hud::slider(t),
        t @ crate::camerafov::BASE..crate::camerafov::END => crate::camerafov::slider(t),
        t @ crate::walk::BASE..crate::walk::END => crate::walk::slider(t),
        crate::teleports::TYPE => None,
        crate::teleports::BASE..crate::teleports::END => Some((None, 1)),
        t @ crate::vehlooks::BASE..crate::vehlooks::END => crate::vehlooks::slider(t),
        t @ crate::weaponmods::BASE..crate::weaponmods::END => crate::weaponmods::slider(t),
        t @ crate::playerx::BASE..crate::playerx::END => crate::playerx::slider(t),
        t @ crate::vehx::BASE..crate::vehx::END => crate::vehx::slider(t),
        t @ crate::guardx::BASE..crate::guardx::END => crate::guardx::slider(t),
        t @ crate::vehtune::BASE..crate::vehtune::END => crate::vehtune::slider(t),
        t @ crate::trainerx::BASE..crate::trainerx::END => crate::trainerx::slider(t),
        t @ crate::trainerfx::BASE..crate::trainerfx::END => crate::trainerfx::slider(t),
        t @ crate::tpx::BASE..crate::tpx::END => crate::tpx::slider(t),
        _ => None,
    }
}

pub fn ext_slide_back(g: &Game, i: usize) -> String {
    match i {
        t @ BASE..END => slide_back(t),
        t @ crate::hud::BASE..crate::hud::END => crate::hud::activate(t, false),
        t @ crate::camerafov::BASE..crate::camerafov::END => crate::camerafov::activate(t, false),
        t @ crate::walk::BASE..crate::walk::END => crate::walk::step(g, t, false),
        t @ crate::teleports::BASE..crate::teleports::END => crate::teleports::record(g, t),
        t @ crate::vehlooks::BASE..crate::vehlooks::END => crate::vehlooks::step(g, t, false),
        t @ crate::weaponmods::BASE..crate::weaponmods::END => crate::weaponmods::activate(g, t, false),
        t @ crate::playerx::BASE..crate::playerx::END => crate::playerx::activate(t, false),
        t @ crate::vehx::BASE..crate::vehx::END => crate::vehx::activate(g, t, false),
        t @ crate::guardx::BASE..crate::guardx::END => crate::guardx::activate(g, t, false),
        t @ crate::vehtune::BASE..crate::vehtune::END => crate::vehtune::activate(g, t, false),
        t @ crate::trainerx::BASE..crate::trainerx::END => crate::trainerx::activate(g, t, false),
        t @ crate::trainerfx::BASE..crate::trainerfx::END => crate::trainerfx::activate(t, false),
        t @ crate::tpx::BASE..crate::tpx::END => crate::tpx::activate(g, t, false),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn undo_kept_when_the_job_does_not_run() {
        use std::sync::atomic::Ordering;
        // no script thread in tests: call_for returns None at once
        super::apply(0, 0, false, None, 0, 14);
        assert_eq!(super::UNDO.swap(0, Ordering::Relaxed) & 14, 14);
    }

    #[test]
    fn calm_water_leaves_the_scaler_to_the_waves_row() {
        use super::{WAVE_SCALES, calm_scale_of, calm_write};
        // alone: its scale each tick, the game's 1.0 once when it goes off, else nothing
        assert_eq!(calm_write(2, false, false), Some(WAVE_SCALES[2]));
        assert_eq!(calm_write(0, true, false), Some(1.0));
        assert_eq!(calm_write(0, false, false), None);
        // with the trainer's Waves row on: never, neither its scale nor the undo
        assert_eq!(calm_write(2, false, true), None);
        assert_eq!(calm_write(1, true, true), None);
        assert_eq!(calm_write(0, true, true), None);
        // what the Waves row hands back when it goes off
        assert_eq!(calm_scale_of(0), None);
        assert_eq!(calm_scale_of(1), Some(0.0));
        assert_eq!(calm_scale_of(2), Some(WAVE_SCALES[2]));
    }

    #[test]
    fn calm_water_slider_and_fail() {
        use super::*;
        assert_eq!(WAVE_SCALES[0], 1.0, "index 0 is the game's own scale");
        let n = WAVE_SCALES.len();
        assert_eq!(slide_back(WAVES), label(WAVES));
        assert_eq!(slider(WAVES), Some((Some(n - 1), n)));
        // a failed call switches the row off and says so
        wave_fail();
        assert_eq!(WAVE_K.load(Ordering::Relaxed), 0);
        assert!(label(WAVES).ends_with(tr("off (see log)")));
        // moving the slider again clears that; back to game queues the undo
        step(WAVES, true);
        assert!(!WAVE_OFF.load(Ordering::Relaxed) && label(WAVES).ends_with(tr("flat")));
        step(WAVES, false);
        assert_eq!(WAVE_K.load(Ordering::Relaxed), 0);
        // with no script thread the job does not run: nothing switched off by itself
        waves(0, false);
        assert!(!WAVE_OFF.load(Ordering::Relaxed));
    }

    #[test]
    fn time_lock_slider() {
        assert_eq!(super::lock_hour(0), None);
        assert_eq!(super::lock_hour(1), Some(0));
        assert_eq!(super::lock_hour(13), Some(12));
        assert_eq!(super::lock_hour(24), Some(23));
        assert_eq!(super::lock_hour(25), None);
    }

    #[test]
    fn freeze_and_time_lock_share_the_clock() {
        use std::sync::atomic::Ordering;
        // the clock runs again only when neither Freeze time nor Lock time holds it
        assert!(super::clock_may_run(false, false));
        assert!(!super::clock_may_run(true, false));
        assert!(!super::clock_may_run(false, true));
        let was = super::LOCK_K.swap(13, Ordering::Relaxed);
        assert!(super::time_locked());
        super::LOCK_K.store(0, Ordering::Relaxed);
        assert!(!super::time_locked());
        super::LOCK_K.store(was, Ordering::Relaxed);
    }

    #[test]
    fn ranges_do_not_overlap() {
        let r = [
            (super::BASE, super::END),
            (crate::hud::BASE, crate::hud::END),
            (crate::camerafov::BASE, crate::camerafov::END),
            (crate::walk::BASE, crate::walk::END),
            (crate::teleports::BASE, crate::teleports::END),
            (crate::vehlooks::BASE, crate::vehlooks::END),
            (crate::weaponmods::BASE, crate::weaponmods::END),
            (crate::playerx::BASE, crate::playerx::END),
            (crate::vehx::BASE, crate::vehx::END),
            (crate::guardx::BASE, crate::guardx::END),
            (crate::phone::BASE, crate::phone::END),
            (crate::cheats::BASE, crate::cheats::END),
            (crate::vehtune::BASE, crate::vehtune::END),
            (crate::trainerx::BASE, crate::trainerx::END),
            (crate::trainerfx::BASE, crate::trainerfx::END),
            (crate::tpx::BASE, crate::tpx::END),
        ];
        for w in r.windows(2) {
            assert!(w[0].0 < w[0].1 && w[0].1 <= w[1].0, "{w:?}");
        }
        assert!(r[0].0 >= super::EXT_BASE && r[r.len() - 1].1 <= super::EXT_END);
    }
}
