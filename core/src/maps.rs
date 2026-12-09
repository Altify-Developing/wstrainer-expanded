// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::shape::Act;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const REQUEST_IPL: u64 = 0x8565_1925_A689_83A5;
const REMOVE_IPL: u64 = 0x4BFE_B469_A5C1_A308;
const LOOKUP: u64 = 0x023D_7400;
const LOOKUP_BYTES: [u8; 30] = [
    0x56, 0x57, 0x44, 0x8b, 0x0d, 0x1f, 0x05, 0xa2, 0x07, 0xb0, 0x03, 0x45, 0x85, 0xc9, 0x0f, 0x84, 0x9d, 0x00, 0x00, 0x00, 0x41, 0x89, 0xca, 0x48, 0x8b, 0x15, 0x12, 0x05, 0xa2, 0x07,
];
const GROUP: usize = 0x210;
const OFF: u8 = 3;

pub const PAGE: usize = 450;
const NAMED: usize = 451;
const ON_NOW: usize = 452;
const ALL: usize = 453;
pub const MINI: usize = 455;
pub const LAST: usize = 459;

const HEAD: u64 = 2 << 32;
const PART: u64 = 3 << 32;
const MAP: u64 = 4 << 32;
const RETURN: u64 = 5 << 32;
const UNLOAD: u64 = 6 << 32;
const STATUS: u64 = 7 << 32;

static STATES: Mutex<Option<HashMap<u64, u8>>> = Mutex::new(None);
static SHOWN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn names() -> &'static HashMap<u64, String> {
    static N: OnceLock<HashMap<u64, String>> = OnceLock::new();
    N.get_or_init(|| {
        crate::props::data_text("ipl-names.tsv")
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t'))
            .filter_map(|(h, n)| Some((u64::from_str_radix(h, 16).ok()?, n.to_string())))
            .collect()
    })
}

fn read_parts(g: &Game) -> Option<Vec<(u64, u8)>> {
    let at = g.base + LOOKUP;
    let code = crate::mem::read_bytes(at, LOOKUP_BYTES.len())?;
    if code[..] != LOOKUP_BYTES {
        return None;
    }
    let disp = |o: usize| i64::from(i32::from_le_bytes([code[o], code[o + 1], code[o + 2], code[o + 3]]));
    let count = crate::mem::read::<u32>((at as i64 + 9 + disp(5)) as u64)? as usize;
    let table = crate::mem::read::<u64>((at as i64 + 0x1E + disp(0x1A)) as u64)?;
    if count == 0 || count > 1 << 16 || !count.is_power_of_two() {
        return (count == 0).then(Vec::new);
    }
    let bytes = crate::mem::read_bytes(table, count * GROUP)?;
    Some(parse(&bytes))
}

fn parse(bytes: &[u8]) -> Vec<(u64, u8)> {
    let mut out = Vec::new();
    for b in bytes.chunks_exact(GROUP) {
        for i in (0..16).filter(|&i| b[i] < 0x80) {
            let s = 0x10 + i * 32;
            let key = u64::from_le_bytes(b[s..s + 8].try_into().unwrap());
            let known = u32::from_le_bytes(b[s + 0xC..s + 0x10].try_into().unwrap());
            if key != 0 && known != 0 {
                out.push((key, b[s + 0x18]));
            }
        }
    }
    out
}

fn refresh(g: &Game) -> bool {
    let parts = read_parts(g);
    let ok = parts.is_some();
    *STATES.lock().unwrap() = parts.map(|p| p.into_iter().collect());
    ok
}

fn state(key: u64) -> Option<u8> {
    STATES.lock().unwrap().as_ref().and_then(|s| s.get(&key).copied())
}

fn part_label(key: u64) -> String {
    names().get(&key).cloned().unwrap_or_else(|| format!("{key:016x}"))
}

pub fn title(tag: usize) -> String {
    match tag {
        NAMED => tr("Named map parts"),
        ON_NOW => tr("Map parts on now"),
        ALL => tr("All map parts"),
        MINI => tr("Minigame maps"),
        _ => tr("Interiors"),
    }
    .into()
}

pub fn back(tag: usize) -> Option<usize> {
    (NAMED..=ALL).contains(&tag).then_some(PAGE)
}

pub fn rows(g: &Game, tag: usize) -> Vec<(u64, String)> {
    match tag {
        MINI => (0..MAPS.len() as u64).map(|i| (MAP | i, String::new())).chain([(RETURN, String::new()), (UNLOAD, String::new()), (STATUS, String::new())]).collect(),
        PAGE => {
            refresh(g);
            (0..4).map(|i| (HEAD | i, String::new())).collect()
        }
        _ => {
            refresh(g);
            let s = STATES.lock().unwrap();
            let Some(s) = s.as_ref() else { return vec![(HEAD, String::new())] };
            let n = names();
            let mut keys: Vec<u64> = s.iter().filter(|(k, st)| match tag {
                NAMED => n.contains_key(k),
                ON_NOW => **st != OFF,
                _ => true,
            }).map(|(k, _)| *k).collect();
            keys.sort_by(|a, b| (n.get(a).is_none(), n.get(a), a).cmp(&(n.get(b).is_none(), n.get(b), b)));
            *SHOWN.lock().unwrap() = keys.clone();
            (0..keys.len() as u64).map(|i| (PART | i, String::new())).collect()
        }
    }
}

fn shown(id: u64) -> Option<u64> {
    SHOWN.lock().unwrap().get((id & 0xffff_ffff) as usize).copied()
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

pub fn label(id: u64, _: &str) -> String {
    let k = id & 0xffff_ffff;
    match id & !0xffff_ffff {
        HEAD => match k {
            0 => match STATES.lock().unwrap().as_ref() {
                Some(s) => format!("{}: {}", tr("Map parts the game has"), tr("{n}, {on} on").replacen("{n}", &s.len().to_string(), 1).replacen("{on}", &s.values().filter(|&&v| v != OFF).count().to_string(), 1)),
                None => format!("{}: {}", tr("Map parts the game has"), tr("not found")),
            },
            1 => format!("{}  \u{25b8}", tr("Named map parts")),
            2 => format!("{}  \u{25b8}", tr("Map parts on now")),
            _ => format!("{}  \u{25b8}", tr("All map parts")),
        },
        PART => shown(id).map_or(String::new(), |key| format!("{}: {}", part_label(key), on_off(state(key).is_some_and(|s| s != OFF)))),
        MAP => MAPS.get(k as usize).map_or(String::new(), |m| {
            let on = m.parts.iter().all(|&p| state(p).is_some_and(|s| s != OFF));
            format!("{} {}{}", tr("Go to"), m.name, if on { format!(" ({})", tr("loaded")) } else { String::new() })
        }),
        RETURN => format!("{}{}", tr("Return to where I was"), if SPOT.lock().unwrap().is_some() { format!(" ({})", tr("kept")) } else { String::new() }),
        UNLOAD => format!("{} ({})", tr("Unload minigame maps"), LOADED.lock().unwrap().len()),
        _ => format!("{}: {}", tr("Status"), STATUS_TEXT.lock().unwrap()),
    }
}

pub fn hint(id: u64) -> &'static str {
    tr(match id & !0xffff_ffff {
        HEAD if id & 0xffff_ffff == 0 => "Writes every map part with its state and name to the log",
        HEAD => "Map parts (IPLs) the game holds: switch one on to load it, off to remove it",
        PART => "On asks the game to load this map part, off removes it; the state shown is read back from the game. Loading may show nothing unless you are at its place",
        MAP => "Loads this minigame's map (two map parts), then takes you there; 15 s at most. Where you stood is kept for Return",
        RETURN => "Back to where you stood before the first minigame map; the map parts stay loaded",
        UNLOAD => "Removes the minigame map parts this page loaded, no others. Return first: standing on a removed map you fall",
        _ => "What the last Go to, Return or Unload did",
    })
}

pub fn act(id: u64) -> Act {
    match id & !0xffff_ffff {
        HEAD => match id & 0xffff_ffff {
            0 => Act::Run,
            k => Act::Page(PAGE + k as usize),
        },
        STATUS => Act::Say(label(id, "")),
        _ => Act::Run,
    }
}

pub fn run(g: &Game, id: u64) -> String {
    let k = (id & 0xffff_ffff) as usize;
    match id & !0xffff_ffff {
        HEAD => dump(g),
        PART => shown(id).map_or(String::new(), |key| switch(g, key)),
        MAP => go(g, k),
        RETURN => go_back(g),
        UNLOAD => unload(g),
        _ => String::new(),
    }
}

fn dump(g: &Game) -> String {
    let Some(p) = read_parts(g) else { return tr("the game's map part table was not found").into() };
    let n = names();
    for (k, s) in &p {
        log!("maps: {k:016x} {} {}", if *s == OFF { "off" } else { "on " }, n.get(k).map_or("", String::as_str));
    }
    let named = p.iter().filter(|(k, _)| n.contains_key(k)).count();
    tr("{n} map parts ({m} named): see the log").replacen("{n}", &p.len().to_string(), 1).replacen("{m}", &named.to_string(), 1)
}

fn cmd(id: u64, key: u64) -> bool {
    crate::scriptthread::cmd(id, &[key]).is_some()
}

fn wait_for(g: &Game, keys: &[u64], on: bool, ms: u64) -> bool {
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        refresh(g);
        if keys.iter().all(|&k| state(k).is_some_and(|s| (s != OFF) == on)) {
            return true;
        }
        if Instant::now() >= until || !crate::nap(Duration::from_millis(250)) {
            return false;
        }
    }
}

fn switch(g: &Game, key: u64) -> String {
    let want = !state(key).is_some_and(|s| s != OFF);
    if !cmd(if want { REQUEST_IPL } else { REMOVE_IPL }, key) {
        return tr("{label}: the game has no such command").replacen("{label}", &part_label(key), 1);
    }
    let done = wait_for(g, &[key], want, 1500);
    log!("maps: {key:016x} asked {}, reads {:?}", on_off(want), state(key));
    let now = state(key).is_some_and(|s| s != OFF);
    let mut s = format!("{}: {}", part_label(key), on_off(now));
    if !done {
        s += &format!(" ({})", tr("the game did not change it yet"));
    }
    s
}

struct Map {
    name: &'static str,
    parts: [u64; 2],
    at: [f32; 3],
}

const MAPS: [Map; 3] = [
    Map { name: "Street Trash III", parts: [0xC2E8_0F6D_4F63_D7D0, 0x9869_4C7D_DA39_7FB9], at: [2069.64, -6593.71, 150.48] },
    Map { name: "Tenebrae Lux", parts: [0x7B71_5616_09A4_9F33, 0x6413_162A_32AE_322D], at: [-9892.10, -2895.01, 0.97] },
    Map { name: "Time Jackers Rewind", parts: [0xDB56_42EB_33E2_1097, 0xE538_FBC2_AC3C_CCB4], at: [1246.0436, -6330.333, 163.8904] },
];

static SPOT: Mutex<Option<[f32; 3]>> = Mutex::new(None);
static LOADED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);
static STATUS_TEXT: Mutex<String> = Mutex::new(String::new());

fn say(s: String) -> String {
    *STATUS_TEXT.lock().unwrap() = s.clone();
    s
}

pub(crate) fn put(g: &Game, at: [f32; 3]) -> Result<(), String> {
    let ped = crate::game::player_ped(g).map_err(|_| tr("there is no player to move").to_string())?;
    let (e, _) = crate::menu::carried(g, ped);
    crate::menu::left(g, e);
    if !crate::spawn::teleport(g, e, at) {
        return Err(tr("teleport failed").into());
    }
    let hold = |on: u64| crate::scriptthread::entity_cmd(g.base, e, 0x294E_68AB_8261_0485, &[on]);
    hold(1);
    crate::nap(Duration::from_millis(2000));
    crate::spawn::teleport(g, e, at);
    hold(0);
    Ok(())
}

fn go(g: &Game, i: usize) -> String {
    let Some(m) = MAPS.get(i) else { return String::new() };
    if BUSY.swap(true, Ordering::SeqCst) {
        return tr("Still loading a map: wait for it").into();
    }
    let r = go_inner(g, m);
    BUSY.store(false, Ordering::SeqCst);
    say(r)
}

fn go_inner(g: &Game, m: &Map) -> String {
    if !refresh(g) {
        return tr("the game's map part table was not found").into();
    }
    for &p in &m.parts {
        if !cmd(REQUEST_IPL, p) {
            return format!("{}: {}", m.name, tr("the game's map part commands were not found"));
        }
        let mut l = LOADED.lock().unwrap();
        if !l.contains(&p) {
            l.push(p);
        }
    }
    if !wait_for(g, &m.parts, true, 15_000) {
        return format!("{}: {}", m.name, tr("the map did not load in 15 s; you were not moved"));
    }
    let Ok(ped) = crate::game::player_ped(g) else { return format!("{}: {}", m.name, tr("loaded, but there is no player to move")) };
    let (e, _) = crate::menu::carried(g, ped);
    let here = crate::game::world_position(e);
    if let Err(e) = put(g, m.at) {
        return format!("{}: {} ({e})", m.name, tr("loaded, but not moved"));
    }
    let mut spot = SPOT.lock().unwrap();
    if spot.is_none() {
        *spot = here;
    }
    log!("maps: at {} (kept {:?})", m.name, *spot);
    format!("{}: {}", m.name, tr("loaded; you are there"))
}

fn go_back(g: &Game) -> String {
    let Some(at) = *SPOT.lock().unwrap() else { return say(tr("No spot to return to: go to a minigame map first").into()) };
    if let Err(e) = put(g, [at[0], at[1], at[2] + 0.5]) {
        return say(format!("{}: {e}", tr("Not done")));
    }
    *SPOT.lock().unwrap() = None;
    say(tr("Back where you were; the minigame maps stay loaded").into())
}

fn unload(g: &Game) -> String {
    let parts = std::mem::take(&mut *LOADED.lock().unwrap());
    if parts.is_empty() {
        return say(tr("No minigame map parts to unload").into());
    }
    for &p in &parts {
        cmd(REMOVE_IPL, p);
    }
    refresh(g);
    say(tr("Minigame maps unloaded ({n} map parts)").replacen("{n}", &parts.len().to_string(), 1))
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    let mut v: Vec<&str> = [HEAD, HEAD | 1, PART, MAP, RETURN, UNLOAD, STATUS].iter().map(|&id| hint(id)).collect();
    v.extend(["Named map parts", "Map parts on now", "All map parts", "Minigame maps", "Interiors"]);
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_groups() {
        let mut b = vec![0x80u8; super::GROUP * 2];
        b[3] = 0x11;
        let s = 0x10 + 3 * 32;
        b[s..s + 8].copy_from_slice(&0x1234_5678_9abc_def0u64.to_le_bytes());
        b[s + 0xC..s + 0x10].copy_from_slice(&1u32.to_le_bytes());
        b[s + 0x18] = 0;
        assert_eq!(super::parse(&b), vec![(0x1234_5678_9abc_def0, 0)]);
    }
}
