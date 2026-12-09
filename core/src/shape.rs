// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::{ptr_ok, read, read_bytes};
use crate::values::{self, Num};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

const ENTITY_FROM_ID: u64 = 0x04d9_fa40;
const ENTITY_FROM_ID_BYTES: u64 = u64::from_le_bytes([0x48, 0x83, 0xec, 0x28, 0xe8, 0x17, 0x00, 0x00]);
const SET_FLOAT_PARAM: u64 = 0x04f9_5310;
const SET_FLOAT_PARAM_BYTES: u64 = u64::from_le_bytes([0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]);
const TYPE_X: u64 = 0x0abc_3b18;
const TYPE_A: u64 = 0x099a_9fe8;
const TYPE_STORE: u64 = 0x0a95_df30;
const DOF_TYPE: u32 = 0x2dee_fadd;
const NEVER: u32 = 0x976b_dcab;
const EPS: f32 = 0.0005;
const UNDO_DEPTH: usize = 30;
const UNDO_QUICK_MS: u128 = 2500;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Top,
    Muscle,
    Weight,
    Shape,
    Fixed,
}
use Kind::*;

const CONTROLS: [(u32, u32, &str, Kind); 50] = [
    (0xf9bc_636e, 0x12b6_dd5f, "Breast height", Top),
    (0x377b_0101, 0x48f9_0678, "Breasts", Top),
    (0xf9dc_7b4c, 0xc771_7edf, "Cleavage", Top),
    (0x3ce1_2c84, 0x2c8c_653f, "Penis size", Top),
    (0xda5e_7264, 0, "Belly", Shape),
    (0x5a50_2ae2, 0xccd0_4271, "Butt", Shape),
    (0xa064_c82b, 0x9b89_a2b0, "Chest height", Shape),
    (0xa64a_2b22, 0xee16_a69c, "Hip height", Shape),
    (0x6c83_d62b, 0x5fee_9dbe, "Hip width", Shape),
    (0x85a0_af6b, 0, "Thigh shape", Shape),
    (0x083e_8443, 0x54e5_2e85, "Muscle: back", Muscle),
    (0x860a_629a, 0x561a_14cc, "Muscle: belly", Muscle),
    (0xc0fd_5915, 0x6db5_e9a1, "Muscle: biceps", Muscle),
    (0x2267_feeb, 0xc9a0_21c1, "Muscle: butt", Muscle),
    (0x798a_a11f, 0xe678_1bb4, "Muscle: calves", Muscle),
    (0xf8ca_1901, 0xdba5_f186, "Muscle: chest", Muscle),
    (0x33c4_e1ea, 0xa4b7_8de6, "Muscle: forearms", Muscle),
    (0xfc1a_aed3, 0xd480_a9ee, "Muscle: hips", Muscle),
    (0x3f08_8cd7, 0x0ccc_e700, "Muscle: waist", Muscle),
    (0x97d1_11cf, 0x260c_5efd, "Muscle: neck", Muscle),
    (0xab82_da7b, 0xd986_861d, "Muscle: shoulders", Muscle),
    (0x9e37_dc2e, 0xee5e_fe7c, "Muscle: thighs", Muscle),
    (0xa981_e727, 0x0d3e_1127, "Muscle: triceps", Muscle),
    (0x3765_7a6b, 0x7c25_e2b8, "Muscle: upper arms", Muscle),
    (0x722b_3991, 0xe794_22cf, "Weight: back", Weight),
    (0xefc8_58c0, 0x74a5_940e, "Weight: belly", Weight),
    (0xb65f_7951, 0x1d70_bfc2, "Weight: butt", Weight),
    (0x4c92_b04a, 0xb392_5c52, "Weight: calves", Weight),
    (0xfbc1_8785, 0x4716_4eb7, "Weight: chest", Weight),
    (0x7e5f_130b, 0x49c5_ac98, "Weight: forearms", Weight),
    (0x0978_bf99, 0x596b_89f1, "Weight: hips", Weight),
    (0xb0c8_1e7f, 0x9ffe_c641, "Weight: waist", Weight),
    (0x3346_33c1, 0xefc4_dbff, "Weight: neck", Weight),
    (0x6d82_64ca, 0xfb03_9566, "Weight: shoulders", Weight),
    (0x525a_6395, 0x7636_ca63, "Weight: thighs", Weight),
    (0xc8a4_1369, 0x5a70_29e5, "Weight: upper arms", Weight),
    (0xe8d1_dadd, 0, "Bodybuilder shape", Fixed),
    (0xdfe9_7521, 0, "XXL shape", Fixed),
    (0x045d_00d3, 0x5ffe_7593, "Foot size", Fixed),
    (0x28ad_204e, 0, "Hand size", Fixed),
    (0x9c97_8205, 0, "Head size", Fixed),
    (0x97b3_b8db, 0, "Feet for heels", Fixed),
    (0x8118_c803, 0, "Glasses: out", Fixed),
    (0x1192_d2c0, 0xe2b7_f313, "Glasses: up", Fixed),
    (0x4c88_484c, 0, "Hood: down", Fixed),
    (0x460f_f097, 0, "Mask: down", Fixed),
    (0xb3e7_142f, 0x36c8_00c8, "", Shape),
    (0xa1ae_de2a, 0xd4c0_4c88, "", Shape),
    (0x34b0_b575, 0x4afd_8355, "", Shape),
    (0x8a7d_0c78, 0xb2ef_cb7f, "", Shape),
];

struct Group {
    name: &'static str,
    hint: &'static str,
    parts: &'static [(u32, f32)],
    kind: Kind,
    looks: &'static [(&'static str, f32)],
}

const GROUPS: [Group; 3] = [
    Group {
        name: "Butt, all together",
        hint: "Butt, its size, its muscle, hips and thighs in proportion, so a bigger butt keeps a body under it",
        parts: &[(0x5a50_2ae2, 1.0), (0xb65f_7951, 1.0), (0x0978_bf99, 0.5), (0x525a_6395, 0.4), (0x2267_feeb, 0.25)],
        kind: Shape,
        looks: &[("Small", -0.5), ("The game's own", 0.0), ("Fuller", 0.35), ("Big", 0.8), ("Very big", 1.4), ("Huge", 2.0)],
    },
    Group {
        name: "Muscle (workouts)",
        hint: "Every muscle together: how trained the body looks. The game's own bodies stay within 0 to 1",
        parts: &[],
        kind: Muscle,
        looks: &[("None", -1.0), ("The game's own", 0.0), ("Toned", 0.2), ("Athletic", 0.45), ("Buff", 0.7), ("Very buff", 1.0), ("Bodybuilder", 1.5)],
    },
    Group {
        name: "Weight (eating)",
        hint: "Every weight region together, most on butt, hips, thighs and belly. Heavy and up go past anything eating gives",
        parts: &[
            (0xb65f_7951, 1.0),
            (0x0978_bf99, 1.0),
            (0x525a_6395, 1.0),
            (0xefc8_58c0, 0.7),
            (0x4c92_b04a, 0.45),
            (0xb0c8_1e7f, 0.45),
            (0xc8a4_1369, 0.4),
            (0x7e5f_130b, 0.35),
            (0x6d82_64ca, 0.35),
            (0x3346_33c1, 0.35),
            (0x722b_3991, 0.3),
            (0xfbc1_8785, 0.25),
        ],
        kind: Weight,
        looks: &[("Thin", -0.5), ("Slim", -0.25), ("The game's own", 0.0), ("Soft", 0.25), ("Chubby", 0.5), ("Heavy", 0.85), ("Very heavy", 1.3), ("Huge", 2.0), ("Enormous", 3.0)],
    },
];

struct Part {
    plus: u32,
    minus: u32,
    ctl: Option<usize>,
    game: f32,
    value: f32,
    num: usize,
}

impl Part {
    fn key(&self) -> u32 {
        if self.plus != 0 { self.plus } else { self.minus }
    }
    fn kind(&self) -> Kind {
        self.ctl.map_or(Shape, |i| CONTROLS[i].3)
    }
    fn low(&self) -> f32 {
        if self.minus == 0 || (self.kind() == Muscle && self.game >= 0.0) { 0.0 } else { f32::MIN }
    }
    fn owned(&self) -> bool {
        (self.value - self.game).abs() > EPS
    }
    fn put(&mut self, v: f32) {
        let v = if v.is_finite() { v.max(self.low().min(self.game)) } else { self.game };
        self.value = (v * 1000.0).round() / 1000.0;
    }
}

struct Body {
    eid: u32,
    model: u64,
    store: u64,
    parts: Vec<Part>,
    orig: Vec<(u32, f32)>,
    undo: Vec<Vec<f32>>,
    undo_at: Option<Instant>,
}

struct State {
    body: Option<Body>,
    last: Vec<(u64, Vec<(u32, f32)>)>,
    saved: Vec<(u64, String, Vec<(u32, f32)>)>,
    remember: bool,
    keep: bool,
    nums: Vec<(u64, usize)>,
    why: String,
}
static S: Mutex<State> = Mutex::new(State { body: None, last: Vec::new(), saved: Vec::new(), remember: true, keep: false, nums: Vec::new(), why: String::new() });
static HOOKED: AtomicBool = AtomicBool::new(false);
static SETTER_OK: AtomicBool = AtomicBool::new(false);
static BASE: AtomicU64 = AtomicU64::new(0);

fn frame_value(plus: u32, minus: u32, dofs: &[(u32, f32)]) -> Option<f32> {
    let side = |id: u32| if id == 0 { Some(0.0) } else { dofs.iter().find(|d| d.0 == id).map(|d| d.1) };
    Some(side(plus)? - side(minus)?)
}

fn sides(v: f32) -> (f32, f32) {
    if v < 0.0 { (0.0, -v) } else { (v, 0.0) }
}

fn dofs(s: u64) -> Option<(u64, Vec<(u32, f32)>)> {
    let list = read::<u64>(s + 0x20).filter(|&p| ptr_ok(p))?;
    let n = read::<u32>(s + 0x50)? as usize;
    if n == 0 || n > 50_000 {
        return None;
    }
    let recs = read_bytes(list, n * 12)?;
    let frame = read::<u64>(s + 0x68).filter(|&p| ptr_ok(p))?;
    let slot = |r: &[u8]| usize::from(u16::from_le_bytes([r[10], r[11]]));
    let top = recs.chunks_exact(12).map(|r| slot(r) + 1).max()?;
    let vals = read_bytes(frame, top * 4)?;
    let u = |r: &[u8], o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
    let out = recs
        .chunks_exact(12)
        .filter(|r| u(r, 4) == DOF_TYPE)
        .map(|r| (u(r, 0), f32::from_bits(u(&vals, slot(r) * 4))))
        .filter(|d| d.1.is_finite())
        .collect();
    Some((list, out))
}

fn comp(obj: u64, cell: u64) -> Option<u64> {
    let t = u64::from(read::<u8>(cell)?);
    let slots = read::<[u8; 6]>(obj + 0x18 + t * 6)?;
    let s = u64::from(*slots.iter().find(|&&s| s != 0x1e)?);
    read::<u64>(obj + 0xa0 + s * 8).filter(|&v| ptr_ok(v))
}

fn store_of(g: &Game, eid: u32) -> Option<u64> {
    let f = g.base + ENTITY_FROM_ID;
    if read::<u64>(f) != Some(ENTITY_FROM_ID_BYTES) {
        log!("body shape: EntityFromId is not the expected code");
        return None;
    }
    let ent = crate::gamethread::call(move || unsafe { std::mem::transmute::<u64, extern "system" fn(u32) -> u64>(f)(eid) })?;
    if !ptr_ok(ent) {
        return None;
    }
    let x = comp(ent, g.base + TYPE_X)?;
    let obj = read::<u64>(x + 8).filter(|&v| ptr_ok(v))?;
    let a = comp(obj, g.base + TYPE_A)?;
    let c = read::<u64>(a + 0x18).filter(|&v| ptr_ok(v))?;
    let i = read::<u8>(c + 0xc0 + u64::from(read::<u8>(g.base + TYPE_STORE)?))?;
    if i == 0xff {
        return None;
    }
    read::<u64>(c + 0x10 + u64::from(i) * 8).filter(|&v| ptr_ok(v))
}

fn write(g: &Game, s: u64, w: Vec<(u32, f32)>) -> bool {
    BASE.store(g.base, Ordering::Relaxed);
    write_at(g.base, s, w)
}

fn write_at(base: u64, s: u64, w: Vec<(u32, f32)>) -> bool {
    if w.is_empty() {
        return true;
    }
    let f = base + SET_FLOAT_PARAM;
    if !setter_ok(base) {
        return false;
    }
    let n = w.len();
    let ok = crate::gamethread::call(move || {
        let set = unsafe { std::mem::transmute::<u64, extern "system" fn(u64, u32, f32)>(f) };
        if read::<u64>(s + 0x20).is_some_and(ptr_ok) {
            for (id, v) in w {
                set(s, id, v);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    log!("body shape: {n} value(s) written: {ok}");
    ok
}

fn setter_ok(base: u64) -> bool {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SETTER_OK.load(Ordering::Relaxed) {
        if read::<u64>(base + SET_FLOAT_PARAM) != Some(SET_FLOAT_PARAM_BYTES) {
            if !SAID.swap(true, Ordering::Relaxed) {
                log!("body shape: SetFloatParam is not the expected code: nothing written");
            }
            return false;
        }
        SETTER_OK.store(true, Ordering::Relaxed);
    }
    true
}

fn played(g: &Game, known: Option<(u32, u64)>) -> Result<(u32, u64), String> {
    let e = crate::game::player_ped(g).map_err(|_| tr("No character is played").to_string())?;
    let p = read::<u64>(g.base + g.build.offsets.local_player).filter(|&p| ptr_ok(p)).ok_or(tr("No character is played"))?;
    let eid = read::<u32>(p + 0x9c).ok_or(tr("No character is played"))?;
    let model = crate::outfit::model_of(e);
    if known != Some((eid, model)) && !crate::outfit::grown(g, e) {
        return Err(tr("Not available for this character").into());
    }
    Ok((eid, model))
}

fn leave(g: &Game, s: &mut State, old: Body) {
    if dofs(old.store).is_some() {
        write(g, old.store, old.orig.clone());
    }
    note_last(s, &old);
    log!("body shape: model {:016x} left, {} value(s) given back", old.model, old.orig.len());
}

fn changed(b: &Body) -> Vec<(u32, f32)> {
    b.parts.iter().filter(|p| p.owned()).map(|p| (p.key(), p.value)).collect()
}

fn note_last(s: &mut State, b: &Body) {
    s.last.retain(|l| l.0 != b.model);
    let v = changed(b);
    if !v.is_empty() {
        s.last.push((b.model, v));
    }
}

fn num_of(g: &Game, s: &mut State, key: u64, label: &'static str, hint: &'static str, low: f32, tested: (f32, f32)) -> usize {
    if let Some(n) = s.nums.iter().find(|n| n.0 == key) {
        return n.1;
    }
    let i = values::add(
        g,
        Num {
            key: "",
            label,
            hint,
            unit: "",
            default: 0.0,
            tested,
            limits: (low, 100.0),
            whole: false,
            step: 0.1,
            game: true,
            signed: true,
            note,
            id: key as usize,
            get: get_value,
            set: set_value,
        },
    );
    s.nums.push((key, i));
    i
}

fn enter(g: &Game, s: &mut State, eid: u32, model: u64) -> Result<(), String> {
    let store = store_of(g, eid).ok_or(tr("This character's body controls were not found"))?;
    let (_, d) = dofs(store).ok_or(tr("This character's body controls are not readable"))?;
    let has = |id: u32| id != 0 && id != NEVER && d.iter().any(|x| x.0 == id);
    let mut found: Vec<(u32, u32, Option<usize>)> = Vec::new();
    for (i, c) in CONTROLS.iter().enumerate() {
        let (p, m) = (if has(c.0) { c.0 } else { 0 }, if has(c.1) { c.1 } else { 0 });
        if p != 0 || m != 0 {
            found.push((p, m, Some(i)));
        }
    }
    for &(id, _) in &d {
        if id != NEVER && !CONTROLS.iter().any(|c| c.0 == id || c.1 == id) {
            found.push((id, 0, None));
        }
    }
    if found.is_empty() {
        return Err(tr("Not available for this character").into());
    }
    let mut parts = Vec::new();
    for (plus, minus, ctl) in found {
        let game = frame_value(plus, minus, &d).unwrap_or(0.0);
        let key = if plus != 0 { plus } else { minus };
        let label: &'static str = match ctl.map(|i| CONTROLS[i].2).filter(|n| !n.is_empty()) {
            Some(n) => tr(n),
            None => Box::leak(format!("{} {key:08x}", tr("Part")).into_boxed_str()),
        };
        let kind = ctl.map_or(Shape, |i| CONTROLS[i].3);
        let low = if minus == 0 || (kind == Muscle && game >= 0.0) { 0.0 } else { -100.0 };
        let tested = if minus == 0 { (0.0, 1.0) } else { (-1.0, 1.0) };
        let num = num_of(g, s, u64::from(key), label, tr("A body control of the character you play: 0 is none, the game's own bodies stay within -1 to 1."), low, tested);
        parts.push(Part { plus, minus, ctl, game, value: game, num });
    }
    let mut b = Body { eid, model, store, parts, orig: Vec::new(), undo: Vec::new(), undo_at: None };
    if let Some((_, v)) = s.last.iter().find(|l| l.0 == model) {
        apply(&mut b, &v.clone());
    }
    log!("body shape: model {model:016x}: {} controls ({} named), {} put back", b.parts.len(), b.parts.iter().filter(|p| p.ctl.is_some()).count(), changed(&b).len());
    s.body = Some(b);
    Ok(())
}

fn apply(b: &mut Body, v: &[(u32, f32)]) {
    for p in &mut b.parts {
        let x = v.iter().find(|x| x.0 == p.key()).map_or(p.game, |x| x.1);
        p.put(x);
    }
}

fn plan(p: &mut Part, d: &[(u32, f32)], orig: &mut Vec<(u32, f32)>, keep: bool) -> Vec<(u32, f32)> {
    let mut out = Vec::new();
    let now = |id: u32| d.iter().find(|x| x.0 == id).map(|x| x.1);
    let (pv, mv) = sides(p.value);
    let ids = [(p.plus, pv), (p.minus, mv)];
    if !p.owned() && !keep {
        let mut had = false;
        for (id, _) in ids.into_iter().filter(|x| x.0 != 0) {
            if let Some(k) = orig.iter().position(|o| o.0 == id) {
                had = true;
                let (_, o) = orig.remove(k);
                if now(id).is_some_and(|n| (n - o).abs() > EPS) {
                    out.push((id, o));
                }
            }
        }
        if !had && let Some(v) = frame_value(p.plus, p.minus, d) {
            (p.game, p.value) = (v, v);
        }
        return out;
    }
    for (id, want) in ids.into_iter().filter(|x| x.0 != 0) {
        let Some(n) = now(id) else { continue };
        if !orig.iter().any(|o| o.0 == id) {
            orig.push((id, n));
        }
        if (n - want).abs() > EPS {
            out.push((id, want));
        }
    }
    out
}

fn sync(g: &Game) -> Result<(), String> {
    let mut s = S.lock().unwrap();
    let known = s.body.as_ref().map(|b| (b.eid, b.model));
    let found = played(g, known);
    let same = matches!((&found, &s.body), (Ok((eid, model)), Some(b)) if b.eid == *eid && b.model == *model);
    if !same && let Some(old) = s.body.take() {
        leave(g, &mut s, old);
    }
    let (eid, model) = found.inspect_err(|e| s.why = e.clone())?;
    if s.body.is_none() {
        enter(g, &mut s, eid, model).inspect_err(|e| s.why = e.clone())?;
    } else if let Some(b) = s.body.as_mut()
        && dofs(b.store).is_none()
    {
        let store = store_of(g, eid).ok_or(tr("This character's body controls were not found"))?;
        dofs(store).ok_or(tr("This character's body controls are not readable"))?;
        log!("body shape: store {:#x} -> {store:#x}", b.store);
        b.store = store;
    }
    let keep = s.keep;
    let b = s.body.as_mut().ok_or(tr("Not available for this character"))?;
    let (_, d) = dofs(b.store).ok_or(tr("This character's body controls are not readable"))?;
    let mut w = Vec::new();
    for p in &mut b.parts {
        w.extend(plan(p, &d, &mut b.orig, keep));
    }
    let store = b.store;
    drop(s);
    write(g, store, w);
    hook(g);
    Ok(())
}

fn hook(g: &Game) {
    if setter_ok(g.base) && !HOOKED.swap(true, Ordering::Relaxed) {
        crate::events::on(g, crate::events::Event::BodyParam, on_param);
    }
}

fn on_param(g: &Game) {
    let busy = {
        let s = S.lock().unwrap();
        s.keep || !s.last.is_empty() || s.body.as_ref().is_some_and(|b| !b.orig.is_empty())
    };
    if busy {
        let _ = sync(g);
    }
}

fn change(g: &Game, quick: bool, f: impl FnOnce(&mut Body) -> Result<String, String>) -> Result<String, String> {
    sync(g)?;
    let msg = {
        let mut s = S.lock().unwrap();
        let b = s.body.as_mut().ok_or(tr("Not available for this character"))?;
        let now: Vec<f32> = b.parts.iter().map(|p| p.value).collect();
        let recent = b.undo_at.is_some_and(|t| t.elapsed().as_millis() < UNDO_QUICK_MS);
        b.undo_at = Some(Instant::now());
        if b.undo.last() != Some(&now) && !(quick && recent && !b.undo.is_empty()) {
            if b.undo.len() >= UNDO_DEPTH {
                b.undo.remove(0);
            }
            b.undo.push(now);
        }
        let msg = f(b)?;
        let b = s.body.take().unwrap();
        note_last(&mut s, &b);
        s.body = Some(b);
        msg
    };
    sync(g)?;
    crate::settings::save();
    Ok(msg)
}

const GROUP_NUM: usize = 1 << 40;

fn members(b: &Body, k: usize) -> Vec<(usize, f32)> {
    let gr = &GROUPS[k];
    if gr.parts.is_empty() {
        return b.parts.iter().enumerate().filter(|p| p.1.kind() == gr.kind).map(|p| (p.0, 1.0)).collect();
    }
    gr.parts.iter().filter_map(|&(id, share)| b.parts.iter().position(|p| p.plus == id).map(|i| (i, share))).collect()
}

fn amount(b: &Body, k: usize) -> Option<f32> {
    let m = members(b, k);
    let &(i, share) = m.first()?;
    Some((b.parts[i].value - b.parts[i].game) / share)
}

fn at_amount(b: &Body, k: usize, a: f32) -> bool {
    let m = members(b, k);
    !m.is_empty()
        && m.iter().all(|&(i, share)| {
            let p = &b.parts[i];
            let want = (p.game + share * a).max(p.low().min(p.game));
            (p.value - want).abs() < 0.002
        })
}

fn set_amount(b: &mut Body, k: usize, a: f32) {
    for (i, share) in members(b, k) {
        let p = &mut b.parts[i];
        let v = p.game + share * a;
        p.put(v);
    }
}

fn get_value(id: usize) -> Option<f32> {
    let s = S.lock().unwrap();
    let b = s.body.as_ref()?;
    if id & GROUP_NUM != 0 {
        return amount(b, id & 0xff).map(|a| (a * 1000.0).round() / 1000.0);
    }
    b.parts.iter().find(|p| p.key() as usize == id).map(|p| p.value)
}

fn set_value(g: &Game, id: usize, v: Option<f32>) -> Result<(), String> {
    change(g, true, |b| {
        if id & GROUP_NUM != 0 {
            set_amount(b, id & 0xff, v.unwrap_or(0.0));
        } else {
            let p = b.parts.iter_mut().find(|p| p.key() as usize == id).ok_or(tr("This character's body controls were not found"))?;
            let x = v.unwrap_or(p.game);
            p.put(x);
        }
        Ok(String::new())
    })
    .map(|_| ())
}

fn note(id: usize) -> String {
    let s = S.lock().unwrap();
    let Some(b) = s.body.as_ref() else { return String::new() };
    let (game, now) = if id & GROUP_NUM != 0 {
        (0.0, amount(b, id & 0xff).unwrap_or(0.0))
    } else {
        match b.parts.iter().find(|p| p.key() as usize == id) {
            Some(p) => (p.game, p.value),
            None => return String::new(),
        }
    };
    let mut t = if id & GROUP_NUM != 0 { tr("0 is the game's own shape.").to_string() } else { format!("{}: {game:+.3}.", tr("The game's value")) };
    if id & GROUP_NUM == 0 && !(-1.0..=1.0).contains(&now) {
        t += &format!(" {}", tr("Past the game's own data: it may look broken."));
    }
    t
}

pub const PAGE: usize = 300;
pub const EVERY: usize = 301;
pub const GROUP: usize = 310;
pub const SAVED: usize = 320;
pub const ONE: usize = 330;
pub const LAST: usize = 399;

pub const NUM: u64 = 1 << 32;
const GROUP_ROW: u64 = 2 << 32;
const EVERY_ROW: u64 = 3 << 32;
const RANDOM: u64 = 4 << 32;
const UNDO: u64 = 5 << 32;
const SAVED_ROW: u64 = 6 << 32;
const REMEMBER: u64 = 7 << 32;
const KEEP: u64 = 8 << 32;
const GAME_ALL: u64 = 9 << 32;
const NONE: u64 = 10 << 32;
const LEVEL: u64 = 11 << 32;
const SAVE_NEW: u64 = 12 << 32;
const SHAPE: u64 = 13 << 32;
const USE: u64 = 14 << 32;
const OVER: u64 = 15 << 32;
const DELETE: u64 = 16 << 32;

fn kind(id: u64) -> u64 {
    id & !0xffff_ffff
}
fn low(id: u64) -> usize {
    (id & 0xffff_ffff) as usize
}

fn saved_here(s: &State) -> Vec<(usize, String)> {
    let model = s.body.as_ref().map_or(0, |b| b.model);
    s.saved.iter().enumerate().filter(|x| x.1.0 == model).map(|x| (x.0, x.1.1.clone())).collect()
}

pub fn rows(g: &Game, tag: usize) -> Vec<(u64, String)> {
    if tag == PAGE || tag == EVERY || (GROUP..GROUP + GROUPS.len()).contains(&tag) {
        if let Err(why) = sync(g) {
            return vec![(NONE, why)];
        }
    }
    let mut s = S.lock().unwrap();
    let one = |id: u64| (id, String::new());
    match tag {
        PAGE => {
            let Some(b) = s.body.as_ref() else { return vec![(NONE, s.why.clone())] };
            let mut v: Vec<(u64, String)> = b.parts.iter().filter(|p| p.kind() == Top).map(|p| one(NUM | p.num as u64)).collect();
            let groups: Vec<usize> = (0..GROUPS.len()).filter(|&k| !members(b, k).is_empty()).collect();
            v.extend(groups.into_iter().map(|k| one(GROUP_ROW | k as u64)));
            v.extend([EVERY_ROW, RANDOM, UNDO, SAVED_ROW, REMEMBER, KEEP, GAME_ALL].map(one));
            v
        }
        EVERY => s.body.as_ref().map_or_else(Vec::new, |b| b.parts.iter().map(|p| one(NUM | p.num as u64)).collect()),
        t if (GROUP..GROUP + GROUPS.len()).contains(&t) => {
            let k = t - GROUP;
            let n = num_of(g, &mut s, (GROUP_NUM | k) as u64, tr(GROUPS[k].name), tr(GROUPS[k].hint), -100.0, (-1.0, 1.0));
            std::iter::once(one(NUM | n as u64)).chain((0..GROUPS[k].looks.len()).map(|j| one(LEVEL | (k << 8 | j) as u64))).collect()
        }
        SAVED => std::iter::once(one(SAVE_NEW)).chain(saved_here(&s).into_iter().map(|(i, _)| one(SHAPE | i as u64))).collect(),
        t if t >= ONE => [USE, OVER, DELETE].map(|r| one(r | (t - ONE) as u64)).to_vec(),
        _ => Vec::new(),
    }
}

pub fn back(tag: usize) -> Option<usize> {
    match tag {
        EVERY | SAVED => Some(PAGE),
        t if (GROUP..SAVED).contains(&t) => Some(PAGE),
        t if (ONE..=LAST).contains(&t) => Some(SAVED),
        _ => None,
    }
}

pub fn title(tag: usize) -> String {
    match tag {
        EVERY => tr("Every part, one by one").into(),
        t if (GROUP..GROUP + GROUPS.len()).contains(&t) => format!("{}  /  {}", tr("Body shape"), tr(GROUPS[t - GROUP].name)),
        SAVED => tr("Saved shapes").into(),
        t if t >= ONE => S.lock().unwrap().saved.get(t - ONE).map_or(String::new(), |x| x.1.clone()),
        _ => tr("Body shape").into(),
    }
}

fn level_name(b: &Body, k: usize) -> String {
    GROUPS[k].looks.iter().find(|l| at_amount(b, k, l.1)).map_or_else(|| tr("your own").to_string(), |l| tr(l.0).to_string())
}

pub fn label(id: u64, text: &str) -> String {
    let s = S.lock().unwrap();
    let k = low(id);
    match kind(id) {
        NONE => text.to_string(),
        GROUP_ROW => format!("{}: {}  \u{25b8}", tr(GROUPS[k].name), s.body.as_ref().map_or(String::new(), |b| level_name(b, k))),
        EVERY_ROW => format!("{}  \u{25b8}", tr("Every part, one by one")),
        RANDOM => tr("Random shape").into(),
        UNDO => {
            let n = s.body.as_ref().map_or(0, |b| b.undo.len());
            if n == 0 { tr("Undo").into() } else { tr("Undo: {n} back").replacen("{n}", &n.to_string(), 1) }
        }
        SAVED_ROW => format!("{}  \u{25b8}  ({})", tr("Saved shapes"), saved_here(&s).len()),
        REMEMBER => format!("{}: {}", tr("Remember this shape"), if s.remember { "on" } else { "off" }),
        KEEP => format!("{}: {}", tr("Keep this shape"), if s.keep { "on" } else { "off" }),
        GAME_ALL => tr("The game's own values").into(),
        LEVEL => {
            let (gk, j) = (k >> 8, k & 0xff);
            let (name, a) = GROUPS[gk].looks[j];
            let on = s.body.as_ref().is_some_and(|b| at_amount(b, gk, a));
            if on { format!("{}: on", tr(name)) } else { tr(name).into() }
        }
        SAVE_NEW => format!("{}: {} {}", tr("Save this shape"), saved_here(&s).len(), tr("saved")),
        SHAPE => s.saved.get(k).map_or(String::new(), |x| format!("{}  \u{25b8}", x.1)),
        USE => tr("Use this shape").into(),
        OVER => tr("Save over it").into(),
        DELETE => tr("Delete").into(),
        _ => String::new(),
    }
}

pub fn hint(id: u64) -> &'static str {
    match kind(id) {
        NONE => "Body shape works on a grown-up character you play",
        GROUP_ROW => "Several controls together, with named levels over the game's own shape",
        EVERY_ROW => "Every body control this character has, named or not",
        RANDOM => "A random body: fat, muscle, breasts and butt; Undo takes it back",
        UNDO => "One shape back (up to 30); again to go further",
        SAVED_ROW => "Shapes you saved for this character, to put back with one press",
        REMEMBER => "Your shape comes back for this character after a restart (saved)",
        KEEP => "Holds every value as it is now: outfits no longer change the body; off lets the game change it again",
        GAME_ALL => "Every value back to what the game gave this body",
        LEVEL => "This level over the game's own shape",
        SAVE_NEW => "Saves the shape of now under a name (A keeps the name offered)",
        SHAPE => "Use it, save over it or delete it",
        USE => "Puts this shape on; Undo brings back the one before",
        OVER => "This saved shape now holds the shape of now",
        DELETE => "Deletes this saved shape",
        _ => "",
    }
}

pub enum Act {
    Run,
    Page(usize),
    Name(String),
    Say(String),
}

pub fn act(id: u64) -> Act {
    match kind(id) {
        NONE => Act::Say(tr("Not available for this character").into()),
        GROUP_ROW => Act::Page(GROUP + low(id)),
        EVERY_ROW => Act::Page(EVERY),
        SAVED_ROW => Act::Page(SAVED),
        SHAPE => Act::Page(ONE + low(id)),
        SAVE_NEW => {
            let s = S.lock().unwrap();
            let n = saved_here(&s).len() + 1;
            let taken = |k: usize| saved_here(&s).iter().any(|x| x.1 == format!("{} {k}", tr("Shape")));
            let k = (n..).find(|&k| !taken(k)).unwrap_or(n);
            Act::Name(format!("{} {k}", tr("Shape")))
        }
        _ => Act::Run,
    }
}

pub fn run(g: &Game, id: u64) -> String {
    let k = low(id);
    let r = match kind(id) {
        RANDOM => change(g, false, |b| {
            random(b);
            Ok(tr("Body shape: a random shape (Undo takes it back)").into())
        }),
        UNDO => {
            let _ = sync(g);
            let mut s = S.lock().unwrap();
            match s.body.as_mut().and_then(|b| b.undo.pop().map(|v| (b, v))) {
                Some((b, v)) => {
                    for (p, x) in b.parts.iter_mut().zip(v) {
                        p.value = x;
                    }
                    b.undo_at = None;
                    let b = s.body.take().unwrap();
                    note_last(&mut s, &b);
                    s.body = Some(b);
                    drop(s);
                    sync(g).map(|_| tr("Body shape: one step back").to_string())
                }
                None => Ok(tr("Nothing to undo").into()),
            }
        }
        REMEMBER => {
            let mut s = S.lock().unwrap();
            s.remember = !s.remember;
            Ok(if s.remember { tr("Body shapes are remembered after a restart") } else { tr("Body shapes are no longer remembered") }.into())
        }
        KEEP => {
            let on = {
                let mut s = S.lock().unwrap();
                s.keep = !s.keep;
                if !s.keep
                    && let Some(b) = s.body.as_mut()
                {
                    let ids: Vec<u32> = b.parts.iter().filter(|p| !p.owned()).flat_map(|p| [p.plus, p.minus]).collect();
                    b.orig.retain(|o| !ids.contains(&o.0));
                }
                s.keep
            };
            sync(g).map(|_| if on { tr("Keep this shape: on (outfits no longer change the body)") } else { tr("Keep this shape: off") }.to_string())
        }
        GAME_ALL => change(g, false, |b| {
            for p in &mut b.parts {
                p.value = p.game;
            }
            Ok(tr("Body shape: the game's own values").into())
        }),
        LEVEL => {
            let (gk, j) = (k >> 8, k & 0xff);
            let (name, a) = GROUPS[gk].looks[j];
            change(g, false, |b| {
                set_amount(b, gk, a);
                Ok(format!("{}: {}", tr(GROUPS[gk].name), tr(name)))
            })
        }
        USE => {
            let v = S.lock().unwrap().saved.get(k).cloned();
            match v {
                Some((_, name, v)) => change(g, false, |b| {
                    apply(b, &v);
                    Ok(format!("{}: {name}", tr("Body shape")))
                }),
                None => Ok(String::new()),
            }
        }
        OVER => {
            let _ = sync(g);
            let mut s = S.lock().unwrap();
            let now = s.body.as_ref().map(changed);
            match (now, s.saved.get_mut(k)) {
                (Some(v), Some(x)) => {
                    x.2 = v;
                    Ok(tr("{name} now holds the shape of now").replacen("{name}", &x.1, 1))
                }
                _ => Ok(String::new()),
            }
        }
        _ => Ok(String::new()),
    };
    crate::settings::save();
    r.unwrap_or_else(|e| e)
}

pub fn save_new(g: &Game, name: &str, default: &str) -> String {
    if let Err(e) = sync(g) {
        return e;
    }
    let name: String = name.chars().filter(|c| !c.is_control() && !"|=;".contains(*c)).collect();
    let name = if name.trim().is_empty() { default.to_string() } else { name.trim().to_string() };
    let mut s = S.lock().unwrap();
    let Some((model, v)) = s.body.as_ref().map(|b| (b.model, changed(b))) else { return tr("Not available for this character").into() };
    s.saved.push((model, name.clone(), v));
    drop(s);
    crate::settings::save();
    format!("{}: {name}", tr("Shape saved"))
}

pub fn delete(k: usize) -> String {
    let mut s = S.lock().unwrap();
    if k >= s.saved.len() {
        return String::new();
    }
    let (_, name, _) = s.saved.remove(k);
    drop(s);
    crate::settings::save();
    tr("Deleted {name}").replacen("{name}", &name, 1)
}

pub fn is_delete(id: u64) -> Option<usize> {
    (kind(id) == DELETE).then(|| low(id))
}

fn rand01(seed: &mut u64) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 40) as f32 / (1u64 << 24) as f32
}

fn random(b: &mut Body) {
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37_79b9, |d| d.as_nanos() as u64) | 1;
    let mut r = |lo: f32, hi: f32| lo + (hi - lo) * rand01(&mut seed);
    let (fat, muscle, butt, breasts) = (r(-0.4, 1.2), r(-0.2, 1.0), r(-0.4, 1.4), r(-0.6, 1.0));
    for p in &mut b.parts {
        p.put(p.game);
    }
    set_amount(b, 2, fat);
    set_amount(b, 1, muscle);
    set_amount(b, 0, butt);
    if let Some(p) = b.parts.iter_mut().find(|p| p.plus == CONTROLS[1].0) {
        p.put(breasts);
    }
}

fn values_text(v: &[(u32, f32)]) -> String {
    v.iter().map(|(k, x)| format!("{k:08x}:{x}")).collect::<Vec<_>>().join(",")
}

fn parse_values(t: &str) -> Vec<(u32, f32)> {
    t.split(',').filter_map(|x| x.split_once(':')).filter_map(|(k, v)| Some((u32::from_str_radix(k.trim(), 16).ok()?, v.trim().parse::<f32>().ok().filter(|v| v.is_finite())?))).collect()
}

pub fn to_settings() -> String {
    let mut s = S.lock().unwrap();
    if let Some(b) = s.body.take() {
        note_last(&mut s, &b);
        s.body = Some(b);
    }
    let mut t = format!("shape_remember={}\nshape_keep={}\n", u8::from(s.remember), u8::from(s.keep));
    if s.remember {
        for (m, v) in &s.last {
            t += &format!("shape.{m:016x}={}\n", values_text(v));
        }
    }
    for (i, (m, name, v)) in s.saved.iter().enumerate() {
        t += &format!("shape_saved.{i}={m:016x}|{name}|{}\n", values_text(v));
    }
    t
}

pub fn from_settings(g: &Game, text: &str) {
    let mut s = S.lock().unwrap();
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    s.remember = get("shape_remember") != Some("0");
    s.keep = get("shape_keep") == Some("1");
    let mut last: Vec<(u64, Vec<(u32, f32)>)> = text
        .lines()
        .filter_map(|l| l.strip_prefix("shape.")?.split_once('='))
        .filter_map(|(m, v)| Some((u64::from_str_radix(m, 16).ok()?, parse_values(v))))
        .filter(|x| !x.1.is_empty() && !s.last.iter().any(|l| l.0 == x.0))
        .collect();
    last.append(&mut s.last);
    s.last = last;
    let mut saved: Vec<(usize, (u64, String, Vec<(u32, f32)>))> = text
        .lines()
        .filter_map(|l| l.strip_prefix("shape_saved.")?.split_once('='))
        .filter_map(|(i, v)| {
            let mut f = v.splitn(3, '|');
            Some((i.parse().ok()?, (u64::from_str_radix(f.next()?, 16).ok()?, f.next()?.to_string(), parse_values(f.next().unwrap_or("")))))
        })
        .collect();
    saved.sort_by_key(|x| x.0);
    s.saved = saved.into_iter().map(|x| x.1).collect();
    if s.body.as_ref().is_some_and(|b| b.orig.is_empty() && changed(b).is_empty()) {
        s.body = None;
    }
    let busy = s.keep || !s.last.is_empty();
    drop(s);
    if busy {
        let _ = sync(g);
    }
}

pub fn reset(g: &Game) {
    S.lock().unwrap().keep = false;
    if S.lock().unwrap().body.is_some() {
        let _ = change(g, false, |b| {
            for p in &mut b.parts {
                p.value = p.game;
            }
            Ok(String::new())
        });
    }
}

pub fn remove() {
    let b = S.lock().unwrap().body.take();
    let base = BASE.load(Ordering::Relaxed);
    if let Some(b) = b
        && base != 0
        && dofs(b.store).is_some()
    {
        write_at(base, b.store, b.orig);
    }
    HOOKED.store(false, Ordering::Relaxed);
    SETTER_OK.store(false, Ordering::Relaxed);
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = CONTROLS.iter().map(|c| c.2).filter(|n| !n.is_empty()).collect();
    v.extend(GROUPS.iter().flat_map(|g| [g.name, g.hint].into_iter().chain(g.looks.iter().map(|l| l.0))));
    v.extend([NONE, GROUP_ROW, EVERY_ROW, RANDOM, UNDO, SAVED_ROW, REMEMBER, KEEP, GAME_ALL, LEVEL, SAVE_NEW, SHAPE, USE, OVER, DELETE].map(hint));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(plus: u32, minus: u32, game: f32, value: f32) -> Part {
        Part { plus, minus, ctl: None, game, value, num: 0 }
    }

    #[test]
    fn sides_and_frame() {
        assert_eq!(sides(0.4), (0.4, 0.0));
        assert_eq!(sides(-0.25), (0.0, 0.25));
        let d = [(1, 0.5), (2, 0.2)];
        assert_eq!(frame_value(1, 2, &d), Some(0.3));
        assert_eq!(frame_value(1, 0, &d), Some(0.5));
        assert_eq!(frame_value(3, 2, &d), None);
    }

    #[test]
    fn plan_writes_keeps_and_gives_back() {
        let mut orig = Vec::new();
        let mut p = part(1, 2, 0.3, -0.5);
        let d = [(1, 0.3), (2, 0.0)];
        assert_eq!(plan(&mut p, &d, &mut orig, false), vec![(1, 0.0), (2, 0.5)]);
        assert_eq!(orig, vec![(1, 0.3), (2, 0.0)]);
        let d2 = [(1, 0.0), (2, 0.5)];
        assert!(plan(&mut p, &d2, &mut orig, false).is_empty());
        p.value = 0.3;
        assert_eq!(plan(&mut p, &d2, &mut orig, false), vec![(1, 0.3), (2, 0.0)]);
        assert!(orig.is_empty());
        let d3 = [(1, 0.7), (2, 0.0)];
        assert!(plan(&mut p, &d3, &mut orig, false).is_empty());
        assert_eq!((p.game, p.value), (0.7, 0.7));
        let d4 = [(1, 0.1), (2, 0.0)];
        assert_eq!(plan(&mut p, &d4, &mut orig, true), vec![(1, 0.7)]);
    }

    #[test]
    fn low_limits_and_rounding() {
        let mut p = part(1, 0, 0.2, 0.2);
        p.put(-0.5);
        assert_eq!(p.value, 0.0);
        let mut p = part(1, 2, 0.2, 0.2);
        p.put(-0.12345);
        assert_eq!(p.value, -0.123);
        p.put(f32::NAN);
        assert_eq!(p.value, 0.2);
    }

    #[test]
    fn values_round_trip() {
        let v = vec![(0x377b_0101, 0.5), (0x5a50_2ae2, -0.25)];
        assert_eq!(parse_values(&values_text(&v)), v);
        assert!(parse_values("zz:1,12:nan").is_empty());
    }

    #[test]
    fn groups_name_known_controls() {
        for gr in &GROUPS {
            assert!(gr.parts.iter().all(|(id, _)| CONTROLS.iter().any(|c| c.0 == *id)), "{}", gr.name);
            assert!(gr.looks.iter().any(|l| l.1 == 0.0));
        }
        assert_eq!(CONTROLS[1].2, "Breasts");
        let mut ids: Vec<u32> = CONTROLS.iter().flat_map(|c| [c.0, c.1]).filter(|&i| i != 0).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}
