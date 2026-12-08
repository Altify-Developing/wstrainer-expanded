// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//! poses.toml: live tuning of the procedural poses without a rebuild (director5).
//!
//! A small TOML subset, one table per pose (a POSES name or a group role spec name):
//! ```toml
//! [salute]
//! SKEL_R_UpperArm = [30, 75, 0]   # [flex, out, swing] degrees, replaces that bone
//! SKEL_R_Forearm = [0, 110]       # missing values are 0
//! spine = -5                      # total spine bend, split over the four spine bones
//! lift = -0.45                    # root height (m); lift = [x, y, z] sets all three
//! ```
//! Values use the SPECS convention (out / swing outward-positive on _L_ / _R_ bones). Angles are
//! clamped to +-180 degrees, spine to +-180, lift to +-1.3 m, so the 1.5x intensity cap stays
//! inside the hook's limits. Unknown tables, bones, keys and bad values are skipped and reported.
//! Pure parsing only: moves.rs loads the file and applies the result.

/// Largest angle a tuned bone may hold (degrees, before intensity).
pub const MAX_DEG: f32 = 180.0;
/// Largest total spine bend (degrees).
pub const MAX_SPINE: f32 = 180.0;
/// Largest root shift per axis (metres); 1.5x intensity stays under the hook's 2 m limit.
pub const MAX_LIFT: f32 = 1.3;
/// At most this many tables are read (the file is hand-written; this only caps a broken one).
pub const MAX_TABLES: usize = 256;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tune {
    pub name: String,
    /// (bone index into the caller's bone list, [flex, out, swing]); later lines win.
    pub bones: Vec<(usize, [f32; 3])>,
    pub spine: Option<f32>,
    /// Per axis; a plain number sets only z.
    pub lift: [Option<f32>; 3],
}

fn strip_comment(l: &str) -> &str {
    match l.find('#') {
        Some(i) => &l[..i],
        None => l,
    }
}

/// "12", "-0.5", "[1, 2, 3]", "[1,2]" -> numbers (1..=3 of them). None if anything is not a finite number.
fn numbers(v: &str) -> Option<Vec<f32>> {
    let v = v.trim();
    let inner = match (v.strip_prefix('['), v.ends_with(']')) {
        (Some(rest), true) => &rest[..rest.len() - 1],
        (None, false) => v,
        _ => return None,
    };
    let out: Option<Vec<f32>> = inner.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| s.parse::<f32>().ok().filter(|x| x.is_finite())).collect();
    out.filter(|o| (1..=3).contains(&o.len()))
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(s)
}

/// Parses poses.toml. `known(name)` says whether a table name is a pose / role; `bones` is the
/// bone name list (an entry's index is what `Tune::bones` holds). Returns the tunes in file
/// order (a table named twice is merged into the first) and one warning per skipped line.
pub fn parse(text: &str, known: impl Fn(&str) -> bool, bones: &[&str]) -> (Vec<Tune>, Vec<String>) {
    let mut out: Vec<Tune> = Vec::new();
    let mut warn = Vec::new();
    // index into `out` of the current table; None = before any table or in a skipped one
    let mut cur: Option<usize> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let ln = n + 1;
        if let Some(h) = line.strip_prefix('[') {
            let Some(h) = h.strip_suffix(']') else {
                warn.push(format!("line {ln}: bad table header"));
                cur = None;
                continue;
            };
            let name = unquote(h.trim().strip_prefix("pose.").unwrap_or(h.trim()));
            if !known(name) {
                warn.push(format!("line {ln}: no pose {name}"));
                cur = None;
                continue;
            }
            cur = match out.iter().position(|t| t.name == name) {
                Some(i) => Some(i),
                None if out.len() >= MAX_TABLES => {
                    warn.push(format!("line {ln}: more than {MAX_TABLES} poses"));
                    None
                }
                None => {
                    out.push(Tune { name: name.to_string(), ..Tune::default() });
                    Some(out.len() - 1)
                }
            };
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            warn.push(format!("line {ln}: expected key = value"));
            continue;
        };
        let Some(t) = cur.and_then(|i| out.get_mut(i)) else {
            // a line in a skipped table was already reported with its header
            continue;
        };
        let key = unquote(k);
        let Some(v) = numbers(v) else {
            warn.push(format!("line {ln}: {key}: expected a number or [a, b, c]"));
            continue;
        };
        match key {
            "spine" if v.len() == 1 => t.spine = Some(v[0].clamp(-MAX_SPINE, MAX_SPINE)),
            "lift" if v.len() == 1 => t.lift[2] = Some(v[0].clamp(-MAX_LIFT, MAX_LIFT)),
            "lift" if v.len() == 3 => t.lift = [0, 1, 2].map(|i| Some(v[i].clamp(-MAX_LIFT, MAX_LIFT))),
            "spine" | "lift" => warn.push(format!("line {ln}: {key}: expected 1{} value", if key == "lift" { " or 3" } else { "" })),
            b => match bones.iter().position(|x| x.eq_ignore_ascii_case(b)) {
                Some(i) => {
                    let mut d = [0.0; 3];
                    for (j, x) in v.iter().enumerate() {
                        d[j] = x.clamp(-MAX_DEG, MAX_DEG);
                    }
                    t.bones.retain(|e| e.0 != i);
                    t.bones.push((i, d));
                }
                None => warn.push(format!("line {ln}: no bone {b}")),
            },
        }
    }
    (out, warn)
}

/// One pose as a poses.toml table: `[name]`, one line per bone with a non-zero value (in the
/// file's convention), then spine and lift when set. `side(i)` is the outward sign of bone i.
pub fn format(name: &str, bones: &[&str], r: &[[f32; 3]], side: impl Fn(usize) -> f32, spine: f32, lift: [f32; 3]) -> String {
    let mut s = format!("[{name}]\n");
    let g = |x: f32| {
        let x = (x * 100.0).round() / 100.0;
        if x == 0.0 { "0".to_string() } else { format!("{x}") }
    };
    for (i, d) in r.iter().enumerate() {
        if d.iter().all(|x| *x == 0.0) {
            continue;
        }
        let k = side(i);
        if let Some(b) = bones.get(i) {
            s += &format!("{b} = [{}, {}, {}]\n", g(d[0]), g(k * d[1]), g(k * d[2]));
        }
    }
    if spine != 0.0 {
        s += &format!("spine = {}\n", g(spine));
    }
    if lift[0] != 0.0 || lift[1] != 0.0 {
        s += &format!("lift = [{}, {}, {}]\n", g(lift[0]), g(lift[1]), g(lift[2]));
    } else if lift[2] != 0.0 {
        s += &format!("lift = {}\n", g(lift[2]));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const BONES: [&str; 3] = ["SKEL_ROOT", "SKEL_L_UpperArm", "SKEL_R_Forearm"];

    fn known(n: &str) -> bool {
        ["salute", "wave", "huddle_lean"].contains(&n)
    }

    #[test]
    fn parses_tables_bones_spine_lift() {
        let text = "# tuning\n[salute]\nSKEL_L_UpperArm = [30, 75, 0]  # arm\nskel_r_forearm = [0, 110]\nspine = -5\nlift = -0.45\n\n[pose.wave]\nlift = [0.1, -0.2, 0.3]\n[\"huddle_lean\"]\nSKEL_ROOT = 12\n";
        let (t, w) = parse(text, known, &BONES);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].name, "salute");
        assert_eq!(t[0].bones, vec![(1, [30.0, 75.0, 0.0]), (2, [0.0, 110.0, 0.0])]);
        assert_eq!(t[0].spine, Some(-5.0));
        assert_eq!(t[0].lift, [None, None, Some(-0.45)]);
        assert_eq!(t[1].name, "wave");
        assert_eq!(t[1].lift, [Some(0.1), Some(-0.2), Some(0.3)]);
        assert_eq!(t[2].bones, vec![(0, [12.0, 0.0, 0.0])]);
    }

    #[test]
    fn skips_and_reports_bad_lines() {
        let text = "SKEL_ROOT = 1\n[nope]\nSKEL_ROOT = 5\n[salute]\nSKEL_Tail = [1]\nspine = [1, 2]\nlift = [1, 2]\nSKEL_ROOT = abc\nSKEL_ROOT = [1, 2, 3, 4]\nSKEL_ROOT = nan\nSKEL_ROOT = [1, inf]\njust words\n[broken\nSKEL_ROOT = 3\n";
        let (t, w) = parse(text, known, &BONES);
        assert_eq!(t.len(), 1);
        assert!(t[0].bones.is_empty() && t[0].spine.is_none() && t[0].lift == [None; 3], "{:?}", t[0]);
        // "SKEL_ROOT = 1" before any table and lines inside [nope] / [broken are silently dropped
        let lines: Vec<&str> = w.iter().map(|s| s.split(':').next().unwrap()).collect();
        assert_eq!(lines, ["line 2", "line 5", "line 6", "line 7", "line 8", "line 9", "line 10", "line 11", "line 12", "line 13"]);
    }

    #[test]
    fn clamps_and_merges() {
        let text = "[salute]\nSKEL_ROOT = [999, -999, 5]\nspine = 500\nlift = -9\n[wave]\n[salute]\nSKEL_ROOT = [1, 2, 3]\nlift = [5, -5, 0.5]\n";
        let (t, w) = parse(text, known, &BONES);
        assert!(w.is_empty());
        assert_eq!(t.len(), 2);
        // the second [salute] merges into the first; the later SKEL_ROOT line wins
        assert_eq!(t[0].bones, vec![(0, [1.0, 2.0, 3.0])]);
        assert_eq!(t[0].spine, Some(MAX_SPINE));
        assert_eq!(t[0].lift, [Some(MAX_LIFT), Some(-MAX_LIFT), Some(0.5)]);
        let (t, _) = parse("[salute]\nSKEL_ROOT = [999, -999, 5]\nlift = -9\n", known, &BONES);
        assert_eq!(t[0].bones, vec![(0, [MAX_DEG, -MAX_DEG, 5.0])]);
        assert_eq!(t[0].lift[2], Some(-MAX_LIFT));
    }

    #[test]
    fn format_round_trips() {
        let r = [[10.0, 0.0, 0.0], [0.0, 0.0, 0.0], [5.0, -40.0, 12.5]];
        let side = |i: usize| if i == 2 { -1.0 } else { 1.0 };
        let s = format("salute", &BONES, &r, side, -12.0, [0.0, 0.0, -0.45]);
        assert_eq!(s, "[salute]\nSKEL_ROOT = [10, 0, 0]\nSKEL_R_Forearm = [5, 40, -12.5]\nspine = -12\nlift = -0.45\n");
        let (t, w) = parse(&s, known, &BONES);
        assert!(w.is_empty());
        assert_eq!(t[0].bones, vec![(0, [10.0, 0.0, 0.0]), (2, [5.0, 40.0, -12.5])]);
        let s = format("wave", &BONES, &[[0.0; 3]; 3], side, 0.0, [0.1, 0.0, -0.7]);
        assert_eq!(s, "[wave]\nlift = [0.1, 0, -0.7]\n");
    }
}
