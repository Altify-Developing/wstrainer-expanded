// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Director: build a scene like GTA V's Director Mode / Menyoo's object spooner. Place people,
//! props, buildings and vehicles, select one, move and rotate it in fine steps, freeze it, give
//! people actions, scenes or poses, frame it with the free camera, and save / load the layout
//! to mods\worldsmith\director-<name>.txt.

use crate::game::{player_ped, world_position};
use crate::locate::Game;
use crate::log;
use crate::mem::read;
use crate::scriptthread::{self as st, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
const SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6;
const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const DELETE_ENTITY: u64 = 0x42E6_5B68_B32C_7387;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const GET_GAMEPLAY_CAM_COORD: u64 = 0xF467_A691_A6AC_DFDF;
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
pub const END: usize = BASE + 20;
pub const ITEMS: [usize; 20] = {
    let mut a = [0; 20];
    let mut i = 0;
    while i < 20 {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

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
}

struct State {
    items: Vec<Item>,
    sel: usize,
}

static STATE: Mutex<State> = Mutex::new(State { items: Vec::new(), sel: 0 });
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

fn describe(i: usize, it: &Item) -> String {
    let p = world_position(it.ent).unwrap_or([0.0; 3]);
    format!("#{} {} {} at ({:.2}, {:.2}, {:.2}) yaw {:.0}{}{}", i + 1, it.kind.word(), it.name, p[0], p[1], p[2], it.rot[2], if it.frozen { " frozen" } else { "" }, if it.task.is_empty() { String::new() } else { format!(" [{}]", it.task) })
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
    s.sel = s.items.len() - 1;
    let d = describe(s.sel, &s.items[s.sel]);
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
    Ok(Item { kind: Kind::Ped, name: crate::people::name_of(g, key), hash: key, ent, variant, rot: [0.0, 0.0, yaw], frozen: false, collision: true, task: String::new() })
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
    Ok(Item { kind, name: name.to_string(), hash, ent, variant: 0, rot: [0.0, 0.0, yaw_of(ent)], frozen: false, collision: true, task: String::new() })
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
    s.sel = (s.sel as isize + by).rem_euclid(n) as usize;
    describe(s.sel, &s.items[s.sel])
}

fn select_n(n: usize) -> String {
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    if n == 0 || n > s.items.len() {
        return format!("pick 1..{}", s.items.len());
    }
    s.sel = n - 1;
    describe(s.sel, &s.items[s.sel])
}

fn select_nearest() -> String {
    let cam = st::call(|| native(GET_GAMEPLAY_CAM_COORD, &[]).map(|r| st::to_v3(&r))).flatten();
    let mut s = STATE.lock().unwrap();
    s.items.retain(|i| ent_ok(i.ent));
    let Some(c) = cam else { return "no camera position".into() };
    let best = s.items.iter().enumerate().filter_map(|(k, i)| world_position(i.ent).map(|p| (k, (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)))).min_by(|a, b| a.1.total_cmp(&b.1));
    match best {
        Some((k, _)) => {
            s.sel = k;
            describe(k, &s.items[k])
        }
        None => "nothing placed".into(),
    }
}

// ---------------------------------------------------------------- transforms

fn set_rot(g: &Game, it: &Item, rot: [f32; 3]) -> bool {
    let v = st::v3(rot);
    st::entity_cmd(g.base, it.ent, SET_ENTITY_ROTATION, &[v[0], v[1], 2, 1]).is_some()
}

fn move_by(g: &Game, d: [f32; 3]) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let Some(p) = world_position(it.ent) else { return "the selected item is gone".into() };
    let to = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
    let ok = crate::spawn::teleport(g, it.ent, to);
    if it.frozen || it.kind == Kind::Prop {
        set_rot(g, &it, it.rot);
    }
    if ok { format!("({:.2}, {:.2}, {:.2})", to[0], to[1], to[2]) } else { "move failed".into() }
}

fn rotate(g: &Game, axis: usize, deg: f32) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
    let mut r = it.rot;
    r[axis] = (r[axis] + deg).rem_euclid(360.0);
    if r[axis] > 180.0 {
        r[axis] -= 360.0;
    }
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
    let ok = crate::spawn::teleport(g, it.ent, at) && set_rot(g, &it, rot);
    update(it.ent, |i| i.rot = rot);
    if ok { describe(STATE.lock().unwrap().sel, &it) } else { "place failed".into() }
}

fn to_ground(g: &Game) -> String {
    let it = match selected() {
        Ok(i) => i,
        Err(e) => return e,
    };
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
    let it = {
        let mut s = STATE.lock().unwrap();
        if s.items.is_empty() {
            return "nothing placed".into();
        }
        let k = s.sel.min(s.items.len() - 1);
        let it = s.items.remove(k);
        s.sel = k.saturating_sub(1);
        it
    };
    remove(g, &it);
    format!("deleted {}", it.name)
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
    for it in items.iter().filter(|i| i.kind == Kind::Prop) {
        crate::spawn::release(it.ent);
    }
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

fn save(name: &str) -> String {
    let Some(path) = file(name) else { return "bad name".into() };
    let s = STATE.lock().unwrap();
    let mut out = String::from("# worldsmith director scene: kind hash variant x y z pitch roll yaw frozen collision task name\n");
    let mut n = 0;
    for it in s.items.iter().filter(|i| ent_ok(i.ent)) {
        let Some(p) = world_position(it.ent) else { continue };
        let task = if it.task.is_empty() { "-" } else { &it.task };
        out += &format!("{} {:016x} {} {:.3} {:.3} {:.3} {:.1} {:.1} {:.1} {} {} {} {}\n", it.kind.word(), it.hash, it.variant, p[0], p[1], p[2], it.rot[0], it.rot[1], it.rot[2], u8::from(it.frozen), u8::from(it.collision), task, it.name);
        n += 1;
    }
    match std::fs::write(&path, out) {
        Ok(()) => format!("saved {n} items to {}", path.display()),
        Err(e) => format!("could not save: {e}"),
    }
}

fn load(g: &Game, name: &str) -> String {
    let Some(path) = file(name) else { return "bad name".into() };
    let Ok(text) = std::fs::read_to_string(&path) else { return format!("no {}", path.display()) };
    clear(g);
    let (mut ok, mut bad) = (0, 0);
    for l in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 13 {
            bad += 1;
            continue;
        }
        let num = |k: usize| w[k].parse::<f32>().unwrap_or(0.0);
        let (Some(kind), Ok(hash)) = (Kind::parse(w[0]), u64::from_str_radix(w[1], 16)) else {
            bad += 1;
            continue;
        };
        if full() {
            break;
        }
        let variant = w[2].parse().unwrap_or(0);
        let (at, rot) = ([num(3), num(4), num(5)], [num(6), num(7), num(8)]);
        let name = w[12..].join(" ");
        let r = match kind {
            Kind::Ped => place_ped(g, hash, variant, at, rot[2], false),
            _ => place_model(g, kind, &name, hash, at, rot[2], false),
        };
        match r {
            Ok(it) => {
                add(it);
                place_at(g, at, rot);
                if w[9] == "1" {
                    set_freeze(g, Some(true));
                }
                if w[10] == "0" {
                    set_collision(g, Some(false));
                }
                if w[11] != "-" {
                    run_task(g, w[11]);
                }
                ok += 1;
            }
            Err(e) => {
                log!("director: load {name}: {e}");
                bad += 1;
            }
        }
    }
    format!("loaded {ok} items{}", if bad > 0 { format!(", {bad} failed (see log)") } else { String::new() })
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
    if d != [0.0; 3] {
        move_by(g, d);
    }
    let r = b(6) - b(7);
    if r != 0.0 {
        rotate(g, 2, deg * r);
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
        _ => String::new(),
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
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- devcmd

/// devcmd `dir ...`: spawn ped <key|name> [variant] | spawn prop <name|hash> | spawn veh <name|hash>
/// | list | select <n> | select next|prev|near | move dx dy dz | to x y z | rot deg [pitch|roll]
/// | step <0..2> | ground | freeze [on|off] | collision on|off | delete | act <name> | scene <name>
/// | pose <name> | stop | cam | moving on|off | save <name> | load <name> | clear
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
            s.items.iter().enumerate().map(|(k, i)| describe(k, i)).collect::<Vec<_>>().join(" | ")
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
        ["clear"] => clear(g),
        _ => "dir: spawn ped|prop|veh, list, select, move, to, rot, step, ground, freeze, collision, delete, act, scene, pose, stop, cam, moving, save, load, clear".into(),
    }
}

/// Runs before bodyscale::devcmd: takes devcmd.txt, runs `dir ...` lines here and hands every
/// other line, in order, to bodyscale::devcmd (appended to a fresh devcmd.txt one at a time).
pub fn devcmd_file(g: &Game) {
    let Some(path) = crate::log::beside("devcmd.txt") else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if !text.lines().any(|l| l.trim_start().starts_with("dir ")) {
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
        } else {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let _ = writeln!(f, "{line}");
            }
            crate::bodyscale::devcmd(g);
        }
    }
}
