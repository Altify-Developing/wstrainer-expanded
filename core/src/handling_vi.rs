// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

// the game vehicle -> handling chain, from static analysis of game_scarlett_master.exe 1.0.2.1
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

/// One mapped handling field. `part` is a class from `PARTS`, or an element block from `ELEMS`
/// ("SuspensionInfo": one per axle; "TyreInfo": one per tyre axle group).
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    /// equivalent field name of the previous game's handling.meta ("" if none)
    pub v5: &'static str,
    pub part: &'static str,
    pub off: u64,
    pub kind: Kind,
    pub conf: Conf,
    /// plausible live range (each lane for Vec3); infinite for Hex32 and ArrF32. Taken a little wider
    /// than the spread of stock values, so a reading outside it means "wrong field" or "edited".
    pub lo: f32,
    pub hi: f32,
}

#[allow(clippy::too_many_arguments)]
const fn fld(name: &'static str, v5: &'static str, part: &'static str, off: u64, kind: Kind, conf: Conf, lo: f32, hi: f32) -> Field {
    Field { name, v5, part, off, kind, conf, lo, hi }
}

use Conf::{High, Low, Medium};
use Kind::{ArrF32, F32, Hex32, Vec3};

const INF: f32 = f32::INFINITY;
const NINF: f32 = f32::NEG_INFINITY;

/// Size of each part class (PSO LSCH), used to bound offsets.
pub const PART_SIZE: &[(&str, u64)] = &[
    ("Chassis", 0xd0),
    ("Wheels", 0x210),
    ("Drivetrain", 0xf8),
    ("Engine", 0x160),
    ("Suspension", 0x48),
    ("SuspensionInfo", 0xf0),
    ("TyreInfo", 0x34),
    ("TyreDef", 0x20),
    ("Fuel", 0x30),
    ("VehicleDamage", 0x28),
];
pub const AXLE_ARRAY: u64 = 0x08;
pub const AXLE_COUNT: u64 = 0x10;
pub const AXLE_STRIDE: u64 = 0xf0;

/// An array of element blocks inside a part: pointer at `owner + arr`, u16 count at `owner + count`.
/// Both are walked by the Wheels/Suspension post-load finaliser (0x140ef9f10).
#[derive(Clone, Copy, Debug)]
pub struct Elem {
    pub name: &'static str,
    pub owner: &'static str,
    pub arr: u64,
    pub count: u64,
    pub stride: u64,
    /// offset of the element's axle wheel mask (0x1 front, 0x4 rear, 0x8 third axle)
    pub axles: u64,
}

pub const ELEMS: &[Elem] = &[
    Elem { name: "SuspensionInfo", owner: "Suspension", arr: AXLE_ARRAY, count: AXLE_COUNT, stride: AXLE_STRIDE, axles: 0xd8 },
    Elem { name: "TyreInfo", owner: "Wheels", arr: 0x1f8, count: 0x200, stride: 0x34, axles: 0x04 },
];
/// At most this many elements of one array are read.
pub const MAX_ELEMS: u16 = 6;

pub fn elem(name: &str) -> Option<&'static Elem> {
    ELEMS.iter().find(|e| e.name == name)
}

/// Tyre definitions (HANDLING.md section 14): a table sorted by name hash of 0xAC-byte records
/// `{u32 name, 0xA8-byte definition}` at `[exe+0xa4b9980]`, u16 count at exe+0xa4b9988, searched by
/// 0x140faf700 (lower bound; returns record + 4). The per-wheel tyre simulation keeps the definition
/// pointer at wheel+0xae0. Global data shared by every car using that tyre: read-only here, never
/// validated for writes.
pub const TYRE_DEFS: u64 = 0x0a4b_9980;
pub const TYRE_DEF_COUNT: u64 = 0x0a4b_9988;
pub const TYRE_DEF_STRIDE: u64 = 0xac;
/// Grip blocks of a definition (parser class 8D26DFF3, 0x20 bytes): road at +0x00 (fills TyreInfo
/// fRoadTraction*), off-road at +0x20 (fills fOffRoadTraction*).
pub const TYRE_DEF_BLOCKS: &[(&str, u64)] = &[("road", 0x00), ("offroad", 0x20)];
/// A count above this means the table pointer/count is not what we think: read nothing.
pub const MAX_TYRE_DEFS: u16 = 4096;

/// Blocks that are not inside a part but reached through one: (class, part that must be present).
pub const GLOBAL_BLOCKS: &[(&str, &str)] = &[("TyreDef", "Wheels")];

/// Part that must be in the entry for blocks of `class` to exist.
pub fn owner_of(class: &str) -> &str {
    if let Some(g) = GLOBAL_BLOCKS.iter().find(|g| g.0 == class) {
        return g.1;
    }
    elem(class).map_or(class, |e| e.owner)
}

/// Definition (record + 4) of the tyre named `name`, found the way the game does (lower bound over
/// the sorted table). None when absent, when `name` is 0 or when the table looks wrong.
pub fn tyre_def(m: &impl Mem, base: u64, name: u32) -> Option<u64> {
    if name == 0 {
        return None;
    }
    let n = m.u16(base + TYRE_DEF_COUNT)?;
    if n == 0 || n > MAX_TYRE_DEFS {
        return None;
    }
    let table = m.ptr(base + TYRE_DEFS)?;
    let (mut lo, mut hi) = (0u64, u64::from(n));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if m.u32(table + mid * TYRE_DEF_STRIDE)? < name {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    (lo < u64::from(n) && m.u32(table + lo * TYRE_DEF_STRIDE)? == name).then_some(table + lo * TYRE_DEF_STRIDE + 4)
}

/// One "TyreDef.<name>.road" / ".offroad" block per distinct TyreName of the TyreInfo blocks in `insts`.
pub fn tyre_def_insts(m: &impl Mem, base: u64, insts: &[Inst], notes: &mut Vec<String>) -> Vec<Inst> {
    let mut names: Vec<u32> = Vec::new();
    for i in insts.iter().filter(|i| i.class == "TyreInfo") {
        if let Some(h) = m.u32(i.base)
            && !names.contains(&h)
        {
            names.push(h);
        }
    }
    let mut out = Vec::new();
    for h in names {
        match tyre_def(m, base, h) {
            Some(d) => {
                for &(tag, off) in TYRE_DEF_BLOCKS {
                    out.push(Inst { label: format!("TyreDef.{h:08x}.{tag}"), class: "TyreDef", base: d + off, axles: None });
                }
            }
            None => notes.push(format!("TyreDef {h:08x}: not found in the tyre table")),
        }
    }
    out
}

/// Static field map. Evidence per row is in HANDLING.md sections 12, 13 and 14.
#[rustfmt::skip]
pub const FIELDS: &[Field] = &[
    fld("fMass", "fMass", "Chassis", 0x08, F32, High, 0.1, 500_000.0),
    fld("fInitialDragCoeff", "fInitialDragCoeff", "Chassis", 0x0c, F32, High, 0.0, 0.05),
    fld("CentreOfMassOffset", "vecCentreOfMassOffset", "Chassis", 0x20, Vec3, High, -3.0, 3.0),
    fld("InertiaMultiplier", "vecInertiaMultiplier", "Chassis", 0x30, Vec3, High, 0.1, 5.0),
    fld("Flags", "strHandlingFlags (part)", "Chassis", 0xa0, Hex32, High, NINF, INF),
    fld("derived drag speed (runtime)", "", "Chassis", 0xa8, F32, Medium, 0.0, 1.0e6),
    fld("fForcedMinimumGroundClearance", "", "Chassis", 0xb4, F32, High, 0.0, 1.0),
    fld("fSlowSpeedGroundClearance", "", "Chassis", 0xb8, F32, High, 0.0, 1.0),
    fld("fHighSpeedGroundClearance", "", "Chassis", 0xbc, F32, High, 0.0, 1.0),
    fld("fSteeringLock (rad)", "fSteeringLock", "Wheels", 0x08, F32, High, 0.0, 1.6),
    fld("fSteeringLockInv (runtime 1/lock)", "", "Wheels", 0x0c, F32, High, 0.5, 50.0),
    fld("fAutoSteerMaxAngle", "", "Wheels", 0x30, F32, High, -1.0, 1.0),
    fld("fExtraCounterSteerAngleAdjust", "", "Wheels", 0x3c, F32, High, 0.0, 1.5),
    fld("fDriveBias (file, front share)", "fDriveBiasFront", "Wheels", 0x60, F32, High, -1.0, 1.0),
    fld("drive bias front (runtime)", "fDriveBiasFront x2", "Wheels", 0x64, F32, High, 0.0, 2.0),
    fld("drive bias rear (runtime)", "fDriveBiasRear x2", "Wheels", 0x68, F32, High, 0.0, 2.0),
    fld("fBrakeForce", "fBrakeForce", "Wheels", 0xb4, F32, High, 0.0, 10.0),
    fld("fBrakeBias (front)", "fBrakeBiasFront", "Wheels", 0xb8, F32, Medium, 0.0, 1.0),
    fld("brake bias speed threshold", "", "Wheels", 0xc8, F32, Low, 0.0, 100.0),
    fld("fHandBrakeForce", "fHandBrakeForce", "Wheels", 0xcc, F32, High, 0.0, 5.0),
    fld("fTractionBias (front)", "fTractionBiasFront", "Wheels", 0x100, F32, Medium, 0.0, 1.0),
    fld("fLowSpeedTractionLossMult", "fLowSpeedTractionLossMult", "Wheels", 0x108, F32, High, 0.0, 5.0),
    fld("low-speed traction loss recovery speed scale", "", "Wheels", 0x10c, F32, Medium, 0.0, 10.0),
    fld("low-speed traction loss mult (wheel flag 30 mode)", "fLowSpeedTractionLossMult (alt)", "Wheels", 0x110, F32, Medium, 0.0, 5.0),
    fld("fLowSpeedTractionLossBias", "", "Wheels", 0x114, F32, High, 0.0, 1.0),
    fld("low-speed traction loss surface term", "", "Wheels", 0x118, F32, Medium, 0.0, 10.0),
    fld("low-speed traction loss slope term", "", "Wheels", 0x11c, F32, Medium, 0.0, 10.0),
    fld("tyre term 120 (default of TyreInfo +0xc)", "", "Wheels", 0x120, F32, Low, 0.0, 0.5),
    fld("tyre term 124 (default of TyreInfo +0x10)", "", "Wheels", 0x124, F32, Low, 0.0, 2.0),
    fld("tyre term 128 (default of TyreInfo +0x14)", "", "Wheels", 0x128, F32, Low, 0.0, 5.0),
    fld("tyre term 12C (default of TyreInfo +0x18)", "", "Wheels", 0x12c, F32, Low, 0.0, 2.0),
    fld("fWheelMass", "", "Wheels", 0x188, F32, Medium, 0.0, 1000.0),
    fld("Flags", "strHandlingFlags (part)", "Wheels", 0x208, Hex32, High, NINF, INF),
    fld("fFrictionClutchSlipStrength", "fClutchChangeRateScale? (clutch engaged)", "Drivetrain", 0x14, F32, High, 0.0, 5.0),
    fld("fFrictionClutchStickStrength", "fClutchChangeRateScale? (slip test)", "Drivetrain", 0x18, F32, High, 0.0, 10.0),
    fld("fClutchDelay", "", "Drivetrain", 0x2c, F32, Medium, 0.0, 1.0),
    fld("fForwardSlipForUpChangeMax", "", "Drivetrain", 0x3c, F32, High, 0.0, 1.0),
    fld("fMinAllowedSlipForUpShiftBeyondFirst", "", "Drivetrain", 0x40, F32, High, 0.0, 1.0),
    fld("gearbox fraction 50", "", "Drivetrain", 0x50, F32, Low, 0.0, 1.0),
    fld("fMinRPMMappingForFullThrottle", "", "Drivetrain", 0x54, F32, High, 0.0, 1.0),
    fld("fPeakRPMMappingForFullThrottle", "", "Drivetrain", 0x5c, F32, High, 0.0, 1.0),
    fld("fShiftDelay", "", "Drivetrain", 0x80, F32, Medium, 0.0, 1.0),
    fld("fUpShiftDelay", "", "Drivetrain", 0x84, F32, High, 0.0, 1.0),
    fld("fDownShiftDelay", "", "Drivetrain", 0x88, F32, High, 0.0, 1.0),
    fld("fGearboxMaxSpeed (base top speed m/s)", "fInitialDriveMaxFlatVel", "Drivetrain", 0x9c, F32, High, 0.0, 200.0),
    fld("fReverseThrottleMult", "", "Drivetrain", 0xa0, F32, Medium, 0.0, 2.0),
    fld("fSpeedLimiter", "", "Drivetrain", 0xa4, F32, Medium, -1.0, 200.0),
    fld("fGearRatios ([0] reverse)", "nInitialDriveGears = n-1", "Drivetrain", 0xb8, ArrF32, Medium, NINF, INF),
    fld("fFinalDriveRatio", "", "Drivetrain", 0xd8, F32, High, -1.0, 20.0),
    fld("Flags", "strHandlingFlags (part)", "Drivetrain", 0xf0, Hex32, High, NINF, INF),
    fld("fEngineInertia", "fDriveInertia", "Engine", 0x18, F32, Medium, 0.0, 50.0),
    fld("fEngineTorqueMultiplier (N*m, peak = x * max curve)", "fInitialDriveForce", "Engine", 0x20, F32, High, 0.0, 30_000.0),
    fld("fRevLimiterRange", "", "Engine", 0x24, F32, High, -1.0, 1.0),
    fld("fOilVolume", "fOilVolume", "Engine", 0x48, F32, High, 0.0, 20.0),
    fld("spring force candidate", "fSuspensionForce?", "SuspensionInfo", 0x04, F32, Low, 0.0, 5.0),
    fld("fSuspensionCompDamp", "fSuspensionCompDamp", "SuspensionInfo", 0x08, F32, High, 0.0, 5.0),
    fld("fSuspensionReboundDamp", "fSuspensionReboundDamp", "SuspensionInfo", 0x0c, F32, High, 0.0, 8.0),
    fld("fSuspensionUpperLimit", "fSuspensionUpperLimit", "SuspensionInfo", 0x8c, F32, High, -0.5, 1.0),
    fld("fSuspensionLowerLimit", "fSuspensionLowerLimit", "SuspensionInfo", 0x90, F32, High, -1.0, 0.5),
    fld("fSuspensionRaise", "fSuspensionRaise", "SuspensionInfo", 0x9c, F32, High, -0.5, 0.5),
    fld("fAirBagSuspensionRaise", "", "SuspensionInfo", 0xa0, F32, High, 0.0, 0.5),
    fld("fAntiRollBarForce", "fAntiRollBarForce (per axle)", "SuspensionInfo", 0xac, F32, High, 0.0, 5.0),
    fld("fRollCentreHeight", "fRollCentreHeightFront/Rear", "SuspensionInfo", 0xb0, F32, Medium, -1.0, 2.0),
    fld("fRollCentreHeightPercentage", "fRollCentreHeightFront/Rear (relative)", "SuspensionInfo", 0xb4, F32, High, -1.0, 16.0),
    fld("fPitchCentreHeightPercentage", "", "SuspensionInfo", 0xb8, F32, High, -1.0, 6.0),
    fld("Axles (wheel mask)", "", "SuspensionInfo", 0xd8, Hex32, High, NINF, INF),
    fld("TyreName (tyre definition hash)", "", "TyreInfo", 0x00, Hex32, High, NINF, INF),
    fld("Axles (wheel mask)", "", "TyreInfo", 0x04, Hex32, High, NINF, INF),
    fld("TyrePressure", "", "TyreInfo", 0x08, F32, High, 0.0, 100.0),
    fld("override of Wheels +0x120 (<0 = use it)", "", "TyreInfo", 0x0c, F32, Medium, -0.02, 0.5),
    fld("override of Wheels +0x124 (<0 = use it)", "", "TyreInfo", 0x10, F32, Medium, -0.02, 2.0),
    fld("override of Wheels +0x128 (<0 = use it)", "", "TyreInfo", 0x14, F32, Medium, -0.02, 5.0),
    fld("override of Wheels +0x12C (<0 = use it)", "", "TyreInfo", 0x18, F32, Medium, -0.02, 2.0),
    fld("fTractionPeak (fills +0x24/+0x2c when both 0)", "fTractionCurveMax (shorthand)", "TyreInfo", 0x1c, F32, Medium, 0.0, 5.0),
    fld("traction slide (fills +0x28/+0x30 when both 0)", "fTractionCurveMin (shorthand)", "TyreInfo", 0x20, F32, Medium, 0.0, 5.0),
    fld("fRoadTractionPeak (traction curve max, set A)", "fTractionCurveMax", "TyreInfo", 0x24, F32, High, 0.0, 5.0),
    fld("fRoadTractionSliding (traction curve min, set A)", "fTractionCurveMin", "TyreInfo", 0x28, F32, High, 0.0, 5.0),
    fld("fOffRoadTractionPeak (set B)", "fTractionCurveMax (off-road)", "TyreInfo", 0x2c, F32, High, 0.0, 5.0),
    fld("fOffRoadTractionSliding (set B)", "fTractionCurveMin (off-road)", "TyreInfo", 0x30, F32, High, 0.0, 5.0),
    fld("fPeakSlipAngle (deg)", "fTractionCurveLateral", "TyreDef", 0x00, F32, High, 1.0, 45.0),
    fld("fPeakSlipRatio", "", "TyreDef", 0x04, F32, Medium, 0.0, 2.0),
    fld("sliding slip angle (deg)", "", "TyreDef", 0x08, F32, Low, 1.0, 90.0),
    fld("sliding slip ratio?", "", "TyreDef", 0x0c, F32, Low, 0.0, 2.0),
    fld("fPeakForceCoefficient (default of fRoad/OffRoadTractionPeak)", "fTractionCurveMax (tyre default)", "TyreDef", 0x10, F32, High, 0.0, 5.0),
    fld("fSlidingForceCoefficient (default of ...TractionSliding)", "fTractionCurveMin (tyre default)", "TyreDef", 0x14, F32, High, 0.0, 5.0),
    fld("fLongitudinalFrictionMult", "", "TyreDef", 0x18, F32, Medium, 0.0, 5.0),
    fld("fLateralFrictionMult", "", "TyreDef", 0x1c, F32, Medium, 0.0, 5.0),
    fld("fPetrolTankVolume", "fPetrolTankVolume", "Fuel", 0x08, F32, High, 0.0, 1.0e6),
    fld("fPetrolConsumptionRate", "", "Fuel", 0x0c, F32, High, -1.0, 1.0),
    fld("fCollisionDamageMult", "fCollisionDamageMult", "VehicleDamage", 0x08, F32, High, 0.0, 10.0),
    fld("fWeaponDamageMult", "fWeaponDamageMult", "VehicleDamage", 0x0c, F32, High, 0.0, 10.0),
    fld("fDeformationDamageMult", "fDeformationDamageMult", "VehicleDamage", 0x10, F32, High, 0.0, 10.0),
    fld("fEngineDamageMult", "fEngineDamageMult", "VehicleDamage", 0x14, F32, High, 0.0, 10.0),
    fld("fWeaponDamageScaledToVehHealthMult", "", "VehicleDamage", 0x1c, F32, High, 0.0, 10.0),
];

/// Fields whose meaning AND live effect were confirmed in the game (HANDLING.md 13.4). Only these
/// may ever be written (presets). Empty until a live round confirms them: add `(part, offset)`
/// pairs here, one per confirmed behaviour test, never a whole part at once.
pub const VALIDATED: &[(&str, u64)] = &[];

pub fn is_validated(part: &str, off: u64) -> bool {
    VALIDATED.iter().any(|&(p, o)| p == part && o == off)
}

/// Editor pages, in menu order (HANDLING.md section 19). Every field is on exactly one.
pub const PAGES: &[&str] = &["Body", "Steering", "Drive and gearbox", "Engine", "Brakes", "Traction and tyres", "Suspension", "Fuel and damage"];

/// The editor page a field belongs to (by part, and by offset inside Wheels, which mixes steering,
/// drive split, brakes and traction).
pub fn page(f: &Field) -> &'static str {
    match (f.part, f.off) {
        ("Chassis", _) => "Body",
        ("Wheels", 0..=0x5f) => "Steering",
        ("Wheels", 0x60..=0x6f) | ("Drivetrain", _) => "Drive and gearbox",
        ("Engine", _) => "Engine",
        ("Wheels", 0xb0..=0xdf) => "Brakes",
        ("Wheels", _) | ("TyreInfo" | "TyreDef", _) => "Traction and tyres",
        ("Suspension" | "SuspensionInfo", _) => "Suspension",
        _ => "Fuel and damage",
    }
}

/// Whether a field may be written by this build, and if not, why (HANDLING.md section 19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// in VALIDATED (and its linked field too): presets and handling files may write it
    Writable,
    /// a number, but no live test has confirmed it yet: read-only
    NotValidated,
    /// written only together with the field it is derived from (steering lock -> 1/lock)
    Linked,
    /// shared by every car on that tyre (TyreDef): never writable
    Global,
    /// flags, hashes, masks and arrays: never writable
    NotNumber,
}

/// Fields written only from another one: (part, source offset, derived offset).
pub const LINKED: &[(&str, u64, u64)] = &[("Wheels", 0x08, 0x0c)];

pub fn access(f: &Field) -> Access {
    access_with(f, is_validated)
}

/// `access` against a given validation list (tests use their own).
pub fn access_with(f: &Field, validated: impl Fn(&str, u64) -> bool) -> Access {
    if GLOBAL_BLOCKS.iter().any(|g| g.0 == f.part) {
        return Access::Global;
    }
    if !matches!(f.kind, Kind::F32 | Kind::Vec3) {
        return Access::NotNumber;
    }
    if LINKED.iter().any(|l| l.0 == f.part && l.2 == f.off) {
        return Access::Linked;
    }
    let link_ok = LINKED.iter().find(|l| l.0 == f.part && l.1 == f.off).is_none_or(|l| validated(f.part, l.2));
    if validated(f.part, f.off) && link_ok { Access::Writable } else { Access::NotValidated }
}

/// Short label for an Access, used in logs and handling files.
pub fn access_label(a: Access) -> &'static str {
    match a {
        Access::Writable => "validated, writable",
        Access::NotValidated => "not validated, read-only",
        Access::Linked => "set with its linked field",
        Access::Global => "shared by every car on the tyre, read-only",
        Access::NotNumber => "flags or array, read-only",
    }
}

/// Every field grouped by page, in PAGES order, one line each:
/// `Page: name Part+0xOFF (Conf; access)`.
pub fn field_pages(validated: impl Fn(&str, u64) -> bool + Copy) -> Vec<String> {
    let mut out = Vec::new();
    for p in PAGES {
        for f in FIELDS.iter().filter(|f| page(f) == *p) {
            out.push(format!("{p}: {} {}+{:#x} ({:?}; {})", f.name, f.part, f.off, f.conf, access_label(access_with(f, validated))));
        }
    }
    out
}

/// Bytes a field occupies inside its part.
pub fn field_len(k: Kind) -> u64 {
    match k {
        F32 | Hex32 => 4,
        Vec3 => 12,
        ArrF32 => 10,
    }
}

/// The mapped field whose bytes cover `part + off`.
pub fn field_at(part: &str, off: u64) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.part == part && f.off <= off && off < f.off + field_len(f.kind))
}

/// Fields matching a query: "Part+0xOFF" (exact part, offset inside the field), "all", or a
/// case-insensitive piece of the field name or of its previous-game name.
pub fn find_fields(q: &str) -> Vec<&'static Field> {
    if q.eq_ignore_ascii_case("all") {
        return FIELDS.iter().collect();
    }
    if let Some((p, o)) = q.split_once('+') {
        let o = o.trim_start_matches("0x").trim_start_matches("0X");
        if let Ok(o) = u64::from_str_radix(o, 16) {
            return FIELDS.iter().filter(|f| f.part.eq_ignore_ascii_case(p) && f.off <= o && o < f.off + field_len(f.kind)).collect();
        }
    }
    let q = q.to_ascii_lowercase();
    FIELDS.iter().filter(|f| f.name.to_ascii_lowercase().contains(&q) || f.v5.to_ascii_lowercase().contains(&q)).collect()
}

fn f32_at(m: &impl Mem, at: u64) -> Option<f32> {
    m.u32(at).map(f32::from_bits)
}

/// One readable block: a part, or element `i` of an element array.
#[derive(Clone, Debug, PartialEq)]
pub struct Inst {
    /// "Chassis" or "SuspensionInfo[1]"
    pub label: String,
    /// class the FIELDS rows use ("Chassis", "SuspensionInfo", ...)
    pub class: &'static str,
    pub base: u64,
    /// axle wheel mask of an element (None for parts or when unreadable)
    pub axles: Option<u32>,
}

/// Every part in `parts` that has a known size, then the elements of each element array.
/// `notes` gets one line per element array that is empty or unreadable.
pub fn instances(m: &impl Mem, parts: &[(&'static str, u64)], notes: &mut Vec<String>) -> Vec<Inst> {
    let mut out = Vec::new();
    for &(class, p) in parts {
        if PART_SIZE.iter().any(|s| s.0 == class) {
            out.push(Inst { label: class.to_string(), class, base: p, axles: None });
        }
    }
    for e in ELEMS {
        let Some(&(_, p)) = parts.iter().find(|x| x.0 == e.owner) else { continue };
        match (m.u16(p + e.count), m.ptr(p + e.arr)) {
            (Some(0), _) => notes.push(format!("{}: none (count 0)", e.name)),
            (Some(n), Some(arr)) => {
                for i in 0..u64::from(n.min(MAX_ELEMS)) {
                    let base = arr + i * e.stride;
                    out.push(Inst { label: format!("{}[{i}]", e.name), class: e.name, base, axles: m.u32(base + e.axles) });
                }
            }
            _ => notes.push(format!("{}: array unreadable", e.name)),
        }
    }
    out
}

/// `instances`, plus the tyre definition blocks when the exe base is known.
pub fn instances_at(m: &impl Mem, base: Option<u64>, parts: &[(&'static str, u64)], notes: &mut Vec<String>) -> Vec<Inst> {
    let mut v = instances(m, parts, notes);
    if let Some(b) = base {
        let t = tyre_def_insts(m, b, &v, notes);
        v.extend(t);
    }
    v
}

/// Format one field of a part (or element) at `base`. Read-only.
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

/// Numeric lanes of a field (1 for F32, 3 for Vec3, none for Hex32/ArrF32).
pub fn lanes(m: &impl Mem, base: u64, f: &Field) -> Option<Vec<f32>> {
    match f.kind {
        F32 => Some(vec![f32_at(m, base + f.off)?]),
        Vec3 => Some(vec![f32_at(m, base + f.off)?, f32_at(m, base + f.off + 4)?, f32_at(m, base + f.off + 8)?]),
        Hex32 | ArrF32 => None,
    }
}

/// Every mapped field for the parts in `parts` (class, pointer), one line each:
/// `Part[axle].name +off = value (conf; V: name)`. Missing parts give one "absent" line. With `base`
/// (the exe image base) the tyre definitions named by the TyreInfo items are dumped too.
pub fn dump(m: &impl Mem, base: Option<u64>, parts: &[(&'static str, u64)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut notes = Vec::new();
    let insts = instances_at(m, base, parts, &mut notes);
    let mut absent: Vec<&str> = Vec::new();
    for f in FIELDS {
        let owner = owner_of(f.part);
        if !parts.iter().any(|p| p.0 == owner) {
            if !absent.contains(&owner) {
                absent.push(owner);
            }
            continue;
        }
        let v5 = if f.v5.is_empty() { String::new() } else { format!("; V: {}", f.v5) };
        for i in insts.iter().filter(|i| i.class == f.part) {
            out.push(format!("{}.{} +{:#x} = {} ({:?}{v5})", i.label, f.name, f.off, read_field(m, i.base, f), f.conf));
        }
    }
    out.extend(notes);
    for a in absent {
        out.push(format!("{a}: part absent (not in entry map)"));
    }
    out
}

/// Gearbox and drive summary of one car (handling6, HANDLING.md section 15): the previous game's handling-menu
/// numbers that the previous game kept in flat fields, read from the parts that hold them now. Read-only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gearbox {
    /// Drivetrain+0xB8 fGearRatios: [0] is reverse, [1..] the forward gears (empty if unreadable)
    pub ratios: Vec<f32>,
    /// Drivetrain+0xD8 fFinalDriveRatio (-1 in the file = not set)
    pub final_drive: Option<f32>,
    /// Drivetrain+0x9C fGearboxMaxSpeed, m/s (previous game: fInitialDriveMaxFlatVel)
    pub top_speed: Option<f32>,
    /// Drivetrain+0xA4 fSpeedLimiter, m/s (-1 = off)
    pub limiter: Option<f32>,
    /// Wheels+0x60 fDriveBias as written in the file (previous game: fDriveBiasFront)
    pub bias_file: Option<f32>,
    /// Wheels+0x64 / +0x68: front / rear drive shares filled at load (what the game's code reads)
    pub shares: Option<(f32, f32)>,
    /// Engine+0x20 fEngineTorqueMultiplier (N*m before the torque curve; previous game: fInitialDriveForce)
    pub torque: Option<f32>,
}

/// Most gear ratios read (the editor's own cap; real cars have up to about 10).
pub const MAX_GEARS: u16 = 24;

impl Gearbox {
    /// Forward gears (previous game: nInitialDriveGears): the ratio count less reverse.
    pub fn forward_gears(&self) -> usize {
        self.ratios.len().saturating_sub(1)
    }
}

/// The front / rear drive shares the game's Wheels finaliser (0x140EF9B30) makes from the file's
/// drive bias: below 0 none, below 0.1 rear only, above 0.9 front only, else 2x and 2 - 2x
/// (the previous game's fDriveBiasFront split).
pub fn drive_shares(bias: f32) -> (f32, f32) {
    if bias < 0.0 {
        (0.0, 0.0)
    } else if bias < 0.1 {
        (0.0, 1.0)
    } else if bias > 0.9 {
        (1.0, 0.0)
    } else {
        (2.0 * bias, 2.0 - 2.0 * bias)
    }
}

/// "RWD", "FWD", "AWD" or "none" from the runtime drive shares.
pub fn drive_layout(front: f32, rear: f32) -> &'static str {
    match (front > 0.0, rear > 0.0) {
        (false, true) => "RWD",
        (true, false) => "FWD",
        (true, true) => "AWD",
        (false, false) => "none",
    }
}

/// Read the gearbox summary from a car's parts (class, pointer), as `chain` gives them. A part
/// that is absent or unreadable leaves its fields None / empty.
pub fn gearbox(m: &impl Mem, parts: &[(&'static str, u64)]) -> Gearbox {
    let part = |c: &str| parts.iter().find(|p| p.0 == c).map(|p| p.1);
    let mut g = Gearbox::default();
    if let Some(d) = part("Drivetrain") {
        g.top_speed = f32_at(m, d + 0x9c);
        g.limiter = f32_at(m, d + 0xa4);
        g.final_drive = f32_at(m, d + 0xd8);
        if let (Some(p), Some(n)) = (m.ptr(d + 0xb8), m.u16(d + 0xc0)) {
            let n = u64::from(n.min(MAX_GEARS));
            g.ratios = (0..n).map_while(|i| f32_at(m, p + i * 4)).collect();
            if g.ratios.len() as u64 != n {
                g.ratios.clear();
            }
        }
    }
    if let Some(w) = part("Wheels") {
        g.bias_file = f32_at(m, w + 0x60);
        g.shares = f32_at(m, w + 0x64).zip(f32_at(m, w + 0x68));
    }
    g.torque = part("Engine").and_then(|e| f32_at(m, e + 0x20));
    g
}

fn opt(v: Option<f32>) -> String {
    v.map_or_else(|| "?".into(), |v| format!("{v}"))
}

/// One line, handling-menu style of the previous game:
/// `6 gears (+R) 2.36/1.44/... final -1 | top 74.35 m/s (268 km/h) | limiter off | RWD (front 0 rear 1, file 0) | torque 484 N*m`.
/// The shares come from memory; when they disagree with `drive_shares(file)` the line says so
/// (the finaliser did not run on this block, or something edited it).
pub fn gearbox_line(g: &Gearbox) -> String {
    let gears = if g.ratios.is_empty() {
        "gears ?".to_string()
    } else {
        let fwd: Vec<String> = g.ratios[1..].iter().map(|r| format!("{r}")).collect();
        format!("{} gears (+R {}) {}", g.forward_gears(), g.ratios[0], fwd.join("/"))
    };
    let top = g.top_speed.map_or_else(|| "top ?".into(), |t| format!("top {t} m/s ({:.0} km/h)", t * 3.6));
    let lim = match g.limiter {
        Some(l) if l <= 0.0 => "limiter off".to_string(),
        Some(l) => format!("limiter {l} m/s"),
        None => "limiter ?".into(),
    };
    let drive = match g.shares {
        Some((f, r)) => {
            let odd = g.bias_file.is_some_and(|b| drive_shares(b) != (f, r));
            format!("{} (front {f} rear {r}, file {}{})", drive_layout(f, r), opt(g.bias_file), if odd { ", NOT the load split" } else { "" })
        }
        None => format!("drive ? (file {})", opt(g.bias_file)),
    };
    format!("{gears} final {} | {top} | {lim} | {drive} | torque {} N*m", opt(g.final_drive), opt(g.torque))
}

/// The first part of what devcmd takes; handling_lab and handling_file USAGE are the rest (all of
/// it is `/help handling`).
pub(crate) const USAGE: &str = "handling chain | handling dump | handling gears [set <i> <ratio> | preset close|long|stock] [dry]";

/// devcmd `handling chain` | `handling dump`: log the chain, or every mapped field, for the car you
/// are in (or nearest within 3 m). Read-only. `diff`, `verify` and `preset` go to `handling_lab`.
pub fn devcmd(g: &Game, args: &[&str]) -> String {
    let dump_all = match args {
        ["chain"] => false,
        ["dump"] => true,
        ["gears", rest @ ..] => return gears_cmd(g, rest),
        ["diff" | "verify" | "preset", ..] => return crate::handling_lab::devcmd(g, args),
        ["file" | "fields", ..] => return crate::handling_file::devcmd(g, args),
        _ => return format!("usage: {USAGE} | {} | {}", crate::handling_lab::USAGE, crate::handling_file::USAGE),
    };
    let Some(v) = crate::vehx::mine_or_nearest(g, 3.0) else { return "no vehicle within 3 m".into() };
    let m = Live;
    let c = match chain(&m, g.base, v) {
        Ok(c) => c,
        Err(e) => return format!("vehicle {v:#x}: {e}"),
    };
    if dump_all {
        let parts: Vec<(&'static str, u64)> = c.parts.iter().map(|p| (p.0, p.1)).collect();
        let lines = dump(&m, Some(g.base), &parts);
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

/// The gearbox summary line of vehicle `v` (read-only; the parts can be shared by every car of
/// the model, so nothing here writes).
pub fn car_gearbox(base: u64, v: u64) -> Result<(u32, String), String> {
    let m = Live;
    let c = chain(&m, base, v)?;
    let parts: Vec<(&'static str, u64)> = c.parts.iter().map(|p| (p.0, p.1)).collect();
    Ok((c.name, gearbox_line(&gearbox(&m, &parts))))
}

/// devcmd `handling gears`: log the gearbox summary of the car you are in (or nearest within 3 m).
/// With no arguments it also logs the gear-ratio candidates (handling_gears, HANDLING.md 20); with
/// `set` / `preset` it goes to the per-car gear editor.
fn gears_cmd(g: &Game, args: &[&str]) -> String {
    let Some(v) = crate::vehx::mine_or_nearest(g, 3.0) else { return "no vehicle within 3 m".into() };
    if !args.is_empty() {
        return crate::handling_gears::devcmd(g, v, args);
    }
    match car_gearbox(g.base, v) {
        Ok((name, line)) => {
            crate::log!("handling gears {name:08x}: {line}");
            let more = crate::handling_gears::devcmd(g, v, &[]);
            format!("vehicle {v:#x} entry {name:08x}: {line}; {more}")
        }
        Err(e) => format!("vehicle {v:#x}: {e}"),
    }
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
            let is_elem = elem(f.part).is_some();
            let is_global = GLOBAL_BLOCKS.iter().any(|g| g.0 == f.part);
            assert!(f.off >= 8 || is_elem || is_global, "{}: offset inside vtable", f.name);
            assert!(f.off + field_len(f.kind) <= size, "{} +{:#x} past {} size {size:#x}", f.name, f.off, f.part);
            assert_eq!(f.off % 4, 0, "{} misaligned", f.name);
            assert!(f.lo <= f.hi, "{}: range", f.name);
            if !is_elem && !is_global {
                assert!(PARTS.iter().any(|p| p.0 == f.part), "{} not resolvable by chain()", f.part);
            }
            assert!(PARTS.iter().any(|p| p.0 == owner_of(f.part)), "{}: owner of {} not a part", f.name, f.part);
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
        // element arrays sit inside their owner, element size matches the element class
        for e in ELEMS {
            let owner = PART_SIZE.iter().find(|p| p.0 == e.owner).unwrap().1;
            assert!(e.count + 2 <= owner && e.arr + 8 <= owner && e.arr % 8 == 0, "{}", e.name);
            assert_eq!(PART_SIZE.iter().find(|p| p.0 == e.name).unwrap().1, e.stride, "{}", e.name);
            assert!(e.axles + 4 <= e.stride);
            // the array and count do not overlap a mapped field of the owner
            assert!(field_at(e.owner, e.arr).is_none() && field_at(e.owner, e.count).is_none(), "{}", e.name);
        }
        assert_eq!(elem("SuspensionInfo").unwrap().stride, AXLE_STRIDE);
        // only confident numeric fields can ever be marked validated
        for &(p, o) in VALIDATED {
            let f = FIELDS.iter().find(|f| f.part == p && f.off == o).unwrap_or_else(|| panic!("validated {p}+{o:#x} not a field"));
            assert!(f.conf >= Medium && matches!(f.kind, F32 | Vec3), "{p}+{o:#x}");
            // global tyre definitions are shared by every car on that tyre: never writable
            assert!(!GLOBAL_BLOCKS.iter().any(|g| g.0 == p), "{p}+{o:#x} is global data");
        }
        // every tyre definition block fits the definition (0xA8 bytes after the name)
        for &(_, off) in TYRE_DEF_BLOCKS {
            assert!(off + PART_SIZE.iter().find(|p| p.0 == "TyreDef").unwrap().1 <= TYRE_DEF_STRIDE - 4);
        }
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

        let out = dump(&m, None, &[("Chassis", chassis), ("Wheels", wheels), ("Suspension", susp), ("Drivetrain", dt)]);
        let has = |s: &str| out.iter().any(|l| l.contains(s));
        assert!(has("Chassis.fMass +0x8 = 1565 (High; V: fMass)"), "{out:#?}");
        assert!(has("Chassis.CentreOfMassOffset +0x20 = (0, -0.085, 0.075)"));
        assert!(has("Wheels.fSteeringLock (rad) +0x8 = 0.735"));
        assert!(has("Wheels.drive bias rear (runtime) +0x68 = 1"));
        assert!(has("Wheels.Flags +0x208 = 0x10"));
        assert!(has("SuspensionInfo[0].fSuspensionUpperLimit +0x8c = 0.12"));
        assert!(has("SuspensionInfo[1].fSuspensionUpperLimit +0x8c = 0.14"));
        assert!(!has("SuspensionInfo[2]"));
        assert!(has("Drivetrain.fGearboxMaxSpeed (base top speed m/s) +0x9c = 74.35"));
        assert!(has("fGearRatios ([0] reverse) +0xb8 = n=3 [-3.06, 2.36, 1.44]"));
        assert!(has("Engine: part absent"));
        assert!(has("Fuel: part absent"));
        assert_eq!(out.iter().filter(|l| l.contains("part absent")).count(), 3);
    }

    /// Tyre table at exe+TYRE_DEFS with records for `names` (sorted), definition road block +0x00 =
    /// peak slip angle `10 + i`, off-road block +0x10 = 1.5.
    fn tyre_table(m: &mut Fake, base: u64, table: u64, names: &[u32]) {
        m.put(base + TYRE_DEFS, &le64(table));
        m.put(base + TYRE_DEF_COUNT, &(names.len() as u16).to_le_bytes());
        let mut t = vec![0u8; names.len() * TYRE_DEF_STRIDE as usize];
        for (i, h) in names.iter().enumerate() {
            let r = i * TYRE_DEF_STRIDE as usize;
            t[r..r + 4].copy_from_slice(&h.to_le_bytes());
            t[r + 4..r + 8].copy_from_slice(&(10.0 + i as f32).to_le_bytes());
            t[r + 4 + 0x30..r + 4 + 0x34].copy_from_slice(&1.5f32.to_le_bytes());
        }
        m.put(table, &t);
    }

    #[test]
    fn tyre_def_lookup_matches_the_game_search() {
        let base = 0x1_4000_0000u64;
        let mut m = Fake(BTreeMap::new());
        let names = [0x04d7_e4c2u32, 0x5000_0000, 0xa761_0cd0, 0xe4df_46d5];
        tyre_table(&mut m, base, 0x70_0000, &names);
        for (i, &h) in names.iter().enumerate() {
            assert_eq!(tyre_def(&m, base, h), Some(0x70_0000 + i as u64 * TYRE_DEF_STRIDE + 4), "{h:08x}");
        }
        assert_eq!(tyre_def(&m, base, 0x0000_0001), None); // before the first
        assert_eq!(tyre_def(&m, base, 0x6000_0000), None); // between two
        assert_eq!(tyre_def(&m, base, 0xffff_ffff), None); // after the last
        assert_eq!(tyre_def(&m, base, 0), None);
        // a count past the sanity limit reads nothing
        m.put(base + TYRE_DEF_COUNT, &(MAX_TYRE_DEFS + 1).to_le_bytes());
        assert_eq!(tyre_def(&m, base, names[0]), None);
        m.put(base + TYRE_DEF_COUNT, &0u16.to_le_bytes());
        assert_eq!(tyre_def(&m, base, names[0]), None);
    }

    #[test]
    fn dump_follows_tyre_items_to_their_definitions() {
        let base = 0x1_4000_0000u64;
        let mut m = Fake(BTreeMap::new());
        let (wheels, items) = (0x20_0000u64, 0x21_0000u64);
        let mut w = vec![0u8; 0x210];
        w[0x114..0x118].copy_from_slice(&0.5f32.to_le_bytes());
        w[0x1f8..0x200].copy_from_slice(&le64(items));
        w[0x200..0x202].copy_from_slice(&3u16.to_le_bytes());
        m.put(wheels, &w);
        // front and rear share tyre 04d7e4c2, the third item names a tyre missing from the table
        let mut it = vec![0u8; 0x34 * 3];
        for (i, (h, ax)) in [(0x04d7_e4c2u32, 1u32), (0x04d7_e4c2, 4), (0x0bad_0bad, 8)].iter().enumerate() {
            it[i * 0x34..i * 0x34 + 4].copy_from_slice(&h.to_le_bytes());
            it[i * 0x34 + 4..i * 0x34 + 8].copy_from_slice(&ax.to_le_bytes());
            it[i * 0x34 + 0x24..i * 0x34 + 0x28].copy_from_slice(&2.08f32.to_le_bytes());
        }
        m.put(items, &it);
        tyre_table(&mut m, base, 0x70_0000, &[0x0100_0000, 0x04d7_e4c2]);

        let out = dump(&m, Some(base), &[("Wheels", wheels)]);
        let has = |s: &str| out.iter().any(|l| l.contains(s));
        assert!(has("Wheels.fLowSpeedTractionLossBias +0x114 = 0.5 (High)"), "{out:#?}");
        assert!(has("TyreInfo[1].fRoadTractionPeak (traction curve max, set A) +0x24 = 2.08 (High; V: fTractionCurveMax)"));
        assert!(has("TyreDef.04d7e4c2.road.fPeakSlipAngle (deg) +0x0 = 11 (High; V: fTractionCurveLateral)"));
        assert!(has("TyreDef.04d7e4c2.offroad.fPeakForceCoefficient"));
        assert!(has("TyreDef.04d7e4c2.offroad.fSlidingForceCoefficient"));
        assert!(has("TyreDef 0bad0bad: not found in the tyre table"));
        // one definition, two blocks, even though two items name it
        assert_eq!(out.iter().filter(|l| l.contains("fPeakSlipAngle")).count(), 2);
        assert!(out.iter().any(|l| l.starts_with("TyreDef.04d7e4c2.offroad.fPeakForceCoefficient") && l.contains("= 1.5 ")));
        // without the exe base no definitions are read
        let out = dump(&m, None, &[("Wheels", wheels)]);
        assert!(!out.iter().any(|l| l.contains("TyreDef")));
        // no Wheels part: the definitions are reported absent with it, not read
        let out = dump(&m, Some(base), &[("Chassis", 0x10_0000)]);
        assert!(!out.iter().any(|l| l.starts_with("TyreDef.")));
    }

    #[test]
    fn field_queries_find_the_new_names() {
        let names = |q: &str| find_fields(q).iter().map(|f| (f.part, f.off)).collect::<Vec<_>>();
        assert_eq!(names("lateral"), vec![("TyreDef", 0x00), ("TyreDef", 0x1c)]);
        assert_eq!(names("TyreDef+0x14"), vec![("TyreDef", 0x14)]);
        assert!(names("low-speed traction loss").len() >= 4);
        assert_eq!(names("fLowSpeedTractionLossBias"), vec![("Wheels", 0x114)]);
        assert_eq!(owner_of("TyreDef"), "Wheels");
        assert_eq!(owner_of("TyreInfo"), "Wheels");
        assert_eq!(owner_of("Chassis"), "Chassis");
    }

    #[test]
    fn dump_reports_unreadable_fields() {
        let mut m = Fake(BTreeMap::new());
        m.put(0x10_0000, &[0u8; 0x10]); // Chassis part truncated after +0x10
        let out = dump(&m, None, &[("Chassis", 0x10_0000)]);
        assert!(out.iter().any(|l| l.starts_with("Chassis.fMass +0x8 = 0 ")));
        assert!(out.iter().any(|l| l.starts_with("Chassis.InertiaMultiplier +0x30 = unreadable")));
    }

    #[test]
    fn drive_shares_follow_the_load_split() {
        assert_eq!(drive_shares(-1.0), (0.0, 0.0));
        assert_eq!(drive_shares(0.0), (0.0, 1.0));
        assert_eq!(drive_shares(0.09), (0.0, 1.0));
        assert_eq!(drive_shares(0.4), (0.8, 1.2));
        assert_eq!(drive_shares(0.5), (1.0, 1.0));
        assert_eq!(drive_shares(0.95), (1.0, 0.0));
        assert_eq!(drive_layout(0.0, 1.0), "RWD");
        assert_eq!(drive_layout(1.0, 0.0), "FWD");
        assert_eq!(drive_layout(0.8, 1.2), "AWD");
        assert_eq!(drive_layout(0.0, 0.0), "none");
    }

    /// Banshee-like parts: Drivetrain with 7 ratios, Wheels with the load split, Engine torque.
    fn gearbox_parts(m: &mut Fake, shares: (f32, f32)) -> Vec<(&'static str, u64)> {
        let (dt, gears, wheels, engine) = (0x50_0000u64, 0x60_0000u64, 0x20_0000u64, 0x70_0000u64);
        let mut d = vec![0u8; 0xf8];
        d[0x9c..0xa0].copy_from_slice(&74.35f32.to_le_bytes());
        d[0xa4..0xa8].copy_from_slice(&(-1.0f32).to_le_bytes());
        d[0xb8..0xc0].copy_from_slice(&le64(gears));
        d[0xc0..0xc2].copy_from_slice(&7u16.to_le_bytes());
        d[0xd8..0xdc].copy_from_slice(&(-1.0f32).to_le_bytes());
        m.put(dt, &d);
        let g: Vec<u8> = [-3.06f32, 2.36, 1.44, 1.1, 0.86, 0.69, 0.58].iter().flat_map(|v| v.to_le_bytes()).collect();
        m.put(gears, &g);
        let mut w = vec![0u8; 0x210];
        w[0x64..0x68].copy_from_slice(&shares.0.to_le_bytes());
        w[0x68..0x6c].copy_from_slice(&shares.1.to_le_bytes());
        m.put(wheels, &w);
        let mut e = vec![0u8; 0x50];
        e[0x20..0x24].copy_from_slice(&484.0f32.to_le_bytes());
        m.put(engine, &e);
        vec![("Drivetrain", dt), ("Wheels", wheels), ("Engine", engine)]
    }

    #[test]
    fn gearbox_reads_gears_drive_and_torque() {
        let mut m = Fake(BTreeMap::new());
        let parts = gearbox_parts(&mut m, (0.0, 1.0));
        let g = gearbox(&m, &parts);
        assert_eq!(g.forward_gears(), 6);
        assert_eq!(g.ratios[0], -3.06);
        assert_eq!(g.top_speed, Some(74.35));
        assert_eq!(g.torque, Some(484.0));
        assert_eq!(g.bias_file, Some(0.0));
        let line = gearbox_line(&g);
        assert_eq!(line, "6 gears (+R -3.06) 2.36/1.44/1.1/0.86/0.69/0.58 final -1 | top 74.35 m/s (268 km/h) | limiter off | RWD (front 0 rear 1, file 0) | torque 484 N*m");
    }

    #[test]
    fn gearbox_flags_shares_that_are_not_the_load_split() {
        let mut m = Fake(BTreeMap::new());
        // file bias 0 but shares 0 / 0: the finaliser did not run on this block
        let parts = gearbox_parts(&mut m, (0.0, 0.0));
        assert!(gearbox_line(&gearbox(&m, &parts)).contains("none (front 0 rear 0, file 0, NOT the load split)"));
    }

    #[test]
    fn gearbox_with_missing_parts_and_bad_arrays() {
        let mut m = Fake(BTreeMap::new());
        let parts = gearbox_parts(&mut m, (0.0, 1.0));
        // no parts at all
        let g = gearbox(&m, &[]);
        assert_eq!(g, Gearbox::default());
        assert_eq!(gearbox_line(&g), "gears ? final ? | top ? | limiter ? | drive ? (file ?) | torque ? N*m");
        // ratio array shorter in memory than its count: no partial list
        let dt = parts[0].1;
        let mut d = m.bytes(dt, 0xf8).unwrap();
        d[0xc0..0xc2].copy_from_slice(&9u16.to_le_bytes());
        m.put(dt, &d);
        assert!(gearbox(&m, &parts).ratios.is_empty());
        // a huge count is capped, not trusted
        d[0xc0..0xc2].copy_from_slice(&u16::MAX.to_le_bytes());
        m.put(dt, &d);
        m.put(0x60_0000, &vec![0u8; 4 * 64]);
        assert_eq!(gearbox(&m, &parts).ratios.len(), usize::from(MAX_GEARS));
    }
}
