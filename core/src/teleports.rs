// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Teleport > Landmarks: a fixed list of places. Right / Enter goes there, Left saves where you
//! stand as that place. No verified GTA VI coordinates exist yet, so the list ships empty and the
//! positions live in landmarks.txt beside the mod (`Name=x,y,z` per line; share it, edit it).

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use std::sync::Mutex;

/// Place names from the game and its marketing; not translated.
pub const PLACES: [&str; 16] = [
    "Vice City downtown",
    "Little Cuba",
    "Vice Beach",
    "Ocean Beach",
    "Vice City airport",
    "Port Gellhorn",
    "Gellhorn Raceway",
    "Leonida Keys",
    "Grassrivers",
    "Ambrosia",
    "Mount Kalaga",
    "Kelly County",
    "Strip club",
    "Jason's safehouse",
    "Lucia's safehouse",
    "Shared safehouse",
];

pub const BASE: usize = 4100;
pub const END: usize = BASE + PLACES.len();
pub const IDS: [usize; PLACES.len()] = {
    let mut a = [0; PLACES.len()];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

static AT: Mutex<Option<Vec<Option<[f32; 3]>>>> = Mutex::new(None);
const FILE: &str = "landmarks.txt";

fn parse(text: &str) -> Vec<Option<[f32; 3]>> {
    let mut v = vec![None; PLACES.len()];
    for l in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let Some((name, xyz)) = l.split_once('=') else { continue };
        let n: Vec<f32> = xyz.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if let (Some(k), [x, y, z]) = (PLACES.iter().position(|p| p.eq_ignore_ascii_case(name.trim())), n.as_slice())
            && [x, y, z].iter().all(|c| c.is_finite())
        {
            v[k] = Some([*x, *y, *z]);
        }
    }
    v
}

fn with<R>(f: impl FnOnce(&mut Vec<Option<[f32; 3]>>) -> R) -> R {
    let mut at = AT.lock().unwrap();
    let v = at.get_or_insert_with(|| parse(&crate::log::beside(FILE).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()));
    f(v)
}

fn save(v: &[Option<[f32; 3]>]) {
    let mut out = String::from("# worldsmith landmarks: Name=x,y,z (Teleport > Landmarks, Left saves where you stand)\n");
    for (name, p) in PLACES.iter().zip(v) {
        if let Some(p) = p {
            out += &format!("{name}={:.2},{:.2},{:.2}\n", p[0], p[1], p[2]);
        }
    }
    if let Some(path) = crate::log::beside(FILE) {
        let _ = std::fs::write(path, out);
    }
}

pub fn label(i: usize) -> String {
    let k = i - BASE;
    match with(|v| v[k]) {
        Some(_) => PLACES[k].to_string(),
        None => format!("{}  {}", PLACES[k], tr("(not set: Left saves here)")),
    }
}

pub fn help(_i: usize) -> &'static str {
    tr("Right / Enter: go there (with your car). Left: save where you stand as this place (landmarks.txt)")
}

pub fn go(g: &Game, i: usize) -> String {
    let k = i - BASE;
    let Some(p) = with(|v| v[k]) else { return format!("{}: {}", PLACES[k], tr("not set yet; stand there and press Left")) };
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    let (e, car) = crate::menu::carried(g, ped);
    if !crate::spawn::teleport(g, e, [p[0], p[1], p[2] + 0.5]) {
        return "teleport failed".into();
    }
    if car {
        crate::scriptthread::entity_cmd(g.base, e, crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[0, 0, 0]);
    }
    log!("teleports: {} {:.0}, {:.0}, {:.0} (car {car})", PLACES[k], p[0], p[1], p[2]);
    format!("{} {}", tr("at"), PLACES[k])
}

pub fn record(g: &Game, i: usize) -> String {
    let k = i - BASE;
    let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return "no player".into() };
    with(|v| {
        v[k] = Some(p);
        save(v);
    });
    log!("teleports: saved {} at {:.1}, {:.1}, {:.1}", PLACES[k], p[0], p[1], p[2]);
    format!("{} {}: {:.0}, {:.0}", tr("saved"), PLACES[k], p[0], p[1])
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_landmarks() {
        let v = super::parse("# c\nvice beach=1,2,3\nGellhorn Raceway = 4.5, -6, 7\nnowhere=1,2,3\nAmbrosia=1,2\n");
        assert_eq!(v[2], Some([1.0, 2.0, 3.0]));
        assert_eq!(v[6], Some([4.5, -6.0, 7.0]));
        assert_eq!(v.iter().flatten().count(), 2);
    }
}
