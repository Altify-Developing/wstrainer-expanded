// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Menyoo map files (SpoonerPlacements XML) for the Director: a small, tolerant XML reader (no
//! dependency), the placement schema, a writer, and model name / hash resolution. No game calls
//! here: director.rs spawns what this reads and hands over what it writes.

use crate::lang::tr;
use crate::director::Kind;
use std::collections::HashMap;

/// Most placements read from one file (the scene itself holds fewer: director::MAX_ITEMS).
pub const MAX_PLACEMENTS: usize = 500;
/// Largest file read, bytes.
pub const MAX_BYTES: u64 = 16 << 20;
const MAX_NODES: usize = 200_000;
const MAX_DEPTH: usize = 64;

// ---------------------------------------------------------------- XML

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub kids: Vec<Node>,
}

impl Node {
    fn new(name: &str) -> Node {
        Node { name: name.to_string(), ..Node::default() }
    }
    /// First child named `n` (any case).
    pub fn child(&self, n: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name.eq_ignore_ascii_case(n))
    }
    /// Trimmed text of child `n`.
    pub fn text_of(&self, n: &str) -> Option<&str> {
        self.child(n).map(|k| k.text.trim())
    }
    pub fn attr(&self, n: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0.eq_ignore_ascii_case(n)).map(|a| a.1.as_str())
    }
}

fn find(b: &[u8], from: usize, pat: &str) -> Option<usize> {
    let p = pat.as_bytes();
    (from..b.len().saturating_sub(p.len() - 1)).find(|&i| b[i..].starts_with(p))
}

/// `&amp;` and friends, `&#N;`, `&#xN;`; anything else stays as written.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('&') {
        out.push_str(&rest[..k]);
        rest = &rest[k..];
        let end = rest.find(';').filter(|&e| e <= 12);
        let ch = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        });
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => out += &format!("&#{};", u32::from(c)),
        }
    }
    out
}

fn attrs_of(s: &str) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        let k = rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len());
        let key = rest[..k].to_string();
        rest = rest[k..].trim_start();
        let Some(r) = rest.strip_prefix('=') else {
            // a bare word: no value
            if !key.is_empty() {
                v.push((key, String::new()));
            }
            continue;
        };
        rest = r.trim_start();
        let val = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let e = rest[1..].find(q).map_or(rest.len(), |e| e + 1);
                let val = &rest[1..e];
                rest = rest.get(e + 1..).unwrap_or("");
                val
            }
            _ => {
                let e = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let val = &rest[..e];
                rest = &rest[e..];
                val
            }
        };
        v.push((key, unescape(val)));
        rest = rest.trim_start();
    }
    v
}

/// The root element of `src`. Tolerant: comments, `<?...?>`, `<!DOCTYPE>` and CDATA are handled,
/// stray closing tags are ignored and unclosed elements are closed at the end of the text.
pub fn parse(src: &str) -> Result<Node, String> {
    let b = src.as_bytes();
    let n = b.len();
    let mut stack = vec![Node::new("#document")];
    let mut i = 0;
    let mut count = 0;
    while i < n {
        if b[i] != b'<' {
            let e = find(b, i, "<").unwrap_or(n);
            stack.last_mut().unwrap().text += &unescape(&src[i..e]);
            i = e;
            continue;
        }
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            i = find(b, i + 4, "-->").map_or(n, |e| e + 3);
            continue;
        }
        if rest.starts_with(b"<![CDATA[") {
            let e = find(b, i + 9, "]]>").unwrap_or(n);
            stack.last_mut().unwrap().text += &src[i + 9..e];
            i = (e + 3).min(n);
            continue;
        }
        if rest.starts_with(b"<?") {
            i = find(b, i + 2, "?>").map_or(n, |e| e + 2);
            continue;
        }
        if rest.starts_with(b"<!") {
            i = find(b, i + 2, ">").map_or(n, |e| e + 1);
            continue;
        }
        if rest.starts_with(b"</") {
            let e = find(b, i, ">").unwrap_or(n);
            let name = src[i + 2..e].trim();
            i = e + 1;
            if let Some(k) = stack.iter().rposition(|x| x.name.eq_ignore_ascii_case(name))
                && k > 0
            {
                while stack.len() > k {
                    let done = stack.pop().unwrap();
                    stack.last_mut().unwrap().kids.push(done);
                }
            }
            continue;
        }
        // a start tag: up to the '>' outside quotes
        let mut j = i + 1;
        let mut quote = None;
        while j < n {
            let c = b[j];
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if c == b'"' || c == b'\'' => quote = Some(c),
                None if c == b'>' => break,
                None => {}
            }
            j += 1;
        }
        let inner = src[i + 1..j.min(n)].trim();
        i = j + 1;
        let closed = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let k = inner.find(char::is_whitespace).unwrap_or(inner.len());
        let name = &inner[..k];
        if name.is_empty() {
            continue;
        }
        count += 1;
        if count > MAX_NODES {
            return Err(tr("more than {n} elements").replacen("{n}", &MAX_NODES.to_string(), 1));
        }
        let node = Node { name: name.to_string(), attrs: attrs_of(&inner[k..]), ..Node::default() };
        if closed {
            stack.last_mut().unwrap().kids.push(node);
        } else {
            if stack.len() > MAX_DEPTH {
                return Err(tr("nested deeper than {n}").replacen("{n}", &MAX_DEPTH.to_string(), 1));
            }
            stack.push(node);
        }
    }
    while stack.len() > 1 {
        let done = stack.pop().unwrap();
        stack.last_mut().unwrap().kids.push(done);
    }
    stack.pop().unwrap().kids.into_iter().next().ok_or_else(|| tr("no XML element in the file").into())
}

/// Bytes of a file as text: UTF-8, or else Latin-1 (Menyoo writes ISO-8859-1).
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&c| char::from(c)).collect(),
    }
}

// ---------------------------------------------------------------- placements

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub kind: Kind,
    /// ModelHash as read (hex or decimal); None if absent or unreadable.
    pub model: Option<u64>,
    pub hash_name: String,
    /// InitialHandle: what attachments name their parent by.
    pub handle: String,
    pub pos: [f32; 3],
    /// pitch, roll, yaw in degrees
    pub rot: [f32; 3],
    pub frozen: bool,
    pub attach: Option<PAttach>,
    /// worldsmith extensions Menyoo ignores: `<WorldsmithVariant>` (outfit), `<WorldsmithTask>`
    /// (act:x / pose:x / scene:x) and `<WorldsmithGround>` (scene presets: put it on the ground).
    pub variant: usize,
    pub task: String,
    pub ground: bool,
    /// director7: `<WorldsmithWalk>` walk style word (walk.rs key; empty = the game's own walk).
    pub walk: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PAttach {
    /// InitialHandle of the parent, or "PLAYER".
    pub to: String,
    /// Menyoo's bone index (0 = root).
    pub bone_index: i32,
    /// worldsmith extension `<BoneName>`: the Director's bone text (SKEL_R_Hand, 0x..., =N); Menyoo ignores it.
    pub bone: String,
    pub off: [f32; 3],
    pub rot: [f32; 3],
}

#[derive(Debug, Default)]
pub struct Import {
    pub placements: Vec<Placement>,
    /// Placements that made no sense (no type, no model, no position).
    pub bad: usize,
    /// Placements past MAX_PLACEMENTS, not read.
    pub over: usize,
    /// `<ClearDatabase>true</ClearDatabase>`: clear the scene first.
    pub clear: bool,
    /// `<WorldsmithPreset>true</WorldsmithPreset>`: positions are relative to the player (X right,
    /// Y ahead, Z above the ground, Yaw from the player's heading).
    pub preset: bool,
}

/// `0x2E28CA22`, `2E28CA22` (8+ hex digits), `774027810` or `-1234` (Menyoo writes signed ints sometimes).
pub fn parse_hash(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(h, 16).ok();
    }
    if let Some(neg) = s.strip_prefix('-') {
        // digits only: "--5" or "-+5" are not numbers, and i64::MIN must not be negated (overflow)
        if neg.is_empty() || !neg.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let v: u64 = neg.parse().ok()?;
        return (v <= 1 << 31).then(|| u64::from((v as u32).wrapping_neg()));
    }
    if s.bytes().all(|c| c.is_ascii_digit()) && !s.is_empty() {
        return s.parse().ok();
    }
    (s.len() >= 8).then(|| u64::from_str_radix(s, 16).ok()).flatten()
}

fn truthy(s: Option<&str>) -> bool {
    s.is_some_and(|s| s.trim().eq_ignore_ascii_case("true") || s.trim() == "1")
}

fn num(n: &Node, k: &str) -> f32 {
    n.text_of(k).and_then(|t| t.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0)
}

/// The map's plausible bounds, as typed teleports take them (teleports.rs parse_coords): a
/// placement outside them is a broken file, not a place. Preset positions are relative to you and
/// fall well inside too.
const XY_LIMIT: f32 = 20_000.0;
const Z_LOW: f32 = -500.0;
const Z_HIGH: f32 = 5_000.0;
/// An angle beyond 100 turns or an attachment offset beyond 100 m is a broken number too.
const ANGLE_LIMIT: f32 = 36_000.0;
const OFFSET_LIMIT: f32 = 100.0;

fn sane_pos(p: [f32; 3]) -> bool {
    p[0].abs() <= XY_LIMIT && p[1].abs() <= XY_LIMIT && (Z_LOW..=Z_HIGH).contains(&p[2])
}

fn sane_rot(r: [f32; 3]) -> bool {
    r.iter().all(|a| a.abs() <= ANGLE_LIMIT)
}

fn sane_off(o: [f32; 3]) -> bool {
    o.iter().all(|v| v.abs() <= OFFSET_LIMIT)
}

fn six(n: &Node) -> ([f32; 3], [f32; 3]) {
    ([num(n, "X"), num(n, "Y"), num(n, "Z")], [num(n, "Pitch"), num(n, "Roll"), num(n, "Yaw")])
}

fn kind_of(t: &str) -> Option<Kind> {
    match t.trim() {
        "1" => Some(Kind::Ped),
        "2" => Some(Kind::Vehicle),
        "3" => Some(Kind::Prop),
        _ => None,
    }
}

fn type_of(k: Kind) -> u8 {
    match k {
        Kind::Ped => 1,
        Kind::Vehicle => 2,
        Kind::Prop => 3,
    }
}

fn placement(p: &Node) -> Option<Placement> {
    let kind = kind_of(p.text_of("Type")?)?;
    let model = p.text_of("ModelHash").and_then(parse_hash);
    let hash_name = p.text_of("HashName").unwrap_or("").to_string();
    if model.is_none() && hash_name.is_empty() {
        return None;
    }
    let (pos, rot) = six(p.child("PositionRotation")?);
    // absurd but finite numbers (1e30, far off the map) refuse the placement: it counts as bad
    if !sane_pos(pos) || !sane_rot(rot) {
        return None;
    }
    let attach = p.child("Attachment").and_then(|a| {
        let to = a.text_of("AttachedTo").unwrap_or("");
        let on = a.attr("isAttached").map_or(!to.is_empty(), |v| truthy(Some(v)));
        (on && !to.is_empty()).then(|| {
            let (off, rot) = six(a);
            PAttach { to: to.to_string(), bone_index: a.text_of("BoneIndex").and_then(|t| t.parse().ok()).unwrap_or(0), bone: a.text_of("BoneName").unwrap_or("").to_string(), off, rot }
        })
    });
    if attach.as_ref().is_some_and(|a| !sane_off(a.off) || !sane_rot(a.rot)) {
        return None;
    }
    Some(Placement { kind, model, hash_name, handle: p.text_of("InitialHandle").unwrap_or("").to_string(), pos,
        rot,
        frozen: truthy(p.text_of("FrozenPos")),
        attach,
        variant: p.text_of("WorldsmithVariant").and_then(|t| t.trim().parse().ok()).unwrap_or(0),
        task: p.text_of("WorldsmithTask").unwrap_or("").trim().to_string(),
        ground: truthy(p.text_of("WorldsmithGround")),
        walk: p.text_of("WorldsmithWalk").unwrap_or("").trim().to_string(),
    })
}

/// Reads a SpoonerPlacements document.
pub fn read_placements(xml: &str) -> Result<Import, String> {
    let root = parse(xml)?;
    if !root.name.eq_ignore_ascii_case("SpoonerPlacements") {
        return Err(tr("not a Menyoo SpoonerPlacements file (root <{name}>)").replacen("{name}", &root.name, 1));
    }
    let mut im = Import { clear: truthy(root.text_of("ClearDatabase")), preset: truthy(root.text_of("WorldsmithPreset")), ..Import::default() };
    for p in root.kids.iter().filter(|k| k.name.eq_ignore_ascii_case("Placement")) {
        if im.placements.len() >= MAX_PLACEMENTS {
            im.over += 1;
            continue;
        }
        match placement(p) {
            Some(pl) => im.placements.push(pl),
            None => im.bad += 1,
        }
    }
    Ok(im)
}

fn six_xml(out: &mut String, ind: &str, p: [f32; 3], r: [f32; 3]) {
    for (k, v) in ["X", "Y", "Z", "Pitch", "Roll", "Yaw"].iter().zip(p.iter().chain(&r)) {
        *out += &format!("{ind}<{k}>{v:.4}</{k}>\n");
    }
}

/// A SpoonerPlacements document Menyoo can open (it ignores the `<BoneName>` extension).
/// ModelHash carries the model hash as the Director has it (the game's 64-bit hashes); HashName the name.
pub fn write_placements(ps: &[Placement]) -> String {
    write_doc(ps, false)
}

/// `preset`: a scene preset, positions relative to the player (`<WorldsmithPreset>`).
pub fn write_doc(ps: &[Placement], preset: bool) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<SpoonerPlacements>\n");
    out += "\t<Note>worldsmith Director export</Note>\n\t<ClearDatabase>false</ClearDatabase>\n";
    if preset {
        out += "\t<WorldsmithPreset>true</WorldsmithPreset>\n";
    }
    let n = ps.len().max(1) as f32;
    let c = ps.iter().fold([0.0f32; 3], |a, p| [a[0] + p.pos[0] / n, a[1] + p.pos[1] / n, a[2] + p.pos[2] / n]);
    out += "\t<ReferenceCoords>\n";
    for (k, v) in ["X", "Y", "Z"].iter().zip(c) {
        out += &format!("\t\t<{k}>{v:.4}</{k}>\n");
    }
    out += "\t</ReferenceCoords>\n";
    for p in ps {
        out += "\t<Placement>\n";
        if let Some(h) = p.model {
            out += &format!("\t\t<ModelHash>0x{h:X}</ModelHash>\n");
        }
        out += &format!("\t\t<Type>{}</Type>\n", type_of(p.kind));
        out += &format!("\t\t<Dynamic>{}</Dynamic>\n\t\t<FrozenPos>{}</FrozenPos>\n", !p.frozen, p.frozen);
        out += &format!("\t\t<HashName>{}</HashName>\n\t\t<InitialHandle>{}</InitialHandle>\n", escape(&p.hash_name), escape(&p.handle));
        if p.variant != 0 {
            out += &format!("\t\t<WorldsmithVariant>{}</WorldsmithVariant>\n", p.variant);
        }
        if !p.task.is_empty() {
            out += &format!("\t\t<WorldsmithTask>{}</WorldsmithTask>\n", escape(&p.task));
        }
        if p.ground {
            out += "\t\t<WorldsmithGround>true</WorldsmithGround>\n";
        }
        if !p.walk.is_empty() {
            out += &format!("\t\t<WorldsmithWalk>{}</WorldsmithWalk>\n", escape(&p.walk));
        }
        out += "\t\t<OpacityLevel>255</OpacityLevel>\n\t\t<IsVisible>true</IsVisible>\n\t\t<HasGravity>true</HasGravity>\n";
        out += "\t\t<PositionRotation>\n";
        six_xml(&mut out, "\t\t\t", p.pos, p.rot);
        out += "\t\t</PositionRotation>\n";
        match &p.attach {
            Some(a) => {
                out += &format!("\t\t<Attachment isAttached=\"true\">\n\t\t\t<AttachedTo>{}</AttachedTo>\n\t\t\t<BoneIndex>{}</BoneIndex>\n", escape(&a.to), a.bone_index);
                if !a.bone.is_empty() {
                    out += &format!("\t\t\t<BoneName>{}</BoneName>\n", escape(&a.bone));
                }
                six_xml(&mut out, "\t\t\t", a.off, a.rot);
                out += "\t\t</Attachment>\n";
            }
            None => out += "\t\t<Attachment isAttached=\"false\" />\n",
        }
        out += "\t</Placement>\n";
    }
    out + "</SpoonerPlacements>\n"
}

// ---------------------------------------------------------------- model names and hashes

/// Models of one kind the Director knows (name, game hash), with lookups by name, hash and by
/// joaat(name) (what the previous game's Menyoo files put in ModelHash).
pub struct Catalog {
    list: Vec<(String, u64)>,
    by_name: HashMap<String, usize>,
    by_hash: HashMap<u64, usize>,
    by_joaat: HashMap<u32, usize>,
}

impl Catalog {
    pub fn new(list: Vec<(String, u64)>) -> Catalog {
        let (mut by_name, mut by_hash, mut by_joaat) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (k, (n, h)) in list.iter().enumerate() {
            by_name.entry(n.to_ascii_lowercase()).or_insert(k);
            by_hash.entry(*h).or_insert(k);
            by_joaat.entry(crate::actions::joaat(n)).or_insert(k);
        }
        Catalog { list, by_name, by_hash, by_joaat }
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// (name, game hash) for a placement: HashName first, then ModelHash as a game hash, then
    /// ModelHash as joaat of a known name. A 64-bit ModelHash nobody knows is passed on as is (the
    /// spawn then says whether the build has it); a 32-bit one nobody knows is None.
    pub fn resolve(&self, name: &str, model: Option<u64>) -> Option<(String, u64)> {
        let at = |k: usize| Some(self.list[k].clone());
        if let Some(&k) = (!name.is_empty()).then(|| self.by_name.get(&name.to_ascii_lowercase())).flatten() {
            return at(k);
        }
        let h = model?;
        if let Some(&k) = self.by_hash.get(&h) {
            return at(k);
        }
        if let Ok(j) = u32::try_from(h) {
            return self.by_joaat.get(&j).and_then(|&k| at(k));
        }
        Some((if name.is_empty() { format!("{h:016x}") } else { name.to_string() }, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::joaat;

    /// Written by hand in Menyoo's layout: three placements (ped, prop on the ped's hand, vehicle),
    /// a comment, a CDATA note, entities, decimal and hex hashes and a placement with no model.
    const SAMPLE: &str = r#"<?xml version="1.0" encoding="ISO-8859-1"?>
<SpoonerPlacements>
	<Note><![CDATA[beach <party> & cars]]></Note>
	<AudioFile volume="400" />
	<ClearDatabase>false</ClearDatabase>
	<IPLsToLoad load_mp_maps="false" load_sp_maps="false" />
	<ReferenceCoords><X>-1500.5</X><Y>-1100.25</Y><Z>4.0</Z></ReferenceCoords>
	<!-- a person -->
	<Placement>
		<ModelHash>0x9E08633D</ModelHash>
		<Type>1</Type>
		<Dynamic>true</Dynamic>
		<FrozenPos>false</FrozenPos>
		<HashName>a_m_y_beach_01</HashName>
		<InitialHandle>23042</InitialHandle>
		<PedProperties><PedAlpha>255</PedAlpha></PedProperties>
		<PositionRotation>
			<X>-1500.123</X><Y>-1100.5</Y><Z>4.25</Z>
			<Pitch>0</Pitch><Roll>0</Roll><Yaw>-90.5</Yaw>
		</PositionRotation>
		<Attachment isAttached="false" />
	</Placement>
	<Placement>
		<ModelHash>-1234567</ModelHash>
		<Type>3</Type>
		<FrozenPos>true</FrozenPos>
		<HashName>prop_beer_bottle</HashName>
		<InitialHandle>23298</InitialHandle>
		<PositionRotation><X>-1500</X><Y>-1100.4</Y><Z>5.1</Z><Pitch>10</Pitch><Roll>-20</Roll><Yaw>30</Yaw></PositionRotation>
		<Attachment isAttached="true">
			<AttachedTo>23042</AttachedTo>
			<BoneIndex>28422</BoneIndex>
			<X>0.12</X><Y>0.0</Y><Z>-0.05</Z><Pitch>0</Pitch><Roll>90</Roll><Yaw>0</Yaw>
		</Attachment>
	</Placement>
	<Placement>
		<ModelHash>1032823388</ModelHash>
		<Type>2</Type>
		<FrozenPos>TRUE</FrozenPos>
		<HashName></HashName>
		<InitialHandle>23554</InitialHandle>
		<PositionRotation><X>-1495</X><Y>-1098</Y><Z>4.5</Z><Pitch>0</Pitch><Roll>0</Roll><Yaw>179.9</Yaw></PositionRotation>
	</Placement>
	<Placement>
		<Type>3</Type>
		<PositionRotation><X>1</X><Y>2</Y><Z>3</Z></PositionRotation>
	</Placement>
</SpoonerPlacements>
"#;

    #[test]
    fn reads_a_menyoo_file() {
        let im = read_placements(SAMPLE).unwrap();
        assert_eq!((im.placements.len(), im.bad, im.over, im.clear), (3, 1, 0, false));
        let [ped, bottle, car] = [&im.placements[0], &im.placements[1], &im.placements[2]];
        assert_eq!((ped.kind, ped.model, ped.hash_name.as_str(), ped.handle.as_str(), ped.frozen), (Kind::Ped, Some(0x9E08_633D), "a_m_y_beach_01", "23042", false));
        assert_eq!(ped.pos, [-1500.123, -1100.5, 4.25]);
        assert_eq!(ped.rot, [0.0, 0.0, -90.5]);
        assert_eq!(ped.attach, None);
        assert_eq!((bottle.kind, bottle.model, bottle.frozen), (Kind::Prop, Some(u64::from((-1_234_567i32) as u32)), true));
        assert_eq!(bottle.rot, [10.0, -20.0, 30.0]);
        let a = bottle.attach.as_ref().unwrap();
        assert_eq!((a.to.as_str(), a.bone_index, a.bone.as_str()), ("23042", 28422, ""));
        assert_eq!((a.off, a.rot), ([0.12, 0.0, -0.05], [0.0, 90.0, 0.0]));
        assert_eq!((car.kind, car.model, car.hash_name.as_str(), car.frozen, car.attach.is_none()), (Kind::Vehicle, Some(1_032_823_388), "", true, true));
    }

    #[test]
    fn absurd_numbers_refuse_the_placement() {
        let one = |pr: &str, att: &str| format!("<SpoonerPlacements><Placement><ModelHash>0x1</ModelHash><Type>3</Type><PositionRotation>{pr}</PositionRotation>{att}</Placement></SpoonerPlacements>");
        let read = |pr: &str, att: &str| read_placements(&one(pr, att)).map(|im| (im.placements.len(), im.bad)).unwrap();
        let ok = "<X>-1500</X><Y>19999</Y><Z>4</Z><Pitch>0</Pitch><Roll>0</Roll><Yaw>-720</Yaw>";
        assert_eq!(read(ok, ""), (1, 0), "inside the bounds");
        for bad in ["<X>1e30</X><Y>0</Y><Z>0</Z>", "<X>0</X><Y>-20001</Y><Z>0</Z>", "<X>0</X><Y>0</Y><Z>-501</Z>", "<X>0</X><Y>0</Y><Z>5001</Z>", "<X>0</X><Y>0</Y><Z>0</Z><Yaw>1e20</Yaw>", "<X>0</X><Y>0</Y><Z>0</Z><Pitch>-36001</Pitch>"] {
            assert_eq!(read(bad, ""), (0, 1), "{bad}");
        }
        let att = |o: &str| format!("<Attachment isAttached=\"true\"><AttachedTo>7</AttachedTo>{o}</Attachment>");
        assert_eq!(read(ok, &att("<X>0.5</X><Y>0</Y><Z>-1</Z><Roll>90</Roll>")), (1, 0));
        assert_eq!(read(ok, &att("<X>101</X><Y>0</Y><Z>0</Z>")), (0, 1), "an offset beyond 100 m");
        assert_eq!(read(ok, &att("<X>0</X><Y>0</Y><Z>0</Z><Yaw>1e9</Yaw>")), (0, 1));
        // NaN and inf were already read as 0
        assert_eq!(read("<X>nan</X><Y>inf</Y><Z>0</Z>", ""), (1, 0));
    }

    #[test]
    fn xml_is_read_tolerantly() {
        let n = parse("<?xml?><!DOCTYPE x><a k='1 &amp; 2' bare b=\"x>y\"><b>t&lt;&#65;&#x42;&bogus;</b><c/><d>never closed</a>").unwrap();
        assert_eq!(n.name, "a");
        assert_eq!(n.attr("K"), Some("1 & 2"));
        assert_eq!(n.attr("bare"), Some(""));
        assert_eq!(n.attr("b"), Some("x>y"));
        assert_eq!(n.text_of("b"), Some("t<AB&bogus;"));
        assert!(n.child("c").is_some());
        assert_eq!(n.text_of("d"), Some("never closed"));
        // stray closing tags and unclosed elements do not break it
        let n = parse("<r><p>1</q></p><p>2").unwrap();
        assert_eq!(n.kids.iter().map(|k| k.text.as_str()).collect::<Vec<_>>(), ["1", "2"]);
        assert!(parse("just text").is_err());
        assert!(parse("").is_err());
        assert!(read_placements("<Other/>").is_err());
        let deep = "<a>".repeat(MAX_DEPTH + 5);
        assert!(parse(&deep).is_err());
        // Latin-1 bytes still read
        assert_eq!(decode(b"<a>caf\xe9</a>"), "<a>caf\u{e9}</a>");
        assert_eq!(decode(b"\xEF\xBB\xBF<a/>"), "<a/>");
    }

    #[test]
    fn hashes() {
        assert_eq!(parse_hash("0x2E28CA22"), Some(0x2E28_CA22));
        assert_eq!(parse_hash(" 774027810 "), Some(774_027_810));
        assert_eq!(parse_hash("-1"), Some(0xFFFF_FFFF));
        assert_eq!(parse_hash("-2147483648"), Some(0x8000_0000));
        assert_eq!(parse_hash("-2147483649"), None);
        assert_eq!(parse_hash("2E28CA22"), Some(0x2E28_CA22));
        assert_eq!(parse_hash("0x1234567890ABCDEF"), Some(0x1234_5678_90AB_CDEF));
        assert_eq!(parse_hash("prop_x"), None);
        assert_eq!(parse_hash(""), None);
        // bad input from a hand-edited file: no panic (i64::MIN used to overflow on negation)
        assert_eq!(parse_hash("--9223372036854775808"), None);
        assert_eq!(parse_hash("-9223372036854775808"), None);
        assert_eq!(parse_hash("--5"), None);
        assert_eq!(parse_hash("-+5"), None);
        assert_eq!(parse_hash("-"), None);
        assert_eq!(parse_hash("-0"), Some(0));
    }

    #[test]
    fn models_resolve_by_name_hash_and_joaat() {
        let cat = Catalog::new(vec![("prop_beer_bottle".into(), 0x1111_2222_3333_4444), ("Dinghy".into(), 0x5555_6666_7777_8888)]);
        assert_eq!(cat.len(), 2);
        // by name, any case, whatever the hash says
        assert_eq!(cat.resolve("PROP_BEER_BOTTLE", Some(7)), Some(("prop_beer_bottle".into(), 0x1111_2222_3333_4444)));
        // by the game's own hash (a worldsmith export)
        assert_eq!(cat.resolve("", Some(0x5555_6666_7777_8888)).unwrap().0, "Dinghy");
        // by joaat of a known name (a the previous game Menyoo file: lower-cased name hash)
        assert_eq!(cat.resolve("unknown_name", Some(u64::from(joaat("dinghy")))).unwrap().0, "Dinghy");
        // unknown 32-bit: skipped; unknown 64-bit: passed on for the spawn to try
        assert_eq!(cat.resolve("nope", Some(0x1234)), None);
        assert_eq!(cat.resolve("", None), None);
        assert_eq!(cat.resolve("", Some(0xAAAA_BBBB_CCCC_DDDD)), Some(("aaaabbbbccccdddd".into(), 0xAAAA_BBBB_CCCC_DDDD)));
        assert_eq!(joaat("prop_beer_bottle"), joaat("Prop_Beer_Bottle"));
    }

    #[test]
    fn write_then_read_round_trip() {
        let ps = vec![
            Placement { kind: Kind::Ped, model: Some(0x1234_5678_9abc_def0), hash_name: "a_m_y_beach_01".into(), handle: "1".into(), pos: [100.25, -2000.5, 30.125], rot: [0.0, 0.0, -45.5], frozen: false, attach: None, variant: 3, task: "pose:Sit".into(), ground: false, walk: "drunk".into() },
            Placement {
                kind: Kind::Prop,
                model: Some(0xdead_beef),
                hash_name: "prop_<odd> & \"name\"".into(),
                handle: "2".into(),
                pos: [1.0, 2.0, 3.0],
                rot: [10.0, -20.0, 90.0],
                frozen: true,
                variant: 0,
                task: String::new(),
                ground: false,
                walk: String::new(),
                attach: Some(PAttach { to: "1".into(), bone_index: 0, bone: "SKEL_R_Hand".into(), off: [0.1, -0.025, 0.3], rot: [0.0, 90.0, -15.5] }),
            },
            Placement { kind: Kind::Vehicle, model: Some(0x0bad_f00d), hash_name: "caf\u{e9}".into(), handle: "3".into(), pos: [-5.5, 6.5, 7.0], rot: [0.0, 0.0, 179.9], frozen: true, attach: Some(PAttach { to: "PLAYER".into(), bone_index: 4, bone: String::new(), off: [0.0, 1.0, 0.0], rot: [0.0; 3] }), variant: 0, task: String::new(), ground: true, walk: String::new() },
        ];
        let xml = write_placements(&ps);
        assert!(xml.is_ascii(), "ISO-8859-1 header: non-ASCII goes out as character references");
        let im = read_placements(&xml).unwrap();
        assert_eq!((im.bad, im.over), (0, 0));
        assert_eq!(im.placements, ps);
        assert_eq!(write_placements(&im.placements), xml);
    }

    #[test]
    fn at_most_max_placements() {
        let one = "<Placement><Type>3</Type><HashName>p</HashName><PositionRotation><X>1</X></PositionRotation></Placement>";
        let xml = format!("<SpoonerPlacements><ClearDatabase>1</ClearDatabase>{}</SpoonerPlacements>", one.repeat(MAX_PLACEMENTS + 7));
        let im = read_placements(&xml).unwrap();
        assert_eq!((im.placements.len(), im.over, im.clear), (MAX_PLACEMENTS, 7, true));
    }
}
