// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Bodyguard extras (ids 4280..4286, worldx.rs dispatch): formation and a weapon per bodyguard.
//! Formation sets the player's group formation and spacing (the bodyguards are members of your
//! group, people.rs `guard`) and places new bodyguards in that shape around you. The weapon rows
//! pick one of people.rs's bodyguard loadouts per guard (mixed = the usual one-of-each order).
//! Every command used here is in natives-gta6-merged.json (see FEATURE-GAPS.md, gaps5).
//! Experimental: not tested in game. Game formation, Reset everything and unload put the group back.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

// natives (natives-gta6-merged.json; a group is an entity, 2 cells)
const GET_PED_GROUP_INDEX: u64 = 0x4B18_598A_0E9D_1ECC;
const SET_GROUP_FORMATION: u64 = 0x5081_73E1_31D0_A03C;
const SET_GROUP_FORMATION_SPACING: u64 = 0xB3D7_36E9_E262_BAFF;

pub const BASE: usize = 4280;
pub const FORMATION: usize = BASE;
/// Weapon rows for bodyguards 1..=GUARDS.
pub const WEAPON: usize = BASE + 1;
pub const GUARDS: usize = 5;
pub const END: usize = WEAPON + GUARDS;
pub const IDS: [usize; 1 + GUARDS] = [FORMATION, WEAPON, WEAPON + 1, WEAPON + 2, WEAPON + 3, WEAPON + 4];

/// (name, the game's group formation type, spacing in m; -1 = the game's own).
/// Types follow GTA V's (0 default follow, 1 circle around the leader, 3 line abreast); VI's are unchecked.
pub const FORMATIONS: [(&str, u64, f32); 5] = [("game", 0, -1.0), ("Loose", 0, 5.0), ("Circle", 1, 3.0), ("Line", 3, 2.0), ("Tight", 0, 1.2)];
/// Weapon names for people.rs GUARD_LOADOUTS, in that order; slider value 0 is "mixed".
pub const WEAPON_NAMES: [&str; 5] = ["Assault rifle", "SMG", "Pump shotgun", "Sniper rifle", "Heavy weapon"];

static FORM_K: AtomicUsize = AtomicUsize::new(0);
static WEAPON_K: [AtomicUsize; GUARDS] = [const { AtomicUsize::new(0) }; GUARDS];
/// The group whose formation we changed, and which formation it has.
static APPLIED: Mutex<Option<(usize, [u64; 2])>> = Mutex::new(None);
static FRAMES: AtomicU32 = AtomicU32::new(0);

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn form_name(k: usize) -> &'static str {
    match k % FORMATIONS.len() {
        1 => tr("Loose"),
        2 => tr("Circle"),
        3 => tr("Line"),
        4 => tr("Tight"),
        _ => tr("game"),
    }
}

fn weapon_name(j: usize) -> &'static str {
    match j {
        0 => tr("Assault rifle"),
        1 => tr("SMG"),
        2 => tr("Pump shotgun"),
        3 => tr("Sniper rifle"),
        _ => tr("Heavy weapon"),
    }
}

/// Slider value of a weapon row -> index into people.rs GUARD_LOADOUTS (None = mixed).
fn weapon_pick(k: usize) -> Option<usize> {
    (1..=WEAPON_NAMES.len()).contains(&k).then(|| k - 1)
}

/// The loadout index guard `i` gets: its own pick, or (mixed) one of each in turn.
pub fn loadout_index(i: usize, n_loadouts: usize) -> usize {
    let k = WEAPON_K.get(i).map_or(0, |a| a.load(Ordering::Relaxed));
    weapon_pick(k).unwrap_or(i) % n_loadouts.max(1)
}

pub fn label(i: usize) -> String {
    match i {
        FORMATION => format!("{}: {}", tr("Bodyguard formation"), form_name(FORM_K.load(Ordering::Relaxed))),
        w @ WEAPON..END => {
            let k = WEAPON_K[w - WEAPON].load(Ordering::Relaxed);
            let name = weapon_pick(k).map_or(tr("mixed"), weapon_name);
            format!("{} {}: {name}", tr("Bodyguard weapon"), w - WEAPON + 1)
        }
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        FORMATION => tr("Left / Right: game, loose, circle, line, tight; how bodyguards follow you and where new ones stand (experimental)"),
        WEAPON..END => tr("Left / Right: this bodyguard's weapon (mixed = the usual set); a guard already out gets it added at once (experimental)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        FORMATION => Some((Some(FORM_K.load(Ordering::Relaxed)), FORMATIONS.len())),
        w @ WEAPON..END => Some((Some(WEAPON_K[w - WEAPON].load(Ordering::Relaxed)), WEAPON_NAMES.len() + 1)),
        _ => None,
    }
}

fn step(a: &AtomicUsize, n: usize, fwd: bool) -> usize {
    let v = (a.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
    a.store(v, Ordering::Relaxed);
    v
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        FORMATION => {
            step(&FORM_K, FORMATIONS.len(), fwd);
            FRAMES.store(0, Ordering::Relaxed);
            label(i)
        }
        w @ WEAPON..END => {
            step(&WEAPON_K[w - WEAPON], WEAPON_NAMES.len() + 1, fwd);
            let k = w - WEAPON;
            if crate::people::guards().get(k).is_none() {
                return label(i);
            }
            let r = crate::people::rearm_guard(g, k);
            format!("{}: {r}", label(i))
        }
        _ => String::new(),
    }
}

/// Menu > Reset everything: game formation, mixed weapons; the next script frames put the group back.
pub fn reset() {
    FORM_K.store(0, Ordering::Relaxed);
    FRAMES.store(0, Ordering::Relaxed);
    for a in &WEAPON_K {
        a.store(0, Ordering::Relaxed);
    }
}

/// Unload: put the group's formation back now (script thread still open).
pub fn shutdown() {
    reset();
    if APPLIED.lock().unwrap().is_some() {
        crate::scriptthread::call(|| {
            if let Some((_, grp)) = APPLIED.lock().unwrap().take() {
                set(grp, 0);
            }
        });
    }
}

fn set(grp: [u64; 2], k: usize) {
    let (_, ty, gap) = FORMATIONS[k % FORMATIONS.len()];
    native(SET_GROUP_FORMATION, &[grp[0], grp[1], ty]);
    native(SET_GROUP_FORMATION_SPACING, &[grp[0], grp[1], f(gap), f(gap), f(gap)]);
}

/// Every script frame (worldx::frame); works once a second, or at once after a change.
pub fn frame() {
    if FRAMES.fetch_add(1, Ordering::Relaxed) % 60 != 0 {
        return;
    }
    let want = FORM_K.load(Ordering::Relaxed) % FORMATIONS.len();
    let Ok(mut applied) = APPLIED.try_lock() else { return };
    if want == 0 && applied.is_none() {
        return;
    }
    let Some(me) = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]).filter(|h| h[0] != 0) else { return };
    let Some(grp) = native(GET_PED_GROUP_INDEX, &me).map(|r| [r[0], r[1]]).filter(|g| g[0] != 0) else { return };
    if *applied == Some((want, grp)) {
        return;
    }
    // a different group (Play as) or game formation: put the one we changed back first
    if let Some((_, old)) = applied.take() {
        set(old, 0);
    }
    if want != 0 {
        set(grp, want);
        *applied = Some((want, grp));
    }
    crate::log!("guardx: formation {} on group {grp:x?}", FORMATIONS[want].0);
}

/// Where bodyguard `i` of `n` stands in formation `k`, in metres in your frame (x right, y ahead).
/// None for the game formation (people.rs keeps its spiral).
pub fn offset(k: usize, i: usize, n: usize) -> Option<[f32; 2]> {
    let side = if i % 2 == 0 { -1.0 } else { 1.0 };
    let row = (i / 2 + 1) as f32;
    match k % FORMATIONS.len() {
        1 => Some([side * 2.5 * row, -3.0 * row]),
        2 => {
            let a = std::f32::consts::TAU * i as f32 / n.max(1) as f32;
            Some([FORMATIONS[2].2 * a.sin(), FORMATIONS[2].2 * a.cos()])
        }
        3 => Some([side * FORMATIONS[3].2 * row, 0.0]),
        4 => Some([side * 1.2 * row, -1.2 * row]),
        _ => None,
    }
}

/// Offset in your frame -> world x, y, from where you stand and the way you face (`fw`, x y).
pub fn to_world(p: [f32; 3], fw: [f32; 2], o: [f32; 2]) -> [f32; 2] {
    let len = fw[0].hypot(fw[1]);
    let (fx, fy) = if len > 1e-3 { (fw[0] / len, fw[1] / len) } else { (0.0, 1.0) };
    [p[0] + fy * o[0] + fx * o[1], p[1] - fx * o[0] + fy * o[1]]
}

/// Game heading (degrees, 0 = north, turning left) of a forward vector.
pub fn heading_of(fw: [f32; 2]) -> f32 {
    (-fw[0]).atan2(fw[1]).to_degrees()
}

/// Where new bodyguard `i` of `n` stands and faces under the chosen formation (None = game).
pub fn place(p: [f32; 3], fw: [f32; 2], i: usize, n: usize) -> Option<([f32; 2], f32)> {
    offset(FORM_K.load(Ordering::Relaxed), i, n).map(|o| (to_world(p, fw, o), heading_of(fw)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn formation_offsets() {
        for i in 0..GUARDS {
            assert_eq!(offset(0, i, GUARDS), None);
        }
        for k in 1..FORMATIONS.len() {
            let pts: Vec<[f32; 2]> = (0..GUARDS).map(|i| offset(k, i, GUARDS).unwrap()).collect();
            for (a, p) in pts.iter().enumerate() {
                assert!(p[0].hypot(p[1]) > 1.0, "k {k} guard {a} on top of you: {p:?}");
                for q in &pts[a + 1..] {
                    assert!((p[0] - q[0]).hypot(p[1] - q[1]) > 1.0, "k {k}: {p:?} {q:?}");
                }
            }
        }
        // circle: all at the spacing radius; line: level with you, alternating sides
        assert!((0..GUARDS).all(|i| near(offset(2, i, GUARDS).map(|p| p[0].hypot(p[1])).unwrap(), 3.0)));
        assert!((0..GUARDS).all(|i| offset(3, i, GUARDS).unwrap()[1] == 0.0));
        assert_eq!(offset(3, 0, GUARDS), Some([-2.0, 0.0]));
        assert_eq!(offset(3, 1, GUARDS), Some([2.0, 0.0]));
        assert_eq!(offset(3, 2, GUARDS), Some([-4.0, 0.0]));
        // loose and tight trail behind you
        assert!((0..GUARDS).all(|i| offset(1, i, GUARDS).unwrap()[1] < 0.0 && offset(4, i, GUARDS).unwrap()[1] < 0.0));
        // one guard in a circle stands ahead
        assert_eq!(offset(2, 0, 1).map(|p| near(p[1], 3.0)), Some(true));
    }

    #[test]
    fn frame_and_heading() {
        // facing north: right is +x
        assert_eq!(to_world([10.0, 20.0, 0.0], [0.0, 1.0], [2.0, -3.0]), [12.0, 17.0]);
        // facing east: right is -y (south), ahead is +x
        let w = to_world([0.0, 0.0, 0.0], [2.0, 0.0], [1.0, 1.0]);
        assert!(near(w[0], 1.0) && near(w[1], -1.0), "{w:?}");
        // no forward vector: as if facing north
        assert_eq!(to_world([0.0, 0.0, 0.0], [0.0, 0.0], [1.0, 0.0]), [1.0, 0.0]);
        assert!(near(heading_of([0.0, 1.0]), 0.0));
        assert!(near(heading_of([-1.0, 0.0]), 90.0));
        assert!(near(heading_of([1.0, 0.0]), -90.0));
    }

    #[test]
    fn cycling_and_weapons() {
        let a = AtomicUsize::new(0);
        assert_eq!(step(&a, 5, false), 4);
        assert_eq!(step(&a, 5, true), 0);
        assert_eq!(step(&a, 5, true), 1);
        assert_eq!(weapon_pick(0), None);
        assert_eq!(weapon_pick(1), Some(0));
        assert_eq!(weapon_pick(WEAPON_NAMES.len()), Some(WEAPON_NAMES.len() - 1));
        assert_eq!(weapon_pick(WEAPON_NAMES.len() + 1), None);
        // mixed: guard i gets loadout i (wrapping); a pick overrides it
        assert_eq!(loadout_index(3, 5), 3);
        assert_eq!(loadout_index(4, 3), 1);
        WEAPON_K[3].store(2, Ordering::Relaxed);
        assert_eq!(loadout_index(3, 5), 1);
        WEAPON_K[3].store(0, Ordering::Relaxed);
        assert_eq!(IDS.len(), END - BASE);
        assert!(IDS.windows(2).all(|w| w[1] == w[0] + 1));
    }
}
