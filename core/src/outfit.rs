// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::character::{APPLY_INVENTORY_ITEM_TO_PED, OUTFIT_TASK, RELEASE_OUTFIT};
use crate::locate::Game;
use crate::mem::read;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;

const MODEL_OUTFITS: u64 = 0x00fb_4c70;
const APPEARANCE: u64 = 0x050a_16e0;
const KIT_DEF: u64 = 0x0006_5fb0;
const PED_TONE: u64 = 0x0399_8b20;
const TONE: u32 = 0x0e56_e910;
const BODY_PART: u32 = 0xfcef_23e3;
const REQUEST_OUTFIT_FROM_PED: u64 = 0x0D70_5C30_D6E4_6F42;
const REQUEST_OUTFIT_FOR_PED_FROM_KIT: u64 = 0xAAB1_DA03_8E5C_18C0;
const GET_EQUIPPED_OUTFIT_FOR_PED: u64 = 0xC876_0534_6745_7493;
const REQUEST_OUTFIT_FROM_MODEL: u64 = 0xF523_2E67_08E8_7849;
const REMOVE_OUTFIT_KIT_FROM_PED: u64 = 0xD91A_A37E_72B9_1618;
const LAST_NEAR: f32 = 10.0;
const NEAR: f32 = 3.0;

static OFF: Mutex<Vec<([u64; 2], u32, u32)>> = Mutex::new(Vec::new());
/// OFF and ADDED keep records for at most this many peds (the most recently changed). "Clothes off"
/// near you, run again and again in a long session, would otherwise keep records of every ped
/// that has since despawned, and hand them to a new ped the game gives the same handle.
const MAX_TRACKED_PEDS: usize = 128;

/// Keeps only the records of the `max` peds that appear last in `v` (order kept).
fn keep_recent_peds<T>(v: &mut Vec<T>, ped: impl Fn(&T) -> [u64; 2], max: usize) {
    let mut recent: Vec<[u64; 2]> = Vec::new();
    for x in v.iter().rev() {
        let p = ped(x);
        if recent.len() < max && !recent.contains(&p) {
            recent.push(p);
        }
    }
    v.retain(|x| recent.contains(&ped(x)));
}

fn call(g: &Game, rva: u64, a: u64, b: u64) -> u64 {
    let f = g.base + rva;
    crate::gamethread::call(move || unsafe {
        let f: unsafe extern "system" fn(u64, u64) -> u64 = std::mem::transmute(f);
        f(a, b)
    })
    .unwrap_or(0)
}

pub(crate) fn model_of(e: u64) -> u64 {
    read::<u64>(e + 0x20).filter(|&m| crate::mem::ptr_ok(m)).and_then(|m| read::<u64>(m + 0x60).map(|k| crate::swap::true_key(m, k))).unwrap_or(0)
}

fn outfits(g: &Game, model: u64) -> Vec<u32> {
    let l = call(g, MODEL_OUTFITS, model, 0);
    let (Some(n), Some(at)) = (read::<u32>(l + 4), read::<u64>(l + 8)) else { return Vec::new() };
    (0..u64::from(n.min(256))).filter_map(|i| read::<u32>(at + i * 0x20)).collect()
}

fn garments(g: &Game, e: u64) -> Vec<(u32, u32)> {
    worn(g, e, false).into_iter().map(|(k, v, _)| (k, v)).collect()
}

fn worn(g: &Game, e: u64, all: bool) -> Vec<(u32, u32, u32)> {
    let base = g.base;
    let listed = listed_clothing();
    crate::gamethread::call(move || {
        let f = |rva: u64, a: u64, b: u64| unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + rva)(a, b) };
        let comp = f(APPEARANCE, u64::from(read::<u32>(e + 0x9c)?), 0);
        if !crate::mem::ptr_ok(comp) {
            return None;
        }
        let n = read::<i32>(comp + 0x160)?.clamp(0, 256) as u64;
        Some(
            (0..n)
                .filter_map(|i| {
                    let chunk = read::<u64>(comp + 0x168 + (i / 3) * 8).filter(|&c| crate::mem::ptr_ok(c))?;
                    let it = read::<u64>(chunk + (i % 3) * 40 + 8).filter(|&c| crate::mem::ptr_ok(c))?;
                    let (kit, var) = (read::<u32>(it)?, read::<u32>(it + 4)?);
                    let d = f(KIT_DEF, 0, u64::from(kit));
                    let (item, tag) = (read::<u32>(d + 0x24)?, read::<u32>(d + 0x1c)?);
                    (all || (item != 0 && (tag != BODY_PART || listed.contains(&kit)))).then_some((kit, var, item))
                })
                .collect(),
        )
    })
    .flatten()
    .unwrap_or_default()
}

pub(crate) fn target(g: &Game, me_only: bool) -> Option<(u64, [u64; 2], bool)> {
    let me = crate::game::current_player_ped(g).ok()?;
    let p = crate::game::world_position(me)?;
    let near = crate::people::peds_near(g, me, p, 50.0);
    let last = *crate::people::LAST.lock().unwrap();
    let base = g.base;
    let dist = move |e: u64| crate::game::world_position(e).map_or(f32::MAX, |q| (q[0] - p[0]).hypot(q[1] - p[1]));
    let closest = near.iter().copied().filter(|&e| dist(e) < NEAR).min_by(|a, b| dist(*a).total_cmp(&dist(*b)));
    crate::scriptthread::call(move || {
        let alive = |h: [u64; 2]| native(0x7736_AFC7_CCE8_2124, &[h[0], h[1], 1]).is_some_and(|r| r[0] & 0xff == 0);
        if !me_only
            && let Some(l) = last
            && let Some(e) = near.iter().copied().find(|&e| crate::scriptthread::handle_of(base, e) == l && dist(e) < LAST_NEAR)
            && alive(l)
        {
            return Some((e, l, false));
        }
        if !me_only && let Some(e) = closest {
            let h = crate::scriptthread::handle_of(base, e);
            if alive(h) {
                return Some((e, h, false));
            }
        }
        let r = native(PLAYER_PED_ID, &[])?;
        Some((me, [r[0], r[1]], true))
    })
    .flatten()
}

fn label(g: &Game, e: u64, player: bool) -> String {
    if player { "you".into() } else { crate::people::name_of(g, model_of(e)) }
}

fn put_on(g: &Game, ped: [u64; 2], id: u64, flags: u64, cells: impl FnOnce(u32) -> Vec<u64> + Send + 'static) -> bool {
    let want = || crate::scriptspawn::owns(OUTFIT_TASK);
    let Some((o, thread)) = crate::scriptspawn::run_task(g, want, OUTFIT_TASK, id, cells).filter(|(o, _)| o[0] as u32 != 0) else { return false };
    crate::scriptthread::call_in(thread, want, std::time::Duration::from_secs(5), move || {
        let r = native(APPLY_INVENTORY_ITEM_TO_PED, &[ped[0], ped[1], o[0], o[1], flags]).is_some_and(|r| r[0] & 0xff != 0);
        native(RELEASE_OUTFIT, &[o[0], o[1]]);
        r
    })
    .is_some_and(|(r, _)| r)
}

pub fn next_outfit(g: &Game) -> String {
    let Some((e, ped, player)) = target(g, false) else { return tr("nobody").into() };
    if player {
        return tr("outfits: spawn a person or stand within 3 m of one (yours come from the wardrobe)").into();
    }
    let list = outfits(g, model_of(e));
    if list.len() < 2 {
        return tr("{who}: {n} outfit(s), nothing to change").replacen("{who}", &label(g, e, false), 1).replacen("{n}", &list.len().to_string(), 1);
    }
    let now = crate::scriptthread::call(move || native(GET_EQUIPPED_OUTFIT_FOR_PED, &ped).map_or(0, |r| r[0] as u32)).unwrap_or(0);
    let i = list.iter().position(|&o| o == now).map_or(0, |i| (i + 1) % list.len());
    let o = u64::from(list[i]);
    OFF.lock().unwrap().retain(|x| x.0 != ped);
    let ok = put_on(g, ped, REQUEST_OUTFIT_FROM_PED, 0, move |t| vec![ped[0], ped[1], o, 0, u64::from(t)]);
    crate::bodyscale::outfit_changed(e);
    let text = if ok { tr("{who}: outfit {i} of {n}") } else { tr("{who}: outfit {i} of {n} (not applied)") };
    text.replacen("{who}", &label(g, e, false), 1).replacen("{i}", &(i + 1).to_string(), 1).replacen("{n}", &list.len().to_string(), 1)
}

const COLLECTION_TASK: u64 = 0xAF22_FD63_D109_E336;
const FETCH_COLLECTION: u64 = 0x7CB2_C442_17AD_78A0;
const ADD_INVENTORY_ITEM_TO_PED: u64 = 0xCB93_8A84_ADA7_AA53;
const GET_HANDLE_OF_PERSCHAR_OUTFIT: u64 = 0x0E21_C276_1D0F_B0EB;
const GET_ACTIVE_PERSCHAR_OUTFIT_HASH: u64 = 0x191B_F9A5_3177_25A0;

fn wear_collection(g: &Game, ped: [u64; 2], c: u32) -> bool {
    let want = || crate::scriptspawn::owns(COLLECTION_TASK);
    let c = u64::from(c);
    crate::scriptspawn::run_task(g, want, COLLECTION_TASK, FETCH_COLLECTION, move |t| vec![c, 0, u64::from(t)]).is_some()
        && crate::scriptspawn::run_task(g, want, COLLECTION_TASK, ADD_INVENTORY_ITEM_TO_PED, move |t| vec![ped[0], ped[1], c, 0, u64::from(t)]).is_some()
}

const REQUEST_COLLECTION: u64 = 0xF3C8_7E2F_9F2F_F6B1;
const COPY_PED_OUTFIT_TO_COLLECTION: u64 = 0xB50C_7619_AE6B_8700;
const RELEASE_COLLECTION: u64 = 0x8D7F_C247_5110_7432;

static NOW: Mutex<(u64, usize)> = Mutex::new((0, 0));
static BEFORE: Mutex<Option<(u64, u32)>> = Mutex::new(None);

pub fn my_outfits(g: &Game) -> Vec<(u64, String)> {
    let Ok(me) = crate::game::player_ped(g) else { return Vec::new() };
    let m = model_of(me);
    if NOW.lock().unwrap().0 != m {
        *NOW.lock().unwrap() = (m, 0);
    }
    std::iter::once((0, crate::lang::tr("What you wore before").to_string()))
        .chain(outfits(g, m).into_iter().enumerate().map(|(i, o)| (u64::from(o), format!("{} {}", crate::lang::tr("Outfit"), i + 1))))
        .collect()
}

pub fn step_mine(g: &Game, d: isize) -> String {
    let Ok(me) = crate::game::player_ped(g) else { return tr("no player").into() };
    let m = model_of(me);
    let n = outfits(g, m).len();
    if n == 0 {
        return tr("no such outfit").into();
    }
    let (nm, k) = *NOW.lock().unwrap();
    let at = if nm == m && k > 0 { k as isize - 1 } else if d > 0 { -1 } else { n as isize };
    wear_mine(g, (at + d).rem_euclid(n as isize) as usize + 1)
}

pub fn is_now(k: usize) -> bool {
    k > 0 && NOW.lock().unwrap().1 == k
}

pub fn wear_mine(g: &Game, k: usize) -> String {
    let Some((e, ped, _)) = target(g, true) else { return tr("no player").into() };
    let m = model_of(e);
    let old = BEFORE.lock().unwrap().take_if(|b| b.0 != m);
    if let Some((_, c)) = old {
        release_collection(c);
    }
    if k == 0 {
        let Some((_, c)) = BEFORE.lock().unwrap().take() else { return tr("nothing to put back: nothing changed here yet").into() };
        let ok = wear_collection(g, ped, c);
        release_collection(c);
        *NOW.lock().unwrap() = (m, 0);
        return if ok { tr("back in what you wore before").into() } else { tr("could not put it back").into() };
    }
    let list = outfits(g, m);
    let Some(&o) = list.get(k - 1) else { return tr("no such outfit").into() };
    keep_before(ped, m);
    let ok = put_on(g, ped, REQUEST_OUTFIT_FROM_PED, 0, move |t| vec![ped[0], ped[1], u64::from(o), 0, u64::from(t)]);
    if ok {
        *NOW.lock().unwrap() = (m, k);
    }
    format!("{} {k}/{}{}", tr("Outfit"), list.len(), if ok { String::new() } else { format!(" ({})", tr("not put on")) })
}

const INSERT_COLLECTION_ITEM: u64 = 0x7022_29C7_0178_11F7;

pub fn put_item(g: &Game, ped: [u64; 2], kit: u32, var: u32) -> Result<(), &'static str> {
    let c = crate::scriptthread::call(move || {
        let c = native(REQUEST_COLLECTION, &[])?[0] as u32;
        if c & 0xffff == 0xffff {
            return Some(Err(tr("no free outfit collection")));
        }
        native(COPY_PED_OUTFIT_TO_COLLECTION, &[ped[0], ped[1], u64::from(c)]);
        let ok = native(INSERT_COLLECTION_ITEM, &[u64::from(c), u64::from(kit) | u64::from(var) << 32]).is_some_and(|r| r[0] & 0xff != 0);
        if !ok {
            native(RELEASE_COLLECTION, &[u64::from(c)]);
            return Some(Err(tr("the game does not know this piece now (its wardrobe is not loaded)")));
        }
        Some(Ok(c))
    })
    .flatten()
    .ok_or(tr("no script thread"))??;
    let ok = wear_collection(g, ped, c);
    release_collection(c);
    if ok { Ok(()) } else { Err(tr("the game refused it")) }
}

fn slot_of(g: &Game, kit: u32) -> u32 {
    let base = g.base;
    crate::gamethread::call(move || {
        let d = unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + KIT_DEF)(0, u64::from(kit)) };
        if crate::mem::ptr_ok(d) { read::<u32>(d + 0x18) } else { None }
    })
    .flatten()
    .unwrap_or(0)
}

const BASE_VARIANT: u32 = 0x44e2_1c90;
static WARDROBES: Mutex<Vec<(u64, [u64; 2])>> = Mutex::new(Vec::new());
pub const WARDROBES_MAX: usize = 6;

pub fn items(look: bool) -> &'static [(u32, &'static str, &'static str, &'static str, u64)] {
    static L: [std::sync::OnceLock<Vec<(u32, &'static str, &'static str, &'static str, u64)>>; 2] = [std::sync::OnceLock::new(), std::sync::OnceLock::new()];
    L[usize::from(look)].get_or_init(|| {
        let text: &'static str = crate::props::data_text(if look { "appearance.txt" } else { "wardrobe.txt" }).unwrap_or_default().leak();
        text.lines()
            .filter_map(|l| {
                let mut w = l.split('\t');
                let kit = u32::from_str_radix(w.next()?, 16).ok()?;
                let (cat, sub, fits) = (w.next()?, w.next()?, w.next()?);
                Some((kit, cat, sub, fits, u64::from_str_radix(w.next()?, 16).unwrap_or(0)))
            })
            .collect()
    })
}

fn listed_clothing() -> &'static std::collections::HashSet<u32> {
    static S: std::sync::OnceLock<std::collections::HashSet<u32>> = std::sync::OnceLock::new();
    S.get_or_init(|| items(false).iter().map(|x| x.0).collect())
}

fn owner_of(kit: u32) -> u64 {
    [false, true].iter().flat_map(|&l| items(l)).find(|x| x.0 == kit).map_or(0, |x| x.4)
}

static WORN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn is_worn(kit: u32) -> bool {
    WORN.lock().unwrap().contains(&kit)
}

pub fn note_worn(g: &Game) -> Option<&'static str> {
    let (e, _, _) = target(g, true)?;
    let all = worn(g, e, true);
    *WORN.lock().unwrap() = all.iter().map(|x| x.0).collect();
    let slots = parts(g, e).1;
    *SLOTS.lock().unwrap() = slots.iter().map(|x| x.2).collect();
    let m = model_of(e);
    let cover = all.iter().filter(|x| x.2 != 0).count() as u32;
    let mut sk = SKIN.lock().unwrap();
    if sk.0 != m {
        *sk = (m, load_skin(m));
    }
    let mut changed = false;
    for x in all.iter().filter(|x| (x.2 == 0 || x.2 == LOWER_ITEM) && owner_of(x.0) == 0 && !items(false).iter().chain(items(true)).any(|i| i.0 == x.0)) {
        let slot = slots.iter().find(|p| p.0 == x.0).map_or(0, |p| p.2);
        match sk.1.iter_mut().find(|s| s.2 == slot) {
            Some(s) if s.3 < cover || (s.0, s.1, s.3) == (x.0, x.1, cover) => {}
            Some(s) => {
                *s = (x.0, x.1, slot, cover);
                changed = true;
            }
            None => {
                sk.1.push((x.0, x.1, slot, cover));
                changed = true;
            }
        }
    }
    if changed && let Some(p) = crate::log::beside(&format!("skin-{m:016x}.txt")) {
        let _ = std::fs::write(p, sk.1.iter().map(|s| format!("{:08x} {:08x} {:08x} {:x}
", s.0, s.1, s.2, s.3)).collect::<String>());
    }
    drop(sk);
    if !grown(g, e) {
        return None;
    }
    Some(match parts(g, e).0 {
        FEMALE_UPPER => "w",
        MALE_UPPER => "m",
        _ => "wm",
    })
}

pub(crate) fn grown(g: &Game, e: u64) -> bool {
    crate::people::adult(g, model_of(e)) || crate::scriptthread::call(crate::character::lead).flatten().is_some()
}

fn hold_wardrobe(g: &Game, model: u64) -> Result<(), &'static str> {
    if WARDROBES.lock().unwrap().iter().any(|x| x.0 == model) {
        return Ok(());
    }
    if WARDROBES.lock().unwrap().len() >= WARDROBES_MAX {
        let worn: Vec<u64> = WORN.lock().unwrap().iter().map(|&k| owner_of(k)).collect();
        let mut w = WARDROBES.lock().unwrap();
        let Some(i) = w.iter().position(|x| !worn.contains(&x.0)) else { return Err(tr("too many wardrobes held: take a piece off first")) };
        let (_, o) = w.remove(i);
        drop(w);
        release_all(vec![o]);
    }
    let Some(&o) = outfits(g, model).first() else { return Err(tr("its wardrobe was not found")) };
    let want = || crate::scriptspawn::owns(OUTFIT_TASK);
    let (h, _) = crate::scriptspawn::run_task(g, want, OUTFIT_TASK, REQUEST_OUTFIT_FROM_MODEL, move |t| vec![model, u64::from(o), 0, u64::from(t)])
        .filter(|(h, _)| h[0] as u32 != 0)
        .ok_or(tr("the item's wardrobe did not load"))?;
    WARDROBES.lock().unwrap().push((model, h));
    Ok(())
}

pub fn toggle_item(g: &Game, kit: u32) -> String {
    toggle_variant(g, kit, BASE_VARIANT)
}

pub fn worn_pieces(g: &Game) -> Vec<(u64, String)> {
    let Some(fits) = note_worn(g) else { return Vec::new() };
    let Some((e, _, _)) = target(g, true) else { return Vec::new() };
    let cloth = garments(g, e);
    let all = items(false);
    worn(g, e, true)
        .into_iter()
        .filter(|x| x.2 != 0 && (cloth.iter().any(|c| c.0 == x.0) || all.iter().any(|i| i.0 == x.0)))
        .map(|(kit, var, _)| {
            let label = all.iter().find(|x| x.0 == kit).and_then(|x| {
                let n = all.iter().filter(|y| y.1 == x.1 && y.2 == x.2 && y.3.chars().any(|c| fits.contains(c))).position(|y| y.0 == kit)?;
                Some(format!("{} {}", tr(x.2), n + 1))
            });
            (u64::from(kit) | u64::from(var) << 32, label.unwrap_or_else(|| format!("{} {kit:08x}", tr("Piece"))))
        })
        .collect()
}

pub fn toggle_variant(g: &Game, kit: u32, var: u32) -> String {
    let Some((e, ped, _)) = target(g, true) else { return tr("no player").into() };
    if !grown(g, e) {
        return tr("Not available for this character").into();
    }
    keep_before(ped, model_of(e));
    let before: Vec<(u32, u32)> = worn(g, e, true).into_iter().map(|x| (x.0, x.1)).collect();
    if before.iter().any(|x| x.0 == kit) {
        let back = {
            let mut d = DROPPED.lock().unwrap();
            d.iter().position(|x| x.0 == kit).map(|i| d.remove(i).1).unwrap_or_default()
        };
        let r = if back.is_empty() { Err("") } else { change(g, ped, &[kit], &back) };
        let r = r.or_else(|_| {
            take_off(ped, kit);
            Ok::<(), &'static str>(())
        });
        crate::nap(std::time::Duration::from_millis(300));
        note_worn(g);
        mend_skin(g, ped);
        return match r { Ok(()) => tr("Taken off").into(), Err(e) => format!("{}: {e}", tr("Not taken off")) };
    }
    let mut slot = slot_of(g, kit);
    let owner = owner_of(kit);
    if slot == 0 && owner != 0 {
        if let Err(e) = hold_wardrobe(g, owner) {
            return format!("{}: {e}", tr("Not put on"));
        }
        slot = slot_of(g, kit);
    }
    if slot == 0 {
        return format!("{}: {}", tr("Not put on"), tr("its wardrobe is not known"));
    }
    let same: Vec<u32> = parts(g, e).1.iter().filter(|p| p.2 == slot && p.0 != kit).map(|p| p.0).collect();
    let mut r = change(g, ped, &same, &[(kit, var)]);
    crate::nap(std::time::Duration::from_millis(300));
    note_worn(g);
    if r.is_ok() && !is_worn(kit) {
        r = Err(tr("the game refused it"));
    }
    mend_skin(g, ped);
    if r.is_ok() {
        let now = WORN.lock().unwrap().clone();
        let lost: Vec<(u32, u32)> = before.into_iter().filter(|x| !now.contains(&x.0)).collect();
        let mut d = DROPPED.lock().unwrap();
        d.retain(|x| x.0 != kit);
        d.push((kit, lost));
    }
    match r {
        Ok(()) => tr("Put on").into(),
        Err(e) => format!("{}: {e}", tr("Not put on")),
    }
}

static SKIN: Mutex<(u64, Vec<(u32, u32, u32, u32)>)> = Mutex::new((0, Vec::new()));

fn load_skin(m: u64) -> Vec<(u32, u32, u32, u32)> {
    let t = crate::log::beside(&format!("skin-{m:016x}.txt")).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    t.lines()
        .filter_map(|l| {
            let mut w = l.split(' ');
            let mut h = || u32::from_str_radix(w.next()?, 16).ok();
            Some((h()?, h()?, h()?, h()?))
        })
        .collect()
}
static SLOTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn mend_skin(g: &Game, ped: [u64; 2]) {
    let now = SLOTS.lock().unwrap().clone();
    let gone: Vec<(u32, u32)> = SKIN.lock().unwrap().1.iter().filter(|s| s.2 != 0 && !now.contains(&s.2)).map(|s| (s.0, s.1)).collect();
    if !gone.is_empty() {
        crate::log!("outfit: {} skin layers back on: {gone:08x?}", gone.len());
        let _ = change(g, ped, &[], &gone);
        crate::nap(std::time::Duration::from_millis(300));
        note_worn(g);
    }
}

static DROPPED: Mutex<Vec<(u32, Vec<(u32, u32)>)>> = Mutex::new(Vec::new());
const REMOVE_COLLECTION_ITEM: u64 = 0x0154_5934_1C6A_1F83;

fn change(g: &Game, ped: [u64; 2], off: &[u32], on: &[(u32, u32)]) -> Result<(), &'static str> {
    let (off, on) = (off.to_vec(), on.to_vec());
    let c = crate::scriptthread::call(move || {
        let c = native(REQUEST_COLLECTION, &[])?[0] as u32;
        if c & 0xffff == 0xffff {
            return None;
        }
        native(COPY_PED_OUTFIT_TO_COLLECTION, &[ped[0], ped[1], u64::from(c)]);
        for k in off {
            native(REMOVE_COLLECTION_ITEM, &[u64::from(c), u64::from(k)]);
        }
        for (k, v) in on {
            native(INSERT_COLLECTION_ITEM, &[u64::from(c), u64::from(k) | u64::from(v) << 32]);
        }
        Some(c)
    })
    .flatten()
    .ok_or(tr("no free outfit collection"))?;
    let ok = wear_collection(g, ped, c);
    release_collection(c);
    if ok { Ok(()) } else { Err(tr("the game refused it")) }
}

pub fn wear_kits_dev(g: &Game, kits: &[(u32, u32)]) -> String {
    let Some((_, ped, _)) = target(g, true) else { return "no player".into() };
    format!("{:?}", change(g, ped, &[], kits))
}

pub fn put_item_dev(g: &Game, kit: u32, var: u32) -> String {
    let Some((_, ped, _)) = target(g, true) else { return "no player".into() };
    format!("{kit:08x}: {:?}", put_item(g, ped, kit, var))
}

fn keep_before(ped: [u64; 2], m: u64) {
    if let Some((_, c)) = BEFORE.lock().unwrap().take_if(|b| b.0 != m) {
        release_collection(c);
    }
    if BEFORE.lock().unwrap().is_none() {
        let c = crate::scriptthread::call(move || {
            let c = native(REQUEST_COLLECTION, &[])?[0] as u32;
            (c & 0xffff != 0xffff && native(COPY_PED_OUTFIT_TO_COLLECTION, &[ped[0], ped[1], u64::from(c)]).is_some()).then_some(c)
        })
        .flatten();
        *BEFORE.lock().unwrap() = c.map(|c| (m, c));
    }
}

pub fn forget_kept() {
    if let Some((_, c)) = BEFORE.lock().unwrap().take() {
        release_collection(c);
    }
    if let Some((_, c)) = INVISIBLE.lock().unwrap().take() {
        release_collection(c);
    }
    let held: Vec<[u64; 2]> = WARDROBES.lock().unwrap().drain(..).map(|x| x.1).collect();
    if !held.is_empty() {
        release_all(held);
    }
}

fn release_collection(c: u32) {
    crate::scriptthread::call(move || native(RELEASE_COLLECTION, &[u64::from(c)]));
}

pub fn wear_coll_dev(g: &Game, c: u32) -> String {
    let Some((_, ped, _)) = target(g, true) else { return "no player".into() };
    format!("collection {c:x}: {}", wear_collection(g, ped, c))
}

pub fn wear_mine_dev(g: &Game, n: usize, flags: u64) -> String {
    let Some((e, ped, _)) = target(g, true) else { return "no player".into() };
    let list = outfits(g, model_of(e));
    let Some(&o) = list.get(n) else { return format!("{} outfits", list.len()) };
    let ok = put_on(g, ped, REQUEST_OUTFIT_FROM_PED, flags, move |t| vec![ped[0], ped[1], u64::from(o), 0, u64::from(t)]);
    format!("outfit {n}/{} {o:08x}: {ok}", list.len())
}

pub fn wear_outfit(g: &Game, ped: [u64; 2], model: u64, nth: usize) {
    let list = outfits(g, model);
    if nth == 0 || list.len() < 2 {
        return;
    }
    let o = u64::from(list[nth % list.len()]);
    put_on(g, ped, REQUEST_OUTFIT_FROM_PED, 0, move |t| vec![ped[0], ped[1], o, 0, u64::from(t)]);
}

pub fn remove_piece(g: &Game) -> String {
    let Some((e, ped, player)) = target(g, false) else { return tr("nobody").into() };
    if player {
        return nobody().into();
    }
    let who = label(g, e, false);
    if !crate::people::adult(g, model_of(e)) {
        return format!("{who}: {}", tr("not for this model"));
    }
    let worn = garments(g, e);
    let Some(&(kit, var)) = worn.last() else { return format!("{who}: {}", tr("no clothes left")) };
    let skin = skin_layers(g, e);
    take_off(ped, kit);
    crate::nap(std::time::Duration::from_millis(300));
    refill(g, e, ped, &skin);
    OFF.lock().unwrap().push((ped, kit, var));
    format!("{who}: {}", tr("{n} pieces left").replacen("{n}", &(worn.len() - 1).to_string(), 1))
}

fn nobody() -> &'static str {
    tr("clothes: spawn a person or stand within 3 m of one")
}

fn take_off(ped: [u64; 2], kit: u32) {
    crate::scriptthread::call(move || native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(kit)]));
}

fn dress(g: &Game, ped: [u64; 2], kits: &[(u32, u32)]) -> usize {
    kits.iter().rev().filter(|&&(kit, var)| put_on(g, ped, REQUEST_OUTFIT_FOR_PED_FROM_KIT, 1, move |t| vec![ped[0], ped[1], u64::from(kit), u64::from(var), 0, u64::from(t)])).count()
}

pub fn put_back(g: &Game) -> String {
    let Some((e, ped, player)) = target(g, false) else { return tr("nobody").into() };
    if player {
        return nobody().into();
    }
    let mine: Vec<(u32, u32)> = {
        let mut off = OFF.lock().unwrap();
        let (mine, rest): (Vec<_>, Vec<_>) = off.drain(..).partition(|x| x.0 == ped);
        *off = rest;
        mine.into_iter().map(|x| (x.1, x.2)).collect()
    };
    let n = dress(g, ped, &mine);
    crate::bodyscale::outfit_changed(e);
    format!("{}: {}", label(g, e, false), tr("{n}/{total} pieces back on").replacen("{n}", &n.to_string(), 1).replacen("{total}", &mine.len().to_string(), 1))
}

fn my_file() -> Option<std::path::PathBuf> {
    let m = PLAYER_MODEL.load(std::sync::atomic::Ordering::Relaxed);
    crate::log::beside(&format!("clothes-off-{m:016x}.txt"))
}

static PLAYER_MODEL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn note_player(g: &Game) {
    let Ok(me) = crate::game::player_ped(g) else { return };
    let m = model_of(me);
    if m != 0 {
        PLAYER_MODEL.store(m, std::sync::atomic::Ordering::Relaxed);
    }
}

fn pre_file() -> Option<std::path::PathBuf> {
    let m = PLAYER_MODEL.load(std::sync::atomic::Ordering::Relaxed);
    crate::log::beside(&format!("clothes-pre-{m:016x}.txt"))
}

/// Your model as the menu last saw it (0 before it has).
pub fn noted_player_model() -> u64 {
    PLAYER_MODEL.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn active() -> bool {
    my_file().is_some_and(|p| p.exists())
}

fn my_off() -> Vec<(u32, u32)> {
    let t = my_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    t.lines().filter_map(|l| l.split_once(' ').and_then(|(a, b)| Some((u32::from_str_radix(a, 16).ok()?, u32::from_str_radix(b, 16).ok()?)))).collect()
}

/// The kits (kit, variant) the ped at `e` wears, body parts left out: its look, item by item.
pub fn worn_kits(g: &Game, e: u64) -> Vec<(u32, u32)> {
    worn(g, e, false).into_iter().map(|(k, v, _)| (k, v)).collect()
}

/// Puts kits on a ped, the last first (as put_back does). How many went on.
pub fn wear_kits(g: &Game, ped: [u64; 2], kits: &[(u32, u32)]) -> usize {
    kits.iter().rev().filter(|&&(kit, var)| put_on(g, ped, REQUEST_OUTFIT_FOR_PED_FROM_KIT, 1, move |t| vec![ped[0], ped[1], u64::from(kit), u64::from(var), 0, u64::from(t)])).count()
}

/// You: your ped's address and script handle (as /undress finds you).
pub fn me(g: &Game) -> Option<(u64, [u64; 2])> {
    target(g, true).map(|(e, h, _)| (e, h))
}

/// The model key clothes are kept by (the clothes-off file's, swap-aware).
pub fn model_key(e: u64) -> u64 {
    model_of(e)
}

/// Changes the ped at `e` into exactly `kits`: they go on first (each replaces what its slot
/// held), then the worn pieces not among them come off, so the ped is never bare in between.
/// Body parts are left alone and no detail is added. (pieces put on, pieces taken off)
pub fn change_into(g: &Game, e: u64, ped: [u64; 2], kits: &[(u32, u32)]) -> (usize, usize) {
    let on = wear_kits(g, ped, kits);
    crate::nap(std::time::Duration::from_millis(300));
    let extra = not_in(&garments(g, e), kits);
    let off: Vec<u32> = extra.iter().map(|x| x.0).collect();
    let n = off.len();
    crate::scriptthread::call(move || off.iter().for_each(|&k| {
        native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(k)]);
    }));
    crate::bodyscale::outfit_changed(e);
    (on, n)
}

/// The worn pieces whose kit is not in `keep` (a kit worn in another variant stays: it went on
/// from the list).
fn not_in(worn: &[(u32, u32)], keep: &[(u32, u32)]) -> Vec<(u32, u32)> {
    worn.iter().copied().filter(|w| !keep.iter().any(|k| k.0 == w.0)).collect()
}

pub fn undress(g: &Game, e: u64, ped: [u64; 2]) -> usize {
    if !crate::people::adult(g, model_of(e)) {
        return 0;
    }
    let worn = garments(g, e);
    let skin = skin_layers(g, e);
    let kits: Vec<u32> = worn.iter().rev().map(|x| x.0).collect();
    crate::scriptthread::call(move || kits.iter().for_each(|&k| {
        native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(k)]);
    }));
    {
        let mut off = OFF.lock().unwrap();
        off.extend(worn.iter().rev().map(|&(kit, var)| (ped, kit, var)));
        keep_recent_peds(&mut off, |x| x.0, MAX_TRACKED_PEDS);
    }
    {
        let mut added = ADDED.lock().unwrap();
        keep_recent_peds(&mut added, |x| x.0, MAX_TRACKED_PEDS);
    }
    // Some NPCs (XXL swim thong, beachsexy sarong, bartender fishnet legs) wear their lower piece as a
    // kit tagged as a body part, which garments() skips: same second pass strip_me() does for leads.
    crate::nap(std::time::Duration::from_millis(300));
    let mut extra = body_clothing(g, e, ped);
    extra.extend(accessories(g, e, ped).into_iter().filter(|w| !extra.contains(w)).collect::<Vec<_>>());
    OFF.lock().unwrap().extend(extra.iter().map(|&(kit, var)| (ped, kit, var)));
    refill(g, e, ped, &skin);
    crate::bodyscale::outfit_changed(e);
    add_detail(g, e, ped);
    worn.len() + extra.len()
}

pub fn dress_back(g: &Game, ped: [u64; 2]) -> usize {
    let mine: Vec<(u32, u32)> = {
        let mut all = OFF.lock().unwrap();
        let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|x| x.0 == ped);
        *all = rest;
        mine.into_iter().map(|x| (x.1, x.2)).collect()
    };
    JOBS.lock().unwrap().retain(|j| j.0 != ped);
    // A lower-detail donor run still in progress ends with restore(), which takes off every kit
    // not in its "before" list: the pieces put back here. Let it finish first (pedtest dressed
    // back ~1.5 s after undress while the donor run was still restoring: "0 of 3 pieces back").
    wait_lower_worker();
    remove_detail(ped);
    let n = dress(g, ped, &mine);
    crate::bodyscale::outfit_changed(entity_of(g, ped).unwrap_or(0));
    n
}

/// The person is gone (deleted or despawned): drop everything tracked for it without calling
/// a native on its handle (dress_back would put clothes on a dead handle). The held kits are let
/// go when this ped's added detail was the last: deleting a ped that had none (a plugin ped that
/// was never undressed) no longer waits on the lower-detail worker or releases other peds' kits.
pub fn forget(ped: [u64; 2]) {
    OFF.lock().unwrap().retain(|x| x.0 != ped);
    JOBS.lock().unwrap().retain(|j| j.0 != ped);
    let last = {
        let mut added = ADDED.lock().unwrap();
        let n = added.len();
        added.retain(|x| x.0 != ped);
        added.len() != n && added.is_empty()
    };
    if last {
        release_kits();
    }
}

/// Tests: records for a ped as undress and add_detail would leave them (no game needed).
#[cfg(test)]
pub(crate) fn note_for_test(ped: [u64; 2]) {
    OFF.lock().unwrap().push((ped, 0x1111, 0x2222));
    ADDED.lock().unwrap().push((ped, 0x3333));
    JOBS.lock().unwrap().push((ped, 0x4444, &[]));
}

/// Whether anything is still recorded for the ped with this handle (pieces taken off, detail
/// added, a lower-detail job queued).
#[cfg(test)]
pub(crate) fn tracks(ped: [u64; 2]) -> bool {
    OFF.lock().unwrap().iter().any(|x| x.0 == ped) || ADDED.lock().unwrap().iter().any(|x| x.0 == ped) || JOBS.lock().unwrap().iter().any(|j| j.0 == ped)
}

pub fn dress_default(g: &Game, ped: [u64; 2], model: u64) {
    let now = crate::scriptthread::call(move || native(GET_EQUIPPED_OUTFIT_FOR_PED, &ped).map_or(0, |r| r[0] as u32)).unwrap_or(0);
    if let Some(&o) = outfits(g, model).first().filter(|_| now == 0) {
        put_on(g, ped, REQUEST_OUTFIT_FROM_PED, 0, move |t| vec![ped[0], ped[1], u64::from(o), 0, u64::from(t)]);
    }
}

/// The outfit a partner-bodied player should wear: `saved` if set, else the model's first (default) outfit.
pub fn default_of(g: &Game, model: u64, saved: u32) -> u32 {
    if saved != 0 { saved } else { outfits(g, model).first().copied().unwrap_or(0) }
}

/// Worn items (body parts left out) whose set is neither 0 nor `keep`: a look not from that outfit
/// (VI-Patch cave 2's "foreign set" rule, as used inside its loaded-save window).
pub fn foreign_items(g: &Game, e: u64, keep: u32) -> usize {
    worn(g, e, false).iter().filter(|x| x.2 != 0 && x.2 != keep).count()
}

pub fn equipped(ped: [u64; 2]) -> u32 {
    crate::scriptthread::call(move || native(GET_EQUIPPED_OUTFIT_FOR_PED, &ped).map_or(0, |r| r[0] as u32)).unwrap_or(0)
}

pub fn wear_hash(g: &Game, ped: [u64; 2], o: u32) -> bool {
    o != 0 && put_on(g, ped, REQUEST_OUTFIT_FROM_PED, 0, move |t| vec![ped[0], ped[1], u64::from(o), 0, u64::from(t)])
}

pub(crate) fn entity_of(g: &Game, h: [u64; 2]) -> Option<u64> {
    let me = crate::game::current_player_ped(g).ok()?;
    let near = crate::people::peds_near(g, me, crate::game::world_position(me)?, 100.0);
    let base = g.base;
    crate::scriptthread::call(move || near.into_iter().find(|&e| crate::scriptthread::handle_of(base, e) == h)).flatten()
}

pub fn toggle(g: &Game) -> String {
    let Some((e, ped, _)) = target(g, true) else { return tr("no player").into() };
    note_player(g);
    note_worn(g);
    if active() {
        let off = my_off();
        JOBS.lock().unwrap().retain(|j| j.0 != ped);
        remove_detail(ped);
        let pre: Vec<u32> = pre_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default().split_whitespace().filter_map(|x| u32::from_str_radix(x, 16).ok()).collect();
        let extra: Vec<u32> = if pre.is_empty() { Vec::new() } else { skin_layers(g, e).into_iter().map(|x| x.0).filter(|k| !pre.contains(k)).collect() };
        let n = if change(g, ped, &extra, &off).is_ok() { off.len() } else { dress(g, ped, &off) };
        if let Some(p) = pre_file() {
            let _ = std::fs::remove_file(p);
        }
        crate::bodyscale::outfit_changed(e);
        if let Some(p) = my_file() {
            let _ = std::fs::remove_file(p);
        }
        return tr("your clothes: {n}/{total} pieces back on").replacen("{n}", &n.to_string(), 1).replacen("{total}", &off.len().to_string(), 1);
    }
    note_worn(g);
    if let Some(p) = pre_file() {
        let _ = std::fs::write(p, worn(g, e, true).iter().map(|x| format!("{:08x} ", x.0)).collect::<String>());
    }
    let worn = strip_me(g, e, ped);
    note_worn(g);
    mend_skin(g, ped);
    add_detail(g, e, ped);
    if let Some(p) = my_file() {
        let _ = std::fs::write(p, worn.iter().map(|(k, v)| format!("{k:08x} {v:08x}
")).collect::<String>());
    }
    crate::log!("outfit: {} pieces off you {worn:08x?}", worn.len());
    format!("{}: {} {}", tr("your clothes"), worn.len(), tr("pieces off"))
}

fn strip_me(g: &Game, e: u64, ped: [u64; 2]) -> Vec<(u32, u32)> {
    let skin = skin_layers(g, e);
    let mut off: Vec<(u32, u32)> = Vec::new();
    for pass in 0..2 {
        let worn = garments(g, e);
        if worn.is_empty() {
            break;
        }
        if pass == 1 {
            crate::log!("outfit: still on you after the first pass: {worn:08x?}");
        }
        let kits: Vec<u32> = worn.iter().map(|x| x.0).collect();
        if change(g, ped, &kits, &[]).is_err() {
            crate::scriptthread::call(move || kits.iter().rev().for_each(|&k| {
                native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(k)]);
            }));
        }
        off.extend(worn.into_iter().filter(|w| !off.contains(w)).collect::<Vec<_>>());
        if !crate::nap(std::time::Duration::from_millis(600)) {
            break;
        }
    }
    let left_g = garments(g, e);
    if !left_g.is_empty() {
        crate::log!("outfit: garments still on you after two passes: {left_g:08x?}");
    }
    refill(g, e, ped, &skin);
    let extra = body_clothing(g, e, ped);
    off.extend(extra.into_iter().filter(|w| !off.contains(w)).collect::<Vec<_>>());
    let acc = accessories(g, e, ped);
    off.extend(acc.into_iter().filter(|w| !off.contains(w)).collect::<Vec<_>>());
    crate::bodyscale::outfit_changed(e);
    // Same finish as undress() on NPCs: an NPC body (played via swap) needs the chest detail / lower layers added.
    add_detail(g, e, ped);
    off
}

fn skin_layers(g: &Game, e: u64) -> Vec<(u32, u32, u32)> {
    let cloth = garments(g, e);
    parts(g, e).1.into_iter().filter(|p| !cloth.iter().any(|c| c.0 == p.0)).map(|p| (p.0, p.1, p.2)).collect()
}

fn refill(g: &Game, e: u64, ped: [u64; 2], before: &[(u32, u32, u32)]) {
    let now: Vec<u32> = parts(g, e).1.iter().map(|p| p.2).collect();
    let off: Vec<u32> = OFF_SKIN.lock().unwrap().iter().map(|o| o.0).collect();
    let gone: Vec<(u32, u32)> = before.iter().filter(|b| b.2 != 0 && !now.contains(&b.2) && !off.contains(&b.0)).map(|b| (b.0, b.1)).collect();
    if !gone.is_empty() {
        crate::log!("outfit: {} skin layers back after undressing: {gone:08x?}", gone.len());
        let _ = change(g, ped, &[], &gone);
    }
}

/// Clothing worn as kits tagged as body parts, which garments() leaves on. Real body parts carry the
/// ped's skin tone tag; a kit with an item and no tone tag, or another tone, is clothing (Lucia's
/// shorts, the XXL swim thong, the beachsexy sarong): taken off. A skin-toned body kit with an item
/// in a texture variant other than the base one (bartender fishnet legs) is put back in the base
/// variant. The upper body mesh and the skin detail kits this file adds are left alone. Returns the
/// (kit, original variant) pairs changed, so dressing back re-applies them as they were.
fn body_clothing(g: &Game, e: u64, ped: [u64; 2]) -> Vec<(u32, u32)> {
    let left: Vec<u32> = worn(g, e, true).into_iter().filter(|x| x.2 != 0).map(|x| x.0).collect();
    let (_, info) = parts(g, e);
    let skin = tone(g, e);
    // The variant the upper body mesh wears is the ped's own skin look (mud, dirt, tan): a lower kit in
    // that same variant is skin, not a pattern, and resetting it to base drew a clean lower body under
    // a muddy upper one (mudpark). Only variants the upper body does not share are reset (fishnet).
    let skin_vars: Vec<u32> = info.iter().filter(|p| p.2 == BODY_UPPERS).map(|p| p.1).collect();
    let ours: Vec<u32> = ADDED.lock().unwrap().iter().filter(|x| x.0 == ped).map(|x| x.1).chain(DETAIL.iter().map(|d| d.0)).chain([LUCIA_LOWER.0]).collect();
    let cands: Vec<(u32, u32, u32, u32)> = info.into_iter().filter(|p| p.2 != BODY_UPPERS && left.contains(&p.0) && !ours.contains(&p.0)).collect();
    crate::log!("outfit: body-tagged kits with an item (kit/var/slot/tone), ped tone {skin:08x}: {cands:08x?}");
    let (off, tinted): (Vec<_>, Vec<_>) = cands.into_iter().partition(|p| is_cloth(p.3, skin));
    let off: Vec<(u32, u32)> = off.into_iter().map(|p| (p.0, p.1)).collect();
    if !off.is_empty() {
        let kits: Vec<u32> = off.iter().map(|x| x.0).collect();
        crate::scriptthread::call(move || kits.iter().for_each(|&k| {
            native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(k)]);
        }));
        crate::log!("outfit: took off clothing tagged as body: {off:08x?}");
    }
    let mut changed = off;
    for p in tinted.into_iter().filter(|p| needs_base(p.1, &skin_vars)) {
        let ok = dress(g, ped, &[(p.0, BASE)]) == 1;
        crate::log!("outfit: body kit {:08x} variant {:08x} -> base {BASE:08x}: {ok}", p.0, p.1);
        if ok {
            changed.push((p.0, p.1));
        }
    }
    changed
}

const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let (mut h, mut i) = (0u32, 0);
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Kit slots that hold accessories or clothing, by name (a slot id is the joaat of its name:
/// bodyuppers = 3817131d, bodynipples = 560bfb65, bodygenitals = 2a7a13a4). Clothes-off left these
/// on because their kits carry no item id, which garments() requires (review D: annabelle's
/// necklace, brittney's gloves, cal_sister's sandals, swimxxl's undies, beachsexy's skirt). The
/// first group was matched against the slot ids in worldsmith.log; the rest are likely names that
/// cost nothing when no slot has them. Hair, head, eyes, teeth, lashes, brows, nails, makeup,
/// piercings, body hair and the body slots are never in this list.
const ACCESSORY_NAMES: [&str; 46] = [
    "necklaces", "rings", "bracelets", "braceletleft", "braceletright", "watches", "anklets", "shoes", "boots", "gloves", "bodychains", "headphones",
    "undies", "shorts", "skirts", "tanktops", "bras", "tshirts", "basetops", "basebottoms",
    "socks", "tights", "stockings", "hosiery", "leggings", "sandals", "chokers", "lanyards", "badges", "hats", "glasses", "sunglasses", "earrings",
    "bags", "belts", "scarves", "masks", "dresses", "tops", "jackets", "pants", "bikinis", "swimwear", "lingerie", "bodysuits", "harnesses",
];
const ACCESSORY_SLOTS: [u32; 46] = {
    let mut out = [0u32; 46];
    let mut i = 0;
    while i < out.len() {
        out[i] = joaat(ACCESSORY_NAMES[i]);
        i += 1;
    }
    out
};

/// Accessory and clothing kits without an item id (garments() and body_clothing() skip them): taken
/// off by slot name. Our own detail kits and Lucia's lower kit are never touched. Kits in slots
/// this file cannot name and that carry no skin tone are logged, so a re-shoot can name the slot of
/// a piece still left on (stockings, choker, lanyard). Returns the (kit, variant) pairs taken off.
fn accessories(g: &Game, e: u64, ped: [u64; 2]) -> Vec<(u32, u32)> {
    let (_, info) = parts(g, e);
    let ours: Vec<u32> = ADDED.lock().unwrap().iter().filter(|x| x.0 == ped).map(|x| x.1).chain(DETAIL.iter().map(|d| d.0)).chain([LUCIA_LOWER.0]).collect();
    let off: Vec<(u32, u32)> = info.iter().filter(|p| is_accessory(p.2) && !ours.contains(&p.0)).map(|p| (p.0, p.1)).collect();
    if !off.is_empty() {
        let kits: Vec<u32> = off.iter().map(|x| x.0).collect();
        crate::scriptthread::call(move || kits.iter().for_each(|&k| {
            native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(k)]);
        }));
        crate::log!("outfit: took off accessories (kit/var): {off:08x?}");
    }
    let unknown: Vec<&(u32, u32, u32, u32)> = info.iter().filter(|p| p.3 == 0 && !is_accessory(p.2) && !KNOWN_BODY_SLOTS.contains(&p.2) && !ours.contains(&p.0)).collect();
    if !unknown.is_empty() {
        crate::log!("outfit: untoned kits left on in unnamed slots (kit/var/slot/tone): {unknown:08x?}");
    }
    off
}

fn is_accessory(slot: u32) -> bool {
    ACCESSORY_SLOTS.contains(&slot)
}

/// Slots known to be the body (names matched in worldsmith.log), left out of the unknown-slot log.
const KNOWN_BODY_SLOTS: [u32; 10] = [BODY_UPPERS, 0x4492_5bfd, 0x864b_03ae, 0x378a_d10c, 0xea24_b45e, 0x96ed_ae5c, 0x83a6_64e7, 0x7c50_ad43, 0xf87b_a513, 0xb7f3_eca1];

/// A skin-toned body kit goes back to the base variant unless it already is there, or the upper body
/// wears the same variant (then it is the ped's own skin texture).
fn needs_base(var: u32, skin_vars: &[u32]) -> bool {
    var != BASE && !skin_vars.contains(&var)
}

/// A body-tagged kit is clothing when it has no skin tone tag, or one other than the ped's.
fn is_cloth(kit_tone: u32, ped_tone: u32) -> bool {
    kit_tone == 0 || ped_tone != 0 && kit_tone != ped_tone
}

pub fn undress_again(g: &Game) {
    let Some((e, ped, _)) = target(g, true) else { return };
    let worn = strip_me(g, e, ped);
    crate::log!("outfit: {} pieces off you again after the game dressed you", worn.len());
}

static GUARDS_BARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn guards_bare() -> bool {
    GUARDS_BARE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn toggle_guards(g: &Game) -> String {
    let bare = !GUARDS_BARE.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
    let mut n = 0;
    for h in crate::people::guards() {
        if bare {
            n += entity_of(g, h).map_or(0, |e| undress(g, e, h));
        } else {
            n += dress_back(g, h);
        }
    }
    (if bare { tr("bodyguards: {n} pieces off") } else { tr("bodyguards: {n} pieces back on") }).replacen("{n}", &n.to_string(), 1)
}

pub fn new_guard(g: &Game, h: [u64; 2]) {
    if guards_bare() && let Some(e) = entity_of(g, h) {
        undress(g, e, h);
    }
}

pub fn worn_dump(g: &Game, me: bool) -> String {
    let Some((e, _, player)) = target(g, me) else { return "nobody".into() };
    let l = worn(g, e, true);
    format!("{} ({:016x}): {} kits: {}", label(g, e, player), model_of(e), l.len(), l.iter().map(|(k, v, i)| format!("{k:08x}:{v:08x}:{i:08x}")).collect::<Vec<_>>().join(" "))
}

/// How many pieces the ped wears (0: an invisible body, which body sizes leaves alone).
pub fn worn_count(g: &Game, e: u64) -> usize {
    worn(g, e, true).len()
}

/// pedtest: how many clothing pieces (body parts left out) the ped wears, as undress counts them.
pub(crate) fn garment_count(g: &Game, e: u64) -> usize {
    garments(g, e).len()
}

/// Body sizes > "Restore all worn pieces": puts back every piece the player wore before the
/// (removed) hide-piece test. The list comes from the fullest "worn on player" line in the log
/// for the current model, so it survives a core reload.
pub fn restore_all(g: &Game) -> String {
    let Some((e, ped, _)) = target(g, true) else { return "no player".into() };
    let Some(text) = crate::log::beside("worldsmith.log").and_then(|p| std::fs::read_to_string(p).ok()) else { return "no log".into() };
    let best = text
        .lines()
        .filter_map(|l| l.split_once("body sizes: worn on player: ").map(|x| x.1))
        .filter_map(|l| l.split_once("; all: ").map(|x| x.1))
        .map(|all| {
            all.split_whitespace()
                .filter_map(|t| {
                    let mut it = t.split(':');
                    Some((u32::from_str_radix(it.next()?, 16).ok()?, u32::from_str_radix(it.next()?, 16).ok()?))
                })
                .collect::<Vec<(u32, u32)>>()
        })
        .max_by_key(Vec::len)
        .unwrap_or_default();
    let now: Vec<u32> = worn(g, e, true).into_iter().map(|x| x.0).collect();
    let missing: Vec<(u32, u32)> = best.into_iter().filter(|x| !now.contains(&x.0)).collect();
    let n = dress(g, ped, &missing);
    if now.is_empty() && n == 0 {
        dress_default(g, ped, model_of(e));
    }
    crate::log!("outfit: restore all: {} of {} missing pieces back", n, missing.len());
    format!("{n} of {} pieces back", missing.len())
}

/// Diagnostic for body sizes: the player's worn kits, marking the skin detail kits the
/// clothes-off code adds (and whether this session still tracks them as added).
pub fn detail_report(g: &Game) -> String {
    let Ok(me) = crate::game::player_ped(g) else { return "no player".into() };
    let l = worn(g, me, true);
    let det: Vec<String> = l.iter().filter(|x| DETAIL.iter().any(|d| d.0 == x.0)).map(|x| format!("{:08x}", x.0)).collect();
    format!(
        "{} kits worn, skin detail kits worn {:?}, tracked as added {}, clothes-off file {}; all: {}",
        l.len(),
        det,
        ADDED.lock().unwrap().len(),
        active(),
        l.iter().map(|(k, v, i)| format!("{k:08x}:{v:08x}:{i:08x}")).collect::<Vec<_>>().join(" ")
    )
}

pub fn wear_near(g: &Game, kit: u32, var: u32, flags: u64) -> String {
    let Some((_, ped, player)) = target(g, false) else { return tr("nobody near").into() };
    if player {
        return tr("nearest is the player: use wear").into();
    }
    let ok = put_on(g, ped, REQUEST_OUTFIT_FOR_PED_FROM_KIT, flags, move |t| vec![ped[0], ped[1], u64::from(kit), u64::from(var), 0, u64::from(t)]);
    format!("{} on (flags {flags})", u8::from(ok))
}

pub fn near(g: &Game, what: &str, kit: u32) -> String {
    let Some((e, ped, false)) = target(g, false) else { return tr("nobody near").into() };
    match what {
        "undress" => format!("{} off, detail {:08x?}", undress(g, e, ped), ADDED.lock().unwrap().iter().filter(|x| x.0 == ped).map(|x| x.1).collect::<Vec<_>>()),
        "dress" => format!("{} back on", dress_back(g, ped)),
        _ => {
            take_off(ped, kit);
            "ok".into()
        }
    }
}

pub fn guard_entities(g: &Game) -> String {
    crate::people::guards().iter().map(|&h| entity_of(g, h).map_or("?".into(), |e| format!("{e:x} tone {:08x} {} kits", tone(g, e), worn(g, e, true).len()))).collect::<Vec<_>>().join("; ")
}

pub fn reown(g: &Game, i: usize, flags: u64) -> String {
    let Some(&h) = crate::people::guards().get(i) else { return tr("no such guard").into() };
    let Some(e) = entity_of(g, h) else { return tr("guard not near").into() };
    let list = outfits(g, model_of(e));
    crate::log!("outfit: guard {i} equipped {:08x}, model outfits {list:08x?}", equipped(h));
    let o = list.first().copied().unwrap_or(0);
    let ok = o != 0 && put_on(g, h, REQUEST_OUTFIT_FROM_PED, flags, move |t| vec![h[0], h[1], u64::from(o), 0, u64::from(t)]);
    format!("guard {i}: outfit {o:08x} flags {flags}: {ok}")
}

pub fn plain_guard(i: usize) -> String {
    let Some(&h) = crate::people::guards().get(i) else { return tr("no such guard").into() };
    let mut all = ADDED.lock().unwrap();
    let mine: Vec<u32> = all.iter().filter(|x| x.0 == h).map(|x| x.1).collect();
    all.retain(|x| x.0 != h);
    drop(all);
    mine.iter().for_each(|&k| take_off(h, k));
    format!("guard {i}: {:08x?} off", mine)
}

pub fn detail_guard(g: &Game, i: usize) -> String {
    let Some(&h) = crate::people::guards().get(i) else { return tr("no such guard").into() };
    let Some(e) = entity_of(g, h) else { return tr("guard not near").into() };
    add_detail(g, e, h);
    format!("guard {i}: {:08x?}", ADDED.lock().unwrap().iter().filter(|x| x.0 == h).map(|x| x.1).collect::<Vec<_>>())
}

pub fn wear_at(g: &Game, e: u64, kit: u32, var: u32, flags: u64) -> String {
    let base = g.base;
    let Some(ped) = crate::scriptthread::call(move || crate::scriptthread::handle_of(base, e)) else { return tr("no handle").into() };
    if kit == 0 {
        return "usage".into();
    }
    if flags == 0xff {
        take_off(ped, kit);
        return "off".into();
    }
    let ok = put_on(g, ped, REQUEST_OUTFIT_FOR_PED_FROM_KIT, flags, move |t| vec![ped[0], ped[1], u64::from(kit), u64::from(var), 0, u64::from(t)]);
    format!("{} on", u8::from(ok))
}

pub fn strip_at(g: &Game, e: u64, on: bool) -> String {
    let base = g.base;
    let Some(ped) = crate::scriptthread::call(move || crate::scriptthread::handle_of(base, e)) else { return tr("no handle").into() };
    if on {
        return format!("{} back on", dress_back(g, ped));
    }
    let n = undress(g, e, ped);
    format!("{n} off, detail {:08x?}", ADDED.lock().unwrap().iter().filter(|x| x.0 == ped).map(|x| x.1).collect::<Vec<_>>())
}

fn tone(g: &Game, e: u64) -> u32 {
    let base = g.base;
    crate::gamethread::call(move || {
        let comp = unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + APPEARANCE)(u64::from(read::<u32>(e + 0x9c)?), 0) };
        if !crate::mem::ptr_ok(comp) {
            return None;
        }
        let mut out = 0u32;
        unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, *mut u32)>(base + PED_TONE)(comp, &mut out) };
        Some(out)
    })
    .flatten()
    .unwrap_or(0)
}

fn kit_tag(d: u64, key: u32) -> u32 {
    let (Some(at), Some(n)) = (read::<u64>(d + 0x30), read::<u16>(d + 0x38)) else { return 0 };
    (0..u64::from(n.min(16))).find(|i| read::<u32>(at + i * 0x18) == Some(key)).and_then(|i| read::<u64>(at + i * 0x18 + 0x10)).and_then(read::<u32>).unwrap_or(0)
}

pub fn tone_dump(g: &Game, e: u64, kits: &[u32]) -> String {
    let base = g.base;
    let ks = kits.to_vec();
    let kt = crate::gamethread::call(move || ks.iter().map(|&k| {
        let d = unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + KIT_DEF)(0, u64::from(k)) };
        (k, if d == 0 { u32::MAX } else { kit_tag(d, TONE) })
    }).collect::<Vec<_>>()).unwrap_or_default();
    format!("ped {:08x}; kits {:08x?}", tone(g, e), kt)
}

pub fn wear(g: &Game, kit: u32, var: u32) -> String {
    let Some((_, ped, _)) = target(g, true) else { return tr("no player").into() };
    format!("{} on", dress(g, ped, &[(kit, var)]))
}

static HELD: Mutex<Vec<(u64, [u64; 2])>> = Mutex::new(Vec::new());

pub fn hold_kits(g: &Game, model: u64) -> bool {
    if HELD.lock().unwrap().iter().any(|x| x.0 == model) {
        return true;
    }
    let Some(&o) = outfits(g, model).first() else { return false };
    let want = || crate::scriptspawn::owns(OUTFIT_TASK);
    let Some((h, _)) = crate::scriptspawn::run_task(g, want, OUTFIT_TASK, REQUEST_OUTFIT_FROM_MODEL, move |t| vec![model, u64::from(o), 0, u64::from(t)]).filter(|(h, _)| h[0] as u32 != 0) else { return false };
    HELD.lock().unwrap().push((model, h));
    true
}

pub fn release_kits() {
    if !crate::nap(std::time::Duration::ZERO) && let Some(t) = WORKER.lock().unwrap().take() {
        let _ = t.join();
    }
    let all: Vec<[u64; 2]> = HELD.lock().unwrap().drain(..).map(|x| x.1).collect();
    if !all.is_empty() {
        crate::scriptthread::call_in(0, || crate::scriptspawn::owns(OUTFIT_TASK), std::time::Duration::from_secs(5), move || all.iter().for_each(|o| {
            native(RELEASE_OUTFIT, &[o[0], o[1]]);
        }));
    }
}

const FEMALE_UPPER: u64 = 0x7818_9D04_8620_5147;
const MALE_UPPER: u64 = 0x84f9_e7fa_4e1f_616d;
const BODY_UPPERS: u32 = 0x3817_131d;
const DETAIL: [(u32, u32); 2] = [(0x768f_20fb, 0x560b_fb65), (0xb3ac_d627, 0x0458_b227)];
const BASE: u32 = 0x44e2_1c90;
const DETAIL_MODEL: u64 = 0x0c33_6006_df26_28f4;
type Donors = &'static [(u32, &'static [u64])];
const LOWER: [(u64, u32, Donors); 2] = [
    (FEMALE_UPPER, 0xc8bc_4e01, &[
        (0xbcd9_9747, &[0x7109_55af_aa45_4943, 0x72e5_748e_3c59_fcc6, 0x2c59_73b6_e4bb_3bc7]),
        (0x9311_440f, &[0x7109_55af_aa45_4943, 0x72e5_748e_3c59_fcc6, 0x34f5_b06d_cd02_00dc]),
        (0xa15a_e0a2, &[0x7109_55af_aa45_4943, 0x0c33_6006_df26_28f4, 0xd9db_513d_dd8d_9fab]),
        (0xc68a_aaa9, &[0x0c33_6006_df26_28f4]),
        (0xe9f4_717c, &[0x701b_45ec_e9ee_f895]),
    ]),
    (MALE_UPPER, 0x2a7a_13a4, &[
        (0xbcd9_9747, &[0xeff0_471e_cd97_c00e, 0xa254_0649_56bb_a3ab, 0xb25c_46f6_7532_7090]),
        (0x9311_440f, &[0xeff0_471e_cd97_c00e, 0x1ec7_0c86_25d4_561b, 0x4e94_7d8f_37c7_2613]),
        (0xa15a_e0a2, &[0xeff0_471e_cd97_c00e, 0x1ec7_0c86_25d4_561b, 0x0c33_6006_df26_28f4]),
        (0xe9f4_717c, &[0xeff0_471e_cd97_c00e, 0xa254_0649_56bb_a3ab, 0xaad4_3d8d_f26b_46e4]),
    ]),
];
const BUDGET: std::time::Duration = std::time::Duration::from_secs(3);
static ADDED: Mutex<Vec<([u64; 2], u32)>> = Mutex::new(Vec::new());
static LEARNT: Mutex<Vec<(u64, u32, u32)>> = Mutex::new(Vec::new());

fn parts(g: &Game, e: u64) -> (u64, Vec<(u32, u32, u32, u32)>) {
    let kits: Vec<(u32, u32)> = worn(g, e, true).into_iter().map(|x| (x.0, x.1)).collect();
    let base = g.base;
    crate::gamethread::call(move || {
        let def = |k: u32| unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + KIT_DEF)(0, u64::from(k)) };
        let mut mesh = 0;
        let l = kits.iter().filter_map(|&(k, v)| {
            let d = def(k);
            let slot = read::<u32>(d + 0x18)?;
            if slot == BODY_UPPERS {
                mesh = read::<u64>(d + 0x10).filter(|&v| crate::mem::ptr_ok(v)).and_then(|v| read::<u64>(v + 8)).unwrap_or(0);
            }
            Some((k, v, slot, kit_tag(d, TONE)))
        }).collect();
        (mesh, l)
    })
    .unwrap_or_default()
}

fn add_detail(g: &Game, e: u64, ped: [u64; 2]) {
    if !crate::people::adult(g, model_of(e)) {
        return;
    }
    let (mesh, worn) = parts(g, e);
    crate::log!("outfit: detail for {:016x}: upper mesh {mesh:016x}, (kit/var/slot/tone) {:08x?}", model_of(e), worn);
    if let Some(why) = unknown_upper(mesh) {
        crate::log!("outfit: detail skipped for {:016x}: upper mesh {mesh:016x} {why}, no detail and no lower piece", model_of(e));
        return;
    }
    let has = |s: u32| worn.iter().any(|x| x.2 == s);
    if mesh == FEMALE_UPPER && hold_kits(g, DETAIL_MODEL) {
        for (kit, slot) in DETAIL {
            if !has(slot) && dress(g, ped, &[(kit, BASE)]) == 1 {
                ADDED.lock().unwrap().push((ped, kit));
            }
        }
    }
    // The lower layer must carry the ped's own skin tone: Lucia's kit is tone 9311440f, so on any
    // other tone it painted her lighter skin over the hips and butt (trailerpark: butt and lower torso
    // paler than the back and arms). Lucia's kit is used only when the tones match (or the ped's tone
    // is unknown); otherwise the tone-matched donor search (LOWER) supplies the piece.
    let skin = tone(g, e);
    let lucia = lower_add() && mesh == FEMALE_UPPER && lucia_fits(skin);
    if lucia && !has(LUCIA_LOWER.1) {
        add_lower(g, ped);
    }
    if donor_lower(lucia, mesh, LOWER_ON.load(std::sync::atomic::Ordering::Relaxed), lower_add())
        && let Some(&(_, slot, donors)) = LOWER.iter().find(|x| x.0 == mesh)
        && !has(slot)
    {
        if has_donor(donors, skin) {
            crate::log!("outfit: ped tone {skin:08x} is not Lucia's {LUCIA_TONE:08x}: lower detail from a tone-matched donor");
            queue_lower(g, ped, slot, donors);
        } else {
            crate::log!("outfit: no lower piece of tone {skin:08x} known for a {} body: lower detail skipped", if mesh == MALE_UPPER { "male" } else { "female" });
        }
    }
}

/// Why an upper body mesh gets no detail: None for the two known meshes (female, male).
fn unknown_upper(mesh: u64) -> Option<&'static str> {
    match mesh {
        FEMALE_UPPER | MALE_UPPER => None,
        0 => Some("not found (no body upper kit worn)"),
        _ => Some("is neither the female nor the male body"),
    }
}

/// The donor table has models for this tone. Male bodies have none for c68aaaa9 (no male model of
/// that tone is in the repo's data), so those are skipped with a log line instead of a worker run.
fn has_donor(donors: Donors, tone: u32) -> bool {
    donors.iter().any(|d| d.0 == tone)
}

/// The tone-matched donor search runs when the experimental LOWER_ON is set, or as the stand-in for
/// Lucia's kit on a female upper body whose tone is not hers. "Add lower detail" alone must not start
/// the donor worker for male bodies (it never added anything to them before).
fn donor_lower(lucia: bool, mesh: u64, lower_on: bool, add: bool) -> bool {
    !lucia && (lower_on || add && mesh == FEMALE_UPPER)
}

/// Lucia's lower kit may go on a ped whose skin tone is hers, or unknown (0).
fn lucia_fits(ped_tone: u32) -> bool {
    ped_tone == 0 || ped_tone == LUCIA_TONE
}

/// Lucia's own lower-body detail (pubic hair): kit and slot, as her bare body wears it natively
/// (kit 5ba5864b / var 44e21c90, slot c8bc4e01, skin tone 9311440f, tagged as a body part).
const LUCIA_LOWER: (u32, u32) = (0x5ba5_864b, 0xc8bc_4e01);
const LUCIA_TONE: u32 = 0x9311_440f;
const LUCIA_KEY: u64 = 0x6B13_B6B4_3F95_9856;

pub fn lower_add() -> bool {
    !crate::toggles::is_on(crate::toggles::NO_LOWER)
}

/// Additive only: request Lucia's lower-detail kit onto the ped into the free slot. Nothing of the
/// ped's own is removed or rewritten; the kit is remembered in ADDED so put back takes off just it.
fn add_lower(g: &Game, ped: [u64; 2]) {
    let mut ok = dress(g, ped, &[(LUCIA_LOWER.0, BASE)]) == 1;
    if !ok && hold_kits(g, LUCIA_KEY) {
        ok = dress(g, ped, &[(LUCIA_LOWER.0, BASE)]) == 1;
    }
    crate::log!("outfit: Lucia's lower detail {:08x} added: {ok}", LUCIA_LOWER.0);
    if ok {
        ADDED.lock().unwrap().push((ped, LUCIA_LOWER.0));
    }
}

pub static LOWER_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static JOBS: Mutex<Vec<([u64; 2], u32, Donors)>> = Mutex::new(Vec::new());
static WORKER: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

fn queue_lower(g: &Game, ped: [u64; 2], slot: u32, donors: Donors) {
    JOBS.lock().unwrap().push((ped, slot, donors));
    let mut w = WORKER.lock().unwrap();
    if w.as_ref().is_some_and(|t| !t.is_finished()) {
        return;
    }
    let g = *g;
    *w = Some(std::thread::spawn(move || {
        loop {
            let job = {
                let mut j = JOBS.lock().unwrap();
                if j.is_empty() { None } else { Some(j.remove(0)) }
            };
            let Some((ped, slot, donors)) = job else { break };
            if !crate::nap(std::time::Duration::ZERO) {
                break;
            }
            lower_detail(&g, ped, slot, donors);
        }
    }));
}

/// Waits for the donor worker's current job (its queue for the ped was already dropped).
fn wait_lower_worker() {
    let t = WORKER.lock().unwrap().take();
    if let Some(t) = t {
        if t.thread().id() == std::thread::current().id() {
            *WORKER.lock().unwrap() = Some(t);
            return;
        }
        let _ = t.join();
    }
}

fn tags(g: &Game, e: u64) -> Option<(u32, u64, Vec<u8>)> {
    let base = g.base;
    crate::gamethread::call(move || {
        let comp = unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + APPEARANCE)(u64::from(read::<u32>(e + 0x9c)?), 0) };
        if !crate::mem::ptr_ok(comp) {
            return None;
        }
        let (n, at) = (read::<u32>(comp + 0x2d0)?, read::<u64>(comp + 0x2d8)?);
        if n == 0 || n > 64 || !crate::mem::ptr_ok(at) {
            return None;
        }
        Some((n, at, crate::mem::read_bytes(at, n as usize * 0x90)?))
    })
    .flatten()
}

fn tag_pairs(t: &(u32, u64, Vec<u8>)) -> Vec<(u32, u32)> {
    let u = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let mut v: Vec<(u32, u32)> = t.2.chunks(0x90).flat_map(|gr| (0..16).filter(|&i| gr[i] < 0x80).map(move |i| (u(gr, 0x10 + i * 8), u(gr, 0x14 + i * 8)))).collect();
    v.sort_unstable();
    v
}

fn set_tags(g: &Game, e: u64, t: &(u32, u64, Vec<u8>)) -> bool {
    let (n, at, bytes) = t.clone();
    let base = g.base;
    crate::gamethread::call(move || {
        let comp = unsafe { std::mem::transmute::<u64, unsafe extern "system" fn(u64, u64) -> u64>(base + APPEARANCE)(u64::from(read::<u32>(e + 0x9c)?), 0) };
        if !crate::mem::ptr_ok(comp) || read::<u32>(comp + 0x2d0)? != n || read::<u64>(comp + 0x2d8)? != at {
            return Some(false);
        }
        crate::mem::read_bytes(at, bytes.len())?;
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
        Some(true)
    })
    .flatten()
    .unwrap_or(false)
}

fn lower_detail(g: &Game, ped: [u64; 2], slot: u32, donors: Donors) {
    let t0 = std::time::Instant::now();
    let Some(e) = entity_of(g, ped) else { return };
    let tone = tone(g, e);
    let Some(&(_, models)) = donors.iter().find(|d| d.0 == tone) else {
        crate::log!("outfit: no lower piece of tone {tone:08x} known");
        return;
    };
    let before = parts(g, e).1;
    let Some(her_tags) = tags(g, e) else { return };
    if before.is_empty() || before.iter().any(|x| x.2 == slot) {
        return;
    }
    let want = || crate::scriptspawn::owns(OUTFIT_TASK);
    let reqs = before.iter().map(|&(kit, var, _, _)| Box::new(move |t: u32| vec![ped[0], ped[1], u64::from(kit), u64::from(var), 0, u64::from(t)]) as Box<dyn FnOnce(u32) -> Vec<u64> + Send>).collect();
    let mut own: Vec<[u64; 2]> = crate::scriptspawn::run_tasks(g, want, OUTFIT_TASK, REQUEST_OUTFIT_FOR_PED_FROM_KIT, reqs).0.into_iter().flatten().filter(|o| o[0] as u32 != 0).collect();
    let her = equipped(ped);
    let Some((whole, _)) = crate::scriptspawn::run_task(g, want, OUTFIT_TASK, REQUEST_OUTFIT_FROM_PED, move |t| vec![ped[0], ped[1], u64::from(her), 0, u64::from(t)]).filter(|(o, _)| o[0] as u32 != 0) else {
        crate::log!("outfit: lower: her outfit {her:08x} not requested, left out");
        release_all(own);
        return;
    };
    own.insert(0, whole);
    if own.len() < before.len() + 1 {
        crate::log!("outfit: lower: only {}/{} own kits held, left out", own.len(), before.len());
    }
    crate::log!("outfit: lower: {} own kits held in {} ms", own.len(), t0.elapsed().as_millis());
    let t0 = std::time::Instant::now();
    let mut keep = None;
    let mut tries = 0;
    let mut cands: Vec<(u64, u32)> = models.iter().flat_map(|&m| outfits(g, m).into_iter().map(move |o| (m, o))).collect();
    {
        let l = LEARNT.lock().unwrap();
        let seen = |c: &(u64, u32), t: u32| l.iter().any(|x| x.0 == c.0 && x.1 == c.1 && x.2 == t);
        cands.retain(|c| seen(c, tone) || !l.iter().any(|x| x.0 == c.0 && x.1 == c.1));
        cands.sort_by_key(|c| !seen(c, tone));
    }
    for (model, o) in cands {
        if own.len() < before.len() + 1 || t0.elapsed() > BUDGET + std::time::Duration::from_secs(2) || tries > 0 && t0.elapsed() > BUDGET || !crate::nap(std::time::Duration::ZERO) {
            break;
        }
        tries += 1;
        let Some((d, thread)) = crate::scriptspawn::run_task(g, want, OUTFIT_TASK, REQUEST_OUTFIT_FROM_MODEL, move |t| vec![model, u64::from(o), 0, u64::from(t)]).filter(|(d, _)| d[0] as u32 != 0) else { continue };
        let mine = own.clone();
        crate::scriptthread::call_in(thread, want, std::time::Duration::from_secs(5), move || {
            for x in std::iter::once(d).chain(mine) {
                native(APPLY_INVENTORY_ITEM_TO_PED, &[ped[0], ped[1], x[0], x[1], 1]);
            }
            native(RELEASE_OUTFIT, &[d[0], d[1]]);
        });
        let mut after = before.clone();
        for _ in 0..12 {
            after = parts(g, e).1;
            if after.iter().any(|x| x.2 == slot) || !crate::nap(std::time::Duration::from_millis(100)) {
                break;
            }
        }
        let piece = after.iter().find(|x| x.2 == slot).copied();
        let got = piece.map_or(0, |x| x.3);
        LEARNT.lock().unwrap().push((model, o, got));
        let r = restore(g, e, ped, &before, &her_tags, &own, piece.filter(|x| x.3 == tone).map(|x| x.0));
        crate::log!("outfit: donor {model:016x}/{o:08x} lower {:08x?} tone {got:08x} (hers {tone:08x}), {}", piece.map(|x| x.0), if r.is_some() { "her look kept" } else { "NOT restored" });
        let Some(k) = r else { break };
        keep = k;
        if keep.is_some() {
            break;
        }
    }
    release_all(own);
    crate::log!("outfit: lower {:08x?} after {tries} tries, {} ms", keep, t0.elapsed().as_millis());
    if let Some(k) = keep {
        ADDED.lock().unwrap().push((ped, k));
    }
}

fn release_all(l: Vec<[u64; 2]>) {
    crate::scriptthread::call_in(0, || crate::scriptspawn::owns(OUTFIT_TASK), std::time::Duration::from_secs(5), move || l.iter().for_each(|o| {
        native(RELEASE_OUTFIT, &[o[0], o[1]]);
    }));
}

fn restore(g: &Game, e: u64, ped: [u64; 2], before: &[(u32, u32, u32, u32)], her_tags: &(u32, u64, Vec<u8>), own: &[[u64; 2]], keep: Option<u32>) -> Option<Option<u32>> {
    let mut keep = keep;
    for round in 0..2 {
        let mine = own.to_vec();
        crate::scriptthread::call_in(0, || crate::scriptspawn::owns(OUTFIT_TASK), std::time::Duration::from_secs(5), move || mine.iter().for_each(|x| {
            native(APPLY_INVENTORY_ITEM_TO_PED, &[ped[0], ped[1], x[0], x[1], 1]);
        }));
        crate::nap(std::time::Duration::from_millis(150));
        let now = parts(g, e).1;
        let new: Vec<u32> = now.iter().map(|x| x.0).filter(|k| Some(*k) != keep && !before.iter().any(|b| b.0 == *k)).collect();
        crate::scriptthread::call(move || new.iter().for_each(|&k| {
            native(REMOVE_OUTFIT_KIT_FROM_PED, &[ped[0], ped[1], u64::from(k)]);
        }));
        let lost: Vec<(u32, u32)> = before.iter().filter(|b| !now.iter().any(|a| a.0 == b.0 && a.1 == b.1)).map(|b| (b.0, b.1)).collect();
        dress(g, ped, &lost);
        let tags_back = set_tags(g, e, her_tags);
        crate::nap(std::time::Duration::from_millis(150));
        let now = parts(g, e).1;
        let kits_ok = before.iter().all(|b| now.iter().any(|a| a.0 == b.0 && a.1 == b.1)) && now.iter().all(|a| Some(a.0) == keep || before.iter().any(|b| b.0 == a.0));
        let mine = tag_pairs(her_tags);
        let t = tags(g, e).map(|t| tag_pairs(&t)).unwrap_or_default();
        let tags_ok = t == mine;
        if kits_ok && tags_ok {
            return Some(keep);
        }
        crate::log!("outfit: tags now {:08x?} / hers {:08x?}", t.iter().filter(|x| !mine.contains(x)).collect::<Vec<_>>(), mine.iter().filter(|x| !t.contains(x)).collect::<Vec<_>>());
        crate::log!("outfit: lower check failed (round {round}): kits {kits_ok}, tags {tags_ok} (written {tags_back}), {} lost, {} new", lost.len(), now.len());
        keep = None;
    }
    None
}

fn remove_detail(ped: [u64; 2]) {
    let mine: Vec<u32> = {
        let mut all = ADDED.lock().unwrap();
        let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|x| x.0 == ped);
        *all = rest;
        mine.into_iter().map(|x| x.1).collect()
    };
    for k in mine {
        take_off(ped, k);
    }
    if ADDED.lock().unwrap().is_empty() {
        release_kits();
    }
}

pub const WORDS: [&str; 131] = [
    "Bags & belts", "Belt bags & pouches", "Belt buckles", "Suspenders", "Bottoms", "Jeans",
    "Leggings", "Pants", "Shorts", "Skirts", "Track pants", "Costumes & uniforms",
    "Body armour", "Costumes", "Holsters", "Medical", "Dresses & one-pieces", "Dresses",
    "Jumpsuits & overalls", "Glasses", "Goggles", "Sunglasses", "Gloves", "Hats & helmets",
    "Bandanas", "Caps", "Hats", "Helmets", "Jewellery", "Anklets",
    "Body chains", "Bracelets", "Necklaces", "Piercings", "Rings", "Watches",
    "Masks & neckwear", "Masks", "Ties & neckwear", "Wraps & balaclavas", "Other", "Aprons",
    "Badges", "Headphones", "Towels", "Shoes", "Boots", "Heels & courts",
    "Sandals & flip-flops", "Sneakers", "Swimwear", "Bikini bottoms & trunks", "Bikini tops", "One-piece swimsuits",
    "Swim & board shorts", "Tops", "Blouses", "Coats", "Crop tops", "Hoodies",
    "Jackets", "Polo shirts", "Shirts", "Sweatshirts", "T-shirts", "Tank tops",
    "Vests & gilets", "Underwear", "Base layer bottoms", "Base layer tops", "Bodices", "Bodysuits",
    "Boxers", "Bras", "Briefs", "Lingerie", "Other underwear", "Socks",
    "Thongs & G-strings", "Body hair", "Armpit hair", "Armpit hair colour", "Body hair colour", "Chest hair",
    "Chest hair colour", "Leg hair", "Leg hair colour", "Pubic hair colour", "Brows & lashes", "Eyebrow colour",
    "Eyebrows", "Eyelash colour", "Eyelashes", "Facial hair", "Beard colour", "Beards",
    "Moustache colour", "Moustaches", "Hair", "Hair accessories", "Hair colour", "Hair styles",
    "Makeup", "Blush", "Brow makeup", "Eye shadow", "Eyeliner", "Lash makeup",
    "Lash makeup colour", "Lipstick", "Nails", "Fingernails", "Toenails", "Skin details",
    "Acne", "Blood", "Body paint", "Bruises", "Cellulite", "Dirt",
    "Fine body hair", "Scars", "Skin detail", "Stretch marks", "Tattoos", "Back tattoos",
    "Chest tattoos", "Face tattoos", "Stomach tattoos", "Teeth", "Grills",
];

pub const LOOKS: usize = 20;

fn looks() -> std::sync::MutexGuard<'static, Vec<Option<(u64, Vec<(u32, u32, bool)>)>>> {
    static L: Mutex<Vec<Option<(u64, Vec<(u32, u32, bool)>)>>> = Mutex::new(Vec::new());
    let mut l = L.lock().unwrap();
    if l.is_empty() {
        *l = vec![None; LOOKS];
        let text = crate::log::beside("looks.txt").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        for line in text.lines() {
            let mut w = line.split(' ');
            let (Some(k), Some(m)) = (w.next().and_then(|x| x.parse::<usize>().ok()), w.next().and_then(|x| u64::from_str_radix(x, 16).ok())) else { continue };
            let kits = w.filter_map(|x| {
                let mut p = x.split(':');
                Some((u32::from_str_radix(p.next()?, 16).ok()?, u32::from_str_radix(p.next()?, 16).ok()?, p.next()? == "c"))
            });
            if k < LOOKS {
                l[k] = Some((m, kits.collect()));
            }
        }
    }
    l
}

fn save_looks(l: &[Option<(u64, Vec<(u32, u32, bool)>)>]) {
    let text: String = l.iter().enumerate().filter_map(|(k, x)| {
        let (m, kits) = x.as_ref()?;
        Some(format!("{k} {m:016x} {}\n", kits.iter().map(|(a, b, c)| format!("{a:08x}:{b:08x}:{}", if *c { "c" } else { "b" })).collect::<Vec<_>>().join(" ")))
    }).collect();
    if let Some(p) = crate::log::beside("looks.txt") {
        let _ = std::fs::write(p, text);
    }
}

static LOOK_NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn look_is_now(k: usize) -> bool {
    LOOK_NOW.load(std::sync::atomic::Ordering::Relaxed) == k + 1
}

pub fn step_look(g: &Game, d: isize) -> String {
    let filled: Vec<usize> = looks().iter().enumerate().filter(|x| x.1.is_some()).map(|x| x.0).collect();
    if filled.is_empty() {
        return tr("no saved looks yet").into();
    }
    let now = LOOK_NOW.load(std::sync::atomic::Ordering::Relaxed);
    let at = filled.iter().position(|&k| k + 1 == now).map_or(if d > 0 { -1 } else { filled.len() as isize }, |i| i as isize);
    look_activate(g, filled[(at + d).rem_euclid(filled.len() as isize) as usize], false)
}

pub fn look_label(k: usize) -> String {
    if looks().get(k).is_some_and(Option::is_some) { format!("{} {}", tr("Look"), k + 1) } else { format!("{} {}: {}", tr("Look"), k + 1, tr("empty")) }
}

pub fn look_activate(g: &Game, k: usize, over: bool) -> String {
    let Some((e, ped, _)) = target(g, true) else { return tr("no player").into() };
    let m = model_of(e);
    let saved = looks().get(k).cloned().flatten();
    match saved {
        Some((sm, kits)) if !over => {
            if !grown(g, e) {
                return tr("Not available for this character").into();
            }
            keep_before(ped, m);
            let whole = sm == m;
            let want: Vec<(u32, u32)> = kits.iter().filter(|x| whole || x.2).map(|x| (x.0, x.1)).collect();
            let mut owners: Vec<u64> = want.iter().map(|x| owner_of(x.0)).filter(|&o| o != 0 && o != m).collect();
            owners.dedup();
            for o in owners.into_iter().take(WARDROBES_MAX) {
                let _ = hold_wardrobe(g, o);
            }
            note_worn(g);
            let now = worn(g, e, true);
            let off: Vec<u32> = now.iter().filter(|x| (whole || x.2 != 0) && !want.iter().any(|w| w.0 == x.0)).map(|x| x.0).collect();
            let r = change(g, ped, &off, &want);
            crate::nap(std::time::Duration::from_millis(300));
            note_worn(g);
            if !whole {
                mend_skin(g, ped);
            }
            if r.is_ok() {
                LOOK_NOW.store(k + 1, std::sync::atomic::Ordering::Relaxed);
            }
            match r {
                Ok(()) => format!("{} {}{}", tr("Look"), k + 1, if whole { String::new() } else { format!(" ({})", tr("clothes only: saved on someone else")) }),
                Err(e) => format!("{}: {e}", tr("Not put on")),
            }
        }
        _ => {
            let kits: Vec<(u32, u32, bool)> = worn(g, e, true).into_iter().map(|x| (x.0, x.1, x.2 != 0)).collect();
            if kits.is_empty() {
                return tr("nothing worn to save").into();
            }
            let mut l = looks();
            l[k] = Some((m, kits));
            save_looks(&l);
            format!("{} {} {}", tr("Look"), k + 1, tr("saved"))
        }
    }
}

static INVISIBLE: Mutex<Option<(u64, u32)>> = Mutex::new(None);

pub fn invisible() -> bool {
    INVISIBLE.lock().unwrap().is_some()
}

pub fn toggle_invisible(g: &Game) -> String {
    let Some((e, ped, _)) = target(g, true) else { return tr("no player").into() };
    let kept = INVISIBLE.lock().unwrap().take();
    if let Some((_, c)) = kept {
        let ok = wear_collection(g, ped, c);
        release_collection(c);
        note_worn(g);
        return if ok { format!("{}: {}", tr("Invisible body"), tr("off")) } else { tr("could not put it back").into() };
    }
    let all = worn(g, e, true);
    let clothes: Vec<(u32, u32)> = all.iter().filter(|x| x.2 != 0).map(|x| (x.0, x.1)).collect();
    if clothes.is_empty() {
        return tr("nothing worn to save").into();
    }
    let made = crate::scriptthread::call(move || {
        let keep = native(REQUEST_COLLECTION, &[])?[0] as u32;
        let only = native(REQUEST_COLLECTION, &[])?[0] as u32;
        if keep & 0xffff == 0xffff || only & 0xffff == 0xffff {
            return None;
        }
        native(COPY_PED_OUTFIT_TO_COLLECTION, &[ped[0], ped[1], u64::from(keep)]);
        for (k, v) in clothes {
            native(INSERT_COLLECTION_ITEM, &[u64::from(only), u64::from(k) | u64::from(v) << 32]);
        }
        Some((keep, only))
    })
    .flatten();
    let Some((keep, only)) = made else { return tr("no free outfit collection").into() };
    let ok = wear_collection(g, ped, only);
    release_collection(only);
    if !ok {
        release_collection(keep);
        return tr("the game refused it").into();
    }
    *INVISIBLE.lock().unwrap() = Some((model_of(e), keep));
    format!("{}: {}", tr("Invisible body"), tr("on"))
}

const LOWER_ITEM: u32 = 0x886c_025c;

const PUBIC_HAIR: [u32; 8] = [0x1058_a252, 0x3abe_d547, 0x5a0a_328b, 0x7697_8833, 0x7e84_3f4d, 0x87f5_8d72, 0xab81_1a72, 0xd3d9_803d];
static OFF_SKIN: Mutex<Vec<(u32, u32, u32)>> = Mutex::new(Vec::new());

pub fn skin_pieces(g: &Game) -> Vec<(u64, String)> {
    if note_worn(g).is_none() {
        return Vec::new();
    }
    let Some((e, _, _)) = target(g, true) else { return Vec::new() };
    let cloth = garments(g, e);
    let label = |kit: u32| {
        if PUBIC_HAIR.contains(&kit) {
            return tr("Pubic hair").to_string();
        }
        items(true).iter().find(|x| x.0 == kit).map_or_else(|| format!("{} {kit:08x}", tr("Skin")), |x| format!("{} {kit:08x}", tr(x.2)))
    };
    let mut v: Vec<(u64, String)> = worn(g, e, true)
        .into_iter()
        .filter(|x| !cloth.iter().any(|c| c.0 == x.0) && !items(false).iter().any(|i| i.0 == x.0))
        .map(|(k, var, _)| (u64::from(k) | u64::from(var) << 32, label(k)))
        .collect();
    let off: Vec<(u64, String)> = OFF_SKIN.lock().unwrap().iter().filter(|o| !v.iter().any(|x| x.0 as u32 == o.0)).map(|o| (u64::from(o.0) | u64::from(o.1) << 32, label(o.0))).collect();
    v.extend(off);
    v
}

pub fn toggle_skin(g: &Game, kit: u32, var: u32) -> String {
    let Some((e, ped, _)) = target(g, true) else { return tr("no player").into() };
    if !grown(g, e) {
        return tr("Not available for this character").into();
    }
    keep_before(ped, model_of(e));
    let r = if is_worn(kit) {
        let slot = parts(g, e).1.iter().find(|p| p.0 == kit).map_or(0, |p| p.2);
        OFF_SKIN.lock().unwrap().push((kit, var, slot));
        change(g, ped, &[kit], &[]).map(|()| tr("Taken off"))
    } else {
        OFF_SKIN.lock().unwrap().retain(|o| o.0 != kit);
        change(g, ped, &[], &[(kit, var)]).map(|()| tr("Put on"))
    };
    crate::nap(std::time::Duration::from_millis(300));
    note_worn(g);
    r.map_or_else(|e| format!("{}: {e}", tr("the game refused it")), String::from)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unknown_upper_mesh_is_reported() {
        assert!(super::unknown_upper(super::FEMALE_UPPER).is_none());
        assert!(super::unknown_upper(super::MALE_UPPER).is_none());
        assert!(super::unknown_upper(0).is_some());
        assert!(super::unknown_upper(0x1234_5678_9abc_def0).is_some());
    }

    #[test]
    fn donor_tones() {
        let fem = super::LOWER.iter().find(|x| x.0 == super::FEMALE_UPPER).unwrap().2;
        let male = super::LOWER.iter().find(|x| x.0 == super::MALE_UPPER).unwrap().2;
        for t in [0xbcd9_9747, 0x9311_440f, 0xa15a_e0a2, 0xc68a_aaa9, 0xe9f4_717c] {
            assert!(super::has_donor(fem, t));
        }
        assert!(super::has_donor(male, 0xa15a_e0a2));
        assert!(!super::has_donor(male, 0xc68a_aaa9));
        assert!(!super::has_donor(fem, 0));
    }

    #[test]
    fn donor_models_are_nudists() {
        // newpeds5: every donor is a nudist model of ped-models.tsv (or the one unnamed female
        // donor 701b45ece9eef895). Female-upper donors are a_f_ models; the male table holds one
        // female model (a_f_y_aa_nudist, tone a15ae0a2) next to two male ones, flagged for live.
        let Ok(t) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lists-extract/out/ped-models.tsv")) else { return };
        let name = |k: u64| t.lines().find(|l| u64::from_str_radix(l.split('\t').next().unwrap_or(""), 16) == Ok(k)).and_then(|l| l.split('\t').nth(2)).unwrap_or("").to_string();
        for (mesh, _, donors) in super::LOWER {
            for &(_, keys) in donors {
                for &k in keys {
                    let n = name(k);
                    if k == 0x701b_45ec_e9ee_f895 {
                        assert_eq!(n, "?");
                        continue;
                    }
                    assert!(n.contains("_nudist"), "{k:016x} {n}");
                    if mesh == super::FEMALE_UPPER || k == 0x0c33_6006_df26_28f4 {
                        assert!(n.starts_with("a_f_"), "{n}");
                    } else {
                        assert!(n.starts_with("a_m_"), "{n}");
                    }
                }
            }
        }
    }

    #[test]
    fn change_into_takes_off_only_kits_not_saved() {
        let worn = [(1, 10), (2, 20), (3, 30)];
        assert_eq!(super::not_in(&worn, &[(1, 11), (3, 30)]), [(2, 20)], "kit 1 in another variant stays: it went on from the list");
        assert!(super::not_in(&worn, &worn).is_empty());
        assert_eq!(super::not_in(&worn, &[]), worn);
    }

    #[test]
    fn cloth_rule() {
        assert!(super::is_cloth(0, 0x9311_440f));
        assert!(super::is_cloth(0xbcd9_9747, 0x9311_440f));
        assert!(!super::is_cloth(0x9311_440f, 0x9311_440f));
        assert!(!super::is_cloth(0x9311_440f, 0));
        assert!(super::lucia_fits(0x9311_440f));
        assert!(super::lucia_fits(0));
        assert!(super::needs_base(0x1234_5678, &[super::BASE]));
        assert!(!super::needs_base(0x1234_5678, &[0x1234_5678]));
        assert!(!super::needs_base(super::BASE, &[]));
        assert!(!super::lucia_fits(0xbcd9_9747));
        // donor stand-in only for a female body off Lucia's tone; males only with LOWER_ON
        assert!(super::donor_lower(false, super::FEMALE_UPPER, false, true));
        assert!(!super::donor_lower(false, super::MALE_UPPER, false, true));
        assert!(super::donor_lower(false, super::MALE_UPPER, true, true));
        assert!(!super::donor_lower(true, super::FEMALE_UPPER, true, true));
    }

    #[test]
    fn accessory_slots_by_name() {
        // slot ids seen in worldsmith.log: bodyuppers, bodynipples, bodygenitals, necklaces, gloves, shoes, undies, skirts
        assert_eq!(super::joaat("bodyuppers"), super::BODY_UPPERS);
        assert_eq!(super::joaat("bodynipples"), 0x560b_fb65);
        assert_eq!(super::joaat("bodygenitals"), 0x2a7a_13a4);
        for s in [0x284f_1925, 0xeabe_0032, 0xd7c6_badd, 0x768b_c00a, 0xa0e3_ab7f] {
            assert!(super::is_accessory(s), "{s:08x}");
        }
        // body, hair, head, eyes, teeth, lashes, brows, nails, piercings, the detail and lower slots stay
        for s in super::KNOWN_BODY_SLOTS.iter().copied().chain([0x560b_fb65, 0x0458_b227, 0xc8bc_4e01, 0x2a7a_13a4, 0x1b2a_e76c, super::joaat("piercings")]) {
            assert!(!super::is_accessory(s), "{s:08x}");
        }
        let mut all = super::ACCESSORY_SLOTS.to_vec();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), super::ACCESSORY_SLOTS.len());
    }

    #[test]
    fn only_the_most_recent_peds_keep_records() {
        let mut v: Vec<([u64; 2], u32)> = vec![([1, 1], 10), ([2, 2], 20), ([1, 1], 11), ([3, 3], 30), ([4, 4], 40), ([3, 3], 31)];
        super::keep_recent_peds(&mut v, |x| x.0, 2);
        assert_eq!(v, vec![([3, 3], 30), ([4, 4], 40), ([3, 3], 31)]);
        let mut few = vec![([5, 5], 1u32)];
        super::keep_recent_peds(&mut few, |x| x.0, 2);
        assert_eq!(few.len(), 1);
    }
}
