// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Chat box: FiveM-style slash commands typed in game. "/" (or T, `/chatkey t`; settings.txt
//! `chat_key`) opens a text box in the menu's overlay window; Enter runs the line, Esc cancels,
//! Backspace, Up / Down for history, Tab completes the command name. The last 6 output lines stay
//! on screen for a few seconds. While the box is open the keyboard hook (menu.rs) swallows every
//! key down, so typed keys never reach the game or larp's mouse-and-keyboard layer (it reads
//! GetAsyncKeyState, which a swallowed key does not change); key ups pass, so a key held when the
//! box opened is let go normally.
//!
//! Commands are friendly aliases over what the menu and the dev command files already do (no new
//! natives); anything else goes to the same handlers as devcmd.txt / eventcmd.txt / robcmd.txt /
//! combatcmd.txt, so every dev command works here too (`/act dance`, `/dir list`, `/nat ...`).

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant};

/// The key that opens the box: VK_OEM_2 ("/" on a US layout) or 0x54 (T).
pub static KEY: AtomicU16 = AtomicU16::new(SLASH);
const SLASH: u16 = 0xbf;
const T: u16 = 0x54;
static SHIFT: AtomicBool = AtomicBool::new(false);

/// How long output stays on screen with the box closed; how many lines show.
const SHOW: Duration = Duration::from_secs(8);
const LINES: usize = 6;
const MAX_INPUT: usize = 120;
const WRAP: usize = 90;

struct Chat {
    open: bool,
    buf: String,
    hist: Vec<String>,
    /// Index into `hist` while browsing with Up / Down.
    at: Option<usize>,
    log: VecDeque<(String, Instant)>,
    pending: VecDeque<String>,
}

static CHAT: Mutex<Chat> = Mutex::new(Chat { open: false, buf: String::new(), hist: Vec::new(), at: None, log: VecDeque::new(), pending: VecDeque::new() });

fn chat() -> std::sync::MutexGuard<'static, Chat> {
    CHAT.lock().unwrap_or_else(|p| p.into_inner())
}

/// Every command name Tab completes and /help lists (aliases first, then the dev verbs).
const COMMANDS: [&str; 112] = [
    "help", "clear", "e", "emote", "emotes", "dance", "pose", "scene", "stop", "tp", "car", "givecar", "callcar", "dv", "fix", "clean", "flip", "heal", "armor", "god", "noclip", "weather", "time", "freeze",
    "size", "face", "height", "undress", "dress", "walk", "mood", "event", "rob", "combat", "me", "ooc", "report", "revive", "giveweapon", "spawnped", "bring", "goto", "chatkey", "sky", "skyv", "tpv", "tpnear", "map",
    "passmission", "skipobj", "unlock", "maxskills", "nosave", "freeroam", "perf",
    // dev verbs (bodyscale::run_line, director, moves, ...)
    "act", "group", "move", "restore", "dir", "cam", "nat", "menu", "heading", "playas", "handling", "vehicle", "mark", "pedtest", "stress", "dirty", "objective", "attach", "loadout", "giveall", "forcefield", "timescale", "getin", "kill", "airstrike", "snow", "lightning", "windows", "hop", "detach", "gears", "plate", "racers", "streetrace", "lua", "luarun", "luastop", "luaconsole", "seat", "door", "cruise", "wanted", "ammo", "lastcar", "speedo", "bind", "unbind", "binds", "spawnopt", "runspeed", "swimspeed", "pos", "fav", "macro", "panic", "outfit", "profile",
];

const HELP: [&str; 10] = [
    "/passmission confirm, /skipobj confirm, /unlock map|skills, /maxskills, /nosave on|off|status (block game saves), /freeroam on|off, /perf [reset]",
    "/e <emote> (/e list [filter], /e stop, /e twerk:<n> | list | random, also pole, dance), /emote, /emotes [filter], /dance, /pose, /scene, /walk <style>, /mood <x>",
    "/tp <landmark|waypoint|x y z>, /goto, /bring, /car <model>, /givecar, /fav add|spawn|del|list, /spawnopt, /callcar [list|n], /dv, /fix, /clean, /dirty, /flip, /objective",
    "/panic (stops every trainer effect now), /heal, /armor, /god, /revive, /wanted <0-5> [hold], /noclip, /freeze, /weather <type>, /time <hh[:mm]>|+1h|-1h|freeze on|off, /giveweapon, /ammo, /runspeed <1.1-2>, /swimspeed <1.2-2.4>",
    "/size <part> <k>, /face <part> <x> (lips 1.5), /height <k>, /undress, /dress, /outfit save|load|del <name>, /outfit rename <old> <new>, /outfit list, /spawnped <model>, /event, /rob, /combat",
    "/help [page|command], /help search <word>, /bind <key> <command>, /unbind <key>, /binds, /profile save|load|del <name>, /profile list, /macro <name> = cmd ; wait 500 ; cmd, /macro run|del <name>, /macro list, /me <text>, /ooc <text>, /report <text>, /attach <name|n> (/attach list), /detach <n|hash>, /clear, /chatkey slash|t",
    "/flip auto, /loadout save|load|name <n>, /loadout list, /giveall, /forcefield, /timescale <x>, /getin, /kill, /airstrike, /snow <lvl>, /lightning, /windows, /stop, /hop, /seat [n], /door <door>, /cruise [km/h], /speedo both|kmh|mph, /gears [list|set <i> <r>|preset close|long|stock], /plate [text], /racers <1-4> [cruise|race|chase] [100-800] | clear (/streetrace)",
    "/sky, /skyv (300 m up; in vehicle), /tpv [x y z [heading]] (with your vehicle; no numbers: the waypoint), /tpnear <category>, /lastcar, /pos save|go|del <name>, /pos rename <old> <new>, /pos list, /map (Altify M.A.P)",
    "/lua <code> (one line of Lua), /luarun <file> (scripts/<file>.lua), /luastop, /luaconsole (the Lua console window, F4)",
    "anything else runs as a dev command: /act, /group, /move, /dir, /cam, /nat, /menu, /handling, /vehicle mods, /heading, /playas, /pedtest, /stress, /mark, /restore ...",
];

// ---------------------------------------------------------------------------------------------
// keyboard (menu.rs's low-level hook thread)

/// Called for every key while the menu is closed and the game has focus. True = swallow it.
pub fn on_key(vk: u16, down: bool, alt: bool) -> bool {
    if matches!(vk, 0x10 | 0xa0 | 0xa1) {
        SHIFT.store(down, Ordering::Relaxed);
    }
    let mut c = chat();
    if !c.open {
        if down && !alt && vk == KEY.load(Ordering::Relaxed) && !crate::menu::is_open() {
            c.open = true;
            c.buf = "/".into();
            c.at = None;
            return true;
        }
        return false;
    }
    // open: every key down is ours (Alt combinations and the Windows keys stay the system's)
    if !down || alt || matches!(vk, 0x5b | 0x5c) {
        return false;
    }
    match vk {
        0x0d => {
            let line = std::mem::take(&mut c.buf).trim().to_string();
            c.open = false;
            if !line.trim_start_matches('/').is_empty() {
                if c.hist.last() != Some(&line) {
                    c.hist.push(line.clone());
                    if c.hist.len() > 50 {
                        c.hist.remove(0);
                    }
                }
                c.pending.push_back(line);
            }
        }
        0x1b => {
            c.open = false;
            c.buf.clear();
        }
        0x08 => {
            c.buf.pop();
        }
        0x26 | 0x28 => {
            let n = c.hist.len();
            if n > 0 {
                let at = match (c.at, vk == 0x26) {
                    (None, true) => Some(n - 1),
                    (None, false) => None,
                    (Some(i), true) => Some(i.saturating_sub(1)),
                    (Some(i), false) => (i + 1 < n).then_some(i + 1),
                };
                c.at = at;
                c.buf = at.map_or_else(|| "/".into(), |i| c.hist[i].clone());
            }
        }
        0x09 => {
            let (buf, hint) = complete(&c.buf);
            c.buf = buf;
            if let Some(h) = hint {
                push(&mut c, &h);
            }
        }
        _ => {
            if let Some(ch) = char_of(vk, SHIFT.load(Ordering::Relaxed)) {
                if c.buf.len() < MAX_INPUT {
                    c.buf.push(ch);
                }
            }
        }
    }
    true
}

/// The character a key types on a US layout.
pub(crate) fn char_of(vk: u16, shift: bool) -> Option<char> {
    const DIGITS: &[u8; 10] = b")!@#$%^&*(";
    Some(match vk {
        0x20 => ' ',
        0x30..=0x39 if shift => DIGITS[usize::from(vk - 0x30)] as char,
        0x30..=0x39 => (vk as u8) as char,
        0x41..=0x5a if shift => (vk as u8) as char,
        0x41..=0x5a => (vk as u8).to_ascii_lowercase() as char,
        0x60..=0x69 => (b'0' + (vk - 0x60) as u8) as char,
        0x6a => '*',
        0x6b => '+',
        0x6d => '-',
        0x6e => '.',
        0x6f => '/',
        _ => {
            const OEM: [(u16, char, char); 11] = [(0xba, ';', ':'), (0xbb, '=', '+'), (0xbc, ',', '<'), (0xbd, '-', '_'), (0xbe, '.', '>'), (0xbf, '/', '?'), (0xc0, '`', '~'), (0xdb, '[', '{'), (0xdc, '\\', '|'), (0xdd, ']', '}'), (0xde, '\'', '"')];
            let o = OEM.iter().find(|o| o.0 == vk)?;
            if shift { o.2 } else { o.1 }
        }
    })
}

/// Tab: the input with its command name completed, and a hint line when several fit.
fn complete(buf: &str) -> (String, Option<String>) {
    let t = buf.trim_start_matches('/');
    if t.contains(' ') {
        return (buf.into(), None);
    }
    let low = t.to_ascii_lowercase();
    let hits: Vec<&str> = COMMANDS.iter().copied().filter(|c| c.starts_with(&low)).collect();
    match hits.as_slice() {
        [] => (buf.into(), None),
        [one] => (format!("/{one} "), None),
        many => {
            let mut common = many[0].to_string();
            for h in &many[1..] {
                while !h.starts_with(&common) {
                    common.pop();
                }
            }
            (format!("/{}", if common.len() > low.len() { common.as_str() } else { t }), Some(many.join(" ")))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// output

fn push(c: &mut Chat, text: &str) {
    let now = Instant::now();
    for l in text.lines().flat_map(wrap) {
        c.log.push_back((l, now));
    }
    while c.log.len() > 50 {
        c.log.pop_front();
    }
}

fn wrap(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for w in line.split(' ') {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > WRAP {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

/// A line in the chat log (and the worldsmith log).
pub fn say(text: &str) {
    if text.is_empty() {
        return;
    }
    push(&mut chat(), text);
}

/// The overlay should draw the box: open, or output newer than SHOW.
/// The box is open for typing.
pub fn typing() -> bool {
    chat().open
}

pub fn visible() -> bool {
    let c = chat();
    c.open || c.log.back().is_some_and(|l| l.1.elapsed() < SHOW)
}

fn shown() -> Vec<String> {
    let c = chat();
    let mut v: Vec<String> = c.log.iter().filter(|l| c.open || l.1.elapsed() < SHOW).map(|l| l.0.clone()).collect();
    let skip = v.len().saturating_sub(LINES);
    v.drain(..skip);
    if c.open {
        v.push(format!("> {}_", c.buf));
    }
    v
}

/// A line to run as if typed (a key binding, trainerz.rs).
pub fn queue(line: &str) {
    let mut c = chat();
    if c.pending.len() < 8 {
        c.pending.push_back(line.to_string());
    }
}

/// Worker tick: the next step of a running chat macro (trainerq.rs), then one typed line.
pub fn tick(g: &Game) {
    crate::trainerq::macro_tick(g);
    let Some(line) = chat().pending.pop_front() else { return };
    run_shown(g, &line);
}

/// One line through the chat's own path: run under the panic guard, logged, its answer shown.
/// Typed lines, key bindings and macro steps all go this way.
pub(crate) fn run_shown(g: &Game, line: &str) {
    let out = crate::guard("chat command", || run(g, line));
    let (l, o) = loggable(line, &out);
    log!("chat: {l} -> {}", o.replace('\n', " | "));
    say(&out);
}

/// Commands that only act when a `confirm` word follows (a macro may not hold them).
pub(crate) const CONFIRM_VERBS: [&str; 2] = ["passmission", "skipobj"];

/// What the log may keep of a command line and its answer: a multiplayer /host or /join carries a
/// pass, and a bare /host answers with the pass it made, so neither reaches the log in clear.
pub fn loggable(line: &str, out: &str) -> (String, String) {
    let t = line.trim_start();
    let t = t.strip_prefix("chat ").unwrap_or(t).trim_start();
    let t = t.strip_prefix('/').unwrap_or(t);
    let verb = t.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if verb == "host" || verb == "join" {
        // a bare /host answers with the pass it made; any other answer is kept (a refusal says
        // why) unless a word of the typed pass is in it
        let rest: Vec<&str> = t.split_whitespace().skip(1).collect();
        let echoes = rest.is_empty() || rest.iter().any(|w| w.len() >= 4 && out.contains(w));
        let out = if echoes { "(answer not logged: it can hold the pass)".to_string() } else { out.to_string() };
        return (format!("/{verb} (pass not logged)"), out);
    }
    (line.to_string(), out.to_string())
}

// ---------------------------------------------------------------------------------------------
// matching

pub(crate) fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub(crate) fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j] + usize::from(ca != *cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

fn subsequence(q: &str, n: &str) -> bool {
    let mut it = n.chars();
    q.chars().all(|c| it.any(|x| x == c))
}

/// Fuzzy pick: exact, then prefix, then contains, then the letters in order, then a near miss
/// (edit distance up to a third of the query); shortest name wins each tier.
pub(crate) fn best_match(names: &[&str], query: &str) -> Option<usize> {
    let q = norm(query);
    if q.is_empty() {
        return None;
    }
    let n: Vec<String> = names.iter().map(|s| norm(s)).collect();
    let shortest = |f: &dyn Fn(&str) -> bool| n.iter().enumerate().filter(|(_, x)| f(x)).min_by_key(|(_, x)| x.len()).map(|(i, _)| i);
    shortest(&|x| x == q)
        .or_else(|| shortest(&|x| x.starts_with(&q)))
        .or_else(|| shortest(&|x| x.contains(&q)))
        .or_else(|| if q.len() >= 3 { shortest(&|x| subsequence(&q, x)) } else { None })
        .or_else(|| {
            let max = (q.len() / 3).max(1);
            n.iter().enumerate().map(|(i, x)| (distance(&q, x), i)).filter(|d| d.0 <= max).min().map(|d| d.1)
        })
}

/// For commands that move the player: the exact name, else the one name that starts with the
/// text, else the one that contains it. The looser tiers of best_match (letters in order, a near
/// miss) sent `/tp` with a typo to a place nobody asked for; Err holds the three closest names.
pub(crate) fn strict_match(names: &[&str], query: &str) -> Result<usize, Vec<usize>> {
    let q = norm(query);
    let n: Vec<String> = names.iter().map(|s| norm(s)).collect();
    let closest = |among: Vec<usize>| {
        let mut v: Vec<(usize, usize)> = among.into_iter().map(|i| (distance(&q, &n[i]).min(distance(&q, &n[i].chars().take(q.chars().count()).collect::<String>()) + 1), i)).collect();
        v.sort_unstable();
        v.into_iter().take(3).map(|d| d.1).collect::<Vec<_>>()
    };
    if !q.is_empty() {
        if let Some(i) = n.iter().position(|x| *x == q) {
            return Ok(i);
        }
        let tiers: [&dyn Fn(&str) -> bool; 2] = [&|x| x.starts_with(&q), &|x| x.contains(&q)];
        for t in tiers {
            let hits: Vec<usize> = (0..n.len()).filter(|&i| t(&n[i])).collect();
            match hits.len() {
                0 => {}
                1 => return Ok(hits[0]),
                _ => return Err(closest(hits)),
            }
        }
    }
    Err(closest((0..n.len()).collect()))
}

fn list(names: &[&str], filter: &str, what: &str) -> String {
    let f = norm(filter);
    let hits: Vec<&str> = names.iter().copied().filter(|n| f.is_empty() || norm(n).contains(&f)).collect();
    log!("chat: {what}: {}", hits.join(" "));
    let mut s = format!("{} {what}: {}", hits.len(), hits.iter().take(40).copied().collect::<Vec<_>>().join(" "));
    if hits.len() > 40 {
        s += " ... (all in the worldsmith log; /e list <filter>)";
    }
    s
}

// ---------------------------------------------------------------------------------------------
// commands

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

/// The actions (act) and group activities (group) emotes pick from: (name, is group).
fn emotes(g: &Game) -> Vec<(String, bool)> {
    let acts = words(&crate::actions::run_by_name(g, "list", false));
    let groups = words(&crate::moves::group_cmd(g, &["list"]));
    acts.into_iter().map(|a| (a, false)).chain(groups.into_iter().map(|n| (n, true))).collect()
}

/// The action an `/e <query>` plays (fuzzy, as /e matches), for a plugin puppet; None for group
/// activities and no match.
pub(crate) fn resolve_emote(g: &Game, query: &str) -> Option<String> {
    let all = emotes(g);
    let names: Vec<&str> = all.iter().map(|e| e.0.as_str()).collect();
    let i = best_match(&names, query)?;
    (!all[i].1).then(|| all[i].0.clone())
}

fn emote(g: &Game, query: &str, only: Option<&str>) -> String {
    let all: Vec<(String, bool)> = emotes(g).into_iter().filter(|e| only.is_none_or(|o| e.0.contains(o))).collect();
    let names: Vec<&str> = all.iter().map(|e| e.0.as_str()).collect();
    if query.is_empty() {
        return match names.first() {
            Some(_) => emote_at(g, &all, 0),
            None => tr("no emotes").into(),
        };
    }
    match best_match(&names, query) {
        Some(i) => emote_at(g, &all, i),
        None => tr("no emote like {query} (/e list)").replacen("{query}", query, 1),
    }
}

fn emote_at(g: &Game, all: &[(String, bool)], i: usize) -> String {
    let (n, group) = &all[i];
    let r = if *group { crate::moves::group_cmd(g, &[n]) } else { crate::actions::run_by_name(g, n, false) };
    format!("{n}: {r}")
}

/// ROOT menu row by label (menu.rs run_action).
fn row(g: &Game, label: &str) -> String {
    match crate::menu::root_id(label) {
        Some(i) => crate::menu::run_action(g, i),
        None => tr("no menu row {label}").replacen("{label}", label, 1),
    }
}

/// toggles.rs switch by name, as the menu row flips it.
fn toggle(name: &str) -> String {
    match crate::toggles::NAMES.iter().position(|n| *n == name) {
        Some(i) => format!("{}: {}", tr(crate::toggles::NAMES[i]), if crate::toggles::toggle(i) { tr("on") } else { tr("off") }),
        None => tr("no toggle {name}").replacen("{name}", name, 1),
    }
}

/// You: (entity, position, forward).
fn me(g: &Game) -> Option<(u64, [f32; 3], [f32; 2])> {
    let ped = crate::game::player_ped(g).ok()?;
    let p = crate::game::world_position(ped)?;
    let rot = crate::mem::read::<[[f32; 4]; 3]>(ped + 0x40)?;
    Some((ped, p, [rot[1][0], rot[1][1]]))
}

/// The Director's selected person, else the nearest within 30 m.
fn target(g: &Game, me: u64, at: [f32; 3]) -> Option<u64> {
    if let Some(p) = crate::director::selected_ped() {
        return Some(p);
    }
    let d = |e: &u64| crate::game::world_position(*e).map_or(f32::MAX, |q| (q[0] - at[0]).hypot(q[1] - at[1]));
    crate::people::peds_near(g, me, at, 30.0).into_iter().filter(|e| d(e) < 30.0).min_by(|a, b| d(a).total_cmp(&d(b)))
}

fn spawn_car(g: &Game, query: &str, seat: bool) -> String {
    if query.is_empty() {
        return "usage: /car <model>".into();
    }
    let Some((name, hash, size)) = crate::menu::find_vehicle(query) else { return tr("no vehicle like {query}").replacen("{query}", query, 1) };
    let before = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    let r = crate::menu::spawn_vehicle_picked(g, &name, hash, size);
    if !seat {
        return r;
    }
    let v = crate::spawn::LAST_VEHICLE.load(Ordering::Relaxed);
    match me(g) {
        Some((ped, ..)) if v != 0 && v != before && crate::spawn::seat_driver(g, ped, v) => format!("{r}, {}", tr("in the driver's seat")),
        _ => format!("{r} ({})", tr("could not seat you")),
    }
}

fn delete_vehicle(g: &Game) -> String {
    let Some(v) = crate::vehx::my_vehicle_now(g).or_else(|| crate::vehx::mine_or_nearest(g, 6.0)) else { return tr("no vehicle in or within 6 m").into() };
    crate::spawn::delete_one(g, v);
    tr("vehicle deleted").into()
}

/// Where `/tp <words>` goes.
#[derive(Debug, PartialEq)]
enum Tp {
    Waypoint,
    Objective,
    Coords([f32; 3]),
    /// Index into teleports::PLACES.
    Place(usize),
    /// No landmark fits: the closest ones (indexes into teleports::PLACES).
    Unknown(Vec<usize>),
}

/// Three numbers are a point however they were typed (`1 2 3`, `1,2,3`, `1, 2, 3`): only the
/// three-word form used to count, so `/tp 1,2,3` looked for a landmark called "1,2,3".
fn tp_target(args: &[&str]) -> Tp {
    match args {
        [] | ["waypoint" | "wp" | "marker" | "map"] => Tp::Waypoint,
        ["objective" | "mission"] => Tp::Objective,
        _ => {
            let q = args.join(" ");
            match crate::teleports::parse_coords(&q) {
                Some(p) => Tp::Coords(p),
                None => strict_match(&crate::teleports::PLACES, &q).map_or_else(Tp::Unknown, Tp::Place),
            }
        }
    }
}

fn teleport(g: &Game, args: &[&str]) -> String {
    let Some((ped, ..)) = me(g) else { return tr("no player").into() };
    match tp_target(args) {
        Tp::Waypoint => crate::menu::teleport_waypoint(g, ped),
        Tp::Objective => row(g, "To mission objective"),
        Tp::Coords(p) => crate::teleports::to_point(g, p, &format!("{:.1}, {:.1}, {:.1}", p[0], p[1], p[2])),
        Tp::Place(i) => crate::teleports::go(g, crate::teleports::IDS[i]),
        Tp::Unknown(c) => tr("no landmark like {query}; closest: {names}").replacen("{query}", &args.join(" "), 1).replacen("{names}", &c.iter().map(|&i| crate::teleports::PLACES[i]).collect::<Vec<_>>().join(", "), 1),
    }
}

fn bring_or_goto(g: &Game, bring: bool) -> String {
    let Some((ped, p, f)) = me(g) else { return tr("no player").into() };
    let Some(other) = target(g, ped, p) else { return tr("no person selected or within 30 m").into() };
    let ok = if bring {
        crate::spawn::teleport(g, other, [p[0] + f[0] * 1.5, p[1] + f[1] * 1.5, p[2]])
    } else {
        match crate::game::world_position(other) {
            Some(q) => crate::spawn::teleport(g, ped, [q[0] - f[0] * 1.5, q[1] - f[1] * 1.5, q[2]]),
            None => false,
        }
    };
    match (ok, bring) {
        (true, true) => tr("brought them to you").into(),
        (true, false) => tr("went to them").into(),
        (false, _) => tr("teleport failed").into(),
    }
}

fn spawn_ped(g: &Game, query: &str) -> String {
    if query.is_empty() {
        return "usage: /spawnped <model> (names from ped-models.tsv)".into();
    }
    let models = crate::people::models();
    let names: Vec<&str> = models.iter().map(|m| m.1.as_str()).collect();
    let Some(i) = best_match(&names, query) else { return tr("no person model like {query}").replacen("{query}", query, 1) };
    crate::people::choose(models[i].0, &models[i].1);
    format!("{}: {}", models[i].1, crate::people::spawn(g))
}

fn body_size(g: &Game, args: &[&str]) -> String {
    let [part, k] = args else { return format!("usage: /size <part> <k>; parts: {}", crate::bodyscale::PARTS.join(", ")) };
    if part.starts_with("face_") {
        return crate::bodyscale::run_line(g, &format!("size {part} {k}"));
    }
    let p = part.parse::<usize>().ok().filter(|&p| p < crate::bodyscale::PARTS.len()).or_else(|| best_match(&crate::bodyscale::PARTS, part));
    match p {
        Some(p) => crate::bodyscale::run_line(g, &format!("size {p} {k}")),
        None => format!("no body part like {part}: {}", crate::bodyscale::PARTS.join(", ")),
    }
}

fn pick_and_run(g: &Game, list_out: &str, args: &[&str], what: &str, run: impl Fn(&Game, &[&str]) -> String) -> String {
    match args {
        [] | ["list"] => list(&list_out.split_whitespace().collect::<Vec<_>>(), "", what),
        ["list", f, ..] => list(&list_out.split_whitespace().collect::<Vec<_>>(), f, what),
        ["stop", ..] => run(g, args),
        [n, rest @ ..] => {
            let names: Vec<&str> = list_out.split_whitespace().collect();
            match best_match(&names, n) {
                Some(i) => {
                    let mut a = vec![names[i]];
                    a.extend_from_slice(rest);
                    format!("{}: {}", names[i], run(g, &a))
                }
                None => format!("no {what} like {n} (/{what} list)"),
            }
        }
    }
}

fn set_key(arg: &str) -> String {
    // typed with Shift or Caps Lock it is still the T key ("T" was read as a bad hex number)
    let k = match arg.trim().to_ascii_lowercase().as_str() {
        "slash" | "/" => Some(SLASH),
        "t" => Some(T),
        h => u16::from_str_radix(h.trim_start_matches("0x"), 16).ok().filter(|v| (0x30..=0xfe).contains(v)),
    };
    match k {
        Some(k) => {
            KEY.store(k, Ordering::Relaxed);
            tr("chat opens with {key}").replacen("{key}", &key_label(k), 1)
        }
        None => format!("chat key: {} (/chatkey slash|t|<vk hex>)", key_label(KEY.load(Ordering::Relaxed))),
    }
}

fn key_label(k: u16) -> String {
    match k {
        SLASH => "/".into(),
        0x41..=0x5a | 0x30..=0x39 => ((k as u8) as char).to_string(),
        k => format!("key {k:#x}"),
    }
}

/// The dev command channels' dispatch: dir / tp (director), event, rob, combat, the rest
/// bodyscale::run_line (act, pose, group, scene, move, size, height, undress, restore, nat, menu...).
pub(crate) fn dev(g: &Game, line: &str) -> String {
    if let Some(r) = crate::plugin::verb(true, line) {
        return r;
    }
    let w: Vec<&str> = line.split_whitespace().collect();
    match w.first().copied() {
        Some("dir") => crate::director::devcmd(g, &w[1..]),
        Some("perf") => crate::perf::command(&w[1..]),
        Some("tp") => crate::teleports::to_coords(g, line),
        Some("event") => crate::randevents::run_line(g, line),
        Some("rob") => crate::robbery::run_line(g, line),
        Some("racers") => crate::racers::run_line(g, line),
        // any chat command from devcmd.txt: `chat car <name>`, `chat getin`, `chat tpnear ...`
        Some("chat") => run(g, line.trim_start()[4..].trim()),
        Some("combat") => crate::combat::run_line(line),
        // the Altify Lua Executor plugin answers these first (plugin::verb above) when installed
        Some("lua" | "luarun" | "luastop" | "luaconsole" | "luakey") => crate::tpx::via_plugin(line, crate::tpx::LUA_DLL),
        Some("mapkey") => crate::tpx::via_plugin(line, crate::tpx::MAP_DLL),
        _ => crate::bodyscale::run_line(g, line),
    }
}

/// A chat line run for a plugin (plugin.rs).
pub(crate) fn run_line(g: &Game, line: &str) -> String {
    run(g, line)
}

/// One typed line: its output (lines separated by '\n').
fn run(g: &Game, line: &str) -> String {
    if let Some(r) = crate::plugin::verb(false, line) {
        return r;
    }
    let line = line.trim().trim_start_matches('/').trim();
    let (cmd, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(c, r)| (c, r.trim()));
    let cmd = cmd.to_ascii_lowercase();
    // the dev handlers match their verbs in lower case: `/ACT dance` was "unknown command"
    let line = if rest.is_empty() { cmd.clone() } else { format!("{cmd} {rest}") };
    let line = line.as_str();
    // a name typed in quotes (`/car "Grotti Cheetah"`, `/tp "strip club"`) is the name, not the
    // quotes; keywords match in any case (`/e LIST`, `/snow Heavy`, `/loadout Save 1` were
    // looked up as emotes or rejected)
    let name = unquote(rest);
    let words = split_args(rest);
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let args: Vec<&str> = low.iter().map(String::as_str).collect();
    let rest = name;
    match (cmd.as_str(), args.as_slice()) {
        ("help" | "?" | "commands", []) => help_page(1, &crate::plugin::verb_help()),
        ("help" | "?" | "commands", ["search" | "find", ..]) => help_search(after_first_word(rest)),
        ("help" | "?" | "commands", [n]) if n.parse::<usize>().is_ok() => help_page(n.parse().unwrap_or(1), &crate::plugin::verb_help()),
        ("help" | "?" | "commands", [c, ..]) => help_for(c),
        ("clear", _) => {
            chat().log.clear();
            String::new()
        }
        ("e" | "emote", [] | ["list"]) | ("emotes", []) => list(&emotes(g).iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), "", "emotes"),
        ("e" | "emote", ["list", f, ..]) | ("emotes", [f, ..]) => list(&emotes(g).iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), f, "emotes"),
        ("stop", _) if crate::toggles::in_vehicle() => crate::trainerx::stop_car(),
        ("e" | "emote", ["stop" | "c" | "cancel"]) | ("stop", _) => crate::actions::run_by_name(g, "stop", false),
        ("e" | "emote", [f, more @ ..]) if crate::dances::is_family(f) => crate::dances::cmd(g, f, more, false).unwrap_or_default(),
        ("e" | "emote", [n]) if let Some(r) = crate::dances::run_name(g, n, false) => r,
        ("e" | "emote", _) => emote(g, rest, None),
        ("dance", _) => emote(g, rest, Some("dance")),
        ("pose", _) => pick_and_run(g, &crate::moves::pose_cmd(g, &["list"]), &args, "pose", crate::moves::pose_cmd),
        ("scene", _) => pick_and_run(g, &crate::scene::run_by_name(g, &["list"]), &args, "scene", crate::scene::run_by_name),
        ("tp" | "teleport", _) => teleport(g, &args),
        ("sky" | "skyv" | "tpv" | "tpnear" | "map", _) => crate::tpx::run_line(g, &std::iter::once(cmd.as_str()).chain(args.iter().copied()).collect::<Vec<_>>()),
        ("car" | "spawn" | "veh", _) => spawn_car(g, rest, false),
        ("givecar", _) => spawn_car(g, rest, true),
        ("callcar", ["list", ..]) => crate::pegasus::list(g),
        ("callcar", _) => crate::pegasus::call_back(g, rest),
        // a deleted car does not come back, and in a mission it may be the mission's own car
        ("dv" | "delveh", [] | ["force"]) => match crate::randevents::mission_guard("/dv", !args.is_empty()) {
            Ok(()) => delete_vehicle(g),
            Err(e) => e,
        },
        ("dv" | "delveh", _) => help_for("dv"),
        ("fix" | "repair", _) => row(g, "Fix vehicle"),
        ("clean", _) => toggle("Always clean vehicle"),
        ("dirty", _) => row(g, "Make vehicle filthy"),
        ("flip", ["auto"]) => crate::trainerx::toggle_auto_flip(),
        ("flip", _) => row(g, "Flip upright"),
        // both cannot be undone in the session: the word confirm is asked for first
        ("passmission", ["confirm"]) => crate::storyx::pass(g),
        ("passmission", _) => tr("/passmission skips every stage of this mission and cannot be undone; type /passmission confirm to go ahead").into(),
        ("skipobj", ["confirm"]) => crate::mission::skip(),
        ("skipobj", _) => tr("/skipobj skips this mission objective and cannot be undone; type /skipobj confirm to go ahead").into(),
        ("maxskills", _) => crate::storyx::max_skills(),
        ("unlock", []) => crate::storyx::unlock(g, ""),
        ("unlock", [w, ..]) => crate::storyx::unlock(g, w),
        // on and off set the switch; nothing or status only reports (a blind toggle allowed saves
        // when typed while they were blocked). The menu row still toggles.
        ("nosave", _) => crate::nosave::command(&args),
        ("freeroam", [] ) => crate::freeroam::status(),
        ("freeroam", [w, ..]) => match w.to_ascii_lowercase().as_str() {
            "on" | "1" => crate::freeroam::set(g, true),
            "off" | "0" => crate::freeroam::set(g, false),
            _ => "usage: /freeroam on|off".into(),
        },
        ("heal", _) => row(g, "Heal"),
        ("armor" | "armour", _) => row(g, "Armor"),
        ("god", _) => row(g, "Invincible (god mode)"),
        ("objective", []) => row(g, "To mission objective"),
        ("revive", _) => match me(g) {
            Some((ped, ..)) if crate::player::heal(g, ped) => "revived: full health".into(),
            Some(_) => "could not heal".into(),
            None => "no player".into(),
        },
        ("noclip" | "fly", _) => toggle("Noclip"),
        ("freeze", _) => toggle("Freeze time of day"),
        ("weather", []) => format!("weather: {}", crate::toggles::WEATHERS.iter().map(|w| w.0).collect::<Vec<_>>().join(", ")),
        ("weather", _) => {
            let names: Vec<&str> = crate::toggles::WEATHERS.iter().map(|w| w.0).collect();
            match best_match(&names, rest) {
                Some(i) => crate::toggles::set_weather(i),
                None => format!("no weather like {rest}: {}", names.join(", ")),
            }
        }
        ("time" | "clock", _) => crate::trainerq::time_cmd(g, &args),
        ("size", _) => body_size(g, &args),
        ("face", _) => crate::bodyscale::run_line(g, &format!("face {}", args.join(" "))),
        ("height", _) => crate::height::devcmd(g, &args),
        ("undress", _) if crate::outfit::active() => "already undressed (/dress)".into(),
        ("undress", _) => crate::outfit::toggle(g),
        ("dress", _) if !crate::outfit::active() => "you are dressed".into(),
        ("dress", _) => crate::outfit::toggle(g),
        ("walk", _) => {
            let names = crate::walk::walk_names();
            match best_match(&names, rest) {
                Some(k) => crate::walk::set_walk(g, k),
                None => format!("walk styles: {}", names.join(", ")),
            }
        }
        ("mood", _) => {
            let names = crate::walk::mood_names();
            match best_match(&names, rest) {
                Some(k) => crate::walk::set_mood(k),
                None => format!("moods: {}", names.join(", ")),
            }
        }
        ("me", _) if !rest.is_empty() => format!("* {rest}"),
        ("ooc", _) if !rest.is_empty() => format!("[OOC] you: {rest}"),
        // empty: these fell through to the dev commands and answered "unknown command /me"
        ("me" | "ooc", []) => help_for(&cmd),
        ("report", _) => {
            log!("chat: report: {rest}");
            "report noted in the worldsmith log (single player: nobody else reads it)".into()
        }
        // `/weapon <...>` with words is the dev verb (weapon attach / detach), which this alias hid
        ("giveweapon" | "weapons", _) | ("weapon", []) => row(g, "Give weapons"),
        ("spawnped" | "ped", _) => spawn_ped(g, rest),
        ("bring", _) => bring_or_goto(g, true),
        ("goto", _) => bring_or_goto(g, false),
        ("chatkey", _) => set_key(rest),
        ("plate", _) => crate::vehlooks::plate_cmd(g, rest),
        ("gears", [] | ["list"]) => crate::bodyscale::run_line(g, "handling gears"),
        ("gears", _) => crate::bodyscale::run_line(g, &format!("handling gears {}", args.join(" "))),
        ("loadout", ["save", n]) if loadout_slot(n).is_some() => crate::trainerx::save_loadout(loadout_slot(n).unwrap_or(0)),
        ("loadout", ["load", n]) if loadout_slot(n).is_some() => crate::trainerx::load_loadout(g, loadout_slot(n).unwrap_or(0)),
        ("loadout", ["name", n, ..]) if loadout_slot(n).is_some() => crate::trainerx::name_loadout(loadout_slot(n).unwrap_or(0), loadout_name(rest)),
        ("loadout", ["list"]) => crate::trainerx::list_loadouts(),
        ("loadout", _) => format!("usage: /loadout save|load <1-{n}>, /loadout name <1-{n}> [text], /loadout list", n = crate::trainerx::LOADOUT_SLOTS),
        ("giveall", _) => crate::people::give_weapons(g),
        ("forcefield", _) => crate::trainerx::toggle_force_field(g),
        ("timescale", [x, ..]) => match time_scale_arg(x) {
            Some(x) => crate::trainerx::set_time_scale(time_scale_step(x)),
            None => "usage: /timescale <1|0.8|0.6|0.4|0.2|0.1>".into(),
        },
        ("timescale", []) => crate::trainerx::set_time_scale(0),
        ("getin", _) => crate::trainerx::into_nearest_vehicle(g),
        ("kill", _) => crate::trainerx::kill_me(),
        ("airstrike", _) => crate::trainerx::toggle_airstrike(),
        ("snow", _) => match snow_level(&args) {
            Some(n) => crate::trainerx::set_snow(n),
            None => "usage: /snow off|light|medium|heavy (0-3)".into(),
        },
        ("lightning", _) => crate::trainerx::lightning(),
        ("racers" | "streetrace", _) => crate::racers::run_line(g, &format!("racers {}", args.join(" "))),
        ("windows", _) => crate::trainerx::toggle_windows(),
        ("hop", _) => crate::trainerx::car_hop(),
        ("seat", _) => crate::trainerz::seat_cmd(rest),
        ("door", _) => crate::trainerz::door_cmd(rest),
        ("cruise", _) => crate::trainerz::cruise_cmd(rest),
        ("spawnopt", _) => crate::trainerz::spawn_opt_cmd(&args),
        ("bind", _) => crate::trainerz::bind_cmd(rest),
        ("unbind", _) => crate::trainerz::unbind_cmd(rest),
        ("binds", _) => crate::trainerz::list_binds(),
        ("speedo", _) => crate::trainerz::units_cmd(rest),
        ("lastcar", _) => crate::trainerz::into_last_vehicle(),
        ("ammo", _) => crate::trainerz::refill_ammo(),
        ("wanted", _) => crate::trainerz::wanted_cmd(g, &args),
        ("pos" | "position" | "positions", _) => crate::trainerq::pos_cmd(g, rest),
        ("fav" | "favs" | "favourite" | "favorite", _) => crate::trainerq::fav_cmd(g, rest),
        ("macro" | "macros", _) => crate::trainerq::macro_cmd(rest),
        ("panic", _) => crate::trainerq::panic(g),
        ("outfit" | "outfits", _) => crate::trainerp::outfit_cmd(g, rest),
        ("profile" | "profiles", _) => crate::trainerp::profile_cmd(rest),
        ("runspeed", _) => crate::trainerq::speed_cmd(false, rest),
        ("swimspeed", _) => crate::trainerq::speed_cmd(true, rest),
        ("attach", [] | ["list"]) => crate::weaponmods::devcmd(&["attach", "list"]),
        ("attach", [n, ..]) => crate::weaponmods::devcmd(&["attach", n]),
        ("detach", [n, ..]) => crate::weaponmods::devcmd(&["detach", n]),
        // bare /detach fell through to the dev commands: "unknown command"
        ("detach", []) => help_for("detach"),
        _ => match dev(g, line) {
            r if r == "unknown" => format!("unknown command /{cmd} (/help)"),
            r => r,
        },
    }
}

/// `/loadout save|load <n>`: slot n of 1..=LOADOUT_SLOTS as an index. Slot 0, 4 and up used to
/// wrap around (0 and 4 both wrote over slot 1).
fn loadout_slot(n: &str) -> Option<usize> {
    n.parse::<usize>().ok().filter(|n| (1..=crate::trainerx::LOADOUT_SLOTS).contains(n)).map(|n| n - 1)
}

/// `/loadout name <n> <text>`: the text after the slot number, as typed (case kept).
fn loadout_name(rest: &str) -> &str {
    fn skip(s: &str) -> &str {
        s.trim_start().split_once(char::is_whitespace).map_or("", |(_, r)| r)
    }
    skip(skip(rest)).trim().trim_matches('"').trim()
}

/// `/timescale <x>`: a speed above 0 (`0.5`, `0.5x`). Negative, zero, NaN and inf used to pick
/// the nearest step anyway (`-1` and `nan` gave 0.1x).
fn time_scale_arg(x: &str) -> Option<f32> {
    x.trim_end_matches('x').parse::<f32>().ok().filter(|x| x.is_finite() && *x > 0.0)
}

/// `/snow <level>`: 0..=3 by name or number, nothing = off.
fn snow_level(args: &[&str]) -> Option<usize> {
    match args {
        [] | ["off" | "0"] => Some(0),
        ["light" | "1"] => Some(1),
        ["medium" | "2"] => Some(2),
        ["heavy" | "3"] => Some(3),
        _ => None,
    }
}

/// The text inside one pair of double quotes around the whole of `s`, else `s`.
fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|t| t.strip_suffix('"')).filter(|t| !t.contains('"')).unwrap_or(s)
}

/// Words split on spaces (any number of them), a "quoted part" being one word without its quotes.
/// An unclosed quote runs to the end of the line.
pub(crate) fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Usage of every command and alias (`/help <command>`), aliases sharing one line.
const USAGE: &[(&[&str], &str)] = &[
    (&["help", "?", "commands"], "/help [page|command], /help search <word>: the command list a page at a time, how to use one command, or every command whose name or usage holds the word"),
    (&["clear"], "/clear: empties the chat log"),
    (&["e", "emote"], "/e <emote> | list [filter] | stop | <dance family> [n|list|random] (twerk, pole, dance...)"),
    (&["emotes"], "/emotes [filter]: lists the emotes"),
    (&["dance"], "/dance [name]: a dance (the first one when no name)"),
    (&["pose"], "/pose <name> | list [filter] | stop"),
    (&["scene"], "/scene <name> | list [filter] | stop"),
    (&["stop"], "/stop: ends the emote, or stops the car you are in"),
    (&["tp", "teleport"], "/tp [waypoint|objective|<landmark>|x y z] (x,y,z works too; nothing = the waypoint)"),
    (&["car", "spawn", "veh"], "/car <model>: spawns a car in front of you"),
    (&["givecar"], "/givecar <model>: spawns a car and seats you in it"),
    (&["callcar"], "/callcar [list|n]: your newest (or nth) spawned car drives to you"),
    (&["dv", "delveh"], "/dv [force]: deletes the car you are in or the nearest within 6 m (not during a mission without force)"),
    (&["fix", "repair"], "/fix: repairs your vehicle"),
    (&["clean"], "/clean: always clean vehicle on or off"),
    (&["dirty"], "/dirty: makes your vehicle filthy"),
    (&["flip"], "/flip [auto]: puts your car on its wheels; auto turns auto-flip on or off"),
    (&["heal"], "/heal: full health"),
    (&["armor", "armour"], "/armor: full armor"),
    (&["god"], "/god: god mode on or off"),
    (&["noclip", "fly"], "/noclip: noclip on or off"),
    (&["weather"], "/weather [type]: sets the weather; no type lists them"),
    (&["time", "clock"], "/time [<hh[:mm]>|+1h|-1h|+30m|freeze on|off]: shows or sets the time of day (7:30 sets 07:30), steps it, or freezes it"),
    (&["freeze"], "/freeze: freezes the time of day, or lets it run"),
    (&["size"], "/size <part> <k>: body size of one part (name or number; face_<part> for the face)"),
    (&["face"], "/face <part> <factor> (lips 1.5)"),
    (&["height"], "/height <k> | partner <k> | selected <k> | near <k> | off"),
    (&["undress"], "/undress"),
    (&["dress"], "/dress: back into your clothes"),
    (&["outfit", "outfits"], "/outfit save|load|del <name>, /outfit rename <old> <new>, /outfit list: named outfits, kept per character (quote names with spaces; one saved on another character is not put on)"),
    (&["walk"], "/walk <style>: no style lists them"),
    (&["mood"], "/mood <mood>: no mood lists them"),
    (&["event"], "/event list|stop|running [all]|scene [m [x y]]|spots|random|auto <min>|info <name>|tp <name> [force]|tpstart <name> [force]|go <name> [force]|back [force]|entries <name>|defs [name|0x hash|near [m]]|map <name>|start <name|0x hash> [which] [force]|<name> [entry, decimal or 0x hex] [force]: the game's random events"),
    (&["rob"], "/rob list|check|status|stop|keep <n>|start <program> [stack] [force]|sched off|sched every <min>|sched hour <h>|sched now|pick rotate|random|<program>|cooldown <min>|reset [program]|tp <program> [force]: robberies"),
    (&["combat"], "/combat status | on|off <aimbot|cops|trigger|oneshot|rapid|norecoil|gravity|delete|force|teleport> | bone head|chest | targets hostile|all | fov <0-4> | smooth <0-4> | aim: the combat options"),
    (&["me"], "/me <text>: an action line"),
    (&["ooc"], "/ooc <text>: an out of character line"),
    (&["report"], "/report <text>: noted in the worldsmith log"),
    (&["revive"], "/revive: back to full health"),
    (&["giveweapon", "weapons"], "/giveweapon: gives you the weapons"),
    (&["weapon"], "/weapon: gives you the weapons; /weapon attach|detach <n|hash> is the dev verb"),
    (&["spawnped", "ped"], "/spawnped <model> (names from ped-models.tsv)"),
    (&["bring"], "/bring: the selected person (or the nearest within 30 m) comes to you"),
    (&["goto"], "/goto: you go to the selected person (or the nearest within 30 m)"),
    (&["chatkey"], "/chatkey slash|t|<vk hex>: the key that opens the chat"),
    (&["sky"], "/sky: 300 m straight up with a parachute"),
    (&["skyv"], "/skyv: your vehicle 300 m up, moving forward"),
    (&["tpv"], "/tpv [x y z [heading]]: teleport with your vehicle (no numbers: the waypoint)"),
    (&["tpnear"], "/tpnear <category>: the nearest place of a map category"),
    (&["map"], "/map: the map overlay (Altify M.A.P)"),
    (&["passmission"], "/passmission confirm: passes the current mission (cannot be undone)"),
    (&["skipobj"], "/skipobj confirm: skips the current mission objective (cannot be undone)"),
    (&["unlock"], "/unlock map|skills"),
    (&["maxskills"], "/maxskills"),
    (&["nosave"], "/nosave on|off|status: on blocks game saves, off allows them, status (or nothing) shows which"),
    (&["freeroam"], "/freeroam [on|off]"),
    (&["perf"], "/perf [reset]: timings of the hooks and the worker"),
    (&["act"], "/act <name> [all] | <dance family> ..."),
    (&["group"], "/group <activity> | list"),
    (&["move"], "/move <name> [speed] | move stop | move list | move probe: a custom workout move on you (speed 0.25 to 3; list names the moves)"),
    (&["restore"], "/restore: puts every changed outfit back"),
    (&["dir"], "/dir list | ...: the Director dev commands"),
    (&["cam"], "/cam off | <angle> <distance> <z> <pitch>"),
    (&["nat"], "/nat <native hash> [args]: calls a native on your ped"),
    (&["menu"], "/menu up|down|left|right|select|back|open|close|rows | menu goto <section> [row | #id]: drives the menu as its keys do"),
    (&["heading"], "/heading <degrees>"),
    (&["playas"], "/playas <model hex> <name>"),
    (&["handling"], "/handling chain | handling dump | handling gears [set <i> <ratio> | preset close|long|stock] [dry] | handling diff save <tag> | handling diff <a> <b|now> | handling diff list | handling verify <field|Part+0xOFF|all> | handling preset list | handling preset <name> [dry] | handling preset stock | handling fields [page] | handling file save [tag] | handling file load [tag] [dry] | handling file list"),
    (&["vehicle"], "/vehicle mods ..."),
    (&["mark"], "/mark: a marker line in the log"),
    (&["pedtest"], "/pedtest <n> [female|male|any] [seed] | stop | status"),
    (&["stress"], "/stress spawn|toggle|reload [n] [seconds] | status | stop"),
    (&["objective"], "/objective: to the mission objective (as /tp objective)"),
    (&["attach"], "/attach [list|<n|hash>]: a mod on the weapon in your hand"),
    (&["detach"], "/detach <n|hash>: takes a mod off the weapon in your hand"),
    (&["loadout"], "/loadout save|load <1-3>, /loadout name <1-3> [text] (no text clears it), /loadout list"),
    (&["giveall"], "/giveall: weapons for the people around you"),
    (&["forcefield"], "/forcefield: pushes people and cars away, on or off"),
    (&["timescale"], "/timescale [1|0.8|0.6|0.4|0.2|0.1]: game speed (nothing = normal)"),
    (&["getin"], "/getin: into the nearest vehicle"),
    (&["kill"], "/kill: you die and respawn"),
    (&["airstrike"], "/airstrike: airstrike gun on or off"),
    (&["snow"], "/snow off|light|medium|heavy (0-3)"),
    (&["lightning"], "/lightning: a flash of lightning"),
    (&["windows"], "/windows: the car windows down or up"),
    (&["hop"], "/hop: the car jumps"),
    (&["spawnopt"], "/spawnopt [inside|upgraded|replace [on|off]]: vehicle spawn options (saved); nothing shows them"),
    (&["bind"], "/bind <key> <command>: the key (F1-F12, Num0-Num9, Insert, Delete, Pause...) runs the chat command; not the trainer's own keys"),
    (&["unbind"], "/unbind <key>|all: removes a key binding"),
    (&["binds"], "/binds: lists the key bindings"),
    (&["profile", "profiles"], "/profile save|load|del <name>, /profile list: settings profiles, the safe switches and sliders only (vehicle switches, speedometer, HUD, spawn options, run, swim and fly speed, field of view, key bindings)"),
    (&["panic"], "/panic: stops actions, poses, events and robberies the trainer started, racers, cruise control, a running macro and the unsaved effects at once; saved switches, god mode and body sizes stay"),
    (&["macro", "macros"], "/macro <name> = cmd1 ; cmd2 ; wait 500 ; cmd3 (wait in ms, up to 10 s a step, 60 s a macro), /macro run|show|del <name>, /macro stop, /macro list"),
    (&["speedo"], "/speedo [both|kmh|mph]: what the speedometer shows (saved)"),
    (&["pos", "position", "positions"], "/pos save|go|del <name>, /pos rename <old> <new>, /pos list: named saved positions (quote names with spaces; go takes your car along)"),
    (&["fav", "favs", "favourite", "favorite"], "/fav add [name] (the car you are in or next to; on foot: a model), /fav add model <model>, /fav spawn <n|name>, /fav del <n|name>, /fav list: favourite vehicles with their paint, parts and plate"),
    (&["lastcar"], "/lastcar: back into the vehicle you used last, wherever it is"),
    (&["ammo"], "/ammo: fills the ammo of the weapon in your hand"),
    (&["runspeed"], "/runspeed [1.1-2]: how fast Fast run makes you run (saved); nothing shows it"),
    (&["swimspeed"], "/swimspeed [1.2-2.4]: how fast Fast swim makes you swim (saved); nothing shows it"),
    (&["wanted"], "/wanted [<0-5> [hold]|off]: shows or sets the wanted level; hold keeps it there until /wanted off"),
    (&["cruise"], "/cruise [on|off|<10-250 km/h>]: holds the speed you drive at (or that speed); brake to let go"),
    (&["door"], "/door [fl|fr|rl|rr|hood|trunk|all]: opens that door of your car, or shuts it when open (nothing: the door picked in the menu)"),
    (&["seat"], "/seat [next|driver|<n>]: the next free seat, or seat n (1 driver, 2 front passenger, 3 and up the rear)"),
    (&["gears"], "/gears [list|set <i> <r>|preset close|long|stock]"),
    (&["plate"], "/plate [text]: shows or sets your car's plate"),
    (&["racers", "streetrace"], "/racers <1-4> [cruise|race|chase] [100-800] | clear"),
    (&["lua"], "/lua <code>: runs one line of Lua"),
    (&["luarun"], "/luarun <file>: runs scripts/<file>.lua"),
    (&["luastop"], "/luastop: stops the running Lua scripts"),
    (&["luaconsole"], "/luaconsole: the Lua console window"),
];

/// `/help <command>`: its usage (aliases too, with or without the slash, any case).
fn help_for(cmd: &str) -> String {
    let c = cmd.trim_start_matches('/').to_ascii_lowercase();
    match USAGE.iter().find(|(names, _)| names.contains(&c.as_str())) {
        Some((_, u)) => u.to_string(),
        None => format!("unknown command /{c} (/help)"),
    }
}

/// Lines of /help one page shows: the chat keeps LINES on screen, the last for the page line.
const HELP_PAGE_LINES: usize = LINES - 1;

/// The text after the first word, as typed.
fn after_first_word(s: &str) -> &str {
    s.trim_start().split_once(char::is_whitespace).map_or("", |(_, r)| r.trim())
}

/// `/help [n]`: page n of the command list (HELP, then the plugins' lines `extra`), wrapped as the
/// chat shows it, with a last line saying where you are. A page past the end shows the last.
fn help_page(n: usize, extra: &[String]) -> String {
    let lines: Vec<String> = HELP.iter().map(|s| s.to_string()).chain(extra.iter().cloned()).flat_map(|l| wrap(&l)).collect();
    let pages = lines.len().div_ceil(HELP_PAGE_LINES).max(1);
    let n = n.clamp(1, pages);
    let mut out: Vec<String> = lines.iter().skip((n - 1) * HELP_PAGE_LINES).take(HELP_PAGE_LINES).cloned().collect();
    let next = if n < pages { format!(", /help {} {}", n + 1, tr("for the next")) } else { String::new() };
    out.push(format!("{} {n}/{pages}{next}; /help search <{}>, /help <command>", tr("help page"), tr("word")));
    out.join("\n")
}

/// The most usage lines `/help search` shows.
const SEARCH_MAX: usize = 8;

/// `/help search <word>`: the usage lines whose command names, aliases or text hold every word
/// typed (any case).
fn help_search(q: &str) -> String {
    let words: Vec<String> = q.split_whitespace().map(|w| w.trim_start_matches('/').to_lowercase()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return "usage: /help search <word>".into();
    }
    let hits: Vec<&str> = USAGE
        .iter()
        .filter(|(names, text)| {
            let hay = format!("{} {}", names.join(" "), text).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(_, text)| *text)
        .collect();
    if hits.is_empty() {
        return format!("{} \"{}\" (/help)", tr("no command matches"), words.join(" "));
    }
    let mut out = vec![format!("{} {}:", hits.len(), tr("commands match"))];
    out.extend(hits.iter().take(SEARCH_MAX).map(|s| s.to_string()));
    if hits.len() > SEARCH_MAX {
        out.push(format!("... {} {}", hits.len() - SEARCH_MAX, tr("more: add a word to narrow it")));
    }
    out.join("\n")
}

/// trainerx time scale step nearest to x (0 = 1.0x, then 0.8 .. 0.1).
fn time_scale_step(x: f32) -> usize {
    const S: [f32; 6] = [1.0, 0.8, 0.6, 0.4, 0.2, 0.1];
    (0..S.len()).min_by(|&a, &b| (S[a] - x).abs().total_cmp(&(S[b] - x).abs())).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// settings

pub fn to_settings() -> String {
    format!("chat_key={:x}\n", KEY.load(Ordering::Relaxed))
}

pub fn from_settings(v: Option<&str>) {
    if let Some(k) = v.and_then(|v| u16::from_str_radix(v.trim(), 16).ok()).filter(|v| (0x30..=0xfe).contains(v)) {
        KEY.store(k, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------------------------
// drawing (menu.rs's overlay window, bottom left)

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The box as premultiplied BGRA pixels: (width, height, pixels).
/// The overlay asks every 50 ms; the text changes far less often: the last picture is kept and
/// returned while the text and the height are the same.
pub fn render(client_h: i32) -> Option<(i32, i32, Vec<u32>)> {
    static FRAME: std::sync::Mutex<Option<(String, (i32, i32, Vec<u32>))>> = std::sync::Mutex::new(None);
    let key = render_key(client_h)?;
    if let Some((k, f)) = FRAME.lock().unwrap().as_ref()
        && *k == key
    {
        return Some(f.clone());
    }
    let out = paint(client_h);
    *FRAME.lock().unwrap() = out.clone().map(|f| (key, f));
    out
}

fn render_key(client_h: i32) -> Option<String> {
    let lines = shown();
    (!lines.is_empty()).then(|| format!("{lines:?}{}{client_h}", chat().open))
}

fn paint(client_h: i32) -> Option<(i32, i32, Vec<u32>)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::*;
    let lines = shown();
    if lines.is_empty() {
        return None;
    }
    let open = chat().open;
    let k = (client_h as f32 / 1080.0).clamp(0.7, 2.5);
    let (w, line_h, pad) = ((760.0 * k) as i32, (24.0 * k) as i32, (8.0 * k) as i32);
    let h = pad * 2 + line_h * lines.len() as i32;
    let mut cover = vec![0u32; (w * h) as usize];
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            return None;
        }
        let old = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ff_ffff);
        let font = CreateFontW(-((17.0 * k) as i32), 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY as u32, 0, wide("Consolas").as_ptr());
        let old_font = SelectObject(dc, font);
        for (n, l) in lines.iter().enumerate() {
            let t = wide(l);
            let mut r = RECT { left: pad, top: pad + line_h * n as i32, right: w - pad, bottom: pad + line_h * (n as i32 + 1) };
            DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        }
        GdiFlush();
        let n = cover.len();
        cover.copy_from_slice(std::slice::from_raw_parts(bits as *const u32, n));
        // deselect before deleting (see hud.rs: a selected font is not freed)
        SelectObject(dc, old_font);
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    let input_top = if open { pad + line_h * (lines.len() as i32 - 1) } else { i32::MAX };
    let px = cover
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let t = (c >> 8 & 0xff) as f32 / 255.0;
            let y = i as i32 / w;
            // the input line sits on a darker band
            let a = if y >= input_top { 0.78 } else { 0.5 } + 0.22 * t;
            let v = (255.0 * t) as u32;
            let a8 = (a.min(1.0) * 255.0) as u32;
            a8 << 24 | v << 16 | v << 8 | v
        })
        .collect();
    Some((w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that set the chat key (a global) run one at a time.
    static KEY_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn key_lock() -> std::sync::MutexGuard<'static, ()> {
        KEY_TESTS.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[test]
    fn fuzzy_matching() {
        let n = ["dance_club", "dance", "wave", "sit_ground", "pushups", "Vice City airport", "Vice Beach"];
        assert_eq!(best_match(&n, "dance"), Some(1), "exact wins");
        assert_eq!(best_match(&n, "DANCE_CLUB"), Some(0));
        assert_eq!(best_match(&n, "sit"), Some(3), "prefix");
        assert_eq!(best_match(&n, "ground"), Some(3), "contains");
        assert_eq!(best_match(&n, "airport"), Some(5));
        assert_eq!(best_match(&n, "vcbeach"), Some(6), "letters in order");
        assert_eq!(best_match(&n, "wabe"), Some(2), "near miss");
        assert_eq!(best_match(&n, "zzzz"), None);
        assert_eq!(best_match(&n, ""), None);
        assert_eq!(best_match(&crate::teleports::PLACES, "strip"), crate::teleports::PLACES.iter().position(|p| *p == "Strip club"));
    }

    #[test]
    fn undoable_story_commands_ask_first_and_dv_checks_for_a_mission() {
        // run() needs the game, so the arms are checked in the source: the confirmed arm comes
        // before the one that only answers
        let src = include_str!("chat.rs");
        for c in ["passmission", "skipobj"] {
            let yes = src.find(&format!("(\"{c}\", [\"confirm\"]) =>")).unwrap_or_else(|| panic!("{c}"));
            let ask = src.find(&format!("(\"{c}\", _) =>")).unwrap_or_else(|| panic!("{c}"));
            assert!(yes < ask, "{c}");
            assert!(help_for(c).contains("confirm"));
        }
        assert!(src.contains("mission_guard(\"/dv\", !args.is_empty())"));
    }

    #[test]
    fn every_confirm_command_is_kept_out_of_macros() {
        // a command arm that waits for the word confirm must be listed in CONFIRM_VERBS
        let src = include_str!("chat.rs");
        let tag = concat!(", [", "\"confirm\"", "]) =>");
        let mut n = 0;
        for (i, _) in src.match_indices(tag) {
            let start = src[..i].rfind("(\"").unwrap() + 2;
            let verb = &src[start..i - 1];
            assert!(CONFIRM_VERBS.contains(&verb), "{verb} needs confirm but is not in CONFIRM_VERBS");
            n += 1;
        }
        assert_eq!(n, CONFIRM_VERBS.len());
    }

    #[test]
    fn help_comes_in_pages() {
        let one = help_page(1, &[]);
        let lines: Vec<&str> = one.lines().collect();
        assert!(lines.len() <= LINES, "a page fits the chat: {}", lines.len());
        assert!(lines.last().is_some_and(|l| l.starts_with("help page 1/") && l.contains("/help 2")));
        let all: usize = HELP.iter().map(|l| wrap(l).len()).sum();
        let pages = all.div_ceil(HELP_PAGE_LINES);
        let last = help_page(pages, &["plugin line".into()]);
        assert!(last.contains("plugin line") || help_page(pages + 1, &["plugin line".into()]).contains("plugin line"), "the plugins' lines come last");
        assert_eq!(help_page(999, &[]), help_page(pages, &[]), "past the end: the last page");
        assert_eq!(help_page(0, &[]), one);
        // every HELP line is on some page
        let shown: String = (1..=pages).map(|n| help_page(n, &[])).collect::<Vec<_>>().join("\n");
        for l in HELP {
            for w in wrap(l) {
                assert!(shown.contains(&w), "{w}");
            }
        }
        assert_eq!(after_first_word("search  car spawn "), "car spawn");
    }

    #[test]
    fn help_search_finds_names_aliases_and_text() {
        let r = help_search("cruise");
        assert!(r.contains("commands match") && r.contains("/cruise ["), "{r}");
        assert!(help_search("armour").contains("/armor"), "an alias");
        assert!(help_search("/TELEPORT").contains("/tp ["), "slash and case ignored");
        let r = help_search("vehicle spawn");
        assert!(r.lines().skip(1).all(|l| { let l = l.to_lowercase(); l.contains("vehicle") && l.contains("spawn") || l.starts_with("...") }), "{r}");
        assert!(help_search("zzzzqq").starts_with("no command matches"));
        assert!(help_search("").starts_with("usage"));
        let many = help_search("the");
        assert!(many.lines().count() <= SEARCH_MAX + 2 && many.contains("more: add a word"), "{many}");
    }

    #[test]
    fn every_command_and_alias_is_in_the_user_docs() {
        let doc = include_str!("../../docs/CHAT-COMMANDS.md");
        // the first column of each table row: the command, then its aliases in the second
        let rows: Vec<&str> = doc.lines().filter(|l| l.starts_with("| `/")).collect();
        let listed = |n: &str| {
            let tag = format!("`/{n}`");
            rows.iter().any(|r| r.split('|').nth(1).is_some_and(|c| c.trim() == tag) || r.split('|').nth(2).is_some_and(|c| c.split(',').any(|a| a.trim() == tag)))
        };
        for c in COMMANDS {
            assert!(listed(c), "/{c} is missing from docs/CHAT-COMMANDS.md");
        }
        for (names, _) in USAGE {
            for n in *names {
                assert!(listed(n), "/{n} (in /help) is missing from docs/CHAT-COMMANDS.md");
            }
        }
    }

    #[test]
    fn help_shows_usage_for_every_command_and_alias() {
        for c in COMMANDS {
            let u = help_for(c);
            assert!(!u.starts_with("unknown"), "/help {c} has no usage");
        }
        for a in ["teleport", "spawn", "veh", "delveh", "repair", "armour", "fly", "weapons", "weapon", "ped", "streetrace", "emote", "?", "commands"] {
            assert!(!help_for(a).starts_with("unknown"), "/help {a} has no usage");
        }
        assert_eq!(help_for("/TP"), help_for("tp"), "slash and case ignored");
        assert_eq!(help_for("teleport"), help_for("tp"), "an alias shows its command");
        assert!(help_for("snow").contains("light"));
        assert_eq!(help_for("zzz"), "unknown command /zzz (/help)");
        let mut seen = std::collections::HashSet::new();
        for (names, _) in USAGE {
            for n in *names {
                assert!(seen.insert(*n), "{n} has two usage lines");
            }
        }
    }

    #[test]
    fn every_command_is_on_a_help_page() {
        let all: usize = HELP.iter().map(|l| wrap(l).len()).sum();
        let shown: String = (1..=all.div_ceil(HELP_PAGE_LINES)).map(|n| help_page(n, &[])).collect::<Vec<_>>().join("\n");
        let on_page = |c: &str| {
            let tag = format!("/{c}");
            shown.match_indices(&tag).any(|(i, _)| !shown[i + tag.len()..].starts_with(|ch: char| ch.is_ascii_lowercase()))
        };
        for c in COMMANDS {
            assert!(on_page(c), "/{c} is on no /help page");
        }
        // this week's commands, named so a later edit of COMMANDS cannot drop one quietly
        for c in ["seat", "door", "cruise", "wanted", "ammo", "lastcar", "speedo", "bind", "unbind", "binds", "spawnopt", "runspeed", "swimspeed", "time", "pos", "fav", "macro", "panic", "outfit", "profile"] {
            assert!(COMMANDS.contains(&c) && on_page(c) && !help_for(c).starts_with("unknown"), "/{c}");
        }
    }

    #[test]
    fn dev_command_usage_is_the_parsers_own() {
        // /help for the dev commands shows what their parsers take, word for word
        for (cmd, parser) in [
            ("move", crate::moves::USAGE),
            ("menu", crate::menu::DEV_USAGE),
            ("handling", crate::handling_vi::USAGE),
            ("handling", crate::handling_lab::USAGE),
            ("handling", crate::handling_file::USAGE),
            ("pedtest", crate::pedtest::USAGE),
            ("stress", crate::stress::USAGE),
            ("combat", crate::combat::USAGE),
            ("event", crate::randevents::USAGE),
            ("rob", crate::robbery::USAGE),
        ] {
            let u = help_for(cmd);
            assert!(u.starts_with(&format!("/{parser}")) || u.contains(&format!(" | {parser}")), "/help {cmd}: {u} does not hold {parser}");
        }
        for cmd in ["move", "menu", "handling", "pedtest", "stress", "objective", "combat", "event", "rob"] {
            let u = help_for(cmd);
            assert!(!u.contains("...") && !u.contains("dev commands"), "/help {cmd} is still a placeholder: {u}");
        }
        // /objective has no parser of its own: it is the To mission objective row
        let src = include_str!("chat.rs");
        assert!(src.contains(concat!("(\"objective\", []) => row(g, \"To mission", " objective\"),")));
    }

    #[test]
    fn arguments_split_on_any_spaces_and_quotes() {
        assert_eq!(split_args("  strip   club "), ["strip", "club"]);
        assert_eq!(split_args(r#""strip club" 2"#), ["strip club", "2"]);
        assert_eq!(split_args(r#"a "" b"#), ["a", "", "b"]);
        assert_eq!(split_args(r#""open quote"#), ["open quote"]);
        assert!(split_args("").is_empty());
        assert_eq!(split_args("-100 -200.5 30"), ["-100", "-200.5", "30"], "negative numbers stay numbers");
        assert_eq!(unquote(r#""Grotti Cheetah""#), "Grotti Cheetah");
        assert_eq!(unquote(r#""a" "b""#), r#""a" "b""#, "two quoted parts are left alone");
        assert_eq!(unquote("plain"), "plain");
        assert_eq!(unquote("\""), "\"");
    }

    #[test]
    fn quoted_and_negative_points_still_teleport() {
        let w = split_args(r#""-100, 200, 30""#);
        let a: Vec<&str> = w.iter().map(String::as_str).collect();
        assert_eq!(tp_target(&a), Tp::Coords([-100.0, 200.0, 30.0]));
        let w = split_args(r#""strip club""#);
        let a: Vec<&str> = w.iter().map(String::as_str).collect();
        assert!(matches!(tp_target(&a), Tp::Place(_)));
    }

    #[test]
    fn time_scale_needs_a_positive_speed() {
        assert_eq!(time_scale_arg("0.5x"), Some(0.5));
        assert_eq!(time_scale_arg("1"), Some(1.0));
        for bad in ["-1", "0", "nan", "inf", "-0.2x", "fast", ""] {
            assert_eq!(time_scale_arg(bad), None, "{bad}");
        }
        assert_eq!(time_scale_step(0.1), 5);
        assert_eq!(time_scale_step(5.0), 0);
    }

    #[test]
    fn snow_levels_by_name_or_number() {
        assert_eq!(snow_level(&[]), Some(0));
        assert_eq!(snow_level(&["heavy"]), Some(3));
        assert_eq!(snow_level(&["2"]), Some(2));
        assert_eq!(snow_level(&["-1"]), None);
        assert_eq!(snow_level(&["heavy", "now"]), None);
        // run() lowers the words first: `/snow Heavy` was refused
        let low: Vec<String> = split_args("Heavy").iter().map(|w| w.to_lowercase()).collect();
        assert_eq!(snow_level(&[low[0].as_str()]), Some(3));
    }

    #[test]
    fn loadout_name_keeps_case_and_drops_quotes() {
        assert_eq!(loadout_name("name 2 Night Run"), "Night Run");
        assert_eq!(loadout_name("name  2   \"Boat day\" "), "Boat day");
        assert_eq!(loadout_name("name 2"), "", "no text clears the name");
    }

    #[test]
    fn loadout_slots_are_one_to_three() {
        assert_eq!(loadout_slot("1"), Some(0));
        assert_eq!(loadout_slot("3"), Some(2));
        assert_eq!(loadout_slot("0"), None, "was slot 1");
        assert_eq!(loadout_slot("4"), None, "was slot 1");
        assert_eq!(loadout_slot("x"), None);
        assert_eq!(loadout_slot("-1"), None);
    }

    #[test]
    fn tp_reads_points_however_they_are_typed() {
        assert_eq!(tp_target(&[]), Tp::Waypoint);
        assert_eq!(tp_target(&["wp"]), Tp::Waypoint);
        assert_eq!(tp_target(&["mission"]), Tp::Objective);
        assert_eq!(tp_target(&["100", "-200.5", "30"]), Tp::Coords([100.0, -200.5, 30.0]));
        assert_eq!(tp_target(&["100,-200.5,30"]), Tp::Coords([100.0, -200.5, 30.0]), "one word with commas");
        assert_eq!(tp_target(&["100,", "-200.5,", "30"]), Tp::Coords([100.0, -200.5, 30.0]));
        assert_eq!(tp_target(&["100,-200.5", "30"]), Tp::Coords([100.0, -200.5, 30.0]));
        assert_eq!(tp_target(&["strip", "club"]), Tp::Place(crate::teleports::PLACES.iter().position(|p| *p == "Strip club").unwrap()));
        assert!(matches!(tp_target(&["1,2"]), Tp::Unknown(_)));
        assert!(matches!(tp_target(&["zzzzzz"]), Tp::Unknown(c) if c.len() == 3));
        // a typo no longer teleports: letters in order or a near miss used to pick a place
        assert!(matches!(tp_target(&["strp", "clb"]), Tp::Unknown(_)));
        assert!(matches!(tp_target(&["stirp"]), Tp::Unknown(c) if c.contains(&crate::teleports::PLACES.iter().position(|p| *p == "Strip club").unwrap())));
        assert!(matches!(tp_target(&["safehouse"]), Tp::Unknown(c) if c.len() == 3), "three safehouses: ask which");
        assert_eq!(tp_target(&["airport"]), Tp::Place(crate::teleports::PLACES.iter().position(|p| *p == "Vice City airport").unwrap()));
    }

    #[test]
    fn keys_type_characters() {
        assert_eq!(char_of(0x41, false), Some('a'));
        assert_eq!(char_of(0x41, true), Some('A'));
        assert_eq!(char_of(0x31, true), Some('!'));
        assert_eq!(char_of(0xbf, false), Some('/'));
        assert_eq!(char_of(0xbd, true), Some('_'));
        assert_eq!(char_of(0x20, false), Some(' '));
        assert_eq!(char_of(0x6d, false), Some('-'));
        assert_eq!(char_of(0x70, false), None, "F1 types nothing");
    }

    #[test]
    fn tab_completes() {
        assert_eq!(complete("/wea"), ("/weather ".to_string(), None));
        let (b, hint) = complete("/g");
        assert!(b.starts_with("/g") && hint.is_some_and(|h| h.contains("god") && h.contains("goto")));
        assert_eq!(complete("/emote dan").0, "/emote dan", "arguments are left alone");
        assert_eq!(complete("/zzz").0, "/zzz");
        let (b, _) = complete("/giv");
        assert_eq!(b, "/give", "common prefix of givecar and giveweapon");
    }

    #[test]
    fn every_command_in_help_completes() {
        // the story commands were in /help but Tab did not know them
        let mut n = 0;
        for line in HELP {
            for (i, _) in line.match_indices('/') {
                if line[..i].chars().next_back().is_some_and(|c| !matches!(c, ' ' | '(')) {
                    continue;
                }
                let name: String = line[i + 1..].chars().take_while(char::is_ascii_lowercase).collect();
                if name.is_empty() {
                    continue;
                }
                assert!(COMMANDS.contains(&name.as_str()), "/{name} is in /help but not in COMMANDS");
                n += 1;
            }
        }
        assert!(n > 70, "{n}");
        assert_eq!(complete("/passm").0, "/passmission ");
        assert_eq!(complete("/freer").0, "/freeroam ");
    }

    #[test]
    fn wraps_long_output() {
        let long = vec!["word"; 60].join(" ");
        let w = wrap(&long);
        assert!(w.len() > 1 && w.iter().all(|l| l.chars().count() <= WRAP));
        assert_eq!(wrap(""), vec![String::new()]);
    }

    #[test]
    fn rows_and_toggles_exist() {
        for l in ["Fix vehicle", "Make vehicle filthy", "Flip upright", "Heal", "Armor", "Invincible (god mode)", "Give weapons", "To mission objective"] {
            assert!(crate::menu::root_id(l).is_some(), "{l}");
        }
        for t in ["Always clean vehicle", "Noclip", "Freeze time of day"] {
            assert!(crate::toggles::NAMES.contains(&t), "{t}");
        }
        for c in COMMANDS {
            assert_eq!(COMMANDS.iter().filter(|x| **x == c).count(), 1, "{c} listed twice");
        }
    }

    #[test]
    fn chat_key_setting() {
        let _key = key_lock();
        assert_eq!(set_key("t"), "chat opens with T");
        assert_eq!(to_settings(), "chat_key=54\n");
        assert_eq!(set_key("Slash"), "chat opens with /");
        assert_eq!(set_key("T"), "chat opens with T", "typed with Shift");
        assert_eq!(set_key("0X54"), "chat opens with T");
        assert!(set_key("zz").starts_with("chat key: T"), "junk changes nothing");
        from_settings(Some("bf"));
        assert_eq!(KEY.load(Ordering::Relaxed), SLASH);
        from_settings(Some("5"));
        assert_eq!(KEY.load(Ordering::Relaxed), SLASH, "out of range ignored");
    }

    #[test]
    fn passes_stay_out_of_the_log() {
        for l in ["/host", "/host tall quiet river", "host secret words", "chat /join abc def 127.0.0.1", "/JOIN x"] {
            let (line, _) = loggable(l, "joining...");
            assert!(!line.contains("tall") && !line.contains("secret") && !line.contains("abc") && !line.contains(" x"), "{l}: {line}");
        }
        let refusal = "/host <pass>: that pass is too common";
        assert_eq!(loggable("/host 12345678", refusal).1, refusal, "a refusal is kept");
        assert!(!loggable("/host", "opening your world with the pass tall quiet river").1.contains("river"));
        assert!(!loggable("/host quietriver", "joined quietriver").1.contains("quietriver"));
        assert_eq!(loggable("/players", "1 player"),("/players".to_string(), "1 player".to_string()));
        assert_eq!(loggable("racers status", "none").0, "racers status");
    }

    #[test]
    fn history_and_editing() {
        let _key = key_lock();
        // the hook only sees keys while the game has focus: drive on_key directly
        let type_line = |s: &str| {
            for ch in s.chars() {
                let vk = match ch {
                    'a'..='z' => ch.to_ascii_uppercase() as u16,
                    ' ' => 0x20,
                    _ => unreachable!(),
                };
                assert!(on_key(vk, true, false));
            }
        };
        KEY.store(SLASH, Ordering::Relaxed);
        assert!(!on_key(0x41, true, false), "closed: keys pass");
        assert!(on_key(SLASH, true, false), "opens");
        type_line("heal");
        assert!(on_key(0x08, true, false));
        type_line("l");
        assert!(!on_key(0x41, false, false), "key ups pass");
        assert!(on_key(0x0d, true, false));
        assert!(!chat().open);
        assert_eq!(chat().pending.pop_front().as_deref(), Some("/heal"));
        assert!(on_key(SLASH, true, false));
        assert!(on_key(0x26, true, false));
        assert_eq!(chat().buf, "/heal", "Up recalls");
        assert!(on_key(0x1b, true, false));
        assert!(!chat().open && chat().pending.is_empty(), "Esc cancels");
    }
}
