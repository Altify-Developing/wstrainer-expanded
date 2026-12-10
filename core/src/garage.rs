// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::mem::{ptr_ok, read};

pub fn joaat(s: &str) -> u32 {
    let mut h: u32 = 0;
    for &c in s.as_bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

const REASON_ADD: u32 = 0xBC94_03C8;

pub fn create_item(g: &Game, ped: u64, parent: u64, slot: u32, hash: u32) -> Result<(), String> {
    create_stack(g, ped, parent, slot, hash, 1)
}

pub fn create_stack(g: &Game, ped: u64, parent: u64, slot: u32, hash: u32, count: i64) -> Result<(), String> {
    create_as(g, ped, parent, slot, hash, count, REASON_ADD)
}

pub fn create_as(g: &Game, ped: u64, parent: u64, slot: u32, hash: u32, count: i64, reason: u32) -> Result<(), String> {
    arm_tick();
    let Some(guid) = read::<[u64; 2]>(parent + 0x20) else { return Err(tr("parent unreadable").into()) };
    let id = read::<u32>(ped + 0x9c).unwrap_or(0);
    let base = g.base;
    crate::gamethread::call(move || unsafe { add_one(base, id, guid, slot, hash, count, reason) }).unwrap_or_else(|| Err(tr("game thread timeout").into()))
}

pub fn create_many(g: &Game, ped: u64, parent: u64, items: &[(u32, u32)], reason: u32) -> usize {
    arm_tick();
    let Some(guid) = read::<[u64; 2]>(parent + 0x20) else { return 0 };
    let id = read::<u32>(ped + 0x9c).unwrap_or(0);
    let base = g.base;
    items
        .chunks(64)
        .map(|c| {
            let c = c.to_vec();
            crate::gamethread::call(move || c.iter().filter(|&&(slot, hash)| unsafe { add_one(base, id, guid, slot, hash, 1, reason) }.is_ok()).count()).unwrap_or(0)
        })
        .sum()
}

unsafe fn add_one(base: u64, id: u32, guid: [u64; 2], slot: u32, hash: u32, count: i64, reason: u32) -> Result<(), String> {
    unsafe {
        let inv_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050a_b0d0);
        let inv = inv_of(id);
        if !ptr_ok(inv) {
            return Err(tr("no inventory").to_string());
        }
        let begin: unsafe extern "system" fn(u64, u32, u8, u64) -> u64 = std::mem::transmute(base + 0x02ec_2410);
        let mut txn = begin(inv, reason, 0, 0);
        if txn == 0 {
            return Err(tr("begin refused").to_string());
        }
        #[repr(C, align(16))]
        struct Op([u8; 0x240]);
        let mut op = Op([0; 0x240]);
        let zero = [0u64; 2];
        let init: unsafe extern "system" fn(*mut Op, u32, i64, *const [u64; 2], u32, u8, u32, *const [u64; 2], u64, u8) =
            std::mem::transmute(base + 0x02eb_a520);
        init(&mut op, hash, count, &guid, slot, 0, reason, &zero, 0, 1);
        let add: unsafe extern "system" fn(u64, *mut Op, u8) -> u8 = std::mem::transmute(base + 0x015a_4f20);
        let ok = add(txn, &mut op, 0);
        let drop_op: unsafe extern "system" fn(*mut Op) = std::mem::transmute(base + 0x00bf_e920);
        drop_op(&mut op);
        let submit: unsafe extern "system" fn(u64, *mut u32, *mut u64) = std::mem::transmute(base + 0x00da_aba0);
        let mut out = 0u32;
        submit(inv, &mut out, &mut txn);
        if ok == 0 { Err(format!("op refused (txn id {out:#x})")) } else { Ok(()) }
    }
}

const REASON_REMOVE: u32 = 0x3B8F_078A;

pub fn remove_item(g: &Game, ped: u64, item: u64) -> Result<(), String> {
    remove_as(g, ped, item, REASON_REMOVE, 0)
}

pub fn remove_as(g: &Game, ped: u64, item: u64, reason: u32, tag: u32) -> Result<(), String> {
    arm_tick();
    let (Some(key), Some(count), Some(def)) = (read::<[u64; 2]>(item + 0x20), read::<i64>(item + 0x18), read::<u64>(item + 0x38)) else {
        return Err(tr("item unreadable").into());
    };
    let hash = read::<u32>(def + 0x08).unwrap_or(0);
    let id = read::<u32>(ped + 0x9c).unwrap_or(0);
    let g = *g;
    crate::gamethread::call(move || unsafe {
        let base = g.base;
        let inv_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050a_b0d0);
        let inv = inv_of(id);
        if !ptr_ok(inv) {
            return Err(tr("no inventory").to_string());
        }
        let begin: unsafe extern "system" fn(u64, u32, u8, u64) -> u64 = std::mem::transmute(base + 0x02ec_2410);
        let mut txn = begin(inv, reason, 0, 0);
        if txn == 0 {
            return Err(tr("begin refused").to_string());
        }
        #[repr(C, align(16))]
        struct Op([u8; 0x40]);
        let mut op = Op([0; 0x40]);
        op.0[0x0c..0x10].copy_from_slice(&tag.to_le_bytes());
        op.0[0x10..0x14].copy_from_slice(&reason.to_le_bytes());
        op.0[0x18..0x20].copy_from_slice(&key[0].to_le_bytes());
        op.0[0x20..0x28].copy_from_slice(&key[1].to_le_bytes());
        op.0[0x28..0x30].copy_from_slice(&count.to_le_bytes());
        op.0[0x30..0x34].copy_from_slice(&hash.to_le_bytes());
        let add: unsafe extern "system" fn(u64, *mut Op, u8) -> u8 = std::mem::transmute(base + 0x01d8_2990);
        let ok = add(txn, &mut op, 0);
        let submit: unsafe extern "system" fn(u64, *mut u32, *mut u64) = std::mem::transmute(base + 0x00da_aba0);
        let mut out = 0u32;
        submit(inv, &mut out, &mut txn);
        if ok == 0 { Err(tr("op refused").to_string()) } else { Ok(()) }
    })
    .unwrap_or_else(|| Err(tr("game thread timeout").into()))
}

#[derive(Clone, Copy)]
pub struct Item {
    pub ptr: u64,
    pub hash: u32,
    pub parent: u64,
    pub slot: u32,
    pub key: [u8; 16],
}

fn inventory(g: &Game, ped: u64) -> u64 {
    let (base, id) = (g.base, read::<u32>(ped + 0x9c).unwrap_or(0));
    crate::gamethread::call(move || unsafe {
        let inv_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050a_b0d0);
        inv_of(id)
    })
    .unwrap_or(0)
}

pub fn items(g: &Game, ped: u64) -> Vec<Item> {
    let inv = inventory(g, ped);
    let Some(c) = read::<u64>(inv + 0x10).filter(|&c| ptr_ok(c)) else { return Vec::new() };
    let (Some(n), Some(groups)) = (read::<u32>(c + 0x60), read::<u64>(c + 0x68).filter(|&p| ptr_ok(p))) else { return Vec::new() };
    let mut out = Vec::new();
    for gi in 0..u64::from(n.min(4096)) {
        let grp = groups + gi * 400;
        let Some(ctl) = read::<[u8; 16]>(grp) else { continue };
        for (k, &cb) in ctl.iter().enumerate() {
            if cb >= 0x80 {
                continue;
            }
            let Some(ptr) = read::<u64>(grp + 16 + k as u64 * 24 + 16).filter(|&p| ptr_ok(p)) else { continue };
            let hash = read::<u64>(ptr + 0x38).and_then(|d| read::<u32>(d + 0x08)).unwrap_or(0);
            let key = read::<[u8; 16]>(grp + 16 + k as u64 * 24).unwrap_or_default();
            out.push(Item { ptr, hash, parent: read(ptr + 0x30).unwrap_or(0), slot: read(ptr + 0x40).unwrap_or(0), key });
        }
    }
    out
}

fn spot_of(slot: u32) -> Option<u32> {
    (0..40).find(|&k| joaat(&format!("slotid_vehicle_{k}")) == slot)
}

pub struct Garage {
    pub item: u64,
    pub spots: u32,
    pub property: u32,
}

pub fn garages(all: &[Item]) -> Vec<Garage> {
    let size = |h: u32| (1..=10).find(|&n| joaat(&format!("garage_{n:02}")) == h);
    let by = |p: u64| all.iter().find(|i| i.ptr == p);
    all.iter()
        .filter_map(|i| {
            let spots = size(i.hash)?;
            let property = by(by(i.parent)?.parent)?.hash;
            Some(Garage { item: i.ptr, spots, property })
        })
        .collect()
}

pub fn cars(all: &[Item]) -> Vec<Item> {
    all.iter().filter(|i| spot_of(i.slot).is_some() && i.hash != 0).copied().collect()
}

fn shown_spots(n: u32) -> std::ops::Range<u32> {
    if n == 1 { 0..1 } else { 1..n }
}

fn shown(g: &Garage) -> Vec<u32> {
    let r: Vec<u32> = shown_spots(g.spots).collect();
    r
}

pub fn free_spot(all: &[Item]) -> Option<(Garage, u32)> {
    let mut gs = garages(all);
    gs.sort_by_key(|g| g.spots);
    gs.into_iter().find_map(|g| {
        let spot = shown(&g).into_iter().find(|&k| !all.iter().any(|i| i.parent == g.item && spot_of(i.slot) == Some(k)))?;
        Some((g, spot))
    })
}

fn wait_new(g: &Game, ped: u64, parent: u64, slot: u32, before: &[Item]) -> Option<u64> {
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Some(i) = items(g, ped).into_iter().find(|i| i.parent == parent && i.slot == slot && !before.iter().any(|b| b.ptr == i.ptr)) {
            return Some(i.ptr);
        }
    }
    None
}

pub fn copy_car(g: &Game, ped: u64, src: u64) -> Result<String, String> {
    let all = items(g, ped);
    let Some(car) = all.iter().find(|i| i.ptr == src).copied() else { return Err(tr("car not found").into()) };
    let Some((garage, spot)) = free_spot(&all) else { return Err(tr("no free garage spot").into()) };
    let slot = joaat(&format!("slotid_vehicle_{spot}"));
    create_item(g, ped, garage.item, slot, car.hash)?;
    let root = wait_new(g, ped, garage.item, slot, &all).ok_or(tr("the car item did not appear"))?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    let now = items(g, ped);
    let mut made = 0;
    for part in all.iter().filter(|i| i.parent == src) {
        if now.iter().any(|i| i.parent == root && i.slot == part.slot) {
            continue;
        }
        create_item(g, ped, root, part.slot, part.hash)?;
        made += 1;
    }
    let mut d = data_of(src).ok_or(tr("source vehicle data unreadable"))?;
    put(&mut d, 0x5c, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()) | 1);
    d[0x6c - 0x50] = 0x30;
    put(&mut d, 0x70, garage.property);
    set_item_data(g, ped, root, &d)?;
    Ok(tr("copied with {made} parts to spot {spot} of garage {garage}").replacen("{made}", &made.to_string(), 1).replacen("{spot}", &spot.to_string(), 1).replacen("{garage}", &format!("{:08x}", garage.property), 1))
}

fn rebuild(g: &Game, ped: u64, hash: u32, data: &VehicleData, parent: u64, slot: u32) -> Result<u64, String> {
    let before = items(g, ped);
    create_item(g, ped, parent, slot, hash)?;
    let root = wait_new(g, ped, parent, slot, &before).ok_or(tr("the car item did not appear"))?;
    set_item_data(g, ped, root, data)?;
    Ok(root)
}

pub fn swap_cars(g: &Game, ped: u64, a: u64, b: u64) -> Result<String, String> {
    let all = items(g, ped);
    let (Some(ca), Some(cb)) = (all.iter().find(|i| i.ptr == a).copied(), all.iter().find(|i| i.ptr == b).copied()) else { return Err(tr("car not found").into()) };
    let (Some(pa), Some(pb)) = (place_of(a), place_of(b)) else { return Err(tr("car unreadable").into()) };
    trade(g, ped, ca, cb, pb, pa)?;
    Ok("swapped".into())
}

pub fn model_name(veh: u64) -> Option<String> {
    let h = read::<u32>(read::<u64>(veh + 0x20)? + 0x68)?;
    let text = crate::props::data_text("vehicle-names.txt")?;
    text.lines().map(str::trim).find(|n| joaat(n) == h).map(str::to_string)
}

const STOCK_PRESET: u32 = 0xa9a6_5866;

pub(crate) fn add_record(g: &Game, veh: u64, full: bool) -> Option<u32> {
    let base = g.base;
    let r = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        crate::scriptthread::native(0xB06B_500D_CD93_7238, &[h[0], h[1], u64::from(full)])
    })??;
    Some(r[0] as u32).filter(|&k| k != 0)
}

pub fn make_mine(g: &Game, ped: u64, veh: u64) -> Result<String, String> {
    let name = model_name(veh).ok_or(tr("unknown model (not in vehicles.txt)"))?;
    let hash = joaat(&format!("vehiclespec_{name}_base_spec_item"));
    let all = items(g, ped);
    let owner = cars(&all)
        .iter()
        .filter(|c| read::<u8>(c.ptr + 0x6d).is_some_and(|f| f & 0x08 != 0))
        .find_map(|c| read::<u32>(c.ptr + 0x58))
        .ok_or(tr("no active car out: take your active car out once, so the mod knows who you are"))?;
    let (garage, spot) = free_spot(&all).ok_or(tr("no free garage spot"))?;
    crate::spawn::clear_slot(g, veh, crate::spawn::TRACKER_SLOT);
    let key = add_record(g, veh, true).ok_or(tr("the game made no record (50 in use?)"))?;
    let mut d: VehicleData = [0; 0x38];
    put(&mut d, 0x68, key);
    put(&mut d, 0x58, owner);
    put(&mut d, 0x5c, car_serial(g, veh));
    put(&mut d, 0x7c, STOCK_PRESET);
    d[0x80 - 0x50] = 1;
    d[0x6c - 0x50] = 0x30;
    put(&mut d, 0x70, garage.property);
    rebuild(g, ped, hash, &d, garage.item, joaat(&format!("slotid_vehicle_{spot}")))?;
    Ok(format!("{name} is yours, as it looks: spot {spot} of garage {:08x} (record {key:08x})", garage.property))
}

/// Seconds the twin active car check keeps running after the trainer last changed the inventory.
const TICK_AFTER_CHANGE: u64 = 300;
/// Until when (seconds since 1970) the check runs; u64::MAX until the first check of this core,
/// so a twin left by an earlier session or core is still parked once.
static ARMED_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A garage feature changed the inventory: check for two active cars for the next minutes.
fn arm_tick() {
    ARMED_UNTIL.fetch_max(now_secs() + TICK_AFTER_CHANGE, std::sync::atomic::Ordering::Relaxed);
}

/// Every 2 s, and only while armed (the first check, then for a while after an inventory change).
fn tick_due(now: u64, last: u64, armed_until: u64) -> bool {
    now >= last.saturating_add(2) && now <= armed_until
}

pub fn tick(g: &Game) {
    use std::sync::atomic::Ordering::Relaxed;
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = now_secs();
    if !tick_due(now, LAST.load(Relaxed), ARMED_UNTIL.load(Relaxed)) {
        return;
    }
    LAST.store(now, Relaxed);
    let Ok(ped) = crate::game::player_ped(g) else { return };
    let all = items(g, ped);
    if all.is_empty() {
        return;
    }
    // the first real check done: from now on only after a change (u64::MAX becomes now)
    let _ = ARMED_UNTIL.compare_exchange(u64::MAX, now, Relaxed, Relaxed);
    let marked: Vec<Item> = cars(&all).into_iter().filter(|c| read::<u8>(c.ptr + 0x44) == Some(1)).collect();
    let out = |c: &Item| read::<u8>(c.ptr + 0x6d).is_some_and(|f| f & 0x08 != 0);
    for c in &marked {
        let owner = read::<u32>(c.ptr + 0x58);
        let twin = marked.iter().any(|o| o.ptr != c.ptr && read::<u32>(o.ptr + 0x58) == owner && out(o));
        if out(c) || !twin {
            continue;
        }
        let Some((garage, spot)) = free_spot(&all) else { return crate::log!("garage: two active cars, no free spot to park one") };
        let r = move_car(g, ped, c.ptr, garage.item, spot, garage.property);
        crate::log!("garage: parked the previous active car at spot {spot} of garage {:08x}: {r:?}", garage.property);
        return;
    }
}

pub fn copy_look(g: &Game, from: u64, to: u64) -> usize {
    let hashes = look_of(g, from);
    crate::log!("copy_look: {} items from {from:#x}", hashes.len());
    crate::spawn::install_items(g, to, &hashes)
}

pub fn look_of(g: &Game, veh: u64) -> Vec<u32> {
    let (base, id) = (g.base, read::<u32>(veh + 0x9c).unwrap_or(0));
    crate::gamethread::call(move || unsafe {
        let comp_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x04e6_8150);
        let comp = comp_of(id);
        let (n, list) = (read::<u32>(comp + 0x304).unwrap_or(0), read::<u64>(comp + 0x308).unwrap_or(0));
        (0..u64::from(n.min(512))).filter_map(|i| read::<u64>(list + 8 * i).filter(|&d| ptr_ok(d)).and_then(|d| read::<u32>(d + 0x20))).collect()
    })
    .unwrap_or_default()
}

const OWNED_DECOR: u32 = 0x05c8_8851;

const SERIAL_DECOR: u32 = 0x45ee_bd7d;

fn marker_of(owner: u32) -> Option<u32> {
    match owner {
        0x072b_3ff4 => Some(0x0d37_d8c8),
        0xd058_819f => Some(0xd283_e361),
        _ => None,
    }
}

pub fn attach_marker(g: &Game, owner: u32, veh: u64) -> bool {
    let Some(m) = marker_of(owner) else { return false };
    let base = g.base;
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        let r = crate::scriptthread::native(0x65F4_5909_812A_5248, &[u64::from(m), h[0], h[1]]);
        for f in [9u64, 7, 8] {
            crate::scriptthread::native(0xC663_AE0D_5D96_8A80, &[u64::from(m), f]);
        }
        crate::scriptthread::native(0x4800_14E5_4CD3_3903, &[u64::from(m), 1]);
        r
    })
    .flatten()
    .is_some()
}

fn cars_with_serial(g: &Game, serial: u32, keep: u64) -> Vec<u64> {
    let Some(p) = crate::game::player_ped(g).ok().and_then(crate::game::world_position) else { return Vec::new() };
    let cars: Vec<u64> = crate::spawn::vehicles_near(g, [p[0], p[1]], 100_000.0).into_iter().filter(|&v| v != keep).collect();
    let base = g.base;
    crate::scriptthread::call(move || {
        cars.into_iter()
            .filter(|&v| {
                let h = crate::scriptthread::handle_of(base, v);
                crate::scriptthread::native(0xCB9B_2320_262E_3240, &[h[0], h[1], u64::from(SERIAL_DECOR)]).is_some_and(|r| r[0] & 0xff != 0)
                    && crate::scriptthread::native(0x889D_0264_BB24_9D8D, &[h[0], h[1], u64::from(SERIAL_DECOR)]).is_some_and(|r| r[0] as u32 == serial)
            })
            .collect()
    })
    .unwrap_or_default()
}

pub fn my_car(g: &Game, ped: u64) -> Result<u64, String> {
    let all = items(g, ped);
    let owner = character(g).ok_or(tr("no player character"))?;
    let storage = all.iter().find(|i| i.hash == PERSONAL_STORAGE).copied().ok_or(tr("no personal storage"))?;
    let car = cars(&all).into_iter().find(|c| c.parent == storage.ptr && read::<u32>(c.ptr + 0x58) == Some(owner)).ok_or(tr("you have no active car"))?;
    let serial = read::<u32>(car.ptr + 0x5c).ok_or(tr("car unreadable"))?;
    cars_with_serial(g, serial, 0).into_iter().next().ok_or_else(|| tr("your car is too far away (not loaded): call it from a garage").into())
}

pub(crate) fn send_away(g: &Game, serial: u32, keep: u64) -> usize {
    let hit = cars_with_serial(g, serial, keep);
    let base = g.base;
    let in_old = crate::scriptthread::call({
        let hit = hit.clone();
        move || {
            let ped = crate::scriptthread::native(0x6471_F11F_F69D_8A77, &[]).unwrap_or_default();
            hit.iter().any(|&v| {
                let h = crate::scriptthread::handle_of(base, v);
                crate::scriptthread::native(0xD864_4624_5C11_B5F8, &[ped[0], ped[1], h[0], h[1], 0]).is_some_and(|r| r[0] & 0xff != 0)
            })
        }
    })
    .unwrap_or(false);
    if in_old && let Ok(ped) = crate::game::player_ped(g) {
        crate::spawn::seat_driver(g, ped, keep);
        crate::nap(std::time::Duration::from_millis(300));
    }
    for &v in &hit {
        crate::spawn::delete_one(g, v);
    }
    hit.len()
}

pub fn legitimize(g: &Game, veh: u64, item: u64) -> bool {
    let (Some(guid), Some(serial), Some(d60), Some(d64), Some(d78), Some(flags)) = (
        read::<[u8; 16]>(item + 0x20),
        read::<u32>(item + 0x5c),
        read::<u32>(item + 0x60),
        read::<u32>(item + 0x64),
        read::<u32>(item + 0x78),
        read::<u32>(item + 0x6c),
    ) else {
        return false;
    };
    let base = g.base;
    let ok = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        let n = |id: u64, args: &[u64]| crate::scriptthread::native(id, args);
        let (set_int, set_bool) = (0xAD59_F6F0_1770_B280u64, 0x64E3_C88D_01D9_1B9Fu64);
        n(set_int, &[h[0], h[1], u64::from(SERIAL_DECOR), u64::from(serial)]);
        for (d, v) in [(0x7DCD_F36Du32, d60), (0x46AC_052A, d64), (0x8966_D371, d78)] {
            if v != 0 {
                n(set_int, &[h[0], h[1], u64::from(d), u64::from(v)]);
            }
        }
        for (bit, d) in [(32u32, OWNED_DECOR), (0x2_0000, 0x0C56_C4CE), (0x4_0000, 0x50B8_B193), (0x8_0000, 0xF150_65F5)] {
            if flags & bit != 0 {
                n(set_bool, &[h[0], h[1], u64::from(d), 1]);
            }
        }
        n(set_bool, &[h[0], h[1], 0x2819_DF1C, 1]);
        n(set_bool, &[h[0], h[1], 0xEFBE_AB71, 0]);
        n(0x61DE_A2C9_752A_9062, &[h[0], h[1], 0]);
        n(0x12C6_863A_44A5_C057, &[h[0], h[1], 1])
    })
    .is_some_and(|_| link_entity(g, veh, item));
    let linked = linked_item(g, veh);
    crate::log!("legitimize {veh:#x} item {item:#x}: ran {ok}, engine link {linked:x?} (want {guid:02x?})");
    ok && linked == Some(guid)
}

pub fn link_entity(g: &Game, veh: u64, item: u64) -> bool {
    let Some(guid) = read::<[u8; 16]>(item + 0x20) else { return false };
    let base = g.base;
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        let ped = crate::scriptthread::native(0x6471_F11F_F69D_8A77, &[]).unwrap_or_default();
        let inv = crate::scriptthread::native(0x5C09_919C_EC2D_CB5D, &[ped[0], ped[1]]).map_or(u64::MAX, |r| r[0]);
        let (lo, hi) = (u64::from_le_bytes(guid[..8].try_into().unwrap()), u64::from_le_bytes(guid[8..].try_into().unwrap()));
        let words: [u32; 4] = [(lo >> 32) as u32, lo as u32, (hi >> 32) as u32, hi as u32];
        crate::scriptthread::native(0x9B10_D2F1_0DC7_C11E, &[inv, h[0], h[1], words.as_ptr() as u64])
    });
    linked_item(g, veh) == Some(guid)
}

pub fn linked_item(g: &Game, veh: u64) -> Option<[u8; 16]> {
    let (base, id) = (g.base, read::<u32>(veh + 0x9c)?);
    let comp = crate::gamethread::call(move || unsafe {
        let f: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050d_a490);
        f(id)
    })?;
    if comp == 0 {
        return None;
    }
    read::<[u8; 16]>(comp + 0x1038).filter(|g| g.iter().any(|&b| b != 0))
}

fn vehicle_of_handle(g: &Game, near: [f32; 3], h: [u64; 2]) -> Option<u64> {
    crate::spawn::vehicles_near(g, [near[0], near[1]], 30.0).into_iter().find(|&v| crate::scriptthread::handle_of(g.base, v) == h)
}

pub(crate) fn car_serial(g: &Game, veh: u64) -> u32 {
    let base = g.base;
    let fresh = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()) | 1) as u64;
    crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        let has = crate::scriptthread::native(0xCB9B_2320_262E_3240, &[h[0], h[1], u64::from(SERIAL_DECOR)]).is_some_and(|r| r[0] & 0xff != 0);
        if has {
            return crate::scriptthread::native(0x889D_0264_BB24_9D8D, &[h[0], h[1], u64::from(SERIAL_DECOR)]).map(|r| r[0] as u32);
        }
        crate::scriptthread::native(0xAD59_F6F0_1770_B280, &[h[0], h[1], u64::from(SERIAL_DECOR), fresh]);
        Some(fresh as u32)
    })
    .flatten()
    .unwrap_or(fresh as u32)
}

pub fn make_active(g: &Game, ped: u64, veh: u64) -> Result<String, String> {
    let name = model_name(veh).ok_or(tr("unknown model"))?;
    let hash = joaat(&format!("vehiclespec_{name}_base_spec_item"));
    let all = items(g, ped);
    let owner = character(g).ok_or(tr("no player character"))?;
    let storage = all.iter().find(|i| i.hash == PERSONAL_STORAGE).copied().ok_or(tr("no personal storage"))?;
    let old = cars(&all).into_iter().find(|c| c.parent == storage.ptr && read::<u32>(c.ptr + 0x58) == Some(owner));
    let serial = car_serial(g, veh);
    let mut parked = String::new();
    let (parent, slot, old_serial) = match old {
        Some(old) => {
            let old_serial = read::<u32>(old.ptr + 0x5c).ok_or(tr("active car unreadable"))?;
            if serial == old_serial {
                return Ok(tr("{name} is already your active car").replacen("{name}", &name, 1));
            }
            let (garage, spot) = free_spot(&all).ok_or(tr("no free garage spot for the old active car"))?;
            move_car(g, ped, old.ptr, garage.item, spot, garage.property)?;
            parked = tr("; the old one is parked at spot {spot} of garage {garage}").replacen("{spot}", &spot.to_string(), 1).replacen("{garage}", &format!("{:08x}", garage.property), 1);
            (old.parent, old.slot, Some(old_serial))
        }
        None => {
            let used = |k: u32| all.iter().any(|i| i.parent == storage.ptr && i.slot == joaat(&format!("slotid_vehicle_{k}")));
            let pref = if owner == 0xd058_819f { 2 } else { 1 };
            let k = std::iter::once(pref).chain(0..40).find(|&k| !used(k)).ok_or(tr("personal storage is full"))?;
            (storage.ptr, joaat(&format!("slotid_vehicle_{k}")), None)
        }
    };
    crate::spawn::clear_slot(g, veh, crate::spawn::TRACKER_SLOT);
    let key = add_record(g, veh, true).ok_or(tr("the game made no record (50 in use?)"))?;
    let mut d: VehicleData = [0; 0x38];
    put(&mut d, 0x58, owner);
    put(&mut d, 0x5c, serial);
    put(&mut d, 0x68, key);
    d[0x6c - 0x50] = 0x30;
    d[0x6d - 0x50] = 0x08;
    put(&mut d, 0x7c, STOCK_PRESET);
    d[0x80 - 0x50] = 1;
    let item = rebuild(g, ped, hash, &d, parent, slot)?;
    legitimize(g, veh, item);
    attach_marker(g, owner, veh);
    let gone = old_serial.map_or(0, |s| send_away(g, s, veh));
    let text = tr("{name} is your active car (record {key}, {gone} old car(s) sent away){parked}");
    Ok(text.replacen("{name}", &name, 1).replacen("{key}", &format!("{key:08x}"), 1).replacen("{gone}", &gone.to_string(), 1).replacen("{parked}", &parked, 1))
}

pub(crate) const PERSONAL_STORAGE: u32 = 0x9d96_6c16;

pub(crate) fn character(g: &Game) -> Option<u32> {
    let _ = g;
    crate::scriptthread::call(|| {
        let p = crate::scriptthread::native(0x26A8_372B_B81C_7A4F, &[])?;
        crate::scriptthread::native(0x6BB6_83FC_651C_CE47, &[p[0]]).map(|r| r[0] as u32)
    })
    .flatten()
    .filter(|&c| c == 0x072b_3ff4 || c == 0xd058_819f)
}

fn car_command(g: &Game, id: u64, veh: u64, key: u32) -> Option<u64> {
    let base = g.base;
    let r = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, veh);
        crate::scriptthread::native(id, &[h[0], h[1], u64::from(key)])
    })??;
    Some(r[0])
}

pub fn link_record(g: &Game, veh: u64, key: u32) -> bool {
    car_command(g, 0x2EC7_87B5_B683_9B3A, veh, key).is_some_and(|r| r & 0xff != 0)
}

pub fn apply_record(g: &Game, veh: u64, key: u32) -> bool {
    car_command(g, 0xDE70_2723_84A8_16A7, veh, key).is_some_and(|r| r & 0xff != 0)
}

fn model_hash64(name: &str) -> Option<u64> {
    crate::props::data_text("vehicles.txt")?.lines().find_map(|l| {
        let mut f = l.split_whitespace();
        let h = f.next()?;
        (f.next()? == name).then(|| u64::from_str_radix(h, 16).ok())?
    })
}

pub fn bring_car(g: &Game, ped: u64, root: u64) -> Result<String, String> {
    let all = items(g, ped);
    let car = all.iter().find(|i| i.ptr == root).copied().ok_or(tr("car not found"))?;
    let key = read::<u32>(root + 0x68).filter(|&k| k != 0).ok_or(tr("the car has no record yet"))?;
    let (name, veh) = spawn_owned(g, ped, car.hash)?;
    let linked = link_record(g, veh, key);
    let looks = apply_record(g, veh, key);
    crate::log!("garage: brought {name} {veh:#x}, record {key:08x}: linked {linked}, look {looks}");
    Ok(format!("{name} brought (record {key:08x}: linked {linked}, look {looks})"))
}

fn spawn_owned(g: &Game, ped: u64, item_hash: u32) -> Result<(String, u64), String> {
    let names = crate::props::data_text("vehicle-names.txt").unwrap_or_default();
    let name = names.lines().map(str::trim).find(|n| joaat(&format!("vehiclespec_{n}_base_spec_item")) == item_hash).ok_or(tr("unknown model"))?.to_string();
    let model = model_hash64(&name).and_then(|h| crate::spawn::model_by_hash(g, h)).ok_or(tr("model not spawnable here"))?;
    let p = crate::game::world_position(ped).ok_or(tr("no player position"))?;
    let f = {
        let h = read::<[f32; 2]>(ped + 0x50).unwrap_or([0.0, 1.0]);
        let l = (h[0] * h[0] + h[1] * h[1]).sqrt().max(1e-3);
        [h[0] / l, h[1] / l]
    };
    let bottom = crate::spawn::model_info(g, model).and_then(|mi| read::<f32>(mi + 0x38)).unwrap_or(-0.5);
    let at = [p[0] + f[0] * 5.0, p[1] + f[1] * 5.0, p[2] - 1.0 - bottom + 0.05];
    let dir = [-f[1], f[0]];
    let veh = crate::spawn::spawn_vehicle_real(g, model, at, dir).ok_or(tr("the car could not be made"))?;
    crate::nap(std::time::Duration::from_millis(1500));
    crate::spawn::vehicle_to_world(g, veh, at, dir);
    Ok((name, veh))
}

pub fn call_car(g: &Game, ped: u64, root: u64) -> Result<String, String> {
    let all = items(g, ped);
    let car = all.iter().find(|i| i.ptr == root).copied().ok_or(tr("car not found"))?;
    let storage = all.iter().find(|i| i.hash == PERSONAL_STORAGE).copied().ok_or(tr("no personal storage"))?;
    if car.parent == storage.ptr {
        return Err(tr("that is an active car already").into());
    }
    let key = read::<u32>(root + 0x68).filter(|&k| k != 0).ok_or(tr("the car has no record yet"))?;
    let serial = read::<u32>(root + 0x5c).ok_or(tr("car unreadable"))?;
    let names = crate::props::data_text("vehicle-names.txt").unwrap_or_default();
    let name = names.lines().map(str::trim).find(|n| joaat(&format!("vehiclespec_{n}_base_spec_item")) == car.hash).unwrap_or("car").to_string();
    let p = crate::game::world_position(ped).ok_or(tr("no player position"))?;
    let f = read::<[f32; 2]>(ped + 0x50).unwrap_or([0.0, 1.0]);
    let at = [p[0] + f[0] * 5.0, p[1] + f[1] * 5.0, p[2]];
    let heading = (-f[0]).atan2(f[1]);
    let h = crate::scriptspawn::vehicle_from_record(g, key, at, heading).ok_or(tr("the game made no car from the record"))?;
    let veh = vehicle_of_handle(g, at, h).ok_or(tr("the new car was not found"))?;
    let gone = make_item_active(g, ped, root, veh)?;
    crate::log!("garage: called {name} {veh:#x} (serial {serial:08x}, record {key:08x}), {gone} old car(s) sent away");
    let text = if gone > 0 { tr("{name} is here and is your active car; the old one went back to the garage") } else { tr("{name} is here and is your active car") };
    Ok(text.replacen("{name}", &name, 1))
}

pub fn make_item_active(g: &Game, ped: u64, root: u64, veh: u64) -> Result<usize, String> {
    let all = items(g, ped);
    let car = all.iter().find(|i| i.ptr == root).copied().ok_or(tr("car not found"))?;
    let owner = character(g).ok_or(tr("no player character"))?;
    let storage = all.iter().find(|i| i.hash == PERSONAL_STORAGE).copied().ok_or(tr("no personal storage"))?;
    if car.parent == storage.ptr {
        return Err(tr("that is an active car already").into());
    }
    let old = cars(&all).into_iter().find(|c| c.parent == storage.ptr && read::<u32>(c.ptr + 0x58) == Some(owner));
    let active = Place { out: true, property: 0, owner: Some(owner) };
    let parked = Place { out: false, property: read::<u32>(root + 0x70).ok_or(tr("car unreadable"))?, owner: None };
    let mut gone = 0;
    match old {
        Some(o) => {
            let old_serial = read::<u32>(o.ptr + 0x5c).ok_or(tr("active car unreadable"))?;
            let (item, _) = trade(g, ped, car, o, active, parked)?;
            legitimize(g, veh, item);
            gone = send_away(g, old_serial, veh);
        }
        None => {
            let used = |k: u32| all.iter().any(|i| i.parent == storage.ptr && i.slot == joaat(&format!("slotid_vehicle_{k}")));
            let pref = if owner == 0xd058_819f { 2 } else { 1 };
            let k = std::iter::once(pref).chain(0..40).find(|&k| !used(k)).ok_or(tr("personal storage is full"))?;
            let item = relocate(g, ped, root, storage.ptr, joaat(&format!("slotid_vehicle_{k}")), active)?;
            legitimize(g, veh, item);
        }
    }
    attach_marker(g, owner, veh);
    Ok(gone)
}

const REASON_MOVED: u32 = 0xDFAD_CFB3;

pub fn move_item(g: &Game, ped: u64, item: u64, parent: u64, slot: u32) -> Result<(), String> {
    let (Some(key), Some(count), Some(to)) = (read::<[u8; 16]>(item + 0x20), read::<i64>(item + 0x18), read::<[u8; 16]>(parent + 0x20)) else {
        return Err(tr("item unreadable").into());
    };
    let id = read::<u32>(ped + 0x9c).unwrap_or(0);
    let g = *g;
    crate::gamethread::call(move || unsafe {
        let base = g.base;
        let inv_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050a_b0d0);
        let inv = inv_of(id);
        if !ptr_ok(inv) {
            return Err("no inventory".to_string());
        }
        #[repr(C, align(16))]
        struct Req([u8; 0x48]);
        let mut req = Req([0; 0x48]);
        req.0[0x00..0x08].copy_from_slice(&(base + 0x0662_46a0).to_le_bytes());
        req.0[0x10..0x14].copy_from_slice(&REASON_MOVED.to_le_bytes());
        req.0[0x14] = 1;
        req.0[0x18..0x28].copy_from_slice(&key);
        req.0[0x28..0x38].copy_from_slice(&to);
        req.0[0x38..0x40].copy_from_slice(&count.to_le_bytes());
        req.0[0x44..0x48].copy_from_slice(&slot.to_le_bytes());
        let submit: unsafe extern "system" fn(u64, *mut u32, *const Req, u8) = std::mem::transmute(base + 0x02ed_6280);
        let mut txn = 0u32;
        submit(inv, &mut txn, &req, 0);
        let none = read::<u32>(base + 0x0ab3_cd80).unwrap_or(u32::MAX);
        if txn == none { Err(format!("move refused (txn {txn:#x})")) } else { Ok(()) }
    })
    .unwrap_or_else(|| Err(tr("game thread timeout").into()))
}

#[derive(Clone, Copy)]
pub struct Place {
    pub out: bool,
    pub property: u32,
    pub owner: Option<u32>,
}

fn place_of(item: u64) -> Option<Place> {
    Some(Place { out: read::<u8>(item + 0x6d)? & 0x08 != 0, property: read(item + 0x70)?, owner: None })
}

pub type VehicleData = [u8; 0x38];

fn data_of(item: u64) -> Option<VehicleData> {
    read::<VehicleData>(item + 0x50)
}

fn put(d: &mut VehicleData, at: usize, v: u32) {
    d[at - 0x50..at - 0x4c].copy_from_slice(&v.to_le_bytes());
}

pub fn set_item_data(g: &Game, ped: u64, item: u64, data: &VehicleData) -> Result<(), String> {
    let (Some(key), Some(def)) = (read::<[u8; 16]>(item + 0x20), read::<u64>(item + 0x38)) else { return Err(tr("item unreadable").into()) };
    let hash = read::<u32>(def + 0x08).unwrap_or(0);
    let id = read::<u32>(ped + 0x9c).unwrap_or(0);
    let (g, data) = (*g, *data);
    crate::gamethread::call(move || unsafe {
        let base = g.base;
        let inv_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050a_b0d0);
        let inv = inv_of(id);
        if !ptr_ok(inv) {
            return Err("no inventory".to_string());
        }
        #[repr(C, align(16))]
        struct Obj([u8; 0x40]);
        let mut obj = Obj([0; 0x40]);
        obj.0[..8].copy_from_slice(&(base + 0x0655_d0b0).to_le_bytes());
        obj.0[8..].copy_from_slice(&data);
        #[repr(C, align(16))]
        struct Req([u8; 0x38]);
        let mut req = Req([0; 0x38]);
        req.0[0x00..0x08].copy_from_slice(&(base + 0x0655_d1a0).to_le_bytes());
        req.0[0x0c..0x10].copy_from_slice(&0x74b3_1be3u32.to_le_bytes());
        req.0[0x10..0x14].copy_from_slice(&0x5fc0_cebbu32.to_le_bytes());
        req.0[0x14] = 1;
        req.0[0x18..0x28].copy_from_slice(&key);
        req.0[0x28..0x30].copy_from_slice(&(&obj as *const Obj as u64).to_le_bytes());
        req.0[0x30..0x34].copy_from_slice(&hash.to_le_bytes());
        let submit: unsafe extern "system" fn(u64, *mut u32, *const Req, u8) = std::mem::transmute(base + 0x02ec_06b0);
        let mut txn = 0u32;
        submit(inv, &mut txn, &req, 0);
        let none = read::<u32>(base + 0x0ab3_cd80).unwrap_or(u32::MAX);
        if txn == none { Err(format!("set data refused (txn {txn:#x})")) } else { Ok(()) }
    })
    .unwrap_or_else(|| Err(tr("game thread timeout").into()))
}

fn wait_key(g: &Game, ped: u64, key: [u8; 16], parent: u64, slot: u32) -> Option<u64> {
    for _ in 0..30 {
        crate::nap(std::time::Duration::from_millis(100));
        if let Some(i) = items(g, ped).into_iter().find(|i| i.parent == parent && i.slot == slot && read::<[u8; 16]>(i.ptr + 0x20) == Some(key)) {
            return Some(i.ptr);
        }
    }
    None
}

pub fn relocate(g: &Game, ped: u64, root: u64, parent: u64, slot: u32, place: Place) -> Result<u64, String> {
    let key = read::<[u8; 16]>(root + 0x20).ok_or(tr("car unreadable"))?;
    move_item(g, ped, root, parent, slot)?;
    let item = wait_key(g, ped, key, parent, slot).ok_or("the car did not move")?;
    let mut d = data_of(item).ok_or(tr("car unreadable"))?;
    d[0x6c - 0x50] = 0x30;
    let f = &mut d[0x6d - 0x50];
    *f = if place.out { *f | 0x08 } else { *f & !0x08 };
    put(&mut d, 0x70, place.property);
    if let Some(o) = place.owner {
        put(&mut d, 0x58, o);
    }
    set_item_data(g, ped, item, &d)?;
    Ok(item)
}

pub fn move_car(g: &Game, ped: u64, root: u64, garage: u64, spot: u32, property: u32) -> Result<u64, String> {
    relocate(g, ped, root, garage, joaat(&format!("slotid_vehicle_{spot}")), Place { out: false, property, owner: None })
}

fn parking_slot(all: &[Item]) -> Option<(u64, u32)> {
    let storage = all.iter().find(|i| i.hash == PERSONAL_STORAGE)?;
    (3..40).map(|k| joaat(&format!("slotid_vehicle_{k}"))).find(|&s| !all.iter().any(|i| i.parent == storage.ptr && i.slot == s)).map(|s| (storage.ptr, s))
}

fn trade(g: &Game, ped: u64, a: Item, b: Item, pa: Place, pb: Place) -> Result<(u64, u64), String> {
    let (tp, ts) = parking_slot(&items(g, ped)).ok_or(tr("personal storage is full"))?;
    let ka = relocate(g, ped, a.ptr, tp, ts, pa)?;
    let kb = relocate(g, ped, b.ptr, a.parent, a.slot, pb)?;
    let ka = relocate(g, ped, ka, b.parent, b.slot, pa)?;
    Ok((ka, kb))
}

pub fn remove_car(g: &Game, ped: u64, root: u64) -> Result<usize, String> {
    let all = items(g, ped);
    let mut order = Vec::new();
    fn walk(all: &[Item], n: u64, out: &mut Vec<u64>) {
        for c in all.iter().filter(|i| i.parent == n) {
            walk(all, c.ptr, out);
        }
        out.push(n);
    }
    walk(&all, root, &mut order);
    for &i in &order {
        remove_item(g, ped, i)?;
    }
    Ok(order.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn garage_check_runs_only_while_armed() {
        use super::tick_due;
        assert!(tick_due(100, 0, u64::MAX), "first check of a core");
        assert!(!tick_due(101, 100, u64::MAX), "every 2 s at most");
        assert!(tick_due(102, 100, 400));
        assert!(!tick_due(401, 100, 400), "idle: no inventory read");
        assert!(!tick_due(5000, 0, 100));
    }

    #[test]
    fn joaat_matches_the_game() {
        assert_eq!(super::joaat("slotid_vehicle_0"), 0x2255_fa35);
        assert_eq!(super::joaat("vehiclespec_vivanite_base_spec_item"), 0x42a3_9b7a);
        assert_eq!(super::spot_of(0x1142_580e), Some(1));
    }

    #[test]
    fn free_spot_skips_taken_and_prefers_small_garages() {
        use super::{Item, free_spot, joaat};
        let it = |ptr, hash, parent, slot| Item { ptr, hash, parent, slot, key: [0; 16] };
        let s0 = joaat("slotid_vehicle_0");
        let all = [
            it(1, 0x3ce7_6600, 0, 0), it(2, 0xeaaf_1456, 1, 0), it(3, joaat("garage_01"), 2, 0), it(4, 0x3a96_d083, 3, s0),
            it(5, 0x6b73_f22b, 0, 0), it(6, 0x1111, 5, 0), it(7, joaat("garage_02"), 6, 0),
            it(8, 0x2222, 0, 0), it(9, 0x3333, 8, 0), it(10, joaat("garage_01"), 9, 0),
        ];
        let (g, spot) = free_spot(&all).unwrap();
        assert_eq!((g.item, g.spots, g.property, spot), (10, 1, 0x2222, 0));
        let mut more = all.to_vec();
        more.push(it(11, 0x3a96_d083, 10, s0));
        let (g, spot) = free_spot(&more).unwrap();
        assert_eq!((g.item, spot), (7, 1));
    }

}
