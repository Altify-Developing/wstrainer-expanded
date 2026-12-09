// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::game::{player_ped, world_position};
use crate::locate::Game;
use crate::log;
use crate::mem::read;
use std::path::PathBuf;
use std::sync::Mutex;

struct State {
    props: Vec<(String, u64)>,
    at: usize,
    spawned: Vec<u64>,
}

static STATE: Mutex<State> = Mutex::new(State { props: Vec::new(), at: 0, spawned: Vec::new() });

pub fn data_file(name: &str) -> Option<PathBuf> {
    let beside = crate::log::beside(name)?;
    if beside.exists() {
        return Some(beside);
    }
    let dev = std::fs::read_to_string(crate::log::beside("worldsmith.dev")?).ok()?;
    let ws = PathBuf::from(dev.trim()).ancestors().nth(4)?.to_path_buf();
    Some(ws.join("research").join(name)).filter(|p| p.exists())
}

pub fn data_text(name: &str) -> Option<String> {
    data_file(name).and_then(|p| std::fs::read_to_string(p).ok()).or_else(|| embedded(name).and_then(|v| String::from_utf8(v).ok()))
}

#[cfg(feature = "embed")]
fn embedded(name: &str) -> Option<Vec<u8>> {
    macro_rules! files {
        ($($f:literal),*) => { match name { $($f => Some(include_bytes!(concat!(env!("WORLDSMITH_DATA"), "/", $f)).to_vec()),)* _ => None } };
    }
    files!("names.txt", "names2.txt", "vehicles.txt", "props.txt", "vehicle-names.txt", "property-names.tsv", "liveries.tsv", "unique-variants.tsv", "vehicle-presets.tsv", "ped-models.tsv", "weapon-models.txt", "wardrobe.txt", "appearance.txt", "emotes.tsv", "weapon-presets.txt", "prop-catalogue.tsv", "ipl-names.tsv", "animals.tsv", "director-catalog.tsv", "director-preset-beach-party.xml", "director-preset-outdoor-gym.xml", "director-preset-picnic.xml")
}

#[cfg(not(feature = "embed"))]
fn embedded(_: &str) -> Option<Vec<u8>> {
    None
}

pub fn list() -> Vec<(String, u64)> {
    STATE.lock().unwrap().props.clone()
}

pub fn remember(o: u64) {
    STATE.lock().unwrap().spawned.push(o);
}

fn parse(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|l| {
            let (name, hash) = l.split('#').next()?.split_once('=')?;
            let h = u64::from_str_radix(hash.trim().trim_start_matches("0x"), 16).ok()?;
            Some((name.trim().to_string(), h))
        })
        .collect()
}

pub fn load() {
    let Some(text) = data_text("props.txt") else { return log!("props: no props.txt; F11 copies the nearest prop") };
    let props = parse(&text);
    log!("props: {} props", props.len());
    let mut s = STATE.lock().unwrap();
    s.at = s.at.min(props.len().saturating_sub(1));
    s.props = props;
}

pub fn step(by: isize) {
    let mut s = STATE.lock().unwrap();
    if s.props.is_empty() {
        return;
    }
    let n = s.props.len() as isize;
    s.at = ((s.at as isize + by).rem_euclid(n)) as usize;
    log!("props: {}/{}: {}", s.at + 1, n, s.props[s.at].0);
}

pub fn spawn(g: &Game) {
    let Some((name, hash)) = ({ let s = STATE.lock().unwrap(); s.props.get(s.at).cloned() }) else {
        if let Some(o) = crate::spawn::spawn_ahead(g, 3.0) {
            STATE.lock().unwrap().spawned.push(o);
        }
        return;
    };
    let Some(model) = crate::spawn::model_by_hash(g, hash) else { return log!("props: {name}: model {hash:#x} not in this build") };
    let (Ok(ped), Some(mi)) = (player_ped(g), crate::spawn::model_info(g, model)) else { return };
    let (Some(me), Some(rot)) = (world_position(ped), read::<[[f32; 4]; 3]>(ped + 0x40)) else { return };
    let r = read::<f32>(mi + 0x2c).unwrap_or(1.0).clamp(0.3, 10.0);
    let bottom = read::<f32>(mi + 0x38).unwrap_or(0.0);
    let ahead = 1.0 + r;
    let at = [me[0] + rot[1][0] * ahead, me[1] + rot[1][1] * ahead, me[2] - 1.0 - bottom];
    match crate::spawn::spawn_model(g, model, at, [-rot[1][0], -rot[1][1]]) {
        Some(o) => {
            log!("props: spawned {name} ({o:#x}) {ahead:.1} m ahead; textures may take a few seconds");
            STATE.lock().unwrap().spawned.push(o);
        }
        None => log!("props: {name}: spawn failed"),
    }
}

static RECENT: Mutex<Vec<u64>> = Mutex::new(Vec::new());

pub fn used(hash: u64) {
    let mut r = RECENT.lock().unwrap();
    r.retain(|&h| h != hash);
    r.insert(0, hash);
    r.truncate(20);
}

pub fn recent() -> Vec<u64> {
    RECENT.lock().unwrap().clone()
}

pub fn count() -> usize {
    STATE.lock().unwrap().spawned.len()
}

pub fn delete_last() -> String {
    match STATE.lock().unwrap().spawned.pop() {
        Some(o) => {
            crate::spawn::release(o);
            log!("props: deleted {o:#x}");
            crate::lang::tr("Deleted the last prop").into()
        }
        None => crate::lang::tr("No prop of yours is out").into(),
    }
}

pub fn delete_all() -> String {
    let all = std::mem::take(&mut STATE.lock().unwrap().spawned);
    if all.is_empty() {
        return crate::lang::tr("No prop of yours is out").into();
    }
    for &o in &all {
        crate::spawn::release(o);
    }
    log!("props: deleted {} props", all.len());
    crate::lang::tr("Deleted {n} props of yours").replacen("{n}", &all.len().to_string(), 1)
}

pub fn remove_last() {
    if let Some(o) = STATE.lock().unwrap().spawned.pop() {
        crate::spawn::release(o);
        log!("props: removed {o:#x}");
    }
}
