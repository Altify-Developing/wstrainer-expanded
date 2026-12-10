// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 4 (ids 4440..4480, its own block; menu.rs dispatch): run and swim speed
//! sliders for the existing Fast run and Fast swim switches; the clock set to the minute, stepped
//! by the hour and frozen from chat; named saved positions (`named-positions.txt`); favourite
//! vehicles with their look (`favourite-vehicles.txt`).
//! Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` so chat commands can call it.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::native;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const BASE: usize = 4440;
/// Fast run speed (slider; saved): how fast the Fast run switch (toggles.rs) makes you run.
pub const RUN_SPEED: usize = BASE;
/// Fast swim speed (slider; saved): how fast the Fast swim switch (playerx.rs) makes you swim.
pub const SWIM_SPEED: usize = BASE + 1;
/// The rows of the Named positions section.
pub const POS_IDS: [usize; 1 + POS_ROWS] = {
    let mut v = [POS_SAVE; 1 + POS_ROWS];
    let mut i = 1;
    while i < v.len() {
        v[i] = POS0 + i - 1;
        i += 1;
    }
    v
};
/// The clock one hour forward / back.
pub const CLOCK_FWD: usize = BASE + 2;
pub const CLOCK_BACK: usize = BASE + 3;
/// Named positions (section Teleport > Named positions): save where you stand under a new name,
/// then one row per saved name (the first POS_ROWS by name; hidden when empty).
pub const POS_SAVE: usize = BASE + 4;
pub const POS0: usize = BASE + 5;
pub const POS_ROWS: usize = 12;
/// Favourite vehicles (section Vehicles > Favourite vehicles): add the car you are in or next to,
/// then one row per favourite (the first FAV_ROWS by name; hidden when empty).
pub const FAV_ADD: usize = POS0 + POS_ROWS;
pub const FAV0: usize = FAV_ADD + 1;
pub const FAV_ROWS: usize = 12;
pub const END: usize = FAV0 + FAV_ROWS;
pub const IDS: [usize; END - BASE] = {
    let mut v = [0; END - BASE];
    let mut i = 0;
    while i < v.len() {
        v[i] = BASE + i;
        i += 1;
    }
    v
};
/// The rows of the Favourite vehicles section.
pub const FAV_IDS: [usize; 1 + FAV_ROWS] = {
    let mut v = [FAV_ADD; 1 + FAV_ROWS];
    let mut i = 1;
    while i < v.len() {
        v[i] = FAV0 + i - 1;
        i += 1;
    }
    v
};

// natives (natives-gta6-merged.json), all already used in worldx.rs / player.rs
const SET_CLOCK_TIME: u64 = 0x04D2_1127_C5AD_3A60;
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const GET_CLOCK_MINUTES: u64 = 0x47DC_2440_B1E9_DDCE;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
/// A typed step is at most a day.
const DAY_MIN: i32 = 24 * 60;

/// Run multipliers Fast run writes. The game's own is 1.0; the put-back on off and unload clamps
/// to 0..2, so 2.0 is the most the slider gives. 1.5 is what Fast run always used.
const RUN_SPEEDS: [f32; 5] = [1.1, 1.25, 1.5, 1.75, 2.0];
const RUN_DEFAULT: usize = 2;
/// Swim move rates Fast swim sets while you swim. 1.8 is what Fast swim always used.
const SWIM_SPEEDS: [f32; 5] = [1.2, 1.5, 1.8, 2.1, 2.4];
const SWIM_DEFAULT: usize = 2;
static RUN_K: AtomicUsize = AtomicUsize::new(RUN_DEFAULT);
static SWIM_K: AtomicUsize = AtomicUsize::new(SWIM_DEFAULT);

// ---------- run and swim speed ----------

/// The run multiplier Fast run writes (toggles.rs run_tick).
pub(crate) fn run_mult() -> f32 {
    RUN_SPEEDS[RUN_K.load(Ordering::Relaxed) % RUN_SPEEDS.len()]
}

/// The move rate Fast swim sets (playerx.rs frame).
pub(crate) fn swim_rate() -> f32 {
    SWIM_SPEEDS[SWIM_K.load(Ordering::Relaxed) % SWIM_SPEEDS.len()]
}

fn times(x: f32) -> String {
    let s = format!("{x:.2}");
    format!("{}x", s.trim_end_matches('0').trim_end_matches('.'))
}

/// The step a typed speed picks: `1.5`, `1.5x`; only a speed inside the slider's range (a little
/// slack for rounding) counts, then the nearest step.
fn speed_step(steps: &[f32], arg: &str) -> Option<usize> {
    let x = arg.trim().trim_end_matches(['x', 'X']).trim().parse::<f32>().ok().filter(|x| x.is_finite())?;
    let (lo, hi) = (steps[0], steps[steps.len() - 1]);
    if x < lo - 0.01 || x > hi + 0.01 {
        return None;
    }
    (0..steps.len()).min_by(|&a, &b| (steps[a] - x).abs().total_cmp(&(steps[b] - x).abs()))
}

/// `/runspeed [x]` and `/swimspeed [x]`: nothing shows the speed.
pub fn speed_cmd(swim: bool, arg: &str) -> String {
    let (steps, k, row) = if swim { (&SWIM_SPEEDS[..], &SWIM_K, SWIM_SPEED) } else { (&RUN_SPEEDS[..], &RUN_K, RUN_SPEED) };
    if arg.trim().is_empty() {
        return label(row);
    }
    match speed_step(steps, arg) {
        Some(i) => {
            k.store(i, Ordering::Relaxed);
            label(row)
        }
        None => format!("usage: /{} [{}-{}]", if swim { "swimspeed" } else { "runspeed" }, times(steps[0]), times(steps[steps.len() - 1])),
    }
}

// ---------- clock ----------

#[derive(Debug, PartialEq)]
enum Clock {
    Show,
    /// hour, minute
    Set(u32, u32),
    /// minutes forward (negative: back)
    Step(i32),
    Freeze(bool),
}

/// `/time` words: nothing shows the time; `7`, `7:30`, `07:05` set it; `+1h`, `-2h`, `+30m`,
/// `-1h30m` step it; `freeze on|off`.
fn parse_clock(args: &[&str]) -> Option<Clock> {
    match args {
        [] => Some(Clock::Show),
        ["freeze" | "stop" | "pause", w] => match *w {
            "on" | "1" => Some(Clock::Freeze(true)),
            "off" | "0" => Some(Clock::Freeze(false)),
            _ => None,
        },
        [w] if w.starts_with(['+', '-']) => parse_step(w).map(Clock::Step),
        [w] => {
            let (h, m) = w.split_once(':').unwrap_or((w, "0"));
            let digits = |t: &str| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
            if !digits(h) || !digits(m) {
                return None;
            }
            let h = h.parse::<u32>().ok().filter(|&h| h < 24)?;
            let m = m.parse::<u32>().ok().filter(|&m| m < 60)?;
            Some(Clock::Set(h, m))
        }
        _ => None,
    }
}

/// `+1h`, `-2h`, `+30m`, `+1h30m` (also `+1`, read as hours): signed minutes, at most a day.
fn parse_step(w: &str) -> Option<i32> {
    let (sign, t) = match w.split_at(1) {
        ("+", t) => (1, t),
        ("-", t) => (-1, t),
        _ => return None,
    };
    let (mut total, mut num, mut any) = (0i32, String::new(), false);
    for c in t.chars() {
        match c {
            '0'..='9' => num.push(c),
            'h' | 'm' if !num.is_empty() => {
                let n = num.parse::<i32>().ok()?;
                total = total.checked_add(if c == 'h' { n.checked_mul(60)? } else { n })?;
                num.clear();
                any = true;
            }
            _ => return None,
        }
    }
    if !num.is_empty() {
        // a bare number at the end: hours when it is the only part, else not understood
        if any {
            return None;
        }
        total = num.parse::<i32>().ok()?.checked_mul(60)?;
    } else if !any {
        return None;
    }
    (total > 0 && total <= DAY_MIN).then_some(sign * total)
}

/// The clock `delta` minutes on from h:m, going round the day.
fn add_minutes(h: u32, m: u32, delta: i32) -> (u32, u32) {
    let t = (i64::from(h % 24) * 60 + i64::from(m % 60) + i64::from(delta)).rem_euclid(i64::from(DAY_MIN)) as u32;
    (t / 60, t % 60)
}

fn hhmm(h: u32, m: u32) -> String {
    format!("{h:02}:{m:02}")
}

/// The game's clock now (script thread), if it answers.
fn clock_now() -> Option<(u32, u32)> {
    crate::scriptthread::call(|| {
        let at = |id| native(id, &[]).map(|r| r[0] as u32);
        Some((at(GET_CLOCK_HOURS)?, at(GET_CLOCK_MINUTES)?))
    })
    .flatten()
    .filter(|&(h, m)| h < 24 && m < 60)
}

/// Sets the clock to h:m (or steps it from the time now). Lock time at holds the clock at its
/// hour, so nothing is set while it is on.
fn set_clock(g: &Game, to: Result<(u32, u32), i32>) -> String {
    if crate::worldx::time_locked() {
        return tr("Lock time at holds the clock: set it to off first (World)").into();
    }
    let (h, m) = match to {
        Ok(hm) => hm,
        Err(delta) => match clock_now() {
            Some((h, m)) => add_minutes(h, m, delta),
            None => return tr("could not read the clock").into(),
        },
    };
    let ok = crate::scriptthread::call(move || native(SET_CLOCK_TIME, &[u64::from(h), u64::from(m), 0, 0]).is_some()).unwrap_or(false);
    if !ok {
        // the menu's hour row's way when the command does not run (whole hours only)
        crate::player::set_time(g, h as i32);
        return format!("{}: {}", tr("Clock"), hhmm(h, 0));
    }
    format!("{}: {}", tr("Clock"), hhmm(h, m))
}

/// `/time [<hh[:mm]>|+1h|-1h|freeze on|off]`.
pub fn time_cmd(g: &Game, args: &[&str]) -> String {
    let Some(c) = parse_clock(args) else { return "usage: /time <hh[:mm]> | +1h | -1h | +30m | freeze on|off (nothing shows the time)".into() };
    match c {
        Clock::Show => {
            let now = clock_now().map_or_else(|| "?".into(), |(h, m)| hhmm(h, m));
            format!("{}: {now}; {}: {}", tr("Clock"), tr("Freeze time of day"), crate::worldx::on_off(crate::toggles::is_on(crate::toggles::FREEZE)))
        }
        Clock::Set(h, m) => set_clock(g, Ok((h, m))),
        Clock::Step(d) => set_clock(g, Err(d)),
        Clock::Freeze(on) => {
            if crate::toggles::is_on(crate::toggles::FREEZE) != on {
                crate::toggles::toggle(crate::toggles::FREEZE);
            }
            format!("{}: {}", tr("Freeze time of day"), crate::worldx::on_off(on))
        }
    }
}

// ---------- named lists (positions, favourite vehicles, macros) ----------

/// Names are 1..=NAME_MAX letters, digits, spaces, `_`, `-` or `.`, not only spaces.
const NAME_MAX: usize = 24;

fn valid_name(n: &str) -> bool {
    let n = n.trim();
    !n.is_empty() && n.chars().count() <= NAME_MAX && n.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
}

/// The entry whose name is `q` (case, spaces and signs ignored, as the chat compares names).
fn exact<T>(list: &[(String, T)], q: &str) -> Option<usize> {
    let q = crate::chat::norm(q);
    (!q.is_empty()).then(|| list.iter().position(|e| crate::chat::norm(&e.0) == q)).flatten()
}

/// The entry `q` names for a command that moves you or spawns: as /tp, the exact name, else the
/// one name that starts with it, else the one that contains it; Err holds the closest names.
fn pick<T>(list: &[(String, T)], q: &str) -> Result<usize, Vec<String>> {
    let names: Vec<&str> = list.iter().map(|e| e.0.as_str()).collect();
    crate::chat::strict_match(&names, q).map_err(|c| c.into_iter().map(|i| names[i].to_string()).collect())
}

/// A file beside the settings as text; a missing file is empty, bad bytes are replaced. Err when
/// it is there but cannot be read (it is then never written over).
fn read_file(name: &str) -> Result<String, ()> {
    let Some(p) = crate::log::beside(name) else { return Ok(String::new()) };
    match std::fs::read(&p) {
        Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err(()),
    }
}

fn write_file(name: &str, text: &str) -> bool {
    let Some(p) = crate::log::beside(name) else { return false };
    let ok = std::fs::write(&p, text).is_ok();
    if !ok {
        crate::log!("trainerq: could not write {}", p.display());
    }
    ok
}

/// The two names of `/pos rename <old> <new>`: words, a quoted part being one word.
fn two_names(rest: &str) -> Option<(String, String)> {
    match crate::chat::split_args(rest).as_slice() {
        [a, b] => Some((a.trim().to_string(), b.trim().to_string())),
        _ => None,
    }
}

/// The text after the first word of `rest` (the verb), case kept, quotes around it dropped.
fn after_verb(rest: &str) -> &str {
    let t = rest.trim_start();
    let t = t.split_once(char::is_whitespace).map_or("", |(_, r)| r).trim();
    t.strip_prefix('"').and_then(|x| x.strip_suffix('"')).filter(|x| !x.contains('"')).unwrap_or(t)
}

fn closest_text(c: &[String]) -> String {
    if c.is_empty() { tr("none saved").into() } else { c.join(", ") }
}

// ---------- named positions ----------

const POS_FILE: &str = "named-positions.txt";
const POS_MAX: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    p: [f32; 3],
    /// the game's own heading, as GET_ENTITY_HEADING gives it (radians)
    heading: f32,
    car: bool,
}

/// The saved positions, sorted by name; read from the file once (None = read it next time).
static POSITIONS: Mutex<Option<Vec<(String, Spot)>>> = Mutex::new(None);

fn spot_line(name: &str, s: &Spot) -> String {
    format!("{}\t{}\t{}\t{}\t{}\t{}", name.trim(), s.p[0], s.p[1], s.p[2], s.heading, u8::from(s.car))
}

fn spot_of(line: &str) -> Option<(String, Spot)> {
    let w: Vec<&str> = line.split('\t').collect();
    let [name, x, y, z, h, car] = w.as_slice() else { return None };
    let n: Vec<f32> = [x, y, z, h].iter().map(|v| v.trim().parse::<f32>()).collect::<Result<_, _>>().ok()?;
    (valid_name(name) && n.iter().all(|v| v.is_finite())).then(|| (name.trim().to_string(), Spot { p: [n[0], n[1], n[2]], heading: n[3], car: car.trim() == "1" }))
}

/// The file's lines, first of each name kept, sorted by name, at most POS_MAX.
fn spots_of(text: &str) -> Vec<(String, Spot)> {
    let mut v: Vec<(String, Spot)> = Vec::new();
    for e in text.lines().filter_map(spot_of) {
        if exact(&v, &e.0).is_none() && v.len() < POS_MAX {
            v.push(e);
        }
    }
    v.sort_by_key(|e| e.0.to_lowercase());
    v
}

fn with_positions<R>(f: impl FnOnce(&mut Vec<(String, Spot)>) -> R) -> R {
    let mut g = POSITIONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let v = g.get_or_insert_with(|| spots_of(&read_file(POS_FILE).unwrap_or_default()));
    f(v)
}

/// Writes the list; refused when the file is there but unreadable (it would lose the others).
fn save_positions(v: &[(String, Spot)]) -> bool {
    if read_file(POS_FILE).is_err() {
        return false;
    }
    let text: String = v.iter().map(|(n, s)| spot_line(n, s) + "\n").collect();
    write_file(POS_FILE, &text)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Put {
    Added,
    Replaced,
    Full,
}

/// Adds or replaces (same name) a saved entry, keeping the list sorted.
fn put<T>(v: &mut Vec<(String, T)>, name: &str, t: T, max: usize) -> Put {
    if let Some(i) = exact(v, name) {
        v[i] = (name.trim().to_string(), t);
        return Put::Replaced;
    }
    if v.len() >= max {
        return Put::Full;
    }
    v.push((name.trim().to_string(), t));
    v.sort_by_key(|e| e.0.to_lowercase());
    Put::Added
}

/// The first `Spot <n>` name not taken.
fn free_spot_name<T>(v: &[(String, T)]) -> String {
    (1..).map(|n| format!("Spot {n}")).find(|n| exact(v, n).is_none()).unwrap_or_default()
}

/// Where you are: the car you are in (its position and heading) or you.
fn here(g: &Game) -> Option<Spot> {
    let ped = crate::game::player_ped(g).ok()?;
    let (e, car) = crate::menu::carried(g, ped);
    let p = crate::game::world_position(e)?;
    let heading = crate::scriptthread::entity_cmd(g.base, e, GET_ENTITY_HEADING, &[]).map_or(0.0, |r| f32::from_bits(r[0] as u32));
    Some(Spot { p, heading: if heading.is_finite() { heading } else { 0.0 }, car })
}

/// `/pos save <name>` (and the menu's save row with a free `Spot <n>` name).
pub fn pos_save(g: &Game, name: &str) -> String {
    if !valid_name(name) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    let Some(s) = here(g) else { return tr("no player").into() };
    let r = with_positions(|v| {
        let r = put(v, name, s, POS_MAX);
        (r, r != Put::Full && save_positions(v))
    });
    match r {
        (Put::Full, _) => tr("50 positions are saved: /pos del one first").into(),
        (_, false) => tr("could not write the file").into(),
        (r, true) => format!("{} {}: {:.0}, {:.0}, {:.0}{}", if r == Put::Replaced { tr("replaced") } else { tr("saved") }, name.trim(), s.p[0], s.p[1], s.p[2], if s.car { format!(" {}", tr("(car)")) } else { String::new() }),
    }
}

/// Teleports to a saved spot: in a vehicle with it (held, set down on the floor there and on its
/// wheels, as the landmarks and /tpv do), on foot to the point, facing the saved way.
fn go_spot(g: &Game, name: &str, s: Spot) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return tr("no player").into() };
    let (e, car) = crate::menu::carried(g, ped);
    let ok = if car {
        crate::tpx::move_vehicle(g, e, s.p, Some(s.heading.to_degrees().rem_euclid(360.0)))
    } else {
        let ok = crate::spawn::teleport(g, e, s.p);
        if ok {
            crate::scriptthread::entity_cmd(g.base, e, SET_ENTITY_HEADING, &[u64::from(s.heading.to_bits())]);
        }
        ok
    };
    if !ok {
        return tr("teleport failed").into();
    }
    crate::log!("trainerq: to named position {name} {:.0}, {:.0}, {:.0} (car {car})", s.p[0], s.p[1], s.p[2]);
    format!("{} {name}{}", tr("at"), if car { tr(", with your car") } else { "" })
}

/// `/pos go <name>`: a typo goes nowhere and lists the closest names.
pub fn pos_go(g: &Game, q: &str) -> String {
    let r = with_positions(|v| pick(v, q).map(|i| v[i].clone()));
    match r {
        Ok((name, s)) => go_spot(g, &name, s),
        Err(c) => format!("{} {q}; {}: {}", tr("no position named"), tr("closest"), closest_text(&c)),
    }
}

pub fn pos_list() -> String {
    with_positions(|v| {
        if v.is_empty() {
            return tr("no named positions (/pos save <name>)").into();
        }
        format!("{} {}: {}", v.len(), tr("named positions"), v.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join(", "))
    })
}

/// `/pos del <name>`: the exact name only (a prefix could remove the wrong one).
pub fn pos_del(q: &str) -> String {
    let r = with_positions(|v| match exact(v, q) {
        Some(i) => {
            let n = v.remove(i).0;
            Ok((n, save_positions(v)))
        }
        None => Err(pick(v, q).err().unwrap_or_default()),
    });
    match r {
        Ok((n, true)) => format!("{}: {n}", tr("removed")),
        Ok((_, false)) => tr("could not write the file").into(),
        Err(c) => format!("{} {q}; {}: {}", tr("no position named"), tr("closest"), closest_text(&c)),
    }
}

/// `/pos rename <old> <new>`: exact old name; the new one must be free.
pub fn pos_rename(old: &str, new: &str) -> String {
    if !valid_name(new) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    let r = with_positions(|v| {
        let Some(i) = exact(v, old) else { return Err(Some(pick(v, old).err().unwrap_or_default())) };
        if exact(v, new).is_some_and(|j| j != i) {
            return Err(None);
        }
        v[i].0 = new.trim().to_string();
        v.sort_by_key(|e| e.0.to_lowercase());
        Ok(save_positions(v))
    });
    match r {
        Ok(true) => format!("{old} -> {}", new.trim()),
        Ok(false) => tr("could not write the file").into(),
        Err(None) => tr("that name is taken").into(),
        Err(Some(c)) => format!("{} {old}; {}: {}", tr("no position named"), tr("closest"), closest_text(&c)),
    }
}

const POS_USAGE: &str = "usage: /pos save|go|del <name>, /pos rename <old> <new> (quote names with spaces), /pos list";

/// `/pos ...` with `rest` as typed (case kept).
pub fn pos_cmd(g: &Game, rest: &str) -> String {
    let verb = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let name = after_verb(rest);
    match verb.as_str() {
        "" | "list" => pos_list(),
        "save" | "add" | "set" if !name.is_empty() => pos_save(g, name),
        "go" | "tp" | "to" if !name.is_empty() => pos_go(g, name),
        "del" | "delete" | "remove" | "rm" if !name.is_empty() => pos_del(name),
        "rename" | "mv" => match two_names(after_verb_raw(rest)) {
            Some((a, b)) => pos_rename(&a, &b),
            None => POS_USAGE.into(),
        },
        _ => POS_USAGE.into(),
    }
}

/// The text after the verb, untouched (for commands that split it themselves).
fn after_verb_raw(rest: &str) -> &str {
    rest.trim_start().split_once(char::is_whitespace).map_or("", |(_, r)| r)
}

// ---------- favourite vehicles ----------

const FAV_FILE: &str = "favourite-vehicles.txt";
const FAV_MAX: usize = 30;

#[derive(Clone, Debug, PartialEq)]
struct Fav {
    /// model, paint, finish, model name and fitted items, as the saved vehicle slots keep them
    look: crate::vehx::Preset,
    plate: Option<String>,
}

/// The favourites, sorted by name; read from the file once (None = read it next time).
static FAVS: Mutex<Option<Vec<(String, Fav)>>> = Mutex::new(None);

fn no_tabs(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn fav_line(name: &str, f: &Fav) -> String {
    let items: Vec<String> = f.look.items.iter().map(|i| format!("{i:08x}")).collect();
    format!("{}\t{:016x}\t{:08x}\t{:08x}\t{}\t{}\t{}", name.trim(), f.look.model, f.look.paint, f.look.finish, no_tabs(&f.look.name), if items.is_empty() { "-".into() } else { items.join(",") }, f.plate.as_deref().map_or_else(|| "-".to_string(), no_tabs))
}

fn fav_of(line: &str) -> Option<(String, Fav)> {
    let w: Vec<&str> = line.split('\t').collect();
    let [name, model, paint, finish, mname, items, plate] = w.as_slice() else { return None };
    let items = match items.trim() {
        "-" | "" => Vec::new(),
        t => t.split(',').map(|x| u32::from_str_radix(x.trim(), 16)).collect::<Result<_, _>>().ok()?,
    };
    let model = u64::from_str_radix(model.trim(), 16).ok().filter(|&m| m != 0)?;
    let plate = match *plate {
        "-" | "" => None,
        p => Some(p.to_string()).filter(|p| crate::vehlooks::plate_bytes(p).is_ok()),
    };
    let look = crate::vehx::Preset { model, paint: u32::from_str_radix(paint.trim(), 16).ok()?, finish: u32::from_str_radix(finish.trim(), 16).ok()?, name: mname.trim().to_string(), items };
    (valid_name(name) && !look.name.is_empty()).then(|| (name.trim().to_string(), Fav { look, plate }))
}

fn favs_of(text: &str) -> Vec<(String, Fav)> {
    let mut v: Vec<(String, Fav)> = Vec::new();
    for e in text.lines().filter_map(fav_of) {
        if exact(&v, &e.0).is_none() && v.len() < FAV_MAX {
            v.push(e);
        }
    }
    v.sort_by_key(|e| e.0.to_lowercase());
    v
}

fn with_favs<R>(f: impl FnOnce(&mut Vec<(String, Fav)>) -> R) -> R {
    let mut g = FAVS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let v = g.get_or_insert_with(|| favs_of(&read_file(FAV_FILE).unwrap_or_default()));
    f(v)
}

fn save_favs(v: &[(String, Fav)]) -> bool {
    if read_file(FAV_FILE).is_err() {
        return false;
    }
    let text: String = v.iter().map(|(n, f)| fav_line(n, f) + "\n").collect();
    write_file(FAV_FILE, &text)
}

/// A favourite by its number in `/fav list` (1..) or by name (as /tp matches names).
fn fav_index<T>(v: &[(String, T)], q: &str) -> Result<usize, Vec<String>> {
    match q.trim().parse::<usize>() {
        Ok(n) if (1..=v.len()).contains(&n) => Ok(n - 1),
        _ => pick(v, q),
    }
}

/// A name for a favourite from the model's name: letters, digits and spaces kept, cut to fit.
fn fav_name_from(model_name: &str) -> String {
    let n: String = model_name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { ' ' }).collect();
    let n: String = n.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_MAX).collect();
    if valid_name(&n) { n.trim().to_string() } else { "Car".into() }
}

fn put_fav(name: &str, f: Fav) -> String {
    let what = f.look.name.clone();
    let r = with_favs(|v| {
        let r = put(v, name, f, FAV_MAX);
        (r, r != Put::Full && save_favs(v))
    });
    match r {
        (Put::Full, _) => tr("30 favourites are saved: /fav del one first").into(),
        (_, false) => tr("could not write the file").into(),
        (r, true) => format!("{} {}: {} ({what})", if r == Put::Replaced { tr("replaced") } else { tr("saved") }, tr("favourite"), name.trim()),
    }
}

/// `/fav add [name]`: the car you are in or next to, with its paint, parts and plate; on foot
/// `/fav add <model>` (or `/fav add model <model>` anywhere) keeps only the model.
pub fn fav_add(g: &Game, words: &str) -> String {
    let words = words.trim();
    let (model_only, words) = match words.split_once(char::is_whitespace) {
        Some((m, rest)) if m.eq_ignore_ascii_case("model") => (true, rest.trim()),
        _ if words.eq_ignore_ascii_case("model") => (true, ""),
        _ => (false, words),
    };
    if !model_only && let Some((v, look)) = crate::vehx::capture(g) {
        let name = if words.is_empty() { fav_name_from(&look.name) } else { words.to_string() };
        if !valid_name(&name) {
            return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
        }
        let plate = crate::vehlooks::read_plate(g, v);
        crate::log!("trainerq: favourite {name}: {} items, plate {plate:?}", look.items.len());
        return put_fav(&name, Fav { look, plate });
    }
    if words.is_empty() {
        return tr("get in or next to a car, or type a model: /fav add <model>").into();
    }
    let Some((mname, hash, _)) = crate::menu::find_vehicle(words) else { return tr("no vehicle like {query}").replacen("{query}", words, 1) };
    let name = fav_name_from(&mname);
    put_fav(&name, Fav { look: crate::vehx::Preset { model: hash, paint: 0, finish: 0, name: mname, items: Vec::new() }, plate: None })
}

fn spawn_fav(g: &Game, name: &str, f: &Fav) -> String {
    let (r, v) = crate::vehx::spawn_preset(g, &f.look, &format!("favourite {name}"));
    let Some(v) = v else { return r };
    let plate = f.plate.as_deref().and_then(|p| crate::vehlooks::plate_bytes(p).ok()).map(|b| crate::vehlooks::plate_on(g, v, Some(b)));
    match plate {
        Some(Ok((_, Some(now)))) => format!("{name}: {r}, {} {now}", tr("plate")),
        Some(Err(e)) => {
            crate::log!("trainerq: favourite {name}: {e}");
            format!("{name}: {r}")
        }
        _ => format!("{name}: {r}"),
    }
}

/// `/fav spawn <n|name>`.
pub fn fav_spawn(g: &Game, q: &str) -> String {
    let r = with_favs(|v| fav_index(v, q).map(|i| v[i].clone()));
    match r {
        Ok((n, f)) => spawn_fav(g, &n, &f),
        Err(c) => format!("{} {q}; {}: {}", tr("no favourite named"), tr("closest"), closest_text(&c)),
    }
}

/// `/fav del <n|name>`: its number or its exact name.
pub fn fav_del(q: &str) -> String {
    let r = with_favs(|v| {
        let i = match q.trim().parse::<usize>() {
            Ok(n) if (1..=v.len()).contains(&n) => Some(n - 1),
            _ => exact(v, q),
        };
        match i {
            Some(i) => {
                let n = v.remove(i).0;
                Ok((n, save_favs(v)))
            }
            None => Err(pick(v, q).err().unwrap_or_default()),
        }
    });
    match r {
        Ok((n, true)) => format!("{}: {n}", tr("removed")),
        Ok((_, false)) => tr("could not write the file").into(),
        Err(c) => format!("{} {q}; {}: {}", tr("no favourite named"), tr("closest"), closest_text(&c)),
    }
}

pub fn fav_list() -> String {
    with_favs(|v| {
        if v.is_empty() {
            return tr("no favourite vehicles (/fav add)").into();
        }
        v.iter().enumerate().map(|(i, (n, f))| if crate::chat::norm(n) == crate::chat::norm(&f.look.name) { format!("{} {n}", i + 1) } else { format!("{} {n} ({})", i + 1, f.look.name) }).collect::<Vec<_>>().join(", ")
    })
}

const FAV_USAGE: &str = "usage: /fav add [name] (the car you are in or next to), /fav add model <model>, /fav spawn <n|name>, /fav del <n|name>, /fav list";

/// `/fav ...` with `rest` as typed (case kept).
pub fn fav_cmd(g: &Game, rest: &str) -> String {
    let verb = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let arg = after_verb(rest);
    match verb.as_str() {
        "" | "list" => fav_list(),
        "add" | "save" => fav_add(g, arg),
        "spawn" | "get" | "go" if !arg.is_empty() => fav_spawn(g, arg),
        "del" | "delete" | "remove" | "rm" if !arg.is_empty() => fav_del(arg),
        _ => FAV_USAGE.into(),
    }
}

fn fav_row(i: usize) -> Option<(String, Fav)> {
    (FAV0..FAV0 + FAV_ROWS).contains(&i).then(|| with_favs(|v| v.get(i - FAV0).cloned())).flatten()
}

fn pos_row(i: usize) -> Option<(String, Spot)> {
    (POS0..POS0 + POS_ROWS).contains(&i).then(|| with_positions(|v| v.get(i - POS0).cloned())).flatten()
}

/// The menu shows a position row only when a position is saved there.
pub fn shown(i: usize) -> bool {
    match i {
        POS0.. if i < POS0 + POS_ROWS => pos_row(i).is_some(),
        FAV0.. if i < FAV0 + FAV_ROWS => fav_row(i).is_some(),
        _ => true,
    }
}

// ---------- settings ----------

pub fn to_settings() -> String {
    format!("run_speed={}\nswim_speed={}\n", RUN_K.load(Ordering::Relaxed), SWIM_K.load(Ordering::Relaxed))
}

pub fn from_settings(get: &dyn Fn(&str) -> Option<String>) {
    let n = |k: &str, len: usize, def: usize| get(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|&i| i < len).unwrap_or(def);
    RUN_K.store(n("run_speed", RUN_SPEEDS.len(), RUN_DEFAULT), Ordering::Relaxed);
    SWIM_K.store(n("swim_speed", SWIM_SPEEDS.len(), SWIM_DEFAULT), Ordering::Relaxed);
}

// ---------- menu glue ----------

pub fn label(i: usize) -> String {
    match i {
        RUN_SPEED => format!("{}: {}", tr("Fast run speed"), times(run_mult())),
        SWIM_SPEED => format!("{}: {}", tr("Fast swim speed"), times(swim_rate())),
        CLOCK_FWD => tr("Clock: one hour forward").into(),
        CLOCK_BACK => tr("Clock: one hour back").into(),
        POS_SAVE => format!("{} ({})", tr("Save where I stand as a named position"), with_positions(|v| v.len())),
        t if (POS0..POS0 + POS_ROWS).contains(&t) => pos_row(t).map_or_else(String::new, |(n, s)| if s.car { format!("{n} {}", tr("(car)")) } else { n }),
        FAV_ADD => format!("{} ({})", tr("Add this car to my favourites"), with_favs(|v| v.len())),
        t if (FAV0..FAV0 + FAV_ROWS).contains(&t) => fav_row(t).map_or_else(String::new, |(n, f)| if crate::chat::norm(&n) == crate::chat::norm(&f.look.name) { n } else { format!("{n} ({})", f.look.name) }),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        RUN_SPEED => tr("Left / Right: how fast Fast run makes you run, 1.1x to 2x; saved (/runspeed)"),
        SWIM_SPEED => tr("Left / Right: how fast Fast swim makes you swim, 1.2x to 2.4x; saved (/swimspeed)"),
        CLOCK_FWD => tr("Moves the time of day one hour on, to the minute (/time +1h; /time 7:30 sets it)"),
        CLOCK_BACK => tr("Moves the time of day one hour back, to the minute (/time -1h)"),
        POS_SAVE => tr("Saves where you stand (or your car) as Spot 1, Spot 2...; /pos save <name>, /pos rename, /pos del, /pos list"),
        t if (POS0..POS0 + POS_ROWS).contains(&t) => tr("Enter: go there, with your car when you are in one (/pos go <name>)"),
        FAV_ADD => tr("Keeps the car you are in or next to: model, paint, parts and plate; /fav add <name>, /fav del, /fav list"),
        t if (FAV0..FAV0 + FAV_ROWS).contains(&t) => tr("Enter: spawns this favourite in front of you with its paint, parts and plate (/fav spawn <n|name>)"),
        _ => "",
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    match i {
        RUN_SPEED => Some((Some(RUN_K.load(Ordering::Relaxed) % RUN_SPEEDS.len()), RUN_SPEEDS.len())),
        SWIM_SPEED => Some((Some(SWIM_K.load(Ordering::Relaxed) % SWIM_SPEEDS.len()), SWIM_SPEEDS.len())),
        _ => None,
    }
}

/// One step of a slider, going round.
fn step(a: &AtomicUsize, n: usize, fwd: bool) {
    let k = (a.load(Ordering::Relaxed) % n + if fwd { 1 } else { n - 1 }) % n;
    a.store(k, Ordering::Relaxed);
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        RUN_SPEED => {
            step(&RUN_K, RUN_SPEEDS.len(), fwd);
            label(i)
        }
        SWIM_SPEED => {
            step(&SWIM_K, SWIM_SPEEDS.len(), fwd);
            label(i)
        }
        _ if !fwd => String::new(),
        CLOCK_FWD => set_clock(g, Err(60)),
        CLOCK_BACK => set_clock(g, Err(-60)),
        POS_SAVE => {
            let name = with_positions(|v| free_spot_name(v));
            pos_save(g, &name)
        }
        t if (POS0..POS0 + POS_ROWS).contains(&t) => match pos_row(t) {
            Some((n, s)) => go_spot(g, &n, s),
            None => tr("no named position there").into(),
        },
        FAV_ADD => fav_add(g, ""),
        t if (FAV0..FAV0 + FAV_ROWS).contains(&t) => match fav_row(t) {
            Some((n, f)) => spawn_fav(g, &n, &f),
            None => tr("no favourite there").into(),
        },
        _ => String::new(),
    }
}

/// Menu > Reset everything: the sliders back to their first value.
pub fn reset() {
    RUN_K.store(RUN_DEFAULT, Ordering::Relaxed);
    SWIM_K.store(SWIM_DEFAULT, Ordering::Relaxed);
}

/// Unload. The run multiplier and the swim rate themselves are put back by toggles.rs and
/// playerx.rs, which wrote them.
pub fn shutdown() {}

/// Worker tick (worldx::tick).
pub fn tick(_g: &Game) {}

/// Every script frame (worldx::frame).
pub fn frame() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Tests that change this module's sliders (Reset everything clears them all) run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn speeds_stay_in_safe_bounds() {
        // the run put-back clamps to 0..2: no step may be above it, none below the game's 1.0
        assert!(RUN_SPEEDS.iter().all(|&x| x > 1.0 && x <= 2.0));
        assert!(SWIM_SPEEDS.iter().all(|&x| x > 1.0 && x <= 2.5));
        assert!(RUN_SPEEDS.windows(2).all(|w| w[0] < w[1]) && SWIM_SPEEDS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(RUN_SPEEDS[RUN_DEFAULT], 1.5, "the old Fast run speed stays the default");
        assert_eq!(SWIM_SPEEDS[SWIM_DEFAULT], 1.8, "the old Fast swim rate stays the default");
    }

    #[test]
    fn typed_speeds_pick_the_nearest_step_inside_the_range() {
        assert_eq!(speed_step(&RUN_SPEEDS, "1.5"), Some(2));
        assert_eq!(speed_step(&RUN_SPEEDS, " 2x "), Some(4));
        assert_eq!(speed_step(&RUN_SPEEDS, "1.3"), Some(1));
        assert_eq!(speed_step(&RUN_SPEEDS, "1.1"), Some(0));
        for bad in ["2.5", "1", "0", "-1.5", "nan", "inf", "fast", ""] {
            assert_eq!(speed_step(&RUN_SPEEDS, bad), None, "{bad}");
        }
        assert_eq!(speed_step(&SWIM_SPEEDS, "2.4"), Some(4));
        assert_eq!(speed_step(&SWIM_SPEEDS, "3"), None);
        assert_eq!(times(1.25), "1.25x");
        assert_eq!(times(2.0), "2x");
    }

    #[test]
    fn speed_sliders_save_step_and_reset() {
        let _s = serial();
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        reset();
        assert!(speed_cmd(false, "2").ends_with("2x"));
        assert_eq!(run_mult(), 2.0);
        assert!(speed_cmd(true, "1.2").ends_with("1.2x"));
        assert!(speed_cmd(false, "9").starts_with("usage: /runspeed [1.1x-2x]"));
        assert_eq!(run_mult(), 2.0, "a refused speed changes nothing");
        assert_eq!(to_settings(), "run_speed=4\nswim_speed=0\n");
        activate(&g, RUN_SPEED, true);
        assert_eq!(run_mult(), 1.1, "the slider goes round");
        activate(&g, SWIM_SPEED, false);
        assert_eq!(swim_rate(), 2.4);
        from_settings(&|k| match k {
            "run_speed" => Some("3".into()),
            "swim_speed" => Some("99".into()),
            _ => None,
        });
        assert_eq!(run_mult(), 1.75);
        assert_eq!(swim_rate(), 1.8, "a bad saved value falls back to the default");
        reset();
        assert_eq!((run_mult(), swim_rate()), (1.5, 1.8));
        assert_eq!(slider(RUN_SPEED), Some((Some(RUN_DEFAULT), RUN_SPEEDS.len())));
    }

    #[test]
    fn clock_words() {
        assert_eq!(parse_clock(&[]), Some(Clock::Show));
        assert_eq!(parse_clock(&["7"]), Some(Clock::Set(7, 0)));
        assert_eq!(parse_clock(&["7:30"]), Some(Clock::Set(7, 30)));
        assert_eq!(parse_clock(&["07:05"]), Some(Clock::Set(7, 5)));
        assert_eq!(parse_clock(&["23:59"]), Some(Clock::Set(23, 59)));
        for bad in ["24", "7:60", "-3:00", "7:", "x", "7:5:1", "07:005"] {
            assert_eq!(parse_clock(&[bad]), None, "{bad}");
        }
        assert_eq!(parse_clock(&["+1h"]), Some(Clock::Step(60)));
        assert_eq!(parse_clock(&["-1h"]), Some(Clock::Step(-60)));
        assert_eq!(parse_clock(&["+30m"]), Some(Clock::Step(30)));
        assert_eq!(parse_clock(&["-1h30m"]), Some(Clock::Step(-90)));
        assert_eq!(parse_clock(&["+2"]), Some(Clock::Step(120)), "a bare number is hours");
        for bad in ["+", "+0h", "+25h", "+1x", "+h", "+1h30", "++1h"] {
            assert_eq!(parse_clock(&[bad]), None, "{bad}");
        }
        assert_eq!(parse_clock(&["freeze", "on"]), Some(Clock::Freeze(true)));
        assert_eq!(parse_clock(&["freeze", "off"]), Some(Clock::Freeze(false)));
        assert_eq!(parse_clock(&["freeze"]), None);
        assert_eq!(parse_clock(&["7", "30"]), None);
    }

    #[test]
    fn clock_steps_go_round_the_day() {
        assert_eq!(add_minutes(23, 30, 60), (0, 30));
        assert_eq!(add_minutes(0, 15, -60), (23, 15));
        assert_eq!(add_minutes(12, 0, -DAY_MIN), (12, 0));
        assert_eq!(add_minutes(6, 45, 30), (7, 15));
        assert_eq!(hhmm(7, 5), "07:05");
    }

    #[test]
    fn names_are_checked() {
        for ok in ["home", "Beach house", "spot_2", "a.b-c", "Ünal", "x"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "   ", "tab\there", "semi;colon", "quote\"", "1234567890123456789012345"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn spot_lines_round_trip_and_bad_ones_are_dropped() {
        let s = Spot { p: [1.5, -200.25, 30.0], heading: 1.25, car: true };
        assert_eq!(spot_of(&spot_line("Beach house", &s)), Some(("Beach house".into(), s)));
        let text = format!("{}\nbad line\n{}\nzz\t1\t2\tnan\t0\t0\n{}\n", spot_line("b", &s), spot_line("A", &s), spot_line("B", &s));
        let v = spots_of(&text);
        assert_eq!(v.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["A", "b"], "sorted, a second B dropped, NaN dropped");
    }

    #[test]
    fn named_list_put_pick_and_names() {
        let mut v: Vec<(String, u8)> = Vec::new();
        assert_eq!(put(&mut v, "Home", 1, 3), Put::Added);
        assert_eq!(put(&mut v, "beach", 2, 3), Put::Added);
        assert_eq!(put(&mut v, "HOME", 3, 3), Put::Replaced);
        assert_eq!(v, [("beach".to_string(), 2), ("HOME".to_string(), 3)]);
        assert_eq!(put(&mut v, "Garage", 4, 3), Put::Added);
        assert_eq!(put(&mut v, "Pier", 5, 3), Put::Full);
        assert_eq!(exact(&v, "home"), Some(2));
        assert_eq!(exact(&v, "hom"), None, "exact means the whole name");
        assert_eq!(pick(&v, "gar"), Ok(1), "one name starts with it");
        assert_eq!(pick(&v, "beahc").map_err(|c| c.contains(&"beach".to_string())), Err(true), "a typo goes nowhere and lists the closest");
        assert_eq!(free_spot_name(&v), "Spot 1");
        v.push(("Spot 1".into(), 0));
        assert_eq!(free_spot_name(&v), "Spot 2");
    }

    #[test]
    fn favourite_lines_round_trip() {
        let f = Fav { look: crate::vehx::Preset { model: 0x1234_5678_9abc_def0, paint: 0xdead_beef, finish: 7, name: "banshee".into(), items: vec![1, 0xffff_ffff] }, plate: Some("AF3  92K".into()) };
        assert_eq!(fav_of(&fav_line("Night car", &f)), Some(("Night car".into(), f.clone())));
        let bare = Fav { look: crate::vehx::Preset { items: Vec::new(), ..f.look.clone() }, plate: None };
        assert_eq!(fav_line("x", &bare).split('\t').skip(5).collect::<Vec<_>>(), ["-", "-"]);
        assert_eq!(fav_of(&fav_line("x", &bare)), Some(("x".into(), bare)));
        assert_eq!(fav_of("x\t0\t0\t0\tm\t-\t-"), None, "model 0");
        assert_eq!(fav_of("x\tzz\t0\t0\tm\t-\t-"), None);
        assert!(fav_of("x\t1\t0\t0\tm\t-\tbad!plate").is_some_and(|f| f.1.plate.is_none()), "a bad plate is dropped, the car kept");
        let text = format!("{}\n{}\njunk\n", fav_line("b", &f), fav_line("A", &f));
        assert_eq!(favs_of(&text).iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["A", "b"]);
    }

    #[test]
    fn favourites_by_number_or_name() {
        let v: Vec<(String, u8)> = vec![("Beach car".into(), 0), ("Night".into(), 1)];
        assert_eq!(fav_index(&v, "2"), Ok(1));
        assert_eq!(fav_index(&v, "nig"), Ok(1));
        assert!(fav_index(&v, "3").is_err(), "no third one");
        assert!(fav_index(&v, "0").is_err());
        assert_eq!(fav_name_from("Grotti Cheetah"), "Grotti Cheetah");
        assert_eq!(fav_name_from("a/b (c)"), "a b c");
        assert_eq!(fav_name_from("!!!"), "Car");
        assert_eq!(fav_name_from("abcdefghijklmnopqrstuvwxyz0123").chars().count(), NAME_MAX);
    }

    #[test]
    fn pos_words() {
        assert_eq!(after_verb("save Beach House"), "Beach House", "case kept");
        assert_eq!(after_verb("go \"Beach House\""), "Beach House");
        assert_eq!(after_verb("list"), "");
        assert_eq!(two_names("\"old name\" new"), Some(("old name".into(), "new".into())));
        assert_eq!(two_names("one"), None);
        assert_eq!(two_names("a b c"), None);
        assert_eq!(after_verb_raw("rename \"a b\" c"), "\"a b\" c");
    }

    #[test]
    fn rows_have_labels_and_help() {
        let listed = |i: usize| (POS0..POS0 + POS_ROWS).contains(&i) || (FAV0..FAV0 + FAV_ROWS).contains(&i);
        assert!(IDS.iter().filter(|&&i| !listed(i)).all(|&i| !label(i).is_empty() && !help(i).is_empty()));
        assert!(IDS.iter().all(|&i| !help(i).is_empty()));
        assert!(IDS.iter().all(|&i| (BASE..END).contains(&i)) && IDS.len() == END - BASE);
    }
}
