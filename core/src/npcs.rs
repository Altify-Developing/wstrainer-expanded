// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use crate::shape::Act;
use crate::values::F32;
use std::sync::Mutex;

pub const PAGE: usize = 460;
const PERSON: usize = 461;
pub const LAST: usize = 469;

const ROW: u64 = 2 << 32;
const EMPTY: u64 = 3 << 32;
const PLAY: u64 = 4 << 32;
const COPY: u64 = 5 << 32;

pub static RADIUS: F32 = F32::new(40.0);
pub static MAX: F32 = F32::new(20.0);

const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;
const IS_PED_MALE: u64 = 0x8B77_45B9_9260_A055;

#[derive(Clone)]
struct Near {
    ent: u64,
    model: u64,
    desc: String,
    dist: f32,
}

static SHOWN: Mutex<Vec<Near>> = Mutex::new(Vec::new());
static PICKED: Mutex<Option<Near>> = Mutex::new(None);

fn describe(name: &str, male: bool) -> String {
    let t: Vec<&str> = name.split('_').collect();
    if t.first() == Some(&"cs") && let Some(n) = t.get(1) {
        let mut c = n.chars();
        return c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect());
    }
    let sex = match t.get(1) {
        Some(&"f") => false,
        Some(&"m") => true,
        _ => male,
    };
    let age = if t.len() > 2 && t[0].len() == 1 { t[2] } else { "" };
    tr(match (sex, age) {
        (false, "y") => "Woman, young",
        (false, "m") => "Woman, middle-aged",
        (false, "o") => "Woman, older",
        (false, _) => "Woman",
        (true, "y") => "Man, young",
        (true, "m") => "Man, middle-aged",
        (true, "o") => "Man, older",
        (true, _) => "Man",
    })
    .into()
}

fn scan(g: &Game) -> Vec<Near> {
    let Ok(me) = crate::game::player_ped(g) else { return Vec::new() };
    let Some(p) = crate::game::world_position(me) else { return Vec::new() };
    let mut near: Vec<(f32, u64, u64)> = crate::people::peds_near(g, me, p, RADIUS.get())
        .into_iter()
        .filter_map(|e| {
            let m = crate::outfit::model_of(e);
            let q = crate::game::world_position(e)?;
            crate::people::adult(g, m).then(|| ((q[0] - p[0]).hypot(q[1] - p[1]), e, m))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (base, guards, max) = (g.base, crate::people::guards(), MAX.get().max(1.0) as usize);
    let alive = crate::scriptthread::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
        near.into_iter()
            .filter_map(|(d, e, m)| {
                let h = crate::scriptthread::handle_of(base, e);
                let yes = |id: u64, rest: &[u64]| native(id, &[&h[..], rest].concat()).is_some_and(|r| r[0] & 0xff != 0);
                (h[0] != 0 && h != me && !guards.contains(&h) && yes(DOES_ENTITY_EXIST, &[]) && !yes(IS_PED_DEAD_OR_DYING, &[1]) && yes(IS_PED_HUMAN, &[])).then(|| (d, e, m, yes(IS_PED_MALE, &[])))
            })
            .take(max)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    alive.into_iter().map(|(dist, ent, model, male)| Near { ent, model, desc: describe(&crate::people::name_of(g, model), male), dist }).collect()
}

pub fn title(tag: usize) -> String {
    match tag {
        PERSON => PICKED.lock().unwrap().as_ref().map_or(String::new(), |n| n.desc.clone()),
        _ => tr("NPCs near me").into(),
    }
}

pub fn back(tag: usize) -> Option<usize> {
    (tag == PERSON).then_some(PAGE)
}

pub fn rows(g: &Game, tag: usize) -> Vec<(u64, String)> {
    if tag == PERSON {
        return vec![(PLAY, String::new()), (COPY, String::new())];
    }
    let list = scan(g);
    let n = list.len() as u64;
    *SHOWN.lock().unwrap() = list;
    if n == 0 { vec![(EMPTY, String::new())] } else { (0..n).map(|i| (ROW | i, String::new())).collect() }
}

pub fn label(id: u64, _: &str) -> String {
    match id & !0xffff_ffff {
        ROW => SHOWN.lock().unwrap().get((id & 0xffff_ffff) as usize).map_or(String::new(), |n| format!("{}\t{:.0} m", n.desc, n.dist)),
        EMPTY => tr("Nobody listed").into(),
        PLAY => tr("Play as this NPC").into(),
        _ => tr("Spawn a copy").into(),
    }
}

pub fn hint(id: u64) -> &'static str {
    tr(match id & !0xffff_ffff {
        ROW => "Select to play as them or spawn a copy",
        EMPTY => "No adult NPC within the radius (change it in People values)",
        PLAY => "You take over this person, with everything they wear; Back to yourself returns",
        _ => "The same person, in the same outfit, 3 m in front of you",
    })
}

pub fn act(id: u64) -> Act {
    match id & !0xffff_ffff {
        ROW => {
            *PICKED.lock().unwrap() = SHOWN.lock().unwrap().get((id & 0xffff_ffff) as usize).cloned();
            Act::Page(PERSON)
        }
        EMPTY => Act::Say(tr("No NPC found within {r} m").replacen("{r}", &format!("{:.0}", RADIUS.get()), 1)),
        _ => Act::Run,
    }
}

fn picked(g: &Game) -> Option<Near> {
    let n = PICKED.lock().unwrap().clone()?;
    let base = g.base;
    let ok = crate::outfit::model_of(n.ent) == n.model
        && crate::scriptthread::call(move || {
            let h = crate::scriptthread::handle_of(base, n.ent);
            h[0] != 0 && native(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0) && native(IS_PED_DEAD_OR_DYING, &[h[0], h[1], 1]).is_some_and(|r| r[0] & 0xff == 0)
        }) == Some(true);
    ok.then_some(n)
}

pub fn run(g: &Game, id: u64) -> String {
    let Some(n) = picked(g) else { return tr("That NPC is gone").into() };
    match id & !0xffff_ffff {
        PLAY => crate::swap::play_from(g, vec![n.ent], tr("That NPC is gone")),
        _ => {
            let base = g.base;
            let outfit = crate::scriptthread::call(move || crate::outfit::equipped(crate::scriptthread::handle_of(base, n.ent))).unwrap_or(0);
            crate::people::spawn_copy(g, n.model, outfit)
        }
    }
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    let mut v: Vec<&str> = [ROW, EMPTY, PLAY, COPY].iter().map(|&id| hint(id)).collect();
    v.extend(["NPCs near me", "Nobody listed", "Play as this NPC", "Spawn a copy", "No NPC found within {r} m", "That NPC is gone"]);
    v.extend(["Woman, young", "Woman, middle-aged", "Woman, older", "Woman", "Man, young", "Man, middle-aged", "Man, older", "Man"]);
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn descriptions() {
        assert_eq!(super::describe("a_f_y_beach_01", true), "Woman, young");
        assert_eq!(super::describe("a_m_o_tramp_00", false), "Man, older");
        assert_eq!(super::describe("s_f_x_cop_00", true), "Woman");
        assert_eq!(super::describe("m_bil_pent_guard", true), "Man");
        assert_eq!(super::describe("cs_mandy", false), "Mandy");
    }
}
