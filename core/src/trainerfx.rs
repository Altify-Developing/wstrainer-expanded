// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 2 (ids 4383.., worldx.rs dispatch): screen effects (timecycle and animated
//! post effects), waves, ragdoll yourself, vehicle guns, radio. Hashes and argument shapes come
//! from the decompiled story scripts (handlers matched through rvamap.tsv); effect names are
//! joaat matches against openrage names-text.tsv / vocabulary.txt. See TRAINER-GAPS.md.
//! Experimental: not tested in game.

use crate::lang::tr;
use crate::scriptthread::{PLAYER_PED_ID, native, to_v3, v3};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

// natives (natives-gta6-merged.json / rvamap.tsv)
const SET_TIMECYCLE_MODIFIER: u64 = 0xDF6B_189F_EBC2_F881; // (hash)
const SET_TIMECYCLE_MODIFIER_STRENGTH: u64 = 0x3AB3_C0C8_0248_B363;
const CLEAR_TIMECYCLE_MODIFIER: u64 = 0x29CB_6E04_F1C0_B50D;
const PLAY_ANIMPOSTFX: u64 = 0x4750_A74C_6472_A2B3; // _PLAY_ANIMPOSTFX_STACKHASH (hash)
const STOP_ANIMPOSTFX: u64 = 0x0A91_EC79_125A_3413; // _ANIMPOSTFX_STOP_STACKHASH_POSTFX (hash)
const SET_CALMED_WAVE_HEIGHT_SCALER: u64 = 0x7231_1B09_CC69_CACF; // (float); scripts pass 1.0
const REQUEST_RAGDOLL_FOR_PED: u64 = 0x54B6_2956_7F80_CD9A; // (ped, &{u32 type, i32 min ms, i32 max ms})
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const GET_PED_IN_VEHICLE_SEAT: u64 = 0x8F49_AC99_44BF_22DD;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const IS_CONTROL_PRESSED: u64 = 0x6A8D_A5B5_0C5D_E432;
const SHOOT_SINGLE_BULLET_BETWEEN_COORDS: u64 = 0x389F_90D3_7989_AB34;
const SKIP_RADIO_FORWARD: u64 = 0x71D1_63DA_9224_4226;
const TURN_ENTITY_RADIO_ON: u64 = 0x31B0_1D2D_A84E_FE7B; // (entity, 0)
const TURN_ENTITY_RADIO_OFF: u64 = 0xE762_788D_9217_7600; // (entity, 0)
const GET_ENTITY_RADIO_IS_ON: u64 = 0x2D6C_7D8A_7350_6B74;
const INPUT_ATTACK: u64 = crate::actions::joaat("INPUT_ATTACK") as u64;
/// The ragdoll type the scripts use with timed falls (0x4349E22B, 5000 / 15000 ms).
const RAGDOLL_TYPE: u32 = 0x4349_E22B;
const RAGDOLL_MS: u32 = 4000;

/// Timecycle modifiers the scripts set (name: joaat match).
const TIMECYCLES: [(u32, &str); 8] = [
    (0xB8E8_9960, "drug trip"),
    (0x8C11_9028, "drug trip, red room"),
    (0xD447_9D4C, "scuba mask"),
    (0xC238_A337, "wind reflection"),
    (0x9961_1BA1, "calm sea"),
    (0xCE99_26AA, "no rain"),
    (0x3116_8456, "puzzle fail"),
    (0x02B7_4F80, "club fight"),
];
/// Animated post effects the scripts play (unnamed ones by their hash).
const POSTFXS: [(u32, &str); 7] = [
    (0x2772_8287, "low health"),
    (0xDABA_B33F, "out of stamina"),
    (0xC5FC_E4FE, "injured"),
    (0x5516_67AC, "abduction fire"),
    (0x229A_747B, "229a747b"),
    (0xFDBF_B5B7, "fdbfb5b7"),
    (0xBFD2_9591, "bfd29591"),
];
/// Wave height scaler; index 0 leaves the game's (1.0 is what scripts restore).
const WAVES: [(f32, &str); 5] = [(1.0, ""), (0.0, "flat"), (0.5, "calm"), (2.0, "rough"), (4.0, "storm")];
/// Weapon hashes the scripts fire with SHOOT_SINGLE_BULLET_BETWEEN_COORDS (most used first).
const VEH_WEAPONS: [(u32, &str); 4] = [(0x2F82_4957, "A"), (0x5875_B5DC, "B"), (0x6682_DF88, "C"), (0x3DB0_3763, "D")];
const GUN_EVERY: u32 = 4;

pub const BASE: usize = 4383;
pub const TIMECYCLE: usize = BASE;
pub const POSTFX: usize = BASE + 1;
pub const WAVE: usize = BASE + 2;
pub const RAGDOLL: usize = BASE + 3;
pub const VEH_GUNS: usize = BASE + 4;
pub const VEH_GUN_WEAPON: usize = BASE + 5;
pub const RADIO_SKIP: usize = BASE + 6;
pub const RADIO: usize = BASE + 7;
pub const END: usize = BASE + 8;
pub const IDS: [usize; 8] = [TIMECYCLE, POSTFX, WAVE, RAGDOLL, VEH_GUNS, VEH_GUN_WEAPON, RADIO_SKIP, RADIO];

static TC_K: AtomicUsize = AtomicUsize::new(0);
static FX_K: AtomicUsize = AtomicUsize::new(0);
static WAVE_K: AtomicUsize = AtomicUsize::new(0);
static GUN_K: AtomicUsize = AtomicUsize::new(0);
static GUNS_ON: AtomicU32 = AtomicU32::new(0);

struct State {
    /// timecycle and postfx applied (index), wave changed
    tc: usize,
    fx: usize,
    waved: bool,
    frame: u32,
}
static STATE: Mutex<State> = Mutex::new(State { tc: 0, fx: 0, waved: false, frame: 0 });

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn yes(id: u64, a: &[u64]) -> bool {
    native(id, a).is_some_and(|r| r[0] & 0xff != 0)
}

fn me() -> Option<[u64; 2]> {
    native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0)
}

fn my_vehicle(me: [u64; 2]) -> Option<[u64; 2]> {
    native(GET_VEHICLE_PED_IS_USING, &[me[0], me[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0)
}

fn pick(k: usize, names: &[&'static str]) -> String {
    if k == 0 { tr("off").into() } else { tr(names[k - 1]).into() }
}

// ---------- plain functions (menu rows and chat aliases) ----------

/// Screen colour filter by step: 0 off, 1..=8 the TIMECYCLES list.
pub fn set_timecycle(k: usize) -> String {
    TC_K.store(k % (TIMECYCLES.len() + 1), Ordering::Relaxed);
    label(TIMECYCLE)
}

/// Animated screen effect by step: 0 off, 1..=7 the POSTFXS list.
pub fn set_postfx(k: usize) -> String {
    FX_K.store(k % (POSTFXS.len() + 1), Ordering::Relaxed);
    label(POSTFX)
}

/// Waves by step: 0 game, flat, calm, rough, storm.
pub fn set_waves(k: usize) -> String {
    WAVE_K.store(k % WAVES.len(), Ordering::Relaxed);
    label(WAVE)
}

/// Whether the Waves row is on something other than "game": it then owns the game's wave scaler
/// and World > Calm water (worldx.rs) leaves it alone.
pub(crate) fn waves_on() -> bool {
    WAVE_K.load(Ordering::Relaxed) != 0
}

/// The scale to write when the Waves row has just gone back to "game": Calm water's if that row
/// is on (it gets the scaler back at once, not on its next 2 s tick), else the game's 1.0.
fn scale_handed_back(calm: Option<f32>) -> f32 {
    calm.unwrap_or(1.0)
}

/// You fall over (ragdoll) for about 4 s.
pub fn ragdoll_me() -> String {
    let ok = crate::scriptthread::call(|| {
        let me = me()?;
        let mut buf = [0u32; 32];
        (buf[0], buf[1], buf[2]) = (RAGDOLL_TYPE, RAGDOLL_MS, RAGDOLL_MS);
        native(REQUEST_RAGDOLL_FOR_PED, &[me[0], me[1], buf.as_mut_ptr() as u64])
    })
    .flatten()
    .is_some();
    if ok { tr("Ragdoll!").into() } else { tr("no player").into() }
}

/// Vehicle guns on / off: hold fire (left mouse / RT) while driving to shoot ahead.
pub fn toggle_vehicle_guns() -> String {
    GUNS_ON.fetch_xor(1, Ordering::Relaxed);
    label(VEH_GUNS)
}

/// Next radio track.
pub fn radio_skip() -> String {
    crate::scriptthread::call(|| native(SKIP_RADIO_FORWARD, &[]));
    tr("Next track").into()
}

/// Radio of the car you are in: on, or off when it is on.
pub fn toggle_radio() -> String {
    let r = crate::scriptthread::call(|| {
        let v = my_vehicle(me()?)?;
        let on = yes(GET_ENTITY_RADIO_IS_ON, &[v[0], v[1], 0]);
        native(if on { TURN_ENTITY_RADIO_OFF } else { TURN_ENTITY_RADIO_ON }, &[v[0], v[1], 0]);
        Some(!on)
    })
    .flatten();
    match r {
        Some(true) => tr("Radio on").into(),
        Some(false) => tr("Radio off").into(),
        None => tr("get in a car first").into(),
    }
}

// ---------- menu glue ----------

pub fn label(i: usize) -> String {
    match i {
        TIMECYCLE => format!("{}: {}", tr("Screen filter"), pick(TC_K.load(Ordering::Relaxed), &TIMECYCLES.map(|x| x.1))),
        POSTFX => format!("{}: {}", tr("Screen effect"), pick(FX_K.load(Ordering::Relaxed), &POSTFXS.map(|x| x.1))),
        WAVE => {
            let k = WAVE_K.load(Ordering::Relaxed);
            format!("{}: {}", tr("Waves"), if k == 0 { tr("game") } else { tr(WAVES[k].1) })
        }
        RAGDOLL => tr("Ragdoll me").into(),
        VEH_GUNS => format!("{}: {}", tr("Vehicle guns"), crate::worldx::on_off(GUNS_ON.load(Ordering::Relaxed) != 0)),
        VEH_GUN_WEAPON => format!("{}: {}", tr("Vehicle gun type"), VEH_WEAPONS[GUN_K.load(Ordering::Relaxed)].1),
        RADIO_SKIP => tr("Radio: next track").into(),
        RADIO => tr("Car radio on / off").into(),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        TIMECYCLE => tr("Left / Right: a colour filter the story uses (drug trip, scuba mask...), or off (experimental)"),
        POSTFX => tr("Left / Right: an animated screen effect the story uses (low health, injured...), or off (experimental)"),
        WAVE => tr("Left / Right: sea wave height, game, flat to storm (experimental)"),
        RAGDOLL => tr("You fall over for about 4 s (experimental)"),
        VEH_GUNS => tr("While driving, hold fire to shoot from the front of the car (experimental)"),
        VEH_GUN_WEAPON => tr("Left / Right: which of the four script weapons the car guns fire (names unknown)"),
        RADIO_SKIP => tr("Skips to the next song on the radio"),
        RADIO => tr("Turns the radio of the car you are in on or off (experimental)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        TIMECYCLE => Some((Some(TC_K.load(Ordering::Relaxed)), TIMECYCLES.len() + 1)),
        POSTFX => Some((Some(FX_K.load(Ordering::Relaxed)), POSTFXS.len() + 1)),
        WAVE => Some((Some(WAVE_K.load(Ordering::Relaxed)), WAVES.len())),
        VEH_GUN_WEAPON => Some((Some(GUN_K.load(Ordering::Relaxed)), VEH_WEAPONS.len())),
        _ => None,
    }
}

fn step(a: &AtomicUsize, n: usize, fwd: bool) -> usize {
    (a.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n
}

pub fn activate(i: usize, fwd: bool) -> String {
    match i {
        TIMECYCLE => set_timecycle(step(&TC_K, TIMECYCLES.len() + 1, fwd)),
        POSTFX => set_postfx(step(&FX_K, POSTFXS.len() + 1, fwd)),
        WAVE => set_waves(step(&WAVE_K, WAVES.len(), fwd)),
        VEH_GUN_WEAPON => {
            GUN_K.store(step(&GUN_K, VEH_WEAPONS.len(), fwd), Ordering::Relaxed);
            label(i)
        }
        _ if !fwd => String::new(),
        RAGDOLL => ragdoll_me(),
        VEH_GUNS => toggle_vehicle_guns(),
        RADIO_SKIP => radio_skip(),
        RADIO => toggle_radio(),
        _ => String::new(),
    }
}

pub fn reset() {
    TC_K.store(0, Ordering::Relaxed);
    FX_K.store(0, Ordering::Relaxed);
    WAVE_K.store(0, Ordering::Relaxed);
    GUNS_ON.store(0, Ordering::Relaxed);
}

pub fn shutdown() {
    reset();
    let s = STATE.lock().unwrap();
    if s.tc == 0 && s.fx == 0 && !s.waved {
        return;
    }
    drop(s);
    crate::scriptthread::call(apply_effects);
}

/// Bring the screen effects and waves in line with the picks (changes only).
fn apply_effects() {
    let (tc, fx, wave) = (TC_K.load(Ordering::Relaxed), FX_K.load(Ordering::Relaxed), WAVE_K.load(Ordering::Relaxed));
    let mut s = STATE.lock().unwrap();
    if s.tc != tc {
        native(CLEAR_TIMECYCLE_MODIFIER, &[]);
        if tc != 0 {
            native(SET_TIMECYCLE_MODIFIER, &[u64::from(TIMECYCLES[tc - 1].0)]);
            native(SET_TIMECYCLE_MODIFIER_STRENGTH, &[f(1.0)]);
        }
        s.tc = tc;
    }
    if s.fx != fx {
        if s.fx != 0 {
            native(STOP_ANIMPOSTFX, &[u64::from(POSTFXS[s.fx - 1].0)]);
        }
        if fx != 0 {
            native(PLAY_ANIMPOSTFX, &[u64::from(POSTFXS[fx - 1].0)]);
        }
        s.fx = fx;
    }
    if wave != 0 {
        native(SET_CALMED_WAVE_HEIGHT_SCALER, &[f(WAVES[wave].0)]);
        s.waved = true;
    } else if std::mem::take(&mut s.waved) {
        native(SET_CALMED_WAVE_HEIGHT_SCALER, &[f(scale_handed_back(crate::worldx::calm_scale()))]);
    }
}

/// Every script frame (worldx::frame).
pub fn frame() {
    apply_effects();
    if GUNS_ON.load(Ordering::Relaxed) == 0 {
        return;
    }
    let n = {
        let mut s = STATE.lock().unwrap();
        s.frame = s.frame.wrapping_add(1);
        s.frame
    };
    if n % GUN_EVERY != 0 || !yes(IS_CONTROL_PRESSED, &[0, INPUT_ATTACK]) {
        return;
    }
    let Some(me) = me() else { return };
    let Some(v) = my_vehicle(me).filter(|v| native(GET_PED_IN_VEHICLE_SEAT, &[v[0], v[1], 0xffff_ffff, 0]).is_some_and(|r| [r[0], r[1]] == me)) else { return };
    let Some(at) = native(GET_ENTITY_COORDS, &[v[0], v[1], 0]).map(|r| to_v3(&r)).filter(|p| p.iter().all(|c| c.is_finite())) else { return };
    let Some(h) = native(GET_ENTITY_HEADING, &v).map(|r| f32::from_bits(r[0] as u32).to_radians()).filter(|h| h.is_finite()) else { return };
    let w = u64::from(VEH_WEAPONS[GUN_K.load(Ordering::Relaxed) % VEH_WEAPONS.len()].0);
    for (from, to) in gun_rays(at, h) {
        let (a, b) = (v3(from), v3(to));
        // from, to, damage, accuracy, weapon, owner ped, audible, invisible, speed (12 cells, as combat.rs)
        native(SHOOT_SINGLE_BULLET_BETWEEN_COORDS, &[a[0], a[1], b[0], b[1], 100, 1, w, me[0], me[1], 1, 0, f(-1.0)]);
    }
}

/// Two rays from the front corners of a car at `at` facing `h` radians (GTA heading: 0 = north,
/// counter-clockwise), 4 m ahead and 0.6 m up, out to 200 m.
fn gun_rays(at: [f32; 3], h: f32) -> [([f32; 3], [f32; 3]); 2] {
    let (fx, fy) = (-h.sin(), h.cos());
    let (rx, ry) = (fy, -fx);
    let ray = |side: f32| {
        let o = [at[0] + fx * 4.0 + rx * side, at[1] + fy * 4.0 + ry * side, at[2] + 0.6];
        (o, [o[0] + fx * 200.0, o[1] + fy * 200.0, o[2]])
    };
    [ray(-1.0), ray(1.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_wrap_and_reset() {
        set_timecycle(TIMECYCLES.len() + 1);
        assert_eq!(TC_K.load(Ordering::Relaxed), 0);
        assert_eq!(activate(POSTFX, false), label(POSTFX));
        assert_eq!(FX_K.load(Ordering::Relaxed), POSTFXS.len());
        set_waves(2);
        reset();
        assert_eq!((TC_K.load(Ordering::Relaxed), FX_K.load(Ordering::Relaxed), WAVE_K.load(Ordering::Relaxed)), (0, 0, 0));
        assert!(IDS.iter().all(|&i| !label(i).is_empty() && !help(i).is_empty()));
    }

    #[test]
    fn waves_hands_the_scaler_back_to_calm_water() {
        assert_eq!(scale_handed_back(None), 1.0, "Calm water on game: the game's own height");
        assert_eq!(scale_handed_back(Some(0.4)), 0.4, "Calm water on: its height, not 1.0");
    }

    #[test]
    fn effect_tables_and_labels() {
        crate::lang::english(|| {
            assert_eq!(pick(0, &["a"]), "off");
            assert_eq!(pick(1, &["a", "b"]), "a");
        });
        // the Off step plus every effect, with no hash twice
        for list in [&TIMECYCLES[..], &POSTFXS[..], &VEH_WEAPONS[..]] {
            for (i, a) in list.iter().enumerate() {
                assert!(list[..i].iter().all(|b| b.0 != a.0 && b.1 != a.1), "{a:?}");
            }
        }
        assert_eq!(WAVES[0].0, 1.0, "index 0 is the game's scaler");
        assert!(WAVES[1..].iter().all(|w| w.0.is_finite() && w.0 >= 0.0 && !w.1.is_empty()));
        assert_eq!(slider(VEH_GUN_WEAPON).map(|x| x.1), Some(VEH_WEAPONS.len()));
        assert_eq!(slider(RAGDOLL), None);
        assert_eq!(activate(RAGDOLL, false), "", "Left on a button row does nothing");
    }

    #[test]
    fn gun_rays_point_ahead() {
        // heading 0 faces north (+y)
        let [(a, b), (c, _)] = gun_rays([0.0; 3], 0.0);
        assert!(a[1] > 3.9 && b[1] > 200.0 && (a[0] + c[0]).abs() < 1e-4 && a[0] != c[0]);
    }
}
