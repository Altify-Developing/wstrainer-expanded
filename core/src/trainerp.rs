// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Trainer extras, part 5 (ids 4600..4640, its own block; menu.rs dispatch): named outfits for
//! you, kept per character model (`named-outfits.txt`); settings profiles, the safe switches and
//! sliders only (`settings-profiles.txt`).
//! Experimental: not tested in game.
//!
//! Each feature is also a plain `pub fn` so chat commands can call it. The named list helpers
//! (names, exact and closest matching, the files beside the settings) are trainerq.rs's.

use crate::lang::tr;
use crate::locate::Game;
use crate::trainerq::{Put, after_verb, after_verb_raw, closest_text, exact, put, read_file, suggest, two_names, valid_name, write_file};
use std::sync::Mutex;

pub const BASE: usize = 4600;
/// Named outfits (section Character & body > Clothes > Named outfits): save what you wear under a
/// new name, then one row per saved outfit (the first OUTFIT_ROWS by name; hidden when empty).
pub const OUTFIT_SAVE: usize = BASE;
pub const OUTFIT0: usize = BASE + 1;
pub const OUTFIT_ROWS: usize = 12;
/// Settings profiles (section Menu > Settings profiles): save the safe settings under a new name,
/// then one row per saved profile (the first PROFILE_ROWS by name; hidden when empty).
pub const PROFILE_SAVE: usize = OUTFIT0 + OUTFIT_ROWS;
pub const PROFILE0: usize = PROFILE_SAVE + 1;
pub const PROFILE_ROWS: usize = 8;
pub const END: usize = PROFILE0 + PROFILE_ROWS;
pub const IDS: [usize; END - BASE] = {
    let mut v = [0; END - BASE];
    let mut i = 0;
    while i < v.len() {
        v[i] = BASE + i;
        i += 1;
    }
    v
};
/// The rows of the Named outfits section.
pub const OUTFIT_IDS: [usize; 1 + OUTFIT_ROWS] = {
    let mut v = [OUTFIT_SAVE; 1 + OUTFIT_ROWS];
    let mut i = 1;
    while i < v.len() {
        v[i] = OUTFIT0 + i - 1;
        i += 1;
    }
    v
};
/// The rows of the Settings profiles section.
pub const PROFILE_IDS: [usize; 1 + PROFILE_ROWS] = {
    let mut v = [PROFILE_SAVE; 1 + PROFILE_ROWS];
    let mut i = 1;
    while i < v.len() {
        v[i] = PROFILE0 + i - 1;
        i += 1;
    }
    v
};

// ---------- named outfits ----------

const OUTFIT_FILE: &str = "named-outfits.txt";
const OUTFIT_MAX: usize = 40;
/// The most pieces one outfit keeps (a ped wears a few dozen at most).
const KITS_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct Outfit {
    /// the character model it was saved on (outfit.rs's model key)
    model: u64,
    /// the worn pieces (kit, variant), body parts left out
    kits: Vec<(u32, u32)>,
}

/// The saved outfits, sorted by name; read from the file once (None = read it next time).
static OUTFITS: Mutex<Option<Vec<(String, Outfit)>>> = Mutex::new(None);

fn outfit_line(name: &str, o: &Outfit) -> String {
    let kits: Vec<String> = o.kits.iter().map(|(k, v)| format!("{k:08x}:{v:08x}")).collect();
    format!("{}\t{:016x}\t{}", name.trim(), o.model, kits.join(","))
}

fn outfit_of(line: &str) -> Option<(String, Outfit)> {
    let w: Vec<&str> = line.split('\t').collect();
    let [name, model, kits] = w.as_slice() else { return None };
    let model = u64::from_str_radix(model.trim(), 16).ok().filter(|&m| m != 0)?;
    let kits: Vec<(u32, u32)> = kits
        .split(',')
        .map(|p| {
            let (k, v) = p.trim().split_once(':')?;
            Some((u32::from_str_radix(k, 16).ok()?, u32::from_str_radix(v, 16).ok()?))
        })
        .collect::<Option<_>>()?;
    (valid_name(name) && !kits.is_empty() && kits.len() <= KITS_MAX).then(|| (name.trim().to_string(), Outfit { model, kits }))
}

/// The file's lines, first of each name kept, sorted by name, at most OUTFIT_MAX.
fn outfits_of(text: &str) -> Vec<(String, Outfit)> {
    let mut v: Vec<(String, Outfit)> = Vec::new();
    for e in text.lines().filter_map(outfit_of) {
        if exact(&v, &e.0).is_none() && v.len() < OUTFIT_MAX {
            v.push(e);
        }
    }
    v.sort_by_key(|e| e.0.to_lowercase());
    v
}

fn with_outfits<R>(f: impl FnOnce(&mut Vec<(String, Outfit)>) -> R) -> R {
    let mut g = OUTFITS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let v = g.get_or_insert_with(|| outfits_of(&read_file(OUTFIT_FILE).unwrap_or_default()));
    f(v)
}

/// Writes the list; refused when the file is there but unreadable (it would lose the others).
fn save_outfits(v: &[(String, Outfit)]) -> bool {
    if read_file(OUTFIT_FILE).is_err() {
        return false;
    }
    let text: String = v.iter().map(|(n, o)| outfit_line(n, o) + "\n").collect();
    write_file(OUTFIT_FILE, &text)
}

/// Why an outfit saved on `saved` cannot go on `now`, if it cannot: another character's clothes
/// may not fit (or exist for) this one.
fn wrong_model(saved: u64, now: u64) -> bool {
    now == 0 || saved != now
}

/// The first `Outfit <n>` name not taken.
fn free_outfit_name<T>(v: &[(String, T)]) -> String {
    (1..).map(|n| format!("Outfit {n}")).find(|n| exact(v, n).is_none()).unwrap_or_default()
}

/// A character's name for messages (the game's own name, never translated).
fn who(g: &Game, model: u64) -> String {
    crate::people::name_of(g, model)
}

/// `/outfit save <name>` (and the menu's save row with a free `Outfit <n>` name): what you wear
/// now, on the character you are now.
pub fn outfit_save(g: &Game, name: &str) -> String {
    if !valid_name(name) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    if crate::outfit::active() {
        return tr("your clothes are off: /dress first").into();
    }
    let Some((e, _)) = crate::outfit::me(g) else { return tr("no player").into() };
    let model = crate::outfit::model_key(e);
    if model == 0 {
        return tr("could not read your character").into();
    }
    let mut kits = crate::outfit::worn_kits(g, e);
    if kits.is_empty() {
        return tr("could not read what you wear").into();
    }
    kits.truncate(KITS_MAX);
    let n = kits.len();
    let r = with_outfits(|v| {
        let r = put(v, name, Outfit { model, kits }, OUTFIT_MAX);
        (r, r != Put::Full && save_outfits(v))
    });
    crate::log!("trainerp: outfit {} saved on {model:016x}: {n} pieces", name.trim());
    match r {
        (Put::Full, _) => tr("40 outfits are saved: /outfit del one first").into(),
        (_, false) => tr("could not write the file").into(),
        (r, true) => format!("{} {}: {} ({n} {})", if r == Put::Replaced { tr("replaced") } else { tr("saved") }, tr("outfit"), name.trim(), tr("pieces")),
    }
}

/// Puts a saved outfit on you; refused on another character than the one it was saved on.
fn wear(g: &Game, name: &str, o: &Outfit) -> String {
    if crate::outfit::active() {
        return tr("your clothes are off: /dress first").into();
    }
    let Some((e, ped)) = crate::outfit::me(g) else { return tr("no player").into() };
    let now = crate::outfit::model_key(e);
    if wrong_model(o.model, now) {
        return format!("{name}: {} {}, {} {} ({})", tr("saved on"), who(g, o.model), tr("you are"), who(g, now), tr("switch to that character to wear it"));
    }
    let (on, off) = crate::outfit::change_into(g, e, ped, &o.kits);
    crate::log!("trainerp: outfit {name}: {on}/{} on, {off} off", o.kits.len());
    format!("{} {name}: {on}/{} {}, {off} {}", tr("wearing"), o.kits.len(), tr("pieces on"), tr("taken off"))
}

/// `/outfit load <name>`: the exact name only; a typo lists the closest names.
pub fn outfit_load(g: &Game, q: &str) -> String {
    let r = with_outfits(|v| exact(v, q).map(|i| v[i].clone()).ok_or_else(|| suggest(v, q)));
    match r {
        Ok((n, o)) => wear(g, &n, &o),
        Err(c) => format!("{} {q}; {}: {}", tr("no outfit named"), tr("closest"), closest_text(&c)),
    }
}

/// `/outfit list`: every name, the ones saved on another character marked.
pub fn outfit_list() -> String {
    let me = crate::outfit::noted_player_model();
    with_outfits(|v| {
        if v.is_empty() {
            return tr("no named outfits (/outfit save <name>)").into();
        }
        let names: Vec<String> = v.iter().map(|(n, o)| if me != 0 && o.model != me { format!("{n} {}", tr("(other character)")) } else { n.clone() }).collect();
        format!("{} {}: {}", v.len(), tr("named outfits"), names.join(", "))
    })
}

/// `/outfit del <name>`: the exact name only.
pub fn outfit_del(q: &str) -> String {
    let r = with_outfits(|v| match exact(v, q) {
        Some(i) => {
            let n = v.remove(i).0;
            Ok((n, save_outfits(v)))
        }
        None => Err(suggest(v, q)),
    });
    match r {
        Ok((n, true)) => format!("{}: {n}", tr("removed")),
        Ok((_, false)) => tr("could not write the file").into(),
        Err(c) => format!("{} {q}; {}: {}", tr("no outfit named"), tr("closest"), closest_text(&c)),
    }
}

/// `/outfit rename <old> <new>`: exact old name; the new one must be free.
pub fn outfit_rename(old: &str, new: &str) -> String {
    if !valid_name(new) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    let r = with_outfits(|v| {
        let Some(i) = exact(v, old) else { return Err(Some(suggest(v, old))) };
        if exact(v, new).is_some_and(|j| j != i) {
            return Err(None);
        }
        v[i].0 = new.trim().to_string();
        v.sort_by_key(|e| e.0.to_lowercase());
        Ok(save_outfits(v))
    });
    match r {
        Ok(true) => format!("{old} -> {}", new.trim()),
        Ok(false) => tr("could not write the file").into(),
        Err(None) => tr("that name is taken").into(),
        Err(Some(c)) => format!("{} {old}; {}: {}", tr("no outfit named"), tr("closest"), closest_text(&c)),
    }
}

pub(crate) const OUTFIT_USAGE: &str = "usage: /outfit save|load|del <name>, /outfit rename <old> <new> (quote names with spaces), /outfit list";

/// `/outfit ...` with `rest` as typed (case kept).
pub fn outfit_cmd(g: &Game, rest: &str) -> String {
    let verb = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let name = after_verb(rest);
    match verb.as_str() {
        "" | "list" => outfit_list(),
        "save" | "add" | "set" if !name.is_empty() => outfit_save(g, name),
        "load" | "wear" | "on" if !name.is_empty() => outfit_load(g, name),
        "del" | "delete" | "remove" | "rm" if !name.is_empty() => outfit_del(name),
        "rename" | "mv" => match two_names(after_verb_raw(rest)) {
            Some((a, b)) => outfit_rename(&a, &b),
            None => OUTFIT_USAGE.into(),
        },
        _ => OUTFIT_USAGE.into(),
    }
}

fn outfit_row(i: usize) -> Option<(String, Outfit)> {
    (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&i).then(|| with_outfits(|v| v.get(i - OUTFIT0).cloned())).flatten()
}

// ---------- settings profiles ----------
//
// A profile holds only the harmless switches and sliders below, and nothing else is ever read
// from a profile file or applied from one: body sizes and face, height, partner and Play as, god
// mode, never wanted and the wanted hold, save blocking, freeroam, language, multiplayer and
// plugin settings, the event and robbery schedulers stay out (tests below prove it, also for a
// hand edited file). Loading applies each value through that setting's own setter.

const PROFILE_FILE: &str = "settings-profiles.txt";
const PROFILE_MAX: usize = 20;

/// The switches a profile holds: (profile key, toggles.rs index, the switch's name there).
const PROFILE_TOGGLES: [(&str, usize, &str); 10] = [
    ("nitrous", 7, "Unlimited nitrous"),
    ("car_invincible", 11, "Invincible vehicle"),
    ("car_autorepair", 12, "Auto-repair vehicle"),
    ("car_clean", 13, "Always clean vehicle"),
    ("infinite_fuel", 21, "Infinite fuel"),
    ("speedometer", 31, "Speedometer"),
    ("fast_run", 32, "Fast run"),
    ("hide_hud", 36, "Hide HUD"),
    ("no_black_bars", 42, "No black bars"),
    ("hide_prompts", 44, "Hide prompts"),
];
/// The sliders and options a profile holds (besides the switches and the key bindings).
/// `camera_fov`: camerafov.rs's field of view (settings.txt's own `fov` key is fov.rs's, not in a profile).
const PROFILE_VALUES: [&str; 8] = ["speedo_units", "spawn_opts", "run_speed", "swim_speed", "fly_speed", "hud", "camera_fov", "no_shake"];
/// `binds=<n>`: the profile holds the key bindings (loading replaces them), one `bind_<vk hex>` each.
const BINDS_KEY: &str = "binds";
const BIND_PREFIX: &str = "bind_";
/// The spawn option words /spawnopt takes, by bit.
const SPAWN_WORDS: [&str; 3] = ["inside", "upgraded", "replace"];
const UNIT_WORDS: [&str; 3] = ["both", "kmh", "mph"];
/// Noclip / fly speed is a number here (toggles::FLY_MPS); a profile keeps it as the step the old
/// `fly_speed` settings key names (settings.rs reads it the same way): slow, normal, fast, very fast.
const FLY_STEPS: [f32; 4] = [4.0, 12.0, 35.0, 90.0];

/// The fly speed step nearest the speed now.
fn fly_step() -> usize {
    let v = crate::toggles::FLY_MPS.get();
    (0..FLY_STEPS.len()).min_by(|&a, &b| (FLY_STEPS[a] - v).abs().total_cmp(&(FLY_STEPS[b] - v).abs())).unwrap_or(1)
}

type Profile = Vec<(String, String)>;

/// Whether a profile may hold `key`. Everything else is dropped when a profile is read.
fn allowed(key: &str) -> bool {
    PROFILE_TOGGLES.iter().any(|t| t.0 == key)
        || PROFILE_VALUES.contains(&key)
        || key == BINDS_KEY
        || key.strip_prefix(BIND_PREFIX).is_some_and(|h| !h.is_empty() && u16::from_str_radix(h, 16).is_ok())
}

/// The profiles, sorted by name; read from the file once (None = read it next time).
static PROFILES: Mutex<Option<Vec<(String, Profile)>>> = Mutex::new(None);

/// `[name]` then `key=value` lines; lines with a key a profile may not hold are dropped, so a
/// hand edited file cannot bring one in.
fn profiles_of(text: &str) -> Vec<(String, Profile)> {
    let mut v: Vec<(String, Profile)> = Vec::new();
    let mut cur: Option<(String, Profile)> = None;
    fn keep(p: Option<(String, Profile)>, v: &mut Vec<(String, Profile)>) {
        if let Some(p) = p.filter(|p| !p.1.is_empty())
            && exact(v, &p.0).is_none()
            && v.len() < PROFILE_MAX
        {
            v.push(p);
        }
    }
    for l in text.lines() {
        let l = l.trim_end_matches('\r');
        if let Some(name) = l.trim().strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            keep(cur.take(), &mut v);
            cur = valid_name(name).then(|| (name.trim().to_string(), Vec::new()));
            continue;
        }
        let (Some(p), Some((k, val))) = (cur.as_mut(), l.split_once('=')) else { continue };
        let (k, val) = (k.trim(), val.trim());
        if allowed(k) && !val.chars().any(char::is_control) && !p.1.iter().any(|e| e.0 == k) {
            p.1.push((k.to_string(), val.to_string()));
        }
    }
    keep(cur, &mut v);
    v.sort_by_key(|e| e.0.to_lowercase());
    v
}

fn profiles_text(v: &[(String, Profile)]) -> String {
    v.iter().map(|(n, p)| format!("[{n}]\n{}", p.iter().map(|(k, val)| format!("{k}={val}\n")).collect::<String>())).collect::<Vec<_>>().join("\n")
}

fn with_profiles<R>(f: impl FnOnce(&mut Vec<(String, Profile)>) -> R) -> R {
    let mut g = PROFILES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let v = g.get_or_insert_with(|| profiles_of(&read_file(PROFILE_FILE).unwrap_or_default()));
    f(v)
}

fn save_profiles(v: &[(String, Profile)]) -> bool {
    if read_file(PROFILE_FILE).is_err() {
        return false;
    }
    write_file(PROFILE_FILE, &profiles_text(v))
}

/// A multiplier as the speed commands take it (`1.5`).
fn mult(x: f32) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The safe settings as they are now.
fn capture() -> Profile {
    let mut p: Profile = PROFILE_TOGGLES.iter().map(|t| (t.0.to_string(), u8::from(crate::toggles::is_on(t.1)).to_string())).collect();
    let slider_k = |s: Option<(Option<usize>, usize)>| s.and_then(|s| s.0).unwrap_or(0);
    p.push(("speedo_units".into(), crate::trainerz::speedo_units().to_string()));
    p.push(("spawn_opts".into(), crate::trainerz::spawn_opts().to_string()));
    p.push(("run_speed".into(), mult(crate::trainerq::run_mult())));
    p.push(("swim_speed".into(), mult(crate::trainerq::swim_rate())));
    p.push(("fly_speed".into(), fly_step().to_string()));
    p.push(("hud".into(), slider_k(crate::hud::slider(crate::hud::COORDS)).to_string()));
    p.push(("camera_fov".into(), slider_k(crate::camerafov::slider(crate::camerafov::FOV)).to_string()));
    p.push(("no_shake".into(), u8::from(crate::camerafov::no_shake()).to_string()));
    let binds = crate::trainerz::bindings();
    p.push((BINDS_KEY.into(), binds.len().to_string()));
    p.extend(binds.into_iter().map(|(vk, l)| (format!("{BIND_PREFIX}{vk:x}"), l)));
    p
}

fn on_off(v: &str) -> Option<bool> {
    match v {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Steps a slider with its own row action until it shows `want` (at most once round).
fn step_to(want: usize, n: usize, now: impl Fn() -> usize, mut step: impl FnMut()) -> bool {
    if want >= n {
        return false;
    }
    for _ in 0..n {
        if now() == want {
            return true;
        }
        step();
    }
    now() == want
}

/// Applies one stored value through that setting's own setter. False when the key is not one a
/// profile holds or the value is refused. Only the settings listed above are reachable from here.
fn apply_one(key: &str, val: &str) -> bool {
    if let Some(t) = PROFILE_TOGGLES.iter().find(|t| t.0 == key) {
        let Some(want) = on_off(val) else { return false };
        if crate::toggles::is_on(t.1) != want {
            crate::toggles::toggle(t.1);
        }
        return true;
    }
    let num = val.parse::<usize>().ok();
    match key {
        "speedo_units" => match num.and_then(|k| UNIT_WORDS.get(k)) {
            Some(w) => !crate::trainerz::units_cmd(w).starts_with("usage"),
            None => false,
        },
        "spawn_opts" => match num.filter(|&b| b <= 0b111) {
            Some(b) => {
                for (i, w) in SPAWN_WORDS.iter().enumerate() {
                    crate::trainerz::spawn_opt_cmd(&[w, if b >> i & 1 == 1 { "on" } else { "off" }]);
                }
                true
            }
            None => false,
        },
        "run_speed" => !crate::trainerq::speed_cmd(false, val).starts_with("usage"),
        "swim_speed" => !crate::trainerq::speed_cmd(true, val).starts_with("usage"),
        "fly_speed" => match num.and_then(|k| FLY_STEPS.get(k)) {
            Some(&v) => {
                crate::toggles::FLY_MPS.put(v);
                true
            }
            None => false,
        },
        "hud" => num.is_some_and(|k| {
            let now = || crate::hud::slider(crate::hud::COORDS).and_then(|s| s.0).unwrap_or(0);
            let n = crate::hud::slider(crate::hud::COORDS).map_or(0, |s| s.1);
            step_to(k, n, now, || {
                crate::hud::activate(crate::hud::COORDS, true);
            })
        }),
        "camera_fov" => num.is_some_and(|k| {
            let now = || crate::camerafov::slider(crate::camerafov::FOV).and_then(|s| s.0).unwrap_or(0);
            let n = crate::camerafov::slider(crate::camerafov::FOV).map_or(0, |s| s.1);
            step_to(k, n, now, || {
                crate::camerafov::activate(crate::camerafov::FOV, true);
            })
        }),
        "no_shake" => match on_off(val) {
            Some(want) => {
                if crate::camerafov::no_shake() != want {
                    crate::camerafov::activate(crate::camerafov::SHAKE, true);
                }
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Applies a profile: each allowed value through its setter; when it holds the key bindings
/// (`binds`), they replace the ones now. (applied, refused)
fn apply_profile(p: &[(String, String)]) -> (usize, usize) {
    let (mut ok, mut bad) = (0, 0);
    let mut count = |r: bool| if r { ok += 1 } else { bad += 1 };
    for (k, v) in p.iter().filter(|(k, _)| allowed(k) && k != BINDS_KEY && !k.starts_with(BIND_PREFIX)) {
        let r = apply_one(k, v);
        if !r {
            crate::log!("trainerp: profile value {k}={v} refused");
        }
        count(r);
    }
    if p.iter().any(|(k, _)| k == BINDS_KEY) {
        crate::trainerz::unbind_cmd("all");
        for (k, line) in p.iter().filter(|(k, _)| k.starts_with(BIND_PREFIX)) {
            let vk = k.strip_prefix(BIND_PREFIX).and_then(|h| u16::from_str_radix(h, 16).ok());
            let r = vk.is_some_and(|vk| crate::trainerz::bind_vk(vk, line).contains(tr("now runs")));
            if !r {
                crate::log!("trainerp: profile binding {k}={line} refused");
            }
            count(r);
        }
    }
    (ok, bad)
}

/// `/profile save <name>` (and the menu's save row with a free `Profile <n>` name).
pub fn profile_save(name: &str) -> String {
    if !valid_name(name) {
        return tr("a name is 1 to 24 letters, digits, spaces, _ - or .").into();
    }
    let p = capture();
    let n = p.iter().filter(|(k, _)| k != BINDS_KEY).count();
    let r = with_profiles(|v| {
        let r = put(v, name, p, PROFILE_MAX);
        (r, r != Put::Full && save_profiles(v))
    });
    match r {
        (Put::Full, _) => tr("20 profiles are saved: /profile del one first").into(),
        (_, false) => tr("could not write the file").into(),
        (r, true) => format!("{} {}: {} ({n} {})", if r == Put::Replaced { tr("replaced") } else { tr("saved") }, tr("profile"), name.trim(), tr("settings")),
    }
}

fn load_named(name: &str, p: &[(String, String)]) -> String {
    let (ok, bad) = apply_profile(p);
    crate::log!("trainerp: profile {name}: {ok} applied, {bad} refused");
    let mut out = format!("{} {name}: {ok} {}", tr("profile"), tr("settings applied"));
    if bad > 0 {
        out += &format!(", {bad} {}", tr("refused (see the log)"));
    }
    out
}

/// `/profile load <name>`: the exact name only; a typo lists the closest names.
pub fn profile_load(q: &str) -> String {
    let r = with_profiles(|v| exact(v, q).map(|i| v[i].clone()).ok_or_else(|| suggest(v, q)));
    match r {
        Ok((n, p)) => load_named(&n, &p),
        Err(c) => format!("{} {q}; {}: {}", tr("no profile named"), tr("closest"), closest_text(&c)),
    }
}

pub fn profile_list() -> String {
    with_profiles(|v| {
        if v.is_empty() {
            return tr("no settings profiles (/profile save <name>)").into();
        }
        format!("{} {}: {}", v.len(), tr("settings profiles"), v.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join(", "))
    })
}

/// `/profile del <name>`: the exact name only.
pub fn profile_del(q: &str) -> String {
    let r = with_profiles(|v| match exact(v, q) {
        Some(i) => {
            let n = v.remove(i).0;
            Ok((n, save_profiles(v)))
        }
        None => Err(suggest(v, q)),
    });
    match r {
        Ok((n, true)) => format!("{}: {n}", tr("removed")),
        Ok((_, false)) => tr("could not write the file").into(),
        Err(c) => format!("{} {q}; {}: {}", tr("no profile named"), tr("closest"), closest_text(&c)),
    }
}

pub(crate) const PROFILE_USAGE: &str = "usage: /profile save|load|del <name> (quote names with spaces), /profile list";

/// `/profile ...` with `rest` as typed (case kept).
pub fn profile_cmd(rest: &str) -> String {
    let verb = rest.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let name = after_verb(rest);
    match verb.as_str() {
        "" | "list" => profile_list(),
        "save" | "add" | "set" if !name.is_empty() => profile_save(name),
        "load" | "use" | "apply" if !name.is_empty() => profile_load(name),
        "del" | "delete" | "remove" | "rm" if !name.is_empty() => profile_del(name),
        _ => PROFILE_USAGE.into(),
    }
}

/// The first `Profile <n>` name not taken.
fn free_profile_name<T>(v: &[(String, T)]) -> String {
    (1..).map(|n| format!("Profile {n}")).find(|n| exact(v, n).is_none()).unwrap_or_default()
}

fn profile_row(i: usize) -> Option<(String, Profile)> {
    (PROFILE0..PROFILE0 + PROFILE_ROWS).contains(&i).then(|| with_profiles(|v| v.get(i - PROFILE0).cloned())).flatten()
}

// ---------- first run tip ----------

/// This build's version: the tip shows once for each.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The version whose tip was shown (settings.txt `tip_seen`); empty: never.
static TIP_SEEN: Mutex<String> = Mutex::new(String::new());

/// The tip is due when the stamp is not this version (a first run has no stamp).
fn tip_due(seen: &str, now: &str) -> bool {
    seen.trim() != now
}

/// Three lines: what to read first.
fn tip_text() -> String {
    [tr("worldsmith {v}: new here or just updated?").replacen("{v}", VERSION, 1), tr("/help lists the chat commands a page at a time").into(), tr("/help search <word> finds one; every feature: docs/FEATURES.md").into()].join("\n")
}

/// The menu just opened: the tip, once per version, and only once the settings are loaded (the
/// stamp is saved with them, so it is not shown again after a restart).
pub fn first_open_tip(settings_loaded: bool) -> Option<String> {
    if !settings_loaded {
        return None;
    }
    let mut seen = TIP_SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !tip_due(&seen, VERSION) {
        return None;
    }
    *seen = VERSION.to_string();
    crate::log!("trainerp: first run tip for {VERSION}");
    Some(tip_text())
}

pub fn to_settings() -> String {
    format!("tip_seen={}\n", TIP_SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

pub fn from_settings(get: &dyn Fn(&str) -> Option<String>) {
    let v = get("tip_seen").unwrap_or_default();
    let v = v.trim();
    let ok = v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    *TIP_SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = if ok { v.to_string() } else { String::new() };
}

// ---------- menu glue ----------

/// The menu shows an outfit row only when an outfit is saved there.
pub fn shown(i: usize) -> bool {
    match i {
        OUTFIT0.. if i < OUTFIT0 + OUTFIT_ROWS => outfit_row(i).is_some(),
        PROFILE0.. if i < PROFILE0 + PROFILE_ROWS => profile_row(i).is_some(),
        _ => true,
    }
}

pub fn label(i: usize) -> String {
    match i {
        OUTFIT_SAVE => format!("{} ({})", tr("Save what I wear as a named outfit"), with_outfits(|v| v.len())),
        t if (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&t) => outfit_row(t).map_or_else(String::new, |(n, o)| {
            let me = crate::outfit::noted_player_model();
            if me != 0 && o.model != me { format!("{n} {}", tr("(other character)")) } else { n }
        }),
        PROFILE_SAVE => format!("{} ({})", tr("Save these settings as a profile"), with_profiles(|v| v.len())),
        t if (PROFILE0..PROFILE0 + PROFILE_ROWS).contains(&t) => profile_row(t).map_or_else(String::new, |(n, _)| n),
        _ => String::new(),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        OUTFIT_SAVE => tr("Saves the clothes you wear as Outfit 1, Outfit 2...; /outfit save <name>, /outfit rename, /outfit del, /outfit list"),
        t if (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&t) => tr("Enter: wear this outfit (only on the character it was saved on; /outfit load <name>)"),
        PROFILE_SAVE => tr("Saves vehicle switches, speedometer, HUD rows, spawn options, run, swim and fly speed, field of view and key bindings as Profile 1, Profile 2...; /profile save <name>"),
        t if (PROFILE0..PROFILE0 + PROFILE_ROWS).contains(&t) => tr("Enter: puts these settings back (body, god mode, wanted, saves, language and plugins are never in a profile; /profile load <name>)"),
        _ => "",
    }
}

pub fn slider(_i: usize) -> Option<(Option<usize>, usize)> {
    None
}

pub fn activate(g: &Game, i: usize, fwd: bool) -> String {
    match i {
        _ if !fwd => String::new(),
        OUTFIT_SAVE => {
            let name = with_outfits(|v| free_outfit_name(v));
            outfit_save(g, &name)
        }
        t if (OUTFIT0..OUTFIT0 + OUTFIT_ROWS).contains(&t) => match outfit_row(t) {
            Some((n, o)) => wear(g, &n, &o),
            None => tr("no outfit there").into(),
        },
        PROFILE_SAVE => {
            let name = with_profiles(|v| free_profile_name(v));
            profile_save(&name)
        }
        t if (PROFILE0..PROFILE0 + PROFILE_ROWS).contains(&t) => match profile_row(t) {
            Some((n, p)) => load_named(&n, &p),
            None => tr("no profile there").into(),
        },
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outfit_lines_round_trip_and_bad_ones_are_dropped() {
        let o = Outfit { model: 0x1234_5678_9abc_def0, kits: vec![(0xdead_beef, 1), (2, 0xffff_ffff)] };
        assert_eq!(outfit_of(&outfit_line("Beach day", &o)), Some(("Beach day".into(), o.clone())));
        assert_eq!(outfit_of("x\t0\t00000001:00000002"), None, "model 0");
        assert_eq!(outfit_of("x\tzz\t00000001:00000002"), None);
        assert_eq!(outfit_of("x\t1\t"), None, "no pieces");
        assert_eq!(outfit_of("x\t1\t1:2,bad"), None, "a bad piece drops the line");
        assert_eq!(outfit_of("bad;name\t1\t1:2"), None);
        let many = vec!["1:2"; KITS_MAX + 1].join(",");
        assert_eq!(outfit_of(&format!("x\t1\t{many}")), None, "too many pieces");
        let text = format!("{}\njunk\n{}\n{}\n", outfit_line("b", &o), outfit_line("A", &o), outfit_line("B", &o));
        assert_eq!(outfits_of(&text).iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["A", "b"], "sorted, a second B dropped");
    }

    #[test]
    fn an_outfit_only_goes_on_the_model_it_was_saved_on() {
        assert!(!wrong_model(7, 7));
        assert!(wrong_model(7, 8), "another character");
        assert!(wrong_model(7, 0), "a character that could not be read");
    }

    #[test]
    fn outfit_names_and_words() {
        let mut v: Vec<(String, u8)> = Vec::new();
        assert_eq!(free_outfit_name(&v), "Outfit 1");
        v.push(("outfit 1".into(), 0));
        assert_eq!(free_outfit_name(&v), "Outfit 2", "names compare without case");
        // no file in tests: the checks before the file answer first
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        assert_eq!(outfit_cmd(&g, "save"), OUTFIT_USAGE, "save needs a name");
        assert_eq!(outfit_cmd(&g, "load"), OUTFIT_USAGE);
        assert_eq!(outfit_cmd(&g, "rename one"), OUTFIT_USAGE);
        assert_eq!(outfit_cmd(&g, "zap x"), OUTFIT_USAGE);
        assert!(outfit_cmd(&g, "save bad;name").contains("a name is 1 to 24"));
        assert!(outfit_rename("a", "").contains("a name is 1 to 24"));
    }

    #[test]
    fn strict_names_offer_the_closest() {
        let v: Vec<(String, u8)> = vec![("Beach day".into(), 0), ("Night out".into(), 1)];
        assert_eq!(exact(&v, "beach DAY"), Some(0));
        assert_eq!(exact(&v, "beach"), None, "load and del take the whole name");
        assert_eq!(suggest(&v, "beach"), ["Beach day"], "the name a shorter word would pick is offered");
        assert!(suggest(&v, "nite out").contains(&"Night out".to_string()));
    }

    /// Keys a profile must never hold (and some near misses), whatever the file says.
    const EXCLUDED: [&str; 44] = [
        "toggles", "god", "never_wanted", "wanted_hold", "nosave", "freeroam", "lang", "lang_chosen", "partner", "play_as", "playas", "sizes", "face", "height", "body_physics", "body_physics2", "events", "robbery", "rob_keep",
        "combat", "chat_key", "plugins", "plugin", "mp", "multiplayer", "key_open", "key_act", "key_fp", "menu_corner", "bond", "temper", "guards", "people", "traffic", "weather", "ammo", "stamina", "vignette",
        "pad_first_person", "bind_", "bind_zz", "Speedometer", " god", "speedometer ",
    ];

    #[test]
    fn a_profile_takes_no_key_outside_the_safe_list() {
        for k in EXCLUDED {
            assert!(!allowed(k), "{k}");
        }
        // every key settings.txt writes: a profile takes only the harmless ones
        let keys: Vec<String> = crate::settings::current().lines().filter_map(|l| l.split_once('=')).map(|(k, _)| k.to_string()).collect();
        assert!(keys.len() > 20 && keys.iter().any(|k| k == "god") && keys.iter().any(|k| k == "nosave") && keys.iter().any(|k| k == "lang"), "{keys:?}");
        for k in keys.iter().filter(|k| allowed(k)) {
            assert!(["speedo_units", "spawn_opts", "run_speed", "swim_speed", "fly_speed"].contains(&k.as_str()) || k.starts_with(BIND_PREFIX), "settings key {k} must not be in a profile");
        }
        assert!(PROFILE_TOGGLES.iter().all(|t| crate::toggles::NAMES[t.1] == t.2), "the switch indices are the named switches");
        for t in PROFILE_TOGGLES {
            assert!(!["Noclip", "Police ignore me", "Everyone ignores me", "Lock suspect stars", "Skip cutscenes", "Auto-skip checkpoint on fail", "No wallet limit", "Lock relationship (max)"].contains(&t.2), "{}", t.2);
        }
    }

    #[test]
    fn a_hand_edited_profile_loses_every_key_it_may_not_hold() {
        let mut text = String::from("[Edited]\n");
        for k in EXCLUDED {
            text += &format!("{k}=1\n");
        }
        text += "speedometer=1\nbind_78=/heal\nfly_speed=2\n[Only bad]\ngod=1\nnosave=0\nlang=ru\n[bad;name]\nspeedometer=1\n";
        let v = profiles_of(&text);
        assert_eq!(v.len(), 1, "a profile left with nothing is dropped, a bad name too: {v:?}");
        assert_eq!(v[0].0, "Edited");
        assert_eq!(v[0].1, [("speedometer".to_string(), "1".to_string()), ("bind_78".into(), "/heal".into()), ("fly_speed".into(), "2".into())]);
        assert!(profiles_of(&profiles_text(&v)) == v, "written and read back the same");
    }

    #[test]
    fn excluded_values_are_never_applied() {
        use std::sync::atomic::Ordering::Relaxed;
        let before = (crate::player::GOD.load(Relaxed), crate::wanted::NEVER.load(Relaxed), crate::nosave::held());
        let bad: Profile = EXCLUDED.iter().map(|k| (k.to_string(), "1".to_string())).chain([("nosave".to_string(), "0".to_string())]).collect();
        assert_eq!(apply_profile(&bad), (0, 0), "nothing applied, nothing even tried");
        for k in EXCLUDED {
            assert!(!apply_one(k, "1"), "{k}");
        }
        assert_eq!((crate::player::GOD.load(Relaxed), crate::wanted::NEVER.load(Relaxed), crate::nosave::held()), before);
        // the apply path names no setter of an excluded setting
        let src = include_str!("trainerp.rs");
        let body = &src[src.find("fn apply_one(").unwrap()..src.find("/// `/profile save <name>`").unwrap()];
        for no in ["player::", "GOD", "wanted", "nosave", "freeroam", "lang::", "bodyscale", "height", "swap::", "partner", "robbery", "events::", "plugin", "settings::", "character::", "set_bits", "combat::", "director::"] {
            assert!(!body.contains(no), "the profile apply path must not touch {no}");
        }
    }

    #[test]
    fn refused_values_change_nothing() {
        for (k, v) in [("speedometer", "yes"), ("speedo_units", "3"), ("speedo_units", "x"), ("spawn_opts", "8"), ("run_speed", "9"), ("swim_speed", "0"), ("fly_speed", "99"), ("hud", "4"), ("camera_fov", "10"), ("no_shake", "2")] {
            assert!(!apply_one(k, v), "{k}={v}");
        }
        let k = std::cell::Cell::new(0);
        assert!(step_to(2, 4, || k.get(), || k.set(k.get() + 1)) && k.get() == 2);
        k.set(3);
        assert!(step_to(1, 4, || k.get(), || k.set((k.get() + 1) % 4)) && k.get() == 1, "goes round");
        assert!(!step_to(4, 4, || 0, || ()), "out of range");
        assert_eq!(mult(1.5), "1.5");
        assert_eq!(mult(2.0), "2");
        assert_eq!(mult(1.25), "1.25");
    }

    #[test]
    fn a_saved_profile_reads_back() {
        let p = capture();
        assert!(p.iter().all(|(k, _)| allowed(k)), "{p:?}");
        assert!(p.iter().any(|(k, _)| k == BINDS_KEY));
        let v = vec![("Night".to_string(), p)];
        assert_eq!(profiles_of(&profiles_text(&v)), v);
        assert_eq!(profile_cmd("load"), PROFILE_USAGE);
        assert_eq!(profile_cmd("zap"), PROFILE_USAGE);
        assert!(profile_cmd("save bad;name").contains("a name is 1 to 24"));
        assert_eq!(free_profile_name::<u8>(&[]), "Profile 1");
    }

    #[test]
    fn the_first_run_tip_shows_once_per_version() {
        assert!(tip_due("", "1.2.3"), "a first run");
        assert!(tip_due("1.2.2", "1.2.3"), "an update");
        assert!(!tip_due("1.2.3", "1.2.3"));
        assert!(!tip_due(" 1.2.3 ", "1.2.3"));
        let set = |v: &str| {
            let v = v.to_string();
            from_settings(&move |k| (k == "tip_seen").then(|| v.clone()));
        };
        set("0.0.1");
        assert_eq!(first_open_tip(false), None, "not before the settings are loaded");
        assert_eq!(to_settings(), "tip_seen=0.0.1\n", "and the stamp is left alone");
        let tip = crate::lang::english(|| first_open_tip(true)).expect("the first open after an update");
        assert_eq!(tip.lines().count(), 3);
        assert!(tip.contains("/help lists") && tip.contains("/help search") && tip.contains("docs/FEATURES.md") && tip.contains(VERSION), "{tip}");
        assert_eq!(first_open_tip(true), None, "never again");
        // saved and read back (a restart): still not shown
        let saved = to_settings();
        assert_eq!(saved, format!("tip_seen={VERSION}\n"));
        set(saved.trim().trim_start_matches("tip_seen="));
        assert_eq!(first_open_tip(true), None);
        // no stamp (a first run) and a bad one both show it
        from_settings(&|_| None);
        assert!(first_open_tip(true).is_some());
        set("x\ty;z");
        assert!(first_open_tip(true).is_some(), "a bad stamp counts as none");
        assert_eq!(first_open_tip(true), None);
    }

    #[test]
    fn rows_have_labels_and_help() {
        assert!(!label(OUTFIT_SAVE).is_empty());
        assert!(!label(PROFILE_SAVE).is_empty());
        assert!(PROFILE_IDS.iter().all(|i| IDS.contains(i)));
        assert!(IDS.iter().all(|&i| !help(i).is_empty()));
        assert!(IDS.iter().all(|&i| (BASE..END).contains(&i)) && IDS.len() == END - BASE);
        assert!(OUTFIT_IDS.iter().all(|i| IDS.contains(i)));
    }
}
