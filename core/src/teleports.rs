// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Teleport > Landmarks: a fixed list of places. Right / Enter goes there, Left saves where you
//! stand as that place. No verified GTA VI coordinates exist yet, so the list ships empty and the
//! positions live in landmarks.txt beside the mod (`Name=x,y,z` per line; share it, edit it).
//! Also typed coordinates (gaps4): Teleport > Type coordinates opens the search box with `tp `;
//! `tp x y z` (or `x, y, z`) there, or the devcmd `tp x y z`, goes to that point.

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
/// Teleport > Type coordinates (opens the menu search with `tp `), after the places.
pub const TYPE: usize = BASE + PLACES.len();
pub const END: usize = TYPE + 1;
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

/// Typed coordinates: `tp x y z`, `x y z`, `x, y, z` (optional `tp`, commas or spaces). Three
/// finite numbers inside the map's plausible bounds (|x|, |y| <= 20000, -500 <= z <= 5000).
pub fn parse_coords(text: &str) -> Option<[f32; 3]> {
    let t = text.trim();
    let t = t.strip_prefix("tp").or_else(|| t.strip_prefix("TP")).unwrap_or(t);
    let parts: Vec<&str> = t.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    let [x, y, z] = parts.as_slice() else { return None };
    let n = [x.parse::<f32>().ok()?, y.parse::<f32>().ok()?, z.parse::<f32>().ok()?];
    (n.iter().all(|c| c.is_finite()) && n[0].abs() <= 20000.0 && n[1].abs() <= 20000.0 && (-500.0..=5000.0).contains(&n[2])).then_some(n)
}

/// Go to a point with the car you are in (the landmarks' path): 0.5 m above it, car set on its wheels.
pub fn to_point(g: &Game, p: [f32; 3], what: &str) -> String {
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    let (e, car) = crate::menu::carried(g, ped);
    if !crate::spawn::teleport(g, e, [p[0], p[1], p[2] + 0.5]) {
        return "teleport failed".into();
    }
    if car {
        crate::scriptthread::entity_cmd(g.base, e, crate::scriptthread::SET_VEHICLE_ON_GROUND_PROPERLY, &[0, 0, 0]);
    }
    log!("teleports: {what} {:.0}, {:.0}, {:.0} (car {car})", p[0], p[1], p[2]);
    format!("{} {what}", tr("at"))
}

/// Teleport to typed coordinates (menu search or devcmd).
pub fn to_coords(g: &Game, text: &str) -> String {
    match parse_coords(text) {
        Some(p) => to_point(g, p, &format!("{:.1}, {:.1}, {:.1}", p[0], p[1], p[2])),
        None => tr("type three numbers: tp x y z").into(),
    }
}

pub fn label(i: usize) -> String {
    if i == TYPE {
        return tr("Type coordinates").into();
    }
    let k = i - BASE;
    match with(|v| v[k]) {
        Some(_) => PLACES[k].to_string(),
        None => format!("{}  {}", PLACES[k], tr("(not set: Left saves here)")),
    }
}

pub fn help(i: usize) -> &'static str {
    if i == TYPE {
        return tr("Opens the search box with tp: type x y z (minus and dot work, commas optional), Enter goes there");
    }
    tr("Right / Enter: go there (with your car). Left: save where you stand as this place (landmarks.txt)")
}

pub fn go(g: &Game, i: usize) -> String {
    if i == TYPE {
        // menu.rs opens the search box for this row; reached only from a remote or devcmd run
        return help(i).into();
    }
    let k = i - BASE;
    let Some(p) = with(|v| v[k]) else { return format!("{}: {}", PLACES[k], tr("not set yet; stand there and press Left")) };
    to_point(g, p, PLACES[k])
}

pub fn record(g: &Game, i: usize) -> String {
    if i == TYPE {
        return String::new();
    }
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

    #[test]
    fn parses_typed_coordinates() {
        use super::parse_coords as p;
        assert_eq!(p("tp 100 -200.5 30"), Some([100.0, -200.5, 30.0]));
        assert_eq!(p("  -1234.5, 567 ,12.25 "), Some([-1234.5, 567.0, 12.25]));
        assert_eq!(p("TP 1,2,3"), Some([1.0, 2.0, 3.0]));
        assert_eq!(p("tp1 2 3"), Some([1.0, 2.0, 3.0]));
        assert_eq!(p("tp 1 2"), None);
        assert_eq!(p("tp 1 2 3 4"), None);
        assert_eq!(p("tp a b c"), None);
        assert_eq!(p("tp 1 2 nan"), None);
        assert_eq!(p("tp 1 2 inf"), None);
        assert_eq!(p("tp 30000 0 0"), None);
        assert_eq!(p("tp 0 0 -600"), None);
        assert_eq!(p("teleport"), None);
        assert_eq!(p(""), None);
    }
}
