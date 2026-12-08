// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// GTA VI vehicle -> handling chain, from static analysis of game_scarlett_master.exe 1.0.2.1
// (HANDLING.md section 11). READ-ONLY: nothing here writes game memory. Not yet confirmed live.
//
//   vehicle +0x20 -> model info; (i16) model info +0x3c8 = handling index (> 0)
//   exe+0x8fe66b8 -> CHandlingEntry*[ ], u16 count at exe+0x8fe66c0       (model entry)
//   vehicle +0x9c = entity id; component column 0x17 = per-vehicle handling instance:
//     comp +0x10 = embedded CHandlingEntry copy (part pointers shared with the model entry)
//     comp +0x58 = source CHandlingEntry*, comp +0xbc = handling override hash (0 = model's)
//   entry +0x08 name hash, +0x0c parent hash, +0x14 part count, +0x18 part pointer array,
//         +0x20 map group count, +0x28 map control bytes (class id -> part index)
//   part class id = u32 at [exe + typeinfo global] + 0x68; part vtable [1] returns that typeinfo.

use crate::locate::Game;
use crate::mem::{ptr_ok, read_bytes};

const COMP_STRIDE: u64 = 0x0abb_dfe4; // u32: u16 slots per entity row
const COMP_TABLE: u64 = 0x0abb_dff0; // *u16 slot table
const COMP_MGR: u64 = 0x0abb_e000; // *manager: column c storage at +c*0x10, element size at +c*0x10+8
const COL_DRIVETRAIN: u64 = 0x10;
const COL_HANDLING: u64 = 0x17;
const ENTRIES: u64 = 0x08fe_66b8;
const ENTRY_COUNT: u64 = 0x08fe_66c0;

/// (class, typeinfo global RVA, vtable RVA)
pub const PARTS: &[(&str, u64, u64)] = &[
    ("Chassis", 0x06dc_9dc8, 0x0655_9480),
    ("Wheels", 0x06dc_9bc0, 0x0655_94c0),
    ("Drivetrain", 0x06c3_e460, 0x0655_9520),
    ("Engine", 0x06d7_a268, 0x0655_9500),
    ("Suspension", 0x06c3_c930, 0x0655_94e0),
    ("Fuel", 0x06c3_e830, 0x0655_9560),
    ("VehicleDamage", 0x06c4_0ed8, 0x0655_9640),
    ("WheelsDownforce", 0x06c3_a2a0, 0x0655_94a0),
    ("Bike", 0x06cd_95c0, 0x0655_9740),
    ("Car", 0x06c4_e818, 0x0655_9940),
    ("82173B9E", 0x06ca_d4f8, 0x0655_bb20),
];

pub trait Mem {
    fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>>;
    fn u16(&self, at: u64) -> Option<u16> {
        self.bytes(at, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&self, at: u64) -> Option<u32> {
        self.bytes(at, 4).map(|b| u32::from_le_bytes(b[..4].try_into().unwrap()))
    }
    fn ptr(&self, at: u64) -> Option<u64> {
        self.bytes(at, 8).map(|b| u64::from_le_bytes(b[..8].try_into().unwrap())).filter(|&p| ptr_ok(p))
    }
}

pub struct Live;
impl Mem for Live {
    fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        read_bytes(at, n)
    }
}

/// Entity component lookup (the game's 0x145056860 / 0x144fe37f0 pattern).
pub fn component(m: &impl Mem, base: u64, entity: u64, col: u64) -> Option<u64> {
    let id = m.u32(entity + 0x9c)?;
    if id & 0x3e_0000 != 0x4_0000 {
        return None;
    }
    let row = u64::from((id & 0x1_ffff).wrapping_mul(m.u32(base + COMP_STRIDE)?));
    let slot = m.u16(m.ptr(base + COMP_TABLE)? + (row + col) * 2)?;
    if slot == 0xffff {
        return None;
    }
    let mgr = m.ptr(base + COMP_MGR)?;
    let (store, size) = (m.ptr(mgr + col * 0x10)?, m.u32(mgr + col * 0x10 + 8)?);
    Some(store + u64::from(slot) * u64::from(size))
}

fn fmix32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

/// The game's part lookup: Swiss-table probe of entry +0x20/+0x28 by class id, then entry +0x18[index].
pub fn part_by_id(m: &impl Mem, entry: u64, class_id: u32) -> Option<u64> {
    let groups = m.u32(entry + 0x20)?;
    if groups == 0 || !groups.is_power_of_two() || groups > 0x1000 {
        return None;
    }
    let ctrl = m.ptr(entry + 0x28)?;
    let h = fmix32(class_id);
    let tag = (h & 0x7f) as u8;
    let mut g = (h >> 7) & (groups - 1);
    for _ in 0..groups {
        let grp = m.bytes(ctrl + u64::from(g) * 0x90, 0x90)?;
        for i in 0..16 {
            if grp[i] == tag && u32::from_le_bytes(grp[0x10 + i * 8..0x14 + i * 8].try_into().unwrap()) == class_id {
                let idx = u32::from_le_bytes(grp[0x14 + i * 8..0x18 + i * 8].try_into().unwrap());
                return m.ptr(m.ptr(entry + 0x18)? + u64::from(idx) * 8);
            }
        }
        if grp[..16].iter().any(|&c| c & 0x80 != 0) {
            return None;
        }
        g = (g + 1) & (groups - 1);
    }
    None
}

pub struct Chain {
    pub model_info: u64,
    pub index: i16,
    pub model_entry: u64,
    /// per-vehicle instance (component 0x17 + 0x10) and its source entry
    pub instance: Option<(u64, u64, u32)>,
    pub name: u32,
    pub parent: u32,
    /// (class, part pointer, found through the class map, vtable matches)
    pub parts: Vec<(&'static str, u64, bool, bool)>,
    /// drivetrain component and its part pointer (+0x18)
    pub drivetrain: Option<(u64, u64)>,
}

/// Resolve the handling of a vehicle entity. Prefers the per-vehicle instance; reports both.
pub fn chain(m: &impl Mem, base: u64, vehicle: u64) -> Result<Chain, String> {
    let model_info = m.ptr(vehicle + 0x20).ok_or("vehicle+0x20 model info unreadable")?;
    let index = m.u16(model_info + 0x3c8).ok_or("model info+0x3c8 unreadable")? as i16;
    let count = m.u16(base + ENTRY_COUNT).ok_or("entry count unreadable")?;
    if index <= 0 || index as u16 >= count {
        return Err(format!("handling index {index} outside 1..{count}"));
    }
    let model_entry = m.ptr(m.ptr(base + ENTRIES).ok_or("entry array unreadable")? + index as u64 * 8).ok_or("entry pointer bad")?;
    let instance = component(m, base, vehicle, COL_HANDLING).and_then(|c| Some((c + 0x10, m.ptr(c + 0x58)?, m.u32(c + 0xbc)?)));
    let entry = instance.map_or(model_entry, |i| i.0);
    let (name, parent) = (m.u32(entry + 8).ok_or("entry name unreadable")?, m.u32(entry + 0xc).unwrap_or(0));
    let mut parts = Vec::new();
    for &(class, ti, vt) in PARTS {
        let Some(id) = m.ptr(base + ti).and_then(|t| m.u32(t + 0x68)) else { continue };
        if let Some(p) = part_by_id(m, entry, id) {
            parts.push((class, p, true, m.ptr(p) == Some(base + vt)));
        }
    }
    // cross-check: walk the part array by vtable
    let n = m.u32(entry + 0x14).unwrap_or(0).min(64);
    if let Some(arr) = m.ptr(entry + 0x18) {
        for i in 0..u64::from(n) {
            let Some(p) = m.ptr(arr + i * 8) else { continue };
            let vt = m.ptr(p).unwrap_or(0).wrapping_sub(base);
            if let Some(&(class, ..)) = PARTS.iter().find(|x| x.2 == vt)
                && !parts.iter().any(|x| x.1 == p)
            {
                parts.push((class, p, false, true));
            }
        }
    }
    let drivetrain = component(m, base, vehicle, COL_DRIVETRAIN).and_then(|c| Some((c, m.ptr(c + 0x18)?)));
    Ok(Chain { model_info, index, model_entry, instance, name, parent, parts, drivetrain })
}

/// devcmd `handling chain`: log the chain for the car you are in (or nearest within 3 m). Read-only.
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    let ["chain"] = args else { return "usage: handling chain".into() };
    let Some(v) = crate::spawn::nearest_vehicle(g, 3.0) else { return "no vehicle within 3 m".into() };
    let m = Live;
    let c = match chain(&m, g.base, v) {
        Ok(c) => c,
        Err(e) => return format!("vehicle {v:#x}: {e}"),
    };
    let f = |p: u64, o: u64| m.u32(p + o).map_or(f32::NAN, f32::from_bits);
    let mut s = format!(
        "vehicle {v:#x} mi {:#x} idx {} model_entry {:#x} instance {:x?} name {:08x} parent {:08x} drivetrain_comp {:x?}",
        c.model_info, c.index, c.model_entry, c.instance, c.name, c.parent, c.drivetrain
    );
    for &(class, p, via_map, vt_ok) in &c.parts {
        s += &format!(" | {class} {p:#x} map={via_map} vt={vt_ok}");
        match class {
            "Chassis" => s += &format!(" mass {} drag {}", f(p, 8), f(p, 0xc)),
            "Wheels" => s += &format!(" steer {} brake {} hbrake {}", f(p, 8), f(p, 0xb4), f(p, 0xcc)),
            "Drivetrain" => s += &format!(" +9c {}", f(p, 0x9c)),
            "Engine" => s += &format!(" +20 {}", f(p, 0x20)),
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct Fake(BTreeMap<u64, Vec<u8>>);
    impl Fake {
        fn put(&mut self, at: u64, b: &[u8]) {
            self.0.insert(at, b.to_vec());
        }
    }
    impl Mem for Fake {
        fn bytes(&self, at: u64, n: usize) -> Option<Vec<u8>> {
            let (&s, b) = self.0.range(..=at).next_back()?;
            let o = (at - s) as usize;
            b.get(o..o + n).map(<[u8]>::to_vec)
        }
    }

    fn le64(v: u64) -> Vec<u8> {
        v.to_le_bytes().to_vec()
    }

    #[test]
    fn resolves_chain_like_the_game() {
        let base = 0x1_4000_0000u64;
        let mut m = Fake(BTreeMap::new());
        let (veh, mi, arr, entry, parts_arr, ctrl, chassis, ti, comp_mgr, slots, comp17) =
            (0x10_0000u64, 0x20_0000u64, 0x30_0000u64, 0x40_0000u64, 0x50_0000u64, 0x60_0000u64, 0x70_0000u64, 0x80_0000u64, 0x90_0000u64, 0xa0_0000u64, 0xb0_0000u64);
        // vehicle: model info, entity id (type 0x40000, index 5)
        let mut v = vec![0u8; 0x100];
        v[0x20..0x28].copy_from_slice(&le64(mi));
        v[0x9c..0xa0].copy_from_slice(&(0x4_0000u32 | 5).to_le_bytes());
        m.put(veh, &v);
        let mut mib = vec![0u8; 0x400];
        mib[0x3c8..0x3ca].copy_from_slice(&3u16.to_le_bytes());
        m.put(mi, &mib);
        // handling manager
        m.put(base + ENTRIES, &le64(arr));
        m.put(base + ENTRY_COUNT, &10u16.to_le_bytes());
        let mut a = vec![0u8; 0x50];
        a[24..32].copy_from_slice(&le64(entry));
        m.put(arr, &a);
        // class id for Chassis
        m.put(base + 0x06dc_9dc8, &le64(ti));
        let id = 0x1234u32;
        let mut t = vec![0u8; 0x70];
        t[0x68..0x6c].copy_from_slice(&id.to_le_bytes());
        m.put(ti, &t);
        // entry: name, parent, count 1, parts, map with 1 group
        let mut e = vec![0u8; 0x48];
        e[8..12].copy_from_slice(&0xC1E9_08D2u32.to_le_bytes());
        e[0x14..0x18].copy_from_slice(&1u32.to_le_bytes());
        e[0x18..0x20].copy_from_slice(&le64(parts_arr));
        e[0x20..0x24].copy_from_slice(&1u32.to_le_bytes());
        e[0x28..0x30].copy_from_slice(&le64(ctrl));
        m.put(entry, &e);
        m.put(parts_arr, &le64(chassis));
        let mut g = vec![0x80u8; 0x90];
        let h = fmix32(id);
        g[3] = (h & 0x7f) as u8;
        g[0x10 + 3 * 8..0x14 + 3 * 8].copy_from_slice(&id.to_le_bytes());
        g[0x14 + 3 * 8..0x18 + 3 * 8].copy_from_slice(&0u32.to_le_bytes());
        m.put(ctrl, &g);
        let mut c = vec![0u8; 0xd0];
        c[0..8].copy_from_slice(&le64(base + 0x0655_9480));
        c[8..12].copy_from_slice(&1565.0f32.to_le_bytes());
        m.put(chassis, &c);
        // component 0x17 present, copying the entry
        m.put(base + COMP_STRIDE, &0x20u32.to_le_bytes());
        m.put(base + COMP_TABLE, &le64(slots));
        let mut sl = vec![0xffu8; 0x400];
        let at = ((5 * 0x20 + COL_HANDLING) * 2) as usize;
        sl[at..at + 2].copy_from_slice(&2u16.to_le_bytes());
        m.put(slots, &sl);
        m.put(base + COMP_MGR, &le64(comp_mgr));
        let mut mg = vec![0u8; 0x200];
        mg[0x170..0x178].copy_from_slice(&le64(comp17 - 2 * 0x100));
        mg[0x178..0x17c].copy_from_slice(&0x100u32.to_le_bytes());
        m.put(comp_mgr, &mg);
        let mut cp = vec![0u8; 0x100];
        cp[0x10..0x58].copy_from_slice(&e);
        cp[0x58..0x60].copy_from_slice(&le64(entry));
        m.put(comp17, &cp);

        let r = chain(&m, base, veh).unwrap();
        assert_eq!(r.model_entry, entry);
        assert_eq!(r.instance, Some((comp17 + 0x10, entry, 0)));
        assert_eq!(r.name, 0xC1E9_08D2);
        assert_eq!(r.parts, vec![("Chassis", chassis, true, true)]);
        assert!(r.drivetrain.is_none());
        assert_eq!(part_by_id(&m, entry, id + 1), None);
    }

    #[test]
    fn rejects_non_vehicle_ids_and_bad_index() {
        let mut m = Fake(BTreeMap::new());
        let mut v = vec![0u8; 0x100];
        v[0x9c..0xa0].copy_from_slice(&0x2_0005u32.to_le_bytes());
        m.put(0x10_0000, &v);
        assert_eq!(component(&m, 0x1_4000_0000, 0x10_0000, COL_HANDLING), None);
        assert!(chain(&m, 0x1_4000_0000, 0x10_0000).is_err());
    }
}
