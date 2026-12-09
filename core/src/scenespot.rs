//! Named scene spots: where the game's placed anim scenes play, from the literals of the strip club
//! program scripts/0x074C5C69.cs (SCENES.md "Scene locations"; not checked in game). The table is
//! text so it reads like the doc; it is parsed once. `go` puts the player you control now
//! (current_player_ped, so after Play-as it is that ped, not the original lead) on a spot, with a
//! ground probe and the table z as the fallback.

use crate::locate::Game;
use crate::scriptthread as st;
use std::sync::OnceLock;

const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;

/// name | label | x | y | z | heading (deg, `-` keeps yours) | interior | needs | confidence | scenes
const TABLE: &str = "
club_floor   | Strip club: floor        | -6382.16 | 3563.26 | 6.69 | -     | strip club | inside the club; dancer from the club program | medium | private private2 lapdance lapdance2 vipdance vipdance2 vipdance3 vipdance4 vipseat vipfinale vipfinale2 vippole vipintro vipwait
main_stage   | Strip club: main stage   | -6368.23 | 3558.76 | 7.09 | -     | strip club | club interior streamed; placed by the game     | high   | stage stage3 tip tip2 tip3 tip4
second_stage | Strip club: second stage | -6365.50 | 3573.40 | 7.54 | -     | strip club | club interior streamed; placed by the game     | medium | stage2
cage         | Strip club: cage         | -6371.40 | 3589.69 | 7.09 | -1.53 | strip club | club interior streamed; placed by the game     | high   | cage tip5
vip_booth    | Strip club: VIP booth    | -6380.76 | 3559.09 | 6.74 | -     | strip club | inside the club                                | medium |
";

#[derive(Clone, Debug, PartialEq)]
pub struct SpotRow {
    pub name: &'static str,
    pub label: &'static str,
    pub at: [f32; 3],
    pub heading: Option<f32>,
    pub interior: &'static str,
    pub needs: &'static str,
    pub confidence: &'static str,
    pub scenes: Vec<&'static str>,
}

/// Parses TABLE-shaped text; blank lines and `#` lines are skipped.
pub fn parse(text: &'static str) -> Result<Vec<SpotRow>, String> {
    let mut out: Vec<SpotRow> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let c: Vec<&'static str> = line.split('|').map(str::trim).collect();
        if c.len() != 10 {
            return Err(format!("line {n}: {} columns, want 10", c.len()));
        }
        let num = |s: &str| s.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("line {n}: bad number {s}"));
        let heading = if c[5] == "-" { None } else { Some(num(c[5])?) };
        if c[0].is_empty() || out.iter().any(|r| r.name == c[0]) {
            return Err(format!("line {n}: empty or repeated name {}", c[0]));
        }
        out.push(SpotRow {
            name: c[0],
            label: c[1],
            at: [num(c[2])?, num(c[3])?, num(c[4])?],
            heading,
            interior: c[6],
            needs: c[7],
            confidence: c[8],
            scenes: c[9].split_whitespace().collect(),
        });
    }
    Ok(out)
}

pub fn spots() -> &'static [SpotRow] {
    static S: OnceLock<Vec<SpotRow>> = OnceLock::new();
    S.get_or_init(|| parse(TABLE).expect("scene spot table"))
}

pub fn find(name: &str) -> Option<&'static SpotRow> {
    spots().iter().find(|r| r.name == name)
}

/// The spot a scene needs, if it only plays at one.
pub fn for_scene(scene: &str) -> Option<&'static SpotRow> {
    spots().iter().find(|r| r.scenes.contains(&scene))
}

/// Menu labels (translated in every locale).
pub fn tr_labels() -> impl Iterator<Item = &'static str> {
    spots().iter().map(|r| r.label)
}

/// Menu help for a scene row: which spot it needs.
pub fn hint(scene: &str) -> Option<&'static str> {
    static H: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    let h = H.get_or_init(|| {
        spots()
            .iter()
            .flat_map(|r| {
                let s: &'static str = Box::leak(format!("Needs spot {} ({}): Go to scene spot first, or scene {{name}} at club", r.name, r.needs).into_boxed_str());
                r.scenes.iter().map(move |&n| (n, s))
            })
            .collect()
    });
    h.iter().find(|e| e.0 == scene).map(|e| e.1)
}

/// The z to stand at: the probed ground if it is near the table's floor (a probe from above can hit
/// the club roof or miss the interior), else the table z.
pub fn pick_z(table: f32, probed: Option<f32>) -> f32 {
    match probed {
        Some(z) if z.is_finite() && (z - table).abs() <= 2.0 => z,
        _ => table,
    }
}

/// Puts the player you control now on the spot. Returns the reply line.
pub fn go(g: &Game, name: &str) -> String {
    let Some(r) = find(name) else { return format!("no spot {name} (scenespot list)") };
    let me = match crate::game::current_player_ped(g) {
        Ok(p) => p,
        Err(_) => return "no player".into(),
    };
    let probed = crate::spawn::ground_z(g, r.at[0], r.at[1], r.at[2] + 1.5);
    let z = pick_z(r.at[2], probed);
    if !crate::spawn::teleport(g, me, [r.at[0], r.at[1], z + 0.5]) {
        return "teleport failed".into();
    }
    if let Some(h) = r.heading {
        st::entity_cmd(g.base, me, SET_ENTITY_HEADING, &[u64::from(h.to_bits())]);
    }
    let how = if probed.is_some_and(|p| pick_z(r.at[2], Some(p)) == p) { "ground" } else { "table z" };
    format!("{}: {:.2}, {:.2}, {:.2} ({how}, {} confidence)", r.label, r.at[0], r.at[1], z, r.confidence)
}

/// devcmd: `scenespot list`, `scenespot <name>` (go), `scenespot for <scene>`.
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    match args {
        [] | ["list"] => spots().iter().map(|r| r.name).collect::<Vec<_>>().join(" "),
        ["for", s] => match for_scene(s) {
            Some(r) => format!("{s}: spot {} ({})", r.name, r.needs),
            None => format!("{s}: no spot needed (plays where its first actor stands)"),
        },
        [n] => go(g, n),
        _ => "scenespot list | <name> | for <scene>".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_parses_and_looks_up() {
        let s = spots();
        assert_eq!(s.len(), 5);
        let c = find("cage").unwrap();
        assert_eq!(c.at, [-6371.40, 3589.69, 7.09]);
        assert_eq!(c.heading, Some(-1.53));
        assert_eq!(find("main_stage").unwrap().heading, None);
        assert_eq!(for_scene("tip5").unwrap().name, "cage");
        assert_eq!(for_scene("lapdance").unwrap().name, "club_floor");
        assert!(for_scene("kiss").is_none());
        assert!(find("nowhere").is_none());
        assert!(hint("stage").unwrap().contains("main_stage"));
        assert!(hint("robots").is_none());
    }

    #[test]
    fn bad_rows_are_rejected() {
        assert!(parse("a | b | 1 | 2 | 3 | - | i | n | c").is_err());
        assert!(parse("a | b | x | 2 | 3 | - | i | n | c | s").is_err());
        assert!(parse("a | b | 1 | 2 | 3 | - | i | n | c | s\na | b | 1 | 2 | 3 | - | i | n | c | s").is_err());
        assert_eq!(parse("# c\n\na | b | 1 | 2 | 3 | 90 | i | n | c | s t").unwrap()[0].scenes, ["s", "t"]);
    }

    /// Every scene with a spot in scene.rs has the same spot here, and every listed scene exists.
    #[test]
    fn agrees_with_scene_rs() {
        for d in crate::scene::LIST {
            let old = crate::scene::spot(d.name).map(|s| s.at);
            assert_eq!(old, for_scene(d.name).map(|r| r.at), "{}", d.name);
        }
        for r in spots() {
            for n in &r.scenes {
                assert!(crate::scene::LIST.iter().any(|d| d.name == *n), "{n}");
            }
        }
    }

    #[test]
    fn ground_probe_falls_back() {
        assert_eq!(pick_z(7.09, Some(7.3)), 7.3);
        assert_eq!(pick_z(7.09, Some(15.0)), 7.09);
        assert_eq!(pick_z(7.09, None), 7.09);
        assert_eq!(pick_z(7.09, Some(f32::NAN)), 7.09);
    }
}
