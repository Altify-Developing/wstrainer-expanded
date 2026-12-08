// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Bodyguard extras (ids 4280..4286, worldx.rs dispatch): formation and a weapon per bodyguard.
//! Formation sets the player's group formation and spacing (the bodyguards are members of your
//! group, people.rs `guard`) and places new bodyguards in that shape around you. The weapon rows
//! pick one of people.rs's bodyguard loadouts per guard (mixed = the usual one-of-each order).
//! Every command used here is in natives-gta6-merged.json (see FEATURE-GAPS.md, gaps5).
//! Weapon rows are keyed by the guard's slot (people.rs `Guard`), and a guard already out is
//! rearmed on a small thread of its own, not the menu's. The formation is set again when the
//! group's members change.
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
/// The group whose formation we changed, which formation it has, and who was in it then.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Applied {
    k: usize,
    grp: [u64; 2],
    members: u64,
}
static APPLIED: Mutex<Option<Applied>> = Mutex::new(None);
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
            // the row's slot, not its place in the list: a guard that died does not shift the rows
            let slot = w - WEAPON;
            if crate::people::guard_in_slot(slot).is_none() {
                return label(i);
            }
            // the loadout task and the draw wait up to ~2 s: done on the rearm thread, not here
            rearm_later(g, slot);
            format!("{}: {}", label(i), tr("arming"))
        }
        _ => String::new(),
    }
}

/// Slots waiting for the rearm thread, oldest first, and whether that thread is running. Both
/// under one lock: the thread marks itself done in the same lock it finds the queue empty in, so
/// a slot added just as it ends starts a new thread instead of waiting for the next row step.
struct Rearm {
    q: Vec<usize>,
    running: bool,
}
static REARM: Mutex<Rearm> = Mutex::new(Rearm { q: Vec::new(), running: false });
static REARM_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Adds `slot` to the queue once: stepping a row several times rearms the guard once, with the
/// pick it has when the thread gets to it.
fn enqueue(q: &mut Vec<usize>, slot: usize) {
    if !q.contains(&slot) {
        q.push(slot);
    }
}

/// Queue `slot`; true when the caller must start the thread (none is running).
fn queue_slot(r: &mut Rearm, slot: usize) -> bool {
    enqueue(&mut r.q, slot);
    !std::mem::replace(&mut r.running, true)
}

/// The thread's next slot; None (and the thread marked not running) when the queue is empty or
/// unload has begun.
fn next_slot(r: &mut Rearm, stopping: bool) -> Option<usize> {
    let next = (!stopping && !r.q.is_empty()).then(|| r.q.remove(0));
    if next.is_none() {
        r.running = false;
    }
    next
}

/// Rearm the guard in `slot` off the menu thread (one thread, started when needed).
fn rearm_later(g: &Game, slot: usize) {
    if crate::stopping() || !queue_slot(&mut REARM.lock().unwrap(), slot) {
        return;
    }
    let g = *g;
    let mut t = REARM_THREAD.lock().unwrap();
    // an earlier thread has marked itself done and is only returning: wait for it, so unload
    // has one handle to join
    if let Some(old) = t.take() {
        let _ = old.join();
    }
    *t = Some(std::thread::spawn(move || {
        loop {
            let next = next_slot(&mut REARM.lock().unwrap(), crate::stopping());
            let Some(slot) = next else { break };
            let r = crate::guard("guard rearm", || crate::people::rearm_guard(&g, slot));
            crate::log!("guardx: guard slot {slot} rearm: {r}");
        }
    }));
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
    // the rearm thread sees `stopping` and ends after its current step; it must be gone before
    // the DLL is
    REARM.lock().unwrap().q.clear();
    if let Some(t) = REARM_THREAD.lock().unwrap().take() {
        let _ = t.join();
    }
    if APPLIED.lock().unwrap().is_some() {
        crate::scriptthread::call(|| {
            if let Some(a) = APPLIED.lock().unwrap().take() {
                set(a.grp, 0);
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
    let members = if want == 0 { 0 } else { members_key(&crate::people::group_members(me)) };
    let Some((restore, next)) = plan(*applied, want, grp, members) else { return };
    if let Some(old) = restore {
        set(old, 0);
    }
    if let Some(n) = next {
        set(n.grp, n.k);
    }
    *applied = next;
    crate::log!("guardx: formation {} on group {grp:x?} ({members:x} members key)", FORMATIONS[want].0);
}

/// One number for who is in the group, in any order (0 = nobody).
fn members_key(m: &[[u64; 2]]) -> u64 {
    m.iter().fold(0u64, |acc, p| {
        let h = (p[0] ^ p[1].rotate_left(32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        acc.wrapping_add(h ^ (h >> 29))
    })
}

/// What a frame does: (the group to put back to the game formation, the new state), or None
/// when nothing changed. The formation is set again when the group's members change (a guard
/// joins, dies or is dismissed), since the game may reset it then.
fn plan(applied: Option<Applied>, want: usize, grp: [u64; 2], members: u64) -> Option<(Option<[u64; 2]>, Option<Applied>)> {
    let next = (want != 0).then_some(Applied { k: want, grp, members });
    if applied == next {
        return None;
    }
    // a different group (Play as) or game formation: put the one we changed back first
    let restore = applied.filter(|a| a.grp != grp || want == 0).map(|a| a.grp);
    Some((restore, next))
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

    #[test]
    fn rearm_queue_holds_each_slot_once() {
        let mut q = Vec::new();
        enqueue(&mut q, 2);
        enqueue(&mut q, 0);
        enqueue(&mut q, 2);
        assert_eq!(q, [2, 0]);
    }

    #[test]
    fn rearm_thread_started_again_after_it_ends() {
        let mut r = Rearm { q: Vec::new(), running: false };
        assert!(queue_slot(&mut r, 1), "nothing running: start the thread");
        assert!(!queue_slot(&mut r, 3), "running: the thread takes it");
        assert_eq!(next_slot(&mut r, false), Some(1));
        assert_eq!(next_slot(&mut r, false), Some(3));
        assert_eq!(next_slot(&mut r, false), None);
        assert!(!r.running, "an empty queue ends the thread in the same lock");
        assert!(queue_slot(&mut r, 2), "a slot added after it ended starts a new one");
        // unload: the thread stops with the queue not empty
        assert_eq!(next_slot(&mut r, true), None);
        assert!(!r.running);
    }

    #[test]
    fn formation_set_again_when_the_group_changes() {
        let (a, b) = ([1, 0], [2, 0]);
        let m3 = members_key(&[[10, 0], [11, 0], [12, 0]]);
        assert_eq!(m3, members_key(&[[12, 0], [10, 0], [11, 0]]), "order does not matter");
        let m2 = members_key(&[[10, 0], [12, 0]]);
        assert_ne!(m3, m2);
        assert_eq!(members_key(&[]), 0);
        let on = |k, grp, members| Some(Applied { k, grp, members });
        // first time: set, nothing to put back
        assert_eq!(plan(None, 2, a, m3), Some((None, on(2, a, m3))));
        // same group, same members: nothing
        assert_eq!(plan(on(2, a, m3), 2, a, m3), None);
        // a guard died (or joined): set again on the same group, nothing put back
        assert_eq!(plan(on(2, a, m3), 2, a, m2), Some((None, on(2, a, m2))));
        // another group (Play as): the old one goes back to the game formation
        assert_eq!(plan(on(2, a, m3), 2, b, m3), Some((Some(a), on(2, b, m3))));
        // game formation chosen: put back, forget
        assert_eq!(plan(on(2, a, m3), 0, a, 0), Some((Some(a), None)));
        assert_eq!(plan(None, 0, a, 0), None);
    }
}
