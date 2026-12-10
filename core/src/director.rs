// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Director: build a scene like the previous game's Director Mode / Menyoo's object spooner. Place people,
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
// Attachments. All from the native table (ENTITY / PED, confidence "listing"); cells:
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
/// director4: copy the selected item, lay out the marked group, turn to face, undo.
pub const DUPLICATE: usize = BASE + 28;
pub const ARRANGE: usize = BASE + 29;
pub const FACE: usize = BASE + 30;
pub const UNDO: usize = BASE + 31;
// director5
pub const SELECT_TYPE: usize = BASE + 32;
pub const MARK_TYPE: usize = BASE + 33;
// director6: prop catalog by category, placing in front of you, turning in steps, scene presets.
pub const CAT_GROUP: usize = BASE + 34;
pub const CAT_PROP: usize = BASE + 35;
pub const PLACE_DIST: usize = BASE + 36;
pub const BRING: usize = BASE + 37;
pub const TURN: usize = BASE + 38;
pub const PRESET: usize = BASE + 39;
pub const PRESET_SAVE: usize = BASE + 40;
/// director6: walk style for the selected person (or the marked people).
pub const WALK: usize = BASE + 41;
pub const END: usize = BASE + 42;
/// Menu order: Undo after Step, Duplicate after Delete, the attach and group rows (then Arrange
/// and Face) after that, the XML rows after Load; director5: Select by type after Select nearest,
/// Mark by type after Mark selected.
pub const ITEMS: [usize; 42] = [
    CAT_GROUP, CAT_PROP, PLACE_DIST, BRING, TURN, PRESET, PRESET_SAVE, SPAWN_PERSON, SPAWN_PROP, SPAWN_VEHICLE, CAPTURE, SELECT, NEAREST, SELECT_TYPE, MOVE, STEP, UNDO, GROUND, FREEZE, COLLISION, DELETE, DUPLICATE,
    ATTACH, BONE, DETACH, MARK, MARK_TYPE, GROUP, UNMARK, ARRANGE, FACE, ACT, SCENE, POSE, WALK, STOP, CAMERA, SAVE, LOAD, EXPORT, IMPORT, CLEAR,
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
    /// director6: walk style (walk.rs index, 0 = the game's own walk); people only.
    walk: usize,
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
/// Picks of the Arrange (SHAPES) and Face (FACE_TARGETS) rows.
static SHAPE_AT: AtomicUsize = AtomicUsize::new(0);
static FACE_AT: AtomicUsize = AtomicUsize::new(0);
/// director6: pick of the Walk style row (walk.rs index).
static WALK_AT: AtomicUsize = AtomicUsize::new(1);
/// director5: which kind the Select by type / Mark by type rows work on (index into KINDS).
static KIND_AT: AtomicUsize = AtomicUsize::new(0);
/// Undo steps of moves, turns, snaps, arranges and faces.
static UNDO_STACK: Mutex<UndoStack> = Mutex::new(UndoStack { v: Vec::new() });
/// Set by move mode while it applies a key: the steps of one held key (or quick taps) undo as one.
static BURST: AtomicBool = AtomicBool::new(false);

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

/// Model info pointer (entity + 0x20) of each placed item when it was placed. A deleted item's
/// pool slot can be taken by another entity at the same address: its model info differs, so it
/// is not taken for the item. Only placed items are listed (pruned on every add).
static IDENT: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

pub(crate) fn archetype(e: u64) -> Option<u64> {
    read::<u64>(e + 0x20).filter(|&m| crate::mem::ptr_ok(m))
}

/// Same entity as placed: nothing recorded (not a placed item), or the same model info now.
pub(crate) fn same_entity(placed: Option<u64>, now: Option<u64>) -> bool {
    placed.is_none_or(|a| now == Some(a))
}

/// The entity is in a taken pool slot, has a position and is still the one whose model info
/// `recorded` was taken from (None: nothing recorded, any entity there counts).
pub(crate) fn still_there(e: u64, recorded: Option<u64>) -> bool {
    e != 0 && crate::mem::ptr_ok(e) && st::slot_live(e) && world_position(e).is_some() && same_entity(recorded, archetype(e))
}

/// Record `ent` as placed with model info `arch`, keeping only entries of the `live` items.
pub(crate) fn note_ident(v: &mut Vec<(u64, u64)>, live: &[u64], ent: u64, arch: Option<u64>) {
    v.retain(|e| e.0 != ent && live.contains(&e.0));
    if let Some(a) = arch {
        v.push((ent, a));
    }
}

/// The entity is in a taken pool slot, has a position and, for a placed item, is still the one
/// that was placed (same model info), not another entity that took its freed slot.
fn ent_ok(e: u64) -> bool {
    let placed = IDENT.lock().unwrap().iter().find(|x| x.0 == e).map(|x| x.1);
    still_there(e, placed)
}

fn yaw_of(e: u64) -> f32 {
    read::<[[f32; 4]; 3]>(e + 0x40).map_or(0.0, |m| (-m[1][0]).atan2(m[1][1]).to_degrees())
}

fn selected() -> Result<Item, String> {
    let s = STATE.lock().unwrap();
    s.items.get(s.sel).cloned().ok_or_else(|| tr("nothing placed (Director > Spawn)").to_string())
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
        Some(a) => format!(" {}{}", match a.parent {
            Parent::Me => tr("attached to you").to_string(),
            Parent::Ent(e) => match items.iter().position(|x| x.ent == e) {
                Some(k) => tr("attached to #{n}").replacen("{n}", &(k + 1).to_string(), 1),
                None => tr("attached to an item").to_string(),
            },
        }, if a.bone.is_empty() { String::new() } else { format!(" {} {}", tr("bone"), a.bone) }),
        None => String::new(),
    };
    format!("#{} {} {} {} ({:.2}, {:.2}, {:.2}) {} {:.0}{}{}{}{}", i + 1, it.kind.word(), it.name, tr("at"), p[0], p[1], p[2], tr("yaw"), it.rot[2], if it.frozen { format!(" {}", tr("frozen")) } else { String::new() }, if it.marked { format!(" {}", tr("marked")) } else { String::new() }, att, if it.task.is_empty() { String::new() } else { format!(" [{}]", it.task) })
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
    let live: Vec<u64> = s.items.iter().map(|i| i.ent).collect();
    note_ident(&mut IDENT.lock().unwrap(), &live, item.ent, archetype(item.ent));
    s.items.push(item);
    let k = s.items.len() - 1;
    set_sel(&mut s, k);
    let d = describe(&s.items, s.sel);
    log!("director: placed {d}");
    tr("placed {what}").replacen("{what}", &d, 1)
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
    let ent = ent.ok_or(tr("the person was made but not found in the pool"))?;
    Ok(Item { kind: Kind::Ped, name: crate::people::name_of(g, key), hash: key, ent, variant, rot: [0.0, 0.0, yaw], frozen: false, collision: true, task: String::new(), att: None, marked: false, walk: 0 })
}

fn place_model(g: &Game, kind: Kind, name: &str, hash: u64, at: [f32; 3], yaw: f32, ground: bool) -> Result<Item, String> {
    let model = crate::spawn::model_by_hash(g, hash).ok_or_else(|| tr("{name}: not in this build").replacen("{name}", name, 1))?;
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
    let ent = ent.ok_or_else(|| tr("{name}: spawn failed (see log)").replacen("{name}", name, 1))?;
    Ok(Item { kind, name: name.to_string(), hash, ent, variant: 0, rot: [0.0, 0.0, yaw_of(ent)], frozen: false, collision: true, task: String::new(), att: None, marked: false, walk: 0 })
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
        return tr("the scene holds {n} items already").replacen("{n}", &MAX_ITEMS.to_string(), 1);
    }
    let d = match kind {
        Kind::Ped => 2.5,
        Kind::Prop => 2.0,
        Kind::Vehicle => 5.0,
    };
    let Some((at, yaw)) = ahead(g, d) else { return tr("no player").into() };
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
    let Some(key) = crate::people::key_of(&name) else { return tr("{name}: pick a person in People first").replacen("{name}", &name, 1) };
    spawn_kind(g, Kind::Ped, &name, key, PICK.lock().unwrap().0)
}

fn spawn_prop(g: &Game) -> String {
    let list = crate::props::list();
    let at = PICK.lock().unwrap().1 % list.len().max(1);
    match list.get(at) {
        Some((n, h)) => spawn_kind(g, Kind::Prop, n, *h, 0),
        None => tr("no props.txt: use the catalog with 'place catalog picks' on").into(),
    }
}

fn spawn_vehicle(g: &Game) -> String {
    let v = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    match (v != 0).then(|| crate::spawn::vehicle_model_hash(v)).flatten() {
        Some(h) => spawn_kind(g, Kind::Vehicle, &format!("{h:016x}"), h, 0),
        None => tr("spawn a vehicle once (Vehicles > Spawn) or turn on 'place catalog picks'").into(),
    }
}

// ---------------------------------------------------------------- selection

fn select_by(by: isize) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    if s.items.is_empty() {
        return tr("nothing placed").into();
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
        return tr("pick 1..{n}").replacen("{n}", &s.items.len().to_string(), 1);
    }
    set_sel(&mut s, n - 1);
    describe(&s.items, s.sel)
}

fn select_nearest() -> String {
    let cam = st::call(|| native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| st::to_v3(&r))).flatten();
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    let Some(c) = cam else { return tr("no camera position").into() };
    let best = s.items.iter().enumerate().filter_map(|(k, i)| world_position(i.ent).map(|p| (k, (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)))).min_by(|a, b| a.1.total_cmp(&b.1));
    match best {
        Some((k, _)) => {
            set_sel(&mut s, k);
            describe(&s.items, k)
        }
        None => tr("nothing placed").into(),
    }
}

// ---------------------------------------------------------------- director5: selection by type

const KINDS: [Kind; 3] = [Kind::Ped, Kind::Prop, Kind::Vehicle];

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Ped => tr("People"),
        Kind::Prop => tr("Props"),
        Kind::Vehicle => tr("Vehicles"),
    }
}

fn kind_pick() -> Kind {
    KINDS[KIND_AT.load(Ordering::Relaxed) % KINDS.len()]
}

/// The next item of `want` after `from` going `d` (+1 / -1), wrapping round; `from` itself comes
/// last, so a lone match stays selected. None when there is no item of that kind.
fn next_of_kind(kinds: &[Kind], from: usize, want: Kind, d: isize) -> Option<usize> {
    let n = kinds.len() as isize;
    if n == 0 {
        return None;
    }
    let (from, d) = ((from as isize).min(n - 1), if d < 0 { -1 } else { 1 });
    (1..=n).map(|k| (from + d * k).rem_euclid(n) as usize).find(|&i| kinds[i] == want)
}

/// What marking by type does when not told on / off: marks them all, or unmarks them when every
/// item of that kind is already marked. None = no item of that kind.
fn kind_mark_target(items: &[(Kind, bool)], want: Kind) -> Option<bool> {
    let mut of = items.iter().filter(|i| i.0 == want).peekable();
    of.peek()?;
    Some(!of.all(|i| i.1))
}

fn select_kind(kind: Kind, d: isize) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    let kinds: Vec<Kind> = s.items.iter().map(|i| i.kind).collect();
    match next_of_kind(&kinds, s.sel, kind, d) {
        Some(k) => {
            set_sel(&mut s, k);
            describe(&s.items, k)
        }
        None => format!("no {} placed", kind.word()),
    }
}

/// Marks (or unmarks) every placed item of a kind; `on` None toggles as `kind_mark_target`.
fn mark_kind(kind: Kind, on: Option<bool>) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    let flags: Vec<(Kind, bool)> = s.items.iter().map(|i| (i.kind, i.marked)).collect();
    let Some(on) = on.or_else(|| kind_mark_target(&flags, kind)) else { return format!("no {} placed", kind.word()) };
    let mut n = 0;
    for it in s.items.iter_mut().filter(|i| i.kind == kind) {
        it.marked = on;
        n += 1;
    }
    let total = s.items.iter().filter(|i| i.marked).count();
    if on { tr("{n} {kind} marked ({total} marked)") } else { tr("{n} {kind} unmarked ({total} marked)") }.replacen("{n}", &n.to_string(), 1).replacen("{kind}", kind.word(), 1).replacen("{total}", &total.to_string(), 1)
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
    remember("move", &[it.ent]);
    if let Some(mut a) = it.att.clone() {
        // attached: the step moves the offset (parent / bone axes)
        for k in 0..3 {
            a.off[k] += d[k];
        }
        return match attach_ent(g, it.ent, a) {
            Ok(a) => format!("{} ({:.2}, {:.2}, {:.2})", tr("offset"), a.off[0], a.off[1], a.off[2]),
            Err(e) => e,
        };
    }
    if world_position(it.ent).is_none() {
        return tr("the selected item is gone").into();
    }
    match move_item(g, &it, d) {
        Some(to) => format!("({:.2}, {:.2}, {:.2})", to[0], to[1], to[2]),
        None => tr("move failed").into(),
    }
}

fn rotate(g: &Game, axis: usize, deg: f32) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    remember("turn", &[it.ent]);
    if let Some(mut a) = it.att.clone() {
        a.rot[axis] = wrap_deg(a.rot[axis] + deg);
        return match attach_ent(g, it.ent, a) {
            Ok(a) => tr("attached pitch {p} roll {r} yaw {y}").replacen("{p}", &format!("{:.0}", a.rot[0]), 1).replacen("{r}", &format!("{:.0}", a.rot[1]), 1).replacen("{y}", &format!("{:.0}", a.rot[2]), 1),
            Err(e) => e,
        };
    }
    let mut r = it.rot;
    r[axis] = wrap_deg(r[axis] + deg);
    if !set_rot(g, &it, r) {
        return tr("rotate failed").into();
    }
    update(it.ent, |i| i.rot = r);
    tr("pitch {p} roll {r} yaw {y}").replacen("{p}", &format!("{:.0}", r[0]), 1).replacen("{r}", &format!("{:.0}", r[1]), 1).replacen("{y}", &format!("{:.0}", r[2]), 1)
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
        return tr("attached: detach first").into();
    }
    remember("snap to ground", &[it.ent]);
    match ground_item(g, &it) {
        Ok(z) => tr("on the ground at z {z}").replacen("{z}", &format!("{z:.2}"), 1),
        Err(e) => e,
    }
}

/// Puts one free item on the ground below it (people stand on it, models sit on their bottom).
fn ground_item(g: &Game, it: &Item) -> Result<f32, String> {
    let p = world_position(it.ent).ok_or(tr("the selected item is gone"))?;
    let gz = crate::spawn::ground_z(g, p[0], p[1], p[2] + 2.0).ok_or(tr("no ground below"))?;
    let z = match it.kind {
        Kind::Ped => gz + 1.0,
        _ => {
            let bottom = read::<u64>(it.ent + 0x20).filter(|&m| crate::mem::ptr_ok(m)).and_then(|mi| read::<f32>(mi + 0x38)).unwrap_or(0.0);
            gz - bottom
        }
    };
    if crate::spawn::teleport(g, it.ent, [p[0], p[1], z]) {
        set_rot(g, it, it.rot);
        Ok(z)
    } else {
        Err(tr("move failed").into())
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
    format!("{} {}", it.name, if on { tr("frozen") } else { tr("free") })
}

fn set_collision(g: &Game, on: Option<bool>) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let on = on.unwrap_or(!it.collision);
    st::entity_cmd(g.base, it.ent, SET_ENTITY_COLLISION, &[u64::from(on), 0, 0]);
    update(it.ent, |i| i.collision = on);
    format!("{} {} {}", it.name, tr("collision"), if on { tr("on") } else { tr("off") })
}

/// Removes one item from the game, the way its kind was made.
fn remove(g: &Game, it: &Item) {
    if it.kind == Kind::Ped {
        crate::walk::forget_directed(it.ent);
        // its anim dicts, even when the ped is already gone (deleted without `stop`)
        crate::actions::forget_ped(it.ent);
    }
    if !ent_ok(it.ent) {
        return;
    }
    match it.kind {
        Kind::Ped => {
            if crate::moves::pose_of(it.ent).is_some() {
                crate::moves::pose_stop(g, it.ent);
            }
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
            return tr("nothing placed").into();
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
    UNDO_STACK.lock().unwrap().forget(it.ent);
    remove(g, &it);
    tr("deleted {name}").replacen("{name}", &it.name, 1)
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
    delete_selected(g);
    true
}

pub fn clear(g: &Game) -> String {
    MOVING.store(false, Ordering::Relaxed);
    let items = std::mem::take(&mut STATE.lock().unwrap().items);
    UNDO_STACK.lock().unwrap().v.clear();
    let n = items.len();
    for it in &items {
        remove(g, it);
    }
    tr("cleared {n} items").replacen("{n}", &n.to_string(), 1)
}

/// On unload: hands everything back to the game.
pub fn release_all() {
    let items = std::mem::take(&mut STATE.lock().unwrap().items);
    UNDO_STACK.lock().unwrap().v.clear();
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
        let kid = s.items.iter().find(|i| i.ent == child).cloned().ok_or(tr("not a placed item"))?;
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
        Parent::Me => player_ped(g).ok().ok_or(tr("no player"))?,
        Parent::Ent(e) => e,
    };
    if !ent_ok(parent) || !ent_ok(child) {
        return Err(tr("the item or its attach target is gone").into());
    }
    if makes_cycle(child, parent, &links) {
        return Err(tr("that would attach the item to itself (through a chain)").into());
    }
    let bone = parse_bone(&a.bone).ok_or_else(|| format!("{} {}", tr("bad bone"), a.bone))?;
    if matches!(bone, BoneRef::Id(_)) && !parent_ped {
        return Err(tr("bones by name are for people: leave the bone out (root) or give =<index>").into());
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
            return Err(tr("no script handle").into());
        }
        let idx = match bone {
            BoneRef::Root => 0,
            BoneRef::Index(i) => i,
            BoneRef::Id(id) => native(GET_PED_BONE_INDEX, &[p[0], p[1], u64::from(id)]).map_or(-1, |r| r[0] as u32 as i32),
        };
        if idx < 0 {
            return Err(tr("no such bone on this person (try another, or =<index>)").into());
        }
        native(ATTACH_ENTITY_TO_ENTITY, &[c[0], c[1], p[0], p[1], u64::from(idx as u32), off[0], off[1], rot[0], rot[1], 0, 0, 0, u64::from(is_ped), 2]).ok_or("ATTACH_ENTITY_TO_ENTITY is not in this build")?;
        Ok((idx, native(IS_ENTITY_ATTACHED, &[c[0], c[1]]).is_some_and(|r| r[0] & 0xff != 0)))
    })
    .ok_or(tr("the script thread did not answer"))??;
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
        return tr("{name} is not attached").replacen("{name}", &it.name, 1);
    }
    if detach_item(g, &it) { tr("{name} detached").replacen("{name}", &it.name, 1) } else { tr("detach failed").into() }
}

/// `prev` (the item selected before), `near` (the placed item nearest the selected one), `me`,
/// or a 1-based item number.
fn target_of(which: &str) -> Result<Parent, String> {
    let s = STATE.lock().unwrap();
    let me = s.items.get(s.sel).ok_or(tr("nothing placed"))?;
    let pick = |e: u64| (e != me.ent && s.items.iter().any(|i| i.ent == e) && ent_ok(e)).then_some(Parent::Ent(e));
    match which {
        "me" | "you" | "player" => Ok(Parent::Me),
        "prev" | "previous" => pick(s.prev).ok_or_else(|| tr("no previous selection: select the target, then the item to attach").into()),
        "near" | "nearest" => {
            let at = world_position(me.ent).ok_or(tr("the selected item is gone"))?;
            s.items
                .iter()
                .filter(|i| i.ent != me.ent)
                .filter_map(|i| world_position(i.ent).map(|p| (i.ent, (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|b| Parent::Ent(b.0))
                .ok_or_else(|| tr("no other placed item").into())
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
    let Some(mut a) = it.att.clone() else { return tr("{name} is not attached").replacen("{name}", &it.name, 1) };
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
    let Some(it) = s.items.get_mut(k) else { return tr("pick a placed item").into() };
    it.marked = !it.marked;
    let r = format!("#{} {} {}", k + 1, it.name, if it.marked { tr("marked") } else { tr("unmarked") });
    let n = s.items.iter().filter(|i| i.marked).count();
    format!("{r} ({n} {})", tr("marked"))
}

fn mark_all(on: bool) -> String {
    let mut s = STATE.lock().unwrap();
    for it in &mut s.items {
        it.marked = on;
    }
    format!("{} {}", if on { s.items.len() } else { 0 }, tr("marked"))
}

fn group_move(g: &Game, d: [f32; 3]) -> String {
    let items = group();
    if items.is_empty() {
        return tr("no marked free items (dir mark <n>)").into();
    }
    remember("group move", &items.iter().map(|i| i.ent).collect::<Vec<_>>());
    let moved = items.iter().filter(|it| move_item(g, it, d).is_some()).count();
    tr("moved {n}/{total} by {v}").replacen("{n}", &moved.to_string(), 1).replacen("{total}", &items.len().to_string(), 1).replacen("{v}", &format!("({:.2}, {:.2}, {:.2})", d[0], d[1], d[2]), 1)
}

fn group_rot(g: &Game, deg: f32) -> String {
    let items = group();
    let at: Vec<[f32; 3]> = items.iter().filter_map(|i| world_position(i.ent)).collect();
    let Some(c) = centre(&at) else { return tr("no marked free items (dir mark <n>)").into() };
    remember("group turn", &items.iter().map(|i| i.ent).collect::<Vec<_>>());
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
    tr("turned {n}/{total} by {deg} about {v}").replacen("{n}", &n.to_string(), 1).replacen("{total}", &items.len().to_string(), 1).replacen("{deg}", &format!("{deg:.0}"), 1).replacen("{v}", &format!("({:.2}, {:.2}, {:.2})", c[0], c[1], c[2]), 1)
}

fn group_active() -> bool {
    GROUP_MOVE.load(Ordering::Relaxed) && marked_count() > 0
}

// ---------------------------------------------------------------- director4: undo, duplicate, arrange, face

/// Undo steps kept.
const UNDO_MAX: usize = 32;
/// Move mode steps closer together than this (one held key, quick taps) are one undo step.
const MERGE_WINDOW: std::time::Duration = std::time::Duration::from_millis(1000);

/// Where one item was before a change.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    ent: u64,
    pos: [f32; 3],
    rot: [f32; 3],
    /// The attach offset then (attached items undo their offset, not their world position).
    att: Option<Attach>,
}

#[derive(Clone, Debug)]
struct UndoStep {
    what: &'static str,
    snaps: Vec<Snap>,
    at: std::time::Instant,
    /// Made by move mode: later move mode steps on the same items may fold into it.
    burst: bool,
}

struct UndoStack {
    v: Vec<UndoStep>,
}

impl UndoStack {
    /// Adds a step. A move mode step (`burst`) on the same items, of the same kind, within
    /// MERGE_WINDOW of the last such step only refreshes that step: undo then goes back to before
    /// the whole burst. The oldest steps fall off past UNDO_MAX.
    fn push(&mut self, what: &'static str, snaps: Vec<Snap>, now: std::time::Instant, burst: bool) {
        if snaps.is_empty() {
            return;
        }
        if burst
            && let Some(top) = self.v.last_mut()
            && top.burst
            && top.what == what
            && top.snaps.len() == snaps.len()
            && top.snaps.iter().zip(&snaps).all(|(a, b)| a.ent == b.ent)
            && now.saturating_duration_since(top.at) < MERGE_WINDOW
        {
            top.at = now;
            return;
        }
        self.v.push(UndoStep { what, snaps, at: now, burst });
        if self.v.len() > UNDO_MAX {
            self.v.remove(0);
        }
    }

    fn pop(&mut self) -> Option<UndoStep> {
        self.v.pop()
    }

    /// A deleted item leaves every step (steps left empty go too).
    fn forget(&mut self, ent: u64) {
        for u in &mut self.v {
            u.snaps.retain(|s| s.ent != ent);
        }
        self.v.retain(|u| !u.snaps.is_empty());
    }
}

/// Records where `ents` are now, before a change to them.
fn remember(what: &'static str, ents: &[u64]) {
    let snaps: Vec<Snap> = {
        let s = STATE.lock().unwrap();
        ents.iter()
            .filter_map(|&e| {
                let it = s.items.iter().find(|i| i.ent == e)?;
                Some(Snap { ent: e, pos: world_position(e)?, rot: it.rot, att: it.att.clone() })
            })
            .collect()
    };
    UNDO_STACK.lock().unwrap().push(what, snaps, std::time::Instant::now(), BURST.load(Ordering::Relaxed));
}

fn undo_count() -> usize {
    UNDO_STACK.lock().unwrap().v.len()
}

/// Puts the items of the last step back. Items deleted since, or attached / detached since, are skipped.
fn undo(g: &Game) -> String {
    let Some(u) = UNDO_STACK.lock().unwrap().pop() else { return tr("nothing to undo").into() };
    let mut n = 0;
    for s in &u.snaps {
        let Some(it) = STATE.lock().unwrap().items.iter().find(|i| i.ent == s.ent).cloned() else { continue };
        if !ent_ok(s.ent) || it.att.is_some() != s.att.is_some() {
            continue;
        }
        let ok = match &s.att {
            Some(a) => attach_ent(g, s.ent, a.clone()).is_ok(),
            None => {
                let ok = crate::spawn::teleport(g, s.ent, s.pos) && set_rot(g, &it, s.rot);
                update(s.ent, |i| i.rot = s.rot);
                ok
            }
        };
        n += usize::from(ok);
    }
    tr("undid {what} ({n}/{total} items, {left} steps left)").replacen("{what}", u.what, 1).replacen("{n}", &n.to_string(), 1).replacen("{total}", &u.snaps.len().to_string(), 1).replacen("{left}", &undo_count().to_string(), 1)
}

/// Heading (degrees, the game's: forward = (-sin, cos)) that looks from `from` to `to`; None when
/// `to` is (nearly) straight above or below.
fn yaw_to(from: [f32; 3], to: [f32; 3]) -> Option<f32> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    (dx * dx + dy * dy > 1e-4).then(|| (-dx).atan2(dy).to_degrees())
}

/// Offset of copy `k` (1, 2, ...) of an item facing `yaw`: `gap` metres apart to its right.
fn dup_offset(yaw: f32, k: usize, gap: f32) -> [f32; 3] {
    let (s, c) = yaw.to_radians().sin_cos();
    let t = gap * k as f32;
    [c * t, s * t, 0.0]
}

/// Most copies one Duplicate makes.
const MAX_COPIES: usize = 16;

/// `count` copies of the selected item next to it (to its right): same model, outfit, rotation,
/// frozen, collision and action / pose (a scene is not replayed: it casts by distance).
fn duplicate(g: &Game, count: usize, gap: Option<f32>) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let Some(p) = world_position(it.ent) else { return tr("the selected item is gone").into() };
    let room = MAX_ITEMS.saturating_sub(item_count());
    let count = count.clamp(1, MAX_COPIES).min(room);
    if count == 0 {
        return tr("the scene holds {n} items already").replacen("{n}", &MAX_ITEMS.to_string(), 1);
    }
    // an attached item is copied free, where it hangs
    let rot = if it.att.is_some() { [0.0, 0.0, yaw_of(it.ent)] } else { it.rot };
    let gap = gap.unwrap_or(if it.kind == Kind::Vehicle { 3.5 } else { 1.0 }).clamp(0.1, 50.0);
    let task = if it.task.starts_with("scene:") { String::new() } else { it.task.clone() };
    let recs: Vec<Rec> = (1..=count)
        .map(|k| {
            let o = dup_offset(rot[2], k, gap);
            Rec { kind: it.kind, hash: it.hash, variant: it.variant, pos: [p[0] + o[0], p[1] + o[1], p[2] + o[2]], rot, frozen: it.frozen, collision: it.collision, task: task.clone(), name: it.name.clone() }
        })
        .collect();
    let walks: Vec<(usize, usize)> = if it.walk != 0 { (1..=count).map(|k| (k, it.walk)).collect() } else { Vec::new() };
    let (ok, _, bad) = place_all(g, recs, Vec::new(), &walks, 0, "duplicate");
    format!("{}{}", tr("{n} copies of {name}").replacen("{n}", &ok.to_string(), 1).replacen("{name}", &it.name, 1), if bad > 0 { tr(", {n} failed (see log)").replacen("{n}", &bad.to_string(), 1) } else { String::new() })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// Side by side, all facing the heading.
    Line,
    /// A ring, everyone facing the middle.
    Circle,
    /// A ring, everyone facing out.
    Out,
    /// director6: two rows face to face across the heading, partners opposite each other.
    Pairs,
    /// director6: a half ring (audience / photo crowd) facing a point ahead along the heading.
    Arc,
}

const SHAPES: [Shape; 5] = [Shape::Line, Shape::Circle, Shape::Out, Shape::Pairs, Shape::Arc];
/// Distance between the two rows of Pairs, metres (default).
const PAIR_GAP: f32 = 1.2;
/// Half of the Arc's opening, degrees.
const ARC_HALF: f32 = 60.0;
/// Default gap between neighbours in a line / around a ring, metres.
const LINE_GAP: f32 = 1.0;
const RING_GAP: f32 = 1.2;

fn shape_label(s: Shape) -> &'static str {
    match s {
        Shape::Line => tr("line"),
        Shape::Circle => tr("circle facing in"),
        Shape::Out => tr("circle facing out"),
        Shape::Pairs => tr("pairs facing each other"),
        Shape::Arc => tr("half circle facing ahead"),
    }
}

/// Radius of a ring of `n` with RING_GAP between neighbours (at least 1.5 m).
fn ring_radius(n: usize) -> f32 {
    (n as f32 * RING_GAP / std::f32::consts::TAU).max(1.5)
}

/// New (position, yaw) for each of `pts` (same order), laid out about their centre. `heading`:
/// the line runs across it (left to right) and everyone in it faces it; the ring starts in front
/// of the centre along it. `size`: gap of the line or radius of the ring (None: the default).
/// Items keep their height, and go to the slot nearest their place along the line / around the
/// ring, so nobody crosses through another.
fn layout(shape: Shape, pts: &[[f32; 3]], heading: f32, size: Option<f32>) -> Vec<([f32; 3], f32)> {
    let Some(c) = centre(pts) else { return Vec::new() };
    let n = pts.len();
    let (s, k) = heading.to_radians().sin_cos();
    let mut out = vec![([0.0f32; 3], 0.0f32); n];
    let mut order: Vec<usize> = (0..n).collect();
    match shape {
        Shape::Line => {
            let gap = size.unwrap_or(LINE_GAP);
            let along = |p: &[f32; 3]| (p[0] - c[0]) * k + (p[1] - c[1]) * s;
            order.sort_by(|&a, &b| along(&pts[a]).total_cmp(&along(&pts[b])));
            for (slot, &i) in order.iter().enumerate() {
                let t = (slot as f32 - (n - 1) as f32 / 2.0) * gap;
                out[i] = ([c[0] + k * t, c[1] + s * t, pts[i][2]], wrap_deg(heading));
            }
        }
        Shape::Circle | Shape::Out => {
            let r = size.unwrap_or_else(|| ring_radius(n));
            let around = |p: &[f32; 3]| yaw_to(c, *p).map_or(0.0, |a| (a - heading).rem_euclid(360.0));
            order.sort_by(|&a, &b| around(&pts[a]).total_cmp(&around(&pts[b])));
            for (slot, &i) in order.iter().enumerate() {
                let a = heading + 360.0 * slot as f32 / n as f32;
                let (sa, ca) = a.to_radians().sin_cos();
                let yaw = if shape == Shape::Out { a } else { a + 180.0 };
                out[i] = ([c[0] - sa * r, c[1] + ca * r, pts[i][2]], wrap_deg(yaw));
            }
        }
        Shape::Pairs => {
            // forward of the heading is (-s, k); across (left to right) is (k, s). Row A stands
            // behind the centre facing forward, row B in front facing back; slot j of each row
            // is at the same place across, so partners face each other. Odd one out: end of row A.
            let row_gap = size.unwrap_or(PAIR_GAP);
            let fwd = |p: &[f32; 3]| -(p[0] - c[0]) * s + (p[1] - c[1]) * k;
            let along = |p: &[f32; 3]| (p[0] - c[0]) * k + (p[1] - c[1]) * s;
            order.sort_by(|&a, &b| fwd(&pts[a]).total_cmp(&fwd(&pts[b])));
            let na = n.div_ceil(2);
            let (mut a, mut b): (Vec<usize>, Vec<usize>) = (order[..na].to_vec(), order[na..].to_vec());
            a.sort_by(|&x, &y| along(&pts[x]).total_cmp(&along(&pts[y])));
            b.sort_by(|&x, &y| along(&pts[x]).total_cmp(&along(&pts[y])));
            for (row, sign, yaw) in [(&a, -1.0f32, heading), (&b, 1.0, heading + 180.0)] {
                for (slot, &i) in row.iter().enumerate() {
                    let t = (slot as f32 - (na - 1) as f32 / 2.0) * LINE_GAP;
                    let f = sign * row_gap / 2.0;
                    out[i] = ([c[0] + k * t - s * f, c[1] + s * t + k * f, pts[i][2]], wrap_deg(yaw));
                }
            }
        }
        Shape::Arc => {
            // everyone on a half ring behind a focus point ahead of the centre, facing it
            let r = size.unwrap_or_else(|| arc_radius(n));
            let focus = [c[0] - s * r, c[1] + k * r];
            let along = |p: &[f32; 3]| (p[0] - c[0]) * k + (p[1] - c[1]) * s;
            order.sort_by(|&a, &b| along(&pts[a]).total_cmp(&along(&pts[b])));
            for (slot, &i) in order.iter().enumerate() {
                let t = if n == 1 { 0.0 } else { slot as f32 / (n - 1) as f32 * 2.0 - 1.0 };
                // angle about the focus, measured from straight back (towards the centre);
                // left to right as the slots go (the right is clockwise seen from above)
                let a = heading + 180.0 + t * ARC_HALF;
                let (sa, ca) = a.to_radians().sin_cos();
                let at = [focus[0] - sa * r, focus[1] + ca * r, pts[i][2]];
                out[i] = (at, yaw_to(at, [focus[0], focus[1], at[2]]).unwrap_or(heading));
            }
        }
    }
    out
}

/// Arc radius: neighbours RING_GAP apart along the arc, at least 2 m.
fn arc_radius(n: usize) -> f32 {
    let span = (2.0 * ARC_HALF).to_radians();
    (n.saturating_sub(1) as f32 * RING_GAP / span).max(2.0)
}

/// Lays out the marked free items; `ground` puts each on the ground after.
fn arrange(g: &Game, shape: Shape, size: Option<f32>, ground: bool) -> String {
    let items = group();
    if items.len() < 2 {
        return tr("mark 2 or more free items first (dir mark <n>)").into();
    }
    let pts: Vec<[f32; 3]> = items.iter().filter_map(|i| world_position(i.ent)).collect();
    if pts.len() != items.len() {
        return tr("a marked item is gone").into();
    }
    let size = size.map(|v| v.clamp(0.2, 50.0));
    // the line faces the way the selected item faces (if it is marked), else the first marked
    let sel = selected().ok().map(|i| i.ent);
    let heading = items.iter().find(|i| Some(i.ent) == sel).unwrap_or(&items[0]).rot[2];
    remember("arrange", &items.iter().map(|i| i.ent).collect::<Vec<_>>());
    let mut n = 0;
    for (it, (at, yaw)) in items.iter().zip(layout(shape, &pts, heading, size)) {
        let mut r = it.rot;
        r[2] = yaw;
        let mut ok = crate::spawn::teleport(g, it.ent, at) && set_rot(g, it, r);
        update(it.ent, |i| i.rot = r);
        if ok && ground {
            ok = ground_item(g, &Item { rot: r, ..it.clone() }).is_ok();
        }
        n += usize::from(ok);
    }
    format!("{} {n}/{}", shape_label(shape), items.len())
}

/// What Face turns towards (menu order; devcmd words cam, me, prev).
const FACE_TARGETS: [&str; 3] = ["cam", "me", "prev"];

fn face_label(k: usize) -> &'static str {
    match FACE_TARGETS[k % FACE_TARGETS.len()] {
        "cam" => tr("camera"),
        "me" => tr("you"),
        _ => tr("previous selection"),
    }
}

/// `cam`, `me`, `prev` (the item selected before), `centre` (of the marked group) or an item number.
fn face_point(g: &Game, which: &str) -> Result<[f32; 3], String> {
    match which {
        "cam" | "camera" => st::call(|| native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| st::to_v3(&r))).flatten().ok_or_else(|| tr("no camera position").into()),
        "me" | "you" | "player" => player_ped(g).ok().and_then(world_position).ok_or_else(|| tr("no player").into()),
        "centre" | "center" => {
            let at: Vec<[f32; 3]> = group().iter().filter_map(|i| world_position(i.ent)).collect();
            centre(&at).ok_or_else(|| tr("no marked free items").into())
        }
        "prev" | "previous" => {
            let e = STATE.lock().unwrap().prev;
            (e != 0 && ent_ok(e)).then(|| world_position(e)).flatten().ok_or_else(|| tr("no previous selection").into())
        }
        n => {
            let k: usize = n.parse().map_err(|_| format!("face what? {n}: cam, me, prev, centre or a number"))?;
            let e = STATE.lock().unwrap().items.get(k.wrapping_sub(1)).map(|i| i.ent).ok_or("no such item")?;
            world_position(e).ok_or_else(|| "that item is gone".into())
        }
    }
}

/// Turns the selected item (or the marked free group: `grp`) to face `which` (yaw only).
fn face(g: &Game, which: &str, grp: bool) -> String {
    let at = match face_point(g, which) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let items = if grp {
        group()
    } else {
        match selected() {
            Ok(i) if i.att.is_some() => return tr("attached: use dir offset / dir rot").into(),
            Ok(i) => vec![i],
            Err(e) => return e,
        }
    };
    if items.is_empty() {
        return tr("no marked free items (dir mark <n>)").into();
    }
    remember("face", &items.iter().map(|i| i.ent).collect::<Vec<_>>());
    let mut n = 0;
    for it in &items {
        let Some(yaw) = world_position(it.ent).and_then(|p| yaw_to(p, at)) else { continue };
        let mut r = it.rot;
        r[2] = wrap_deg(yaw);
        if set_rot(g, it, r) {
            update(it.ent, |i| i.rot = r);
            n += 1;
        }
    }
    tr("{n}/{total} turned to face {what}").replacen("{n}", &n.to_string(), 1).replacen("{total}", &items.len().to_string(), 1).replacen("{what}", which, 1)
}

// ---------------------------------------------------------------- people: actions, scenes, poses

/// For height.rs: the selected placed person, if any.
pub fn selected_ped() -> Option<u64> {
    ped_selected().ok().map(|i| i.ent)
}

fn ped_selected() -> Result<Item, String> {
    let it = selected()?;
    if it.kind != Kind::Ped {
        return Err(tr("{name} is not a person").replacen("{name}", &it.name, 1));
    }
    if !ent_ok(it.ent) {
        return Err(tr("the selected person is gone").into());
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
            tr("{who}: pose {name}").replacen("{who}", &it.name, 1).replacen("{name}", name, 1)
        }
        Err(e) => e,
    }
}

/// director6: walk.rs tells the Director the style it gave a placed person (menu Walk style
/// row of the selected person), so it is saved with the scene.
pub fn note_walk(ent: u64, k: usize) {
    update(ent, |i| {
        if i.kind == Kind::Ped {
            i.walk = k;
        }
    });
}

/// Gives walk style `k` to the selected person, or to every marked person when `grp`.
fn walk(g: &Game, k: usize, grp: bool) -> String {
    let k = k % crate::walk::COUNT;
    let targets: Vec<Item> = if grp {
        group().into_iter().filter(|i| i.kind == Kind::Ped && ent_ok(i.ent)).collect()
    } else {
        match ped_selected() {
            Ok(i) => vec![i],
            Err(e) => return e,
        }
    };
    if targets.is_empty() {
        return "no marked people".into();
    }
    for it in &targets {
        crate::walk::set_directed(g.base, it.ent, k);
        update(it.ent, |i| i.walk = k);
    }
    format!("{}: {} ({})", tr("Walk style"), crate::walk::label_of(k), targets.len())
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
    crate::actions::stop_on(g, it.ent, !it.frozen)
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

/// director6: `walk <item#> <style word>` lines (walk.rs keys), after the attach lines.
fn format_walks(walks: &[(usize, usize)]) -> String {
    walks.iter().filter(|w| w.0 > 0 && w.1 != 0).map(|&(n, k)| format!("walk {n} {}
", crate::walk::key(k))).collect()
}

/// (item#, style) of each good `walk` line; unknown styles and item 0 are dropped.
fn parse_walks(text: &str) -> Vec<(usize, usize)> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                ["walk", n, k] => Some((n.parse::<usize>().ok().filter(|&n| n > 0)?, crate::walk::parse_key(k).filter(|&k| k != 0)?)),
                _ => None,
            }
        })
        .collect()
}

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
        // NaN and inf parse as f32 but must never reach the game as a position or angle
        let num = |k: usize| w.get(k).and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0);
        if w[0] == "walk" {
            // director6 lines, read by parse_walks
            continue;
        }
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
    let Some(path) = file(name) else { return tr("bad name").into() };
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
    let walks: Vec<(usize, usize)> = kept.iter().enumerate().filter(|(_, (it, _))| it.kind == Kind::Ped && it.walk != 0).map(|(k, (it, _))| (k + 1, it.walk)).collect();
    drop(s);
    match std::fs::write(&path, format_scene(&recs, &atts) + &format_walks(&walks)) {
        Ok(()) => tr("saved {n} items, {a} attachments, {w} walk styles to {path}").replacen("{n}", &recs.len().to_string(), 1).replacen("{a}", &atts.len().to_string(), 1).replacen("{w}", &walks.len().to_string(), 1).replacen("{path}", &path.display().to_string(), 1),
        Err(e) => tr("could not save: {e}").replacen("{e}", &e.to_string(), 1),
    }
}

fn load(g: &Game, name: &str) -> String {
    let Some(path) = file(name) else { return tr("bad name").into() };
    // a scene of MAX_ITEMS lines is a few KB: a huge file is not read into memory whole
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > director_xml::MAX_BYTES) {
        return tr("{path}: larger than {n} MB").replacen("{path}", &path.display().to_string(), 1).replacen("{n}", &(director_xml::MAX_BYTES >> 20).to_string(), 1);
    }
    let Ok(text) = std::fs::read_to_string(&path) else { return tr("no {name}").replacen("{name}", &path.display().to_string(), 1) };
    clear(g);
    let (recs, atts, bad) = parse_scene(&text);
    let walks = parse_walks(&text);
    let (ok, hung, bad) = place_all(g, recs, atts, &walks, bad, "load");
    format!("{}{}{}", tr("loaded {n} items").replacen("{n}", &ok.to_string(), 1), if hung > 0 { tr(", {n} attachments").replacen("{n}", &hung.to_string(), 1) } else { String::new() }, if bad > 0 { tr(", {n} failed (see log)").replacen("{n}", &bad.to_string(), 1) } else { String::new() })
}

/// Places item records and then their attachments (load and Menyoo import): (placed, attached,
/// failed incl. `bad` from before). Stops placing when the scene is full; what is left counts as failed.
fn place_all(g: &Game, recs: Vec<Rec>, atts: Vec<AttRec>, walks: &[(usize, usize)], mut bad: usize, what: &str) -> (usize, usize, usize) {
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
    // director6: walk styles of the placed people (bad item numbers are skipped quietly)
    for &(n, k) in walks {
        if let Some(e) = n.checked_sub(1).and_then(|i| ents.get(i)).copied().flatten() {
            let is_ped = STATE.lock().unwrap().items.iter().any(|i| i.ent == e && i.kind == Kind::Ped);
            if is_ped && k != 0 {
                crate::walk::set_directed(g.base, e, k);
                update(e, |i| i.walk = k);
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
    let Some(path) = xml_file(name) else { return tr("bad name").into() };
    let ps = placements(g);
    let atts = ps.iter().filter(|p| p.attach.is_some()).count();
    match std::fs::write(&path, director_xml::write_placements(&ps)) {
        Ok(()) => tr("exported {n} items, {a} attachments to {path}").replacen("{n}", &ps.len().to_string(), 1).replacen("{a}", &atts.to_string(), 1).replacen("{path}", &path.display().to_string(), 1),
        Err(e) => tr("could not export: {e}").replacen("{e}", &e.to_string(), 1),
    }
}

/// Every placed item as a Menyoo placement (world positions; InitialHandle = item number).
fn placements(g: &Game) -> Vec<director_xml::Placement> {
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
        ps.push(director_xml::Placement { kind: it.kind, model: Some(it.hash), hash_name: it.name.clone(), handle: (k + 1).to_string(), pos: *p, rot: it.rot, frozen: it.frozen, attach, variant: it.variant, task: it.task.clone(), ground: false, walk: if it.kind == Kind::Ped && it.walk != 0 { crate::walk::key(it.walk).to_string() } else { String::new() } });
    }
    ps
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
/// logged), attachments by InitialHandle ("PLAYER" = you). Returns (records, attachments, skipped,
/// walk styles as (record#, walk.rs index); director7: unknown style words are ignored).
fn import_recs(im: &director_xml::Import, resolve: &mut Resolver) -> (Vec<Rec>, Vec<AttRec>, usize, Vec<(usize, usize)>) {
    let (mut recs, mut atts, mut skipped, mut walks) = (Vec::new(), Vec::new(), 0, Vec::new());
    // placement index -> 1-based record number
    let mut num: Vec<Option<usize>> = Vec::new();
    for (k, p) in im.placements.iter().enumerate() {
        match resolve(p.kind, &p.hash_name, p.model) {
            Some((name, hash)) => {
                recs.push(Rec { kind: p.kind, hash, variant: p.variant, pos: p.pos, rot: p.rot, frozen: p.frozen, collision: true, task: p.task.clone(), name });
                num.push(Some(recs.len()));
                if p.kind == Kind::Ped {
                    if let Some(w) = crate::walk::parse_key(&p.walk).filter(|&w| w != 0) {
                        walks.push((recs.len(), w));
                    }
                }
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
                // A BoneIndex with no <BoneName> comes from a the previous game Menyoo file: V skeleton
                // indices mean nothing on VI skeletons (and may be out of range for the
                // attach command), so such items hang at the root. Our own exports carry BoneName.
                let bone = if !a.bone.is_empty() {
                    a.bone.clone()
                } else {
                    if a.bone_index > 0 {
                        log!("director: import #{}: bone index {} (no BoneName) is not a the game bone, attached at the root", k + 1, a.bone_index);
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
    (recs, atts, skipped, walks)
}

/// devcmd `dir import <name>`: places director-<name>.xml (or <name>.xml) beside the log.
fn import_xml(g: &Game, name: &str) -> String {
    let name = name.strip_suffix(".xml").unwrap_or(name);
    let Some(ours) = xml_file(name) else { return tr("bad name").into() };
    // a Menyoo file dropped in as is: <name>.xml beside director-<name>.xml
    let theirs = ours.file_name().and_then(|f| f.to_str()).and_then(|f| f.strip_prefix("director-")).map(|f| ours.with_file_name(f));
    let Some(path) = [Some(ours), theirs].into_iter().flatten().find(|p| p.exists()) else { return tr("no director-{name}.xml or {name}.xml in the mod folder").replace("{name}", name) };
    if std::fs::metadata(&path).map_or(true, |m| m.len() > director_xml::MAX_BYTES) {
        return tr("{path}: missing or larger than {n} MB").replacen("{path}", &path.display().to_string(), 1).replacen("{n}", &(director_xml::MAX_BYTES >> 20).to_string(), 1);
    }
    let Ok(bytes) = std::fs::read(&path) else { return tr("could not read {path}").replacen("{path}", &path.display().to_string(), 1) };
    import_text(g, &director_xml::decode(&bytes), &path.display().to_string(), tr("imported {n} items"))
}

/// Places a SpoonerPlacements document (`what` names it in the log). A scene preset
/// (`<WorldsmithPreset>`) is placed relative to you first.
fn import_text(g: &Game, xml: &str, what: &str, verb: &str) -> String {
    let mut im = match director_xml::read_placements(xml) {
        Ok(im) => im,
        Err(e) => return format!("{what}: {e}"),
    };
    if im.over > 0 {
        log!("director: import {what}: only the first {} placements read, {} left out", director_xml::MAX_PLACEMENTS, im.over);
    }
    if im.clear {
        clear(g);
    }
    if im.preset {
        let Some((me, heading)) = my_frame(g) else { return tr("no player").into() };
        for p in &mut im.placements {
            preset_to_world(g, p, me, heading);
        }
    }
    let mut cats: Vec<(Kind, director_xml::Catalog)> = Vec::new();
    let mut resolve = |kind: Kind, n: &str, h: Option<u64>| {
        if !cats.iter().any(|c| c.0 == kind) {
            cats.push((kind, catalog(kind)));
        }
        cats.iter().find(|c| c.0 == kind).and_then(|c| c.1.resolve(n, h))
    };
    let (recs, atts, skipped, walks) = import_recs(&im, &mut resolve);
    let (ok, hung, bad) = place_all(g, recs, atts, &walks, im.bad, "import");
    log!("director: import {what}: {ok} placed, {hung} attached, {skipped} skipped, {bad} failed, {} over the limit", im.over);
    format!(
        "{}{}{}{}",
        verb.replacen("{n}", &ok.to_string(), 1),
        if hung > 0 { tr(", {n} attachments").replacen("{n}", &hung.to_string(), 1) } else { String::new() },
        if skipped + bad > 0 { tr(", {n} skipped or failed (see log)").replacen("{n}", &(skipped + bad).to_string(), 1) } else { String::new() },
        if im.over > 0 { tr(", {n} over the {max} limit").replacen("{n}", &im.over.to_string(), 1).replacen("{max}", &director_xml::MAX_PLACEMENTS.to_string(), 1) } else { String::new() }
    )
}

// ---------------------------------------------------------------- prop catalog, placing, presets

/// One prop of director-catalog.tsv (a data file built outside the repository, like names.txt):
/// `category<TAB>hash<TAB>name<TAB>label[<TAB>uses]`.
#[derive(Clone, Debug, PartialEq)]
struct CatProp {
    cat: String,
    hash: u64,
    name: String,
    label: String,
}

static CATALOG: Mutex<Option<Vec<CatProp>>> = Mutex::new(None);
/// (category, prop within it)
static CAT_AT: Mutex<(usize, usize)> = Mutex::new((0, 0));
/// Placing distances in front of you, metres.
const DISTS: [f32; 6] = [1.0, 2.0, 3.0, 5.0, 8.0, 12.0];
static DIST_AT: AtomicUsize = AtomicUsize::new(1);
/// Degrees per press of "Turn selected".
const TURNS: [f32; 4] = [5.0, 15.0, 45.0, 90.0];
static TURN_AT: AtomicUsize = AtomicUsize::new(1);
/// Presets that ship with the data (director-preset-<name>.xml).
const STARTER_PRESETS: [&str; 3] = ["beach-party", "outdoor-gym", "picnic"];
static PRESETS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PRESET_AT: AtomicUsize = AtomicUsize::new(0);

fn parse_catalog(text: &str) -> Vec<CatProp> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let w: Vec<&str> = l.split('\t').map(str::trim).collect();
            let (cat, hash, name) = (*w.first()?, *w.get(1)?, *w.get(2)?);
            let hash = u64::from_str_radix(hash.trim_start_matches("0x"), 16).ok()?;
            if cat.is_empty() || name.is_empty() {
                return None;
            }
            let label = w.get(3).filter(|s| !s.is_empty()).unwrap_or(&name).to_string();
            Some(CatProp { cat: cat.to_string(), hash, name: name.to_string(), label })
        })
        .collect()
}

fn cat_list() -> Vec<CatProp> {
    let mut c = CATALOG.lock().unwrap();
    if c.is_none() {
        let v = parse_catalog(&crate::props::data_text("director-catalog.tsv").unwrap_or_default());
        log!("director: catalog {} props", v.len());
        *c = Some(v);
    }
    c.clone().unwrap_or_default()
}

/// Category names in file order.
fn categories(list: &[CatProp]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in list {
        if !v.contains(&p.cat) {
            v.push(p.cat.clone());
        }
    }
    v
}

fn in_category<'a>(list: &'a [CatProp], cat: &str) -> Vec<&'a CatProp> {
    list.iter().filter(|p| p.cat == cat).collect()
}

/// The picked category and prop (None: no catalog file).
fn cat_pick() -> Option<(String, usize, Option<CatProp>)> {
    let list = cat_list();
    let cats = categories(&list);
    let (c, k) = *CAT_AT.lock().unwrap();
    let cat = cats.get(c % cats.len().max(1))?.clone();
    let props = in_category(&list, &cat);
    let n = props.len();
    Some((cat, n, props.get(k % n.max(1)).map(|p| (*p).clone())))
}

/// A catalog prop by name, label or hash text.
fn cat_find(name: &str) -> Option<CatProp> {
    let h = u64::from_str_radix(name.trim_start_matches("0x"), 16).ok().filter(|_| name.len() >= 8);
    let want = name.replace('_', " ");
    cat_list().into_iter().find(|p| Some(p.hash) == h || p.name.eq_ignore_ascii_case(name) || p.label.eq_ignore_ascii_case(&want))
}

fn dist() -> f32 {
    DISTS[DIST_AT.load(Ordering::Relaxed) % DISTS.len()]
}

/// Your position and heading (degrees; the yaw an item facing the way you face has).
fn my_frame(g: &Game) -> Option<([f32; 3], f32)> {
    let me = player_ped(g).ok()?;
    let (p, m) = (world_position(me)?, read::<[[f32; 4]; 3]>(me + 0x40)?);
    Some((p, heading_of([m[1][0], m[1][1]])))
}

/// Heading of a forward vector: forward = (-sin h, cos h), as place_model turns models.
fn heading_of(fwd: [f32; 2]) -> f32 {
    (-fwd[0]).atan2(fwd[1]).to_degrees()
}

/// (x right, y ahead) of someone at `origin` facing `heading` -> world x, y.
fn local_to_world(origin: [f32; 3], heading: f32, x: f32, y: f32) -> [f32; 2] {
    let (s, c) = heading.to_radians().sin_cos();
    // right = (cos, sin), forward = (-sin, cos)
    [origin[0] + c * x - s * y, origin[1] + s * x + c * y]
}

/// World x, y -> (x right, y ahead) of someone at `origin` facing `heading`.
fn world_to_local(origin: [f32; 3], heading: f32, p: [f32; 2]) -> [f32; 2] {
    let (s, c) = heading.to_radians().sin_cos();
    let d = [p[0] - origin[0], p[1] - origin[1]];
    [c * d[0] + s * d[1], -s * d[0] + c * d[1]]
}

/// Origin height of `kind` / `hash` standing on ground at `gz` (people stand, models sit on their bottom).
fn standing_z(g: &Game, kind: Kind, hash: u64, gz: f32) -> f32 {
    match kind {
        Kind::Ped => gz + 1.0,
        _ => {
            let bottom = crate::spawn::model_by_hash(g, hash).and_then(|m| crate::spawn::model_info(g, m)).and_then(|mi| read::<f32>(mi + 0x38)).unwrap_or(0.0);
            gz - bottom
        }
    }
}

/// A preset placement (relative to you) -> world: X right, Y ahead, Z above the ground (or on it
/// with `<WorldsmithGround>`), Yaw from your heading. Attachment offsets stay as they are.
fn preset_to_world(g: &Game, p: &mut director_xml::Placement, me: [f32; 3], heading: f32) {
    let [x, y] = local_to_world(me, heading, p.pos[0], p.pos[1]);
    let gz = crate::spawn::ground_z(g, x, y, me[2] + 5.0);
    let z = match (gz, p.ground) {
        (Some(gz), true) => standing_z(g, p.kind, p.model.unwrap_or(0), gz),
        (Some(gz), false) => gz + p.pos[2],
        (None, true) => me[2] - 1.0,
        (None, false) => me[2] - 1.0 + p.pos[2],
    };
    p.pos = [x, y, z];
    p.rot[2] = wrap_deg(p.rot[2] + heading);
}

/// Places a catalog prop `dist()` metres in front of you, on the ground, facing you.
fn place_prop(g: &Game, p: &CatProp) -> String {
    if full() {
        return tr("the scene holds {n} items already").replacen("{n}", &MAX_ITEMS.to_string(), 1);
    }
    let Some((at, yaw)) = ahead(g, dist()) else { return tr("no player").into() };
    match place_model(g, Kind::Prop, &p.name, p.hash, at, yaw, true) {
        Ok(it) => add(it),
        Err(e) => e,
    }
}

fn place_picked(g: &Game) -> String {
    match cat_pick() {
        Some((_, _, Some(p))) => place_prop(g, &p),
        _ => tr("no director-catalog.tsv (the catalog data file is missing)").into(),
    }
}

/// Moves the selected free item `dist()` metres in front of you, onto the ground, facing you.
fn bring(g: &Game) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    if it.att.is_some() {
        return tr("attached: detach first").into();
    }
    let Some((at, yaw)) = ahead(g, dist()) else { return tr("no player").into() };
    remember("bring", &[it.ent]);
    let rot = [it.rot[0], it.rot[1], yaw];
    if !crate::spawn::teleport(g, it.ent, at) || !set_rot(g, &it, rot) {
        return tr("move failed").into();
    }
    update(it.ent, |i| i.rot = rot);
    let it = Item { rot, ..it };
    match ground_item(g, &it) {
        Ok(_) => {
            let s = STATE.lock().unwrap();
            describe(&s.items, s.sel)
        }
        Err(e) => e,
    }
}

fn preset_dir() -> Option<std::path::PathBuf> {
    crate::log::beside("x").and_then(|p| p.parent().map(std::path::Path::to_path_buf))
}

/// Starter presets, then director-preset-*.xml beside the log (saved ones), without repeats.
fn scan_presets() -> Vec<String> {
    let mut v: Vec<String> = STARTER_PRESETS.iter().map(|s| s.to_string()).collect();
    if let Some(Ok(rd)) = preset_dir().map(std::fs::read_dir) {
        let mut mine: Vec<String> = rd
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_prefix("director-preset-")?.strip_suffix(".xml").map(str::to_string))
            .filter(|n| !v.contains(n))
            .collect();
        mine.sort();
        v.extend(mine);
    }
    *PRESETS.lock().unwrap() = v.clone();
    v
}

fn presets() -> Vec<String> {
    let v = PRESETS.lock().unwrap().clone();
    if v.is_empty() { scan_presets() } else { v }
}

fn preset_pick() -> String {
    let v = presets();
    v[PRESET_AT.load(Ordering::Relaxed) % v.len()].clone()
}

/// director-preset-<name>.xml (name cleaned as for scenes).
fn preset_file(name: &str) -> Option<std::path::PathBuf> {
    file(name).and_then(|p| Some(p.with_file_name(format!("director-preset-{}.xml", p.file_stem()?.to_str()?.strip_prefix("director-")?))))
}

/// The scene as a preset: every placed item relative to you (X right, Y ahead, Z above the ground
/// below it, Yaw from your heading), with outfit and action; attachments as in the XML export.
fn save_preset(g: &Game, name: &str) -> String {
    let Some(path) = preset_file(name) else { return tr("bad name").into() };
    let Some((me, heading)) = my_frame(g) else { return tr("no player").into() };
    let mut ps = placements(g);
    if ps.is_empty() {
        return tr("nothing placed").into();
    }
    for p in &mut ps {
        let gz = crate::spawn::ground_z(g, p.pos[0], p.pos[1], p.pos[2] + 2.0).unwrap_or(me[2] - 1.0);
        let [x, y] = world_to_local(me, heading, [p.pos[0], p.pos[1]]);
        p.pos = [x, y, p.pos[2] - gz];
        p.rot[2] = wrap_deg(p.rot[2] - heading);
    }
    match std::fs::write(&path, director_xml::write_doc(&ps, true)) {
        Ok(()) => {
            scan_presets();
            tr("saved preset {name} ({n} items) to {path}").replacen("{name}", path.file_stem().and_then(|s| s.to_str()).unwrap_or(name), 1).replacen("{n}", &ps.len().to_string(), 1).replacen("{path}", &path.display().to_string(), 1)
        }
        Err(e) => tr("could not save: {e}").replacen("{e}", &e.to_string(), 1),
    }
}

/// Places a preset around you (adds to the scene; Clear first for a fresh one). A file beside the
/// log wins over the shipped starter of the same name.
fn load_preset(g: &Game, name: &str) -> String {
    let Some(path) = preset_file(name) else { return tr("bad name").into() };
    let file_name = path.file_name().and_then(|f| f.to_str()).unwrap_or_default().to_string();
    let text = match std::fs::metadata(&path) {
        Ok(m) if m.len() > director_xml::MAX_BYTES => return tr("{path}: larger than {n} MB").replacen("{path}", &path.display().to_string(), 1).replacen("{n}", &(director_xml::MAX_BYTES >> 20).to_string(), 1),
        Ok(_) => std::fs::read(&path).ok().map(|b| director_xml::decode(&b)),
        Err(_) => crate::props::data_text(&file_name),
    };
    let Some(text) = text else { return tr("no {name}").replacen("{name}", &file_name, 1) };
    import_text(g, &text, &file_name, tr("preset: placed {n} items"))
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
    BURST.store(true, Ordering::Relaxed);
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
    BURST.store(false, Ordering::Relaxed);
}

// ---------------------------------------------------------------- menu

pub fn label(i: usize) -> String {
    let (var, prop, _, pz) = *PICK.lock().unwrap();
    let onoff = |b: bool| if b { tr("on") } else { tr("off") };
    let sel = || selected().map_or(tr("none").to_string(), |it| format!("{} {}", it.kind.word(), it.name));
    match i {
        SPAWN_PERSON => format!("{}: {} ({} {})", tr("Spawn person"), crate::people::model_name(), tr("outfit"), if var == 0 { tr("default").into() } else { var.to_string() }),
        SPAWN_PROP => format!("{}: {}", tr("Spawn prop"), crate::props::list().get(prop % crate::props::list().len().max(1)).map_or("(props.txt)", |p| p.0.as_str())),
        SPAWN_VEHICLE => tr("Spawn the last spawned vehicle model").into(),
        CAPTURE => format!("{}: {}", tr("Place catalog picks in the scene"), onoff(capturing())),
        SELECT => {
            let s = STATE.lock().unwrap();
            format!("{}: {}/{}  {}", tr("Selected"), (s.sel + 1).min(s.items.len()), s.items.len(), drop_then(s, sel))
        }
        NEAREST => tr("Select nearest to the camera").into(),
        MOVE => format!("{}: {}", tr("Move mode (arrows, PgUp/PgDn, Q/E; pad D-pad, LT/RT, LB/RB)"), onoff(MOVING.load(Ordering::Relaxed))),
        STEP => format!("{}: {}", tr("Step"), STEPS[STEP_AT.load(Ordering::Relaxed) % STEPS.len()].0),
        GROUND => tr("Snap to ground").into(),
        FREEZE => format!("{}: {}", tr("Frozen"), selected().map_or("-", |i| onoff(i.frozen))),
        COLLISION => format!("{}: {}", tr("Collision"), selected().map_or("-", |i| onoff(i.collision))),
        DELETE => tr("Delete selected").into(),
        ACT => format!("{}: {}", tr("Action"), crate::actions::names().get(PICK.lock().unwrap().1 % crate::actions::names().len().max(1)).copied().unwrap_or("-")),
        SCENE => format!("{}: {}", tr("Scene"), scene_names().get(PICK.lock().unwrap().2 % scene_names().len().max(1)).copied().unwrap_or("-")),
        POSE => format!("{}: {}", tr("Pose"), pose_names().get(pz % pose_names().len().max(1)).copied().unwrap_or("-")),
        STOP => tr("Stop the selected person's action").into(),
        CAMERA => format!("{}: {}", tr("Free camera"), onoff(crate::toggles::is_on(crate::toggles::NAMES.iter().position(|n| n.eq_ignore_ascii_case("Free camera")).unwrap_or(35)))),
        SAVE => tr("Save scene (director-quick.txt)").into(),
        LOAD => tr("Load scene (director-quick.txt)").into(),
        CLEAR => tr("Clear the scene").into(),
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
        DUPLICATE => tr("Duplicate selected").into(),
        ARRANGE => format!("{}: {}", tr("Arrange the marked group"), shape_label(SHAPES[SHAPE_AT.load(Ordering::Relaxed) % SHAPES.len()])),
        FACE => format!("{}: {}", tr("Turn to face"), face_label(FACE_AT.load(Ordering::Relaxed))),
        WALK => {
            let cur = selected().ok().filter(|i| i.kind == Kind::Ped).map(|i| i.walk);
            let now = cur.map_or(String::new(), |k| format!(" ({}: {})", tr("now"), crate::walk::label_of(k)));
            format!("{}: {}{now}", tr("Walk style"), crate::walk::label_of(WALK_AT.load(Ordering::Relaxed) % crate::walk::COUNT))
        }
        UNDO => format!("{} ({})", tr("Undo the last move"), undo_count()),
        SELECT_TYPE => format!("{}: {}", tr("Select next of type"), kind_label(kind_pick())),
        MARK_TYPE => {
            let k = kind_pick();
            let s = STATE.lock().unwrap();
            let (n, m) = s.items.iter().filter(|i| i.kind == k).fold((0, 0), |(n, m), i| (n + 1, m + usize::from(i.marked)));
            format!("{}: {} ({m}/{n} {})", tr("Mark every item of type"), kind_label(k), tr("marked"))
        }
        CAT_GROUP => match cat_pick() {
            Some((c, n, _)) => format!("{}: {} ({n})", tr("Prop category"), tr_cat(&c)),
            None => format!("{}: -", tr("Prop category")),
        },
        CAT_PROP => match cat_pick() {
            Some((_, n, Some(p))) => format!("{} ({}/{n}): {}", tr("Place prop"), CAT_AT.lock().unwrap().1 % n.max(1) + 1, p.label),
            _ => format!("{}: -", tr("Place prop")),
        },
        PLACE_DIST => format!("{}: {} m", tr("Place distance in front of you"), dist()),
        BRING => tr("Bring selected in front of you (on the ground)").into(),
        TURN => format!("{}: {}\u{b0}", tr("Turn selected by"), TURNS[TURN_AT.load(Ordering::Relaxed) % TURNS.len()]),
        PRESET => format!("{}: {}", tr("Place scene preset"), preset_pick()),
        PRESET_SAVE => tr("Save the scene as a preset (director-preset-mine.xml)").into(),
        _ => String::new(),
    }
}

/// Catalog category names (the data file's) through tr when known.
fn tr_cat(c: &str) -> &str {
    match c {
        "Beach" => tr("Beach"),
        "Party" => tr("Party"),
        "Gym" => tr("Gym"),
        "Furniture" => tr("Furniture"),
        "Vehicles and garage" => tr("Vehicles and garage"),
        "Signs and barriers" => tr("Signs and barriers"),
        "Food and drink" => tr("Food and drink"),
        "Boxes and clutter" => tr("Boxes and clutter"),
        "Sport and games" => tr("Sport and games"),
        _ => c,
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
        SPAWN_PERSON => tr("Places the person picked in People (Left / Right: outfit variant)"),
        SPAWN_PROP => tr("Places a prop of props.txt (Left / Right: which)"),
        SPAWN_VEHICLE => tr("Places another of the last vehicle model you spawned"),
        CAPTURE => tr("On: picking a prop, building, vehicle or person in the catalogs places it in the scene"),
        SELECT => tr("Left / Right: previous / next placed item"),
        MOVE => tr("Menu closed: arrows / D-pad move X / Y, PgUp / PgDn or RT / LT height, Q / E or LB / RB rotate"),
        STEP => tr("1 cm / 1 degree, 10 cm / 15 degrees, 1 m / 15 degrees"),
        ACT => tr("Left / Right: which action; Enter plays it on the selected person"),
        POSE => tr("Left / Right: which held pose (moves.rs); Enter starts it on the selected person"),
        SCENE => tr("Left / Right: which scene; it casts the people nearest you, so stand by the selected person"),
        SAVE | LOAD => "mods\\worldsmith\\director-quick.txt; devcmd dir save / load <name> for others",
        ATTACH => tr("Left / Right: attach to the item selected before, the nearest placed item, or you; Enter attaches. Move mode then moves the offset"),
        BONE => tr("Left / Right: which bone when the target is a person (root for props and vehicles); Enter attaches"),
        DETACH => tr("Lets the selected item go where it hangs"),
        MARK => tr("Marked items move and turn together about their centre"),
        GROUP => tr("On: move mode keys move and turn the marked items (Q / E turns them about their centre)"),
        UNMARK => tr("Clears every mark"),
        EXPORT => tr("Writes props, people, vehicles, positions, rotations, frozen and attachments as Menyoo SpoonerPlacements; devcmd dir export <name> for other names"),
        IMPORT => tr("Places a Menyoo SpoonerPlacements file (up to 500 placements, as many as the scene holds); unknown models are skipped and logged"),
        DUPLICATE => tr("Places a copy to its right: same model, outfit, rotation, frozen, collision, action or pose"),
        ARRANGE => tr("Left / Right: line, circle facing in, circle facing out, pairs facing each other or half circle facing ahead; Enter lays out the marked free items about their centre"),
        FACE => tr("Left / Right: the camera, you or the item selected before; Enter turns the selected item (the marked group when move mode moves the group)"),
        WALK => tr("Left / Right: walk style; Enter gives it to the selected person (the marked people when move mode moves the group). Saved with the scene"),
        SELECT_TYPE => tr("Left / Right: people, props or vehicles; Enter selects the next placed item of that type"),
        MARK_TYPE => tr("Left / Right: people, props or vehicles; Enter marks every placed item of that type, or unmarks them when all are marked"),
        UNDO => tr("Puts back the items of the last move, turn, snap to ground, arrange or face (32 steps; one held move mode key is one step)"),
        CAT_GROUP => tr("Left / Right: which group of props (beach, party, gym, furniture, ...)"),
        CAT_PROP => tr("Left / Right: which prop; Enter places it in front of you on the ground, facing you"),
        PLACE_DIST => tr("Left / Right: how far in front of you props are placed and items are brought"),
        BRING => tr("Moves the selected item to the place distance in front of you, onto the ground, facing you"),
        TURN => tr("Left / Right: step size; Enter turns the selected item by it (undo puts it back)"),
        PRESET => tr("Left / Right: which preset; Enter places it around you, added to the scene (Clear first for a fresh one)"),
        PRESET_SAVE => tr("Saves every placed item relative to you, with outfits and actions; devcmd dir preset save <name> for other names"),
        _ => tr("Director: build and frame a scene"),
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
        ARRANGE => Some((Some(SHAPE_AT.load(Ordering::Relaxed) % SHAPES.len()), SHAPES.len())),
        FACE => Some((Some(FACE_AT.load(Ordering::Relaxed) % FACE_TARGETS.len()), FACE_TARGETS.len())),
        WALK => Some((Some(WALK_AT.load(Ordering::Relaxed) % crate::walk::COUNT), crate::walk::COUNT)),
        SELECT_TYPE | MARK_TYPE => Some((Some(KIND_AT.load(Ordering::Relaxed) % KINDS.len()), KINDS.len())),
        CAT_GROUP => {
            let n = categories(&cat_list()).len().max(1);
            Some((Some(CAT_AT.lock().unwrap().0 % n), n))
        }
        CAT_PROP => {
            let n = cat_pick().map_or(1, |c| c.1.max(1));
            Some((Some(CAT_AT.lock().unwrap().1 % n), n))
        }
        PLACE_DIST => Some((Some(DIST_AT.load(Ordering::Relaxed) % DISTS.len()), DISTS.len())),
        TURN => Some((Some(TURN_AT.load(Ordering::Relaxed) % TURNS.len()), TURNS.len())),
        PRESET => {
            let n = presets().len();
            Some((Some(PRESET_AT.load(Ordering::Relaxed) % n), n))
        }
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
        ARRANGE => SHAPE_AT.store(bump(SHAPE_AT.load(Ordering::Relaxed), SHAPES.len()), Ordering::Relaxed),
        FACE => FACE_AT.store(bump(FACE_AT.load(Ordering::Relaxed), FACE_TARGETS.len()), Ordering::Relaxed),
        WALK => WALK_AT.store(bump(WALK_AT.load(Ordering::Relaxed), crate::walk::COUNT), Ordering::Relaxed),
        SELECT_TYPE | MARK_TYPE => KIND_AT.store(bump(KIND_AT.load(Ordering::Relaxed), KINDS.len()), Ordering::Relaxed),
        CAT_GROUP => {
            let n = categories(&cat_list()).len();
            let mut c = CAT_AT.lock().unwrap();
            *c = (bump(c.0, n), 0);
        }
        CAT_PROP => {
            let n = cat_pick().map_or(1, |c| c.1);
            let mut c = CAT_AT.lock().unwrap();
            c.1 = bump(c.1, n);
        }
        PLACE_DIST => DIST_AT.store(bump(DIST_AT.load(Ordering::Relaxed), DISTS.len()), Ordering::Relaxed),
        TURN => TURN_AT.store(bump(TURN_AT.load(Ordering::Relaxed), TURNS.len()), Ordering::Relaxed),
        PRESET => {
            let n = scan_presets().len();
            PRESET_AT.store(bump(PRESET_AT.load(Ordering::Relaxed), n), Ordering::Relaxed);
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
        ACT => crate::actions::names().get(p.1 % crate::actions::names().len().max(1)).map_or(tr("no actions").into(), |n| act(g, n)),
        SCENE => scene_names().get(p.2 % scene_names().len().max(1)).map_or(tr("no scenes").into(), |n| scene(g, n)),
        POSE => pose_names().get(p.3 % pose_names().len().max(1)).map_or(tr("no poses").into(), |n| pose(g, n)),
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
        DUPLICATE => duplicate(g, 1, None),
        ARRANGE => arrange(g, SHAPES[SHAPE_AT.load(Ordering::Relaxed) % SHAPES.len()], None, false),
        FACE => face(g, FACE_TARGETS[FACE_AT.load(Ordering::Relaxed) % FACE_TARGETS.len()], group_active()),
        WALK => walk(g, WALK_AT.load(Ordering::Relaxed), group_active()),
        UNDO => undo(g),
        SELECT_TYPE => select_kind(kind_pick(), 1),
        MARK_TYPE => mark_kind(kind_pick(), None),
        CAT_GROUP | CAT_PROP => place_picked(g),
        PLACE_DIST => slide(PLACE_DIST, true).unwrap_or_default(),
        BRING => bring(g),
        TURN => rotate(g, 2, TURNS[TURN_AT.load(Ordering::Relaxed) % TURNS.len()]),
        PRESET => load_preset(g, &preset_pick()),
        PRESET_SAVE => save_preset(g, "mine"),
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
/// | undo | dup [count] [gap] | arrange line|circle|out [size] [ground] | face <cam|me|prev|centre|n>
/// | group face <cam|me|prev|centre|n>
/// | director5: select <ped|prop|veh> | select next|prev <ped|prop|veh> | mark <ped|prop|veh> [on|off]
/// | list <ped|prop|veh>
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
        ["list", k] if Kind::parse(k).is_some() => {
            let kind = Kind::parse(k).unwrap_or(Kind::Prop);
            let s = STATE.lock().unwrap();
            let v: Vec<String> = (0..s.items.len()).filter(|&i| s.items[i].kind == kind).map(|i| describe(&s.items, i)).collect();
            if v.is_empty() { format!("no {} placed", kind.word()) } else { v.join(" | ") }
        }
        ["select", k] if Kind::parse(k).is_some() => select_kind(Kind::parse(k).unwrap_or(Kind::Prop), 1),
        ["select", d @ ("next" | "prev"), k] => match Kind::parse(k) {
            Some(kind) => select_kind(kind, if *d == "prev" { -1 } else { 1 }),
            None => "dir select next|prev ped|prop|veh".into(),
        },
        ["mark", k, rest @ ..] if Kind::parse(k).is_some() => match rest {
            [] => mark_kind(Kind::parse(k).unwrap_or(Kind::Prop), None),
            [o @ ("on" | "off")] => mark_kind(Kind::parse(k).unwrap_or(Kind::Prop), Some(*o == "on")),
            _ => "dir mark ped|prop|veh [on|off]".into(),
        },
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
            (Some(x), Some(y), Some(z)) => {
                if let Ok(it) = selected()
                    && it.att.is_none()
                {
                    remember("place", &[it.ent]);
                }
                place_at(g, [x, y, z], selected().map_or([0.0; 3], |i| i.rot))
            }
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
        ["undo"] => undo(g),
        ["dup" | "duplicate", rest @ ..] => match rest {
            [] => duplicate(g, 1, None),
            [n] => n.parse().map_or("dir dup [count] [gap]".into(), |n| duplicate(g, n, None)),
            [n, gap] => match (n.parse(), num(gap)) {
                (Ok(n), Some(gap)) => duplicate(g, n, Some(gap)),
                _ => "dir dup [count] [gap]".into(),
            },
            _ => "dir dup [count] [gap]".into(),
        },
        ["arrange", shape, rest @ ..] => {
            let shape = match *shape {
                "line" => Shape::Line,
                "circle" | "ring" | "in" => Shape::Circle,
                "out" => Shape::Out,
                "pairs" | "pair" => Shape::Pairs,
                "arc" | "half" => Shape::Arc,
                _ => return "dir arrange line|circle|out|pairs|arc [size] [ground]".into(),
            };
            let ground = rest.contains(&"ground");
            let size = rest.iter().find_map(|s| num(s));
            arrange(g, shape, size, ground)
        }
        ["cat"] => {
            let list = cat_list();
            let v: Vec<String> = categories(&list).iter().enumerate().map(|(k, c)| format!("{} {c} ({})", k + 1, in_category(&list, c).len())).collect();
            if v.is_empty() { "no director-catalog.tsv".into() } else { v.join(" | ") }
        }
        ["cat", c @ ..] => {
            let list = cat_list();
            let cats = categories(&list);
            let want = c.join(" ");
            let cat = want.parse::<usize>().ok().and_then(|n| cats.get(n.wrapping_sub(1))).or_else(|| cats.iter().find(|x| x.eq_ignore_ascii_case(&want)));
            match cat {
                Some(cat) => in_category(&list, cat).iter().map(|p| format!("{} = {}", p.label, p.name)).collect::<Vec<_>>().join(" | "),
                None => format!("no category {want}"),
            }
        }
        ["place", name] => match cat_find(name).or_else(|| lookup(Kind::Prop, name).map(|(n, h)| CatProp { cat: String::new(), hash: h, label: n.clone(), name: n })) {
            Some(p) => place_prop(g, &p),
            None => format!("no prop {name}"),
        },
        ["dist", m] => match num(m) {
            Some(m) => {
                let k = DISTS.iter().enumerate().min_by(|a, b| (a.1 - m).abs().total_cmp(&(b.1 - m).abs())).map_or(1, |x| x.0);
                DIST_AT.store(k, Ordering::Relaxed);
                label(PLACE_DIST)
            }
            None => "dir dist <metres>".into(),
        },
        ["bring"] => bring(g),
        ["turn", d] => num(d).map_or("bad degrees".into(), |d| rotate(g, 2, d)),
        ["preset"] | ["preset", "list"] => scan_presets().join(" | "),
        ["preset", "save", n] => save_preset(g, n),
        ["preset", "load", n] | ["preset", n] => load_preset(g, n),
        ["face", t] => face(g, t, false),
        ["walk"] => format!("dir walk <style> | dir group walk <style>; styles: {}", (0..crate::walk::COUNT).map(crate::walk::key).collect::<Vec<_>>().join(" ")),
        ["walk", st] | ["group", "walk", st] => match crate::walk::parse_key(st) {
            Some(k) => walk(g, k, w[0] == "group"),
            None => format!("no walk style {st} (dir walk lists them)"),
        },
        ["group", "face", t] => face(g, t, true),
        ["group", o @ ("on" | "off")] => {
            GROUP_MOVE.store(*o == "on", Ordering::Relaxed);
            label(GROUP)
        }
        _ => "dir: spawn ped|prop|veh, list, select, move, to, rot, step, ground, freeze, collision, delete, act, scene, pose, stop, cam, moving, save, load, export, import, clear, attach, detach, offset, mark, group, undo, dup, arrange, face, cat, place, dist, bring, turn, preset".into(),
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
    fn catalog_parses_and_groups() {
        let text = "# header
Beach	00000000000000aa	p_chair	deck chair	3
Gym	0xbb	p_bench	
Beach	zz	bad	x
Beach	00000000000000cc	p_cool	cooler
	ff	nocat
";
        let v = parse_catalog(text);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], CatProp { cat: "Beach".into(), hash: 0xaa, name: "p_chair".into(), label: "deck chair".into() });
        assert_eq!(v[1].label, "p_bench", "no label: the name");
        assert_eq!(categories(&v), vec!["Beach".to_string(), "Gym".to_string()]);
        assert_eq!(in_category(&v, "Beach").iter().map(|p| p.hash).collect::<Vec<_>>(), vec![0xaa, 0xcc]);
    }

    #[test]
    fn preset_frame_round_trip() {
        // facing north (heading 0): right is +x, ahead is +y
        assert_eq!(heading_of([0.0, 1.0]), 0.0);
        let o = [10.0, 20.0, 5.0];
        let w = local_to_world(o, 0.0, 2.0, 3.0);
        assert!((w[0] - 12.0).abs() < 1e-4 && (w[1] - 23.0).abs() < 1e-4);
        // heading 90: forward = (-1, 0), so 3 m ahead is -x and right is +y
        assert!((heading_of([-1.0, 0.0]) - 90.0).abs() < 1e-3);
        let w = local_to_world(o, 90.0, 2.0, 3.0);
        assert!((w[0] - 7.0).abs() < 1e-4 && (w[1] - 22.0).abs() < 1e-4, "{w:?}");
        for h in [-170.0, -45.0, 0.0, 33.0, 135.0] {
            let w = local_to_world(o, h, -1.5, 4.25);
            let l = world_to_local(o, h, w);
            assert!((l[0] + 1.5).abs() < 1e-3 && (l[1] - 4.25).abs() < 1e-3, "{h}: {l:?}");
        }
    }

    #[test]
    fn preset_xml_keeps_extensions() {
        let ps = vec![director_xml::Placement {
            kind: Kind::Ped,
            model: Some(0x1234),
            hash_name: "someone".into(),
            handle: "1".into(),
            pos: [1.0, 2.0, 1.0],
            rot: [0.0, 0.0, 90.0],
            frozen: false,
            attach: None,
            variant: 2,
            task: "act:dance".into(),
            ground: true,
            walk: String::new(),
        }];
        let im = director_xml::read_placements(&director_xml::write_doc(&ps, true)).unwrap();
        assert!(im.preset);
        assert_eq!(im.placements, ps);
        assert!(!director_xml::read_placements(&director_xml::write_placements(&ps)).unwrap().preset);
        let mut resolve = |_: Kind, n: &str, h: Option<u64>| Some((n.to_string(), h.unwrap_or(0)));
        let (recs, _, skipped, _) = import_recs(&im, &mut resolve);
        assert_eq!((recs[0].variant, recs[0].task.as_str(), skipped), (2, "act:dance", 0));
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
    fn director7_walk_styles_round_trip_in_xml_and_presets() {
        let ped = |h: &str, walk: &str| director_xml::Placement {
            kind: Kind::Ped,
            model: Some(0x1234),
            hash_name: "someone".into(),
            handle: h.into(),
            pos: [1.0, 2.0, 1.0],
            rot: [0.0; 3],
            frozen: false,
            attach: None,
            variant: 0,
            task: String::new(),
            ground: false,
            walk: walk.into(),
        };
        let injured = crate::walk::parse_key("injured").unwrap();
        let drunk = crate::walk::parse_key("drunk").unwrap();
        let mut prop = ped("3", "drunk");
        prop.kind = Kind::Prop;
        let ps = vec![ped("1", crate::walk::key(injured)), ped("2", ""), prop, ped("4", "drunk"), ped("5", "no_such_style")];
        for preset in [false, true] {
            let xml = director_xml::write_doc(&ps, preset);
            assert_eq!(xml.matches("<WorldsmithWalk>").count(), 4, "{xml}");
            let im = director_xml::read_placements(&xml).unwrap();
            assert_eq!((im.preset, &im.placements), (preset, &ps));
            let mut resolve = |_: Kind, n: &str, h: Option<u64>| Some((n.to_string(), h.unwrap_or(0)));
            let (recs, _, skipped, walks) = import_recs(&im, &mut resolve);
            // props and unknown words carry nothing; record numbers count every placed item
            assert_eq!((recs.len(), skipped), (5, 0));
            assert_eq!(walks, [(1, injured), (4, drunk)]);
        }
        // older files (no <WorldsmithWalk>) still read, with no walk styles
        let old = director_xml::write_doc(&[ped("1", "")], true);
        assert!(!old.contains("WorldsmithWalk"));
        let im = director_xml::read_placements(&old).unwrap();
        let mut resolve = |_: Kind, n: &str, h: Option<u64>| Some((n.to_string(), h.unwrap_or(0)));
        assert!(import_recs(&im, &mut resolve).3.is_empty());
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
        let (recs, atts, skipped, walks) = import_recs(&im, &mut resolve);
        assert!(walks.is_empty(), "Menyoo files carry no walk styles");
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
    fn scene_numbers_are_finite() {
        let text = "prop 0000000000001000 0 NaN inf -inf 1e39 nan 5 0 1 - cup
attach 1 me - NaN 1 2 inf 0 0
";
        let (recs, atts, bad) = parse_scene(text);
        assert_eq!((recs.len(), atts.len(), bad), (1, 1, 0));
        assert_eq!(recs[0].pos, [0.0; 3]);
        assert_eq!(recs[0].rot, [0.0, 0.0, 5.0], "1e39 overflows f32 to inf: 0");
        assert_eq!((atts[0].off, atts[0].rot), ([0.0, 1.0, 2.0], [0.0; 3]));
    }

    #[test]
    fn a_reused_slot_is_not_the_placed_item() {
        assert!(same_entity(None, None), "not a placed item: the pool and position checks decide");
        assert!(same_entity(Some(0x5000), Some(0x5000)));
        assert!(!same_entity(Some(0x5000), Some(0x6000)), "another model took the slot");
        assert!(!same_entity(Some(0x5000), None), "model info unreadable");
        let mut v = vec![(0x10, 1), (0x20, 2), (0x30, 3)];
        // 0x20 was deleted (not live any more); 0x10 is placed again with a new model
        note_ident(&mut v, &[0x10, 0x30], 0x10, Some(9));
        assert_eq!(v, [(0x30, 3), (0x10, 9)]);
        note_ident(&mut v, &[0x10, 0x30], 0x40, None);
        assert_eq!(v, [(0x30, 3), (0x10, 9)], "no model info: nothing recorded");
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
            walk: 0,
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
    fn face_and_duplicate_math() {
        let fwd = |y: f32| [-y.to_radians().sin(), y.to_radians().cos(), 0.0];
        // yaw_to is the heading whose forward points at the target
        for y in [0.0f32, 30.0, 90.0, -135.0, 179.0] {
            let t = fwd(y);
            let got = yaw_to([0.0; 3], [t[0] * 5.0, t[1] * 5.0, 3.0]).unwrap();
            assert!((wrap_deg(got - y)).abs() < 1e-3, "{y} -> {got}");
        }
        assert_eq!(yaw_to([1.0, 1.0, 0.0], [1.0, 1.0, 9.0]), None, "straight above: no heading");
        // copies go to the right: facing north (0) that is east (+x), facing west (90) north
        assert!(close(dup_offset(0.0, 1, 1.0), [1.0, 0.0, 0.0]));
        assert!(close(dup_offset(90.0, 2, 1.5), [0.0, 3.0, 0.0]));
        // right is forward turned 90 degrees clockwise
        assert!(close(dup_offset(37.0, 1, 1.0), fwd(37.0 - 90.0)));
    }

    fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    #[test]
    fn arrange_line() {
        // three items scattered about (10, 0), heading 0: the line runs west -> east across it
        let pts = [[12.0, 1.0, 5.0], [8.0, -1.0, 6.0], [10.0, 3.0, 7.0]];
        let c = centre(&pts).unwrap();
        let out = layout(Shape::Line, &pts, 0.0, None);
        assert_eq!(out.len(), 3);
        // ordered by where they were along the line: #2 west, #3 middle, #1 east; heights kept
        assert!(close(out[1].0, [c[0] - 1.0, c[1], 6.0]));
        assert!(close(out[2].0, [c[0], c[1], 7.0]));
        assert!(close(out[0].0, [c[0] + 1.0, c[1], 5.0]));
        assert!(out.iter().all(|o| o.1 == 0.0));
        // custom gap, turned heading: neighbours 2 m apart, centre kept, all face the heading
        let out = layout(Shape::Line, &pts, 90.0, Some(2.0));
        let mut ps: Vec<[f32; 3]> = out.iter().map(|o| o.0).collect();
        assert!(close([centre(&ps).unwrap()[0], centre(&ps).unwrap()[1], 0.0], [c[0], c[1], 0.0]));
        ps.sort_by(|a, b| a[1].total_cmp(&b[1]));
        assert!((dist(ps[0], ps[1]) - 2.0).abs() < 1e-3 && (dist(ps[1], ps[2]) - 2.0).abs() < 1e-3);
        assert!(ps.iter().all(|p| (p[0] - c[0]).abs() < 1e-3), "heading 90: the line runs north-south");
        assert!(out.iter().all(|o| o.1 == 90.0));
        assert!(layout(Shape::Line, &[], 0.0, None).is_empty());
    }

    #[test]
    fn arrange_circle() {
        let pts: Vec<[f32; 3]> = (0..6).map(|i| [i as f32 * 0.3, (i * i) as f32 * 0.2, i as f32]).collect();
        let c = centre(&pts).unwrap();
        for shape in [Shape::Circle, Shape::Out] {
            let out = layout(shape, &pts, 20.0, Some(3.0));
            for (k, (p, yaw)) in out.iter().enumerate() {
                assert!((dist(*p, c) - 3.0).abs() < 1e-3, "on the ring");
                assert_eq!(p[2], pts[k][2], "height kept");
                let to_c = wrap_deg(yaw_to(*p, c).unwrap());
                let want = if shape == Shape::Circle { to_c } else { wrap_deg(to_c + 180.0) };
                assert!(wrap_deg(yaw - want).abs() < 1e-2, "{shape:?} faces {want}, got {yaw}");
            }
            // evenly spaced: 6 on a ring of 3 m are 3 m apart (hexagon)
            let mut by_angle: Vec<f32> = out.iter().map(|o| yaw_to(c, o.0).unwrap().rem_euclid(360.0)).collect();
            by_angle.sort_by(f32::total_cmp);
            for w in by_angle.windows(2) {
                assert!((w[1] - w[0] - 60.0).abs() < 1e-2);
            }
        }
        // default radius grows with the count, never under 1.5 m
        assert_eq!(ring_radius(2), 1.5);
        assert!(ring_radius(30) > 5.0);
        let out = layout(Shape::Circle, &pts[..2], 0.0, None);
        assert!((dist(out[0].0, centre(&pts[..2]).unwrap()) - 1.5).abs() < 1e-3);
    }

    #[test]
    fn arrange_keeps_ring_order() {
        // four items already around a centre: each goes to the slot nearest it (no one crosses)
        let fwd = |y: f32, r: f32| [-y.to_radians().sin() * r, y.to_radians().cos() * r, 0.0];
        let pts = [fwd(100.0, 2.0), fwd(5.0, 2.0), fwd(-80.0, 2.0), fwd(190.0, 2.0)];
        let c = centre(&pts).unwrap();
        let out = layout(Shape::Circle, &pts, 0.0, Some(2.0));
        let slot = |p: [f32; 3]| wrap_deg(yaw_to(c, p).unwrap()).round();
        assert_eq!(out.iter().map(|o| slot(o.0)).collect::<Vec<_>>(), [90.0, 0.0, -90.0, 180.0]);
    }

    #[test]
    fn undo_stack_steps_merge_and_forget() {
        let t0 = std::time::Instant::now();
        let ms = |n: u64| t0 + std::time::Duration::from_millis(n);
        let snap = |ent: u64, x: f32| Snap { ent, pos: [x, 0.0, 0.0], rot: [0.0; 3], att: None };
        let mut u = UndoStack { v: Vec::new() };
        u.push("move", Vec::new(), t0, false);
        assert!(u.v.is_empty(), "nothing recorded: no step");
        // devcmd moves are a step each, even quickly one after another
        u.push("move", vec![snap(1, 0.0)], t0, false);
        u.push("move", vec![snap(1, 1.0)], ms(10), false);
        assert_eq!(u.v.len(), 2);
        // move mode: a held key folds into one step that keeps the first position
        u.push("move", vec![snap(1, 2.0)], ms(20), true);
        u.push("move", vec![snap(1, 2.1)], ms(100), true);
        u.push("move", vec![snap(1, 2.2)], ms(900), true);
        u.push("move", vec![snap(1, 2.3)], ms(1800), true);
        assert_eq!(u.v.len(), 3);
        assert_eq!(u.v[2].snaps[0].pos[0], 2.0);
        // a pause, another item or another kind of step starts a new one
        u.push("move", vec![snap(1, 3.0)], ms(3000), true);
        u.push("move", vec![snap(2, 0.0)], ms(3010), true);
        u.push("turn", vec![snap(2, 0.0)], ms(3020), true);
        assert_eq!(u.v.len(), 6);
        // deleting item 2 drops it from every step; steps left empty go
        u.push("group move", vec![snap(1, 4.0), snap(2, 4.0)], ms(4000), false);
        u.forget(2);
        assert_eq!(u.v.len(), 5);
        assert_eq!(u.v[4].snaps, vec![snap(1, 4.0)]);
        assert_eq!(u.pop().unwrap().what, "group move");
        assert_eq!(u.pop().unwrap().snaps[0].pos[0], 3.0);
        // capped: the oldest steps fall off
        for k in 0..(UNDO_MAX + 5) {
            u.push("turn", vec![snap(9, k as f32)], ms(10_000), false);
        }
        assert_eq!(u.v.len(), UNDO_MAX);
        assert_eq!(u.v[0].snaps[0].pos[0], 5.0);
        assert_eq!(u.v.last().unwrap().snaps[0].pos[0], (UNDO_MAX + 4) as f32);
    }

    #[test]
    fn menu_ids_are_unique_and_in_range() {
        let mut v = ITEMS.to_vec();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), END - BASE);
        assert!(v.iter().all(|&i| (BASE..END).contains(&i)));
    }

    #[test]
    fn director5_next_of_kind() {
        use Kind::{Ped as P, Prop as O, Vehicle as V};
        let k = [P, O, P, V, O, P];
        // forward from #1 (index 0): the next person is index 2, then 5, then wraps to 0
        assert_eq!(next_of_kind(&k, 0, P, 1), Some(2));
        assert_eq!(next_of_kind(&k, 2, P, 1), Some(5));
        assert_eq!(next_of_kind(&k, 5, P, 1), Some(0));
        // backward
        assert_eq!(next_of_kind(&k, 0, P, -1), Some(5));
        assert_eq!(next_of_kind(&k, 5, O, -1), Some(4));
        assert_eq!(next_of_kind(&k, 1, O, -1), Some(4));
        // a lone match is found from anywhere and stays selected from itself
        assert_eq!(next_of_kind(&k, 0, V, 1), Some(3));
        assert_eq!(next_of_kind(&k, 3, V, 1), Some(3));
        assert_eq!(next_of_kind(&k, 3, V, -1), Some(3));
        // none of that kind, nothing placed, a stale selection past the end
        assert_eq!(next_of_kind(&[P, O], 0, V, 1), None);
        assert_eq!(next_of_kind(&[], 0, P, 1), None);
        assert_eq!(next_of_kind(&k, 99, P, 1), Some(0));
        // a zero step still moves forward
        assert_eq!(next_of_kind(&k, 0, P, 0), Some(2));
    }

    #[test]
    fn director5_mark_by_kind_toggles() {
        use Kind::{Ped as P, Prop as O, Vehicle as V};
        assert_eq!(kind_mark_target(&[(P, false), (O, true), (P, true)], P), Some(true));
        assert_eq!(kind_mark_target(&[(P, true), (O, false), (P, true)], P), Some(false));
        assert_eq!(kind_mark_target(&[(P, true), (O, false)], O), Some(true));
        assert_eq!(kind_mark_target(&[(P, true)], V), None);
        assert_eq!(kind_mark_target(&[], P), None);
        // the rows cycle people, props, vehicles; the ids are new and inside Director's range
        assert_eq!(KINDS, [P, O, V]);
        assert!(ITEMS.contains(&SELECT_TYPE) && ITEMS.contains(&MARK_TYPE));
        for (i, a) in ITEMS.iter().enumerate() {
            assert!((BASE..END).contains(a) && !ITEMS[..i].contains(a), "{a}");
        }
        assert_eq!(ITEMS.len(), END - BASE);
    }

    #[test]
    fn director6_pairs_face_each_other() {
        let d = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[1] - b[1]);
        for heading in [0.0f32, 90.0, -37.0] {
            // 4 people scattered: 2 rows of 2, partners 1.2 m apart and facing each other
            let pts = [[0.3, -1.0, 5.0], [-0.4, -0.9, 5.0], [0.2, 1.1, 6.0], [-0.6, 0.8, 6.0]];
            let out = layout(Shape::Pairs, &pts, heading, None);
            assert_eq!(out.len(), 4);
            for (i, (p, _)) in out.iter().enumerate() {
                assert_eq!(p[2], pts[i][2], "height kept");
            }
            for (i, (p, y)) in out.iter().enumerate() {
                // exactly one partner PAIR_GAP away, and both look at each other
                let partner: Vec<usize> = (0..4).filter(|&j| j != i && (d(*p, out[j].0) - PAIR_GAP).abs() < 1e-3).collect();
                assert_eq!(partner.len(), 1, "heading {heading}: {out:?}");
                let q = out[partner[0]].0;
                let to = yaw_to(*p, q).unwrap();
                assert!(wrap_deg(to - y).abs() < 1e-2, "heading {heading}: {i} faces {y}, partner at {to}");
            }
            // no two people on the same spot
            for i in 0..4 {
                for j in 0..i {
                    assert!(d(out[i].0, out[j].0) > 0.9);
                }
            }
        }
        // two people: face to face about their centre
        let out = layout(Shape::Pairs, &[[0.0, 0.0, 0.0], [0.0, 3.0, 0.0]], 0.0, Some(2.0));
        assert!(close(out[0].0, [0.0, 0.5, 0.0]) && close(out[1].0, [0.0, 2.5, 0.0]), "{out:?}");
        assert!(wrap_deg(out[0].1).abs() < 1e-3 && (wrap_deg(out[1].1).abs() - 180.0).abs() < 1e-3);
        // odd count: everyone placed, finite
        let out = layout(Shape::Pairs, &[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], 0.0, None);
        assert!(out.iter().all(|(p, y)| p.iter().all(|x| x.is_finite()) && y.is_finite()));
    }

    #[test]
    fn director6_arc_faces_the_focus() {
        for (n, heading) in [(2usize, 0.0f32), (5, 90.0), (8, -120.0)] {
            let pts: Vec<[f32; 3]> = (0..n).map(|i| [i as f32 * 0.7, (i % 3) as f32, 1.0]).collect();
            let c = centre(&pts).unwrap();
            let r = arc_radius(n);
            let (s, k) = heading.to_radians().sin_cos();
            let focus = [c[0] - s * r, c[1] + k * r, 1.0];
            let out = layout(Shape::Arc, &pts, heading, None);
            for (p, y) in &out {
                assert!(((p[0] - focus[0]).hypot(p[1] - focus[1]) - r).abs() < 1e-3, "on the ring");
                assert!(wrap_deg(yaw_to(*p, focus).unwrap() - y).abs() < 1e-2, "faces the focus");
                // everyone stands behind the focus (no one past it)
                let ahead = -(p[0] - focus[0]) * s + (p[1] - focus[1]) * k;
                assert!(ahead <= 1e-3, "{n} {heading}: {ahead}");
            }
            for i in 0..n {
                for j in 0..i {
                    assert!((out[i].0[0] - out[j].0[0]).hypot(out[i].0[1] - out[j].0[1]) > 1.0, "neighbours apart");
                }
            }
        }
        assert_eq!(arc_radius(1), 2.0);
        assert!(layout(Shape::Arc, &[[0.0; 3]], 0.0, None)[0].1.is_finite());
    }

    #[test]
    fn director6_walk_lines_round_trip() {
        let walks = [(1usize, 6usize), (3, 15), (2, 0), (0, 5)];
        let text = format_walks(&walks);
        assert_eq!(text, "walk 1 injured
walk 3 tired
");
        assert_eq!(parse_walks(&text), [(1, 6), (3, 15)]);
        // walk lines do not disturb the item / attach reader, and old files have none
        let old = "ped 0000000000000001 0 1 2 3 0 0 0 0 1 - A
prop 0000000000000002 0 1 2 3 0 0 0 0 1 - B
";
        let (recs, atts, bad) = parse_scene(&format!("{old}walk 1 drunk
walk 9 moonwalk
walk x tired
"));
        assert_eq!((recs.len(), atts.len(), bad), (2, 0, 0));
        assert_eq!(parse_walks(&format!("{old}walk 1 drunk
walk 9 moonwalk
walk 0 tired
walk 2
")), [(1, 5)]);
        assert!(parse_walks(old).is_empty());
        assert!(SHAPES.contains(&Shape::Pairs) && SHAPES.contains(&Shape::Arc));
        assert!(ITEMS.contains(&WALK));
    }
}
