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

/// Field value kinds in a handling part (HANDLING.md section 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    F32,
    /// vec3V: x, y, z floats (w ignored)
    Vec3,
    /// bitset32 / u32, shown in hex
    Hex32,
    /// atArray64<f32>: pointer at +0, u16 count at +8
    ArrF32,
}

/// Confidence in the field's meaning (offset and type always come from the PSO class table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Conf {
    Low,
    Medium,
    High,
}

/// One mapped handling field. `part` is a class from `PARTS`, or "SuspensionInfo" for the per-axle
/// elements of Suspension +0x08 (atArray64, element size 0xf0, u16 count at Suspension +0x10).
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    /// GTA V handling.meta equivalent ("" if none)
    pub v5: &'static str,
    pub part: &'static str,
    pub off: u64,
    pub kind: Kind,
    pub conf: Conf,
}

const fn fld(name: &'static str, v5: &'static str, part: &'static str, off: u64, kind: Kind, conf: Conf) -> Field {
    Field { name, v5, part, off, kind, conf }
}

use Conf::{High, Low, Medium};
use Kind::{ArrF32, F32, Hex32, Vec3};

/// Size of each part class (PSO LSCH), used to bound offsets.
pub const PART_SIZE: &[(&str, u64)] = &[
    ("Chassis", 0xd0),
    ("Wheels", 0x210),
    ("Drivetrain", 0xf8),
    ("Engine", 0x160),
    ("Suspension", 0x48),
    ("SuspensionInfo", 0xf0),
    ("Fuel", 0x30),
    ("VehicleDamage", 0x28),
];
pub const AXLE_ARRAY: u64 = 0x08;
pub const AXLE_COUNT: u64 = 0x10;
pub const AXLE_STRIDE: u64 = 0xf0;

/// Static field map, READ-ONLY use. Evidence per row is in HANDLING.md section 12.
pub const FIELDS: &[Field] = &[
    fld("fMass", "fMass", "Chassis", 0x08, F32, High),
    fld("fInitialDragCoeff", "fInitialDragCoeff", "Chassis", 0x0c, F32, High),
    fld("CentreOfMassOffset", "vecCentreOfMassOffset", "Chassis", 0x20, Vec3, High),
    fld("InertiaMultiplier", "vecInertiaMultiplier", "Chassis", 0x30, Vec3, High),
    fld("Flags", "strHandlingFlags (part)", "Chassis", 0xa0, Hex32, High),
    fld("derived drag speed (runtime)", "", "Chassis", 0xa8, F32, Medium),
    fld("fSteeringLock (rad)", "fSteeringLock", "Wheels", 0x08, F32, High),
    fld("fSteeringLockInv (runtime 1/lock)", "", "Wheels", 0x0c, F32, High),
    fld("fDriveBias (file, front share)", "fDriveBiasFront", "Wheels", 0x60, F32, High),
    fld("drive bias front (runtime)", "fDriveBiasFront x2", "Wheels", 0x64, F32, High),
    fld("drive bias rear (runtime)", "fDriveBiasRear x2", "Wheels", 0x68, F32, High),
    fld("fBrakeForce", "fBrakeForce", "Wheels", 0xb4, F32, High),
    fld("fBrakeBias (front)", "fBrakeBiasFront", "Wheels", 0xb8, F32, Medium),
    fld("brake bias speed threshold", "", "Wheels", 0xc8, F32, Low),
    fld("fHandBrakeForce", "fHandBrakeForce", "Wheels", 0xcc, F32, High),
    fld("fTractionBias (front)", "fTractionBiasFront", "Wheels", 0x100, F32, Medium),
    fld("fLowSpeedTractionLossMult", "fLowSpeedTractionLossMult", "Wheels", 0x108, F32, High),
    fld("traction loss term 10C", "", "Wheels", 0x10c, F32, Low),
    fld("low-speed traction loss (alt mode)", "", "Wheels", 0x110, F32, Low),
    fld("traction loss speed term 114", "", "Wheels", 0x114, F32, Low),
    fld("traction loss term 118", "", "Wheels", 0x118, F32, Low),
    fld("traction loss term 11C", "", "Wheels", 0x11c, F32, Low),
    fld("fWheelMass", "", "Wheels", 0x188, F32, Medium),
    fld("Flags", "strHandlingFlags (part)", "Wheels", 0x208, Hex32, High),
    fld("clutch rate scale (engaged)", "fClutchChangeRateScaleUpShift?", "Drivetrain", 0x14, F32, Low),
    fld("clutch rate scale (slip)", "fClutchChangeRateScaleDownShift?", "Drivetrain", 0x18, F32, Low),
    fld("fClutchDelay", "", "Drivetrain", 0x2c, F32, Medium),
    fld("gearbox fraction 50", "", "Drivetrain", 0x50, F32, Low),
    fld("gearbox fraction 5C", "", "Drivetrain", 0x5c, F32, Low),
    fld("fShiftDelay", "", "Drivetrain", 0x80, F32, Medium),
    fld("fUpShiftDelay", "", "Drivetrain", 0x84, F32, Low),
    fld("fDownShiftDelay", "", "Drivetrain", 0x88, F32, Low),
    fld("base top speed (m/s)", "fInitialDriveMaxFlatVel", "Drivetrain", 0x9c, F32, High),
    fld("fReverseThrottleMult", "", "Drivetrain", 0xa0, F32, Medium),
    fld("fSpeedLimiter", "", "Drivetrain", 0xa4, F32, Medium),
    fld("fGearRatios ([0] reverse)", "nInitialDriveGears = n-1", "Drivetrain", 0xb8, ArrF32, Medium),
    fld("fFinalDriveRatio", "", "Drivetrain", 0xd8, F32, High),
    fld("Flags", "strHandlingFlags (part)", "Drivetrain", 0xf0, Hex32, High),
    fld("fEngineInertia", "fDriveInertia", "Engine", 0x18, F32, Medium),
    fld("torque scale N*m (peak = x * max curve)", "fInitialDriveForce", "Engine", 0x20, F32, High),
    fld("fOilVolume", "fOilVolume", "Engine", 0x48, F32, High),
    fld("spring force candidate", "fSuspensionForce?", "SuspensionInfo", 0x04, F32, Low),
    fld("fSuspensionCompDamp", "fSuspensionCompDamp", "SuspensionInfo", 0x08, F32, High),
    fld("fSuspensionReboundDamp", "fSuspensionReboundDamp", "SuspensionInfo", 0x0c, F32, High),
    fld("fSuspensionUpperLimit", "fSuspensionUpperLimit", "SuspensionInfo", 0x8c, F32, High),
    fld("fSuspensionLowerLimit", "fSuspensionLowerLimit", "SuspensionInfo", 0x90, F32, High),
    fld("fSuspensionRaise", "fSuspensionRaise", "SuspensionInfo", 0x9c, F32, High),
    fld("fAntiRollBarForce", "fAntiRollBarForce (per axle)", "SuspensionInfo", 0xac, F32, High),
    fld("fRollCentreHeight", "fRollCentreHeightFront/Rear", "SuspensionInfo", 0xb0, F32, Low),
    fld("Axles (wheel mask)", "", "SuspensionInfo", 0xd8, Hex32, High),
    fld("fPetrolTankVolume", "fPetrolTankVolume", "Fuel", 0x08, F32, High),
    fld("fPetrolConsumptionRate", "", "Fuel", 0x0c, F32, High),
    fld("fCollisionDamageMult", "fCollisionDamageMult", "VehicleDamage", 0x08, F32, High),
    fld("fWeaponDamageMult", "fWeaponDamageMult", "VehicleDamage", 0x0c, F32, High),
    fld("fDeformationDamageMult", "fDeformationDamageMult", "VehicleDamage", 0x10, F32, High),
    fld("fEngineDamageMult", "fEngineDamageMult", "VehicleDamage", 0x14, F32, High),
    fld("fWeaponDamageScaledToVehHealthMult", "", "VehicleDamage", 0x1c, F32, High),
];

/// Bytes a field occupies inside its part.
pub fn field_len(k: Kind) -> u64 {
    match k {
        F32 | Hex32 => 4,
        Vec3 => 12,
        ArrF32 => 10,
    }
}

fn f32_at(m: &impl Mem, at: u64) -> Option<f32> {
    m.u32(at).map(f32::from_bits)
}

/// Format one field of a part (or axle element) at `base`. Read-only.
pub fn read_field(m: &impl Mem, base: u64, f: &Field) -> String {
    let at = base + f.off;
    let bad = || "unreadable".to_string();
    match f.kind {
        F32 => f32_at(m, at).map_or_else(bad, |v| format!("{v}")),
        Hex32 => m.u32(at).map_or_else(bad, |v| format!("{v:#x}")),
        Vec3 => match (f32_at(m, at), f32_at(m, at + 4), f32_at(m, at + 8)) {
            (Some(x), Some(y), Some(z)) => format!("({x}, {y}, {z})"),
            _ => bad(),
        },
        ArrF32 => {
            let (Some(p), Some(n)) = (m.ptr(at), m.u16(at + 8)) else { return bad() };
            let n = u64::from(n.min(24));
            let v: Vec<String> = (0..n).map(|i| f32_at(m, p + i * 4).map_or("?".into(), |v| format!("{v}"))).collect();
            format!("n={n} [{}]", v.join(", "))
        }
    }
}

/// Every mapped field for the parts in `parts` (class, pointer), one line each:
/// `Part[axle].name +off = value (conf; V: name)`. Missing parts give one "absent" line.
pub fn dump(m: &impl Mem, parts: &[(&'static str, u64)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut absent: Vec<&str> = Vec::new();
    let part = |c: &str| parts.iter().find(|p| p.0 == c).map(|p| p.1);
    for f in FIELDS {
        let owner = if f.part == "SuspensionInfo" { "Suspension" } else { f.part };
        let Some(p) = part(owner) else {
            if !absent.contains(&owner) {
                absent.push(owner);
            }
            continue;
        };
        let tail = |v: String| {
            let v5 = if f.v5.is_empty() { String::new() } else { format!("; V: {}", f.v5) };
            format!("{} +{:#x} = {v} ({:?}{v5})", f.name, f.off, f.conf)
        };
        if f.part == "SuspensionInfo" {
            let (Some(arr), Some(n)) = (m.ptr(p + AXLE_ARRAY), m.u16(p + AXLE_COUNT)) else {
                out.push(format!("SuspensionInfo.{}", tail("axle array unreadable".into())));
                continue;
            };
            for i in 0..u64::from(n.min(6)) {
                out.push(format!("SuspensionInfo[{i}].{}", tail(read_field(m, arr + i * AXLE_STRIDE, f))));
            }
        } else {
            out.push(format!("{}.{}", f.part, tail(read_field(m, p, f))));
        }
    }
    for a in absent {
        out.push(format!("{a}: part absent (not in entry map)"));
    }
    out
}

/// devcmd `handling chain` | `handling dump`: log the chain, or every mapped field, for the car you
/// are in (or nearest within 3 m). Read-only.
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    let dump_all = match args {
        ["chain"] => false,
        ["dump"] => true,
        _ => return "usage: handling chain | handling dump".into(),
    };
    let Some(v) = crate::spawn::nearest_vehicle(g, 3.0) else { return "no vehicle within 3 m".into() };
    let m = Live;
    let c = match chain(&m, g.base, v) {
        Ok(c) => c,
        Err(e) => return format!("vehicle {v:#x}: {e}"),
    };
    if dump_all {
        let parts: Vec<(&'static str, u64)> = c.parts.iter().map(|p| (p.0, p.1)).collect();
        let lines = dump(&m, &parts);
        for l in &lines {
            crate::log!("handling dump {:08x}: {l}", c.name);
        }
        return format!("vehicle {v:#x} entry {:08x} parent {:08x}: {} field lines logged", c.name, c.parent, lines.len());
    }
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

    #[test]
    fn field_table_is_consistent() {
        for f in FIELDS {
            let size = PART_SIZE.iter().find(|p| p.0 == f.part).map(|p| p.1);
            let size = size.unwrap_or_else(|| panic!("{} has unknown part {}", f.name, f.part));
            assert!(f.off >= 8 || f.part == "SuspensionInfo", "{}: offset inside vtable", f.name);
            assert!(f.off + field_len(f.kind) <= size, "{} +{:#x} past {} size {size:#x}", f.name, f.off, f.part);
            assert_eq!(f.off % 4, 0, "{} misaligned", f.name);
            if f.part != "SuspensionInfo" {
                assert!(PARTS.iter().any(|p| p.0 == f.part), "{} not resolvable by chain()", f.part);
            }
        }
        // no two fields overlap inside the same part
        for (i, a) in FIELDS.iter().enumerate() {
            for b in &FIELDS[i + 1..] {
                if a.part == b.part {
                    let overlap = a.off < b.off + field_len(b.kind) && b.off < a.off + field_len(a.kind);
                    assert!(!overlap, "{} and {} overlap in {}", a.name, b.name, a.part);
                }
            }
        }
        // axle array sits inside Suspension, element size matches SuspensionInfo
        assert!(AXLE_COUNT + 2 <= 0x48 && AXLE_ARRAY + 8 <= AXLE_COUNT);
        assert_eq!(PART_SIZE.iter().find(|p| p.0 == "SuspensionInfo").unwrap().1, AXLE_STRIDE);
        let n = |c: Conf| FIELDS.iter().filter(|f| f.conf == c).count();
        assert_eq!(n(High) + n(Medium) + n(Low), FIELDS.len());
    }

    #[test]
    fn dump_reads_banshee_like_parts() {
        let mut m = Fake(BTreeMap::new());
        let (chassis, wheels, susp, axles, dt, gears) = (0x10_0000u64, 0x20_0000u64, 0x30_0000u64, 0x40_0000u64, 0x50_0000u64, 0x60_0000u64);
        let mut c = vec![0u8; 0xd0];
        c[8..12].copy_from_slice(&1565.0f32.to_le_bytes());
        c[0x20..0x24].copy_from_slice(&0.0f32.to_le_bytes());
        c[0x24..0x28].copy_from_slice(&(-0.085f32).to_le_bytes());
        c[0x28..0x2c].copy_from_slice(&0.075f32.to_le_bytes());
        m.put(chassis, &c);
        let mut w = vec![0u8; 0x210];
        w[8..12].copy_from_slice(&0.735f32.to_le_bytes());
        w[0x64..0x68].copy_from_slice(&0.0f32.to_le_bytes());
        w[0x68..0x6c].copy_from_slice(&1.0f32.to_le_bytes());
        w[0xb4..0xb8].copy_from_slice(&0.45f32.to_le_bytes());
        w[0x208..0x20c].copy_from_slice(&0x10u32.to_le_bytes());
        m.put(wheels, &w);
        let mut s = vec![0u8; 0x48];
        s[8..16].copy_from_slice(&le64(axles));
        s[0x10..0x12].copy_from_slice(&2u16.to_le_bytes());
        m.put(susp, &s);
        let mut a = vec![0u8; 0x1e0];
        a[0x8c..0x90].copy_from_slice(&0.12f32.to_le_bytes());
        a[0xf0 + 0x8c..0xf0 + 0x90].copy_from_slice(&0.14f32.to_le_bytes());
        m.put(axles, &a);
        let mut d = vec![0u8; 0xf8];
        d[0x9c..0xa0].copy_from_slice(&74.35f32.to_le_bytes());
        d[0xb8..0xc0].copy_from_slice(&le64(gears));
        d[0xc0..0xc2].copy_from_slice(&3u16.to_le_bytes());
        m.put(dt, &d);
        let g: Vec<u8> = [-3.06f32, 2.36, 1.44].iter().flat_map(|v| v.to_le_bytes()).collect();
        m.put(gears, &g);

        let out = dump(&m, &[("Chassis", chassis), ("Wheels", wheels), ("Suspension", susp), ("Drivetrain", dt)]);
        let has = |s: &str| out.iter().any(|l| l.contains(s));
        assert!(has("Chassis.fMass +0x8 = 1565 (High; V: fMass)"), "{out:#?}");
        assert!(has("Chassis.CentreOfMassOffset +0x20 = (0, -0.085, 0.075)"));
        assert!(has("Wheels.fSteeringLock (rad) +0x8 = 0.735"));
        assert!(has("Wheels.drive bias rear (runtime) +0x68 = 1"));
        assert!(has("Wheels.Flags +0x208 = 0x10"));
        assert!(has("SuspensionInfo[0].fSuspensionUpperLimit +0x8c = 0.12"));
        assert!(has("SuspensionInfo[1].fSuspensionUpperLimit +0x8c = 0.14"));
        assert!(!has("SuspensionInfo[2]"));
        assert!(has("Drivetrain.base top speed (m/s) +0x9c = 74.35"));
        assert!(has("fGearRatios ([0] reverse) +0xb8 = n=3 [-3.06, 2.36, 1.44]"));
        assert!(has("Engine: part absent"));
        assert!(has("Fuel: part absent"));
        assert_eq!(out.iter().filter(|l| l.contains("part absent")).count(), 3);
    }

    #[test]
    fn dump_reports_unreadable_fields() {
        let mut m = Fake(BTreeMap::new());
        m.put(0x10_0000, &[0u8; 0x10]); // Chassis part truncated after +0x10
        let out = dump(&m, &[("Chassis", 0x10_0000)]);
        assert!(out.iter().any(|l| l.starts_with("Chassis.fMass +0x8 = 0 ")));
        assert!(out.iter().any(|l| l.starts_with("Chassis.InertiaMultiplier +0x30 = unreadable")));
    }
}
