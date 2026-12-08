// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Director: build a scene like GTA V's Director Mode / Menyoo's object spooner. Place people,
//! props, buildings and vehicles, select one, move and rotate it in fine steps, freeze it, give
//! people actions, scenes or poses, frame it with the free camera, and save / load the layout
//! to mods\worldsmith\director-<name>.txt.

use crate::director_xml;
use crate::game::{player_ped, world_position};
use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::read;
use crate::scriptthread::{self as st, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
const SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6;
const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const DELETE_ENTITY: u64 = 0x42E6_5B68_B32C_7387;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const GET_GAMEPLAY_CAM_COORD: u64 = 0xF467_A691_A6AC_DFDF;
// Attachments. All from natives-gta6-merged.json (ENTITY / PED, confidence "listing"); cells:
// ATTACH_ENTITY_TO_ENTITY 14 = child (2), parent (2), bone index, offset (2), rotation (2),
// p9, soft pinning, collision, isPed, vertex index (no rotation order / fixed-rot cells in VI).
const ATTACH_ENTITY_TO_ENTITY: u64 = 0x54F8_6920_9464_42C7;
/// 4 cells: entity (2), dynamic, collision.
const DETACH_ENTITY: u64 = 0x4071_352C_9B32_1629;
/// 3 cells: ped (2), bone id; returns the bone index (-1: none).
const GET_PED_BONE_INDEX: u64 = 0x41A5_51CE_C0BD_72F7;
/// 2 cells: entity (2); esp.rs uses it the same way.
const IS_ENTITY_ATTACHED: u64 = 0x40A6_3F48_1195_29C5;
/// Most items one scene holds (pool pressure; people are heavy).
const MAX_ITEMS: usize = 64;

/// Menu ids (menu.rs routes 720..DIR_END here).
pub const BASE: usize = 720;
pub const SPAWN_PERSON: usize = BASE;
pub const SPAWN_PROP: usize = BASE + 1;
pub const SPAWN_VEHICLE: usize = BASE + 2;
pub const CAPTURE: usize = BASE + 3;
pub const SELECT: usize = BASE + 4;
pub const NEAREST: usize = BASE + 5;
pub const MOVE: usize = BASE + 6;
pub const STEP: usize = BASE + 7;
pub const GROUND: usize = BASE + 8;
pub const FREEZE: usize = BASE + 9;
pub const COLLISION: usize = BASE + 10;
pub const DELETE: usize = BASE + 11;
pub const ACT: usize = BASE + 12;
pub const SCENE: usize = BASE + 13;
pub const POSE: usize = BASE + 14;
pub const STOP: usize = BASE + 15;
pub const CAMERA: usize = BASE + 16;
pub const SAVE: usize = BASE + 17;
pub const LOAD: usize = BASE + 18;
pub const CLEAR: usize = BASE + 19;
pub const ATTACH: usize = BASE + 20;
pub const BONE: usize = BASE + 21;
pub const DETACH: usize = BASE + 22;
pub const MARK: usize = BASE + 23;
pub const GROUP: usize = BASE + 24;
pub const UNMARK: usize = BASE + 25;
/// Menyoo SpoonerPlacements XML (director_xml.rs).
pub const EXPORT: usize = BASE + 26;
pub const IMPORT: usize = BASE + 27;
pub const END: usize = BASE + 28;
/// Menu order: the attach and group rows sit after Delete, the XML rows after Load.
pub const ITEMS: [usize; 28] = [
    SPAWN_PERSON, SPAWN_PROP, SPAWN_VEHICLE, CAPTURE, SELECT, NEAREST, MOVE, STEP, GROUND, FREEZE, COLLISION, DELETE,
    ATTACH, BONE, DETACH, MARK, GROUP, UNMARK, ACT, SCENE, POSE, STOP, CAMERA, SAVE, LOAD, EXPORT, IMPORT, CLEAR,
];
/// What "Attach to" attaches the selected item to.
const TARGETS: [&str; 3] = ["previous selection", "nearest placed", "you"];
/// Bones offered in the menu (names hashed with joaat for GET_PED_BONE_INDEX); "" = the root.
const BONES: [&str; 8] = ["", "SKEL_Head", "SKEL_R_Hand", "SKEL_L_Hand", "SKEL_Spine3", "SKEL_Pelvis", "SKEL_R_Foot", "SKEL_L_Foot"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Ped,
    Prop,
    Vehicle,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Ped => "ped",
            Kind::Prop => "prop",
            Kind::Vehicle => "veh",
        }
    }
    fn parse(s: &str) -> Option<Kind> {
        match s {
            "ped" | "person" => Some(Kind::Ped),
            "prop" | "building" | "obj" => Some(Kind::Prop),
            "veh" | "vehicle" | "car" => Some(Kind::Vehicle),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    name: String,
    hash: u64,
    ent: u64,
    variant: usize,
    /// pitch, roll, yaw in degrees as last set
    rot: [f32; 3],
    frozen: bool,
    collision: bool,
    /// "act:<name>", "scene:<name>", "pose:<name>" or empty
    task: String,
    /// Attached to another entity (move / rotate then change the offset).
    att: Option<Attach>,
    /// Marked for group move / rotate.
    marked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Parent {
    /// A placed item (its entity).
    Ent(u64),
    /// The player.
    Me,
}

#[derive(Clone, Debug, PartialEq)]
struct Attach {
    parent: Parent,
    /// Bone name, `0x` hash, decimal bone id, `=<index>` or "" (root).
    bone: String,
    /// Offset in the parent's (bone's) space, metres.
    off: [f32; 3],
    /// pitch, roll, yaw relative to the parent, degrees.
    rot: [f32; 3],
}

struct State {
    items: Vec<Item>,
    sel: usize,
    /// Entity selected before the current one: the default attach target.
    prev: u64,
}

static STATE: Mutex<State> = Mutex::new(State { items: Vec::new(), sel: 0, prev: 0 });
/// Move mode drives the marked group instead of the selected item.
static GROUP_MOVE: AtomicBool = AtomicBool::new(false);
/// (target, bone) picks of the Attach to / Bone rows.
static ATT_PICK: Mutex<(usize, usize)> = Mutex::new((0, 0));
/// Game base of the last attach, for letting go of items on the player at unload (release_all has no Game).
static ATTACH_BASE: AtomicU64 = AtomicU64::new(0);
static MOVING: AtomicBool = AtomicBool::new(false);
static CAPTURING: AtomicBool = AtomicBool::new(false);
static STEP_AT: AtomicUsize = AtomicUsize::new(1);
/// (label, metres, degrees)
const STEPS: [(&str, f32, f32); 3] = [("1 cm / 1\u{b0}", 0.01, 1.0), ("10 cm / 15\u{b0}", 0.10, 15.0), ("1 m / 15\u{b0}", 1.0, 15.0)];
static PICK: Mutex<(usize, usize, usize, usize)> = Mutex::new((0, 0, 0, 0)); // (variant, prop / act, scene, pose)

fn step() -> (f32, f32) {
    let s = STEPS[STEP_AT.load(Ordering::Relaxed) % STEPS.len()];
    (s.1, s.2)
}

pub fn capturing() -> bool {
    CAPTURING.load(Ordering::Relaxed)
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn ent_ok(e: u64) -> bool {
    e != 0 && crate::mem::ptr_ok(e) && world_position(e).is_some()
}

fn yaw_of(e: u64) -> f32 {
    read::<[[f32; 4]; 3]>(e + 0x40).map_or(0.0, |m| (-m[1][0]).atan2(m[1][1]).to_degrees())
}

fn selected() -> Result<Item, String> {
    let s = STATE.lock().unwrap();
    s.items.get(s.sel).cloned().ok_or_else(|| "nothing placed (Director > Spawn)".to_string())
}

fn update(ent: u64, f: impl FnOnce(&mut Item)) {
    if let Some(it) = STATE.lock().unwrap().items.iter_mut().find(|i| i.ent == ent) {
        f(it);
    }
}

/// Selects item `k`, remembering the one selected before (the default attach target).
fn set_sel(s: &mut State, k: usize) {
    if k != s.sel
        && let Some(old) = s.items.get(s.sel)
    {
        s.prev = old.ent;
    }
    s.sel = k;
}

fn describe(items: &[Item], i: usize) -> String {
    let it = &items[i];
    let p = world_position(it.ent).unwrap_or([0.0; 3]);
    let att = match &it.att {
        Some(a) => format!(" attached to {}{}", match a.parent {
            Parent::Me => "you".to_string(),
            Parent::Ent(e) => items.iter().position(|x| x.ent == e).map_or("an item".into(), |k| format!("#{}", k + 1)),
        }, if a.bone.is_empty() { String::new() } else { format!(" bone {}", a.bone) }),
        None => String::new(),
    };
    format!("#{} {} {} at ({:.2}, {:.2}, {:.2}) yaw {:.0}{}{}{}{}", i + 1, it.kind.word(), it.name, p[0], p[1], p[2], it.rot[2], if it.frozen { " frozen" } else { "" }, if it.marked { " marked" } else { "" }, att, if it.task.is_empty() { String::new() } else { format!(" [{}]", it.task) })
}

// ---------------------------------------------------------------- spawning

fn ahead(g: &Game, d: f32) -> Option<([f32; 3], f32)> {
    let me = player_ped(g).ok()?;
    let (p, m) = (world_position(me)?, read::<[[f32; 4]; 3]>(me + 0x40)?);
    let at = [p[0] + m[1][0] * d, p[1] + m[1][1] * d, p[2]];
    // face the player
    let yaw = m[1][0].atan2(-m[1][1]).to_degrees();
    Some((at, yaw))
}

fn add(item: Item) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.push(item);
    let k = s.items.len() - 1;
    set_sel(&mut s, k);
    let d = describe(&s.items, s.sel);
    log!("director: placed {d}");
    format!("placed {d}")
}

fn full() -> bool {
    STATE.lock().unwrap().items.len() >= MAX_ITEMS
}

fn ped_entity(g: &Game, h: [u64; 2], near: [f32; 3]) -> Option<u64> {
    let me = player_ped(g).ok()?;
    let list = crate::people::peds_near(g, me, near, 30.0);
    let base = g.base;
    st::call(move || list.into_iter().find(|&e| st::handle_of(base, e) == h)).flatten()
}

/// One person at `at` (z = ground found here) facing `yaw`.
fn place_ped(g: &Game, key: u64, variant: usize, at: [f32; 3], yaw: f32, ground: bool) -> Result<Item, String> {
    let z = if ground { crate::spawn::ground_z(g, at[0], at[1], at[2] + 3.0).map_or(at[2], |z| z + 1.0) } else { at[2] };
    let at = [at[0], at[1], z];
    let h = crate::people::spawn_at(g, key, at, yaw, variant)?;
    let mut ent = None;
    for _ in 0..20 {
        ent = ped_entity(g, h, at);
        if ent.is_some() || !crate::nap(std::time::Duration::from_millis(100)) {
            break;
        }
    }
    let ent = ent.ok_or("the person was made but not found in the pool")?;
    Ok(Item { kind: Kind::Ped, name: crate::people::name_of(g, key), hash: key, ent, variant, rot: [0.0, 0.0, yaw], frozen: false, collision: true, task: String::new(), att: None, marked: false })
}

fn place_model(g: &Game, kind: Kind, name: &str, hash: u64, at: [f32; 3], yaw: f32, ground: bool) -> Result<Item, String> {
    let model = crate::spawn::model_by_hash(g, hash).ok_or_else(|| format!("{name}: not in this build"))?;
    let bottom = crate::spawn::model_info(g, model).and_then(|mi| read::<f32>(mi + 0x38)).unwrap_or(0.0);
    let z = if ground { crate::spawn::ground_z(g, at[0], at[1], at[2] + 3.0).unwrap_or(at[2] - 1.0) - bottom } else { at[2] };
    let at = [at[0], at[1], z];
    let r = yaw.to_radians();
    let fwd = [-r.sin(), r.cos()];
    let ent = if kind == Kind::Vehicle {
        let v = crate::spawn::spawn_vehicle_real(g, model, [at[0], at[1], at[2] + 0.05], [-fwd[1], fwd[0]]);
        if let Some(v) = v {
            crate::nap(std::time::Duration::from_millis(1500));
            crate::spawn::vehicle_to_world(g, v, at, [-fwd[1], fwd[0]]);
        }
        v
    } else {
        crate::spawn::spawn_model(g, model, at, [-fwd[0], -fwd[1]])
    };
    let ent = ent.ok_or_else(|| format!("{name}: spawn failed (see log)"))?;
    Ok(Item { kind, name: name.to_string(), hash, ent, variant: 0, rot: [0.0, 0.0, yaw_of(ent)], frozen: false, collision: true, task: String::new(), att: None, marked: false })
}

/// Model hash and name of a prop / building (names.txt, names2.txt, props.txt) or vehicle (vehicles.txt).
fn lookup(kind: Kind, name: &str) -> Option<(String, u64)> {
    if let Ok(h) = u64::from_str_radix(name.trim_start_matches("0x"), 16)
        && name.len() >= 8
    {
        return Some((name.to_string(), h));
    }
    let files: &[&str] = if kind == Kind::Vehicle { &["vehicles.txt"] } else { &["names.txt", "names2.txt"] };
    for file in files {
        let text = crate::props::data_text(file).unwrap_or_default();
        for l in text.lines() {
            let mut w = l.split(' ');
            let (Some(h), Some(n)) = (w.next(), w.next()) else { continue };
            let last = n.rsplit('|').find(|p| !p.is_empty()).unwrap_or(n);
            if (n.eq_ignore_ascii_case(name) || last.eq_ignore_ascii_case(name))
                && let Ok(h) = u64::from_str_radix(h, 16)
            {
                return Some((last.to_string(), h));
            }
        }
    }
    if kind == Kind::Prop {
        return crate::props::list().into_iter().find(|p| p.0.eq_ignore_ascii_case(name));
    }
    None
}

fn spawn_kind(g: &Game, kind: Kind, name: &str, hash: u64, variant: usize) -> String {
    if full() {
        return format!("the scene holds {MAX_ITEMS} items already");
    }
    let d = match kind {
        Kind::Ped => 2.5,
        Kind::Prop => 2.0,
        Kind::Vehicle => 5.0,
    };
    let Some((at, yaw)) = ahead(g, d) else { return "no player".into() };
    let r = match kind {
        Kind::Ped => place_ped(g, hash, variant, at, yaw, true),
        _ => place_model(g, kind, name, hash, at, yaw, true),
    };
    match r {
        Ok(it) => add(it),
        Err(e) => e,
    }
}

/// From the catalog (menu Leaf rows) while "place catalog picks" is on.
pub fn spawn_hash(g: &Game, kind: Kind, name: &str, hash: u64) -> String {
    let variant = PICK.lock().unwrap().0;
    spawn_kind(g, kind, name, hash, variant)
}

fn spawn_person(g: &Game) -> String {
    let name = crate::people::model_name();
    let Some(key) = crate::people::key_of(&name) else { return format!("{name}: pick a person in People first") };
    spawn_kind(g, Kind::Ped, &name, key, PICK.lock().unwrap().0)
}

fn spawn_prop(g: &Game) -> String {
    let list = crate::props::list();
    let at = PICK.lock().unwrap().1 % list.len().max(1);
    match list.get(at) {
        Some((n, h)) => spawn_kind(g, Kind::Prop, n, *h, 0),
        None => "no props.txt: use the catalog with 'place catalog picks' on".into(),
    }
}

fn spawn_vehicle(g: &Game) -> String {
    let v = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    match (v != 0).then(|| crate::spawn::vehicle_model_hash(v)).flatten() {
        Some(h) => spawn_kind(g, Kind::Vehicle, &format!("{h:016x}"), h, 0),
        None => "spawn a vehicle once (Vehicles > Spawn) or turn on 'place catalog picks'".into(),
    }
}

// ---------------------------------------------------------------- selection

fn select_by(by: isize) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    if s.items.is_empty() {
        return "nothing placed".into();
    }
    let n = s.items.len() as isize;
    let k = (s.sel.min(s.items.len() - 1) as isize + by).rem_euclid(n) as usize;
    set_sel(&mut s, k);
    describe(&s.items, s.sel)
}

fn select_n(n: usize) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    if n == 0 || n > s.items.len() {
        return format!("pick 1..{}", s.items.len());
    }
    set_sel(&mut s, n - 1);
    describe(&s.items, s.sel)
}

fn select_nearest() -> String {
    let cam = st::call(|| native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| st::to_v3(&r))).flatten();
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    let Some(c) = cam else { return "no camera position".into() };
    let best = s.items.iter().enumerate().filter_map(|(k, i)| world_position(i.ent).map(|p| (k, (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)))).min_by(|a, b| a.1.total_cmp(&b.1));
    match best {
        Some((k, _)) => {
            set_sel(&mut s, k);
            describe(&s.items, k)
        }
        None => "nothing placed".into(),
    }
}

// ---------------------------------------------------------------- transforms

fn set_rot(g: &Game, it: &Item, rot: [f32; 3]) -> bool {
    let v = st::v3(rot);
    st::entity_cmd(g.base, it.ent, SET_ENTITY_ROTATION, &[v[0], v[1], 2, 1]).is_some()
}

/// Degrees into -180..=180.
fn wrap_deg(d: f32) -> f32 {
    let r = d.rem_euclid(360.0);
    if r > 180.0 { r - 360.0 } else { r }
}

/// Moves one free (not attached) item by `d`.
fn move_item(g: &Game, it: &Item, d: [f32; 3]) -> Option<[f32; 3]> {
    let p = world_position(it.ent)?;
    let to = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
    let ok = crate::spawn::teleport(g, it.ent, to);
    if it.frozen || it.kind == Kind::Prop {
        set_rot(g, it, it.rot);
    }
    ok.then_some(to)
}

fn move_by(g: &Game, d: [f32; 3]) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if let Some(mut a) = it.att.clone() {
        // attached: the step moves the offset (parent / bone axes)
        for k in 0..3 {
            a.off[k] += d[k];
        }
        return match attach_ent(g, it.ent, a) {
            Ok(a) => format!("offset ({:.2}, {:.2}, {:.2})", a.off[0], a.off[1], a.off[2]),
            Err(e) => e,
        };
    }
    if world_position(it.ent).is_none() {
        return "the selected item is gone".into();
    }
    match move_item(g, &it, d) {
        Some(to) => format!("({:.2}, {:.2}, {:.2})", to[0], to[1], to[2]),
        None => "move failed".into(),
    }
}

fn rotate(g: &Game, axis: usize, deg: f32) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if let Some(mut a) = it.att.clone() {
        a.rot[axis] = wrap_deg(a.rot[axis] + deg);
        return match attach_ent(g, it.ent, a) {
            Ok(a) => format!("attached pitch {:.0} roll {:.0} yaw {:.0}", a.rot[0], a.rot[1], a.rot[2]),
            Err(e) => e,
        };
    }
    let mut r = it.rot;
    r[axis] = wrap_deg(r[axis] + deg);
    if !set_rot(g, &it, r) {
        return "rotate failed".into();
    }
    update(it.ent, |i| i.rot = r);
    format!("pitch {:.0} roll {:.0} yaw {:.0}", r[0], r[1], r[2])
}

fn place_at(g: &Game, at: [f32; 3], rot: [f32; 3]) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if it.att.is_some() {
        return "attached: detach first (dir detach), or use dir offset".into();
    }
    let ok = crate::spawn::teleport(g, it.ent, at) && set_rot(g, &it, rot);
    update(it.ent, |i| i.rot = rot);
    if ok { { let s = STATE.lock().unwrap(); describe(&s.items, s.sel) } } else { "place failed".into() }
}

fn to_ground(g: &Game) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if it.att.is_some() {
        return "attached: detach first".into();
    }
    let Some(p) = world_position(it.ent) else { return "the selected item is gone".into() };
    let Some(gz) = crate::spawn::ground_z(g, p[0], p[1], p[2] + 2.0) else { return "no ground below".into() };
    let z = match it.kind {
        Kind::Ped => gz + 1.0,
        _ => {
            let bottom = read::<u64>(it.ent + 0x20).filter(|&m| crate::mem::ptr_ok(m)).and_then(|mi| read::<f32>(mi + 0x38)).unwrap_or(0.0);
            gz - bottom
        }
    };
    if crate::spawn::teleport(g, it.ent, [p[0], p[1], z]) {
        set_rot(g, &it, it.rot);
        format!("on the ground at z {z:.2}")
    } else {
        "move failed".into()
    }
}

fn set_freeze(g: &Game, on: Option<bool>) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let on = on.unwrap_or(!it.frozen);
    st::entity_cmd(g.base, it.ent, FREEZE_ENTITY_POSITION, &[u64::from(on)]);
    update(it.ent, |i| i.frozen = on);
    format!("{} {}", it.name, if on { "frozen" } else { "free" })
}

fn set_collision(g: &Game, on: Option<bool>) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let on = on.unwrap_or(!it.collision);
    st::entity_cmd(g.base, it.ent, SET_ENTITY_COLLISION, &[u64::from(on), 0, 0]);
    update(it.ent, |i| i.collision = on);
    format!("{} collision {}", it.name, if on { "on" } else { "off" })
}

/// Removes one item from the game, the way its kind was made.
fn remove(g: &Game, it: &Item) {
    if !ent_ok(it.ent) {
        return;
    }
    match it.kind {
        Kind::Ped => {
            let h = st::call({
                let (base, e) = (g.base, it.ent);
                move || st::handle_of(base, e)
            });
            if let Some(h) = h {
                crate::people::delete(h);
            }
        }
        Kind::Vehicle => crate::spawn::delete_one(g, it.ent),
        Kind::Prop => {
            crate::spawn::release(it.ent);
            let (base, e) = (g.base, it.ent);
            st::call(move || {
                let mut h = st::handle_of(base, e);
                if h[0] != 0 && native(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0) {
                    native(SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 1, 1]);
                    native(DELETE_ENTITY, &[h.as_mut_ptr() as u64]);
                }
            });
        }
    }
}

fn delete_selected(g: &Game) -> String {
    let (it, kids) = {
        let mut s = STATE.lock().unwrap();
        if s.items.is_empty() {
            return "nothing placed".into();
        }
        let k = s.sel.min(s.items.len() - 1);
        let it = s.items.remove(k);
        s.sel = k.saturating_sub(1);
        let kids: Vec<Item> = s.items.iter().filter(|i| i.att.as_ref().is_some_and(|a| a.parent == Parent::Ent(it.ent))).cloned().collect();
        (it, kids)
    };
    // items attached to it fall free first
    for kid in &kids {
        detach_item(g, kid);
    }
    remove(g, &it);
    format!("deleted {}", it.name)
}

/// stress.rs: how many items the scene holds.
pub fn item_count() -> usize {
    STATE.lock().unwrap().items.len()
}

/// stress.rs: the entity of the item placed last.
pub fn last_ent() -> Option<u64> {
    STATE.lock().unwrap().items.last().map(|i| i.ent)
}

/// stress.rs: deletes the item of entity `ent` (as Director > Delete); false if it is not in the scene.
pub fn delete_ent(g: &Game, ent: u64) -> bool {
    {
        let mut s = STATE.lock().unwrap();
        let Some(k) = s.items.iter().position(|i| i.ent == ent) else { return false };
        s.sel = k;
    }
    delete_selected(g).starts_with("deleted")
}

pub fn clear(g: &Game) -> String {
    MOVING.store(false, Ordering::Relaxed);
    let items = std::mem::take(&mut STATE.lock().unwrap().items);
    let n = items.len();
    for it in &items {
        remove(g, it);
    }
    format!("cleared {n} items")
}

/// On unload: hands everything back to the game.
pub fn release_all() {
    let items = std::mem::take(&mut STATE.lock().unwrap().items);
    // Items hung on the player would stay stuck to you after unload: let them go first (the
    // script thread is still open here, lib.rs ws_stop).
    let base = ATTACH_BASE.load(Ordering::Relaxed);
    let mine: Vec<(u64, bool)> = on_player(&items).into_iter().filter(|e| ent_ok(e.0)).collect();
    let n = mine.len();
    if base != 0 && n != 0 && let_go(base, mine) {
        log!("director: unload: {n} items attached to you let go");
    }
    for it in items.iter().filter(|i| i.kind == Kind::Prop) {
        crate::spawn::release(it.ent);
    }
}

/// Script thread: DETACH_ENTITY on each (entity, collision), in one job. False if it did not run.
fn let_go(base: u64, mine: Vec<(u64, bool)>) -> bool {
    st::run(move || {
        for (e, collision) in mine {
            let h = st::handle_of(base, e);
            if h[0] != 0 {
                native(DETACH_ENTITY, &[h[0], h[1], 1, u64::from(collision)]);
            }
        }
    })
    .is_some()
}

/// Menu > Reset everything: items attached to you fall free where they hang. The scene itself is
/// kept (Director > Clear deletes it); items attached to other items stay attached.
pub fn reset(g: &Game) -> usize {
    let mine: Vec<(u64, bool)> = on_player(&STATE.lock().unwrap().items).into_iter().filter(|e| ent_ok(e.0)).collect();
    let n = mine.len();
    if n != 0 && !let_go(g.base, mine) {
        log!("director: reset: the script thread did not answer, {n} items stay attached to you");
        return 0;
    }
    forget_player_attach(&mut STATE.lock().unwrap().items);
    if n != 0 {
        log!("director: reset: {n} items attached to you let go");
    }
    n
}

/// Items attached to the player are marked as free (the scene keeps them).
fn forget_player_attach(items: &mut [Item]) {
    for it in items.iter_mut().filter(|i| i.att.as_ref().is_some_and(|a| a.parent == Parent::Me)) {
        it.att = None;
        if ent_ok(it.ent) {
            // the item stays where it hung; keep its stored rotation in step
            it.rot[2] = yaw_of(it.ent);
        }
    }
}

/// (entity, collision) of the items attached to the player.
fn on_player(items: &[Item]) -> Vec<(u64, bool)> {
    items.iter().filter(|i| i.att.as_ref().is_some_and(|a| a.parent == Parent::Me)).map(|i| (i.ent, i.collision)).collect()
}

// ---------------------------------------------------------------- attach

/// How a bone is named: the root, a bone index as is, or a bone id for GET_PED_BONE_INDEX.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BoneRef {
    Root,
    Index(i32),
    Id(u32),
}

/// Highest raw bone index `=N` accepts. Skeletons have a few hundred bones at most; a larger
/// index (a typo, or a file from another game) is refused instead of handed to the game.
const MAX_BONE_INDEX: i32 = 1023;

/// "" / "-" / "root" = the root; "=12" = bone index 12 (0..=MAX_BONE_INDEX); "0x..." = a bone id
/// hash; digits = a bone id (e.g. a V-style tag to try); anything else = joaat of the name (SKEL_R_Hand).
fn parse_bone(s: &str) -> Option<BoneRef> {
    let s = s.trim();
    if s.is_empty() || s == "-" || s.eq_ignore_ascii_case("root") {
        return Some(BoneRef::Root);
    }
    if let Some(n) = s.strip_prefix('=') {
        return n.parse().ok().filter(|i: &i32| (0..=MAX_BONE_INDEX).contains(i)).map(BoneRef::Index);
    }
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u32::from_str_radix(h, 16).ok().map(BoneRef::Id);
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        return s.parse().ok().map(BoneRef::Id);
    }
    s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_').then(|| BoneRef::Id(crate::actions::joaat(s)))
}

/// True if attaching `child` to `parent` closes a loop: `links` are (child, parent) pairs.
fn makes_cycle(child: u64, parent: u64, links: &[(u64, u64)]) -> bool {
    let mut at = parent;
    for _ in 0..=links.len() {
        if at == child {
            return true;
        }
        match links.iter().find(|l| l.0 == at) {
            Some(l) => at = l.1,
            None => return false,
        }
    }
    true
}

/// Attaches placed item `child` as `a` says (also used to change the offset of an attached one).
fn attach_ent(g: &Game, child: u64, a: Attach) -> Result<Attach, String> {
    let (kid, links, parent_ped) = {
        let s = STATE.lock().unwrap();
        let kid = s.items.iter().find(|i| i.ent == child).cloned().ok_or("not a placed item")?;
        let links: Vec<(u64, u64)> = s.items.iter().filter(|i| i.ent != child).filter_map(|i| match i.att.as_ref()?.parent {
            Parent::Ent(p) => Some((i.ent, p)),
            Parent::Me => None,
        }).collect();
        let pp = match a.parent {
            Parent::Me => true,
            Parent::Ent(e) => s.items.iter().any(|i| i.ent == e && i.kind == Kind::Ped),
        };
        (kid, links, pp)
    };
    let parent = match a.parent {
        Parent::Me => player_ped(g).ok().ok_or("no player")?,
        Parent::Ent(e) => e,
    };
    if !ent_ok(parent) || !ent_ok(child) {
        return Err("the item or its attach target is gone".into());
    }
    if makes_cycle(child, parent, &links) {
        return Err("that would attach the item to itself (through a chain)".into());
    }
    let bone = parse_bone(&a.bone).ok_or_else(|| format!("bad bone {}", a.bone))?;
    if matches!(bone, BoneRef::Id(_)) && !parent_ped {
        return Err("bones by name are for people: leave the bone out (root) or give =<index>".into());
    }
    if kid.frozen {
        // a frozen entity does not follow its parent
        st::entity_cmd(g.base, child, FREEZE_ENTITY_POSITION, &[0]);
        update(child, |i| i.frozen = false);
    }
    let (base, off, rot, is_ped) = (g.base, st::v3(a.off), st::v3(a.rot), kid.kind == Kind::Ped);
    let r = st::call(move || -> Result<(i32, bool), String> {
        let (c, p) = (st::handle_of(base, child), st::handle_of(base, parent));
        if c[0] == 0 || p[0] == 0 {
            return Err("no script handle".into());
        }
        let idx = match bone {
            BoneRef::Root => 0,
            BoneRef::Index(i) => i,
            BoneRef::Id(id) => native(GET_PED_BONE_INDEX, &[p[0], p[1], u64::from(id)]).map_or(-1, |r| r[0] as u32 as i32),
        };
        if idx < 0 {
            return Err("no such bone on this person (try another, or =<index>)".into());
        }
        native(ATTACH_ENTITY_TO_ENTITY, &[c[0], c[1], p[0], p[1], u64::from(idx as u32), off[0], off[1], rot[0], rot[1], 0, 0, 0, u64::from(is_ped), 2]).ok_or("ATTACH_ENTITY_TO_ENTITY is not in this build")?;
        Ok((idx, native(IS_ENTITY_ATTACHED, &[c[0], c[1]]).is_some_and(|r| r[0] & 0xff != 0)))
    })
    .ok_or("the script thread did not answer")??;
    if !r.1 {
        log!("director: attach {} (bone index {}): IS_ENTITY_ATTACHED says no", kid.name, r.0);
    }
    ATTACH_BASE.store(g.base, Ordering::Relaxed);
    update(child, |i| i.att = Some(a.clone()));
    Ok(a)
}

/// Detaches one item (keeps its collision setting).
fn detach_item(g: &Game, it: &Item) -> bool {
    let ok = ent_ok(it.ent) && st::entity_cmd(g.base, it.ent, DETACH_ENTITY, &[1, u64::from(it.collision)]).is_some();
    update(it.ent, |i| i.att = None);
    if ok {
        // the item stays where it hung; keep its stored rotation in step
        update(it.ent, |i| i.rot[2] = yaw_of(i.ent));
    }
    ok
}

fn detach(g: &Game) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if it.att.is_none() {
        return format!("{} is not attached", it.name);
    }
    if detach_item(g, &it) { format!("{} detached", it.name) } else { "detach failed".into() }
}

/// `prev` (the item selected before), `near` (the placed item nearest the selected one), `me`,
/// or a 1-based item number.
fn target_of(which: &str) -> Result<Parent, String> {
    let s = STATE.lock().unwrap();
    let me = s.items.get(s.sel).ok_or("nothing placed")?;
    let pick = |e: u64| (e != me.ent && s.items.iter().any(|i| i.ent == e) && ent_ok(e)).then_some(Parent::Ent(e));
    match which {
        "me" | "you" | "player" => Ok(Parent::Me),
        "prev" | "previous" => pick(s.prev).ok_or_else(|| "no previous selection: select the target, then the item to attach".into()),
        "near" | "nearest" => {
            let at = world_position(me.ent).ok_or("the selected item is gone")?;
            s.items
                .iter()
                .filter(|i| i.ent != me.ent)
                .filter_map(|i| world_position(i.ent).map(|p| (i.ent, (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|b| Parent::Ent(b.0))
                .ok_or_else(|| "no other placed item".into())
        }
        n => {
            let k: usize = n.parse().map_err(|_| format!("attach to what? {n}: use a number, prev, near or me"))?;
            s.items.get(k.wrapping_sub(1)).and_then(|i| pick(i.ent)).ok_or_else(|| format!("pick 1..{} (not the selected item)", s.items.len()))
        }
    }
}

fn attach_selected(g: &Game, target: &str, bone: &str) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let parent = match target_of(target) {
        Ok(p) => p,
        Err(e) => return e,
    };
    // keep the offset when only the target or bone changes
    let keep = it.att.as_ref().map_or(([0.0; 3], [0.0; 3]), |a| (a.off, a.rot));
    let a = Attach { parent, bone: bone.to_string(), off: keep.0, rot: keep.1 };
    match attach_ent(g, it.ent, a) {
        Ok(_) => {
            let s = STATE.lock().unwrap();
            describe(&s.items, s.sel)
        }
        Err(e) => e,
    }
}

/// devcmd `dir offset x y z [pitch roll yaw]` on an attached item.
fn set_offset(g: &Game, off: [f32; 3], rot: Option<[f32; 3]>) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let Some(mut a) = it.att.clone() else { return format!("{} is not attached", it.name) };
    a.off = off;
    if let Some(r) = rot {
        a.rot = r;
    }
    match attach_ent(g, it.ent, a) {
        Ok(a) => format!("offset ({:.2}, {:.2}, {:.2}) rot ({:.0}, {:.0}, {:.0})", a.off[0], a.off[1], a.off[2], a.rot[0], a.rot[1], a.rot[2]),
        Err(e) => e,
    }
}

// ---------------------------------------------------------------- group (marked items)

/// Mean of the points.
fn centre(ps: &[[f32; 3]]) -> Option<[f32; 3]> {
    if ps.is_empty() {
        return None;
    }
    let n = ps.len() as f32;
    let s = ps.iter().fold([0.0f32; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
    Some([s[0] / n, s[1] / n, s[2] / n])
}

/// `p` turned `deg` (counter-clockwise seen from above, like the game's heading) about the
/// vertical line through `c`.
fn rotate_about(p: [f32; 3], c: [f32; 3], deg: f32) -> [f32; 3] {
    let (s, k) = deg.to_radians().sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + dx * k - dy * s, c[1] + dx * s + dy * k, p[2]]
}

/// Marked items that are still there and not attached (attached ones ride along with their parent).
fn group() -> Vec<Item> {
    STATE.lock().unwrap().items.iter().filter(|i| i.marked && i.att.is_none() && ent_ok(i.ent)).cloned().collect()
}

fn marked_count() -> usize {
    STATE.lock().unwrap().items.iter().filter(|i| i.marked).count()
}

/// Toggles the mark on item `n` (1-based) or the selected one.
fn mark(n: Option<usize>) -> String {
    let mut s = STATE.lock().unwrap();
    let k = n.map_or(s.sel, |n| n.wrapping_sub(1));
    let Some(it) = s.items.get_mut(k) else { return "pick a placed item".into() };
    it.marked = !it.marked;
    let r = format!("#{} {} {}", k + 1, it.name, if it.marked { "marked" } else { "unmarked" });
    let n = s.items.iter().filter(|i| i.marked).count();
    format!("{r} ({n} marked)")
}

fn mark_all(on: bool) -> String {
    let mut s = STATE.lock().unwrap();
    for it in &mut s.items {
        it.marked = on;
    }
    format!("{} marked", if on { s.items.len() } else { 0 })
}

fn group_move(g: &Game, d: [f32; 3]) -> String {
    let items = group();
    if items.is_empty() {
        return "no marked free items (dir mark <n>)".into();
    }
    let moved = items.iter().filter(|it| move_item(g, it, d).is_some()).count();
    format!("moved {moved}/{} by ({:.2}, {:.2}, {:.2})", items.len(), d[0], d[1], d[2])
}

fn group_rot(g: &Game, deg: f32) -> String {
    let items = group();
    let at: Vec<[f32; 3]> = items.iter().filter_map(|i| world_position(i.ent)).collect();
    let Some(c) = centre(&at) else { return "no marked free items (dir mark <n>)".into() };
    let mut n = 0;
    for it in &items {
        let Some(p) = world_position(it.ent) else { continue };
        let mut r = it.rot;
        r[2] = wrap_deg(r[2] + deg);
        if crate::spawn::teleport(g, it.ent, rotate_about(p, c, deg)) && set_rot(g, it, r) {
            n += 1;
        }
        update(it.ent, |i| i.rot = r);
    }
    format!("turned {n}/{} by {deg:.0} about ({:.2}, {:.2}, {:.2})", items.len(), c[0], c[1], c[2])
}

fn group_active() -> bool {
    GROUP_MOVE.load(Ordering::Relaxed) && marked_count() > 0
}

// ---------------------------------------------------------------- people: actions, scenes, poses

/// For height.rs: the selected placed person, if any.
pub fn selected_ped() -> Option<u64> {
    ped_selected().ok().map(|i| i.ent)
}

fn ped_selected() -> Result<Item, String> {
    let it = selected()?;
    if it.kind != Kind::Ped {
        return Err(format!("{} is not a person", it.name));
    }
    if !ent_ok(it.ent) {
        return Err("the selected person is gone".into());
    }
    Ok(it)
}

fn act(g: &Game, name: &str) -> String {
    let it = match ped_selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let r = crate::actions::run_on(g, name, it.ent);
    if !r.contains("no action") && !r.contains("did not") {
        update(it.ent, |i| i.task = format!("act:{name}"));
    }
    r
}

/// Plays an anim scene cast on the people nearest to you: stand by the selected person so they
/// take a role (scene.rs casts by distance).
fn scene(g: &Game, name: &str) -> String {
    let it = match ped_selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let r = crate::scene::run_by_name(g, &[name, "near"]);
    update(it.ent, |i| i.task = format!("scene:{name}"));
    r
}

/// A held pose of moves.rs (it freezes the ped while it holds).
fn pose(g: &Game, name: &str) -> String {
    let it = match ped_selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    match crate::moves::pose_start(g, it.ent, name, 1.0) {
        Ok(()) => {
            update(it.ent, |i| i.task = format!("pose:{name}"));
            format!("{}: pose {name}", it.name)
        }
        Err(e) => e,
    }
}

fn pose_names() -> Vec<&'static str> {
    crate::moves::POSES.iter().map(|p| p.0).collect()
}

fn stop(g: &Game) -> String {
    let it = match ped_selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if it.task.starts_with("scene:") {
        crate::scene::stop();
    }
    if crate::moves::pose_of(it.ent).is_some() {
        crate::moves::pose_stop(g, it.ent);
    }
    update(it.ent, |i| i.task.clear());
    crate::actions::stop_on(g, it.ent)
}

fn run_task(g: &Game, task: &str) -> String {
    match task.split_once(':') {
        Some(("act", n)) => act(g, n),
        Some(("scene", n)) => scene(g, n),
        Some(("pose", n)) => pose(g, n),
        _ => String::new(),
    }
}

fn scene_names() -> Vec<&'static str> {
    crate::scene::LIST.iter().map(|d| d.name).collect()
}

// ---------------------------------------------------------------- camera

fn camera() -> String {
    let i = crate::toggles::NAMES.iter().position(|n| n.eq_ignore_ascii_case("Free camera")).unwrap_or(35);
    format!("free camera {}", if crate::toggles::toggle(i) { "on: WASD, mouse, Space / Ctrl" } else { "off" })
}

// ---------------------------------------------------------------- save / load

fn file(name: &str) -> Option<std::path::PathBuf> {
    let clean: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    if clean.is_empty() {
        return None;
    }
    crate::log::beside(&format!("director-{clean}.txt"))
}

/// One item line of a scene file.
#[derive(Clone, Debug, PartialEq)]
struct Rec {
    kind: Kind,
    hash: u64,
    variant: usize,
    pos: [f32; 3],
    rot: [f32; 3],
    frozen: bool,
    collision: bool,
    task: String,
    name: String,
}

/// One `attach` line: item `child` (1-based line order of the items) hangs on item `parent`
/// (None = the player) at `bone` with an offset and rotation.
#[derive(Clone, Debug, PartialEq)]
struct AttRec {
    child: usize,
    parent: Option<usize>,
    bone: String,
    off: [f32; 3],
    rot: [f32; 3],
}

const HEADER: &str = "# worldsmith director scene: kind hash variant x y z pitch roll yaw frozen collision task name\n# attach <item#> <parent item#|me> <bone|-> ox oy oz pitch roll yaw  (item numbers count the item lines from 1)\n";

fn format_scene(recs: &[Rec], atts: &[AttRec]) -> String {
    let mut out = String::from(HEADER);
    for r in recs {
        let task = if r.task.is_empty() { "-" } else { &r.task };
        out += &format!("{} {:016x} {} {:.3} {:.3} {:.3} {:.1} {:.1} {:.1} {} {} {} {}\n", r.kind.word(), r.hash, r.variant, r.pos[0], r.pos[1], r.pos[2], r.rot[0], r.rot[1], r.rot[2], u8::from(r.frozen), u8::from(r.collision), task, r.name);
    }
    for a in atts {
        let parent = a.parent.map_or("me".to_string(), |p| p.to_string());
        let bone = if a.bone.is_empty() { "-" } else { &a.bone };
        out += &format!("attach {} {parent} {bone} {:.3} {:.3} {:.3} {:.1} {:.1} {:.1}\n", a.child, a.off[0], a.off[1], a.off[2], a.rot[0], a.rot[1], a.rot[2]);
    }
    out
}

/// Item lines, attach lines and the count of lines that made no sense. Files from before
/// attachments (no attach lines) read the same as they always did.
fn parse_scene(text: &str) -> (Vec<Rec>, Vec<AttRec>, usize) {
    let (mut recs, mut atts, mut bad) = (Vec::new(), Vec::new(), 0);
    for l in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let w: Vec<&str> = l.split_whitespace().collect();
        let num = |k: usize| w.get(k).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        if w[0] == "attach" {
            let child = w.get(1).and_then(|s| s.parse::<usize>().ok()).filter(|&c| c > 0);
            let parent = match w.get(2) {
                Some(&"me") => Some(None),
                Some(p) => p.parse::<usize>().ok().filter(|&p| p > 0).map(Some),
                None => None,
            };
            match (child, parent, w.len() >= 10) {
                (Some(child), Some(parent), true) if Some(child) != parent => {
                    atts.push(AttRec { child, parent, bone: if w[3] == "-" { String::new() } else { w[3].to_string() }, off: [num(4), num(5), num(6)], rot: [num(7), num(8), num(9)] });
                }
                _ => bad += 1,
            }
            continue;
        }
        if w.len() < 13 {
            bad += 1;
            continue;
        }
        let (Some(kind), Ok(hash)) = (Kind::parse(w[0]), u64::from_str_radix(w[1], 16)) else {
            bad += 1;
            continue;
        };
        recs.push(Rec {
            kind,
            hash,
            variant: w[2].parse().unwrap_or(0),
            pos: [num(3), num(4), num(5)],
            rot: [num(6), num(7), num(8)],
            frozen: w[9] == "1",
            collision: w[10] != "0",
            task: if w[11] == "-" { String::new() } else { w[11].to_string() },
            name: w[12..].join(" "),
        });
    }
    (recs, atts, bad)
}

fn save(name: &str) -> String {
    let Some(path) = file(name) else { return "bad name".into() };
    let s = STATE.lock().unwrap();
    let kept: Vec<(&Item, [f32; 3])> = s.items.iter().filter(|i| ent_ok(i.ent)).filter_map(|i| world_position(i.ent).map(|p| (i, p))).collect();
    let recs: Vec<Rec> = kept.iter().map(|(it, p)| Rec { kind: it.kind, hash: it.hash, variant: it.variant, pos: *p, rot: it.rot, frozen: it.frozen, collision: it.collision, task: it.task.clone(), name: it.name.clone() }).collect();
    let atts: Vec<AttRec> = kept
        .iter()
        .enumerate()
        .filter_map(|(k, (it, _))| {
            let a = it.att.as_ref()?;
            let parent = match a.parent {
                Parent::Me => None,
                Parent::Ent(e) => Some(kept.iter().position(|(x, _)| x.ent == e)? + 1),
            };
            Some(AttRec { child: k + 1, parent, bone: a.bone.clone(), off: a.off, rot: a.rot })
        })
        .collect();
    drop(s);
    match std::fs::write(&path, format_scene(&recs, &atts)) {
        Ok(()) => format!("saved {} items, {} attachments to {}", recs.len(), atts.len(), path.display()),
        Err(e) => format!("could not save: {e}"),
    }
}

fn load(g: &Game, name: &str) -> String {
    let Some(path) = file(name) else { return "bad name".into() };
    let Ok(text) = std::fs::read_to_string(&path) else { return format!("no {}", path.display()) };
    clear(g);
    let (recs, atts, bad) = parse_scene(&text);
    let (ok, hung, bad) = place_all(g, recs, atts, bad, "load");
    format!("loaded {ok} items{}{}", if hung > 0 { format!(", {hung} attachments") } else { String::new() }, if bad > 0 { format!(", {bad} failed (see log)") } else { String::new() })
}

/// Places item records and then their attachments (load and Menyoo import): (placed, attached,
/// failed incl. `bad` from before). Stops placing when the scene is full; what is left counts as failed.
fn place_all(g: &Game, recs: Vec<Rec>, atts: Vec<AttRec>, mut bad: usize, what: &str) -> (usize, usize, usize) {
    let mut ok = 0;
    // entity of each item line, in order (None: not placed)
    let mut ents: Vec<Option<u64>> = Vec::new();
    let total = recs.len();
    for r in recs {
        if full() {
            log!("director: {what}: the scene holds {MAX_ITEMS} items; {} not placed", total - ents.len());
            bad += total - ents.len();
            break;
        }
        let res = match r.kind {
            Kind::Ped => place_ped(g, r.hash, r.variant, r.pos, r.rot[2], false),
            _ => place_model(g, r.kind, &r.name, r.hash, r.pos, r.rot[2], false),
        };
        match res {
            Ok(it) => {
                ents.push(Some(it.ent));
                add(it);
                place_at(g, r.pos, r.rot);
                if r.frozen {
                    set_freeze(g, Some(true));
                }
                if !r.collision {
                    set_collision(g, Some(false));
                }
                if !r.task.is_empty() {
                    run_task(g, &r.task);
                }
                ok += 1;
            }
            Err(e) => {
                ents.push(None);
                log!("director: {what} {}: {e}", r.name);
                bad += 1;
            }
        }
    }
    let mut hung = 0;
    for a in atts {
        let child = ents.get(a.child - 1).copied().flatten();
        let parent = match a.parent {
            None => Some(Parent::Me),
            Some(p) => ents.get(p - 1).copied().flatten().map(Parent::Ent),
        };
        let (Some(child), Some(parent)) = (child, parent) else {
            bad += 1;
            continue;
        };
        match attach_ent(g, child, Attach { parent, bone: a.bone, off: a.off, rot: a.rot }) {
            Ok(_) => hung += 1,
            Err(e) => {
                log!("director: {what} attach {}: {e}", a.child);
                bad += 1;
            }
        }
    }
    (ok, hung, bad)
}

// ---------------------------------------------------------------- Menyoo XML (director_xml.rs)

/// mods\worldsmith\director-<name>.xml
fn xml_file(name: &str) -> Option<std::path::PathBuf> {
    file(name).map(|p| p.with_extension("xml"))
}

/// Bone index of `bone` on the attach parent, for Menyoo's BoneIndex (0 = root or unknown).
fn bone_index(g: &Game, parent: Parent, bone: &str) -> i32 {
    match parse_bone(bone) {
        Some(BoneRef::Index(i)) => i,
        Some(BoneRef::Id(id)) => {
            let Some(p) = (match parent {
                Parent::Me => player_ped(g).ok(),
                Parent::Ent(e) => Some(e),
            }) else {
                return 0;
            };
            let base = g.base;
            st::call(move || {
                let h = st::handle_of(base, p);
                (h[0] != 0).then(|| native(GET_PED_BONE_INDEX, &[h[0], h[1], u64::from(id)]).map(|r| r[0] as u32 as i32)).flatten()
            })
            .flatten()
            .filter(|&i| i >= 0)
            .unwrap_or(0)
        }
        _ => 0,
    }
}

/// devcmd `dir export <name>`: the scene as Menyoo SpoonerPlacements.
fn export_xml(g: &Game, name: &str) -> String {
    let Some(path) = xml_file(name) else { return "bad name".into() };
    let kept: Vec<(Item, [f32; 3])> = {
        let s = STATE.lock().unwrap();
        s.items.iter().filter(|i| ent_ok(i.ent)).filter_map(|i| world_position(i.ent).map(|p| (i.clone(), p))).collect()
    };
    let mut ps = Vec::new();
    for (k, (it, p)) in kept.iter().enumerate() {
        let attach = it.att.as_ref().and_then(|a| {
            let to = match a.parent {
                Parent::Me => "PLAYER".to_string(),
                Parent::Ent(e) => (kept.iter().position(|(x, _)| x.ent == e)? + 1).to_string(),
            };
            let bone = if matches!(parse_bone(&a.bone), Some(BoneRef::Root) | None) { String::new() } else { a.bone.clone() };
            Some(director_xml::PAttach { to, bone_index: bone_index(g, a.parent, &a.bone), bone, off: a.off, rot: a.rot })
        });
        ps.push(director_xml::Placement { kind: it.kind, model: Some(it.hash), hash_name: it.name.clone(), handle: (k + 1).to_string(), pos: *p, rot: it.rot, frozen: it.frozen, attach });
    }
    let atts = ps.iter().filter(|p| p.attach.is_some()).count();
    match std::fs::write(&path, director_xml::write_placements(&ps)) {
        Ok(()) => format!("exported {} items, {atts} attachments to {}", ps.len(), path.display()),
        Err(e) => format!("could not export: {e}"),
    }
}

/// Models of one kind with their game hashes, for resolving Menyoo names / hashes.
fn catalog(kind: Kind) -> director_xml::Catalog {
    let mut v: Vec<(String, u64)> = Vec::new();
    if kind == Kind::Ped {
        v.extend(crate::people::models().iter().map(|(k, n)| (n.clone(), *k)));
    } else {
        let files: &[&str] = if kind == Kind::Vehicle { &["vehicles.txt"] } else { &["names.txt", "names2.txt"] };
        for file in files {
            let text = crate::props::data_text(file).unwrap_or_default();
            for l in text.lines() {
                let mut w = l.split(' ');
                let (Some(h), Some(n)) = (w.next(), w.next()) else { continue };
                let last = n.rsplit('|').find(|p| !p.is_empty()).unwrap_or(n);
                if let Ok(h) = u64::from_str_radix(h, 16) {
                    v.push((last.to_string(), h));
                }
            }
        }
        if kind == Kind::Prop {
            v.extend(crate::props::list());
        }
    }
    director_xml::Catalog::new(v)
}

/// (kind, HashName, ModelHash) -> (name, game hash); director_xml::Catalog::resolve per kind.
type Resolver<'a> = dyn FnMut(Kind, &str, Option<u64>) -> Option<(String, u64)> + 'a;

/// Placements as scene records: models resolved through the catalogs (unknown ones skipped and
/// logged), attachments by InitialHandle ("PLAYER" = you). Returns (records, attachments, skipped).
fn import_recs(im: &director_xml::Import, resolve: &mut Resolver) -> (Vec<Rec>, Vec<AttRec>, usize) {
    let (mut recs, mut atts, mut skipped) = (Vec::new(), Vec::new(), 0);
    // placement index -> 1-based record number
    let mut num: Vec<Option<usize>> = Vec::new();
    for (k, p) in im.placements.iter().enumerate() {
        match resolve(p.kind, &p.hash_name, p.model) {
            Some((name, hash)) => {
                recs.push(Rec { kind: p.kind, hash, variant: 0, pos: p.pos, rot: p.rot, frozen: p.frozen, collision: true, task: String::new(), name });
                num.push(Some(recs.len()));
            }
            None => {
                log!("director: import #{} {} {} '{}': unknown model, skipped", k + 1, p.kind.word(), p.model.map_or("-".into(), |h| format!("{h:#x}")), p.hash_name);
                num.push(None);
                skipped += 1;
            }
        }
    }
    for (k, p) in im.placements.iter().enumerate() {
        let (Some(a), Some(child)) = (&p.attach, num[k]) else { continue };
        let parent = if a.to.eq_ignore_ascii_case("PLAYER") {
            Some(None)
        } else {
            im.placements.iter().position(|q| !q.handle.is_empty() && q.handle == a.to).and_then(|i| num[i]).map(Some)
        };
        match parent {
            Some(parent) if parent != Some(child) => {
                // A BoneIndex with no <BoneName> comes from a GTA V Menyoo file: V skeleton
                // indices mean nothing on VI skeletons (and may be out of range for the
                // attach command), so such items hang at the root. Our own exports carry BoneName.
                let bone = if !a.bone.is_empty() {
                    a.bone.clone()
                } else {
                    if a.bone_index > 0 {
                        log!("director: import #{}: bone index {} (no BoneName) is not a GTA VI bone, attached at the root", k + 1, a.bone_index);
                    }
                    String::new()
                };
                atts.push(AttRec { child, parent, bone, off: a.off, rot: a.rot });
            }
            _ => {
                log!("director: import #{}: attached to {} which is not placed, left free", k + 1, a.to);
                skipped += 1;
            }
        }
    }
    (recs, atts, skipped)
}

/// devcmd `dir import <name>`: places director-<name>.xml (or <name>.xml) beside the log.
fn import_xml(g: &Game, name: &str) -> String {
    let name = name.strip_suffix(".xml").unwrap_or(name);
    let Some(ours) = xml_file(name) else { return "bad name".into() };
    // a Menyoo file dropped in as is: <name>.xml beside director-<name>.xml
    let theirs = ours.file_name().and_then(|f| f.to_str()).and_then(|f| f.strip_prefix("director-")).map(|f| ours.with_file_name(f));
    let Some(path) = [Some(ours), theirs].into_iter().flatten().find(|p| p.exists()) else { return format!("no director-{name}.xml or {name}.xml in the mod folder") };
    if std::fs::metadata(&path).map_or(true, |m| m.len() > director_xml::MAX_BYTES) {
        return format!("{}: missing or larger than {} MB", path.display(), director_xml::MAX_BYTES >> 20);
    }
    let Ok(bytes) = std::fs::read(&path) else { return format!("could not read {}", path.display()) };
    let im = match director_xml::read_placements(&director_xml::decode(&bytes)) {
        Ok(im) => im,
        Err(e) => return format!("{}: {e}", path.display()),
    };
    if im.over > 0 {
        log!("director: import {}: only the first {} placements read, {} left out", path.display(), director_xml::MAX_PLACEMENTS, im.over);
    }
    if im.clear {
        clear(g);
    }
    let mut cats: Vec<(Kind, director_xml::Catalog)> = Vec::new();
    let mut resolve = |kind: Kind, n: &str, h: Option<u64>| {
        if !cats.iter().any(|c| c.0 == kind) {
            cats.push((kind, catalog(kind)));
        }
        cats.iter().find(|c| c.0 == kind).and_then(|c| c.1.resolve(n, h))
    };
    let (recs, atts, skipped) = import_recs(&im, &mut resolve);
    let (ok, hung, bad) = place_all(g, recs, atts, im.bad, "import");
    log!("director: import {}: {ok} placed, {hung} attached, {skipped} skipped, {bad} failed, {} over the limit", path.display(), im.over);
    format!(
        "imported {ok} items{}{}{}",
        if hung > 0 { format!(", {hung} attachments") } else { String::new() },
        if skipped + bad > 0 { format!(", {} skipped or failed (see log)", skipped + bad) } else { String::new() },
        if im.over > 0 { format!(", {} over the {} limit", im.over, director_xml::MAX_PLACEMENTS) } else { String::new() }
    )
}

// ---------------------------------------------------------------- move mode (keys / pad)

pub fn tick(g: &Game) {
    if !MOVING.load(Ordering::Relaxed) || crate::menu::is_open() {
        return;
    }
    use crate::hotkey::*;
    static HELD: Mutex<Option<(u32, std::time::Instant, std::time::Instant)>> = Mutex::new(None);
    let k = |vk: u16| crate::pressed(vk);
    let pad = pad_buttons();
    // bit per input: 0 +x, 1 -x, 2 +y, 3 -y, 4 up, 5 down, 6 rot left, 7 rot right
    let mut now = 0u32;
    let mut set = |b: u32, on: bool| {
        if on {
            now |= 1 << b;
        }
    };
    set(0, k(0x27) || pad & PAD_DPAD_RIGHT != 0);
    set(1, k(0x25) || pad & PAD_DPAD_LEFT != 0);
    set(2, k(0x26) || pad & PAD_DPAD_UP != 0);
    set(3, k(0x28) || pad & PAD_DPAD_DOWN != 0);
    set(4, k(0x21) || pad & PAD_RT != 0);
    set(5, k(0x22) || pad & PAD_LT != 0);
    set(6, k(0x51) || pad & PAD_LB != 0);
    set(7, k(0x45) || pad & PAD_RB != 0);
    let t = std::time::Instant::now();
    let fire = {
        let mut h = HELD.lock().unwrap();
        match *h {
            _ if now == 0 => {
                *h = None;
                false
            }
            Some((b, start, last)) if b == now => {
                let go = t - start > std::time::Duration::from_millis(350) && t - last > std::time::Duration::from_millis(80);
                if go {
                    *h = Some((b, start, t));
                }
                go
            }
            _ => {
                *h = Some((now, t, t));
                true
            }
        }
    };
    if !fire {
        return;
    }
    let (m, deg) = step();
    let b = |i: u32| if now >> i & 1 == 1 { 1.0 } else { 0.0 };
    let d = [m * (b(0) - b(1)), m * (b(2) - b(3)), m * (b(4) - b(5))];
    let grp = group_active();
    if d != [0.0; 3] {
        if grp {
            group_move(g, d);
        } else {
            move_by(g, d);
        }
    }
    let r = b(6) - b(7);
    if r != 0.0 {
        if grp {
            group_rot(g, deg * r);
        } else {
            rotate(g, 2, deg * r);
        }
    }
}

// ---------------------------------------------------------------- menu

pub fn label(i: usize) -> String {
    let (var, prop, _, pz) = *PICK.lock().unwrap();
    let onoff = |b: bool| if b { "on" } else { "off" };
    let sel = || selected().map_or("none".to_string(), |it| format!("{} {}", it.kind.word(), it.name));
    match i {
        SPAWN_PERSON => format!("Spawn person: {} (outfit {})", crate::people::model_name(), if var == 0 { "default".into() } else { var.to_string() }),
        SPAWN_PROP => format!("Spawn prop: {}", crate::props::list().get(prop % crate::props::list().len().max(1)).map_or("(props.txt)", |p| p.0.as_str())),
        SPAWN_VEHICLE => "Spawn the last spawned vehicle model".into(),
        CAPTURE => format!("Place catalog picks in the scene: {}", onoff(capturing())),
        SELECT => {
            let s = STATE.lock().unwrap();
            format!("Selected: {}/{}  {}", (s.sel + 1).min(s.items.len()), s.items.len(), drop_then(s, sel))
        }
        NEAREST => "Select nearest to the camera".into(),
        MOVE => format!("Move mode (arrows, PgUp/PgDn, Q/E; pad D-pad, LT/RT, LB/RB): {}", onoff(MOVING.load(Ordering::Relaxed))),
        STEP => format!("Step: {}", STEPS[STEP_AT.load(Ordering::Relaxed) % STEPS.len()].0),
        GROUND => "Snap to ground".into(),
        FREEZE => format!("Frozen: {}", selected().map_or("-", |i| onoff(i.frozen))),
        COLLISION => format!("Collision: {}", selected().map_or("-", |i| onoff(i.collision))),
        DELETE => "Delete selected".into(),
        ACT => format!("Action: {}", crate::actions::names().get(PICK.lock().unwrap().1 % crate::actions::names().len().max(1)).copied().unwrap_or("-")),
        SCENE => format!("Scene: {}", scene_names().get(PICK.lock().unwrap().2 % scene_names().len().max(1)).copied().unwrap_or("-")),
        POSE => format!("Pose: {}", pose_names().get(pz % pose_names().len().max(1)).copied().unwrap_or("-")),
        STOP => "Stop the selected person's action".into(),
        CAMERA => format!("Free camera: {}", onoff(crate::toggles::is_on(crate::toggles::NAMES.iter().position(|n| n.eq_ignore_ascii_case("Free camera")).unwrap_or(35)))),
        SAVE => "Save scene (director-quick.txt)".into(),
        LOAD => "Load scene (director-quick.txt)".into(),
        CLEAR => "Clear the scene".into(),
        ATTACH => format!("{}: {}", tr("Attach selected to"), [tr("previous selection"), tr("nearest placed"), tr("you")][ATT_PICK.lock().unwrap().0 % TARGETS.len()]),
        BONE => format!("{}: {}", tr("Attach bone"), bone_name(ATT_PICK.lock().unwrap().1)),
        DETACH => match selected().ok().and_then(|i| i.att) {
            Some(a) => format!("{} ({}: {:.2} {:.2} {:.2})", tr("Detach selected"), tr("offset"), a.off[0], a.off[1], a.off[2]),
            None => tr("Detach selected").into(),
        },
        MARK => format!("{}: {} ({} {})", tr("Mark selected for the group"), selected().map_or("-", |i| onoff(i.marked)), marked_count(), tr("marked")),
        GROUP => format!("{}: {}", tr("Move mode moves the marked group"), onoff(GROUP_MOVE.load(Ordering::Relaxed))),
        UNMARK => tr("Unmark all").into(),
        EXPORT => tr("Export as Menyoo XML (director-quick.xml)").into(),
        IMPORT => tr("Import Menyoo XML (director-quick.xml)").into(),
        _ => String::new(),
    }
}

fn bone_name(k: usize) -> &'static str {
    match BONES[k % BONES.len()] {
        "" => tr("root (no bone)"),
        b => b,
    }
}

fn drop_then(s: std::sync::MutexGuard<State>, f: impl FnOnce() -> String) -> String {
    drop(s);
    f()
}

pub fn help(i: usize) -> &'static str {
    match i {
        SPAWN_PERSON => "Places the person picked in People (Left / Right: outfit variant)",
        SPAWN_PROP => "Places a prop of props.txt (Left / Right: which)",
        SPAWN_VEHICLE => "Places another of the last vehicle model you spawned",
        CAPTURE => "On: picking a prop, building, vehicle or person in the catalogs places it in the scene",
        SELECT => "Left / Right: previous / next placed item",
        MOVE => "Menu closed: arrows / D-pad move X / Y, PgUp / PgDn or RT / LT height, Q / E or LB / RB rotate",
        STEP => "1 cm / 1 degree, 10 cm / 15 degrees, 1 m / 15 degrees",
        ACT => "Left / Right: which action; Enter plays it on the selected person",
        POSE => "Left / Right: which held pose (moves.rs); Enter starts it on the selected person",
        SCENE => "Left / Right: which scene; it casts the people nearest you, so stand by the selected person",
        SAVE | LOAD => "mods\\worldsmith\\director-quick.txt; devcmd dir save / load <name> for others",
        ATTACH => tr("Left / Right: attach to the item selected before, the nearest placed item, or you; Enter attaches. Move mode then moves the offset"),
        BONE => tr("Left / Right: which bone when the target is a person (root for props and vehicles); Enter attaches"),
        DETACH => tr("Lets the selected item go where it hangs"),
        MARK => tr("Marked items move and turn together about their centre"),
        GROUP => tr("On: move mode keys move and turn the marked items (Q / E turns them about their centre)"),
        UNMARK => tr("Clears every mark"),
        EXPORT => tr("Writes props, people, vehicles, positions, rotations, frozen and attachments as Menyoo SpoonerPlacements; devcmd dir export <name> for other names"),
        IMPORT => tr("Places a Menyoo SpoonerPlacements file (up to 500 placements, as many as the scene holds); unknown models are skipped and logged"),
        _ => "Director: build and frame a scene",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    let p = *PICK.lock().unwrap();
    match i {
        SPAWN_PERSON => Some((Some(p.0 % 16), 16)),
        SELECT => {
            let s = STATE.lock().unwrap();
            Some((Some(s.sel), s.items.len().max(1)))
        }
        SPAWN_PROP => Some((Some(p.1 % crate::props::list().len().max(1)), crate::props::list().len().max(1))),
        ACT => Some((Some(p.1 % crate::actions::names().len().max(1)), crate::actions::names().len().max(1))),
        SCENE => Some((Some(p.2 % scene_names().len().max(1)), scene_names().len().max(1))),
        POSE => Some((Some(p.3 % pose_names().len().max(1)), pose_names().len().max(1))),
        STEP => Some((Some(STEP_AT.load(Ordering::Relaxed) % STEPS.len()), STEPS.len())),
        ATTACH => Some((Some(ATT_PICK.lock().unwrap().0 % TARGETS.len()), TARGETS.len())),
        BONE => Some((Some(ATT_PICK.lock().unwrap().1 % BONES.len()), BONES.len())),
        _ => None,
    }
}

/// Left (`fwd` false) / Right on a row.
pub fn slide(i: usize, fwd: bool) -> Option<String> {
    let d: isize = if fwd { 1 } else { -1 };
    let bump = |v: usize, n: usize| (v as isize + d).rem_euclid(n.max(1) as isize) as usize;
    let mut p = PICK.lock().unwrap();
    match i {
        SPAWN_PERSON => p.0 = bump(p.0, 16),
        SPAWN_PROP | ACT => p.1 = bump(p.1, if i == ACT { crate::actions::names().len() } else { crate::props::list().len() }),
        SCENE => p.2 = bump(p.2, scene_names().len()),
        POSE => p.3 = bump(p.3, pose_names().len()),
        STEP => {
            STEP_AT.store(bump(STEP_AT.load(Ordering::Relaxed), STEPS.len()), Ordering::Relaxed);
        }
        SELECT => {
            drop(p);
            return Some(select_by(d));
        }
        ATTACH | BONE => {
            let mut a = ATT_PICK.lock().unwrap();
            if i == ATTACH {
                a.0 = bump(a.0, TARGETS.len());
            } else {
                a.1 = bump(a.1, BONES.len());
            }
        }
        _ => return None,
    }
    drop(p);
    Some(label(i))
}

pub fn activate(g: &Game, i: usize) -> String {
    let p = *PICK.lock().unwrap();
    match i {
        SPAWN_PERSON => spawn_person(g),
        SPAWN_PROP => spawn_prop(g),
        SPAWN_VEHICLE => spawn_vehicle(g),
        CAPTURE => {
            CAPTURING.fetch_xor(true, Ordering::Relaxed);
            label(CAPTURE)
        }
        SELECT => select_by(1),
        NEAREST => select_nearest(),
        MOVE => {
            MOVING.fetch_xor(true, Ordering::Relaxed);
            label(MOVE)
        }
        STEP => slide(STEP, true).unwrap_or_default(),
        GROUND => to_ground(g),
        FREEZE => set_freeze(g, None),
        COLLISION => set_collision(g, None),
        DELETE => delete_selected(g),
        ACT => crate::actions::names().get(p.1 % crate::actions::names().len().max(1)).map_or("no actions".into(), |n| act(g, n)),
        SCENE => scene_names().get(p.2 % scene_names().len().max(1)).map_or("no scenes".into(), |n| scene(g, n)),
        POSE => pose_names().get(p.3 % pose_names().len().max(1)).map_or("no poses".into(), |n| pose(g, n)),
        STOP => stop(g),
        CAMERA => camera(),
        SAVE => save("quick"),
        LOAD => load(g, "quick"),
        CLEAR => clear(g),
        ATTACH | BONE => {
            let (t, b) = *ATT_PICK.lock().unwrap();
            attach_selected(g, ["prev", "near", "me"][t % TARGETS.len()], BONES[b % BONES.len()])
        }
        DETACH => detach(g),
        MARK => mark(None),
        GROUP => {
            GROUP_MOVE.fetch_xor(true, Ordering::Relaxed);
            label(GROUP)
        }
        UNMARK => mark_all(false),
        EXPORT => export_xml(g, "quick"),
        IMPORT => import_xml(g, "quick"),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- devcmd

/// devcmd `dir ...`: spawn ped <key|name> [variant] | spawn prop <name|hash> | spawn veh <name|hash>
/// | list | select <n> | select next|prev|near | move dx dy dz | to x y z | rot deg [pitch|roll]
/// | step <0..2> | ground | freeze [on|off] | collision on|off | delete | act <name> | scene <name>
/// | pose <name> | stop | cam | moving on|off | save <name> | load <name> | clear
/// | attach <n|prev|near|me> [bone] | detach | offset x y z [pitch roll yaw]
/// | mark [<n>|all|none] | group | group move dx dy dz | group rot deg | group on|off
/// | export <name> | import <name>  (Menyoo SpoonerPlacements XML)
pub fn devcmd(g: &Game, w: &[&str]) -> String {
    let num = |s: &str| s.parse::<f32>().ok();
    let onoff = |s: Option<&&str>| s.map(|s| matches!(*s, "on" | "1" | "true"));
    match w {
        ["spawn", "ped", key, rest @ ..] => match crate::people::key_of(key) {
            Some(k) => spawn_kind(g, Kind::Ped, key, k, rest.first().and_then(|v| v.parse().ok()).unwrap_or(0)),
            None => format!("no person {key}"),
        },
        ["spawn", kind @ ("prop" | "building" | "veh" | "vehicle"), name] => {
            let kind = Kind::parse(kind).unwrap_or(Kind::Prop);
            match lookup(kind, name) {
                Some((n, h)) => spawn_kind(g, kind, &n, h, 0),
                None => format!("no {} {name}", kind.word()),
            }
        }
        ["list"] => {
            let s = STATE.lock().unwrap();
            s.items.iter().enumerate().map(|(k, _)| describe(&s.items, k)).collect::<Vec<_>>().join(" | ")
        }
        ["select", "next"] => select_by(1),
        ["select", "prev"] => select_by(-1),
        ["select", "near"] => select_nearest(),
        ["select", n] => n.parse().map_or("bad index".into(), select_n),
        ["move", x, y, z] => match (num(x), num(y), num(z)) {
            (Some(x), Some(y), Some(z)) => move_by(g, [x, y, z]),
            _ => "bad numbers".into(),
        },
        ["to", x, y, z] => match (num(x), num(y), num(z)) {
            (Some(x), Some(y), Some(z)) => place_at(g, [x, y, z], selected().map_or([0.0; 3], |i| i.rot)),
            _ => "bad numbers".into(),
        },
        ["rot", d] => num(d).map_or("bad degrees".into(), |d| rotate(g, 2, d)),
        ["rot", d, "pitch"] => num(d).map_or("bad degrees".into(), |d| rotate(g, 0, d)),
        ["rot", d, "roll"] => num(d).map_or("bad degrees".into(), |d| rotate(g, 1, d)),
        ["step", n] => {
            STEP_AT.store(n.parse::<usize>().unwrap_or(1) % STEPS.len(), Ordering::Relaxed);
            label(STEP)
        }
        ["ground"] => to_ground(g),
        ["freeze", rest @ ..] => set_freeze(g, onoff(rest.first())),
        ["collision", rest @ ..] => set_collision(g, onoff(rest.first())),
        ["delete"] => delete_selected(g),
        ["act", "stop"] | ["stop"] => stop(g),
        ["act", n] => act(g, n),
        ["scene", n] => scene(g, n),
        ["pose", n] => pose(g, n),
        ["cam"] => camera(),
        ["moving", rest @ ..] => {
            MOVING.store(onoff(rest.first()).unwrap_or(!MOVING.load(Ordering::Relaxed)), Ordering::Relaxed);
            label(MOVE)
        }
        ["save", n] => save(n),
        ["load", n] => load(g, n),
        ["export", n] => export_xml(g, n),
        ["import", n] => import_xml(g, n),
        ["clear"] => clear(g),
        ["attach", t] => attach_selected(g, t, ""),
        ["attach", t, bone] => attach_selected(g, t, bone),
        ["detach"] => detach(g),
        ["offset", x, y, z, rest @ ..] => match ([num(x), num(y), num(z)], rest) {
            ([Some(x), Some(y), Some(z)], []) => set_offset(g, [x, y, z], None),
            ([Some(x), Some(y), Some(z)], [p, r, w]) => match (num(p), num(r), num(w)) {
                (Some(p), Some(r), Some(w)) => set_offset(g, [x, y, z], Some([p, r, w])),
                _ => "bad numbers".into(),
            },
            _ => "dir offset x y z [pitch roll yaw]".into(),
        },
        ["mark"] => mark(None),
        ["mark", "all"] => mark_all(true),
        ["mark", "none"] | ["unmark", "all"] => mark_all(false),
        ["mark", n] => n.parse().map_or("bad index".into(), |n| mark(Some(n))),
        ["group"] => {
            let s = STATE.lock().unwrap();
            let v: Vec<String> = (0..s.items.len()).filter(|&k| s.items[k].marked).map(|k| describe(&s.items, k)).collect();
            if v.is_empty() { "nothing marked".into() } else { v.join(" | ") }
        }
        ["group", "move", x, y, z] => match (num(x), num(y), num(z)) {
            (Some(x), Some(y), Some(z)) => group_move(g, [x, y, z]),
            _ => "bad numbers".into(),
        },
        ["group", "rot", d] => num(d).map_or("bad degrees".into(), |d| group_rot(g, d)),
        ["group", o @ ("on" | "off")] => {
            GROUP_MOVE.store(*o == "on", Ordering::Relaxed);
            label(GROUP)
        }
        _ => "dir: spawn ped|prop|veh, list, select, move, to, rot, step, ground, freeze, collision, delete, act, scene, pose, stop, cam, moving, save, load, export, import, clear, attach, detach, offset, mark, group".into(),
    }
}

/// Runs before bodyscale::devcmd: takes devcmd.txt, runs `dir ...` lines (and `tp x y z`, gaps4:
/// teleports::to_coords, with your car) here and hands every other line, in order, to
/// bodyscale::devcmd (appended to a fresh devcmd.txt one at a time).
pub fn devcmd_file(g: &Game) {
    let Some(path) = crate::log::beside("devcmd.txt") else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if !text.lines().any(|l| l.trim_start().starts_with("dir ") || l.trim_start().starts_with("tp ")) {
        return;
    }
    let work = path.with_extension("director");
    if std::fs::rename(&path, &work).is_err() {
        return;
    }
    let text = std::fs::read_to_string(&work).unwrap_or_default();
    let _ = std::fs::remove_file(&work);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("dir ") {
            let w: Vec<&str> = rest.split_whitespace().collect();
            let out = devcmd(g, &w);
            log!("devcmd: {line} -> {out}");
        } else if line.starts_with("tp ") {
            let out = crate::teleports::to_coords(g, line);
            log!("devcmd: {line} -> {out}");
        } else {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let _ = writeln!(f, "{line}");
            }
            crate::bodyscale::devcmd(g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn group_centre_and_turn() {
        assert_eq!(centre(&[]), None);
        let c = centre(&[[0.0, 0.0, 0.0], [2.0, 0.0, 4.0], [1.0, 3.0, 2.0]]).unwrap();
        assert!(close(c, [1.0, 1.0, 2.0]));
        // 90 degrees counter-clockwise about (1, 1): (2, 1) -> (1, 2), height kept
        assert!(close(rotate_about([2.0, 1.0, 7.0], [1.0, 1.0, 0.0], 90.0), [1.0, 2.0, 7.0]));
        assert!(close(rotate_about([2.0, 1.0, 0.0], [1.0, 1.0, 0.0], -90.0), [1.0, 0.0, 0.0]));
        // a full turn and the centre itself stay put; turning keeps the centre of the group
        assert!(close(rotate_about([5.0, -3.0, 1.0], [1.0, 1.0, 0.0], 360.0), [5.0, -3.0, 1.0]));
        assert!(close(rotate_about(c, c, 37.0), c));
        let pts = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 2.0, 1.0]];
        let c = centre(&pts).unwrap();
        let turned: Vec<[f32; 3]> = pts.iter().map(|&p| rotate_about(p, c, 123.0)).collect();
        assert!(close(centre(&turned).unwrap(), c));
        // matches the game's heading: forward (-sin, cos) of yaw y turned by d is forward of y + d
        let fwd = |y: f32| [-y.to_radians().sin(), y.to_radians().cos(), 0.0];
        assert!(close(rotate_about(fwd(30.0), [0.0; 3], 45.0), fwd(75.0)));
        assert_eq!(wrap_deg(190.0), -170.0);
        assert_eq!(wrap_deg(-190.0), 170.0);
        assert_eq!(wrap_deg(180.0), 180.0);
    }

    #[test]
    fn bones_and_cycles() {
        assert_eq!(parse_bone(""), Some(BoneRef::Root));
        assert_eq!(parse_bone("-"), Some(BoneRef::Root));
        assert_eq!(parse_bone("=12"), Some(BoneRef::Index(12)));
        assert_eq!(parse_bone("=-1"), None);
        assert_eq!(parse_bone(&format!("={MAX_BONE_INDEX}")), Some(BoneRef::Index(MAX_BONE_INDEX)));
        assert_eq!(parse_bone(&format!("={}", MAX_BONE_INDEX + 1)), None, "out of range: refused");
        assert_eq!(parse_bone("=99999"), None);
        assert_eq!(parse_bone("0x3082960E"), Some(BoneRef::Id(0x3082_960E)));
        assert_eq!(parse_bone("57005"), Some(BoneRef::Id(57005)));
        assert_eq!(parse_bone("MH_L_Butt"), Some(BoneRef::Id(0x3082_960E)));
        assert_eq!(parse_bone("bad bone"), None);
        // 2 hangs on 1, 3 on 2
        let links = [(2, 1), (3, 2)];
        assert!(makes_cycle(1, 3, &links));
        assert!(makes_cycle(1, 1, &links));
        assert!(!makes_cycle(4, 3, &links));
        assert!(!makes_cycle(3, 1, &links));
    }

    fn sample() -> (Vec<Rec>, Vec<AttRec>) {
        let recs = vec![
            Rec { kind: Kind::Ped, hash: 0x1234_5678_9abc_def0, variant: 3, pos: [100.25, -2000.5, 30.125], rot: [0.0, 0.0, -45.5], frozen: false, collision: true, task: "pose:t-pose".into(), name: "Some Person".into() },
            Rec { kind: Kind::Prop, hash: 0xdead_beef, variant: 0, pos: [1.0, 2.0, 3.0], rot: [10.0, -20.0, 90.0], frozen: true, collision: false, task: String::new(), name: "prop_chair_01a".into() },
            Rec { kind: Kind::Vehicle, hash: 0x0bad_f00d, variant: 0, pos: [-5.5, 6.5, 7.0], rot: [0.0, 0.0, 179.9], frozen: false, collision: true, task: String::new(), name: "0000000000badf00".into() },
        ];
        let atts = vec![
            AttRec { child: 2, parent: Some(1), bone: "SKEL_R_Hand".into(), off: [0.1, -0.025, 0.3], rot: [0.0, 90.0, -15.5] },
            AttRec { child: 1, parent: Some(3), bone: String::new(), off: [0.0, 0.0, 1.2], rot: [0.0; 3] },
            AttRec { child: 3, parent: None, bone: "=4".into(), off: [0.0, 1.0, 0.0], rot: [0.0, 0.0, 180.0] },
        ];
        (recs, atts)
    }

    #[test]
    fn scene_file_round_trip() {
        let (recs, atts) = sample();
        let text = format_scene(&recs, &atts);
        let (r2, a2, bad) = parse_scene(&text);
        assert_eq!(bad, 0);
        assert_eq!(r2.len(), recs.len());
        for (a, b) in recs.iter().zip(&r2) {
            assert_eq!((a.kind, a.hash, a.variant, a.frozen, a.collision, &a.task, &a.name), (b.kind, b.hash, b.variant, b.frozen, b.collision, &b.task, &b.name));
            assert!(close(a.pos, b.pos) && a.rot.iter().zip(b.rot).all(|(x, y)| (x - y).abs() < 0.05));
        }
        assert_eq!(a2.len(), atts.len());
        for (a, b) in atts.iter().zip(&a2) {
            assert_eq!((a.child, a.parent, &a.bone), (b.child, b.parent, &b.bone));
            assert!(close(a.off, b.off) && a.rot.iter().zip(b.rot).all(|(x, y)| (x - y).abs() < 0.05));
        }
        // the same text again
        assert_eq!(format_scene(&r2, &a2), text);
    }

    #[test]
    fn old_scene_files_still_load() {
        // written by the first Director (commit 030c32c): no attach lines, one header line
        let old = "# worldsmith director scene: kind hash variant x y z pitch roll yaw frozen collision task name\n\
                   ped 00000000a1b2c3d4 0 10.000 20.000 30.000 0.0 0.0 90.0 0 1 act:smoke Some Name\n\
                   prop 00000000deadbeef 0 1.000 2.000 3.000 0.0 0.0 0.0 1 0 - prop_chair_01a\n";
        let (recs, atts, bad) = parse_scene(old);
        assert_eq!((recs.len(), atts.len(), bad), (2, 0, 0));
        assert_eq!(recs[0].name, "Some Name");
        assert_eq!(recs[0].task, "act:smoke");
        assert!(recs[1].frozen && !recs[1].collision && recs[1].task.is_empty());
        // broken attach lines count as bad, the items still load
        let (recs, atts, bad) = parse_scene(&format!("{old}attach 1 1 - 0 0 0 0 0 0\nattach 0 me - 0 0 0 0 0 0\nattach 2 me -\n"));
        assert_eq!((recs.len(), atts.len(), bad), (2, 0, 3));
    }

    #[test]
    fn menyoo_import_maps_models_and_attachments() {
        let xml = "<SpoonerPlacements>            <Placement><ModelHash>0x10</ModelHash><Type>3</Type><HashName>table</HashName><InitialHandle>7</InitialHandle><FrozenPos>true</FrozenPos>              <PositionRotation><X>1</X><Y>2</Y><Z>3</Z><Yaw>90</Yaw></PositionRotation></Placement>            <Placement><ModelHash>0x99</ModelHash><Type>3</Type><HashName>unknown</HashName><InitialHandle>8</InitialHandle>              <PositionRotation><X>0</X></PositionRotation></Placement>            <Placement><Type>3</Type><HashName>cup</HashName><InitialHandle>9</InitialHandle><PositionRotation><X>1</X></PositionRotation>              <Attachment isAttached=\"true\"><AttachedTo>7</AttachedTo><BoneIndex>0</BoneIndex><Z>0.8</Z></Attachment></Placement>            <Placement><Type>3</Type><HashName>cup</HashName><InitialHandle>10</InitialHandle><PositionRotation><X>1</X></PositionRotation>              <Attachment isAttached=\"true\"><AttachedTo>8</AttachedTo><BoneIndex>3</BoneIndex></Attachment></Placement>            <Placement><Type>1</Type><HashName>guy</HashName><InitialHandle>11</InitialHandle><PositionRotation><X>1</X></PositionRotation>              <Attachment isAttached=\"true\"><AttachedTo>PLAYER</AttachedTo><BoneIndex>5</BoneIndex><BoneName>SKEL_Head</BoneName></Attachment></Placement>            <Placement><Type>2</Type><HashName>cup</HashName><InitialHandle>12</InitialHandle><PositionRotation><X>1</X></PositionRotation>              <Attachment isAttached=\"true\"><AttachedTo>9</AttachedTo><BoneIndex>2</BoneIndex></Attachment></Placement>            </SpoonerPlacements>";
        let im = director_xml::read_placements(xml).unwrap();
        assert_eq!(im.placements.len(), 6);
        let props = director_xml::Catalog::new(vec![("table".into(), 0x1000), ("cup".into(), 0x2000)]);
        let peds = director_xml::Catalog::new(vec![("guy".into(), 0x3000)]);
        let vehs = director_xml::Catalog::new(vec![("cup".into(), 0x4000)]);
        let mut resolve = |k: Kind, n: &str, h: Option<u64>| match k {
            Kind::Ped => peds.resolve(n, h),
            Kind::Prop => props.resolve(n, h),
            Kind::Vehicle => vehs.resolve(n, h),
        };
        let (recs, atts, skipped) = import_recs(&im, &mut resolve);
        // the unknown prop is skipped, and so is the attachment to it (the cup stays, free)
        assert_eq!(skipped, 2);
        assert_eq!(recs.iter().map(|r| (r.kind, r.hash, r.name.as_str())).collect::<Vec<_>>(), [(Kind::Prop, 0x1000, "table"), (Kind::Prop, 0x2000, "cup"), (Kind::Prop, 0x2000, "cup"), (Kind::Ped, 0x3000, "guy"), (Kind::Vehicle, 0x4000, "cup")]);
        assert!(recs[0].frozen && recs[0].rot == [0.0, 0.0, 90.0] && recs[0].pos == [1.0, 2.0, 3.0]);
        assert_eq!(atts, [
            AttRec { child: 2, parent: Some(1), bone: String::new(), off: [0.0, 0.0, 0.8], rot: [0.0; 3] },
            AttRec { child: 4, parent: None, bone: "SKEL_Head".into(), off: [0.0; 3], rot: [0.0; 3] },
            // BoneIndex 2 with no BoneName: a V index, so the root
            AttRec { child: 5, parent: Some(2), bone: String::new(), off: [0.0; 3], rot: [0.0; 3] },
        ]);
        // what import hands to the scene file format reads back the same
        let (r2, a2, bad) = parse_scene(&format_scene(&recs, &atts));
        assert_eq!((r2.len(), a2, bad), (5, atts.clone(), 0));
        assert!(atts.iter().all(|a| parse_bone(&a.bone).is_some()));
    }

    #[test]
    fn unload_lets_go_of_items_on_the_player() {
        let item = |ent: u64, collision: bool, parent: Option<Parent>| Item {
            kind: Kind::Prop,
            name: String::new(),
            hash: 0,
            ent,
            variant: 0,
            rot: [0.0; 3],
            frozen: false,
            collision,
            task: String::new(),
            att: parent.map(|parent| Attach { parent, bone: String::new(), off: [0.0; 3], rot: [0.0; 3] }),
            marked: false,
        };
        let items = [item(1, true, None), item(2, false, Some(Parent::Me)), item(3, true, Some(Parent::Ent(1))), item(4, true, Some(Parent::Me))];
        assert_eq!(on_player(&items), [(2, false), (4, true)]);
        // Reset everything: those two are free, the item on item 1 stays attached, nothing is removed
        let mut items = items;
        forget_player_attach(&mut items);
        assert_eq!(items.len(), 4);
        assert!(on_player(&items).is_empty());
        assert_eq!(items.iter().map(|i| i.att.as_ref().map(|a| a.parent)).collect::<Vec<_>>(), [None, None, Some(Parent::Ent(1)), None]);
    }

    #[test]
    fn menu_ids_are_unique_and_in_range() {
        let mut v = ITEMS.to_vec();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), END - BASE);
        assert!(v.iter().all(|&i| (BASE..END).contains(&i)));
    }
}
