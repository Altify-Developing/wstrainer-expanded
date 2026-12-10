// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! locations.json beside the log (built outside this repository, see the Altify M.A.P plugin's
//! README): categories and places for Teleport > Nearest of, chat /tpnear and the random events'
//! spots. The map itself is the Altify M.A.P plugin; this is only the data teleports need.

use crate::log;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct Loc {
    pub cat: String,
    pub name: String,
    pub p: [f32; 3],
    pub conf: String,
    pub notes: String,
    pub src: String,
    /// An Altify marker: not on the game's own map.
    pub hidden: bool,
}

struct Data {
    locs: Vec<Loc>,
    cats: Vec<String>,
    read: std::time::Instant,
}

static DATA: Mutex<Option<Arc<Data>>> = Mutex::new(None);
/// With nothing read (no file yet, or an empty one) the file is looked at again this often.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether to read the file again: only while there is nothing, and not more often than
/// LOOK_AGAIN. The first answer used to be kept for the whole session, so a locations.json put
/// beside the log while the game ran (or read before the folder was known) stayed "no map data"
/// until the next start.
fn look_again(have: usize, age: std::time::Duration) -> bool {
    have == 0 && age >= LOOK_AGAIN
}

fn data() -> Arc<Data> {
    let mut d = DATA.lock().unwrap_or_else(|p| p.into_inner());
    if d.as_ref().is_some_and(|d| look_again(d.locs.len(), d.read.elapsed())) {
        *d = None;
    }
    d.get_or_insert_with(|| {
        let text = crate::log::beside("locations.json").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let locs = parse_locations(&text);
        let mut cats: Vec<String> = Vec::new();
        for l in &locs {
            if !cats.contains(&l.cat) {
                cats.push(l.cat.clone());
            }
        }
        if !locs.is_empty() {
            log!("locations: {} in {} categories", locs.len(), cats.len());
        }
        Arc::new(Data { locs, cats, read: std::time::Instant::now() })
    })
    .clone()
}

/// Categories in file order (Teleport > Nearest of, chat /tpnear).
pub fn categories() -> Vec<String> {
    data().cats.clone()
}

/// A typed category: exact, then a prefix, case-insensitive.
pub fn match_category(q: &str) -> Option<String> {
    let q = q.to_ascii_lowercase();
    let c = categories();
    c.iter().find(|c| c.eq_ignore_ascii_case(&q)).or_else(|| c.iter().find(|c| c.to_ascii_lowercase().starts_with(&q))).cloned()
}

/// The nearest location of a category to a point (x, y).
pub fn nearest(cat: &str, at: [f32; 2]) -> Option<(String, [f32; 3])> {
    let d = data();
    d.locs.iter().filter(|l| l.cat == cat).min_by(|a, b| dist2(a.p, at).total_cmp(&dist2(b.p, at))).map(|l| (l.name.clone(), l.p))
}

/// Locations whose name contains any of `qs` (case-insensitive), e.g. an event's name or program.
pub fn named(qs: &[&str]) -> Vec<(String, [f32; 3])> {
    let qs: Vec<String> = qs.iter().filter(|q| q.len() >= 4).map(|q| q.to_ascii_lowercase()).collect();
    data().locs.iter().filter(|l| { let n = l.name.to_ascii_lowercase(); qs.iter().any(|q| n.contains(q.as_str())) }).map(|l| (l.name.clone(), l.p)).collect()
}

fn dist2(p: [f32; 3], at: [f32; 2]) -> f32 {
    (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)
}

// A small JSON reader: enough for locations.json (objects, arrays, strings, numbers, literals).
#[derive(Debug, PartialEq)]
enum J {
    Obj(Vec<(String, J)>),
    Arr(Vec<J>),
    Str(String),
    Num(f64),
    /// true / false / null: true only for true.
    Lit(bool),
}

struct Rd<'a> {
    s: &'a [u8],
    i: usize,
}

impl Rd<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn val(&mut self, depth: usize) -> Option<J> {
        self.ws();
        if depth > 32 {
            return None;
        }
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Some(J::Obj(v));
                    }
                    let J::Str(k) = self.val(depth + 1)? else { return None };
                    self.ws();
                    (self.s.get(self.i) == Some(&b':')).then_some(())?;
                    self.i += 1;
                    v.push((k, self.val(depth + 1)?));
                    self.ws();
                    if self.s.get(self.i) == Some(&b',') {
                        self.i += 1;
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Some(J::Arr(v));
                    }
                    v.push(self.val(depth + 1)?);
                    self.ws();
                    if self.s.get(self.i) == Some(&b',') {
                        self.i += 1;
                    }
                }
            }
            b'"' => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    let c = *self.s.get(self.i)?;
                    self.i += 1;
                    match c {
                        b'"' => return Some(J::Str(String::from_utf8_lossy(&out).into_owned())),
                        b'\\' => {
                            let e = *self.s.get(self.i)?;
                            self.i += 1;
                            match e {
                                b'n' => out.push(b'\n'),
                                b't' => out.push(b'\t'),
                                b'u' => {
                                    let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
                                    self.i += 4;
                                    let ch = char::from_u32(u32::from_str_radix(hex, 16).ok()?).unwrap_or('?');
                                    out.extend(ch.to_string().as_bytes());
                                }
                                e => out.push(e),
                            }
                        }
                        c => out.push(c),
                    }
                }
            }
            b't' | b'f' | b'n' => {
                let yes = self.s[self.i] == b't';
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphabetic()) {
                    self.i += 1;
                }
                Some(J::Lit(yes))
            }
            _ => {
                let st = self.i;
                while self.s.get(self.i).is_some_and(|c| matches!(c, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[st..self.i]).ok()?.parse().ok().map(J::Num)
            }
        }
    }
}

fn parse_locations(text: &str) -> Vec<Loc> {
    let Some(J::Obj(top)) = (Rd { s: text.as_bytes(), i: 0 }).val(0) else { return Vec::new() };
    let Some((_, J::Arr(items))) = top.into_iter().find(|(k, _)| k == "locations") else { return Vec::new() };
    let mut out = Vec::new();
    for it in items {
        let J::Obj(f) = it else { continue };
        let s = |k: &str| f.iter().find(|(n, _)| n == k).and_then(|(_, v)| if let J::Str(s) = v { Some(s.clone()) } else { None }).unwrap_or_default();
        let n = |k: &str| f.iter().find(|(n, _)| n == k).and_then(|(_, v)| if let J::Num(x) = v { Some(*x as f32) } else { None });
        let (Some(x), Some(y)) = (n("x"), n("y")) else { continue };
        let cat = s("cat");
        if cat.is_empty() || !x.is_finite() || !y.is_finite() {
            continue;
        }
        let hidden = f.iter().any(|(k, v)| k == "hidden" && *v == J::Lit(true));
        out.push(Loc { cat, name: s("name"), p: [x, y, n("z").filter(|z| z.is_finite()).unwrap_or(0.0)], conf: s("conf"), notes: s("notes"), src: s("src"), hidden });
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_locations() {
        let l = parse_locations(r#"{"version": 2, "locations": [{"cat": "shops", "name": "A \"b\"", "x": 1.5, "y": -2, "z": 3, "hidden": true}, {"cat": "", "x": 1, "y": 1}, {"cat": "x", "name": "no y", "x": 1}]}"#);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].cat.as_str(), l[0].name.as_str(), l[0].p, l[0].hidden), ("shops", "A \"b\"", [1.5, -2.0, 3.0], true));
        assert!(parse_locations("not json").is_empty());
    }

    #[test]
    fn odd_values_are_skipped_not_guessed() {
        let l = parse_locations(
            r#"{"locations": [
                {"cat": "a", "name": "string coords", "x": "1", "y": "2"},
                {"cat": "a", "name": "no x", "y": 2},
                {"cat": 5, "name": "number cat", "x": 1, "y": 2},
                {"cat": "a", "name": "huge", "x": 1e60, "y": 2},
                {"cat": "a", "name": "bad z", "x": 1, "y": 2, "z": 1e60, "hidden": "true"},
                "not an object",
                {"cat": "b", "name": "été", "x": -0.5, "y": 2e1, "extra": {"deep": [1, 2]}}
            ], "locations_old": 3}"#,
        );
        let got: Vec<(&str, &str, [f32; 3], bool)> = l.iter().map(|x| (x.cat.as_str(), x.name.as_str(), x.p, x.hidden)).collect();
        assert_eq!(got, [("a", "bad z", [1.0, 2.0, 0.0], false), ("b", "\u{e9}t\u{e9}", [-0.5, 20.0, 0.0], false)]);
        // no "locations" key, or not a list there
        assert!(parse_locations(r#"{"places": []}"#).is_empty());
        assert!(parse_locations(r#"{"locations": {}}"#).is_empty());
        assert!(parse_locations("").is_empty());
        assert!(parse_locations("[]").is_empty());
    }

    #[test]
    fn an_empty_list_is_read_again_later() {
        use std::time::Duration;
        assert!(!look_again(0, Duration::from_secs(1)), "not on every label drawn");
        assert!(look_again(0, LOOK_AGAIN), "the file may have been put there since");
        assert!(!look_again(3, Duration::from_secs(3600)), "a list that was read is kept");
    }

    #[test]
    fn broken_files_end_the_read() {
        // cut off anywhere, the reader stops instead of walking past the end
        let full = r#"{"locations": [{"cat": "a", "name": "bé \n \ud83d", "x": 1e2, "y": -2.5, "hidden": false}, [1, [2, {"k": null}]]]}"#;
        let l = parse_locations(full);
        assert_eq!((l.len(), l[0].name.as_str(), l[0].p), (1, "b\u{e9} \n ?", [100.0, -2.5, 0.0]));
        for n in 0..full.len() {
            if full.is_char_boundary(n) {
                let _ = parse_locations(&full[..n]);
            }
        }
        let deep = "[".repeat(5000);
        assert!(parse_locations(&deep).is_empty());
        assert!(parse_locations(&format!("{{\"locations\": {deep}")).is_empty());
    }
}
