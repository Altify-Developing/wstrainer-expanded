// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//! Model sweep (dev command `pedtest`): picks ambient adult people from ped-models.tsv, spawns
//! them one at a time in front of you, runs the existing features on each (body-size skeleton
//! checks, clothes off and back on, an action, a held pose, a one-person scene, a skin state)
//! without any visual judgment, writes one line per model to pedtest.tsv beside the log and
//! deletes the person before the next one.
//!
//! `pedtest <n> [female|male|any] [seed]`, `pedtest stop`, `pedtest status`.
//! One step per worker tick at most every STEP, so the game is never flooded; every game call
//! goes through the existing helpers (script thread). Never saves and never uses the phone.

use crate::locate::Game;
use crate::log;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Most models per run (about 20 s each).
pub const MAX_N: usize = 30;
const STEP: Duration = Duration::from_millis(1500);
/// After the spawn: time for the model and its clothes to stream in.
const SETTLE: Duration = Duration::from_secs(3);
/// After a delete, before the next spawn (several frames).
const AFTER_DELETE: Duration = Duration::from_secs(2);
const PROBE_POLL: Duration = Duration::from_millis(250);
const PROBE_WAIT: Duration = Duration::from_secs(4);
/// What runs on each model: an everyday action, an everyday pose, a one-person gym scene.
const ACTION: &str = "wait";
const POSE: &str = "arms_crossed";
const SCENE: &str = "tyrelift";
/// Metres in front of you.
const AHEAD: f32 = 2.5;
const LOG_FILE: &str = "pedtest.tsv";
/// Build tokens from the model name, in the order picks rotate through them.
const BUILDS: [&str; 5] = ["athletic", "heavy", "xxl", "other", "mixed"];

pub const HEADER: [&str; 24] = [
    "time", "model", "hash64", "joaat", "sex", "age", "build", "spawn", "entity", "skeleton", "bones_missing", "bones", "scale_write", "natural_chest", "natural_butt", "clothes_before", "clothes_off", "clothes_on", "action", "pose", "scene", "skin", "delete", "error",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sex {
    Female,
    Male,
}

impl Sex {
    fn word(self) -> &'static str {
        match self {
            Sex::Female => "female",
            Sex::Male => "male",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub key: u64,
    pub joaat: u32,
    pub name: String,
    pub sex: Sex,
    /// y young, x adult, m middle-aged, o old (the name's third token).
    pub age: char,
    /// athletic, heavy, xxl, mixed (varied body variants) or other.
    pub build: &'static str,
}

/// Sex, age and build of an ambient adult human model from its name
/// (`a_<f|m>_<y|x|m|o>_<region>_<archetype>_<outfit>_<build>_<wealth>_NN`), or None for anything
/// else: animals (`a_c_`), story, cutscene, service and gang models, unnamed and child models.
pub fn classify(name: &str) -> Option<(Sex, char, &'static str)> {
    let t: Vec<&str> = name.split('_').collect();
    if t.len() < 6 || t[0] != "a" || !crate::people::adult_name(name) {
        return None;
    }
    let sex = match t[1] {
        "f" => Sex::Female,
        "m" => Sex::Male,
        _ => return None,
    };
    let age = match t[2] {
        a @ ("y" | "x" | "m" | "o") => a.chars().next()?,
        _ => return None,
    };
    let numbered = t[t.len() - 1].chars().all(|c| c.is_ascii_digit());
    let build = BUILDS.iter().copied().find(|&b| numbered && b != "other" && t[t.len() - 3] == b).unwrap_or("other");
    Some((sex, age, build))
}

/// The ambient adult models of a ped-models.tsv text (`hash64 \t joaat \t name \t source`).
pub fn parse_models(text: &str) -> Vec<Model> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut w = l.split('\t');
            let key = u64::from_str_radix(w.next()?.trim(), 16).ok().filter(|&k| k != 0)?;
            let joaat = u32::from_str_radix(w.next()?.trim(), 16).ok()?;
            let name = w.next()?.trim().to_string();
            let (sex, age, build) = classify(&name)?;
            Some(Model { key, joaat, name, sex, age, build })
        })
        .collect()
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// Up to `n` (at most MAX_N) different models of `sex` (None: both), shuffled by `seed`, taken
/// in turn from each build and sex so a short run still covers every body type there is.
pub fn pick(models: &[Model], n: usize, sex: Option<Sex>, seed: u64) -> Vec<Model> {
    let mut rng = seed ^ 0x9E37_79B9_7F4A_7C15;
    if rng == 0 {
        rng = 1;
    }
    let sexes: Vec<Sex> = sex.map_or(vec![Sex::Female, Sex::Male], |s| vec![s]);
    let mut buckets: Vec<Vec<&Model>> = Vec::new();
    for b in BUILDS {
        for &s in &sexes {
            let mut v: Vec<&Model> = models.iter().filter(|m| m.build == b && m.sex == s).collect();
            v.sort_by_key(|m| m.key);
            v.dedup_by_key(|m| m.key);
            for i in (1..v.len()).rev() {
                v.swap(i, (xorshift(&mut rng) % (i as u64 + 1)) as usize);
            }
            if !v.is_empty() {
                buckets.push(v);
            }
        }
    }
    let want = n.min(MAX_N);
    let mut out: Vec<Model> = Vec::new();
    let mut round = 0;
    while out.len() < want && buckets.iter().any(|b| round < b.len()) {
        for b in &buckets {
            if out.len() < want
                && let Some(m) = b.get(round)
            {
                out.push((*m).clone());
            }
        }
        round += 1;
    }
    out
}

/// One TSV line: HEADER columns, "-" where nothing was checked.
#[derive(Clone, Debug)]
pub struct Row(Vec<String>);

impl Row {
    fn new(m: &Model) -> Row {
        let mut r = Row(vec!["-".to_string(); HEADER.len()]);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        r.set("time", now.to_string());
        r.set("model", &m.name);
        r.set("hash64", format!("{:016x}", m.key));
        r.set("joaat", format!("{:08x}", m.joaat));
        r.set("sex", m.sex.word());
        r.set("age", m.age.to_string());
        r.set("build", m.build);
        r
    }

    fn set(&mut self, col: &str, v: impl Into<String>) {
        let i = HEADER.iter().position(|&c| c == col).expect("pedtest column");
        self.0[i] = v.into().replace(['\t', '\r', '\n'], " ");
    }

    /// Records a failure in its column and keeps the first one as the row's error.
    fn fail(&mut self, col: &str, why: impl Into<String>) {
        let why = why.into();
        self.set(col, format!("fail: {why}"));
        if self.get("error") == "-" {
            self.set("error", format!("{col}: {why}"));
        }
    }

    fn get(&self, col: &str) -> &str {
        HEADER.iter().position(|&c| c == col).map_or("", |i| &self.0[i])
    }

    pub fn line(&self) -> String {
        self.0.join("\t")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Spawn,
    Settle,
    Probe,
    ClothesOff,
    ClothesOn,
    Action,
    Pose,
    Scene,
    Skin,
    Delete,
}

struct Cur {
    ped: [u64; 2],
    ent: u64,
    row: Row,
    clothes: usize,
    undressed: bool,
    posed: bool,
    scene: bool,
}

struct Run {
    g: Game,
    list: Vec<Model>,
    at: usize,
    stage: Stage,
    next: Instant,
    since: Instant,
    cur: Option<Cur>,
    broken: usize,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> {
    crate::log::beside(LOG_FILE)
}

fn write_line(text: &str) {
    use std::io::Write;
    let Some(p) = file() else { return };
    let new = !p.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        if new {
            let _ = writeln!(f, "{}", HEADER.join("\t"));
        }
        let _ = writeln!(f, "{text}");
    }
}

/// What devcmd takes (also `/help pedtest`).
pub(crate) const USAGE: &str = "pedtest <n> [female|male|any] [seed] | stop | status";

/// devcmd `pedtest ...`.
pub fn devcmd(g: &Game, w: &[&str]) -> String {
    match w {
        ["stop"] => stop(),
        ["status"] => match &*run_lock() {
            Some(r) => format!("pedtest: model {}/{} ({:?}), {} with failures so far", (r.at + 1).min(r.list.len()), r.list.len(), r.stage, r.broken),
            None => "pedtest: not running".into(),
        },
        [n, rest @ ..] => {
            let Ok(n) = n.parse::<usize>() else { return "pedtest <n> [female|male|any] [seed] | stop | status".into() };
            let sex = match rest.first().copied() {
                None | Some("any") => None,
                Some("female" | "f") => Some(Sex::Female),
                Some("male" | "m") => Some(Sex::Male),
                Some(x) => return format!("pedtest: female, male or any, not {x}"),
            };
            let seed = match rest.get(1) {
                Some(s) => match s.parse::<u64>().or_else(|_| u64::from_str_radix(s.trim_start_matches("0x"), 16)) {
                    Ok(s) => s,
                    Err(_) => return format!("pedtest: bad seed {s}"),
                },
                None => crate::spawn::random(),
            };
            start(g, n, sex, seed)
        }
        [] => USAGE.into(),
    }
}

fn start(g: &Game, n: usize, sex: Option<Sex>, seed: u64) -> String {
    if run_lock().is_some() {
        return "pedtest: already running (pedtest stop)".into();
    }
    // stress refuses to start under a pedtest; the other way round too (both spawn people)
    if crate::stress::running() {
        return "pedtest: stress is running (stress stop)".into();
    }
    if n == 0 {
        return "pedtest: n must be 1 or more".into();
    }
    let Some(text) = crate::props::data_text("ped-models.tsv") else { return "pedtest: no ped-models.tsv".into() };
    let list = pick(&parse_models(&text), n, sex, seed);
    if list.is_empty() {
        return "pedtest: no ambient models match".into();
    }
    let names: Vec<&str> = list.iter().map(|m| m.name.as_str()).collect();
    log!("pedtest: start seed {seed} {}: {}", sex.map_or("any", Sex::word), names.join(" "));
    let now = Instant::now();
    let k = list.len();
    *run_lock() = Some(Run { g: *g, list, at: 0, stage: Stage::Spawn, next: now, since: now, cur: None, broken: 0 });
    format!("pedtest: {k} models (cap {MAX_N}), seed {seed}, log {LOG_FILE}")
}

/// RUN, also after a panic in a step (lib.rs `guard` catches it but the mutex stays poisoned):
/// otherwise every later tick, `pedtest stop` and the unload in ws_stop would panic too, and the
/// person would never be deleted.
fn run_lock() -> std::sync::MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn stop() -> String {
    let Some(mut r) = run_lock().take() else { return "pedtest: not running".into() };
    // put a pending probe write back while the person still exists (it is in its skeleton)
    crate::bodyscale::probe_clear();
    if let Some(mut c) = r.cur.take() {
        cleanup(&r.g, &mut c);
        if c.row.get("error") == "-" {
            c.row.set("error", "stopped");
        }
        write_line(&c.row.line());
    }
    log!("pedtest: stopped at {}/{}", r.at, r.list.len());
    format!("pedtest: stopped at {}/{} ({} with failures)", r.at, r.list.len(), r.broken)
}

pub fn running() -> bool {
    run_lock().is_some()
}

/// Unload (lib.rs ws_stop, before the script thread closes): end a running sweep and remove its person.
pub fn shutdown() {
    if run_lock().is_some() {
        log!("unload: {}", stop());
    }
}

/// Why the current person can no longer be used (None: still the same live entity). Pure part
/// of `gone`: `handle` the handle looks valid, `alive` DOES_ENTITY_EXIST, `ent` the entity
/// address cached at Settle (0 before), `now` what the handle resolves to now.
fn gone_why(handle: bool, alive: bool, ent: u64, now: Option<u64>) -> Option<&'static str> {
    if !handle {
        Some("no valid handle (0 or -1)")
    } else if !alive {
        Some("person gone (deleted or despawned)")
    } else if ent != 0 && now != Some(ent) {
        Some("entity address changed or out of reach")
    } else {
        None
    }
}

/// Checked before every stage that calls a native or reads the entity: a stale handle or a
/// freed entity address must never reach the game (crash c5169d, read of 0xffffffffffffffff).
fn gone(g: &Game, c: &Cur) -> Option<&'static str> {
    let handle = crate::people::handle_ok(c.ped);
    let alive = handle && crate::people::exists(c.ped);
    let now = if alive && c.ent != 0 { crate::outfit::entity_of(g, c.ped) } else { None };
    gone_why(handle, alive, c.ent, now)
}

/// The person vanished: drop every cached handle and entity address without any native on them.
fn forget(c: &mut Cur) {
    crate::bodyscale::probe_clear();
    crate::moves::pose_forget(c.ent);
    c.posed = false;
    if c.scene && crate::scene::has_cast(c.ped) {
        // scene::stop checks DOES_ENTITY_EXIST per cast member
        crate::scene::stop();
    }
    c.scene = false;
    crate::outfit::forget(c.ped);
    c.undressed = false;
    c.ent = 0;
}

/// Puts back whatever is still applied to the current person, then deletes it.
fn cleanup(g: &Game, c: &mut Cur) -> String {
    if let Some(why) = gone(g, c) {
        forget(c);
        return format!("{:?}", Some(format!("deleted (already gone: {why})")));
    }
    if c.posed {
        crate::moves::pose_stop(g, c.ent);
        c.posed = false;
    }
    if c.scene {
        if crate::scene::has_cast(c.ped) {
            crate::scene::stop();
        }
        c.scene = false;
    }
    if c.undressed {
        crate::outfit::dress_back(g, c.ped);
        c.undressed = false;
    }
    crate::people::delete(c.ped)
}

/// Worker tick: one step of the running sweep when it is due.
pub fn tick(_g: &Game) {
    // a step panicked last time (caught by lib.rs guard): end the sweep and delete its person
    // instead of running the same step again every tick
    if RUN.is_poisoned() {
        RUN.clear_poison();
        log!("pedtest: a step failed (panic, see above): {}", stop());
        return;
    }
    let mut s = run_lock();
    let Some(r) = s.as_mut() else { return };
    if Instant::now() < r.next {
        return;
    }
    if !step(r) {
        log!("pedtest: done, {} models, {} with failures, see {LOG_FILE}", r.list.len(), r.broken);
        crate::bodyscale::probe_clear();
        *s = None;
    }
}

fn later(r: &mut Run, stage: Stage, wait: Duration) {
    r.stage = stage;
    r.since = Instant::now();
    r.next = r.since + wait;
}

/// Runs the due stage; false when the list is done.
fn step(r: &mut Run) -> bool {
    let g = r.g;
    if let Some(col) = stage_col(r.stage)
        && let Some(c) = r.cur.as_ref()
        && let Some(why) = gone(&g, c)
    {
        let mut c = r.cur.take().expect("checked above");
        log!("pedtest: {} {why} before {col}, skipping the rest of its row", c.row.get("model"));
        c.row.fail(col, why);
        forget(&mut c);
        c.row.set("delete", "skip: already gone");
        finish(r, c.row);
        return true;
    }
    match r.stage {
        Stage::Spawn => {
            let Some(m) = r.list.get(r.at).cloned() else { return false };
            let mut row = Row::new(&m);
            match spawn(&g, m.key) {
                Ok(ped) => {
                    row.set("spawn", "pass");
                    r.cur = Some(Cur { ped, ent: 0, row, clothes: 0, undressed: false, posed: false, scene: false });
                    later(r, Stage::Settle, SETTLE);
                }
                Err(e) => {
                    row.fail("spawn", e);
                    finish(r, row);
                }
            }
        }
        Stage::Settle => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            match crate::outfit::entity_of(&g, c.ped) {
                Some(e) => {
                    c.ent = e;
                    c.row.set("entity", format!("pass {e:#x}"));
                    if crate::bodyscale::probe_start(&g, e) {
                        later(r, Stage::Probe, PROBE_POLL);
                    } else {
                        c.row.fail("skeleton", "skeleton hook off or not installed");
                        later(r, Stage::ClothesOff, STEP);
                    }
                }
                None => {
                    c.row.fail("entity", "spawned person not found within 100 m");
                    later(r, Stage::Delete, Duration::ZERO);
                }
            }
        }
        Stage::Probe => {
            let waited = r.since.elapsed();
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            match crate::bodyscale::probe_result() {
                Some(p) => {
                    let female = c.row.get("sex") == "female";
                    probe_row(&mut c.row, &p, female);
                    log!("pedtest: {} skeleton found by {}", c.row.get("model"), crate::bodyscale::probe_by());
                    crate::bodyscale::probe_clear();
                    later(r, Stage::ClothesOff, STEP);
                }
                None if waited > PROBE_WAIT => {
                    c.row.fail("skeleton", crate::bodyscale::probe_miss());
                    crate::bodyscale::probe_clear();
                    later(r, Stage::ClothesOff, STEP);
                }
                None => r.next = Instant::now() + PROBE_POLL,
            }
        }
        Stage::ClothesOff => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            c.clothes = crate::outfit::garment_count(&g, c.ent);
            c.row.set("clothes_before", c.clothes.to_string());
            if c.clothes == 0 {
                c.row.set("clothes_off", "skip: wears no pieces");
                later(r, Stage::Action, STEP);
            } else {
                let n = crate::outfit::undress(&g, c.ent, c.ped);
                c.undressed = n > 0;
                if n == 0 {
                    c.row.fail("clothes_off", "nothing removed (refused or not found)");
                    later(r, Stage::Action, STEP);
                } else {
                    c.row.set("clothes_off", format!("removed {n}"));
                    later(r, Stage::ClothesOn, STEP);
                }
            }
        }
        Stage::ClothesOn => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            let left = crate::outfit::garment_count(&g, c.ent);
            if left != 0 {
                c.row.fail("clothes_off", format!("removed some, {left} still worn"));
            } else {
                c.row.set("clothes_off", "pass");
            }
            let n = crate::outfit::dress_back(&g, c.ped);
            c.undressed = false;
            c.row.set("clothes_on", format!("put back {n}"));
            later(r, Stage::Action, STEP);
        }
        Stage::Action => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            if c.row.get("clothes_on").starts_with("put back") {
                let now = crate::outfit::garment_count(&g, c.ent);
                if now >= c.clothes {
                    c.row.set("clothes_on", "pass");
                } else {
                    c.row.fail("clothes_on", format!("{now} of {} pieces back", c.clothes));
                }
            }
            let out = crate::actions::run_on(&g, ACTION, c.ent);
            if out.ends_with(": 1 people") {
                c.row.set("action", format!("pass {ACTION}"));
            } else {
                c.row.fail("action", format!("{ACTION}: {out}"));
            }
            later(r, Stage::Pose, Duration::from_secs(2));
        }
        Stage::Pose => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            crate::actions::stop_on(&g, c.ent, true);
            match crate::moves::pose_start(&g, c.ent, POSE, 1.0) {
                Ok(()) if crate::moves::pose_of(c.ent).is_some() => {
                    c.posed = true;
                    c.row.set("pose", format!("pass {POSE}"));
                }
                Ok(()) => c.row.fail("pose", format!("{POSE}: started but not listed")),
                Err(e) => c.row.fail("pose", format!("{POSE}: {e}")),
            }
            later(r, Stage::Scene, Duration::from_secs(2));
        }
        Stage::Scene => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            if c.posed {
                crate::moves::pose_stop(&g, c.ent);
                c.posed = false;
            }
            if crate::scene::running() > 0 {
                c.row.set("scene", "skip: another scene is running");
                later(r, Stage::Skin, STEP);
            } else {
                let out = crate::scene::run_by_name(&g, &[SCENE, "near"]);
                c.scene = crate::scene::running() > 0;
                if crate::scene::has_cast(c.ped) {
                    c.row.set("scene", format!("pass {SCENE}"));
                } else {
                    c.row.fail("scene", format!("{SCENE}: not cast on this person ({out})"));
                }
                later(r, Stage::Skin, Duration::from_secs(3));
            }
        }
        Stage::Skin => {
            let Some(c) = r.cur.as_mut() else { return next_model(r) };
            if c.scene {
                crate::scene::stop();
                c.scene = false;
            }
            crate::actions::stop_on(&g, c.ent, true);
            let out = crate::bodyscale::skin_on(&g, c.ent, &["wet", "1"]);
            if out.contains("ok=true") {
                c.row.set("skin", "pass wet");
            } else {
                c.row.fail("skin", out);
            }
            later(r, Stage::Delete, STEP);
        }
        Stage::Delete => {
            let Some(mut c) = r.cur.take() else { return next_model(r) };
            let out = cleanup(&g, &mut c);
            if out.contains("deleted") && !out.contains("still") {
                c.row.set("delete", "pass");
            } else {
                c.row.fail("delete", out);
            }
            finish(r, c.row);
        }
    }
    true
}

/// The row column a stage fills in, for stages that use the spawned person (Spawn makes it,
/// Delete runs cleanup, which checks for itself).
fn stage_col(s: Stage) -> Option<&'static str> {
    match s {
        Stage::Spawn | Stage::Delete => None,
        Stage::Settle => Some("entity"),
        Stage::Probe => Some("skeleton"),
        Stage::ClothesOff => Some("clothes_off"),
        Stage::ClothesOn => Some("clothes_on"),
        Stage::Action => Some("action"),
        Stage::Pose => Some("pose"),
        Stage::Scene => Some("scene"),
        Stage::Skin => Some("skin"),
    }
}

fn next_model(r: &mut Run) -> bool {
    r.at += 1;
    // a delete only takes effect at the end of the game's frame and the model is released
    // after it: never spawn the next one within the next few frames
    later(r, Stage::Spawn, AFTER_DELETE);
    r.at < r.list.len()
}

fn finish(r: &mut Run, row: Row) {
    let bad = row.get("error") != "-";
    if bad {
        r.broken += 1;
    }
    log!("pedtest: {} {}", row.get("model"), if bad { row.get("error") } else { "all checks passed" });
    write_line(&row.line());
    r.cur = None;
    next_model(r);
}

fn spawn(g: &Game, key: u64) -> Result<[u64; 2], String> {
    let me = crate::game::player_ped(g)?;
    let p = crate::game::world_position(me).ok_or("no player position")?;
    let fw = crate::mem::read::<[f32; 2]>(me + 0x50).unwrap_or([0.0, 1.0]);
    let (x, y) = (p[0] + fw[0] * AHEAD, p[1] + fw[1] * AHEAD);
    let z = crate::spawn::ground_z(g, x, y, p[2] + 3.0).map_or(p[2], |z| z + 1.0);
    // face you
    let heading = (p[1] - y).atan2(p[0] - x).to_degrees() - 90.0;
    crate::people::spawn_at(g, key, [x, y, z], heading, 0)
}

/// Parts every human body has bones for; females also need the chest.
const BODY_PARTS: [usize; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

fn probe_row(row: &mut Row, p: &crate::bodyscale::PedProbe, female: bool) {
    if let Some(w) = p.why_not {
        row.fail("skeleton", w);
        return;
    }
    row.set("skeleton", "pass");
    let parts = crate::bodyscale::PARTS;
    row.set("bones", p.bones.iter().enumerate().filter(|(_, b)| **b != (0, 0)).map(|(i, b)| format!("{}={}+{}", parts[i].to_lowercase().replace(' ', ""), b.0, b.1)).collect::<Vec<_>>().join(","));
    let need = BODY_PARTS.iter().copied().chain(female.then_some(0));
    let missing: Vec<&str> = need.filter(|&i| p.bones.get(i).is_none_or(|b| b.0 == 0)).map(|i| parts[i]).collect();
    if missing.is_empty() {
        row.set("bones_missing", "pass");
    } else {
        row.fail("bones_missing", missing.join(","));
    }
    match p.write {
        "kept" => row.set("scale_write", "pass"),
        other => row.fail("scale_write", other),
    }
    let f = |x: f32| if x.is_finite() { format!("{x:.3}") } else { "-".into() };
    row.set("natural_chest", f(p.natural[0]));
    row.set("natural_butt", f(p.natural[1]));
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSV: &str = "# Ped/animal archetypes ...\n# hash64\tjoaat\tname\tsource\n\
05fe32fb3876d61d\t495cb6f6\ta_f_m_aa_corporate_formal_mixed_high_00\tpacks.rpf/x\n\
6db272cd165157fa\t11111111\ta_f_y_aa_localsexy_swim_athletic_mid_00\tpacks.rpf/x\n\
838ac83caf02aab8\t22222222\ta_f_x_aa_tourist_swim_xxl_mid_00\tpacks.rpf/x\n\
40022e97995816f1\t33333333\ta_f_y_aa_touristglam_sexy_heavy_mid_00\tpacks.rpf/x\n\
41e316b4ba5c867b\t44444444\ta_f_y_aa_sugarbaby_beachpop_mixed_high_00\tpacks.rpf/x\n\
1000000000000001\t55555555\ta_m_y_aa_gym_sport_athletic_mid_00\tpacks.rpf/x\n\
1000000000000002\t66666666\ta_m_o_aa_retiree_casual_mixed_low_00\tpacks.rpf/x\n\
1000000000000003\t77777777\ta_m_x_aa_trucker_casual_xxl_low_00\tpacks.rpf/x\n\
1000000000000004\t88888888\ta_c_dog_mixed_00\tpacks.rpf/x\n\
1000000000000005\t99999999\ta_m_y_aa_kid_casual_mixed_low_00\tpacks.rpf/x\n\
1000000000000006\taaaaaaaa\tcs_mandy\tpacks.rpf/x\n\
1000000000000007\tbbbbbbbb\ts_f_x_pg_stripclubbarstaff_00\tpacks.rpf/x\n\
1000000000000008\tcccccccc\t?\tpacks.rpf/x\n\
1000000000000009\tdddddddd\tplayer_story000_01\tpacks.rpf/x\n\
100000000000000a\teeeeeeee\ta_f_y_aa_odd_outfit_kl_mid_00\tpacks.rpf/x\n\
zzzz\t00000000\ta_f_y_aa_bad_key_mixed_mid_00\tpacks.rpf/x\n";

    #[test]
    fn classify_reads_sex_age_build() {
        assert_eq!(classify("a_f_y_aa_localsexy_swim_athletic_mid_00"), Some((Sex::Female, 'y', "athletic")));
        assert_eq!(classify("a_m_o_aa_retiree_casual_mixed_low_00"), Some((Sex::Male, 'o', "mixed")));
        assert_eq!(classify("a_f_x_aa_trailerpark_casual_xxl_low_00"), Some((Sex::Female, 'x', "xxl")));
        assert_eq!(classify("a_f_y_aa_odd_outfit_kl_mid_00"), Some((Sex::Female, 'y', "other")));
        // not ambient adult humans
        for n in ["a_c_dog_mixed_00", "cs_mandy", "s_f_x_pg_stripclubdancers_00", "?", "player_story000_01", "a_m_y_aa_kid_casual_mixed_low_00", "a_f_q_aa_x_y_mixed_mid_00", "a_f_y"] {
            assert_eq!(classify(n), None, "{n}");
        }
    }

    #[test]
    fn parse_keeps_only_ambient_adults() {
        let m = parse_models(TSV);
        let names: Vec<&str> = m.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "a_f_m_aa_corporate_formal_mixed_high_00",
                "a_f_y_aa_localsexy_swim_athletic_mid_00",
                "a_f_x_aa_tourist_swim_xxl_mid_00",
                "a_f_y_aa_touristglam_sexy_heavy_mid_00",
                "a_f_y_aa_sugarbaby_beachpop_mixed_high_00",
                "a_m_y_aa_gym_sport_athletic_mid_00",
                "a_m_o_aa_retiree_casual_mixed_low_00",
                "a_m_x_aa_trucker_casual_xxl_low_00",
                "a_f_y_aa_odd_outfit_kl_mid_00",
            ]
        );
        assert_eq!(m[0].key, 0x05fe_32fb_3876_d61d);
        assert_eq!(m[0].joaat, 0x495c_b6f6);
        assert_eq!((m[0].sex, m[0].age, m[0].build), (Sex::Female, 'm', "mixed"));
    }

    #[test]
    fn pick_filters_caps_and_varies_builds() {
        let m = parse_models(TSV);
        let f = pick(&m, 10, Some(Sex::Female), 7);
        assert_eq!(f.len(), 6);
        assert!(f.iter().all(|x| x.sex == Sex::Female));
        // the first four cover four different builds before any repeats
        let mut b: Vec<&str> = f.iter().take(4).map(|x| x.build).collect();
        b.sort_unstable();
        b.dedup();
        assert_eq!(b.len(), 4);
        let males = pick(&m, 2, Some(Sex::Male), 7);
        assert_eq!(males.len(), 2);
        assert!(males.iter().all(|x| x.sex == Sex::Male));
        // any: both sexes in a short run, no model twice
        let any = pick(&m, 4, None, 1);
        assert!(any.iter().any(|x| x.sex == Sex::Female) && any.iter().any(|x| x.sex == Sex::Male));
        let mut keys: Vec<u64> = pick(&m, 100, None, 3).iter().map(|x| x.key).collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!((n, keys.len()), (9, 9));
        assert!(pick(&m, 0, None, 1).is_empty());
    }

    #[test]
    fn pick_is_repeatable_by_seed_and_capped() {
        let many: Vec<Model> = (0..200u64).map(|i| Model { key: i + 1, joaat: 0, name: format!("a_f_y_aa_m{i}_x_mixed_mid_00"), sex: Sex::Female, age: 'y', build: "mixed" }).collect();
        assert_eq!(pick(&many, 1000, None, 5).len(), MAX_N);
        assert_eq!(pick(&many, 10, None, 5), pick(&many, 10, None, 5));
        assert_ne!(pick(&many, 10, None, 5), pick(&many, 10, None, 6));
    }

    #[test]
    fn a_poisoned_run_still_stops() {
        // a step that panicked while holding RUN must not make stop / unload panic as well
        let _ = std::thread::spawn(|| {
            let _held = RUN.lock();
            panic!("test: a step panics");
        })
        .join();
        assert!(RUN.is_poisoned());
        assert!(run_lock().is_none());
        assert_eq!(stop(), "pedtest: not running");
        shutdown();
        RUN.clear_poison();
    }

    #[test]
    fn row_matches_header() {
        let m = parse_models(TSV).remove(0);
        let mut r = Row::new(&m);
        r.set("spawn", "pass");
        r.fail("skin", "bad\tvalue\nhere");
        r.fail("pose", "second");
        let line = r.line();
        assert_eq!(line.split('\t').count(), HEADER.len());
        assert!(!line.contains('\n'));
        assert_eq!(r.get("error"), "skin: bad value here");
        assert_eq!(r.get("pose"), "fail: second");
        assert_eq!(r.get("model"), "a_f_m_aa_corporate_formal_mixed_high_00");
    }

    fn probe(why_not: Option<&'static str>, write: &'static str, found: &[usize]) -> crate::bodyscale::PedProbe {
        let mut bones = vec![(0, 0); crate::bodyscale::PARTS.len()];
        for &i in found {
            bones[i] = (1, 2);
        }
        crate::bodyscale::PedProbe { why_not, bones, write, natural: [1.25, f32::NAN] }
    }

    #[test]
    fn probe_row_grades_skeleton_bones_and_write() {
        let m = parse_models(TSV).remove(0);
        // everything there on a woman (chest included)
        let mut r = Row::new(&m);
        let all: Vec<usize> = (0..=10).collect();
        probe_row(&mut r, &probe(None, "kept", &all), true);
        assert_eq!((r.get("skeleton"), r.get("bones_missing"), r.get("scale_write"), r.get("error")), ("pass", "pass", "pass", "-"));
        assert_eq!((r.get("natural_chest"), r.get("natural_butt")), ("1.250", "-"));
        assert!(r.get("bones").starts_with("chest=1+2,stomach=1+2,"), "{}", r.get("bones"));
        assert!(r.get("bones").contains("upperarms=1+2"), "spaces dropped from part names");
        // a man needs no chest bone; a woman does
        let no_chest: Vec<usize> = (1..=10).collect();
        let mut r = Row::new(&m);
        probe_row(&mut r, &probe(None, "kept", &no_chest), false);
        assert_eq!(r.get("bones_missing"), "pass");
        let mut r = Row::new(&m);
        probe_row(&mut r, &probe(None, "kept", &no_chest), true);
        assert_eq!(r.get("bones_missing"), "fail: Chest");
        assert_eq!(r.get("error"), "bones_missing: Chest");
        // a refused write fails its column; the first failure stays the row's error
        let mut r = Row::new(&m);
        probe_row(&mut r, &probe(None, "not kept", &[1, 2]), false);
        assert!(r.get("bones_missing").starts_with("fail: Thighs,Calves"));
        assert_eq!(r.get("scale_write"), "fail: not kept");
        assert!(r.get("error").starts_with("bones_missing: "));
        // no skeleton: only that column, nothing else is filled in
        let mut r = Row::new(&m);
        probe_row(&mut r, &probe(Some("no skeleton"), "kept", &all), true);
        assert_eq!((r.get("skeleton"), r.get("bones"), r.get("scale_write")), ("fail: no skeleton", "-", "-"));
    }

    #[test]
    fn gone_why_catches_stale_people() {
        assert_eq!(gone_why(true, true, 0, None), None, "before Settle no address is cached");
        assert_eq!(gone_why(true, true, 0x10, Some(0x10)), None);
        assert!(gone_why(false, true, 0x10, Some(0x10)).is_some_and(|w| w.contains("handle")));
        assert!(gone_why(true, false, 0x10, Some(0x10)).is_some_and(|w| w.contains("gone")));
        assert!(gone_why(true, true, 0x10, Some(0x20)).is_some());
        assert!(gone_why(true, true, 0x10, None).is_some());
    }

    #[test]
    fn handles_zero_and_minus_one_are_refused() {
        use crate::people::handle_ok;
        assert!(!handle_ok([0, 0]));
        assert!(!handle_ok([u64::MAX, 0]));
        assert!(!handle_ok([u64::MAX, u64::MAX]));
        assert!(!handle_ok([0xffff_ffff, 0]));
        assert!(handle_ok([0x1234, 0]));
        assert!(handle_ok([0x0001_0203, 7]));
    }

    #[test]
    fn every_person_stage_has_a_column() {
        for s in [Stage::Settle, Stage::Probe, Stage::ClothesOff, Stage::ClothesOn, Stage::Action, Stage::Pose, Stage::Scene, Stage::Skin] {
            let col = stage_col(s).expect("stage uses the person");
            assert!(HEADER.contains(&col), "{col}");
        }
        assert_eq!((stage_col(Stage::Spawn), stage_col(Stage::Delete)), (None, None));
    }

    #[test]
    fn row_new_fills_the_model_columns() {
        let m = Model { key: 0xab, joaat: 0x1f, name: "a_m_y_aa_x_y_athletic_mid_00".into(), sex: Sex::Male, age: 'y', build: "athletic" };
        let r = Row::new(&m);
        assert_eq!((r.get("hash64"), r.get("joaat"), r.get("sex"), r.get("age"), r.get("build")), ("00000000000000ab", "0000001f", "male", "y", "athletic"));
        assert!(r.get("time").parse::<u64>().is_ok_and(|t| t > 1_600_000_000));
        assert_eq!(r.get("error"), "-");
        assert_eq!(r.get("no such column"), "");
    }

    #[test]
    fn xorshift_never_sticks_at_zero() {
        // pick turns a zero state into 1: from there the sequence never returns to 0
        let mut s = 1u64;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..1000 {
            let v = xorshift(&mut s);
            assert_ne!(v, 0);
            assert!(seen.insert(v), "no repeat in 1000 steps");
        }
        // seed 0x9E37_79B9_7F4A_7C15 cancels the mixing constant: pick must still shuffle
        let many: Vec<Model> = (0..20u64).map(|i| Model { key: i + 1, joaat: 0, name: String::new(), sex: Sex::Female, age: 'y', build: "mixed" }).collect();
        assert_eq!(pick(&many, 20, None, 0x9E37_79B9_7F4A_7C15).len(), 20);
    }

    #[test]
    fn real_list_has_both_sexes_and_several_builds() {
        let Ok(text) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lists-extract/out/ped-models.tsv")) else { return };
        let m = parse_models(&text);
        assert!(m.iter().any(|x| x.sex == Sex::Female) && m.iter().any(|x| x.sex == Sex::Male));
        let mut b: Vec<&str> = m.iter().map(|x| x.build).collect();
        b.sort_unstable();
        b.dedup();
        assert!(b.len() >= 4, "{b:?}");
        assert!(m.iter().all(|x| x.name.starts_with("a_f_") || x.name.starts_with("a_m_")));
    }
}
