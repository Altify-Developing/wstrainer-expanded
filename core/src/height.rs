// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//! Ped height, 0.70x to 1.30x, by lengthening the skeleton's segments (see HEIGHT.md).
//!
//! The main SKEL_ bones have no scale lane in this build, so the body is not scaled; instead the
//! translation lane of each main-chain bone (its offset from its parent, i.e. the segment length)
//! is multiplied by the factor. Joints stay connected and the mesh between them stretches with
//! them; limb thickness is unchanged. Face bones (children of SKEL_Head) and toes keep their
//! offsets (head and feet stay their own size), fingers take 85%. The body is scaled about
//! SKEL_ROOT, then lifted along entity z by exactly what the lowest foot would have moved: forward
//! kinematics on this frame's pose, once as animated and once with the factor on every offset that
//! will really be written (a bone with no translation lane keeps its length). The lift goes on
//! SKEL_ROOT's own translation lane, else on the root's children; with neither the legs keep their
//! length and only the upper body scales. So the feet stay where the animation put them (no
//! sinking or floating, crouches and jumps included). Calf and foot of each leg take their own
//! factor so a higher foot (slope, step) also stays put. A scaled ped sitting in a vehicle gets no lift.
//! Lanes are written in bodyscale's skeleton hook (RVA 0x0429d220) before the update composes the
//! pose; originals (incl. the "bone default" marker) are recorded and written back at 1.0x.

use crate::lang::tr;
use crate::locate::Game;
use crate::mem::{ptr_ok, read};
use crate::perf::{FastMap as HashMap, FastSet as HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, TryLockError};

pub const STEPS: [f32; 13] = [0.70, 0.75, 0.80, 0.85, 0.90, 0.95, 1.0, 1.05, 1.10, 1.15, 1.20, 1.25, 1.30];
const ONE: usize = 6;
pub const BASE: usize = 2900;
pub const YOU: usize = BASE;
pub const PARTNER: usize = BASE + 1;
pub const SELECTED: usize = BASE + 2;
pub const END: usize = BASE + 3;
/// Rows for Character & body > Body sizes.
pub const BODY_IDS: [usize; 2] = [YOU, PARTNER];

const MARK: u32 = u32::MAX;
const QI: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Share of the height change the fingers take (hands stay a little smaller than the body).
const FINGER: f32 = 0.85;
/// Lift cap (metres per unit of factor change): never lift more than a leg length.
const MAX_DROP: f32 = 1.3;

const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let (mut h, mut i) = (0u32, 0);
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Bones whose offset from their parent is scaled, with their share of the change. Only SKEL_
/// bones: bodyscale writes translation lanes of helper bones (MH_, bm_, RB_), and two writers on
/// one persistent lane would compound. SKEL_ROOT itself is not scaled (it is the pivot).
const SCALED: &[(&str, f32)] = &[
    ("SKEL_Pelvis", 1.0),
    ("SKEL_Spine_Root", 1.0),
    ("SKEL_Spine0", 1.0),
    ("SKEL_Spine1", 1.0),
    ("SKEL_Spine2", 1.0),
    ("SKEL_Spine3", 1.0),
    ("SKEL_Neck_1", 1.0),
    ("SKEL_Neck_2", 1.0),
    ("SKEL_Head", 1.0),
    ("SKEL_L_Thigh", 1.0),
    ("SKEL_L_Calf", 1.0),
    ("SKEL_L_Foot", 1.0),
    ("SKEL_R_Thigh", 1.0),
    ("SKEL_R_Calf", 1.0),
    ("SKEL_R_Foot", 1.0),
    ("SKEL_L_Clavicle", 1.0),
    ("SKEL_L_UpperArm", 1.0),
    ("SKEL_L_Forearm", 1.0),
    ("SKEL_L_Hand", 1.0),
    ("SKEL_R_Clavicle", 1.0),
    ("SKEL_R_UpperArm", 1.0),
    ("SKEL_R_Forearm", 1.0),
    ("SKEL_R_Hand", 1.0),
    ("SKEL_L_Finger00", FINGER), ("SKEL_L_Finger01", FINGER), ("SKEL_L_Finger02", FINGER),
    ("SKEL_L_Finger10", FINGER), ("SKEL_L_Finger11", FINGER), ("SKEL_L_Finger12", FINGER),
    ("SKEL_L_Finger20", FINGER), ("SKEL_L_Finger21", FINGER), ("SKEL_L_Finger22", FINGER),
    ("SKEL_L_Finger30", FINGER), ("SKEL_L_Finger31", FINGER), ("SKEL_L_Finger32", FINGER),
    ("SKEL_L_Finger40", FINGER), ("SKEL_L_Finger41", FINGER), ("SKEL_L_Finger42", FINGER),
    ("SKEL_R_Finger00", FINGER), ("SKEL_R_Finger01", FINGER), ("SKEL_R_Finger02", FINGER),
    ("SKEL_R_Finger10", FINGER), ("SKEL_R_Finger11", FINGER), ("SKEL_R_Finger12", FINGER),
    ("SKEL_R_Finger20", FINGER), ("SKEL_R_Finger21", FINGER), ("SKEL_R_Finger22", FINGER),
    ("SKEL_R_Finger30", FINGER), ("SKEL_R_Finger31", FINGER), ("SKEL_R_Finger32", FINGER),
    ("SKEL_R_Finger40", FINGER), ("SKEL_R_Finger41", FINGER), ("SKEL_R_Finger42", FINGER),
];
const ROOT: &str = "SKEL_ROOT";
const FEET: [&str; 2] = ["SKEL_L_Foot", "SKEL_R_Foot"];
const THIGHS: [&str; 2] = ["SKEL_L_Thigh", "SKEL_R_Thigh"];
/// How far a leg's own factor may differ from the body's (slopes / stairs).
const LEG_SPREAD: f32 = 0.25;
/// Below this hip-to-foot height (m) the leg is folded (kneel, sit): it keeps the body factor.
const MIN_LEG: f32 = 0.25;

fn leg_side(name: &str) -> Option<usize> {
    match name {
        "SKEL_L_Calf" | "SKEL_L_Foot" => Some(0),
        "SKEL_R_Calf" | "SKEL_R_Foot" => Some(1),
        _ => None,
    }
}

/// Factor for one lower leg (calf + foot offsets) so its foot stays where the animation put it.
/// The body is scaled by `k` about the root and lifted by `lift`, so the hip moves to
/// root + lift + k * (hip - root); scaling the lower-leg offsets by `s` scales the hip-to-foot
/// vector by exactly `s` (rotations unchanged). Solve for the foot's original z:
/// s = (foot - root - lift - k * (hip - root)) / (foot - hip). The lowest foot gets s = k; a foot
/// higher up (uphill, on a step) would float for k > 1 and sink for k < 1 with plain k, so it gets
/// more than k when tall and less when short. (The case where every offset from the root down
/// scales; `leg_scale` is the general one.)
pub fn leg_factor(k: f32, lift: f32, root_z: f32, hip_z: f32, foot_z: f32) -> f32 {
    let leg = foot_z - hip_z;
    leg_scale(k, lift, &FootFk { foot: foot_z, hip_k: root_z + k * (hip_z - root_z), leg, leg_scaled: leg, root_q: QI }, true)
}

/// One link of a root-to-foot chain as the lift maths sees it: its offset from its parent (in the
/// parent's frame), its rotation, and the share of the factor that will really be written on the
/// offset (0 when the bone is not scaled or has no translation lane, so it keeps its length).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seg {
    pub t: [f32; 3],
    pub q: [f32; 4],
    pub share: f32,
}

/// What scaling does to one foot, in entity space, before any lift.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FootFk {
    /// Foot z as the animation has it.
    pub foot: f32,
    /// Hip z after the links from the root down to the thigh took the body factor (the foot
    /// itself when the chain has no known hip).
    pub hip_k: f32,
    /// Hip-to-foot z as animated.
    pub leg: f32,
    /// The part of it that scales (each lower-leg link weighted by its share).
    pub leg_scaled: f32,
    /// Rotation of the root bone (for a lift written in the root's frame).
    pub root_q: [f32; 4],
}

/// Forward kinematics of one chain (root first): links up to and including `hip` take the body
/// factor `k` by their share, the links after it are the lower leg.
pub(crate) fn foot_fk(chain: impl Iterator<Item = Seg>, hip: Option<usize>, k: f32) -> Option<FootFk> {
    let (mut p0, mut pk, mut r) = ([0.0f32; 3], [0.0f32; 3], QI);
    let (mut leg, mut leg_scaled, mut root_q, mut n) = (0.0f32, 0.0f32, QI, 0usize);
    for (i, s) in chain.enumerate() {
        let d = qrot(r, s.t);
        p0 = [p0[0] + d[0], p0[1] + d[1], p0[2] + d[2]];
        if hip.is_none_or(|h| i <= h) {
            let f = 1.0 + (k - 1.0) * s.share;
            pk = [pk[0] + d[0] * f, pk[1] + d[1] * f, pk[2] + d[2] * f];
        } else {
            leg += d[2];
            leg_scaled += d[2] * s.share;
        }
        r = qmul(r, s.q);
        if i == 0 {
            root_q = r;
        }
        n = i + 1;
    }
    let out = FootFk { foot: p0[2], hip_k: pk[2], leg, leg_scaled, root_q };
    (n > 0 && [out.foot, out.hip_k, out.leg, out.leg_scaled].iter().all(|x| x.is_finite())).then_some(out)
}

/// Where the foot ends (entity z, before the lift) when its lower leg takes factor `s`.
pub(crate) fn foot_after(f: &FootFk, s: f32) -> f32 {
    f.hip_k + f.leg + (s - 1.0) * f.leg_scaled
}

/// The lift (entity z) that puts the lowest foot back where the animation had it when every leg
/// takes the body factor: its original z minus where scaling moved it. Positive for k > 1 (the
/// longer legs push the body up), negative for k < 1. Capped at MAX_DROP per unit of factor.
pub(crate) fn lift_for(feet: &[Option<FootFk>; 2], k: f32) -> f32 {
    let low = feet.iter().flatten().min_by(|a, b| a.foot.total_cmp(&b.foot));
    let cap = MAX_DROP * (k - 1.0).abs();
    low.map_or(0.0, |f| (f.foot - foot_after(f, k)).clamp(-cap, cap))
}

/// Factor for one lower leg so that, with the body lifted by `lift`, its foot is back at its
/// animated z: solve hip_k + lift + leg + (s - 1) * leg_scaled = foot. `lifted` says whether a
/// lift can be written at all; without one the legs have to stay near their own length, so the
/// allowed range reaches from 1 to k instead of sitting around k.
// `!(a < b)` on purpose: NaN leaves the factor alone
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn leg_scale(k: f32, lift: f32, f: &FootFk, lifted: bool) -> f32 {
    if !(f.leg_scaled < -MIN_LEG) || ![k, lift, f.foot, f.hip_k, f.leg].iter().all(|x| x.is_finite()) {
        return k;
    }
    let s = 1.0 + (f.foot - lift - f.hip_k - f.leg) / f.leg_scaled;
    let (lo, hi) = if lifted { (k, k) } else { (k.min(1.0), k.max(1.0)) };
    if s.is_finite() { s.clamp(lo - LEG_SPREAD, hi + LEG_SPREAD).max(0.5) } else { k }
}

// ---- settings and targets ----------------------------------------------------------------
/// Saved: model hash -> step. Applies to every ped of that model (leads have their own models).
static MODELS: Mutex<Option<HashMap<u32, usize>>> = Mutex::new(None);
/// This session: ped -> step (Director's selected person, devcmd `height near`).
static PEDS: Mutex<Option<HashMap<u64, usize>>> = Mutex::new(None);
/// Who is played / the partner: (ped, model).
static WHO: Mutex<[(u64, u32); 2]> = Mutex::new([(0, 0); 2]);

#[derive(Default)]
struct Snap {
    models: HashMap<u32, f32>,
    peds: HashMap<u64, f32>,
    /// no lift (seated in a vehicle)
    still: HashSet<u64>,
    /// a moves.rs pose / workout runs on it: height paused (both would write the pelvis lane)
    paused: HashSet<u64>,
}
static SNAP: RwLock<Option<Snap>> = RwLock::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn factor(i: usize) -> f32 {
    STEPS[i.min(STEPS.len() - 1)]
}

fn publish() {
    let models: HashMap<u32, f32> = MODELS.lock().unwrap().iter().flatten().filter(|e| *e.1 != ONE).map(|(&m, &i)| (m, factor(i))).collect();
    let peds: HashMap<u64, f32> = PEDS.lock().unwrap().iter().flatten().map(|(&p, &i)| (p, factor(i))).collect();
    let any = !models.is_empty() || peds.values().any(|&f| f != 1.0);
    let mut s = SNAP.write().unwrap();
    let s = s.get_or_insert_with(Snap::default);
    s.models = models;
    s.peds = peds;
    if any {
        ACTIVE.store(true, Ordering::SeqCst);
    }
}

fn model_of(ped: u64) -> Option<u32> {
    read::<u64>(ped + 0x20).filter(|&mi| ptr_ok(mi)).and_then(|mi| read::<u32>(mi + 0x68)).filter(|&k| k != 0 && k != u32::MAX)
}

fn fmt(f: f32) -> String {
    format!("{f:.2}x")
}

pub fn label(id: usize) -> String {
    let (name, i) = match id {
        YOU => (tr("Height (you)"), who_step(0)),
        PARTNER => (tr("Height (partner)"), who_step(1)),
        _ => (tr("Height (selected)"), crate::director::selected_ped().and_then(ped_step)),
    };
    format!("{name}: {}", i.map_or("-".into(), |i| fmt(factor(i))))
}

pub fn help(id: usize) -> &'static str {
    match id {
        SELECTED => tr("Left / Right: height of the selected person, 0.70x to 1.30x (this session)"),
        _ => tr("Left / Right: height 0.70x to 1.30x, feet stay on the ground; saved for this character"),
    }
}

pub fn slider(id: usize) -> Option<(Option<usize>, usize)> {
    let i = match id {
        YOU => who_step(0),
        PARTNER => who_step(1),
        _ => crate::director::selected_ped().and_then(ped_step),
    };
    Some((Some(i.unwrap_or(ONE)), STEPS.len()))
}

fn who_step(w: usize) -> Option<usize> {
    let m = who_model(w);
    (m != 0).then(|| MODELS.lock().unwrap().as_ref().and_then(|s| s.get(&m).copied()).unwrap_or(ONE))
}

fn ped_step(ped: u64) -> Option<usize> {
    let own = PEDS.lock().unwrap().as_ref().and_then(|s| s.get(&ped).copied());
    own.or_else(|| model_of(ped).map(|m| MODELS.lock().unwrap().as_ref().and_then(|s| s.get(&m).copied()).unwrap_or(ONE)))
}

fn bump(i: usize, up: bool) -> usize {
    if up { (i + 1).min(STEPS.len() - 1) } else { i.saturating_sub(1) }
}

pub fn step(g: &Game, id: usize, up: bool) -> String {
    tick_now(g);
    match id {
        YOU | PARTNER => {
            let m = who_model(id - YOU);
            if m == 0 {
                return if id == YOU { "no player".into() } else { "no partner nearby".into() };
            }
            let i = bump(who_step(id - YOU).unwrap_or(ONE), up);
            set_model(m, i);
        }
        _ => {
            let Some(ped) = crate::director::selected_ped() else { return "select a placed person first (Director)".into() };
            set_ped(ped, factor(bump(ped_step(ped).unwrap_or(ONE), up)));
        }
    }
    crate::bodyscale::ensure_pose_hook(g);
    crate::settings::save();
    label(id)
}

fn set_model(m: u32, i: usize) {
    {
        let mut g = MODELS.lock().unwrap();
        let s = g.get_or_insert_with(HashMap::default);
        if i == ONE {
            s.remove(&m);
        } else {
            s.insert(m, i);
        }
    }
    publish();
}

fn nearest_step(k: f32) -> usize {
    (0..STEPS.len()).min_by(|&a, &b| (STEPS[a] - k).abs().total_cmp(&(STEPS[b] - k).abs())).unwrap_or(ONE)
}

fn set_ped(ped: u64, k: f32) {
    let mut s = PEDS.lock().unwrap();
    s.get_or_insert_with(HashMap::default).insert(ped, nearest_step(k));
    drop(s);
    publish();
}

pub fn to_settings() -> String {
    let mut v: Vec<String> = MODELS.lock().unwrap().iter().flatten().map(|(m, i)| format!("{m:08x}:{i:x}")).collect();
    v.sort();
    format!("height={}\n", v.join(","))
}

pub fn from_settings(get: &dyn Fn(&str) -> Option<String>) {
    let m: HashMap<u32, usize> = get("height")
        .unwrap_or_default()
        .split(',')
        .filter_map(|e| {
            let (m, i) = e.trim().split_once(':')?;
            let (m, i) = (u32::from_str_radix(m, 16).ok()?, usize::from_str_radix(i, 16).ok()?);
            (m != 0 && i < STEPS.len() && i != ONE).then_some((m, i))
        })
        .collect();
    *MODELS.lock().unwrap() = Some(m);
    publish();
}

pub fn reset_all() {
    *MODELS.lock().unwrap() = None;
    *PEDS.lock().unwrap() = None;
    publish();
}

/// Worker tick (menu thread): who is played and the partner, vehicle and moves.rs state.
pub fn tick(g: &Game) {
    // nothing scaled and nothing to undo: the pose hook skips every ped, so no pause list either
    // (tick_now keeps ACTIVE current every 500 ms)
    if !ACTIVE.load(Ordering::Relaxed) {
        if SNAP.read().unwrap().as_ref().is_some_and(|s| !s.paused.is_empty())
            && let Some(s) = SNAP.write().unwrap().as_mut()
        {
            s.paused.clear();
        }
        return tick_slow(g);
    }
    // a moves.rs pose takes the pelvis lane: check every tick, it is cheap
    // one lock at a time: never hold SNAP/WHO while waiting for RUN (the pose hook holds RUN)
    let mut peds: Vec<u64> = SNAP.read().unwrap().iter().flat_map(|s| s.peds.keys().copied()).collect();
    peds.extend(WHO.lock().unwrap().iter().map(|p| p.0));
    let run: Vec<u64> = run_lock().iter().flat_map(|r| r.peds.keys().copied()).collect();
    peds.extend(run);
    peds.retain(|&p| p != 0);
    let paused: HashSet<u64> = peds.into_iter().filter(|&p| crate::moves::pose_of(p).is_some()).collect();
    if let Some(s) = SNAP.write().unwrap().as_mut() {
        s.paused = paused;
    }
    tick_slow(g);
}

fn tick_slow(g: &Game) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut l = LAST.lock().unwrap();
        if l.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(500)) {
            return;
        }
        *l = Some(std::time::Instant::now());
    }
    tick_now(g);
}

fn tick_now(g: &Game) {
    let Ok(me) = crate::game::player_ped(g) else { return };
    let my_model = model_of(me).unwrap_or(0);
    let mut w = *WHO.lock().unwrap();
    w[0] = (me, my_model);
    static PARTNER_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut t = PARTNER_AT.lock().unwrap();
        // a pool scan plus a script-thread job: every 3 s while heights are in use or the menu is
        // open (its partner row), every 15 s otherwise
        let every = std::time::Duration::from_secs(if ACTIVE.load(Ordering::Relaxed) || crate::menu::is_open() { 3 } else { 15 });
        if t.is_none_or(|t| t.elapsed() > every) {
            *t = Some(std::time::Instant::now());
            w[1] = partner(g, me).unwrap_or((0, 0));
        }
    }
    *WHO.lock().unwrap() = w;
    // drop gone peds
    if let Some(p) = PEDS.lock().unwrap().as_mut() {
        p.retain(|&e, _| crate::game::world_position(e).is_some() && model_of(e).is_some());
    }
    publish();
    let mine = SNAP.read().unwrap().as_ref().and_then(|s| s.models.get(&my_model).copied()).unwrap_or(1.0);
    let seated = mine != 1.0 && crate::toggles::in_vehicle();
    let others = seated_others(g, me, w[1].0);
    if let Some(s) = SNAP.write().unwrap().as_mut() {
        s.still.clear();
        if seated {
            s.still.insert(me);
        }
        s.still.extend(others);
    }
    let any = SNAP.read().unwrap().as_ref().is_some_and(|s| !s.models.is_empty() || s.peds.values().any(|&f| f != 1.0));
    if any {
        crate::bodyscale::ensure_pose_hook(g);
    }
    let pending = run_lock().as_ref().is_some_and(|r| !r.peds.is_empty());
    ACTIVE.store(any || pending, Ordering::SeqCst);
}

/// Most peds checked per tick for "sitting in a vehicle" (one bounded script-thread job).
const SEATED_CHECK_MAX: usize = 32;

/// Scaled peds other than the player that sit in a vehicle: no lift for them (as for the player).
/// Candidates: the partner, per-ped heights, and every ped the pose hook currently scales.
fn seated_others(g: &Game, me: u64, partner: u64) -> Vec<u64> {
    let mut c: Vec<u64> = PEDS.lock().unwrap().iter().flat_map(|p| p.keys().copied()).collect();
    c.push(partner);
    let run: Vec<u64> = run_lock().iter().flat_map(|r| r.peds.keys().copied()).collect();
    c.extend(run);
    let c = seated_candidates(c, me);
    if c.is_empty() {
        return Vec::new();
    }
    let base = g.base;
    crate::scriptthread::call_for(std::time::Duration::from_millis(250), move || {
        use crate::scriptthread::{handle_of, native, IS_PED_SITTING_IN_ANY_VEHICLE};
        c.into_iter().filter(|&e| crate::game::world_position(e).is_some() && native(IS_PED_SITTING_IN_ANY_VEHICLE, &handle_of(base, e)).is_some_and(|r| r[0] & 0xff != 0)).collect::<Vec<u64>>()
    })
    .unwrap_or_default()
}

/// Unique, non-zero, not the player, at most SEATED_CHECK_MAX.
fn seated_candidates(mut c: Vec<u64>, me: u64) -> Vec<u64> {
    c.retain(|&p| p != 0 && p != me);
    c.sort_unstable();
    c.dedup();
    c.truncate(SEATED_CHECK_MAX);
    c
}

/// The other lead within 60 m (as bodyscale's partner).
fn partner(g: &Game, me: u64) -> Option<(u64, u32)> {
    const GET_ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
    let p = crate::game::world_position(me)?;
    let near = crate::people::peds_near(g, me, p, 60.0);
    let base = g.base;
    // Bounded: never stall the worker when the script thread is not ticking (pause menu,
    // loading); a job that times out is dropped, not run later on stale ped pointers.
    let e = crate::scriptthread::call_for(std::time::Duration::from_millis(250), move || {
        near.into_iter().find(|&e| {
            // handle_of gives [0, 0] for a ped freed since the scan (streamed out, deleted)
            let h = crate::scriptthread::handle_of(base, e);
            e != me && h[0] != 0 && crate::scriptthread::native(GET_ENTITY_MODEL, &h).is_some_and(|r| crate::character::LEADS.contains(&(r[0] as u32)))
        })
    })
    .flatten()?;
    Some((e, model_of(e)?))
}

// ---- devcmd ------------------------------------------------------------------------------
/// `height <k>` (you), `height partner <k>`, `height near <k>` (nearest person within 10 m),
/// `height selected <k>`, `height probe`, `height off`.
/// Model of WHO slot `w`. Copies the value out so the guard is dropped here: a `WHO.lock()` in a
/// `match` scrutinee lives to the end of the match, and `label` -> `who_step` locks WHO again on
/// the same thread (std Mutex is not re-entrant): that self-deadlock was the `height 1.3` hang.
#[allow(clippy::let_and_return)] // the guard is dropped on the `let` line, see above
fn who_model(w: usize) -> u32 {
    let m = WHO.lock().unwrap()[w].1;
    m
}

/// `height <k>` / `height partner <k>`: None if the factor is bad or nobody is in slot `w`.
fn set_who(w: usize, k: Option<f32>) -> Option<String> {
    let m = who_model(w);
    let k = k.filter(|_| m != 0)?;
    set_model(m, nearest_step(k));
    Some(label(if w == 0 { YOU } else { PARTNER }))
}

pub fn devcmd(g: &Game, w: &[&str]) -> String {
    tick_now(g);
    let num = |s: &str| s.parse::<f32>().ok().filter(|k| k.is_finite()).map(|k| k.clamp(STEPS[0], STEPS[STEPS.len() - 1]));
    let out = match w {
        ["probe"] => return REPORT.lock().unwrap().clone(),
        ["off"] => {
            reset_all();
            return "height: all back to 1.00x".into();
        }
        [k] => set_who(0, num(k)).unwrap_or_else(|| "bad factor or no player".into()),
        ["partner", k] => set_who(1, num(k)).unwrap_or_else(|| "bad factor or no partner".into()),
        ["selected", k] => match (num(k), crate::director::selected_ped()) {
            (Some(k), Some(p)) => {
                set_ped(p, k);
                label(SELECTED)
            }
            _ => "bad factor or nothing selected".into(),
        },
        ["near", k] => {
            let Ok(me) = crate::game::player_ped(g) else { return "no player".into() };
            let Some(p) = crate::game::world_position(me) else { return "no position".into() };
            let near = crate::people::peds_near(g, me, p, 10.0);
            let best = near.into_iter().filter(|&e| e != me).filter_map(|e| crate::game::world_position(e).map(|q| (e, (q[0] - p[0]).hypot(q[1] - p[1])))).min_by(|a, b| a.1.total_cmp(&b.1));
            match (num(k), best) {
                (Some(k), Some((e, d))) => {
                    set_ped(e, k);
                    format!("height {e:#x} ({d:.1} m) {}", fmt(k))
                }
                _ => "bad factor or nobody within 10 m".into(),
            }
        }
        _ => return "height <k> | height partner|selected|near <k> | height probe | height off".into(),
    };
    crate::bodyscale::ensure_pose_hook(g);
    ACTIVE.store(true, Ordering::SeqCst);
    out
}

// ---- the per-skeleton hook ---------------------------------------------------------------
struct Sb {
    pos: u64,
    tdef: [f32; 3],
    share: f32,
    /// parent is SKEL_ROOT: takes the lift
    top: bool,
    /// lower leg (calf, foot) of side 0 = L / 1 = R: takes that leg's own factor (slopes)
    leg: Option<usize>,
}
#[derive(Clone, Copy)]
struct Link {
    pos: Option<u64>,
    tdef: [f32; 3],
    rot: Option<u64>,
    qdef: [f32; 4],
    /// Share of the factor `apply` writes on this link's offset (0: not scaled, or no lane).
    share: f32,
}
/// What can take the lift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carrier {
    /// SKEL_ROOT's own translation lane (entity space).
    Root,
    /// The scaled children of the root (the first link of every foot chain is one of them).
    Tops,
    /// Nothing: the legs keep their length.
    None,
}
struct Foot {
    chain: Vec<Link>,
    /// index of the thigh (hip joint) in `chain`
    hip: Option<usize>,
    side: usize,
}
struct Lay {
    bones: Vec<Sb>,
    /// root .. foot, for each foot found
    feet: Vec<Foot>,
    carrier: Carrier,
    /// SKEL_ROOT's translation lane and rest offset, when it has a lane of its own
    root: Option<(u64, [f32; 3])>,
    report: String,
}
#[derive(Default)]
struct PedRun {
    wrote: HashMap<u64, ([u32; 3], [u32; 3])>,
}
#[derive(Default)]
struct Run {
    lays: HashMap<u64, Option<Lay>>,
    peds: HashMap<u64, PedRun>,
}
static RUN: Mutex<Option<Run>> = Mutex::new(None);
static REPORT: Mutex<String> = Mutex::new(String::new());

/// Worker side: RUN even if a panic poisoned it (the game-thread hook never blocks on it).
fn run_lock() -> MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Called by bodyscale's skeleton hook for every posed skeleton, after moves.rs, before the
/// update composes the pose. `mat` is the entity matrix pointer (ped + 0x40).
pub fn on_pose(ctx: u64, mat: u64) {
    if !ACTIVE.load(Ordering::Relaxed) || !ptr_ok(mat) {
        return;
    }
    // Guard: never re-enter on one thread, and never block the game's skeleton update on a lock
    // (try_* only; a busy lock skips this ped for one frame, as bodyscale and moves.rs do).
    thread_local!(static IN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if IN.with(|f| f.replace(true)) {
        return;
    }
    struct Out;
    impl Drop for Out {
        fn drop(&mut self) {
            IN.with(|f| f.set(false));
        }
    }
    let _out = Out;
    let ped = mat - 0x40;
    let (k, still) = {
        // game thread: never block; on contention skip this frame
        let s = match SNAP.try_read() {
            Ok(s) => s,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        let Some(s) = s.as_ref() else { return };
        let k = s.peds.get(&ped).copied().or_else(|| model_of(ped).and_then(|m| s.models.get(&m).copied())).unwrap_or(1.0);
        let k = if s.paused.contains(&ped) { 1.0 } else { k };
        (k, s.still.contains(&ped))
    };
    let mut run = match RUN.try_lock() {
        Ok(r) => r,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let run = run.get_or_insert_with(Run::default);
    if k == 1.0 || !k.is_finite() {
        if let Some(mut p) = run.peds.remove(&ped) {
            restore(&mut p.wrote);
        }
        return;
    }
    let (Some(tracks), Some(skel), Some(pool)) = (read::<u64>(ctx + 0xc0), read::<u64>(ctx + 0xc8), read::<u64>(ctx + 0xd8)) else { return };
    if !ptr_ok(tracks) || !ptr_ok(skel) || !ptr_ok(pool) {
        return;
    }
    let key = tracks ^ skel.rotate_left(16);
    if !run.lays.contains_key(&key) {
        if run.lays.len() > 64 {
            run.lays.clear();
        }
        let l = build(tracks, skel);
        if let Some(l) = &l {
            if let Ok(mut r) = REPORT.try_lock() {
                *r = l.report.clone();
            }
            crate::log::line(&format!("height: layout {key:#x}: {}", l.report));
        }
        run.lays.insert(key, l);
    }
    let Some(Some(l)) = run.lays.get(&key) else { return };
    if run.peds.len() > 96 {
        for p in run.peds.values_mut() {
            restore(&mut p.wrote);
        }
        run.peds.clear();
    }
    let pr = run.peds.entry(ped).or_default();
    apply(pool, l, k, still, &mut pr.wrote);
}

fn orig_of(slot: u64, wrote: &HashMap<u64, ([u32; 3], [u32; 3])>) -> Option<([u32; 3], [u32; 3])> {
    let cur = read::<[u32; 3]>(slot)?;
    let o = match wrote.get(&slot) {
        Some(&(o, w)) if w == cur => o,
        _ => cur,
    };
    Some((cur, o))
}

fn floats(b: [u32; 3], def: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| if b[i] == MARK { def[i] } else { f32::from_bits(b[i]) })
}

/// This frame's chains: each foot's forward kinematics, as animated and with the factor on the
/// offsets that will be written. Reads the original offsets (not what `apply` wrote last frame).
fn measure(pool: u64, l: &Lay, k: f32, wrote: &HashMap<u64, ([u32; 3], [u32; 3])>) -> [Option<FootFk>; 2] {
    let mut feet = [None; 2];
    for foot in &l.feet {
        let segs = foot.chain.iter().map(|b| Seg {
            t: b.pos.and_then(|s| orig_of(pool + s, wrote)).map_or(b.tdef, |(_, o)| floats(o, b.tdef)),
            q: b.rot.and_then(|s| read::<[u32; 4]>(pool + s)).and_then(|q| unit(std::array::from_fn(|j| if q[j] == MARK { b.qdef[j] } else { f32::from_bits(q[j]) }))).unwrap_or(b.qdef),
            share: b.share,
        });
        feet[foot.side.min(1)] = foot_fk(segs, foot.hip, k);
    }
    feet
}

fn apply(pool: u64, l: &Lay, k: f32, still: bool, wrote: &mut HashMap<u64, ([u32; 3], [u32; 3])>) {
    let feet = measure(pool, l, k, wrote);
    // seated: no lift and the plain factor (the feet rest on the vehicle floor, not the animation's ground)
    let lifted = l.carrier != Carrier::None && !still;
    let lift = if lifted { lift_for(&feet, k) } else { 0.0 };
    let leg_k = feet.map(|f| f.filter(|_| !still).map_or(k, |f| leg_scale(k, lift, &f, lifted)));
    let root_q = feet.iter().flatten().next().map_or(QI, |f| f.root_q);
    let lift_local = if l.carrier == Carrier::Tops { qrot(conj(root_q), [0.0, 0.0, lift]) } else { [0.0; 3] };
    if wrote.len() > 1024 {
        restore(wrote);
    }
    for b in &l.bones {
        let slot = pool + b.pos;
        let Some((cur, o)) = orig_of(slot, wrote) else { continue };
        let t = floats(o, b.tdef);
        if !t.iter().all(|x| x.is_finite() && x.abs() < 3.0) {
            continue;
        }
        let kk = match b.leg {
            Some(side) => 1.0 + (leg_k[side] - 1.0) * b.share,
            None => 1.0 + (k - 1.0) * b.share,
        };
        let add = if b.top { lift_local } else { [0.0; 3] };
        let n: [f32; 3] = std::array::from_fn(|i| t[i] * kk + add[i]);
        if !n.iter().all(|x| x.is_finite()) {
            continue;
        }
        let nb = n.map(f32::to_bits);
        if write3(slot, cur, nb) {
            wrote.insert(slot, (o, nb));
        }
    }
    // the root's own lane takes the lift along entity z (its parent is the entity)
    if let (Carrier::Root, Some((lane, tdef))) = (l.carrier, l.root) {
        let slot = pool + lane;
        let Some((cur, o)) = orig_of(slot, wrote) else { return };
        let t = floats(o, tdef);
        let nb = if lift == 0.0 { o } else { [t[0], t[1], t[2] + lift].map(f32::to_bits) };
        if !t.iter().all(|x| x.is_finite() && x.abs() < 3.0) || nb == cur {
            return;
        }
        if write3(slot, cur, nb) {
            if nb == o {
                wrote.remove(&slot);
            } else {
                wrote.insert(slot, (o, nb));
            }
        }
    }
}

fn restore(wrote: &mut HashMap<u64, ([u32; 3], [u32; 3])>) {
    for (slot, (o, w)) in wrote.drain() {
        if read::<[u32; 3]>(slot) == Some(w) {
            write3(slot, w, o);
        }
    }
}

/// On unload, after bodyscale::remove has taken the hook out: put every original back.
pub fn remove() {
    ACTIVE.store(false, Ordering::SeqCst);
    if let Some(r) = run_lock().as_mut()
    {
        for p in r.peds.values_mut() {
            restore(&mut p.wrote);
        }
        r.peds.clear();
    }
}

fn write3(slot: u64, cur: [u32; 3], new: [u32; 3]) -> bool {
    if !ptr_ok(slot) || read::<[u32; 3]>(slot) != Some(cur) {
        return false;
    }
    if new.iter().any(|&x| x != MARK && !f32::from_bits(x).is_finite()) {
        return false;
    }
    unsafe { std::ptr::write_volatile(slot as *mut [u32; 3], new) };
    true
}

// ---- layout ------------------------------------------------------------------------------
fn build(tracks: u64, s: u64) -> Option<Lay> {
    let total = bone_count(s)?;
    if !(100..=0x478).contains(&total) {
        return None;
    }
    let rec = |b: u32| read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(b));
    let mut uses: HashMap<u16, u32> = HashMap::default();
    for b in 0..total {
        if let Some(w) = rec(b) {
            for i in [w[0], w[1]] {
                if i & 0x8000 == 0 {
                    *uses.entry(i & 0x7fff).or_insert(0) += 1;
                }
            }
        }
    }
    let lane = |i: u16| (i & 0x8000 == 0 && uses.get(&(i & 0x7fff)) == Some(&1)).then(|| 4 * u64::from(i & 0x7fff)).filter(|l| l % 16 == 0);
    let sd = read::<u64>(s + 0x18).filter(|&p| ptr_ok(p))?;
    let defs = read::<u64>(sd + 0x28).filter(|&p| ptr_ok(p))?;
    let find = |name: &str| -> Option<u32> {
        let (b, k, v) = bone_lookup(s, joaat(name))?;
        (k == 0 && b < total && b == v && rec(b).is_some_and(|w| u32::from(w[5] & 0x7ff) == v)).then_some(b)
    };
    let parent = |b: u32| rec(b).map(|w| u32::from(w[3] & 0x7ff)).filter(|&p| p != 0x7ff && p < total);
    let tdef = |b: u32| read::<[f32; 4]>(defs + 0x50 * u64::from(b) + 0x10).map(|t| [t[0], t[1], t[2]]).filter(|t| t.iter().all(|x| x.is_finite() && x.abs() < 3.0));
    let qdef = |b: u32| read::<[f32; 4]>(defs + 0x50 * u64::from(b)).and_then(unit);
    let root = find(ROOT)?;
    let root_lane = rec(root).and_then(|w| lane(w[0])).zip(tdef(root));
    let mut bones = Vec::new();
    let mut report = Vec::new();
    // bone -> share of the factor its offset will be written with
    let mut written: HashMap<u32, f32> = HashMap::default();
    for &(name, share) in SCALED {
        let Some(b) = find(name) else { continue };
        let w = rec(b)?;
        let short = name.trim_start_matches("SKEL_");
        match (lane(w[0]), tdef(b)) {
            (Some(pos), Some(t)) => {
                bones.push(Sb { pos, tdef: t, share, top: parent(b) == Some(root), leg: leg_side(name) });
                written.insert(b, share);
                report.push(format!("{short}:T{}", if parent(b) == Some(root) { "^" } else { "" }));
            }
            _ => report.push(format!("{short}:-")),
        }
    }
    let mut feet = Vec::new();
    for (side, f) in FEET.into_iter().enumerate() {
        let Some(b) = find(f) else { continue };
        let thigh = find(THIGHS[side]);
        let mut hip_from_foot = None;
        let mut chain = Vec::new();
        let mut c = b;
        let mut ok = false;
        for _ in 0..32 {
            let w = rec(c)?;
            if Some(c) == thigh {
                hip_from_foot = Some(chain.len());
            }
            chain.push(Link { pos: lane(w[0]), tdef: tdef(c).unwrap_or([0.0; 3]), rot: lane(w[1]), qdef: qdef(c).unwrap_or(QI), share: written.get(&c).copied().unwrap_or(0.0) });
            if c == root {
                ok = true;
                break;
            }
            let Some(p) = parent(c) else { break };
            c = p;
        }
        if ok {
            chain.reverse();
            let hip = hip_from_foot.map(|i| chain.len() - 1 - i);
            feet.push(Foot { chain, hip, side });
        }
    }
    let carrier = carrier_of(root_lane.is_some(), &feet.iter().map(|f| f.chain.get(1).is_some_and(|l| l.share > 0.0)).collect::<Vec<_>>());
    let how = match carrier {
        Carrier::Root => "lift on the root's own lane",
        Carrier::Tops => "lift on the root's children (^)",
        Carrier::None => "NO lane can take the lift: legs keep their length, only the upper body scales",
    };
    let report = format!("{} bones with a translation lane of {} named, {} foot chains, {how}: ROOT:{} {}", bones.len(), SCALED.len(), feet.len(), if root_lane.is_some() { "T" } else { "-" }, report.join(" "));
    Some(Lay { bones, feet, carrier, root: root_lane, report })
}

/// What takes the lift: the root's own translation lane when it has one; else the root's scaled
/// children, but only when every foot chain starts with one (a pelvis without a lane would leave
/// the legs behind while the spine rose); else nothing.
fn carrier_of(root_lane: bool, first_link_scaled: &[bool]) -> Carrier {
    if root_lane {
        Carrier::Root
    } else if !first_link_scaled.is_empty() && first_link_scaled.iter().all(|&x| x) {
        Carrier::Tops
    } else {
        Carrier::None
    }
}

fn bone_count(s: u64) -> Option<u32> {
    let datas = read::<u32>(s + 0x14)?;
    if datas > 16 {
        return None;
    }
    let mut n = 0u32;
    for k in 0..u64::from(datas) {
        let sd = read::<u64>(s + 0x18 + 8 * k).filter(|&p| ptr_ok(p))?;
        n += u32::from(read::<u16>(sd + 0x6c)?);
    }
    Some(n)
}

/// (bone index, skeleton data, bone in data), as bodyscale::bone_lookup.
fn bone_lookup(s: u64, hash: u32) -> Option<(u32, u32, u32)> {
    let datas = read::<u32>(s + 0x14)?;
    if datas > 16 {
        return None;
    }
    let mut base = 0u32;
    for k in 0..datas {
        let sd = read::<u64>(s + 0x18 + 8 * u64::from(k)).filter(|&p| ptr_ok(p))?;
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
                    return Some((base + v, k, v));
                }
                i = (i + 1) & (size - 1);
            }
        }
        base += u32::from(read::<u16>(sd + 0x6c)?);
    }
    None
}

// ---- quaternions (x, y, z, w) ------------------------------------------------------------
fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}
fn conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}
fn qrot(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let r = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), conj(q));
    [r[0], r[1], r[2]]
}
fn unit(q: [f32; 4]) -> Option<[f32; 4]> {
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    (n.is_finite() && n > 0.5 && n < 2.0).then(|| q.map(|x| x / n))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MODELS, PEDS and WHO are process globals and cargo runs tests in parallel: every test that
    /// writes them holds this, or one test's reset_all lands between another's set and its check.
    static GLOBALS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn globals() -> std::sync::MutexGuard<'static, ()> {
        GLOBALS.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn devcmd_set_who_does_not_self_deadlock() {
        let _g = globals();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            WHO.lock().unwrap()[0] = (0x1000, 0xdead_beef);
            let r = set_who(0, Some(1.3));
            let none = set_who(1, Some(1.3));
            reset_all();
            WHO.lock().unwrap()[0] = (0, 0);
            let _ = tx.send((r, none));
        });
        let (r, none) = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("height <k> deadlocked");
        assert_eq!(r.as_deref(), Some("Height (you): 1.30x"));
        assert!(none.is_none());
    }

    #[test]
    fn leg_factor_keeps_each_foot_in_place() {
        // root at 1.0, hips at 0.9; left foot at 0 (low), right foot on a 0.2 m step
        let (root, hip) = (1.0f32, 0.9f32);
        for k in [0.7f32, 0.85, 1.15, 1.3] {
            let lift = (k - 1.0) * (root - 0.0);
            for foot in [0.0f32, 0.2] {
                let s = leg_factor(k, lift, root, hip, foot);
                let new_hip = root + lift + k * (hip - root);
                let new_foot = new_hip + s * (foot - hip);
                assert!((new_foot - foot).abs() < 1e-4, "k {k} foot {foot}: {new_foot}");
            }
            assert!((leg_factor(k, lift, root, hip, 0.0) - k).abs() < 1e-5, "lowest foot takes k");
        }
        // tall: the hip rises more than the uphill foot, so that leg reaches further (s > k); short: s < k
        assert!(leg_factor(1.3, 0.3, root, hip, 0.2) > 1.3);
        assert!(leg_factor(0.7, -0.3, root, hip, 0.2) < 0.7);
    }

    #[test]
    fn leg_factor_limits() {
        // folded leg (kneel / sit) and bad input keep the body factor
        assert_eq!(leg_factor(1.2, 0.1, 1.0, 0.5, 0.4), 1.2);
        assert_eq!(leg_factor(1.2, f32::NAN, 1.0, 0.9, 0.0), 1.2);
        // a foot far up (ledge) is clamped to the spread
        assert!((leg_factor(1.3, 0.3, 1.0, 0.9, 0.6) - (1.3 + LEG_SPREAD)).abs() < 1e-5);
        assert!(leg_factor(0.7, -0.3, 1.0, 0.9, 0.0) >= 0.5);
    }

    /// A standing skeleton as this build has it: the root carries the hip height, the pelvis sits
    /// on the root and has no translation lane, the legs hang off it.
    fn leg(thigh_pitch: f32) -> Vec<Seg> {
        let (s, c) = (thigh_pitch / 2.0).sin_cos();
        vec![
            Seg { t: [0.0, 0.0, -0.03], q: QI, share: 0.0 },
            Seg { t: [0.0; 3], q: QI, share: 0.0 },
            Seg { t: [0.06, 0.0, -0.09], q: [s, 0.0, 0.0, c], share: 1.0 },
            Seg { t: [0.0, 0.0, -0.42], q: QI, share: 1.0 },
            Seg { t: [0.0, 0.0, -0.41], q: QI, share: 1.0 },
        ]
    }

    /// Foot z after `apply` wrote its factors and the lift: the same walk as the game's pose.
    fn foot_z(chain: &[Seg], hip: usize, k: f32, leg_k: f32, lift: f32) -> f32 {
        let (mut p, mut r) = ([0.0f32, 0.0, lift], QI);
        for (i, s) in chain.iter().enumerate() {
            let f = 1.0 + (if i > hip { leg_k } else { k } - 1.0) * s.share;
            let d = qrot(r, s.t.map(|x| x * f));
            p = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
            r = qmul(r, s.q);
        }
        p[2]
    }

    #[test]
    fn feet_stay_on_the_ground_when_the_pelvis_has_no_lane() {
        // the 0.85x float / 1.15x sink: the pelvis has no translation lane in this build, so nothing
        // took the lift and the legs grew down from a pelvis that stayed where it was
        let chains = [leg(0.0), leg(0.5)];
        let was: Vec<f32> = chains.iter().map(|c| foot_z(c, 2, 1.0, 1.0, 0.0)).collect();
        assert!(was[1] > was[0] + 0.05, "the bent leg's foot is higher");
        for k in STEPS {
            let feet = [foot_fk(chains[0].iter().copied(), Some(2), k), foot_fk(chains[1].iter().copied(), Some(2), k)];
            let lift = lift_for(&feet, k);
            assert!((lift - (k - 1.0) * (0.09 + 0.42 + 0.41)).abs() < 1e-4, "k {k}: lift {lift}");
            assert!(lift * (k - 1.0) >= 0.0, "taller lifts, shorter lowers");
            for (i, c) in chains.iter().enumerate() {
                let s = leg_scale(k, lift, &feet[i].unwrap(), true);
                let now = foot_z(c, 2, k, s, lift);
                assert!((now - was[i]).abs() < 1e-4, "k {k} foot {i}: {} -> {now}", was[i]);
            }
            // what the old code did (no lift written, plain k): the foot moves by the whole change
            let old = foot_z(&chains[0], 2, k, k, 0.0);
            assert!((old - was[0] + lift).abs() < 1e-4);
        }
    }

    #[test]
    fn without_a_lift_the_legs_keep_their_length() {
        let c = leg(0.0);
        let was = foot_z(&c, 2, 1.0, 1.0, 0.0);
        for k in [0.7f32, 0.85, 1.15, 1.3] {
            let f = foot_fk(c.iter().copied(), Some(2), k).unwrap();
            let s = leg_scale(k, 0.0, &f, false);
            assert!((s - 1.0).abs() < 0.05, "k {k}: {s}");
            assert!((foot_z(&c, 2, k, s, 0.0) - was).abs() < 1e-4, "k {k}");
        }
    }

    #[test]
    fn lift_goes_on_the_root_lane_first() {
        assert_eq!(carrier_of(true, &[false, false]), Carrier::Root);
        assert_eq!(carrier_of(false, &[true, true]), Carrier::Tops);
        assert_eq!(carrier_of(false, &[true, false]), Carrier::None, "one leg would stay behind");
        assert_eq!(carrier_of(false, &[]), Carrier::None);
    }

    #[test]
    fn foot_maths_limits() {
        // a chain with no known hip scales as a whole; the lift is capped
        let c = leg(0.0);
        let f = foot_fk(c.iter().copied(), None, 1.3).unwrap();
        assert_eq!((f.leg, f.leg_scaled), (0.0, 0.0));
        assert_eq!(leg_scale(1.3, 0.2, &f, true), 1.3);
        assert!(foot_fk(std::iter::empty(), None, 1.3).is_none());
        let mut bad = leg(0.0);
        bad[3].t[2] = f32::NAN;
        assert!(foot_fk(bad.iter().copied(), Some(2), 1.3).is_none());
        let far = FootFk { foot: -9.0, hip_k: 0.0, leg: -9.0, leg_scaled: -9.0, root_q: QI };
        assert!((lift_for(&[Some(far), None], 1.1) - MAX_DROP * 0.1).abs() < 1e-5);
        assert_eq!(lift_for(&[None, None], 1.3), 0.0);
    }

    #[test]
    fn leg_sides() {
        assert_eq!(leg_side("SKEL_L_Calf"), Some(0));
        assert_eq!(leg_side("SKEL_R_Foot"), Some(1));
        assert_eq!(leg_side("SKEL_L_Thigh"), None);
        // every leg bone is in SCALED, so per-leg factors reach a lane
        for n in ["SKEL_L_Calf", "SKEL_L_Foot", "SKEL_R_Calf", "SKEL_R_Foot"] {
            assert!(SCALED.iter().any(|e| e.0 == n));
        }
    }

    #[test]
    fn seated_candidates_unique_bounded() {
        let mut v = vec![0, 5, 5, 7, 9];
        v.extend(100..200);
        let c = seated_candidates(v, 9);
        assert_eq!(&c[..2], &[5, 7]);
        assert_eq!(c.len(), SEATED_CHECK_MAX);
        assert!(!c.contains(&0) && !c.contains(&9));
    }

    #[test]
    fn steps() {
        assert_eq!(STEPS[ONE], 1.0);
        assert!(STEPS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(nearest_step(1.17), 9);
        assert_eq!(nearest_step(5.0), STEPS.len() - 1);
        assert_eq!(BODY_IDS, [YOU, PARTNER]);
    }

    #[test]
    fn names_hash_like_the_game() {
        assert_eq!(joaat("SKEL_L_Thigh"), crate::garage::joaat("skel_l_thigh"));
    }

    #[test]
    fn rotation_math() {
        // 90 deg about z turns x into y
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let v = qrot([0.0, 0.0, h, h], [1.0, 0.0, 0.0]);
        assert!((v[0]).abs() < 1e-5 && (v[1] - 1.0).abs() < 1e-5);
        let back = qrot(conj([0.0, 0.0, h, h]), v);
        assert!((back[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn settings_round_trip() {
        let _g = globals();
        from_settings(&|k| (k == "height").then(|| "2fe5af54:9,257e5bac:0,bad,00000000:3,deadbeef:6".to_string()));
        let line = to_settings();
        assert_eq!(line, "height=257e5bac:0,2fe5af54:9\n");
        reset_all();
    }
}
