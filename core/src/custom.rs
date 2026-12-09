// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::mem::read;
use crate::scriptthread::native;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const MODIFY_VEHICLE_TOP_SPEED: u64 = 0x8B35_3295_CA52_6C73;
const SET_VEHICLE_CHEAT_POWER_INCREASE: u64 = 0xAD41_E5E7_3182_066B;
const GET_VEHICLE_ESTIMATED_MAX_SPEED: u64 = 0x6EAD_60F4_01AD_0CBB;
const ADD_VEHICLE_CUSTOM_ITEM: u64 = 0xF8D9_720A_B963_3C40;
const REMOVE_VEHICLE_CUSTOM_ITEM: u64 = 0xBAF4_5734_DD93_7C4E;
const SET_VEHICLE_NEON_SIDES: u64 = 0x10BB_3CFC_3250_A9D5;
const DAMAGE_COMPONENT: u64 = 0x04db_7a10;
const TOP_PCT: u64 = 0x460;
const POWER_COMPONENT: u64 = 0x04ec_2d10;
const POWER: u64 = 0xb8;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    Respray,
    Liveries,
    Decals,
    Underglow,
    Plates,
    Bodywork,
    Performance,
    Wheels,
    Interior,
    Hidden,
}

impl Group {
    fn of(word: &str) -> Group {
        match word {
            "respray" => Group::Respray,
            "liveries" => Group::Liveries,
            "decals" => Group::Decals,
            "underglow" => Group::Underglow,
            "plates" => Group::Plates,
            "performance" => Group::Performance,
            "wheels" => Group::Wheels,
            "interior" => Group::Interior,
            "hidden" => Group::Hidden,
            _ => Group::Bodywork,
        }
    }
}

struct Table {
    slots: Vec<(u32, Group, String)>,
    parts: Vec<(u32, u32, f32)>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| parse(&crate::props::data_text("vehicle-slots.tsv").unwrap_or_default()))
}

fn parse(text: &str) -> Table {
    let mut t = Table { slots: Vec::new(), parts: Vec::new() };
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = l.split('\t').collect();
        match c.as_slice() {
            ["slot", h, g, label, ..] => {
                if let Some(h) = hex(h) {
                    t.slots.push((h, Group::of(g), label.to_string()));
                }
            }
            ["part", s, i, lv, ..] => {
                if let (Some(s), Some(i), Ok(lv)) = (hex(s), hex(i), lv.parse()) {
                    t.parts.push((s, i, lv));
                }
            }
            _ => {}
        }
    }
    t
}

fn group_of(slot: u32) -> Group {
    table().slots.iter().find(|s| s.0 == slot).map_or(Group::Bodywork, |s| s.1)
}

fn slot_name(slot: u32) -> String {
    table().slots.iter().find(|s| s.0 == slot).map_or_else(|| tr("Unnamed slot {h}").replacen("{h}", &format!("{slot:08x}"), 1), |s| s.2.clone())
}

fn catalog(g: &Game) -> &'static HashMap<u32, Vec<u32>> {
    static C: OnceLock<HashMap<u32, Vec<u32>>> = OnceLock::new();
    C.get_or_init(|| {
        let mut m: HashMap<u32, Vec<u32>> = HashMap::new();
        for (&it, &sl) in crate::spawn::item_slots(g) {
            m.entry(sl).or_default().push(it);
        }
        m.values_mut().for_each(|v| v.sort_unstable());
        m
    })
}

const MAX_SLOTS: [u32; 4] = [0x1324_c9da, 0x03bc_4fb4, 0xda2a_a669, 0xcf23_7743];
const MOST_PARTS: usize = 300;

#[derive(Clone)]
struct Noted {
    veh: u64,
    items: Vec<(u32, u32)>,
    nums: [Option<f32>; 2],
}

#[derive(Default)]
struct State {
    game: Option<Game>,
    veh: u64,
    model: u64,
    items: Vec<(u32, u32)>,
    slot: u32,
    offered: Vec<u32>,
    estimate: Option<f32>,
    noted: Vec<Noted>,
    neon: Vec<u64>,
    presets: Vec<(u64, Vec<(u32, u32)>, Vec<(usize, f32)>)>,
}

static S: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(S.lock().unwrap().get_or_insert_with(State::default))
}

fn my_car(g: &Game) -> Option<u64> {
    crate::toggles::in_vehicle().then(|| crate::spawn::nearest_vehicle(g, 3.0)).flatten()
}

fn refresh(g: &Game) {
    let veh = my_car(g).unwrap_or(0);
    let model = if veh != 0 { crate::spawn::vehicle_model_hash(veh).unwrap_or(0) } else { 0 };
    let items = if veh != 0 { crate::spawn::installed(g, veh) } else { Vec::new() };
    let estimate = if veh != 0 { estimate(g, veh) } else { None };
    with(|s| {
        s.game = Some(*g);
        (s.veh, s.model, s.items, s.estimate) = (veh, model, items, estimate);
    });
}

fn estimate(g: &Game, veh: u64) -> Option<f32> {
    let base = g.base;
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        native(GET_VEHICLE_ESTIMATED_MAX_SPEED, &h).map(|r| f32::from_bits(r[0] as u32) * 3.6)
    })
    .flatten()
    .filter(|v| v.is_finite() && *v > 0.0)
}

fn offered(g: &Game, s: &State, slot: u32) -> Vec<u32> {
    let mut v: Vec<u32> = crate::spawn::appearance(g).get(&s.model).into_iter().flatten().filter(|x| x.1 == slot).map(|x| x.0).collect();
    v.extend(s.items.iter().filter(|x| x.1 == slot).map(|x| x.0));
    if matches!(group_of(slot), Group::Performance | Group::Wheels) {
        let named: Vec<u32> = table().parts.iter().filter(|p| p.0 == slot).map(|p| p.1).collect();
        v.extend(catalog(g).get(&slot).into_iter().flatten().copied().filter(|i| named.is_empty() || named.contains(i)));
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|&i| i != 0 && seen.insert(i));
    let level = |i: u32| table().parts.iter().find(|p| p.0 == slot && p.1 == i).map(|p| p.2);
    v.sort_by(|a, b| match (level(*a), level(*b)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => std::cmp::Ordering::Equal,
    });
    v.truncate(MOST_PARTS);
    v
}

fn slots_in(g: &Game, s: &State, group: Group) -> Vec<(u32, usize)> {
    let model: Vec<u32> = crate::spawn::appearance(g).get(&s.model).into_iter().flatten().map(|x| x.1).chain(s.items.iter().map(|x| x.1)).collect();
    let mut out: Vec<(u32, usize)> = Vec::new();
    let mut add = |slot: u32, least: usize| {
        if slot != 0 && !crate::spawn::NO_RANDOM_SLOTS.contains(&slot) && !out.iter().any(|x| x.0 == slot) {
            let n = offered(g, s, slot).len();
            if n >= least {
                out.push((slot, n));
            }
        }
    };
    for &(slot, gr, _) in &table().slots {
        if gr == group && (model.contains(&slot) || matches!(gr, Group::Performance | Group::Wheels)) {
            add(slot, 1);
        }
    }
    if group == Group::Bodywork {
        for &slot in &model {
            if !table().slots.iter().any(|t| t.0 == slot) {
                add(slot, 2);
            }
        }
    }
    out
}

fn current(s: &State, slot: u32) -> Option<u32> {
    s.items.iter().find(|x| x.1 == slot).map(|x| x.0)
}

fn note(s: &mut State) {
    if s.veh == 0 || s.noted.iter().any(|n| n.veh == s.veh) {
        return;
    }
    let nums = [tune_now(s, 0), tune_now(s, 1)];
    s.noted.push(Noted { veh: s.veh, items: s.items.clone(), nums });
    if s.noted.len() > 16 {
        s.noted.remove(0);
    }
}

fn noted<'a>(s: &'a State) -> Option<&'a Noted> {
    s.noted.iter().find(|n| n.veh == s.veh)
}

pub const PAGE: usize = 400;
const PRO: usize = 401;
const COSMETICS: usize = 402;
const BODYWORK: usize = 403;
const PERFORMANCE: usize = 404;
const WHEELS: usize = 405;
const INTERIOR: usize = 406;
const RESPRAY: usize = 407;
const LIVERIES: usize = 408;
const DECALS: usize = 409;
const UNDERGLOW: usize = 410;
const PLATES: usize = 411;
const TUNING: usize = 412;
const PRESETS: usize = 413;
const SLOT: usize = 414;
pub const LAST: usize = 449;

fn page_group(tag: usize) -> Option<(Group, &'static str)> {
    Some(match tag {
        BODYWORK => (Group::Bodywork, "Bodywork"),
        PERFORMANCE => (Group::Performance, "Performance"),
        WHEELS => (Group::Wheels, "Wheels"),
        INTERIOR => (Group::Interior, "Interior"),
        RESPRAY => (Group::Respray, "Respray"),
        LIVERIES => (Group::Liveries, "Liveries"),
        DECALS => (Group::Decals, "Decals"),
        UNDERGLOW => (Group::Underglow, "Underglow"),
        PLATES => (Group::Plates, "Plates"),
        _ => return None,
    })
}

fn group_page(g: Group) -> usize {
    [BODYWORK, PERFORMANCE, WHEELS, INTERIOR, RESPRAY, LIVERIES, DECALS, UNDERGLOW, PLATES]
        .into_iter()
        .find(|&t| page_group(t).is_some_and(|p| p.0 == g))
        .unwrap_or(BODYWORK)
}

pub const NUM: u64 = 1 << 32;
const NONE: u64 = 2 << 32;
const SECTION: u64 = 3 << 32;
const SLOT_ROW: u64 = 4 << 32;
const STOCK: u64 = 5 << 32;
const PART: u64 = 6 << 32;
const MAX_PERF: u64 = 7 << 32;
const STOCK_PERF: u64 = 8 << 32;
const RESET: u64 = 9 << 32;
const SAVE: u64 = 10 << 32;
const LOAD: u64 = 11 << 32;
const DELETE: u64 = 12 << 32;
const NEON: u64 = 13 << 32;
const ACTION: u64 = 14 << 32;
const ESTIMATE: u64 = 15 << 32;

fn kind(id: u64) -> u64 {
    id & !0xffff_ffff
}
fn low(id: u64) -> u32 {
    id as u32
}

pub fn rows(g: &Game, tag: usize) -> Vec<(u64, String)> {
    refresh(g);
    let mut s = S.lock().unwrap();
    let s = s.get_or_insert_with(State::default);
    if s.veh == 0 {
        return vec![(NONE, tr("Sit in a vehicle first").into())];
    }
    let one = |id: u64| (id, String::new());
    let sections = |s: &State, tags: &[usize]| -> Vec<(u64, String)> { tags.iter().map(|&t| (SECTION | t as u64, page_group(t).map_or(0, |p| slots_in(g, s, p.0).len()).to_string())).collect() };
    let v: Vec<(u64, String)> = match tag {
        PAGE => {
            let mut v = vec![one(SECTION | PRO as u64)];
            v.extend(sections(s, &[COSMETICS]));
            v.extend(sections(s, &[BODYWORK, PERFORMANCE, WHEELS, INTERIOR]));
            v.extend([one(SECTION | TUNING as u64), one(SECTION | PRESETS as u64), one(RESET)]);
            v
        }
        PRO => [MAX_PERF, STOCK_PERF, ACTION | 33, ACTION | 19].map(one).to_vec(),
        COSMETICS => sections(s, &[RESPRAY, LIVERIES, DECALS, UNDERGLOW, PLATES]),
        TUNING => vec![one(ESTIMATE), one(NUM | crate::values::TUNING as u64), one(NUM | crate::values::TUNING as u64 + 1)],
        PRESETS => [SAVE, LOAD, DELETE].map(one).to_vec(),
        SLOT => {
            s.offered = offered(g, s, s.slot);
            std::iter::once(one(STOCK)).chain((0..s.offered.len()).map(|k| one(PART | k as u64))).collect()
        }
        t => {
            let Some((group, _)) = page_group(t) else { return Vec::new() };
            let mut v: Vec<(u64, String)> = match group {
                Group::Respray => vec![one(ACTION | 14), one(ACTION | 15)],
                Group::Underglow => vec![one(NEON)],
                _ => Vec::new(),
            };
            v.extend(slots_in(g, s, group).into_iter().map(|(slot, n)| (SLOT_ROW | u64::from(slot), n.to_string())));
            if v.is_empty() {
                v.push((NONE, tr("Nothing for this vehicle").into()));
            }
            v
        }
    };
    v
}

pub fn back(tag: usize) -> Option<usize> {
    match tag {
        RESPRAY..=PLATES => Some(COSMETICS),
        SLOT => Some(group_page(with(|s| group_of(s.slot)))),
        t if t > PAGE && t <= LAST => Some(PAGE),
        _ => None,
    }
}

pub fn title(tag: usize) -> String {
    let name = match tag {
        PRO => tr("Pro builds"),
        COSMETICS => tr("Cosmetics"),
        TUNING => tr("Performance tuning"),
        PRESETS => tr("Presets"),
        SLOT => return format!("{}  /  {}", tr("Customise"), with(|s| slot_name(s.slot))),
        t => match page_group(t) {
            Some((_, n)) => tr(n),
            None => return tr("Customise").into(),
        },
    };
    format!("{}  /  {name}", tr("Customise"))
}

fn part_label(s: &State, k: usize) -> String {
    let (slot, item) = (s.slot, s.offered[k]);
    let name = |i: u32| -> String {
        let mut levels: Vec<f32> = table().parts.iter().filter(|p| p.0 == slot).map(|p| p.2).collect();
        levels.sort_by(f32::total_cmp);
        levels.dedup();
        match table().parts.iter().find(|p| p.0 == slot && p.1 == i) {
            Some(p) => tr("Level {n}").replacen("{n}", &(levels.iter().position(|&l| l == p.2).unwrap_or(0) + 1).to_string(), 1),
            None => tr("Option {n}").replacen("{n}", &(s.offered.iter().position(|&x| x == i).unwrap_or(0) + 1).to_string(), 1),
        }
    };
    let me = name(item);
    let same = s.offered[..k].iter().filter(|&&i| name(i) == me).count();
    if same > 0 { format!("{me} ({})", same + 1) } else { me }
}

pub fn label(id: u64, text: &str) -> String {
    let on = |b: bool| if b { ": on" } else { "" };
    with(|s| match kind(id) {
        NONE => text.to_string(),
        SECTION => {
            let t = low(id) as usize;
            let name = match t {
                PRO => tr("Pro builds"),
                COSMETICS => tr("Cosmetics"),
                TUNING => tr("Performance tuning"),
                PRESETS => tr("Presets"),
                t => page_group(t).map_or("", |p| tr(p.1)),
            };
            if text.is_empty() || text == "0" || t == COSMETICS { format!("{name}  \u{25b8}") } else { format!("{name}  \u{25b8}  ({text})") }
        }
        SLOT_ROW => format!("{}  \u{25b8}  ({text})", slot_name(low(id))),
        STOCK => {
            let stock = noted(s).map(|n| n.items.iter().find(|x| x.1 == s.slot).map(|x| x.0));
            format!("{}{}", tr("Stock"), on(stock.is_none_or(|st| st == current(s, s.slot))))
        }
        PART => {
            let k = low(id) as usize;
            if k >= s.offered.len() {
                return String::new();
            }
            format!("{}{}", part_label(s, k), on(s.items.iter().any(|x| x.0 == s.offered[k])))
        }
        MAX_PERF => tr("Max all performance").into(),
        STOCK_PERF => tr("Back to stock performance").into(),
        RESET => tr("Reset this vehicle").into(),
        SAVE => format!("{}{}", tr("Save setup"), if preset_of(s).is_some() { format!("  ({})", tr("saved")) } else { String::new() }),
        LOAD => format!("{}{}", tr("Load setup"), if preset_of(s).is_none() { format!("  ({})", tr("none saved")) } else { String::new() }),
        DELETE => tr("Delete setup").into(),
        NEON => format!("{}: {}", tr("Neon underglow"), if s.neon.contains(&s.veh) { "on" } else { "off" }),
        ESTIMATE => format!("{}  {}", tr("Estimated top speed:"), s.estimate.map_or_else(|| tr("not read").to_string(), |v| format!("{v:.0} km/h"))),
        ACTION => match low(id) {
            14 => tr("Paint (next colour)").into(),
            15 => tr("Paint finish (next)").into(),
            19 => tr("Randomize looks").into(),
            _ => tr("Max out looks").into(),
        },
        _ => String::new(),
    })
}

pub fn hint(id: u64) -> &'static str {
    match kind(id) {
        NONE => "Customise works on the vehicle you sit in",
        SECTION => match low(id) as usize {
            PRO => "Every performance part at its best, or back to how it came",
            COSMETICS => "Paint, liveries, decals, underglow and plates",
            BODYWORK => "Bumpers, spoilers, bonnet, roof, cargo: the parts this model has",
            PERFORMANCE => "Engine, gearbox, turbo, boost, brakes, suspension: the game's own parts",
            WHEELS => "Rims, tyres, brake discs and calipers",
            INTERIOR => "Seats, steering wheel, roll cage and more",
            TUNING => "Top speed and power by the number, and the game's top speed estimate",
            PRESETS => "One saved setup per model: parts and numbers",
            _ => "The parts this vehicle can take here",
        },
        SLOT_ROW => "Stock first, then every part for this slot; the one on now is marked",
        STOCK => "Back to the part this slot had before the menu's first change",
        PART => "Puts this part on; Enter on the part that is on takes it off",
        MAX_PERF => "The strongest engine, gearbox, induction and boost parts the game has",
        STOCK_PERF => "Engine, gearbox, induction and boost back to how this vehicle came",
        RESET => "Every part and number back to how this vehicle was before the menu changed it",
        SAVE => "Saves this vehicle's parts and numbers for its model (saved)",
        LOAD => "Puts the setup saved for this model on this vehicle",
        DELETE => "Deletes the setup saved for this model",
        NEON => "Lights on all four sides, in the vehicle's own colour; shows on vehicles that have them",
        ESTIMATE => "The game's own top speed estimate for this vehicle",
        ACTION => match low(id) {
            14 => "Repaints the car you are in or next to: the next colour",
            15 => "The next paint finish: matte, metallic, pearl...",
            19 => "A random look for the car you are in",
            _ => "Every part slot filled (a random part in each), new paint",
        },
        _ => "",
    }
}

pub fn act(id: u64) -> crate::shape::Act {
    use crate::shape::Act;
    match kind(id) {
        NONE => Act::Say(tr("Sit in a vehicle first").into()),
        SECTION => Act::Page(low(id) as usize),
        SLOT_ROW => {
            with(|s| s.slot = low(id));
            Act::Page(SLOT)
        }
        ESTIMATE => Act::Say(label(id, "")),
        _ => Act::Run,
    }
}

fn put(g: &Game, veh: u64, slot: u32, item: Option<u32>) -> bool {
    let old: Vec<u32> = with(|s| s.items.iter().filter(|x| x.1 == slot).map(|x| x.0).collect());
    let base = g.base;
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        for o in old {
            native(REMOVE_VEHICLE_CUSTOM_ITEM, &[h[0], h[1], u64::from(o)]);
        }
        if let Some(i) = item {
            native(ADD_VEHICLE_CUSTOM_ITEM, &[h[0], h[1], u64::from(i)]);
        }
    });
    crate::nap(std::time::Duration::from_millis(250));
    let now = crate::spawn::installed(g, veh);
    let in_slot = |i: u32| now.iter().any(|x| x.0 == i && x.1 == slot);
    let others = now.iter().any(|x| x.1 == slot && Some(x.0) != item);
    if others {
        crate::log!("customise: slot {slot:#x}: the game kept a part, taken off the other way");
        crate::spawn::clear_slot(g, veh, slot);
    }
    match item {
        Some(i) if !in_slot(i) || others => {
            crate::log!("customise: {i:#x} not taken by the game's command, installed the other way");
            crate::spawn::install_item(g, veh, i)
        }
        _ => true,
    }
}

pub fn run(g: &Game, id: u64) -> String {
    refresh(g);
    let Some((veh, slot)) = with(|s| (s.veh != 0).then_some((s.veh, s.slot))) else { return tr("Sit in a vehicle first").into() };
    if kind(id) == ACTION {
        let r = crate::menu::run_action(g, low(id) as usize);
        refresh(g);
        return r;
    }
    if kind(id) == NEON {
        return neon(g, veh);
    }
    if matches!(kind(id), SAVE | LOAD | DELETE) {
        return preset(g, id);
    }
    run_change(g, id, veh, slot)
}

pub fn toggle_neon(g: &Game) -> String {
    refresh(g);
    match with(|s| s.veh) {
        0 => tr("Sit in a vehicle first").into(),
        v => neon(g, v),
    }
}

pub fn neon_label() -> String {
    format!("{}: {}", tr("Neon underglow"), if with(|s| s.veh != 0 && s.neon.contains(&s.veh)) { "on" } else { "off" })
}

fn neon(g: &Game, veh: u64) -> String {
    {
        let on = with(|s| !s.neon.contains(&veh));
        let base = g.base;
        let b = u64::from(on);
        crate::scriptthread::call(move || {
            let h = crate::scriptthread::handle_of(base, veh);
            native(SET_VEHICLE_NEON_SIDES, &[h[0], h[1], b, b, b, b])
        });
        with(|s| if on { s.neon.push(veh) } else { s.neon.retain(|&v| v != veh) });
        format!("{} {}", tr("Neon underglow:"), if on { tr("on") } else { tr("off") })
    }
}

fn run_change(g: &Game, id: u64, veh: u64, slot: u32) -> String {
    with(note);
    let msg = match kind(id) {
        STOCK => {
            let (stock, now) = with(|s| (noted(s).and_then(|n| n.items.iter().find(|x| x.1 == slot).map(|x| x.0)), current(s, slot)));
            if stock == now {
                tr("{slot}: already stock").replacen("{slot}", &slot_name(slot), 1)
            } else if put(g, veh, slot, stock) {
                tr("{slot}: back to stock").replacen("{slot}", &slot_name(slot), 1)
            } else {
                tr("{slot}: not taken").replacen("{slot}", &slot_name(slot), 1)
            }
        }
        PART => {
            let Some((item, on, name)) = with(|s| s.offered.get(low(id) as usize).map(|&i| (i, s.items.iter().any(|x| x.0 == i), part_label(s, low(id) as usize)))) else { return String::new() };
            let what = format!("{}: {name}", slot_name(slot));
            if on {
                put(g, veh, slot, None);
                format!("{what} {}", tr("taken off"))
            } else if put(g, veh, slot, Some(item)) {
                format!("{what} {}", tr("put on"))
            } else {
                format!("{what} {}", tr("not taken"))
            }
        }
        MAX_PERF => {
            let n = MAX_SLOTS
                .iter()
                .filter_map(|&sl| table().parts.iter().filter(|p| p.0 == sl).max_by(|a, b| a.2.total_cmp(&b.2)).map(|p| (sl, p.1)))
                .filter(|&(sl, it)| with(|s| current(s, sl)) == Some(it) || put(g, veh, sl, Some(it)))
                .count();
            if n == 0 { tr("No performance parts known (vehicle-slots.tsv is missing)").into() } else { tr("Max performance: {n} parts on").replacen("{n}", &n.to_string(), 1) }
        }
        STOCK_PERF => {
            let n = MAX_SLOTS
                .iter()
                .filter(|&&sl| {
                    let (stock, now) = with(|s| (noted(s).and_then(|n| n.items.iter().find(|x| x.1 == sl).map(|x| x.0)), current(s, sl)));
                    stock != now && put(g, veh, sl, stock)
                })
                .count();
            tr("Stock performance: {n} slots back").replacen("{n}", &n.to_string(), 1)
        }
        RESET => reset(g, veh),
        _ => String::new(),
    };
    crate::nap(std::time::Duration::from_millis(300));
    refresh(g);
    msg
}

fn reset(g: &Game, veh: u64) -> String {
    let Some(n) = with(|s| noted(s).cloned()) else { return tr("Nothing changed on this vehicle yet").into() };
    let now = with(|s| s.items.clone());
    let slots: std::collections::BTreeSet<u32> = n.items.iter().chain(now.iter()).map(|x| x.1).filter(|&sl| sl != 0).collect();
    let parts = slots
        .into_iter()
        .filter(|&sl| {
            let (a, b) = (n.items.iter().find(|x| x.1 == sl).map(|x| x.0), now.iter().find(|x| x.1 == sl).map(|x| x.0));
            a != b && put(g, veh, sl, a)
        })
        .count();
    let nums = (0..2).filter(|&k| tune_set(g, k, n.nums[k]).is_ok()).count();
    tr("Reset this vehicle: {n} parts and {m} numbers back").replacen("{n}", &parts.to_string(), 1).replacen("{m}", &nums.to_string(), 1)
}

fn preset_of(s: &State) -> Option<usize> {
    s.presets.iter().position(|p| p.0 == s.model)
}

fn preset(g: &Game, id: u64) -> String {
    let veh = with(|s| s.veh);
    match kind(id) {
        SAVE => {
            let (items, nums) = with(|s| {
                let items: Vec<(u32, u32)> = s.items.iter().filter(|x| x.1 != 0 && group_of(x.1) != Group::Hidden).map(|x| (x.1, x.0)).collect();
                let nums: Vec<(usize, f32)> = (0..2).filter_map(|k| tune_now(s, k).map(|v| (k, v))).collect();
                (items, nums)
            });
            let (n, m) = (items.len(), nums.len());
            with(|s| {
                let model = s.model;
                s.presets.retain(|p| p.0 != model);
                s.presets.push((model, items, nums));
            });
            tr("Setup saved for this model: {n} parts, {m} numbers").replacen("{n}", &n.to_string(), 1).replacen("{m}", &m.to_string(), 1)
        }
        LOAD => {
            let Some((items, nums)) = with(|s| preset_of(s).map(|i| (s.presets[i].1.clone(), s.presets[i].2.clone()))) else { return tr("No setup saved for this model").into() };
            with(note);
            let now = with(|s| s.items.clone());
            let n = items.into_iter().filter(|&(sl, it)| !now.iter().any(|x| x.1 == sl && x.0 == it) && put(g, veh, sl, Some(it))).count();
            let m = nums.iter().filter(|&&(k, v)| tune_set(g, k, Some(v)).is_ok()).count();
            crate::nap(std::time::Duration::from_millis(300));
            refresh(g);
            tr("Setup loaded: {n} parts, {m} numbers").replacen("{n}", &n.to_string(), 1).replacen("{m}", &m.to_string(), 1)
        }
        _ => with(|s| match preset_of(s) {
            Some(i) => {
                s.presets.remove(i);
                tr("Setup deleted").into()
            }
            None => tr("No setup saved for this model").into(),
        }),
    }
}

fn tune_now(s: &State, k: usize) -> Option<f32> {
    let g = s.game?;
    if s.veh == 0 || !crate::spawn::is_live_vehicle(&g, s.veh) {
        return None;
    }
    let id = read::<u32>(s.veh + 0x9c)?;
    let (rva, off) = [(DAMAGE_COMPONENT, TOP_PCT), (POWER_COMPONENT, POWER)][k];
    let comp = unsafe {
        let f: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(g.base + rva);
        f(id)
    };
    if comp == 0 {
        return None;
    }
    read::<f32>(comp + off).filter(|v| v.is_finite() && *v != 0.0)
}

pub fn tune_get(k: usize) -> Option<f32> {
    with(|s| tune_now(s, k))
}

pub fn tune_set(g: &Game, k: usize, v: Option<f32>) -> Result<(), String> {
    let veh = with(|s| {
        if s.game.is_none() {
            s.game = Some(*g);
        }
        s.veh
    });
    if veh == 0 || !crate::spawn::is_live_vehicle(g, veh) {
        return Err(tr("Sit in a vehicle first").into());
    }
    with(note);
    let (base, cmd, x) = (g.base, [MODIFY_VEHICLE_TOP_SPEED, SET_VEHICLE_CHEAT_POWER_INCREASE][k], v.unwrap_or(0.0));
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        native(cmd, &[h[0], h[1], u64::from(x.to_bits())])
    })
    .flatten()
    .map(|_| ())
    .ok_or_else(|| tr("the game did not take it").into())
}

pub fn to_settings() -> String {
    with(|s| {
        s.presets
            .iter()
            .map(|(m, items, nums)| {
                let i = items.iter().map(|(sl, it)| format!("{sl:08x}:{it:08x}")).collect::<Vec<_>>().join(",");
                let n = nums.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",");
                format!("custom.{m:016x}={i};{n}\n")
            })
            .collect()
    })
}

pub fn from_settings(text: &str) {
    let hex = |x: &str| u32::from_str_radix(x, 16).ok();
    let presets = text
        .lines()
        .filter_map(|l| l.strip_prefix("custom.")?.split_once('='))
        .filter_map(|(m, v)| {
            let (items, nums) = v.split_once(';').unwrap_or((v, ""));
            let items = items.split(',').filter_map(|p| p.split_once(':').and_then(|(a, b)| Some((hex(a)?, hex(b)?)))).collect();
            let nums = nums.split(',').filter_map(|p| p.split_once('=').and_then(|(a, b)| Some((a.parse().ok().filter(|&k: &usize| k < 2)?, b.parse::<f32>().ok().filter(|v| v.is_finite())?)))).collect();
            Some((u64::from_str_radix(m, 16).ok()?, items, nums))
        })
        .collect();
    with(|s| s.presets = presets);
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    let mut v = vec![
        "Customise", "Pro builds", "Cosmetics", "Bodywork", "Performance", "Wheels", "Interior", "Respray", "Liveries", "Decals", "Underglow", "Plates",
        "Performance tuning", "Presets", "Unnamed slot {h}", "Sit in a vehicle first", "Nothing for this vehicle", "Level {n}", "Option {n}", "Stock",
        "Max all performance", "Back to stock performance", "Reset this vehicle", "Save setup", "Load setup", "Delete setup", "saved", "none saved",
        "Neon underglow", "Neon underglow:", "Estimated top speed:", "not read", "Max out looks", "{slot}: already stock", "{slot}: back to stock", "{slot}: not taken",
        "taken off", "put on", "not taken", "No performance parts known (vehicle-slots.tsv is missing)", "Max performance: {n} parts on",
        "Stock performance: {n} slots back", "Nothing changed on this vehicle yet", "Reset this vehicle: {n} parts and {m} numbers back",
        "Setup saved for this model: {n} parts, {m} numbers", "No setup saved for this model", "Setup loaded: {n} parts, {m} numbers", "Setup deleted",
        "the game did not take it",
    ];
    let ids = [NONE, SLOT_ROW, STOCK, PART, MAX_PERF, STOCK_PERF, RESET, SAVE, LOAD, DELETE, NEON, ESTIMATE, ACTION | 33];
    v.extend(ids.iter().map(|&i| hint(i)));
    v.extend([PRO, COSMETICS, BODYWORK, PERFORMANCE, WHEELS, INTERIOR, TUNING, PRESETS, RESPRAY].map(|t| hint(SECTION | t as u64)));
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn table_and_settings() {
        let t = super::parse("# x\nslot\t1324c9da\tperformance\tFull engine\nslot\t00000001\tbogus\tOdd\npart\t1324c9da\t0000000a\t40\tLevel 1\n");
        assert_eq!(t.slots.len(), 2);
        assert_eq!(t.slots[0].1, super::Group::Performance);
        assert_eq!(t.slots[1].1, super::Group::Bodywork);
        assert_eq!(t.parts, vec![(0x1324_c9da, 10, 40.0)]);
        super::with(|s| s.presets = vec![(0xabc, vec![(1, 2), (3, 4)], vec![(0, 25.0), (1, 1.5)])]);
        let text = super::to_settings();
        super::with(|s| s.presets.clear());
        super::from_settings(&text);
        assert_eq!(super::with(|s| s.presets.clone()), vec![(0xabc, vec![(1, 2), (3, 4)], vec![(0, 25.0), (1, 1.5)])]);
    }
}
