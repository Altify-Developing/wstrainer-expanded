// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//! Body sizes: per body part scale for the played character and the partner.
//!
//! The hook sits on the entry of the per skeleton update that runs the secondary motion
//! (the same update that calls the node evaluation `jiggle` hooks). Its third argument is the
//! skeleton context: +0xc0 track table, +0xc8 skeleton (bone hash tables, as `jiggle` reads),
//! +0xd8 the posed vector pool, +0xe0 a bone to track index table (u16, bit 15 = no track).
//! A track record (12 bytes at table + 0x20 + 12 * track) holds u16 pool indices for the bone's
//! two other channels and its scale (+4), the skeleton data index (+8, low 6 bits) and the bone
//! inside that data (+0xa, low 11 bits); a pool lane of all ones means "use the bone default"
//! (skeleton data + 0x28, 0x50 bytes per bone, scale at +0x20). The hook multiplies the bone's
//! local scale before the update composes the skeleton, so children follow the scaled bone.
//! Every step checks the data it reads and leaves the bone alone when anything looks wrong.

use crate::lang::tr;
use crate::locate::Game;
use crate::log;
use crate::mem::{ptr_ok, read, read_bytes};
use crate::perf::FastMap as HashMap;
use std::collections::hash_map::Entry;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

const EXPECT: u64 = u64::from_le_bytes([0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]);
const GET_ENTITY_MODEL: u64 = 0x6DEF_2C9A_2589_560C;
const MAX_BONES: u32 = 0x478;
const MARK: u32 = u32::MAX;

pub const PARTS: [&str; 17] = ["Chest", "Stomach", "Buttocks", "Thighs", "Calves", "Upper arms", "Forearms", "Hands", "Feet", "Neck", "Head", "Chest lift", "Side fullness", "Underboob", "Butt lift", "Waist tuck", "Chest shape"];
pub const WHO: [&str; 2] = ["you", "partner"];
/// Size slots: 0 you, 1 the partner, then peds a plugin gave sizes of their own
/// (set_ped_sizes: a multiplayer puppet carrying its player's sliders). A full multiplayer party
/// is 8 players, so 7 puppets: with 6 slots the seventh player with sliders showed at the game's
/// sizes on everyone's screen (the log said every slot was in use).
pub const PLUGIN_SLOTS: usize = 8;
pub const SLOTS: usize = 2 + PLUGIN_SLOTS;

fn who_name(who: usize) -> String {
    WHO.get(who).map_or_else(|| format!("plugin ped {}", who - 2), |w| w.to_string())
}
/// Chest shape: 0 natural (teardrop, more sag, fuller lower pole) ..= 10 round implant (forward
/// projection from lower sizes, full upper pole, little sag); 5 is the profile approved before.
const CSHAPE: usize = 16;
const CSHAPE_DEF: u8 = 5;
pub const STEPS: [f32; 16] = [0.25, 0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0, 7.5, 10.0];
const ONE: u8 = 4;
/// The chest lift slider: stored like a part, index ONE means 0, shown as -2 ..= +5.
const LIFT: usize = 11;
/// Lift is stored as 20 + lift (0 ..= 40), written as two hex digits after the part digits.
const LIFT_ZERO: u8 = 20;
const LIFT_MIN: usize = 0;
const LIFT_MAX: usize = 40;
/// Shape sliders after the lift (-5 ..= +5, stored 3 ..= 13, one hex digit each after the lift's two).
const SIDE: usize = 12;
const UNDER_P: usize = 13;
const BLIFT: usize = 14;
const TUCK: usize = 15;
const SHAPE_ZERO: u8 = 8;
const DEF: [u8; N] = {
    let mut a = [ONE; N];
    a[LIFT] = LIFT_ZERO;
    let mut i = LIFT + 1;
    while i < N {
        a[i] = SHAPE_ZERO;
        i += 1;
    }
    a[CSHAPE] = CSHAPE_DEF;
    a
};

/// Stored range of a slider: (lowest, highest, the "no change" value).
const fn range(part: usize) -> (usize, usize, u8) {
    if part == LIFT {
        (LIFT_MIN, LIFT_MAX, LIFT_ZERO)
    } else if part == CSHAPE {
        (0, 10, CSHAPE_DEF)
    } else if part > LIFT {
        (SHAPE_ZERO as usize - 5, SHAPE_ZERO as usize + 5, SHAPE_ZERO)
    } else {
        (0, STEPS.len() - 1, ONE)
    }
}
/// Per lift step: pitch of the breast bone toward local +x (up) and a small up/forward shift.
const LIFT_DEG: f32 = 1.75;
const LIFT_UP_M: f32 = 0.0015;
const LIFT_OUT_M: f32 = 0.001;
/// Upward shift per unit of chest growth, so the breast grows a little more up than down.
const GROW_UP_M: f32 = 0.004;
const N: usize = PARTS.len();
pub const ACTIONS: usize = 600;
pub const RESET: usize = ACTIONS + 2 * N;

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

/// Bones per part, both sides. In this build only helper bones carry a scale lane in the pose
/// pool (the main SKEL_ bones of thighs, calves, arms, hands, feet, neck and head do not), so
/// each part names leaf helpers found on Lucia's skeleton by hash and by mirroring the bone tree.
/// `main` takes the slider factor; `soft` neighbours take 60% of the change so the mesh blends.
/// `shape` is a per local axis exponent on the factor (x, y, z). For the breast bones local +y
/// points out of the chest (the child helpers sit 7 cm along +y), x runs along the body and z
/// sideways toward the arm, so growth goes mostly forward and least toward the armpit.
/// Only leaves are listed, so no bone's scale is applied twice through a parent.
struct Part {
    main: &'static [u32],
    soft: &'static [u32],
    shape: [f32; 3],
    /// Exponent on the slider for `main` (below 1 caps the bone; neighbours carry the rest).
    gain: f32,
    /// Share of the change the `soft` neighbours take.
    share: f32,
    /// Bone shift in its local axes (metres) per unit of growth, so growth goes one way.
    push: [f32; 3],
    /// Above this the slider gives diminishing growth (keeps high values smooth).
    cap: f32,
    /// Limb direction in skeleton root space for the left side (x mirrored for the right):
    /// the bone's local axis closest to it is the length axis and is never scaled.
    limb: Option<[f32; 3]>,
}

const EVEN: [f32; 3] = [1.0, 1.0, 1.0];
/// Parts that get the spring-damper (the chest has the game's own physics nodes, see jiggle.rs).
const SPRING_PARTS: [usize; 3] = [1, 2, 3];
/// Gravity sag per unit of chest growth (metres along world down, in the bone's parent frame),
/// capped, and the pitch toward gravity in degrees per unit of growth, capped.
const SAG_M: f32 = 0.003;
/// Projection past this much growth (effective factor 1 + PROJ_FROM): forward shift, upper-pole
/// lift and extra forward scale per unit of growth beyond it.
const PROJ_FROM: f32 = 0.8;
const PROJ_OUT_M: f32 = 0.014;
const PROJ_UP_M: f32 = 0.006;
const PROJ_SCALE: f32 = 0.18;
const SAG_MAX_M: f32 = 0.03;
const SAG_DEG: f32 = 1.5;
const SAG_MAX_DEG: f32 = 14.0;
/// Inward yaw of each breast per unit of growth (they splay outward in the rest pose), capped.
const YAW_DEG: f32 = 14.0;
const YAW_MAX_DEG: f32 = 18.0;
/// Past this growth the inward yaw slows to YAW_TAIL_DEG per unit (the tips crossed at 3x+).
const YAW_KNEE: f32 = 0.8;
const YAW_TAIL_DEG: f32 = 5.0;
/// Midline: the inward shift is 2 cm per unit up to IN_KNEE, then only IN_TAIL_M per unit, so the
/// inner surfaces meet instead of passing into each other; above MED_FROM the sideways (medial)
/// scale of the main breast bone is flattened and the bone moves out by half the lost width, so
/// the inner face presses flat against the other breast.
const IN_M: f32 = 0.02;
const IN_KNEE: f32 = 0.6;
const IN_TAIL_M: f32 = 0.0;
const MED_FROM: f32 = 0.4;
const MED_FLAT: f32 = 0.2;
const MED_R_M: f32 = 0.06;

fn chest_in(g: f32) -> f32 {
    if g <= IN_KNEE { IN_M * g } else { IN_M * IN_KNEE + IN_TAIL_M * (g - IN_KNEE) }
}
/// Chest shape blend from the slider value as published (1 + k - 5): -1 natural .. +1 implant.
/// Returns (projection start in growth, projection gain, sag gain, lower-pole scale per growth).
fn chest_shape(v: f32) -> (f32, f32, f32, f32) {
    let c = ((v - 1.0) / 5.0).clamp(-1.0, 1.0);
    if c >= 0.0 { (PROJ_FROM - 0.6 * c, 1.0 + 1.0 * c, 1.0 - 0.9 * c, -0.15 * c) } else { (PROJ_FROM - 0.5 * c, 1.0 + c, 1.0 - 0.6 * c, -0.15 * c) }
}

fn med_flat(g: f32) -> f32 {
    1.0 / (1.0 + MED_FLAT * (g - MED_FROM).max(0.0))
}
/// Each cheek turns outward about the vertical so the inner surfaces part (a cleft).
const BUTT_YAW_DEG: f32 = 8.0;
const BUTT_YAW_MAX_DEG: f32 = 15.0;
const BREAST: [f32; 3] = [0.95, 0.95, 0.9];
/// Butt: down (x) nearly as much as back (y), a little sideways, so it rounds instead of shelving.
const BUTT: [f32; 3] = [0.8, 0.7, 0.85];
/// Outer hip helpers: mostly sideways, for fuller hips and outer cheeks.
const HIP: [f32; 3] = [0.7, 0.6, 1.3];
const HIP_SHARE: f32 = 1.4;
/// Outward shift of the outer hip helpers per unit of growth (a 0.15 test was too wide and
/// pushed skin out at the waistband).
const HIP_OUT_M: f32 = 0.05;
const LOW_HIPS: [u32; 2] = [0x5705_BDD7, 0x948E_8A84];
/// Tuck bones: no scale, a shift in skeleton root space per unit of growth (x outward on the
/// bone's side, y backward, z up), to pull low edges in under clothing hems.
/// 497 / 504: the lower breast child; 81: the low centre bone between the cheeks.
const TUCKS: [(u32, [f32; 3]); 3] = [(0x15B4_A0CF, [-0.004, 0.006, 0.004]), (0x5E8B_E823, [-0.004, 0.006, 0.004]), (0x8F1A_A0F9, [0.0, -0.004, 0.008])];
/// Outer hip helpers of the butt (78 / 84 on Lucia's rig).
/// Outer hip helpers (78 / 84) and upper-thigh helpers (29 / 65): grown mostly sideways.
const OUTER_HIPS: [u32; 4] = [0xDC0A_C9BD, 0xFDC3_79BB, 0x5705_BDD7, 0x948E_8A84];
/// Shift and turn writes (translation / rotation lanes). They persist through the update and the
/// chest turn is visible (a +20 lift test tore the top), but the 15 cm shift on the outer hip
/// helper showed nothing, so the hips are widened by scale instead.
const OFFSETS: bool = true;
/// Shrink per unit of growth for bones under clothing hems (floor 0.6): lower breast 497 / 504,
/// the low centre between the cheeks 81, and the pelvis centre helpers 79 / 80.
const SHRINK: f32 = -0.25;
const SHRINK_MIN: f32 = 0.6;
/// Chest lift without rotation: each step shrinks (positive) or grows (negative) the lower
/// breast bone by this much, so the volume sits higher.
const LIFT_LOWER: f32 = 0.015;
const LOWER_BREAST: [u32; 2] = [0x15B4_A0CF, 0x5E8B_E823];
/// Nipple bones at the breast tip (496 / 503): counter-scaled so the areola stays near its
/// natural size; they inherit the breast's scale, so they get 1 / that, but never below 0.6.
const NIPPLES: [u32; 2] = [0x357C_CAC0, 0xC20A_F69B];
const NIPPLE_MIN: f32 = 0.22;

const fn part(main: &'static [u32], soft: &'static [u32], shape: [f32; 3], gain: f32, share: f32, push: [f32; 3], cap: f32, limb: Option<[f32; 3]>) -> Part {
    Part { main, soft, shape, gain, share, push, cap, limb }
}
const NONE: Part = part(&[], &[], EVEN, 1.0, 0.6, [0.0; 3], 10.0, None);

/// Bone numbers are Lucia's (other leads share the rig). Root space: x left, -y forward, z up.
const BONES: [Part; N] = [
    // breast L (0xb9f605fe, bone 495) / R (0x9588b38e, 502); their sibling helpers 498 / 505
    // inward shift -0.014 (was -0.02 in 27c91ea): at size 7 the inner surfaces pushed through tops at the cleavage
    part(&[0xB9F6_05FE, 0x9588_B38E], &[0xD162_4A07, 0xEC1E_6328, 0x357C_CAC0, 0xC20A_F69B, 0x15B4_A0CF, 0x5E8B_E823, 0x142C_5DE5, 0x7260_A99F, 0xD319_5E21], BREAST, 0.62, 0.6, [GROW_UP_M, 0.004, -0.014], -1.5, None),
    // stomach: bm_stomach (front leaf, 547 on Vicky's rig) grows; the low sides (86 / 90,
    // bm_stomach_l/r_low) and bm_stomach_low follow
    part(&[0xE855_6444], &[0x2E24_BC32, 0x0000_296B, 0x793B_3153, 0x798B_726C], [0.6, 1.0, 0.8], 1.0, 0.5, [0.0; 3], 3.0, None),
    // MH_L_Butt (77) and its mirror 83; soft: RB_L_Hip 36 / 72 and outer hip helpers 78 / 84.
    // Local x points down, y forward, z sideways: the centre moves down and back.
    part(&[0x3082_960E, 0xA6CB_B422], &[0xC261_9D2C, 0x5989_73DE, 0xDC0A_C9BD, 0xFDC3_79BB, 0x5705_BDD7, 0x948E_8A84, 0x8F1A_A0F9, 0x4FE9_3649, 0x3AC8_C682, 0x2419_545A, 0xA686_292D], BUTT, 0.85, 0.55, [0.0, -0.008, 0.035], -0.8, None),
    // thigh twist helpers at mid thigh: L 33, 35 / R 69, 71 (the roll bones at the hip barely skin)
    part(&[0x15D3_296B, 0x84AF_C49B, 0x953F_F967, 0xA716_77D5], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.5, Some([0.03, 0.013, -0.417])),
    // calf muscle helpers behind the shin: L 25, 26 / R 61, 62 (22 / 58 carry the foot: stumps)
    part(&[0x0FDC_B412, 0xDD2D_EB3C, 0xD42F_2067, 0x3713_8050], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.1, Some([0.028, 0.055, -0.41])),
    // upper arm leaf helpers: L 184, 185 / R 409, 410
    part(&[0xAA06_01D5, 0x85B2_D268, 0xCEBA_4B8D, 0xE258_56D8], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.25, Some([0.204, -0.028, -0.178])),
    // forearm leaf helpers: L 168, 169, 170 / R 393, 405, 406
    part(&[0x8D54_EDE4, 0x6282_46ED, 0x5448_2A79, 0x9C87_3418, 0x3AC4_61B5, 0x2ABE_C1AA], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.5, Some([0.155, -0.148, -0.152])),
    // hands: the palm helper under each hand (L 160 / R 385) and the knuckle helpers (scale lanes;
    // the finger bones have none), so the hand fills out; fingers keep their length
    part(&[0x629A_7EC9, 0xA47A_DCB4], &[0xF4CF_7F70, 0x1DE5_B192, 0x3658_05FC, 0x5EFB_1F22, 0xDE35_5450, 0xD58B_344C, 0x0000_8C24, 0x78DD_FCC5, 0x0000_A292, 0xF50F_767A, 0x0000_23A3, 0x0000_2C44, 0xEE75_6706, 0x29D0_EC9C], EVEN, 1.0, 0.9, [0.0; 3], 2.0, None),
    // foot helper carrying the toes: L 12 / R 48 (the whole foot grows)
    part(&[0x41A0_2977, 0x5FCA_6CFF], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.5, None),
    // neck: bm_neck2 (317, two children follow) and bm_neck1 where the rig has it
    part(&[0xC5FC_8EA4, 0xEF92_E1D0], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.5, None),
    // head: bm_head (224) carries the face bones, so the whole head scales
    part(&[0x89EA_2ED6], &[], EVEN, 1.0, 0.6, [0.0; 3], 1.5, None),
    NONE,
    NONE,
    NONE,
    NONE,
    NONE,
    NONE,
];

/// Parts with no bone that can scale in this build: hidden in the menu (none left since the bm_*
/// helpers and the hand helpers resolve).
pub const HIDDEN: [usize; 0] = [];

// ---- face (Body sizes > Face) ------------------------------------------------------------
// See BONES-FACE.md (research notes). The game's face is mostly blend shapes; the skeleton has only a few
// face bones (bm_chin, bm_l/r_cheek, fb_jaw, the teeth, tongue and mouth-bag bones on Lucia, and
// about 50 more not yet named). Each face bone below is used if the ped's skeleton has it: with
// its scale lane when it has one, with its position lane (a shift on top of the animation) when it
// has one. Names that are not on the skeleton are skipped; the log lists what resolved.
pub const NF: usize = 11;
pub const FACE: [&str; NF] = ["Lip fullness", "Upper lip", "Lower lip", "Lip width", "Cheekbones", "Jaw width", "Chin", "Nose width", "Nose length", "Eye size", "Brow height"];
/// Command names: `size face_<key> <k>`, `/face <key> <k>`.
pub const FACE_KEYS: [&str; NF] = ["lips", "lips_upper", "lips_lower", "lips_width", "cheekbones", "jaw", "chin", "nose_width", "nose_length", "eyes", "brows"];
pub const FACE_STEPS: [f32; 13] = [0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.35, 1.5, 1.75, 2.0, 2.5];
const FONE: u8 = 5;
/// Limits per face part (step indices into FACE_STEPS): lips 0.5x to 2.5x, lip width and the
/// bony parts 0.7x to 1.5x, eyes 0.8x to 1.35x, brows 0.5x to 2x.
const FACE_LO: [usize; NF] = [0, 0, 0, 2, 2, 2, 2, 2, 2, 3, 0];
const FACE_HI: [usize; NF] = [12, 12, 12, 9, 9, 9, 9, 9, 9, 8, 11];
/// Menu rows: FACE_BASE + who * NF + part, then the face reset row.
pub const FACE_BASE: usize = 4500;
pub const FACE_RESET: usize = FACE_BASE + 2 * NF;
pub const FACE_END: usize = FACE_RESET + 1;
const FDEF: [u8; NF] = [FONE; NF];

/// One face bone in one face part. Root space: x away from the midline (mirrored per side),
/// -y forward, z up. `scale`: exponents of the factor along root x / y / z (mapped onto the
/// bone's own axes from its rest pose). `shift`: metres per 1.0 of factor change (factor 1.5 =
/// half of it, 0.5 = minus half), applied in the parent's frame on top of the animated position.
struct FaceSpec {
    part: usize,
    name: &'static str,
    scale: [f32; 3],
    shift: [f32; 3],
}

const fn fs(part: usize, name: &'static str, scale: [f32; 3], shift: [f32; 3]) -> FaceSpec {
    FaceSpec { part, name, scale, shift }
}

const LIP_UP: [f32; 3] = [0.0, -0.006, 0.004];
const LIP_DOWN: [f32; 3] = [0.0, -0.006, -0.004];
const LIP_FULL: [f32; 3] = [0.4, 1.0, 1.0];
const NO_SCALE: [f32; 3] = [0.0; 3];
const NO_SHIFT: [f32; 3] = [0.0; 3];

/// Names from SparkIV research, the strings list and the previous game's FB_* rig (unconfirmed ones are
/// skipped when the skeleton lacks them).
const FACE_BONES: [FaceSpec; 50] = [
    // 0 lip fullness: upper and lower lip forward and apart, thicker
    fs(0, "fb_retargeting_c_lipupper", LIP_FULL, LIP_UP),
    fs(0, "fb_retargeting_c_liplower", LIP_FULL, LIP_DOWN),
    fs(0, "fb_upperlip_000", LIP_FULL, LIP_UP),
    fs(0, "fb_lowerlip_000", LIP_FULL, LIP_DOWN),
    fs(0, "fb_upperliproot_000", LIP_FULL, [0.0, -0.004, 0.002]),
    fs(0, "fb_lowerliproot_000", LIP_FULL, [0.0, -0.004, -0.002]),
    // 1 upper lip only
    fs(1, "fb_retargeting_c_lipupper", LIP_FULL, LIP_UP),
    fs(1, "fb_upperlip_000", LIP_FULL, LIP_UP),
    fs(1, "fb_upperliproot_000", LIP_FULL, [0.0, -0.004, 0.002]),
    // 2 lower lip only
    fs(2, "fb_retargeting_c_liplower", LIP_FULL, LIP_DOWN),
    fs(2, "fb_lowerlip_000", LIP_FULL, LIP_DOWN),
    fs(2, "fb_lowerliproot_000", LIP_FULL, [0.0, -0.004, -0.002]),
    // 3 lip width: the corners (and the mouth-bag bones behind them) sideways
    fs(3, "fb_l_lip_corner_000", NO_SCALE, [0.012, 0.0, 0.0]),
    fs(3, "fb_r_lip_corner_000", NO_SCALE, [0.012, 0.0, 0.0]),
    fs(3, "fb_l_mouthbag", NO_SCALE, [0.008, 0.0, 0.0]),
    fs(3, "fb_r_mouthbag", NO_SCALE, [0.008, 0.0, 0.0]),
    fs(3, "fb_retargeting_c_lipupper", [1.0, 0.0, 0.0], NO_SHIFT),
    fs(3, "fb_retargeting_c_liplower", [1.0, 0.0, 0.0], NO_SHIFT),
    // 4 cheekbones: fuller, a little out and up
    fs(4, "bm_l_cheek", [0.8, 1.0, 0.6], [0.004, -0.003, 0.002]),
    fs(4, "bm_r_cheek", [0.8, 1.0, 0.6], [0.004, -0.003, 0.002]),
    fs(4, "fb_retargeting_l_cheek", [0.8, 1.0, 0.6], [0.004, -0.003, 0.002]),
    fs(4, "fb_retargeting_r_cheek", [0.8, 1.0, 0.6], [0.004, -0.003, 0.002]),
    fs(4, "fb_l_cheekbone_000", [0.8, 1.0, 0.6], [0.004, -0.003, 0.002]),
    fs(4, "fb_r_cheekbone_000", [0.8, 1.0, 0.6], [0.004, -0.003, 0.002]),
    // 5 jaw width: the lower cheeks out, the jaw a little wider
    fs(5, "fb_retargeting_l_cheeklower", [0.6, 0.0, 0.0], [0.012, 0.0, 0.0]),
    fs(5, "fb_retargeting_r_cheeklower", [0.6, 0.0, 0.0], [0.012, 0.0, 0.0]),
    fs(5, "fb_jaw", [0.6, 0.0, 0.0], NO_SHIFT),
    fs(5, "facial_c_jaw", [0.6, 0.0, 0.0], NO_SHIFT),
    // 6 chin: bigger, forward and down
    fs(6, "bm_chin", [1.0, 1.0, 1.0], [0.0, -0.008, -0.004]),
    fs(6, "fb_retargeting_c_chin", [1.0, 1.0, 1.0], [0.0, -0.008, -0.004]),
    // 7 nose width
    fs(7, "fb_retargeting_nose", [1.0, 0.0, 0.0], NO_SHIFT),
    fs(7, "fb_nose_000", [1.0, 0.0, 0.0], NO_SHIFT),
    // 8 nose length: longer and further out
    fs(8, "fb_retargeting_nose", [0.0, 1.0, 0.4], [0.0, -0.008, 0.0]),
    fs(8, "fb_nose_000", [0.0, 1.0, 0.4], [0.0, -0.008, 0.0]),
    // 9 eye size: the eyeballs, the lids apart
    fs(9, "facial_l_eyeball", [1.0, 1.0, 1.0], NO_SHIFT),
    fs(9, "facial_r_eyeball", [1.0, 1.0, 1.0], NO_SHIFT),
    fs(9, "fb_l_eyeball", [1.0, 1.0, 1.0], NO_SHIFT),
    fs(9, "fb_r_eyeball", [1.0, 1.0, 1.0], NO_SHIFT),
    fs(9, "facial_l_eyelidupper", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(9, "facial_r_eyelidupper", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(9, "facial_l_eyelidlower", NO_SCALE, [0.0, 0.0, -0.01]),
    fs(9, "facial_r_eyelidlower", NO_SCALE, [0.0, 0.0, -0.01]),
    fs(9, "fb_retargeting_l_eyelid", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(9, "fb_retargeting_r_eyelid", NO_SCALE, [0.0, 0.0, 0.012]),
    // 10 brow height
    fs(10, "fb_retargeting_l_eyebrowinner", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(10, "fb_retargeting_r_eyebrowinner", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(10, "fb_retargeting_l_eyebrowouter", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(10, "fb_retargeting_r_eyebrowouter", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(10, "fb_l_brow_out_000", NO_SCALE, [0.0, 0.0, 0.012]),
    fs(10, "fb_r_brow_out_000", NO_SCALE, [0.0, 0.0, 0.012]),
];

static FFACTOR: [[AtomicU32; NF]; SLOTS] = [const { [const { AtomicU32::new(0x3f80_0000) }; NF] }; SLOTS];
static FSTORE: Mutex<Option<HashMap<u32, [u8; NF]>>> = Mutex::new(None);

/// A resolved face bone: its lanes and, per face part, the exponents on its own axes and the
/// shift in its parent's frame.
struct FaceBone {
    hash: u32,
    name: &'static str,
    uses: Vec<(usize, [f32; 3], [f32; 3])>,
    scale: Option<(u64, [f32; 3])>,
    pos: Option<(u64, [f32; 3])>,
    chain: Vec<(Option<u64>, [f32; 4])>,
    own: [f32; 4],
    rest: [f32; 3],
}

fn face_step_of(who: usize, part: usize) -> usize {
    let m = MODEL[who].load(Ordering::Relaxed);
    let k = FSTORE.lock().unwrap().as_ref().and_then(|s| s.get(&m)).map_or(FDEF[part], |v| v[part]) as usize;
    k.clamp(FACE_LO[part], FACE_HI[part])
}

pub fn face_label(i: usize) -> String {
    let (who, part) = ((i - FACE_BASE) / NF, (i - FACE_BASE) % NF);
    let v = if MODEL[who].load(Ordering::Relaxed) == 0 { "-".to_string() } else { fmt(FACE_STEPS[face_step_of(who, part)]) };
    format!("{} ({}): {v}", tr(FACE[part]), tr(WHO[who]))
}

pub fn face_slider(i: usize) -> (Option<usize>, usize) {
    let (who, part) = ((i - FACE_BASE) / NF, (i - FACE_BASE) % NF);
    (Some(face_step_of(who, part) - FACE_LO[part]), FACE_HI[part] - FACE_LO[part] + 1)
}

fn face_set(g: &Game, who: usize, part: usize, k: impl FnOnce(usize) -> usize) -> bool {
    let m = MODEL[who].load(Ordering::Relaxed);
    if m == 0 {
        return false;
    }
    {
        let mut s = FSTORE.lock().unwrap();
        let e = s.get_or_insert_with(HashMap::default).entry(m).or_insert(FDEF);
        let cur = usize::from(e[part]).clamp(FACE_LO[part], FACE_HI[part]);
        e[part] = k(cur).clamp(FACE_LO[part], FACE_HI[part]) as u8;
        if *e == FDEF {
            s.as_mut().unwrap().remove(&m);
        }
    }
    publish();
    ensure_hook(g);
    true
}

pub fn face_step(g: &Game, i: usize, up: bool) -> String {
    let (who, part) = ((i - FACE_BASE) / NF, (i - FACE_BASE) % NF);
    if !face_set(g, who, part, |k| if up { k + 1 } else { k.saturating_sub(1) }) {
        return if who == 0 { "no player".into() } else { "no partner nearby".into() };
    }
    face_label(i)
}

pub fn face_reset(g: &Game) -> String {
    let mut s = FSTORE.lock().unwrap();
    if let Some(s) = s.as_mut() {
        for m in reset_models(&models_now()) {
            s.remove(&m);
        }
    }
    drop(s);
    publish();
    let _ = g;
    "face back to the game's".into()
}

/// The step nearest a factor, inside the part's limits.
fn face_step_for(part: usize, f: f32) -> usize {
    (FACE_LO[part]..=FACE_HI[part]).min_by(|&a, &b| (FACE_STEPS[a] - f).abs().total_cmp(&(FACE_STEPS[b] - f).abs())).unwrap_or(usize::from(FONE))
}

/// `size face_<key> <factor>` and `/face <key> <factor>` (the player).
pub fn face_cmd(g: &Game, key: &str, k: &str) -> String {
    let key = key.trim_start_matches("face_");
    let Some(part) = FACE_KEYS.iter().position(|&x| x == key).or_else(|| crate::chat::best_match(&FACE_KEYS, key)) else {
        return format!("no face part like {key}: {}", FACE_KEYS.join(", "));
    };
    let Ok(f) = k.trim_end_matches('x').parse::<f32>() else { return "bad factor (e.g. 1.5)".into() };
    let step = face_step_for(part, f);
    if !face_set(g, 0, part, |_| step) {
        return "no player".into();
    }
    format!("{:08x} face {} = {}", MODEL[0].load(Ordering::Relaxed), FACE_KEYS[part], fmt(FACE_STEPS[step]))
}

fn face_to_settings() -> String {
    let s = FSTORE.lock().unwrap();
    let mut v: Vec<String> = s.iter().flatten().map(|(m, k)| format!("{m:08x}:{}", k.iter().map(|x| format!("{x:x}")).collect::<String>())).collect();
    v.sort();
    format!("face_sizes={}\n", v.join(","))
}

fn face_parse(text: &str) -> HashMap<u32, [u8; NF]> {
    text.split(',')
        .filter_map(|e| {
            let (m, k) = e.trim().split_once(':')?;
            let m = u32::from_str_radix(m, 16).ok()?;
            let mut a = FDEF;
            for (p, c) in k.chars().take(NF).enumerate() {
                a[p] = (c.to_digit(16)? as usize).clamp(FACE_LO[p], FACE_HI[p]) as u8;
            }
            (m != 0 && a != FDEF).then_some((m, a))
        })
        .collect()
}

/// Root-space exponents onto the bone's own axes: each local axis takes the exponents of the
/// root axes it lies along (by the rest pose). Without a rest chain (a bone outside skeleton
/// data 0) the exponents are used as they are.
fn face_local_exp(e: [f32; 3], chain: &[(Option<u64>, [f32; 4])], own: [f32; 4]) -> [f32; 3] {
    if chain.is_empty() {
        return e;
    }
    let q = qmul(chain.iter().fold(QI, |acc, c| qmul(acc, c.1)), own);
    std::array::from_fn(|i| {
        let mut ax = [0.0; 3];
        ax[i] = 1.0;
        let l = qrot(q, ax);
        let w: f32 = l.iter().map(|x| x.abs()).sum::<f32>().max(1e-3);
        (0..3).map(|j| l[j].abs() * e[j]).sum::<f32>() / w
    })
}

/// The per-bone scale and parent-frame shift for this frame's face factors.
fn face_amount(b: &FaceBone, f: &[f32; NF]) -> ([f32; 3], [f32; 3]) {
    let mut s = [1.0f32; 3];
    let mut d = [0.0f32; 3];
    for &(p, e, sh) in &b.uses {
        let v = f[p];
        if v == 1.0 {
            continue;
        }
        for i in 0..3 {
            s[i] *= v.powf(e[i]);
            d[i] += sh[i] * (v - 1.0);
        }
    }
    (s.map(|x| x.clamp(0.4, 3.0)), d.map(|x| x.clamp(-0.03, 0.03)))
}


static AT: AtomicU64 = AtomicU64::new(0);
/// The site last hooked (kept after unhook): remove retires its stub page.
static SITE: AtomicU64 = AtomicU64::new(0);
static GATEWAY: AtomicU64 = AtomicU64::new(0);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
static TARGET_HITS: AtomicU64 = AtomicU64::new(0);
/// Hook hits per size slot (the diag line shows the plugin slots').
static SLOT_HITS: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static APPLIED: AtomicU64 = AtomicU64::new(0);
static SAMPLE: AtomicU64 = AtomicU64::new(0);
/// Writes made during the current call, checked after the game's update: (slot, value, kind 0 scale 1 pos 2 rot).
static PROBE: Mutex<Vec<(u64, [u32; 3], u8)>> = Mutex::new(Vec::new());
/// Per kind: writes still in place after the update, and writes the update replaced.
static KEPT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static LOST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// PROBE's length, so the hook can skip locking it when it is empty (nearly always).
static PROBE_LEN: AtomicUsize = AtomicUsize::new(0);

fn note(slot: u64, v: [u32; 3], kind: u8) {
    if let Ok(mut p) = PROBE.try_lock()
        && p.len() < 64
    {
        p.push((slot, v, kind));
        PROBE_LEN.store(p.len(), Ordering::Relaxed);
    }
}

fn check_probe() {
    let v = {
        let mut p = PROBE.lock().unwrap();
        PROBE_LEN.store(0, Ordering::Relaxed);
        std::mem::take(&mut *p)
    };
    for (slot, want, kind) in v {
        let ok = read::<[u32; 3]>(slot) == Some(want);
        if ok { &KEPT[kind as usize] } else { &LOST[kind as usize] }.fetch_add(1, Ordering::Relaxed);
    }
}
static TARGET: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static MODEL: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];
static FACTOR: [[AtomicU32; N]; SLOTS] = [const { [const { AtomicU32::new(0x3f80_0000) }; N] }; SLOTS];
static SEEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static ARGS: Mutex<Option<HashMap<u64, [u64; 3]>>> = Mutex::new(None);
static STORE: Mutex<Option<HashMap<u32, [u8; N]>>> = Mutex::new(None);
static PEDS: Mutex<[(u64, u64); 2]> = Mutex::new([(0, 0); 2]);

struct Bone {
    soft: bool,
    hash: u32,
    /// Lower breast bone: carries the chest lift.
    lower: bool,
    /// Counter-scale against the parent breast (nipples).
    counter: bool,
    /// Rotation lanes (or rest rotation) from the root bone down to the parent, for gravity and motion.
    chain: Vec<(Option<u64>, [f32; 4])>,
    /// The bone's own rotation lane (read only) and rest rotation.
    own: (Option<u64>, [f32; 4]),
    /// Rest position in skeleton root space.
    rest: [f32; 3],
    /// +1 when the bone's local z points away from the midline, -1 when toward it.
    zout: f32,
    /// Spring-damper soft-body motion (parts without game physics nodes).
    spring: bool,
    gain: f32,
    share: f32,
    push: [f32; 3],
    /// Rotation and translation lanes (byte offsets in the pool) and their defaults, if animated.
    rot: Option<(u64, [f32; 4])>,
    pos: Option<(u64, [f32; 3])>,
    shape: [f32; 3],
    /// Byte offset of the scale lane inside the pose pool (pools move per frame).
    slot: u64,
    def: [f32; 3],
}

struct Cache {
    tracks: u64,
    /// Which ped (index into TARGET) this pose pool belongs to.
    who: usize,
    age: u32,
    parts: Vec<Vec<Bone>>,
    face: Vec<FaceBone>,
}

#[derive(Default)]
struct Hook {
    cache: HashMap<u64, Cache>,
    /// Recorded (original, written) lanes per ped (index into TARGET), so one ped's clothes
    /// change undoes only that ped's writes.
    wrote: [HashMap<u64, ([u32; 3], [u32; 3])>; SLOTS],
    springs: HashMap<(usize, u64), Spring>,
    /// Last (original, written) scale and shift per (ped, bone hash, lane kind), whatever the pool
    /// address: a lane that holds exactly what was last written for that bone was copied from a
    /// scaled pose (a new or rebuilt pose pool, as after a clothes change) and is not natural.
    last: HashMap<(usize, u32, u8), Recent>,
}

struct Spring {
    p: [f32; 3],
    v: [f32; 3],
    at: std::time::Instant,
}
/// One per ped (index into TARGET), each behind its own lock. There was one for all: the pose
/// hook takes it with try_lock (a skeleton update must never wait), so when two scaled peds were
/// updated at the same moment on two of the game's threads, one of them found it taken and went
/// through that frame at the game's sizes. Now only two pose blocks of the same ped can meet.
/// No path holds two of these at once (`hook_of` hands out one, and `remove` and `set_ped_sizes`
/// take one at a time), so they cannot deadlock.
static HOOKS: [Mutex<Option<Hook>>; SLOTS] = [const { Mutex::new(None) }; SLOTS];

/// The pose hook's state for ped `who`, if nobody else is at it right now.
fn hook_of(who: usize) -> Option<std::sync::MutexGuard<'static, Option<Hook>>> {
    HOOKS[who].try_lock().ok()
}
/// Per ped (index into TARGET): set once the hook may have written to its pose, cleared when the
/// writes were undone at the game's sizes. Lets the hook skip unscaled peds without a lock.
static DIRTY: [std::sync::atomic::AtomicBool; SLOTS] = [const { std::sync::atomic::AtomicBool::new(true) }; SLOTS];

/// Cap on the extra physics motion from size: sqrt(5x) would be 2.2x, which makes large
/// breasts sag into the thighs when the torso bends (crouching).
const PHYSICS_GAIN_MAX: f32 = 1.4;

/// Physics gain from size for the ped whose matrix is `mat`: sqrt of the chest and butt factors.
pub fn physics_gain(mat: u64) -> [f32; 2] {
    let Some(who) = TARGET.iter().position(|t| mat != 0 && t.load(Ordering::Relaxed) == mat) else { return [1.0; 2] };
    let hm = heavy_motion(MODEL[who].load(Ordering::Relaxed));
    [0, 2].map(|p| {
        let g = knee(f32::from_bits(FACTOR[who][p].load(Ordering::Relaxed)), BONES[p].cap).clamp(STEPS[0], STEPS[STEPS.len() - 1]).sqrt().min(PHYSICS_GAIN_MAX);
        // XXL meshes: only the extra (above 1x) butt motion is scaled down
        if p == 2 && g > 1.0 { 1.0 + (g - 1.0) * hm } else { g }
    })
}

fn step_of(who: usize, part: usize) -> usize {
    let m = MODEL[who].load(Ordering::Relaxed);
    let k = STORE.lock().unwrap().as_ref().and_then(|s| s.get(&m)).map_or(DEF[part], |v| v[part]) as usize;
    let (lo, hi, _) = range(part);
    k.clamp(lo, hi)
}

/// The stored value of a part as published in FACTOR: a size factor, or for the lift 1 + lift.
fn value(part: usize, k: usize) -> f32 {
    let (lo, hi, zero) = range(part);
    if part >= LIFT { 1.0 + (k.clamp(lo, hi) as f32 - f32::from(zero)) } else { STEPS[k % STEPS.len()] }
}

fn fmt(f: f32) -> String {
    format!("{}x", (f * 100.0).round() / 100.0)
}

pub fn label(i: usize) -> String {
    let (who, part) = ((i - ACTIONS) / N, (i - ACTIONS) % N);
    let k = step_of(who, part);
    let v = if MODEL[who].load(Ordering::Relaxed) == 0 {
        "-".to_string()
    } else if part == CSHAPE {
        format!("{k} / 10 ({})", tr(if k < 4 { "natural" } else if k > 6 { "implant" } else { "between" }))
    } else if part >= LIFT {
        format!("{:+}", value(part, k) as i32 - 1)
    } else {
        fmt(STEPS[k])
    };
    format!("{} ({}): {v}", tr(PARTS[part]), tr(WHO[who]))
}

pub fn slider(i: usize) -> (Option<usize>, usize) {
    let (who, part) = ((i - ACTIONS) / N, (i - ACTIONS) % N);
    if part >= LIFT {
        let (lo, hi, _) = range(part);
        return (Some(step_of(who, part) - lo), hi - lo + 1);
    }
    (Some(step_of(who, part)), STEPS.len())
}

pub fn step(g: &Game, i: usize, up: bool) -> String {
    let (who, part) = ((i - ACTIONS) / N, (i - ACTIONS) % N);
    let m = MODEL[who].load(Ordering::Relaxed);
    if m == 0 {
        return if who == 0 { "no player".into() } else { "no partner nearby".into() };
    }
    {
        let mut s = STORE.lock().unwrap();
        let e = s.get_or_insert_with(HashMap::default).entry(m).or_insert(DEF);
        let (lo, hi, _) = range(part);
        let k = usize::from(e[part]).clamp(lo, hi);
        e[part] = if up { (k + 1).min(hi) } else { k.saturating_sub(1).max(lo) } as u8;
        if *e == DEF {
            s.as_mut().unwrap().remove(&m);
        }
    }
    publish();
    ensure_hook(g);
    label(i)
}

/// The models the two reset rows clear: yours and the partner's. MODEL also holds the models of
/// plugin peds (multiplayer puppets, slots 2 and up), whose sizes are not in the store: the
/// reset rows walked every slot, so with a puppet of a character you had saved sizes for (the
/// other lead while you play the first, say) Reset deleted those saved sizes too.
fn reset_models(models: &[u32; SLOTS]) -> [u32; 2] {
    [models[0], models[1]]
}

fn models_now() -> [u32; SLOTS] {
    std::array::from_fn(|w| MODEL[w].load(Ordering::Relaxed))
}

pub fn reset(g: &Game) -> String {
    let mut s = STORE.lock().unwrap();
    if let Some(s) = s.as_mut() {
        for m in reset_models(&models_now()) {
            s.remove(&m);
        }
    }
    drop(s);
    publish();
    let _ = g;
    "body sizes back to the game's".into()
}

pub fn reset_all() {
    *STORE.lock().unwrap() = None;
    *FSTORE.lock().unwrap() = None;
    publish();
}

fn publish() {
    let s = STORE.lock().unwrap();
    for who in 0..2 {
        let m = MODEL[who].load(Ordering::Relaxed);
        let v = s.as_ref().and_then(|s| s.get(&m)).copied().unwrap_or(DEF);
        for (p, k) in v.iter().enumerate() {
            FACTOR[who][p].store(value(p, usize::from(*k)).to_bits(), Ordering::SeqCst);
        }
    }
    drop(s);
    let s = FSTORE.lock().unwrap();
    for who in 0..2 {
        let m = MODEL[who].load(Ordering::Relaxed);
        let v = s.as_ref().and_then(|s| s.get(&m)).copied().unwrap_or(FDEF);
        for (p, k) in v.iter().enumerate() {
            FFACTOR[who][p].store(FACE_STEPS[usize::from(*k).clamp(FACE_LO[p], FACE_HI[p])].to_bits(), Ordering::SeqCst);
        }
    }
}

fn any_scaled() -> bool {
    FACTOR.iter().flatten().chain(FFACTOR.iter().flatten()).any(|f| f.load(Ordering::Relaxed) != 1.0f32.to_bits())
}

pub fn to_settings() -> String {
    let s = STORE.lock().unwrap();
    let mut v: Vec<String> = s.iter().flatten().map(|(m, k)| format!("{m:08x}:{}{:02x}{}", k.iter().take(LIFT).map(|x| format!("{x:x}")).collect::<String>(), k[LIFT], k[LIFT + 1..].iter().map(|x| format!("{x:x}")).collect::<String>())).collect();
    v.sort();
    drop(s);
    format!("body_sizes={}\n{}", v.join(","), face_to_settings())
}

fn parse(text: &str) -> HashMap<u32, [u8; N]> {
    text.split(',')
        .filter_map(|e| {
            let (m, k) = e.trim().split_once(':')?;
            let m = u32::from_str_radix(m, 16).ok()?;
            let d: Vec<u8> = k.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
            let mut a = DEF;
            for (p, x) in d.iter().take(LIFT).enumerate() {
                a[p] = (*x).min(STEPS.len() as u8 - 1);
            }
            // lift: two digits (current format) or one digit centred on 4 (older format)
            a[LIFT] = match d.len() {
                n if n >= LIFT + 2 => d[LIFT] * 16 + d[LIFT + 1],
                n if n == LIFT + 1 => (LIFT_ZERO + d[LIFT]).saturating_sub(ONE),
                _ => LIFT_ZERO,
            }
            .min(LIFT_MAX as u8);
            for p in LIFT + 1..N {
                if let Some(&x) = d.get(p + 1) {
                    let (lo, hi, _) = range(p);
                    a[p] = x.clamp(lo as u8, hi as u8);
                }
            }
            (m != 0 && a != DEF).then_some((m, a))
        })
        .collect()
}

pub fn from_settings(g: &Game, get: &dyn Fn(&str) -> Option<String>) {
    let m = parse(&get("body_sizes").unwrap_or_default());
    let fm = face_parse(&get("face_sizes").unwrap_or_default());
    let any = !m.is_empty() || !fm.is_empty();
    *STORE.lock().unwrap() = Some(m);
    *FSTORE.lock().unwrap() = Some(fm);
    publish();
    if any {
        tick_now(g);
    }
}

/// Worker tick: who is played, who is the partner, which skeleton context belongs to each.
pub fn tick(g: &Game) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut l = LAST.lock().unwrap();
        if l.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(500)) {
            return;
        }
        *l = Some(std::time::Instant::now());
    }
    tick_now(g);
}

fn tick_now(g: &Game) {
    flush_pending();
    let has_store = STORE.lock().unwrap().as_ref().is_some_and(|s| !s.is_empty()) || FSTORE.lock().unwrap().as_ref().is_some_and(|s| !s.is_empty());
    let Ok(me) = crate::game::player_ped(g) else {
        clear_targets();
        return;
    };
    let mut peds = *PEDS.lock().unwrap();
    // the model can change on the same ped (Play as swaps the body in place): read it every tick
    let m0 = model_of(g, me).unwrap_or(0);
    if peds[0].0 != me || MODEL[0].load(Ordering::Relaxed) != m0 {
        peds[0] = (me, 0);
        MODEL[0].store(m0, Ordering::Relaxed);
    }
    static PARTNER_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    // the lock only around the timestamp: the scan below waits for the script thread
    let look = {
        let mut t = PARTNER_AT.lock().unwrap();
        // the partner matters for scaling only when sizes are stored; otherwise only the menu's
        // partner rows read it: look every 3 s then, every 15 s when nothing is stored and the menu is shut
        let every = std::time::Duration::from_secs(if has_store || crate::menu::is_open() { 3 } else { 15 });
        let due = t.is_none_or(|t| t.elapsed() > every) || (peds[1].0 != 0 && !alive(peds[1].0));
        if due {
            *t = Some(std::time::Instant::now());
        }
        due
    };
    if look {
        let p = partner(g, me, MODEL[0].load(Ordering::Relaxed));
        if p.map(|p| p.0) != Some(peds[1].0) {
            peds[1] = (p.map_or(0, |p| p.0), 0);
            MODEL[1].store(p.map_or(0, |p| p.1), Ordering::Relaxed);
        }
    }
    // the body type only shapes scaled bodies: no script-thread round trip while nothing is stored
    if has_store {
        refresh_sex(g, &peds);
    }
    publish();
    if has_store && any_scaled() {
        ensure_hook(g);
    }
    // the diag line and the worn-items report are dev only: in a release build the line was
    // formatted every 5 s (and the outfit report read) only for log::line to drop it
    let dev = crate::log::dev();
    let seen = if dev { SEEN.lock().unwrap().clone() } else { Vec::new() };
    static DIAG: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let diag = dev && {
        let mut d = DIAG.lock().unwrap();
        let due = d.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5));
        if due {
            *d = Some(std::time::Instant::now());
        }
        due
    };
    if diag {
        let f: Vec<Vec<f32>> = (0..2).map(|w| FACTOR[w].iter().map(|x| f32::from_bits(x.load(Ordering::Relaxed))).collect()).collect();
        log!(
            "body sizes: diag kept/lost scale {}/{} pos {}/{} rot {}/{} hooked={} calls={} target_hits={} scale_writes={} last_x={}->{} distinct_ctx_last_500ms={} peds=[{:#x},{:#x}] models=[{:08x},{:08x}] targets=[{:#x},{:#x}] factors_you={:?} factors_partner={:?} natural_you={:?} mat_pad_nan={}",
            KEPT[0].load(Ordering::Relaxed),
            LOST[0].load(Ordering::Relaxed),
            KEPT[1].load(Ordering::Relaxed),
            LOST[1].load(Ordering::Relaxed),
            KEPT[2].load(Ordering::Relaxed),
            LOST[2].load(Ordering::Relaxed),
            AT.load(Ordering::Relaxed) != 0,
            CALLS.load(Ordering::Relaxed),
            TARGET_HITS.load(Ordering::Relaxed),
            APPLIED.load(Ordering::Relaxed),
            f32::from_bits(SAMPLE.load(Ordering::Relaxed) as u32),
            f32::from_bits((SAMPLE.load(Ordering::Relaxed) >> 32) as u32),
            seen.len(),
            peds[0].0,
            peds[1].0,
            MODEL[0].load(Ordering::Relaxed),
            MODEL[1].load(Ordering::Relaxed),
            TARGET[0].load(Ordering::Relaxed),
            TARGET[1].load(Ordering::Relaxed),
            f[0],
            f[1],
            [0, 2].map(|p| (f32::from_bits(NATURAL[0][p].load(Ordering::Relaxed)), natural_share(0, p))),
            MAT_PAD.load(Ordering::Relaxed)
        );
        // the plugin peds with sizes of their own: target, hook hits, chest / arms / hands / head factors
        let slots: Vec<String> = (2..SLOTS)
            .filter(|&w| TARGET[w].load(Ordering::Relaxed) != 0)
            .map(|w| format!("{}:{:#x} hits {} f {:?}", w - 2, TARGET[w].load(Ordering::Relaxed), SLOT_HITS[w].load(Ordering::Relaxed), [0, 5, 7, 10].map(|p| f32::from_bits(FACTOR[w][p].load(Ordering::Relaxed)))))
            .collect();
        if !slots.is_empty() {
            log!("body sizes: plugin slots {}", slots.join(" | "));
        }
    }
    if diag {
        static LAST_DETAIL: Mutex<String> = Mutex::new(String::new());
        let r = crate::outfit::detail_report(g);
        let mut l = LAST_DETAIL.lock().unwrap();
        if *l != r {
            log!("body sizes: worn on player: {r}");
            *l = r;
        }
    }
    for who in 0..2 {
        let (ped, ctx) = peds[who];
        // the worn-items read only for a ped that has sizes (it was read for both peds every 500 ms)
        let scaled = ped != 0 && FACTOR[who].iter().chain(&FFACTOR[who]).any(|f| f.load(Ordering::Relaxed) != 1.0f32.to_bits());
        let want = scaled && crate::outfit::worn_count(g, ped) > 0;
        if !want {
            TARGET[who].store(if ped != 0 { ped + 0x40 } else { 0 }, Ordering::SeqCst);
            continue;
        }
        // The pose block's entity matrix pointer (+0x10) is the ped's matrix at ped + 0x40.
        let _ = (ctx, &seen);
        peds[who].1 = ped + 0x40;
        TARGET[who].store(ped + 0x40, Ordering::SeqCst);
    }
    *PEDS.lock().unwrap() = peds;
    SEEN.lock().unwrap().clear();
}

/// Dev command channel (dev builds only): each line of devcmd.txt beside the log runs once, then
/// the file is cleared. handling chain | handling dump | handling diff/verify (read-only) | handling preset (validated fields only) | size <part> <k> | undress | restore | heading <deg> | playas <key hex> <name> | mark <text>
pub fn devcmd(g: &Game) {
    let Some(path) = crate::log::beside("devcmd.txt") else { return };
    // move the file aside first, so lines written while these run land in a new devcmd.txt
    // instead of being cut by a read-then-truncate
    if std::fs::metadata(&path).map_or(true, |m| m.len() == 0) {
        return;
    }
    let work = path.with_extension("processing");
    if std::fs::rename(&path, &work).is_err() {
        return;
    }
    let text = std::fs::read_to_string(&work).unwrap_or_default();
    let _ = std::fs::remove_file(&work);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let out = crate::chat::dev(g, line); // the shared dispatch: racers, event, rob, combat, then run_line
        let (line, out) = crate::chat::loggable(line, &out);
        log!("devcmd: {line} -> {out}");
    }
}

/// One command line, as the file channel and the chat box run it.
pub(crate) fn run_line(g: &Game, line: &str) -> String {
    let w: Vec<&str> = line.split_whitespace().collect();
    match w.as_slice() {
        ["size", p, k] | ["face", p, k] if w[0] == "face" || p.starts_with("face_") => face_cmd(g, p, k),
        ["face", ..] => format!("usage: face <part> <factor>; parts: {}", FACE_KEYS.join(", ")),
        ["size", p, k] => match (p.parse::<usize>(), k.parse::<u8>()) {
            (Ok(p), Ok(k)) if p < N => {
                let m = MODEL[0].load(Ordering::Relaxed);
                // before the player is known the sizes went to model 0, which nobody has
                if m == 0 {
                    return "no player".into();
                }
                let mut st = STORE.lock().unwrap();
                let e = st.get_or_insert_with(HashMap::default).entry(m).or_insert(DEF);
                // the answer names the step that was stored, not the one typed (`size 0 200`
                // stored the top step and answered with step 200 wrapped round the table)
                let k = size_step(p, k);
                e[p] = k;
                drop(st);
                publish();
                ensure_hook(g);
                format!("{m:08x} part {p} = {}", value(p, usize::from(k)))
            }
            _ => "bad size".into(),
        },
        ["undress"] => crate::outfit::toggle(g),
        ["restore"] => crate::outfit::restore_all(g),
        // a mistyped number used to turn the player to 0 degrees / set the clock to noon
        ["heading", d] => {
            let Some(d) = d.parse::<f32>().ok().filter(|d| d.is_finite()) else { return "heading <degrees>".into() };
            match crate::game::current_player_ped(g) {
                Ok(me) => format!("{:?}", crate::scriptthread::entity_cmd(g.base, me, 0xBA3B_9AE4_30D4_63F9, &[u64::from(d.to_bits())])),
                Err(e) => e,
            }
        }
        ["playas", k, name] => match u64::from_str_radix(k, 16) {
            Ok(k) => crate::swap::play_as(g, k, name),
            Err(_) => "bad key".into(),
        },
        ["press", b, ms] => {
            let mask = match *b {
                "a" => 0x4,
                "b" => 0x8,
                "x" => 0x10,
                "y" => 0x20,
                "menu" => 0x1,
                "view" => 0x2,
                "up" => 0x40,
                "down" => 0x80,
                "left" => 0x100,
                "right" => 0x200,
                _ => 0,
            };
            format!("{}", crate::larp::press(mask, ms.parse().unwrap_or(150)))
        }
        ["cam", "off"] => dev_cam(g, None),
        ["cam", a, d, z, pitch] => dev_cam(g, Some([a.parse().unwrap_or(0.0), d.parse().unwrap_or(2.0), z.parse().unwrap_or(0.3), pitch.parse().unwrap_or(0.0)])),
        ["camrot"] => {
            let r = crate::scriptthread::call(|| crate::scriptthread::native(0xA7D6_A859_FDAD_2D4A, &[2]).map(|r| crate::scriptthread::to_v3(&r))).flatten();
            let c = crate::scriptthread::call(|| crate::scriptthread::native(0xF467_A691_A6AC_DFDF, &[]).map(|r| crate::scriptthread::to_v3(&r))).flatten();
            let me = crate::game::current_player_ped(g).ok();
            format!("rot {r:?} coord {c:?} ped {:?} heading {:?}", me.and_then(crate::game::world_position), me.and_then(|m| crate::scriptthread::entity_cmd(g.base, m, 0x91D0_AAF8_3DCF_226A, &[])))
        }
        ["toggle", i] => i.parse::<usize>().map_or("bad".into(), |i| format!("{} {}", crate::toggles::NAMES.get(i).unwrap_or(&"?"), crate::toggles::toggle(i))),
        ["level", k, n] => match (k.parse::<usize>(), n.parse::<u32>()) {
            (Ok(k), Ok(n)) if k < 2 => {
                crate::toggles::set_level(k, n);
                crate::toggles::level_label(k)
            }
            _ => "bad".into(),
        },
        ["tp", x, y, z] => match (crate::game::current_player_ped(g), x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>()) {
            (Ok(me), Ok(x), Ok(y), Ok(z)) => format!("{}", crate::spawn::teleport(g, me, [x, y, z])),
            _ => "bad".into(),
        },
        ["hour", h] => match hour_arg(h) {
            Some(h) => {
                crate::player::set_time(g, h);
                "set".into()
            }
            None => "hour <0-23>".into(),
        },
        ["back"] => crate::swap::back_to_me(),
        ["lead"] => crate::swap::switch_lead(),
        ["skin", rest @ ..] => skin(g, rest),
        // raw: nat <hash hex> [f1.0 | i3 | hname]...: a native on the player ped, for probing
        ["nat", h, rest @ ..] => match (crate::game::current_player_ped(g), u64::from_str_radix(h.trim_start_matches("0x"), 16)) {
            (Ok(me), Ok(h)) => {
                let a: Vec<u64> = rest.iter().map(|x| arg(x)).collect();
                format!("{:x?}", crate::scriptthread::entity_cmd(g.base, me, h, &a))
            }
            _ => "bad".into(),
        },
        // pnat <hash> [args]: a native on every plugin ped, on the ped thread (plugin.rs)
        ["pnat", rest @ ..] => crate::plugin::probe(rest),
        ["plugaim", rest @ ..] => crate::plugin::aim_cmd(rest),
        ["bones", which] => dump_bones(which),
        ["probe"] => {
            PROBE_ONCE.store(true, Ordering::Relaxed);
            "next update logs every bone".into()
        }
        ["act", f, rest @ ..] if crate::dances::is_family(f) => crate::dances::cmd(g, f, rest, rest.last() == Some(&"all")).unwrap_or_default(),
        ["act", n] => crate::actions::run_by_name(g, n, false),
        ["act", n, "all"] => crate::actions::run_by_name(g, n, true),
        ["scene", rest @ ..] => crate::scene::run_by_name(g, rest),
        ["scenespot", rest @ ..] => crate::scenespot::devcmd(g, rest),
        ["move", rest @ ..] => crate::moves::devcmd(g, rest),
        ["pose", rest @ ..] => crate::moves::pose_cmd(g, rest),
        ["group", rest @ ..] => crate::moves::group_cmd(g, rest),
        ["height", rest @ ..] => crate::height::devcmd(g, rest),
        ["handling", rest @ ..] => crate::handling_vi::devcmd(g, rest),
        ["vehicle", "mods", rest @ ..] => crate::vehmods::devcmd(g, rest),
        ["weapon", rest @ ..] => crate::weaponmods::devcmd(rest),
        ["pedtest", rest @ ..] => crate::pedtest::devcmd(g, rest),
        ["stress", rest @ ..] => crate::stress::devcmd(g, rest),
        ["menu", rest @ ..] => crate::menu::devcmd(g, rest),
        ["frontend", rest @ ..] => crate::frontend::devcmd(g, rest),
        ["tpv" | "tpwpv" | "sky" | "skyv" | "tpnear" | "map" | "waypoint", ..] => crate::tpx::run_line(g, &w),
        ["mark", ..] => String::new(),
        _ => "unknown".into(),
    }
}

/// `hour <h>`: a whole hour 0 to 23, else nothing.
fn hour_arg(h: &str) -> Option<i32> {
    h.parse::<i32>().ok().filter(|h| (0..24).contains(h))
}

/// The stored step `size <part> <k>` gives: `k` held inside the part's range.
fn size_step(part: usize, k: u8) -> u8 {
    let (lo, hi, _) = range(part);
    k.clamp(lo as u8, hi as u8)
}

/// Track table and skeleton of each target's last update (heap objects that outlive the call).
static LAST_CTX: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static LAST_SKEL: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];

/// Dev: every data-0 bone of the player's skeleton (index, hash, parent, whether its scale lane
/// is usable, default scale), or only the subtree under `which` (a bone name or hash), written to
/// bones-<which>.txt beside the log.
fn dump_bones(which: &str) -> String {
    let (tracks, s) = (LAST_CTX[0].load(Ordering::Relaxed), LAST_SKEL[0].load(Ordering::Relaxed));
    if !ptr_ok(tracks) || !ptr_ok(s) {
        return "no player skeleton yet (set a size first)".into();
    }
    let Some(sd) = read::<u64>(s + 0x18).filter(|&p| ptr_ok(p)) else { return "no data 0".into() };
    let (Some(n), Some(size), Some(tab), Some(defs)) = (read::<u16>(sd + 0x6c), read::<u32>(sd + 0x18), read::<u64>(sd + 0x20), read::<u64>(sd + 0x28)) else { return "bad data".into() };
    let mut hash = vec![0u32; usize::from(n)];
    for i in 0..u64::from(size.min(0x1_0000)) {
        if let Some([h, v]) = read::<[u32; 2]>(tab + 8 * i)
            && h != u32::MAX
            && (v as usize) < hash.len()
        {
            hash[v as usize] = h;
        }
    }
    let rec = |b: u32| read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(b)).unwrap_or([0xffff; 6]);
    let mut uses: HashMap<u16, u32> = HashMap::default();
    for b in 0..u32::from(n) {
        *uses.entry(rec(b)[2] & 0x7fff).or_insert(0) += 1;
    }
    let root = if which == "all" { None } else { u32::from_str_radix(which.trim_start_matches("0x"), 16).ok().filter(|_| which.starts_with("0x")).or(Some(joaat(which))) };
    let top = root.and_then(|h| hash.iter().position(|&x| x == h)).map(|i| i as u32);
    if root.is_some() && top.is_none() {
        return format!("{which} not on this skeleton");
    }
    let mut out = String::new();
    for b in 0..u32::from(n) {
        let mut a = b;
        let mut depth = 0;
        let mut under = top.is_none();
        for _ in 0..64 {
            if Some(a) == top {
                under = true;
                break;
            }
            let p = u32::from(rec(a)[3] & 0x7ff);
            if p == 0x7ff || p >= u32::from(n) {
                break;
            }
            a = p;
            depth += 1;
        }
        if !under {
            continue;
        }
        let w = rec(b);
        let lane = w[2] & 0x7fff;
        let ok = w[2] & 0x8000 == 0 && uses.get(&lane) == Some(&1);
        let d = read::<[f32; 3]>(defs + 0x50 * u64::from(b) + 0x20).unwrap_or([f32::NAN; 3]);
        let t = read::<[f32; 3]>(defs + 0x50 * u64::from(b) + 0x10).unwrap_or([f32::NAN; 3]);
        out += &format!("{b}	{:08x}	parent {}	depth {depth}	scale_lane {}	def {d:?}	rest_t {t:?}
", hash[b as usize], w[3] & 0x7ff, if ok { "yes" } else { "no" });
    }
    let Some(path) = crate::log::beside(&format!("bones-{which}.txt")) else { return "no path".into() };
    let lines = out.lines().count();
    let _ = std::fs::write(&path, out);
    format!("{lines} bones to bones-{which}.txt")
}

fn arg(x: &str) -> u64 {
    match x.split_at(1) {
        ("f", v) => u64::from(v.parse::<f32>().unwrap_or(0.0).to_bits()),
        ("h", v) => u64::from(joaat(v)),
        ("i", v) => v.parse::<i64>().unwrap_or(0) as u64,
        _ => x.parse::<i64>().unwrap_or(0) as u64,
    }
}

/// Skin menu rows (Character & body > Skin): wet, oily / sunscreen, sweat, dirt, mud, sand, clear,
/// and whether nearby people (10 m) get it too.
pub const SKIN: [usize; 8] = [640, 641, 642, 643, 644, 645, 646, 647];
static SKIN_NEAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SKIN_ROWS: [(&str, &str); 7] = [("Wet", "wet 1"), ("Oily / sunscreen", "oil 1"), ("Sweat", "sweat 0.5"), ("Dirt", "dirt 1"), ("Mud", "preset 1"), ("Sand", "preset 2"), ("Clear skin", "clear")];

pub fn skin_label(i: usize) -> String {
    match SKIN.iter().position(|&x| x == i) {
        Some(7) => format!("{}: {}", tr("Also nearby people"), tr(if SKIN_NEAR.load(Ordering::Relaxed) { "on" } else { "off" })),
        Some(k) => tr(SKIN_ROWS[k].0).into(),
        None => String::new(),
    }
}

pub fn skin_help(i: usize) -> &'static str {
    if i == SKIN[7] { "People within 10 m get the same skin state as you" } else { "Applies this skin state to you (it fades the game's way)" }
}

pub fn skin_run(g: &Game, i: usize) -> String {
    let Some(k) = SKIN.iter().position(|&x| x == i) else { return String::new() };
    if k == 7 {
        SKIN_NEAR.fetch_xor(true, Ordering::Relaxed);
        return skin_label(i);
    }
    let w: Vec<&str> = SKIN_ROWS[k].1.split(' ').collect();
    let Ok(me) = crate::game::player_ped(g) else { return "no player".into() };
    let mut out = skin_on(g, me, &w);
    if SKIN_NEAR.load(Ordering::Relaxed)
        && let Some(p) = crate::game::world_position(me)
    {
        let near = crate::people::peds_near(g, me, p, 10.0);
        // a loop, not map().count(): counting an iterator is allowed to skip the closure
        let mut n = 0;
        for &e in near.iter().filter(|&&e| e != me) {
            skin_on(g, e, &w);
            n += 1;
        }
        out = format!("{out} (+{n} nearby)");
    }
    out
}

/// Skin and surface states (dev command and the Skin menu): wet, sweat (the oily sheen; the game
/// has no sunscreen native), dirt, dirt preset (mud / sand looks), a damage pack, clear.
pub fn skin(g: &Game, w: &[&str]) -> String {
    let Ok(me) = crate::game::player_ped(g) else { return "no player".into() };
    skin_on(g, me, w)
}

pub(crate) fn skin_on(g: &Game, me: u64, w: &[&str]) -> String {
    let f = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
    let c = |h: u64, a: &[u64]| crate::scriptthread::entity_cmd(g.base, me, h, a).is_some();
    let b = |x: f32| u64::from(x.to_bits());
    let ok = match w.first().copied().unwrap_or("") {
        "wet" => {
            let v = f(1);
            c(0x8F17_5D34_0630_0A44, &[b(v)]) & c(0x2DA8_E55F_BB34_9BB8, &[b(2.0 * v)]) & c(0x1012_8FD6_A87E_E4A5, &[b(v)]) & c(0xF035_1518_3149_9B64, &[b(v)])
        }
        "sweat" | "oil" => c(0xA69C_82E0_D84F_BFA0, &[b(100.0 * f(1))]),
        "dirt" => c(0x93CA_7214_A2F6_FBF2, &[b(f(1))]) & c(0xE872_23F8_BC3B_8547, &[0, (f(1) * 100.0) as u64]),
        "preset" => c(0x895D_CFB4_6986_74C9, &[f(1) as u64]),
        "damage" => c(0x7734_F6C0_B920_6E78, &[u64::from(joaat(w.get(1).unwrap_or(&""))), b(0.0), b(1.0)]),
        "clear" => c(0x255B_C181_638D_F889, &[]) & c(0xEBD9_4156_96AC_CF5C, &[]) & c(0x597B_AD5A_9A7A_26AA, &[]) & c(0x5A5B_A7E8_701D_D98A, &[]) & c(0x93CA_7214_A2F6_FBF2, &[b(0.0)]),
        _ => return "skin wet|sweat|oil|dirt <0..1> | preset <n> | damage <pack> | clear".into(),
    };
    let r = |h: u64| crate::scriptthread::entity_cmd(g.base, me, h, &[]).map_or(f32::NAN, |r| f32::from_bits(r[0] as u32));
    format!("{} ok={ok} wet={} sweat={} dirt={}", w.join(" "), r(0x4C68_AA23_7855_126A), r(0x3EBF_ABE9_D5A7_677E), r(0xE9FD_50E9_639E_69CC))
}

/// Dev: a scripted camera around the player: angle from her facing (0 = in front, 90 = her
/// left side, 180 = behind), distance, height above her origin and pitch; None turns it off.
fn dev_cam(g: &Game, v: Option<[f32; 4]>) -> String {
    use crate::scriptthread::{native, v3};
    static CAM: AtomicU64 = AtomicU64::new(0);
    let Ok(me) = crate::game::current_player_ped(g) else { return "no player".into() };
    let Some(p) = crate::game::world_position(me) else { return "no position".into() };
    // facing from the ped's matrix (forward row at + 0x50): heading = atan2(-fx, fy)
    let h = read::<[f32; 2]>(me + 0x50).map_or(0.0, |f| (-f[0]).atan2(f[1]).to_degrees());
    crate::scriptthread::call(move || {
        let mut cam = CAM.load(Ordering::Relaxed);
        let Some([a, d, z, pitch]) = v else {
            if cam != 0 {
                native(0x1B6B_D1B0_CCD7_EE98, &[0, 0, 0, 1, 0, 0]);
                native(0x2802_AEBA_B198_1F49, &[cam, 0]);
                CAM.store(0, Ordering::Relaxed);
            }
            return "camera off".to_string();
        };
        if cam == 0 {
            cam = native(0x15B9_93B9_A832_0786, &[0x0192_86A9, 0]).map_or(0, |r| r[0] & 0xffff_ffff);
            if cam == 0 || cam == 0xffff_ffff {
                return "no camera".into();
            }
            CAM.store(cam, Ordering::Relaxed);
        }
        let dir = (h + a).to_radians();
        let at = [p[0] - dir.sin() * d, p[1] + dir.cos() * d, p[2] + z];
        let c = v3(at);
        native(0x611B_6219_0611_82BE, &[cam, c[0], c[1], 0]);
        // camera rotation is in radians
        let r = v3([pitch.to_radians(), 0.0, (h + a + 180.0).to_radians()]);
        native(0xF528_78E6_9C20_597E, &[cam, r[0], r[1], 2, 0]);
        native(0x9EC7_FF37_78D6_A435, &[cam, 1]);
        native(0x1B6B_D1B0_CCD7_EE98, &[1, 0, 0, 1, 0, 0]);
        format!("camera {cam:#x} at {at:?} heading {h}")
    })
    .unwrap_or_else(|| "script thread busy".into())
}

fn clear_targets() {
    for t in &TARGET {
        t.store(0, Ordering::SeqCst);
    }
}

fn alive(ped: u64) -> bool {
    read::<u8>(ped + 0x30) == Some(3)
}

/// The key sizes are saved under: the name hash at model info + 0x68, which a model swap does
/// not change (the swap makes + 0x60 and GET_ENTITY_MODEL report the swapped-in character).
pub(crate) fn model_of(g: &Game, ped: u64) -> Option<u32> {
    if let Some(k) = read::<u64>(ped + 0x20).filter(|&mi| ptr_ok(mi)).and_then(|mi| read::<u32>(mi + 0x68)).filter(|&k| k != 0 && k != u32::MAX) {
        return Some(k);
    }
    crate::scriptthread::entity_cmd(g.base, ped, GET_ENTITY_MODEL, &[]).map(|r| r[0] as u32).filter(|&m| m != 0)
}

/// The other lead within 60 m: the partner.
fn partner(g: &Game, me: u64, my_model: u32) -> Option<(u64, u32)> {
    let p = crate::game::world_position(me)?;
    let near = crate::people::peds_near(g, me, p, 60.0);
    let base = g.base;
    // bounded like height.rs's partner scan: a stalled script thread costs the worker 250 ms, not 5 s
    crate::scriptthread::call_for(std::time::Duration::from_millis(250), move || {
        near.into_iter().find_map(|e| {
            // handle_of gives [0, 0] for a ped freed since the scan (streamed out, deleted)
            let h = crate::scriptthread::handle_of(base, e);
            if h[0] == 0 {
                return None;
            }
            let m = crate::scriptthread::native(GET_ENTITY_MODEL, &h)?[0] as u32;
            (crate::character::LEADS.contains(&m) && e != me).then_some(e)
        })
    })
    .flatten()
    .map(|e| (e, model_of(g, e).unwrap_or(my_model ^ 1)))
}

/// The skeleton context that belongs to the ped. Tried in order: the ped points at the context
/// (or inside it) directly or one pointer deep; the hook's other arguments, the context, or
/// anything the context points at (two levels) point into the ped object (a skeleton keeps a
/// pointer to its entity's matrix).
fn find_ctx(ped: u64, seen: &[u64]) -> Option<u64> {
    if seen.is_empty() || !ptr_ok(ped) {
        return None;
    }
    let ok = |c: u64| why_not(c).is_none();
    let words = |b: &[u8]| b.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>();
    let near = |v: u64| seen.iter().copied().find(|&c| v >= c && v < c + 0x200 && why_not(c).is_none());
    let in_ped = |v: u64| v >= ped && v < ped + 0x2000;
    let top = words(&read_bytes(ped, 0x2000).or_else(|| read_bytes(ped, 0x1000))?);
    if let Some(c) = top.iter().find_map(|&v| near(v)) {
        if ok(c) {
            log!("body sizes: link: ped holds the skeleton context");
            return Some(c);
        }
    }
    for &p in top.iter().filter(|&&p| ptr_ok(p) && p != ped) {
        if let Some(b) = read_bytes(p, 0x400)
            && let Some(c) = words(&b).iter().find_map(|&v| near(v))
        {
            if ok(c) {
                log!("body sizes: link: ped -> {p:#x} -> skeleton context");
                return Some(c);
            }
        }
    }
    let args = ARGS.lock().unwrap().clone().unwrap_or_default();
    for &c in seen {
        if let Some(a) = args.get(&c)
            && let Some(k) = a.iter().position(|&v| in_ped(v))
        {
            if ok(c) {
                log!("body sizes: link: hook argument {} points into the ped", [1, 2, 4][k]);
                return Some(c);
            }
        }
        let Some(b) = read_bytes(c, 0x200) else { continue };
        let first = words(&b);
        if first.iter().any(|&v| in_ped(v)) {
            if ok(c) {
                log!("body sizes: link: skeleton context points into the ped");
                return Some(c);
            }
        }
        let mut level: Vec<u64> = first.into_iter().chain(args.get(&c).copied().unwrap_or_default()).filter(|&v| ptr_ok(v)).collect();
        for depth in 1..=2 {
            let mut next = Vec::new();
            for &p in level.iter().take(96) {
                let Some(b) = read_bytes(p, 0x100) else { continue };
                let w = words(&b);
                if w.iter().any(|&v| in_ped(v)) {
                    if ok(c) {
                        log!("body sizes: link: skeleton context reaches the ped {depth} pointer(s) deep");
                        return Some(c);
                    }
                }
                next.extend(w.into_iter().filter(|&v| ptr_ok(v)));
            }
            level = next;
        }
    }
    static NOTED: AtomicU64 = AtomicU64::new(0);
    if NOTED.swap(ped, Ordering::Relaxed) != ped {
        for &c in seen.iter().take(16) {
            log!("body sizes: unlinked context {c:#x} ({}) args {:x?} c0..e8 {:x?}", why_not(c).unwrap_or("looks fine"), args.get(&c), read::<[u64; 6]>(c + 0xc0));
        }
    }
    None
}

/// For moves.rs: install the skeleton hook even when no body part is scaled.
pub fn ensure_pose_hook(g: &Game) {
    ensure_hook(g);
}

pub fn hooked() -> bool {
    AT.load(Ordering::SeqCst) != 0
}

fn ensure_hook(g: &Game) {
    if AT.load(Ordering::SeqCst) != 0 || crate::toggles::dev_off(crate::toggles::DEV_JIGGLE) {
        return;
    }
    let site = g.base + g.build.offsets.skel_update;
    let ok = crate::vmhook::patch_with(
        site,
        EXPECT,
        |t, back| {
            GATEWAY.store(t + 16, Ordering::SeqCst);
            stub(detour as extern "system" fn(u64, u64, f32, u64, u64) -> u64 as usize as u64, back)
        },
        3,
    );
    if ok {
        AT.store(site, Ordering::SeqCst);
        SITE.store(site, Ordering::SeqCst);
        log!("body sizes: hooked");
    } else {
        log!("body sizes: not hooked");
    }
}

fn stub(detour: u64, back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend(detour.to_le_bytes());
    c.extend([0xff, 0xe0, 0xcc, 0xcc, 0xcc, 0xcc]);
    c.extend(EXPECT.to_le_bytes());
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(back.to_le_bytes());
    c
}

pub fn remove() {
    clear_targets();
    let site = AT.swap(0, Ordering::SeqCst);
    if site != 0 {
        unsafe { crate::vmhook::store_code(site, EXPECT) };
        log!("body sizes: unhooked");
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    while IN_FLIGHT.load(Ordering::SeqCst) != 0 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    crate::vmhook::retire(SITE.load(Ordering::SeqCst));
    // Scale lanes are refilled every frame, but shift and turn lanes persist: write every
    // recorded original back so a reload or unload does not leave (and later compound) offsets.
    // (a lock poisoned by a panic in the hook must not abort the game on unload)
    for slot in &HOOKS {
        let taken = slot.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(mut h) = taken {
            h.wrote.iter_mut().for_each(restore_all);
        }
    }
}

/// Hooked on the skeleton update proper (RVA 0x429d220): arg 3 is a float (xmm2), arg 5 is the
/// pose block (skeleton context + 0xc0), already filled in by the caller.
extern "system" fn detour(a: u64, b: u64, t: f32, d: u64, pose: u64) -> u64 {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    CALLS.fetch_add(1, Ordering::Relaxed);
    let t0 = std::time::Instant::now();
    crate::guard("body sizes", || if ptr_ok(pose) { before(pose - 0xc0, [a, b, d]) });
    let ours = t0.elapsed();
    let original: extern "system" fn(u64, u64, f32, u64, u64) -> u64 = unsafe { std::mem::transmute(GATEWAY.load(Ordering::SeqCst) as usize) };
    let r = original(a, b, t, d, pose);
    let t1 = std::time::Instant::now();
    // both checks skip without a lock when nothing is pending (every skeleton update runs them)
    if PROBE_LEN.load(Ordering::Relaxed) != 0 {
        crate::guard("body sizes probe", check_probe);
    }
    crate::guard("pedtest probe", || probe_after(pose.wrapping_sub(0xc0)));
    let after = t1.elapsed();
    crate::perf::POSE_OURS.add((ours + after).as_nanos() as u64);
    crate::perf::POSE_HOOK.add(t0.elapsed().as_nanos() as u64);
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    r
}

fn before(ctx: u64, args: [u64; 3]) {
    if !ptr_ok(ctx) {
        return;
    }
    // ARGS and SEEN only feed the dev diagnostics (link search, the diag line): in a release
    // build they were a hash insert and a linear search of up to 1024 entries, under two locks
    // shared by every thread that updates skeletons, on every update of every ped
    if crate::log::dev() {
        if let Ok(mut m) = ARGS.try_lock() {
            let m = m.get_or_insert_with(HashMap::default);
            if m.len() > 2048 {
                m.clear();
            }
            m.insert(ctx, args);
        }
        if let Ok(mut s) = SEEN.try_lock()
            && s.len() < 1024
            && !s.contains(&ctx)
        {
            s.push(ctx);
        }
    }
    let Some(mat) = read::<u64>(ctx + 0xd0).filter(|&m| m != 0) else { return };
    // moves.rs: workout moves and poses on any ped's skeleton
    crate::moves::on_pose(ctx, mat);
    crate::height::on_pose(ctx, mat);
    let pt = PT_MAT.load(Ordering::Relaxed);
    if pt != 0 && probe_match(mat, pt) {
        probe_ped(ctx);
    }
    let Some(who) = TARGET.iter().position(|t| t.load(Ordering::Relaxed) == mat) else { return };
    // Early out: this ped has no size set and nothing of ours is left in its pose (the target is
    // kept at the game's sizes so a Reset can undo earlier writes; once undone there is nothing
    // to do, and the hook lock, the factor maths and the restore walk are skipped).
    let unscaled = FACTOR[who].iter().chain(&FFACTOR[who]).all(|f| f.load(Ordering::Relaxed) == 1.0f32.to_bits());
    if unscaled && !DIRTY[who].load(Ordering::Relaxed) {
        return;
    }
    if let (Some(t), Some(k)) = (read::<u64>(ctx + 0xc0), read::<u64>(ctx + 0xc8)) {
        LAST_CTX[who].store(t, Ordering::Relaxed);
        LAST_SKEL[who].store(k, Ordering::Relaxed);
    }
    TARGET_HITS.fetch_add(1, Ordering::Relaxed);
    SLOT_HITS[who].fetch_add(1, Ordering::Relaxed);
    let f: [f32; N] = std::array::from_fn(|p| {
        let v = f32::from_bits(FACTOR[who][p].load(Ordering::Relaxed));
        if p >= LIFT { v } else { natural_cap(who, p, knee(1.0 + (v - 1.0) * natural_share(who, p), BONES[p].cap)) }
    });
    let ff: [f32; NF] = std::array::from_fn(|p| f32::from_bits(FFACTOR[who][p].load(Ordering::Relaxed)));
    let Some(mut h) = hook_of(who) else { return };
    let h = h.get_or_insert_with(Hook::default);
    if outfit_due(mat.wrapping_sub(0x40)) {
        // this ped's clothes changed: the kit set (and with it the pose pool and the natural sizes
        // read from it) may be new. Undo this ped's writes, forget its bone maps and measured
        // sizes, start over. The other ped keeps its cache.
        forget_ped(h, who);
        for n in &NATURAL[who] {
            n.store(f32::NAN.to_bits(), Ordering::Relaxed);
        }
        later(format!("body sizes: {} clothes changed, bone cache and natural sizes reset", who_name(who)));
    }
    if f.iter().all(|&x| x == 1.0) && ff.iter().all(|&x| x == 1.0) {
        // back to the game's sizes (Reset): undo shifts and turns too, which lift() skips at 1x
        back_to_game(h, who);
        return;
    }
    DIRTY[who].store(true, Ordering::Relaxed);
    let Some(key) = read::<[u64; 4]>(ctx + 0xc0) else { return };
    // Cache per pose pool (a ped can have more than one pose block per frame).
    let tracks = key[0] ^ key[1].rotate_left(16);
    let slot_key = tracks;
    let pool = key[3];
    if !ptr_ok(pool) {
        return;
    }
    let stale = h.cache.get(&slot_key).is_none_or(|c| c.tracks != tracks || c.age > 600);
    if stale {
        if h.cache.len() > 16 {
            h.cache.clear();
        }
        match build(ctx) {
            Some(c) => {
                let found: Vec<usize> = c.parts.iter().map(Vec::len).collect();
                if h.cache.get(&slot_key).is_none_or(|o| o.tracks != tracks) {
                    later(format!("body sizes: {} bones per part {found:?} skeleton {:#x} tracks {:#x}", who_name(who), key[1], key[0]));
                    let fl: Vec<String> = c.face.iter().map(|b| format!("{} {:08x} {}{}", b.name, b.hash, if b.scale.is_some() { "scale" } else { "-" }, if b.pos.is_some() { "+pos" } else { "" })).collect();
                    let per: Vec<usize> = (0..NF).map(|p| c.face.iter().filter(|b| b.uses.iter().any(|u| u.0 == p)).count()).collect();
                    later(format!("body sizes: {} face bones per part {per:?}: {}", who_name(who), if fl.is_empty() { "none".into() } else { fl.join(", ") }));
                }
                h.cache.insert(slot_key, Cache { tracks, who, ..c });
            }
            None => {
                if h.cache.remove(&slot_key).is_some() || TARGET_HITS.load(Ordering::Relaxed) < 4 {
                    later(format!("body sizes: {} skeleton {ctx:#x} rejected: {}", who_name(who), why_not(ctx).unwrap_or("bone map read failed")));
                }
                h.cache.remove(&slot_key);
                return;
            }
        }
    }
    let mat = read::<[f32; 16]>(read::<u64>(ctx + 0xd0).unwrap_or(0)).and_then(entity_matrix);
    let Hook { cache, wrote, springs, last } = h;
    let wrote = &mut wrote[who];
    if springs.len() > 64 {
        springs.clear();
    }
    let Some(c) = cache.get_mut(&slot_key) else { return };
    let probing = PROBE_ONCE.load(Ordering::Relaxed);
    // breast shaping (projection, medial flattening, lower pole, lift, sag, inward push) is for
    // female bodies only; a male chest gets the plain size scale
    let fem = female_now(who);
    for p in [0usize, 2] {
        // chest: the main breast bones; butt: the outer hip helpers (the cheek lanes stay at the
        // default on every body, the hip helpers carry the body's heaviness)
        let v: Vec<f32> = c.parts[p].iter().filter(|b| if p == 0 { !b.soft } else { BUTT_GAUGE.contains(&b.hash) }).filter_map(|b| natural_scale(pool + b.slot, b.def, wrote, last.get(&(who, b.hash, 0)).copied())).collect();
        if !v.is_empty() {
            let m = v.iter().sum::<f32>() / v.len() as f32;
            let old = f32::from_bits(NATURAL[who][p].load(Ordering::Relaxed));
            // smoothed (the pose breathes); a new body settles within about a second; NaN after a
            // clothes change takes the first reading as is
            let n = if !old.is_finite() || (old - m).abs() > 0.3 { m } else { old + (m - old) * 0.05 };
            NATURAL[who][p].store(n.to_bits(), Ordering::Relaxed);
        }
    }
    c.age += 1;
    let cd = chest_damp(who);
    let chest = ChestNow { g: (f[0] - 1.0).max(0.0), shape: f[CSHAPE], cd, steps: f[LIFT] - 1.0, low: lower_extra(&f, cd) };
    let hem_up = if fem { hem_lift(chest) } else { 0.0 };
    for (p, bones) in c.parts.iter().enumerate() {
        for bone in bones {
            let slot = pool + bone.slot;
            if slot % 16 == 0 {
                if wrote.len() > 4096 {
                    restore_all(wrote);
                }
                let mut a = axes(f[p], bone);
                if p == 0 && fem && !bone.soft {
                    // projection, medial flattening and the hem hold trade (see hem_trade)
                    a = main_axes(a, chest, bone.gain, bone.shape[0], true);
                }
                if p == 0 && fem && bone.lower {
                    // natural shape: fuller lower pole (teardrop); implant: less below, round
                    let lp = chest_shape(f[CSHAPE]).3;
                    // on large natural chests a fuller lower pole is what hangs below a top's hem
                    let lp = if lp > 0.0 { lp * chest_damp(who) } else { lp };
                    a = a.map(|x| x * (1.0 + lp * (f[0] - 1.0).max(0.0)).clamp(0.7, 1.4));
                    // hem hold: past the 1.5x size the underside grows forward, not down
                    if let Some((up, fwd)) = body_axes(bone) {
                        let (v, w) = hem_low(chest.g, bone.share);
                        a[up] *= v;
                        a[fwd] *= w;
                    }
                }
                let iso = ISO.load(Ordering::Relaxed);
                a = a.map(|x| x * shape_mod(bone.hash, &f));
                let iso2 = ISO2.load(Ordering::Relaxed);
                if iso != 0 && ISO_BONES[iso].1.contains(&bone.hash) || iso2 != 0 && ISO_BUTT[iso2].1.contains(&bone.hash) {
                    a = [0.5; 3];
                }
                if p == 0 && fem && bone.lower && !OFFSETS {
                    let l = (1.0 - LIFT_LOWER * (f[LIFT] - 1.0)).clamp(0.6, 1.4);
                    a = a.map(|x| x * l);
                }
                if probing {
                    later(format!("body sizes: probe part {p} bone {:08x} lane {:#x} want {a:?} natural {:?} rest {:?} soft {}", bone.hash, bone.slot, natural_scale(slot, bone.def, wrote, last.get(&(who, bone.hash, 0)).copied()), bone.rest, bone.soft));
                }
                apply(slot, bone.def, a, wrote, last.entry((who, bone.hash, 0)));
            }
            if OFFSETS && (fem || p != 0) && (!bone.soft || bone.push != [0.0; 3]) && (f[p] != 1.0 || p == 0 && f[LIFT] != 1.0) {
                let steps = if p == 0 && !bone.soft { f[LIFT] - 1.0 } else { 0.0 };
                let (mut d, r) = if bone.soft { ([0.0; 3], QI) } else { mat.map_or(([0.0; 3], QI), |m| natural(pool, bone, p, f[p], steps, f[CSHAPE], chest_damp(who), heavy_motion(MODEL[who].load(Ordering::Relaxed)), &m, springs.entry((who, bone.slot)).or_insert_with(|| Spring { p: [f32::NAN; 3], v: [0.0; 3], at: std::time::Instant::now() }))) };
                if p == 0 && !bone.soft {
                    // hem hold: carry the breast up from the fold (not pose dependent, so it
                    // also applies when the entity matrix could not be read)
                    d[0] += hem_up;
                }
                lift(pool, bone, p, f[p], steps, d, r, wrote, last.entry((who, bone.hash, 1)));
            }
        }
    }
    // face: scale where the bone has a scale lane, a shift on top of the animated position
    // where it has a position lane (the face animation drives these every frame)
    for b in &c.face {
        let (s, d) = face_amount(b, &ff);
        if let Some((lane, def)) = b.scale {
            apply(pool + lane, def, s, wrote, last.entry((who, b.hash, 0)));
        }
        if let Some(pos) = b.pos {
            shift_pos(pool, pos, d, wrote, last.entry((who, b.hash, 1)));
        }
    }
    if probing {
        PROBE_ONCE.store(false, Ordering::Relaxed);
    }
}

static PROBE_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// ---- pedtest probe ----------------------------------------------------------------------
// One ped's skeleton, checked by the next update that poses it: the same context checks and bone
// map the body-size code uses, and one scale write (1.1x on one main bone) that is read back
// after the game's update and then put back. Nothing else is written.

/// What the body-size code would find on a ped. `write`: "kept" (the update did not overwrite
/// the write), "lost", "refused" (the lane changed under the write), "no bone", or "pending".
#[derive(Clone, Debug, Default)]
pub struct PedProbe {
    pub why_not: Option<&'static str>,
    /// Per part (PARTS order): main bones found, soft neighbours found.
    pub bones: Vec<(usize, usize)>,
    pub write: &'static str,
    /// The game's own scale on the chest and butt gauge bones (NaN when none).
    pub natural: [f32; 2],
}

static PT_MAT: AtomicU64 = AtomicU64::new(0);
static PT_OUT: Mutex<Option<PedProbe>> = Mutex::new(None);
/// The probe write waiting for its update to finish: (context, slot, original, written).
static PT_WRITE: Mutex<Option<(u64, u64, [u32; 3], [u32; 3])>> = Mutex::new(None);

/// Starts a probe of the ped at entity address `ent` (installs the skeleton hook if needed).
/// Returns false when the hook is off (dev toggle) or could not be installed.
pub fn probe_start(g: &Game, ent: u64) -> bool {
    *PT_OUT.lock().unwrap() = None;
    *PT_WRITE.lock().unwrap() = None;
    PT_NEAR.store(f32::INFINITY.to_bits(), Ordering::SeqCst);
    PT_BY.store(0, Ordering::SeqCst);
    PT_MAT.store(if ent != 0 { ent + 0x40 } else { 0 }, Ordering::SeqCst);
    ensure_hook(g);
    hooked()
}

/// Closest other skeleton (m) seen while probing; 1 = matched by address, 2 = by matrix.
static PT_NEAR: AtomicU32 = AtomicU32::new(0x7f80_0000);
static PT_BY: AtomicU32 = AtomicU32::new(0);

/// Same 4x4 entity matrix within `tol` per element (translation included).
fn same_matrix(a: &[f32; 16], b: &[f32; 16], tol: f32) -> bool {
    a.iter().chain(b).all(|x| x.is_finite()) && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// The floats of the entity matrix that hold the transform: x, y, z of the three axis rows and
/// of the position row. The fourth float of each row is padding the game does not keep as a
/// number, and it can hold a NaN bit pattern (after a teleport, for one).
const MAT_LANES: [usize; 12] = [0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14];

/// Pose updates whose entity matrix had a non-finite padding float (counted, used anyway).
static MAT_PAD: AtomicU64 = AtomicU64::new(0);

/// The entity matrix as the pose hook uses it, or None when the transform itself is not finite.
/// The padding floats are set to 0 0 0 1. They used to count: a NaN in any of them turned off the
/// whole natural shaping of the frame (gravity sag, the inward and cheek turns, the springs and the
/// forward projection past 2x) while the plain scale went on, so every body grew without the
/// shape that keeps it off the arms and out of the clothes, for as long as the padding stayed NaN.
fn entity_matrix(mut m: [f32; 16]) -> Option<[f32; 16]> {
    if !MAT_LANES.iter().all(|&i| m[i].is_finite()) {
        return None;
    }
    if [3, 7, 11, 15].iter().any(|&i| !m[i].is_finite()) {
        MAT_PAD.fetch_add(1, Ordering::Relaxed);
    }
    m[3] = 0.0;
    m[7] = 0.0;
    m[11] = 0.0;
    m[15] = 1.0;
    Some(m)
}

/// The pose block belongs to the probed ped: its matrix pointer is the ped's (ent + 0x40), or
/// it points at a copy of that matrix (NPC pose blocks do not always point into the entity;
/// the player's does). Records the closest miss for the timeout message.
fn probe_match(mat: u64, pt: u64) -> bool {
    if mat == pt {
        PT_BY.store(1, Ordering::Relaxed);
        return true;
    }
    let (Some(a), Some(b)) = (read::<[f32; 16]>(mat), read::<[f32; 16]>(pt)) else { return false };
    if same_matrix(&a, &b, 1e-3) {
        PT_BY.store(2, Ordering::Relaxed);
        return true;
    }
    let d = ((a[12] - b[12]).powi(2) + (a[13] - b[13]).powi(2) + (a[14] - b[14]).powi(2)).sqrt();
    if d.is_finite() && d < f32::from_bits(PT_NEAR.load(Ordering::Relaxed)) {
        PT_NEAR.store(d.to_bits(), Ordering::Relaxed);
    }
    false
}

/// Why the probe has no result yet, for the pedtest timeout message.
pub fn probe_miss() -> String {
    if PT_OUT.lock().unwrap().as_ref().is_some_and(|p| p.write == "pending") {
        return "skeleton seen, scale write never checked (update did not finish)".into();
    }
    let d = f32::from_bits(PT_NEAR.load(Ordering::Relaxed));
    if d.is_finite() { format!("no skeleton update seen for this person (closest other skeleton {d:.2} m)") } else { "no skeleton update seen for this person (no other skeleton updated)".into() }
}

/// How the probed ped's skeleton was found: "address", "matrix" or "-".
pub fn probe_by() -> &'static str {
    match PT_BY.load(Ordering::Relaxed) {
        1 => "address",
        2 => "matrix",
        _ => "-",
    }
}

/// The finished probe, once its scale write has been checked.
pub fn probe_result() -> Option<PedProbe> {
    PT_OUT.lock().unwrap().clone().filter(|p| p.write != "pending")
}

/// Ends the probe (a pending write is put back by the next update of that context or dropped).
pub fn probe_clear() {
    PT_MAT.store(0, Ordering::SeqCst);
    if let Some((_, slot, orig, new)) = PT_WRITE.lock().unwrap().take()
        && read::<[u32; 3]>(slot) == Some(new)
    {
        let _ = put(slot, new, orig);
    }
}

fn probe_ped(ctx: u64) {
    let Ok(mut out) = PT_OUT.try_lock() else { return };
    if out.is_some() {
        return;
    }
    let mut p = PedProbe { why_not: why_not(ctx), write: "no bone", natural: [f32::NAN; 2], ..Default::default() };
    let pool = read::<u64>(ctx + 0xd8).filter(|&v| ptr_ok(v));
    if p.why_not.is_none()
        && let Some(pool) = pool
    {
        match build(ctx) {
            Some(c) => {
                p.bones = c.parts.iter().map(|v| (v.iter().filter(|b| !b.soft).count(), v.iter().filter(|b| b.soft).count())).collect();
                let none = HashMap::default();
                for (i, part) in [0usize, 2].into_iter().enumerate() {
                    let v: Vec<f32> = c.parts[part].iter().filter(|b| if part == 0 { !b.soft } else { BUTT_GAUGE.contains(&b.hash) }).filter_map(|b| natural_scale(pool + b.slot, b.def, &none, None)).collect();
                    if !v.is_empty() {
                        p.natural[i] = v.iter().sum::<f32>() / v.len() as f32;
                    }
                }
                // chest, then butt, then head: the first main bone with a 16-byte aligned lane
                let bone = [0usize, 2, 10].iter().flat_map(|&k| c.parts[k].iter()).find(|b| !b.soft && (pool + b.slot) % 16 == 0);
                if let Some(b) = bone {
                    let slot = pool + b.slot;
                    p.write = "refused";
                    if let Some(cur) = read::<[u32; 3]>(slot)
                        && let Some(new) = scaled(cur, b.def, [1.1; 3])
                        && let Ok(mut w) = PT_WRITE.try_lock()
                        && put(slot, cur, new)
                    {
                        *w = Some((ctx, slot, cur, new));
                        p.write = "pending";
                    }
                }
            }
            None => p.why_not = Some("bone map read failed"),
        }
    }
    *out = Some(p);
}

fn probe_after(ctx: u64) {
    // skip the lock entirely when nothing is pending (every skeleton update runs this)
    if PT_MAT.load(Ordering::Relaxed) == 0 {
        return;
    }
    // lock, not try_lock: a parallel update holding it for a moment must not leave the write
    // "pending" for good (the pose block may never be updated again)
    let mut w = PT_WRITE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((c, slot, orig, new)) = *w else { return };
    if c != ctx {
        return;
    }
    *w = None;
    drop(w);
    let kept = read::<[u32; 3]>(slot) == Some(new);
    if kept {
        let _ = put(slot, new, orig);
    }
    if let Some(p) = PT_OUT.lock().unwrap().as_mut() {
        p.write = if kept { "kept" } else { "lost" };
    }
}

/// Bone shift for directional growth (part `push`), and for the chest the lift: pitch the breast bone up about its local z
/// (local +y points out of the chest, +x up) and shift it slightly up and forward.
fn lift(pool: u64, bone: &Bone, part: usize, size: f32, steps: f32, extra: [f32; 3], turn: [f32; 4], wrote: &mut HashMap<u64, ([u32; 3], [u32; 3])>, seen: Entry<'_, (usize, u32, u8), Recent>) {
    let grow = (size.clamp(STEPS[0], STEPS[STEPS.len() - 1]) - 1.0).max(0.0);
    let side = if part == 0 && !bone.soft {
        // inward (sign of push z) capped near the midline, minus the medial flattening's move out
        let sz = (1.0 + grow).powf(bone.gain * bone.shape[2]);
        let out = 0.5 * MED_R_M * sz * (1.0 - med_flat(grow));
        bone.push[2].signum() * (chest_in(grow) - out)
    } else {
        bone.push[2] * grow
    };
    let d = [bone.push[0] * grow + LIFT_UP_M * steps + extra[0], bone.push[1] * grow + LIFT_OUT_M * steps.max(0.0) + extra[1], side + extra[2]];
    if let Some(pos) = bone.pos {
        shift_pos(pool, pos, d, wrote, seen);
    }
    if let Some((lane, def)) = bone.rot {
        let slot = pool + lane;
        let Some(cur) = read::<[u32; 4]>(slot) else { return };
        let key = slot | 1;
        let cur3 = [cur[0], cur[1], cur[2]];
        let orig3 = match wrote.get(&key) {
            Some(&(o, w)) if w == cur3 => o,
            _ => cur3,
        };
        let orig = if orig3 == cur3 { cur } else { [orig3[0], orig3[1], orig3[2], cur[3]] };
        let mut q: [f32; 4] = std::array::from_fn(|i| if orig[i] == MARK { def[i] } else { f32::from_bits(orig[i]) });
        if q.iter().any(|x| !x.is_finite()) {
            return;
        }
        if steps == 0.0 && turn == QI {
            if wrote.get(&key).is_some_and(|&(_, w)| w == cur3) {
                let _ = put(slot, cur3, orig3);
            }
            wrote.remove(&key);
            return;
        }
        let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !(0.9..1.1).contains(&n) {
            return;
        }
        q = q.map(|x| x / n);
        // post-multiply by a rotation of -angle about local z: turns +y toward +x (up)
        let a = -(LIFT_DEG * steps).to_radians() / 2.0;
        let (sz, cz) = (a.sin(), a.cos());
        let r = qmul(qmul(q, [0.0, 0.0, sz, cz]), turn);
        let new4 = r.map(f32::to_bits);
        let new3 = [new4[0], new4[1], new4[2]];
        // the w lane is written first-hand: only when x, y, z went through
        if put(slot, cur3, new3) {
            note(slot, new3, 2);
            let at = unsafe { &*((slot + 12) as *const AtomicU32) };
            let _ = at.compare_exchange(cur[3], new4[3], Ordering::SeqCst, Ordering::SeqCst);
            wrote.insert(key, (orig3, new3));
        }
    }
}

/// Position lane = its natural (animated) value + `d`; `d` zero puts the natural value back.
fn shift_pos(pool: u64, (lane, def): (u64, [f32; 3]), d: [f32; 3], wrote: &mut HashMap<u64, ([u32; 3], [u32; 3])>, mut seen: Entry<'_, (usize, u32, u8), Recent>) {
    let slot = pool + lane;
    let Some(cur) = read::<[u32; 3]>(slot) else { return };
    let orig = orig_of(cur, wrote.get(&slot).copied(), &seen_now(&mut seen));
    let base: [f32; 3] = std::array::from_fn(|i| if orig[i] == MARK { def[i] } else { f32::from_bits(orig[i]) });
    if d == [0.0; 3] {
        if wrote.get(&slot).is_some_and(|&(_, w)| w == cur) {
            let _ = put(slot, cur, orig);
        }
        wrote.remove(&slot);
    } else if base.iter().all(|x| x.is_finite() && x.abs() < 2.0) {
        let new: [u32; 3] = std::array::from_fn(|i| (base[i] + d[i]).to_bits());
        if put(slot, cur, new) {
            note(slot, new, 1);
            wrote.insert(slot, (orig, new));
            remember(seen, orig, new);
        }
    }
}

const QI: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn qrot(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let r = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), conj(q));
    [r[0], r[1], r[2]]
}

fn unit(q: [f32; 4]) -> Option<[f32; 4]> {
    let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    (n.is_finite() && (0.9..1.1).contains(&n)).then(|| q.map(|x| x / n))
}

/// The animated rotation in a lane, or the rest rotation when the lane says "default".
fn rot_now(pool: u64, (lane, def): (Option<u64>, [f32; 4])) -> [f32; 4] {
    lane.and_then(|l| read::<[u32; 4]>(pool + l))
        .and_then(|r| unit(std::array::from_fn(|i| if r[i] == MARK { def[i] } else { f32::from_bits(r[i]) })))
        .unwrap_or(def)
}

/// Gravity sag (chest) and spring-damper motion (butt, thighs) for this frame: a shift in the
/// bone's parent frame and a turn in its own frame, both from the animated pose, so they follow
/// the body whether standing or bending.
fn natural(pool: u64, bone: &Bone, part: usize, size: f32, lift: f32, shape: f32, cd: f32, hm: f32, m: &[f32; 16], sp: &mut Spring) -> ([f32; 3], [f32; 4]) {
    let (from, pg, sg, _) = chest_shape(shape);
    if bone.chain.is_empty() {
        return ([0.0; 3], QI);
    }
    let size = size.clamp(STEPS[0], STEPS[STEPS.len() - 1]);
    let grow = (size - 1.0).max(0.0);
    let qp = bone.chain.iter().fold(QI, |acc, &c| qmul(acc, rot_now(pool, c)));
    let to_parent = |e: [f32; 3]| qrot(conj(qp), e);
    let mut d = [0.0; 3];
    let mut turn = QI;
    let mut proj = [0.0; 3];
    if part == 0 && grow > from {
        // past about 2x (earlier toward implant, later toward natural on the shape slider) the
        // growth goes into forward projection and a fuller upper pole: shift the breast out and up
        // (the approved default profile is the forward scale alone: the shift only comes in toward
        // the implant end)
        let k = (grow - from) * (pg - 1.0).max(0.0);
        // the upper pole fills twice as fast as the tip moves out (round implant profile)
        proj = [2.0 * PROJ_UP_M * k, PROJ_OUT_M * k * cd, 0.0];
    }
    if part == 0 && grow > 0.0 {
        // world down in the entity frame: minus the z of each axis row
        let g = to_parent([-m[2], -m[6], -m[10]]);
        let amount = (SAG_M * sg * grow * (1.0 - 0.12 * lift).clamp(0.2, 1.2)).min(SAG_MAX_M * sg.max(1.0));
        d = g.map(|x| x * amount);
        // pitch the bone's outward axis (+y) toward gravity
        let own = rot_now(pool, bone.own);
        let go = qrot(conj(own), g);
        let gl = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt().max(1e-3);
        let (down, up) = chest_pose(go[1] / gl);
        if down > 0.0 {
            // crouch / face down: less sag toward the thighs and less forward reach
            let k = 1.0 - DOWN_DAMP * down;
            d = d.map(|x| x * k);
            proj = proj.map(|x| x * k);
        }
        if up > 0.0 {
            // on the back: less forward projection, and the breast slides out toward the arm
            proj[1] *= 1.0 - UP_FLAT * up;
            let side = qrot(own, [0.0, 0.0, bone.zout]);
            let amt = (UP_SIDE_M * grow).min(UP_SIDE_MAX_M) * up;
            d = [d[0] + side[0] * amt, d[1] + side[1] * amt, d[2] + side[2] * amt];
        }
        let axis = [go[2], 0.0, -go[0]]; // y cross g
        let n = (axis[0] * axis[0] + axis[2] * axis[2]).sqrt();
        if n > 1e-3 {
            let ang = ((SAG_DEG * sg * grow * (1.0 - 0.12 * lift).clamp(0.2, 1.2)).min(SAG_MAX_DEG * sg.max(1.0)) * n).to_radians() / 2.0;
            turn = [axis[0] / n * ang.sin(), 0.0, axis[2] / n * ang.sin(), ang.cos()];
        }
        // yaw about local x (up): turns +y (out of the chest) toward -z * zout, i.e. inward
        let deg = YAW_DEG * grow.min(YAW_KNEE) + YAW_TAIL_DEG * (grow - YAW_KNEE).max(0.0);
        let yaw = -deg.min(YAW_MAX_DEG).to_radians() / 2.0 * bone.zout;
        turn = qmul([yaw.sin(), 0.0, 0.0, yaw.cos()], turn);
    }
    if part == 2 && grow > 0.0 {
        // local x is down for the cheek bones: turning about it moves the back (-y) sideways
        let yaw = (BUTT_YAW_DEG * grow).min(BUTT_YAW_MAX_DEG).to_radians() / 2.0 * -bone.zout * hm;
        turn = qmul([yaw.sin(), 0.0, 0.0, yaw.cos()], turn);
    }
    if bone.spring && size > 1.0 {
        let r = bone.rest;
        let w: [f32; 3] = std::array::from_fn(|i| m[12 + i] + m[i] * r[0] + m[4 + i] * r[1] + m[8 + i] * r[2]);
        let dt = sp.at.elapsed().as_secs_f32();
        sp.at = std::time::Instant::now();
        if !sp.p[0].is_finite() || dt > 0.2 || w.iter().zip(sp.p).any(|(a, b)| (a - b).abs() > 1.0) {
            sp.p = w;
            sp.v = [0.0; 3];
        } else if dt > 0.0005 {
            let k = 90.0 / size;
            let c = 2.0 * 0.5 * k.sqrt();
            for _ in 0..4 {
                let h = dt.min(0.1) / 4.0;
                for i in 0..3 {
                    let a = -k * (sp.p[i] - w[i]) - c * sp.v[i];
                    sp.v[i] += a * h;
                    sp.p[i] += sp.v[i] * h;
                }
            }
        }
        let amp = (0.015 * size.sqrt()).min(0.03) * hm;
        let off: [f32; 3] = std::array::from_fn(|i| (sp.p[i] - w[i]).clamp(-amp, amp));
        let e = [0, 4, 8].map(|o| off[0] * m[o] + off[1] * m[o + 1] + off[2] * m[o + 2]);
        let o = to_parent(e);
        d = [d[0] + o[0], d[1] + o[1], d[2] + o[2]];
    }
    (std::array::from_fn(|i| d[i] + proj[i]), turn)
}

/// Rotation lanes and rest rotations from the root down to the bone's parent (data 0 bones only),
/// the bone's own rotation lane, and its rest position in root space.
fn zout_of(b: &Bone) -> f32 {
    if b.chain.is_empty() {
        return 1.0;
    }
    let q = qmul(b.chain.iter().fold(QI, |acc, c| qmul(acc, c.1)), b.own.1);
    let z = qrot(q, [0.0, 0.0, 1.0]);
    let side = if b.rest[0] < 0.0 { -1.0 } else { 1.0 };
    (z[0] * side).signum()
}

/// `push[2]` is a sideways shift away from the body's midline: its sign per bone comes from
/// where the bone's local z points in the rest pose, so each side moves outward (keeps the
/// cleavage and the cleft instead of growing toward the middle).
/// A root-space shift (x mirrored to the bone's side) in the bone's parent frame.
fn tuck(t: [f32; 3], b: &Bone) -> [f32; 3] {
    if b.chain.is_empty() {
        return [0.0; 3];
    }
    let side = if b.rest[0] < 0.0 { -1.0 } else { 1.0 };
    let qp = b.chain.iter().fold(QI, |acc, c| qmul(acc, c.1));
    qrot(conj(qp), [t[0] * side, t[1], t[2]])
}

fn outward(push: [f32; 3], b: &Bone) -> [f32; 3] {
    [push[0], push[1], push[2] * zout_of(b)]
}

/// Thickness only for limbs: the local axis closest to the limb direction keeps its size.
fn limb_shape(part: &Part, b: &Bone) -> [f32; 3] {
    let Some(d) = part.limb else { return part.shape };
    if b.chain.is_empty() {
        return [0.0; 3];
    }
    let d = [if b.rest[0] < 0.0 { -d[0] } else { d[0] }, d[1], d[2]];
    let q = qmul(b.chain.iter().fold(QI, |acc, c| qmul(acc, c.1)), b.own.1);
    let l = qrot(conj(q), d);
    let i = (0..3).max_by(|&x, &y| l[x].abs().total_cmp(&l[y].abs())).unwrap_or(0);
    let mut s = part.shape;
    s[i] = 0.0;
    s
}

fn chain_of(k: u32, v: u32, own_lane: u16, tracks: u64, defs: u64, total: u32) -> (Vec<(Option<u64>, [f32; 4])>, (Option<u64>, [f32; 4]), [f32; 3]) {
    let rest_q = |b: u32| read::<[f32; 4]>(defs + 0x50 * u64::from(b)).and_then(unit).unwrap_or(QI);
    let rest_t = |b: u32| read::<[f32; 4]>(defs + 0x50 * u64::from(b) + 0x10).map_or([0.0; 3], |t| [t[0], t[1], t[2]]);
    let lane = |i: u16| (i & 0x8000 == 0).then(|| 4 * u64::from(i & 0x7fff)).filter(|l| l % 16 == 0);
    let own = (lane(own_lane), rest_q(v));
    if k != 0 {
        return (Vec::new(), own, [0.0; 3]);
    }
    let mut up = Vec::new();
    let mut b = v;
    for _ in 0..64 {
        let Some(w) = read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(b)) else { return (Vec::new(), own, [0.0; 3]) };
        if u32::from(w[5] & 0x7ff) != b {
            return (Vec::new(), own, [0.0; 3]);
        }
        let parent = u32::from(w[3] & 0x7ff);
        if parent == 0x7ff || parent >= total {
            break;
        }
        b = parent;
        let pw = read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(b)).unwrap_or([0x8000; 6]);
        up.push((b, lane(pw[1]), rest_q(b)));
    }
    up.reverse();
    // rest position: compose rest transforms from the root down to the bone
    let (mut q, mut t) = (QI, [0.0f32; 3]);
    for &(b, _, rq) in up.iter() {
        let lt = qrot(q, rest_t(b));
        t = [t[0] + lt[0], t[1] + lt[1], t[2] + lt[2]];
        q = qmul(q, rq);
    }
    let lt = qrot(q, rest_t(v));
    let rest = [t[0] + lt[0], t[1] + lt[1], t[2] + lt[2]];
    (up.into_iter().map(|(_, l, r)| (l, r)).collect(), own, rest)
}

/// Dev bone-isolation test (Numpad + / -): shrinks one candidate pair near the top's knot to
/// 0.5 so the user can say which one sits under the skin patches.
static ISO: AtomicUsize = AtomicUsize::new(0);
const ISO_BONES: [(&str, [u32; 2]); 7] = [
    ("off", [0, 0]),
    ("1: bone 531, chest front centre below the breasts", [0x142C_5DE5, 0]),
    ("2: bones 460 / 462, below-outer breast", [0x7260_A99F, 0xD319_5E21]),
    ("3: bones 498 / 505, breast neighbour helpers", [0xD162_4A07, 0xEC1E_6328]),
    ("4: bones 497 / 504, lower breast", [0x15B4_A0CF, 0x5E8B_E823]),
    ("5: bones 496 / 503, breast tip (nipple?)", [0x357C_CAC0, 0xC20A_F69B]),
    ("6: bones 495 / 502, main breast bones", [0xB9F6_05FE, 0x9588_B38E]),
];
/// Candidates only in the list for the isolation test: otherwise left alone.
const ISO_ONLY: [u32; 3] = [0x142C_5DE5, 0x2419_545A, 0xA686_292D];
/// Outer-lower breast helpers (460 / 462) and the lower breast bones (497 / 504): side and
/// under fullness.
const UNDER: [u32; 4] = [0x7260_A99F, 0xD319_5E21, 0x15B4_A0CF, 0x5E8B_E823];
const UNDER_SHARE: f32 = 0.55;
/// Second list (Numpad * and /): candidates near the shorts' hem at the bottom of the cleft.
static ISO2: AtomicUsize = AtomicUsize::new(0);
const ISO_BUTT: [(&str, [u32; 2]); 8] = [
    ("off", [0, 0]),
    ("B1: bones 29 / 65, upper thigh helpers", [0x5705_BDD7, 0x948E_8A84]),
    ("B2: bones 30 / 66, MH thigh helpers", [0x2419_545A, 0xA686_292D]),
    ("B3: bones 36 / 72, hip helpers", [0xC261_9D2C, 0x5989_73DE]),
    ("B4: bones 77 / 83, butt main bones", [0x3082_960E, 0xA6CB_B422]),
    ("B5: bones 78 / 84, outer hip helpers", [0xDC0A_C9BD, 0xFDC3_79BB]),
    ("B6: bones 79 / 80, pelvis centre", [0x4FE9_3649, 0x3AC8_C682]),
    ("B7: bone 81, low centre between the cheeks", [0x8F1A_A0F9, 0]),
];

/// Characters whose own chest or butt is already large take less of the slider's growth, so the
/// same value stays plausible (Vicky at 3x looked like 5x on Lucia). Measured per body: the
/// game's own animated scale on the main breast / cheek bones (the pose carries each model's
/// natural size there; Lucia about 1.0, Vicky about 1.17 as a volume mean): share = mean^-NATURAL_EXP.
static NATURAL: [[AtomicU32; 3]; SLOTS] = [const { [const { AtomicU32::new(0x3f80_0000) }; 3] }; SLOTS];
const NATURAL_EXP: f32 = 2.8;

/// Outer hip helpers (78 / 84) measured for the butt, and the slim-body value they read as 1x
/// (Lucia 1.02, Mandy 1.19, the twerk tourist 1.23, the heavy glam tourist 1.34).
const BUTT_GAUGE: [u32; 2] = [0xDC0A_C9BD, 0xFDC3_79BB];
const BUTT_REF: f32 = 1.10;
const BUTT_EXP: f32 = 2.5;

fn natural_share(who: usize, part: usize) -> f32 {
    let (r, e) = match part {
        0 => (1.0, NATURAL_EXP),
        2 => (BUTT_REF, BUTT_EXP),
        _ => return 1.0,
    };
    let m = f32::from_bits(NATURAL[who][part].load(Ordering::Relaxed)) / r;
    if m.is_finite() && m > 1.0 { m.powf(-e).clamp(0.35, 1.0) } else { 1.0 }
}

/// Magnitude cap for bodies that are already large (the clipping review: glamheavy, nightlife
/// and plasticsurgery butts stretch the skin texture, go spherical or boxy at 1.5x). Only the
/// size is capped, never the curve or the bone mix: natural size times the effective growth
/// stays at or below BUTT_TOTAL_MAX, eased in over BUTT_CAP_SOFT so it does not snap. Bodies
/// at or below BUTT_REF (Lucia, Mandy, the twerk tourist at the slider sizes they were
/// approved at) are not touched. Keyed on the measured gauge rather than model hashes: the
/// same gauge already drives natural_share, and it follows model swaps.
const BUTT_TOTAL_MAX: f32 = 1.62;
const BUTT_CAP_SOFT: f32 = 0.08;

fn natural_cap(who: usize, part: usize, eff: f32) -> f32 {
    if part != 2 || eff <= 1.0 {
        return eff;
    }
    let m = f32::from_bits(NATURAL[who][2].load(Ordering::Relaxed));
    butt_cap(heavy_gauge(m, MODEL[who].load(Ordering::Relaxed)), eff)
}

/// XXL meshes (clipping review C: trailerpark lobed and bulging sideways in walk / run, blocky in
/// stand / lie_up; fitness_sport_xxl milder in bend). Their heaviness is in the mesh, not in the
/// hip helpers: the gauge reads about 1.00 (matrix.log), the same as Lucia, so butt_cap never
/// fired on them. These models read as HEAVY_GAUGE for the cap, and their butt motion (cheek
/// yaw, spring offset, game physics gain) is scaled by HEAVY_MOTION. Model hashes from
/// matrix.log: trailerpark_casual_xxl_low, fitness_sport_xxl_mid, tourist_swim_xxl_low / _mid.
/// The other female XXL archetypes in ped-models.tsv (genpoprural_casual_xxl_low / _mid,
/// tourist_casual_xxl_low, touristbeachwear_casual_xxl_low) share the build and are included too.
/// The 7 male XXL models (a_m_x_aa_*_xxl_*) follow (newpeds3): genpoprural_casual low / mid,
/// tourist_casual low, tourist_swim low / mid, touristbeachwear_casual low, trailerpark_casual low.
/// Every other model (Lucia, Vicki, Mandy, ...) is untouched.
const HEAVY_MODELS: [u32; 15] = [
    0x1bca_28f9, 0xa398_811d, 0x1d75_bd33, 0xb17b_57d3, 0xf995_db8f, 0x70d6_8690, 0xae62_6db4, 0xfac3_9e80,
    0x5e72_f637, 0xb836_f2d0, 0x5110_1d8f, 0x666b_1b82, 0xdaa0_50c1, 0xa3cc_5cbd, 0x09d9_4618,
];

/// Male models (joaat) from ped-models.tsv, by name: a sex token "m" after the first name part
/// (a_m_*, s_m_*, g_m_*, ag_beu_player01_m_00). Unknown models count as female, so Lucia and every
/// female body keep the breast shaping unchanged.
fn is_male_model(model: u32) -> bool {
    static MALE: std::sync::OnceLock<std::collections::HashSet<u32>> = std::sync::OnceLock::new();
    model != 0 && MALE.get_or_init(|| crate::props::data_text("ped-models.tsv").map(|t| male_models(&t)).unwrap_or_default()).contains(&model)
}

const IS_PED_MALE: u64 = 0x8B77_45B9_9260_A055;
/// Body sex per slot, set on the game side by `refresh_sex`: 0 not known yet, 1 female, 2 male.
static SEX: [std::sync::atomic::AtomicU8; SLOTS] = [const { std::sync::atomic::AtomicU8::new(0) }; SLOTS];
/// (ped, model, when) the sex in SEX was read for; read again when the ped or model changes,
/// and every 3 s while it is still unknown.
static SEX_KEY: Mutex<[(u64, u32, Option<std::time::Instant>); SLOTS]> = Mutex::new([(0, 0, None); SLOTS]);

/// The breast shaping gate for a slot: the sex `refresh_sex` read, else the name pattern.
fn female_now(who: usize) -> bool {
    match SEX[who].load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => !is_male_model(MODEL[who].load(Ordering::Relaxed)),
    }
}

/// newpeds4: the body's sex. Lucia's model is always female and Jason's always male (story
/// characters whose names carry no sex token); otherwise IS_PED_MALE when the native answered,
/// else the ped-models.tsv name pattern, else female.
fn sex_female(ent_model: u32, native_male: Option<bool>, name_male: bool) -> bool {
    if ent_model == crate::character::LEADS[1] {
        return true;
    }
    if ent_model == crate::character::LEADS[0] {
        return false;
    }
    native_male.map_or(!name_male, |m| !m)
}

fn refresh_sex(g: &Game, peds: &[(u64, u64); 2]) {
    for who in 0..2 {
        let (ped, model) = (peds[who].0, MODEL[who].load(Ordering::Relaxed));
        // the key lock only around the bookkeeping: the read below waits up to POLL for the
        // script thread, and used to do so (twice a tick) with the lock held
        {
            let mut keys = SEX_KEY.lock().unwrap();
            let k = &mut keys[who];
            if ped == 0 {
                *k = (0, 0, None);
                SEX[who].store(0, Ordering::Relaxed);
                continue;
            }
            let changed = k.0 != ped || k.1 != model;
            let retry = SEX[who].load(Ordering::Relaxed) == 0 && k.2.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(3));
            if !changed && !retry {
                continue;
            }
            *k = (ped, model, Some(std::time::Instant::now()));
        }
        let base = g.base;
        let got = crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
            let h = crate::scriptthread::handle_of(base, ped);
            let ent = crate::scriptthread::native(GET_ENTITY_MODEL, &h).map_or(0, |r| r[0] as u32);
            let male = crate::scriptthread::native(IS_PED_MALE, &h).map(|r| r[0] & 0xff != 0);
            (ent, male)
        });
        let (ent, male) = got.unwrap_or((0, None));
        if ent == 0 && male.is_none() {
            // nothing answered: keep the name pattern for now, try again later
            SEX[who].store(0, Ordering::Relaxed);
            continue;
        }
        let fem = sex_female(ent, male, is_male_model(model));
        SEX[who].store(if fem { 1 } else { 2 }, Ordering::Relaxed);
    }
}

fn male_models(tsv: &str) -> std::collections::HashSet<u32> {
    tsv.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut w = l.split('\t').skip(1);
            let j = u32::from_str_radix(w.next()?, 16).ok()?;
            male_name(w.next()?).then_some(j)
        })
        .collect()
}

fn male_name(name: &str) -> bool {
    let t: Vec<&str> = name.split('_').skip(1).collect();
    t.contains(&"m") && !t.contains(&"f")
}
const HEAVY_GAUGE: f32 = 1.40;
const HEAVY_MOTION: f32 = 0.5;

fn heavy_gauge(m: f32, model: u32) -> f32 {
    if HEAVY_MODELS.contains(&model) { if m.is_finite() { m.max(HEAVY_GAUGE) } else { HEAVY_GAUGE } } else { m }
}

fn heavy_motion(model: u32) -> f32 {
    if HEAVY_MODELS.contains(&model) { HEAVY_MOTION } else { 1.0 }
}

fn butt_cap(m: f32, eff: f32) -> f32 {
    if !m.is_finite() || m <= BUTT_REF || eff <= 1.0 {
        return eff;
    }
    let max = (BUTT_TOTAL_MAX / m).max(1.0);
    // soft knee: as is up to max - soft, then eases toward max (never above)
    let k = max - BUTT_CAP_SOFT;
    if eff <= k || max - k <= 0.0 { return eff.min(max); }
    let s = max - k;
    k + s * (1.0 - (-(eff - k) / s).exp())
}

/// Breast damping on large natural chests (vicki's tank top, touristsexy's bandeau): the extra
/// forward scale and the lower-pole growth past PROJ_FROM ease off by up to CHEST_TOP_DAMP as
/// the chest gauge goes from 1.0 to CHEST_TOP_AT. bodyscale.rs cannot see whether a top is worn
/// (outfit.rs keeps that per script handle, not per skeleton), so this applies nude too.
const CHEST_TOP_AT: f32 = 1.2;
const CHEST_TOP_DAMP: f32 = 0.35;

/// The damping fades out with the chest slider: full at or below TOP_FADE_FROM, none from
/// TOP_FADE_TO up, so the requested implant / H-cup projection above 2x (38f6630, Vicki to 5x)
/// keeps its full forward reach.
const TOP_FADE_FROM: f32 = 1.5;
const TOP_FADE_TO: f32 = 2.0;

fn chest_damp(who: usize) -> f32 {
    let m = f32::from_bits(NATURAL[who][0].load(Ordering::Relaxed));
    let v = f32::from_bits(FACTOR[who][0].load(Ordering::Relaxed));
    top_damp(m, v)
}

fn top_damp(m: f32, v: f32) -> f32 {
    if !m.is_finite() || !v.is_finite() { return 1.0; }
    let fade = ((TOP_FADE_TO - v) / (TOP_FADE_TO - TOP_FADE_FROM)).clamp(0.0, 1.0);
    1.0 - CHEST_TOP_DAMP * fade * ((m - 1.0) / (CHEST_TOP_AT - 1.0)).clamp(0.0, 1.0)
}

/// Pose terms for the chest from gravity in the breast's own frame (`go`, +y out of the chest):
/// `fwd` 0..1 as the chest faces the ground (crouch, deep bend, face down: the breasts would
/// sink into the thighs or the floor), `up` 0..1 as it faces the sky (lying on the back).
fn chest_pose(go_y: f32) -> (f32, f32) {
    (((go_y - 0.45) / 0.4).clamp(0.0, 1.0), ((-go_y - 0.5) / 0.35).clamp(0.0, 1.0))
}
/// Facing down: the sag shift and forward projection drop by this much (crouch merge).
const DOWN_DAMP: f32 = 0.6;
/// Facing up: forward projection drops by this much and the breast slides outward (toward the
/// arm) this far per unit of growth, capped (round and upright on the back).
const UP_FLAT: f32 = 0.45;
const UP_SIDE_M: f32 = 0.008;
const UP_SIDE_MAX_M: f32 = 0.022;

// ---- hem hold (cropped tops) ---------------------------------------------------------------
// The main breast bone (495 / 502) scales about its own origin at the breast's centre, and the
// lower breast bone (497 / 504) is its child 6.5 cm below and 4.4 cm in front. So the parent's
// vertical scale carries the lower bone down, and the lower bone's own growth stretches the
// underside further down on top of that: at the 5x slider the underside sat about 12 cm lower
// than at rest (2.6 cm at 1.5x). A top's bottom band is skinned to the rib cage, which does not
// scale, so the underside came out below and through the band. Above the size of the 1.5x
// slider (where nothing changes, that look is the approved one) the growth now goes forward
// rather than down, and the breast is carried up from the fold rather than from its centre:
// - the main bone trades part of its vertical growth for forward growth (same volume),
// - the lower bone keeps most of its vertical size from 1.5x and grows forward instead,
// - the main bone moves up by most of the drop that is still left past the 1.5x drop.
// The underside then stays within about 1 to 2 cm of where it is at 1.5x up to 10x. Like
// chest_damp this cannot see the clothes, so it applies nude too.
/// The slider size up to which the chest is not touched (its effective growth is HEM_FROM).
const HEM_FROM_SLIDER: f32 = 1.5;
/// Share of the main bone's vertical growth past HEM_FROM (as an exponent) moved to forward.
const HEM_V_TRADE: f32 = 0.25;
/// Share of the lower bone's vertical growth past HEM_FROM held back (the rest grows forward).
const HEM_LOW_HOLD: f32 = 0.7;
/// Share of the remaining underside drop past the 1.5x drop that the upward move takes back.
const HEM_HOLD: f32 = 0.75;
/// Lucia's rig (bones-all.txt): the lower breast bone's rest offset in the main breast bone's
/// frame (x up, y forward), and the underside's distance below that bone (an estimate).
const LOWER_AT: [f32; 2] = [-0.065_032, 0.043_781];
const UNDER_R_M: f32 = 0.02;

/// Effective chest growth of the 1.5x slider on a body with no natural share (Lucia).
fn hem_from() -> f32 {
    knee(HEM_FROM_SLIDER, BONES[0].cap) - 1.0
}

/// The main breast bone's vertical scale factor (its forward scale takes the inverse): 1 up to
/// HEM_FROM, then ((1 + g) / (1 + HEM_FROM))^-(trade x gain x vertical exponent).
fn hem_trade(g: f32, gain: f32, e0: f32) -> f32 {
    let r = hem_from();
    if g.is_nan() || g <= r {
        return 1.0;
    }
    ((1.0 + g) / (1.0 + r)).powf(-HEM_V_TRADE * gain * e0)
}

/// The lower breast bone's (vertical, forward) scale factors for growth `g` and soft share
/// `share`: the vertical size grows past HEM_FROM at 1 - HEM_LOW_HOLD of the rate, the forward
/// size takes the square root of what the vertical lost.
fn hem_low(g: f32, share: f32) -> (f32, f32) {
    let r = hem_from();
    if g.is_nan() || g <= r || share <= 0.0 {
        return (1.0, 1.0);
    }
    let (b, br) = (1.0 + share * g, 1.0 + share * r);
    let v = (br + (b - br) * (1.0 - HEM_LOW_HOLD)) / b;
    (v, 1.0 / v.sqrt())
}

/// Which local axes of a bone point most along the body's up and forward (skeleton root space:
/// z up, -y forward), from its rest rotations; None without a chain or when both are the same.
fn body_axes(b: &Bone) -> Option<(usize, usize)> {
    if b.chain.is_empty() {
        return None;
    }
    let q = qmul(b.chain.iter().fold(QI, |acc, c| qmul(acc, c.1)), b.own.1);
    let near = |d: [f32; 3]| {
        let l = qrot(conj(q), d);
        (0..3).max_by(|&x, &y| l[x].abs().total_cmp(&l[y].abs())).unwrap_or(0)
    };
    let (up, fwd) = (near([0.0, 0.0, 1.0]), near([0.0, -1.0, 0.0]));
    (up != fwd).then_some((up, fwd))
}

/// Chest sliders that move the underside, as the hook sees them: effective growth, the shape
/// slider value, chest_damp, lift steps and the lower bone's extra factor (lower pole shape and
/// the underboob slider).
#[derive(Clone, Copy)]
struct ChestNow {
    g: f32,
    shape: f32,
    cd: f32,
    steps: f32,
    low: f32,
}

/// The main breast bone's scale per local axis (x up, y forward, z sideways) from its plain size
/// scale `a`: forward projection past the shape's start, medial flattening, and (with `hem`) the
/// hem hold trade. Without `hem` this is the approved profile as it was.
fn main_axes(mut a: [f32; 3], c: ChestNow, gain: f32, e0: f32, hem: bool) -> [f32; 3] {
    let (from, pg, _, _) = chest_shape(c.shape);
    a[1] *= 1.0 + PROJ_SCALE * pg * c.cd * (c.g - from).max(0.0);
    a[2] *= med_flat(c.g);
    if hem {
        let t = hem_trade(c.g, gain, e0);
        a[0] *= t;
        a[1] /= t;
    }
    a
}

/// Height of the breast's underside in the parent frame of the main breast bone (metres, up is
/// positive, rest is LOWER_AT[0] - UNDER_R_M) for a standing body: the main bone's scale, sag
/// pitch, lift and shifts carry the lower bone, whose own scale stretches the underside below
/// it. `hem` applies the trades but not the upward move (see hem_lift).
fn underside(c: ChestNow, hem: bool) -> f32 {
    let p = &BONES[0];
    let (from, pg, sg, _) = chest_shape(c.shape);
    let g = c.g.max(0.0);
    let m = (1.0 + g).powf(p.gain);
    let a = main_axes([m.powf(p.shape[0]), m.powf(p.shape[1]), m.powf(p.shape[2])], c, p.gain, p.shape[0], hem);
    let b = (1.0 + UNDER_SHARE * g) * c.low * if hem { hem_low(g, UNDER_SHARE).0 } else { 1.0 };
    let x = a[0] * (LOWER_AT[0] - b * UNDER_R_M);
    let y = a[1] * LOWER_AT[1];
    let lk = (1.0 - 0.12 * c.steps).clamp(0.2, 1.2);
    let sag_deg = (SAG_DEG * sg * g * lk).min(SAG_MAX_DEG * sg.max(1.0));
    let th = (sag_deg - LIFT_DEG * c.steps).to_radians();
    let sag = (SAG_M * sg * g * lk).min(SAG_MAX_M * sg.max(1.0));
    let k = (g - from).max(0.0) * (pg - 1.0).max(0.0);
    x * th.cos() - y * th.sin() + GROW_UP_M * g + LIFT_UP_M * c.steps - sag + 2.0 * PROJ_UP_M * k
}

/// Upward move of the main breast bone (metres along its parent's x): HEM_HOLD of how far the
/// underside, with the trades, would sit below where it sits at HEM_FROM with the same sliders.
fn hem_lift(c: ChestNow) -> f32 {
    let r = hem_from();
    if c.g.is_nan() || c.g <= r {
        return 0.0;
    }
    let at = underside(ChestNow { g: r, ..c }, true);
    HEM_HOLD * (at - underside(c, true)).max(0.0)
}

/// The lower breast bone's extra factor as applied in the hook (lower pole shape, underboob).
fn lower_extra(f: &[f32; N], cd: f32) -> f32 {
    let lp = chest_shape(f[CSHAPE]).3;
    let lp = if lp > 0.0 { lp * cd } else { lp };
    (1.0 + lp * (f[0] - 1.0).max(0.0)).clamp(0.7, 1.4) * shape_mod(LOWER_BREAST[0], f)
}

/// The natural (game-posed) scale of a bone before this file's write, as a volume mean: the
/// recorded original while the lane still holds what was written, else the lane itself.
fn natural_scale(slot: u64, def: [f32; 3], wrote: &HashMap<u64, ([u32; 3], [u32; 3])>, seen: Option<Recent>) -> Option<f32> {
    let cur = read::<[u32; 3]>(slot)?;
    let o = orig_of(cur, wrote.get(&slot).copied(), &seen.unwrap_or_default());
    let v: [f32; 3] = std::array::from_fn(|i| if o[i] == MARK { def[i] } else { f32::from_bits(o[i]) });
    v.iter().all(|&x| sane(x)).then(|| (v[0] * v[1] * v[2]).cbrt())
}

/// The shape sliders (found with the clip test): side fullness trades 460 / 462 against 498 / 505,
/// underboob 497 / 504 against 496 / 503, butt lift shrinks 30 / 66 and 36 / 72, waist tuck 531.
fn shape_mod(h: u32, f: &[f32; N]) -> f32 {
    let v = |p: usize| f[p] - 1.0;
    let m = match h {
        0x7260_A99F | 0xD319_5E21 => 1.0 + 0.08 * v(SIDE),
        0xD162_4A07 | 0xEC1E_6328 => 1.0 - 0.08 * v(SIDE),
        0x15B4_A0CF | 0x5E8B_E823 => 1.0 + 0.08 * v(UNDER_P),
        0x357C_CAC0 | 0xC20A_F69B => 1.0 - 0.08 * v(UNDER_P),
        0x2419_545A | 0xA686_292D | 0xC261_9D2C | 0x5989_73DE => 1.0 - 0.08 * v(BLIFT),
        0x142C_5DE5 => 1.0 - 0.06 * v(TUCK),
        _ => 1.0,
    };
    m.clamp(0.5, 1.5)
}

/// Menu rows for the clip test (temporary, at the end of Body sizes): chest list, butt list.
pub const CLIP: [usize; 3] = [RESET + 1, RESET + 2, RESET + 3];

pub fn clip_label(i: usize) -> String {
    let (name, at, list) = clip_list(i);
    let k = at.load(Ordering::Relaxed);
    format!("Clip test {name}: {}", if k == 0 { "off".into() } else { list[k].0.to_string() })
}

pub fn clip_step(i: usize, up: bool) -> String {
    let (_, at, list) = clip_list(i);
    let n = list.len();
    let k = (at.load(Ordering::Relaxed) + if up { 1 } else { n - 1 }) % n;
    at.store(k, Ordering::Relaxed);
    log!("body sizes: isolation test {}", list[k].0);
    clip_label(i)
}

fn clip_list(i: usize) -> (&'static str, &'static AtomicUsize, &'static [(&'static str, [u32; 2])]) {
    if i == CLIP[0] { ("chest", &ISO, &ISO_BONES[..]) } else { ("butt", &ISO2, &ISO_BUTT[..]) }
}

/// Numpad + / - (dev builds): next / previous isolation candidate.
pub fn iso_keys() {
    static HELD: AtomicU32 = AtomicU32::new(0);
    let keys = [0x6B, 0x6D, 0x6A, 0x6F].iter().enumerate().fold(0u32, |a, (i, &k)| a | (u32::from(crate::pressed(k)) << i));
    let was = HELD.swap(keys, Ordering::Relaxed);
    let edge = |i: u32| keys & (1 << i) != 0 && was & (1 << i) == 0;
    for (list, at, up, down) in [(&ISO_BONES[..], &ISO, 0, 1), (&ISO_BUTT[..], &ISO2, 2, 3)] {
        let n = list.len();
        let step = if edge(up) { 1 } else if edge(down) { n - 1 } else { continue };
        let k = (at.load(Ordering::Relaxed) + step) % n;
        at.store(k, Ordering::Relaxed);
        log!("body sizes: isolation test {}", list[k].0);
    }
}

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Log lines queued from the hook thread, written from the worker tick.
fn flush_pending() {
    let v = std::mem::take(&mut *PENDING.lock().unwrap());
    for l in v {
        log!("{l}");
    }
}

fn later(l: String) {
    if let Ok(mut q) = PENDING.try_lock()
        && q.len() < 256
    {
        q.push(l);
    }
}

/// Per axis factors for a bone: soft neighbours take SOFT_SHARE of the change, then each local
/// axis takes the factor to its shape exponent.
/// Slider value to effective growth: as is up to the part's cap, then diminishing.
/// Soft parts (cap below 0) taper smoothly from the start: 1 + a * ln(1 + (f - 1) / a), slope 1
/// at 1x, so 1x to 10x is one continuous curve (chest a = 1.5: 3x -> 2.3, 5x -> 2.95; butt
/// a = 0.8: 3x -> 1.9, 5x -> 2.43).
fn knee(f: f32, cap: f32) -> f32 {
    if cap < 0.0 {
        let a = -cap;
        return if f <= 1.0 { f } else { 1.0 + a * (1.0 + (f - 1.0) / a).ln() };
    }
    if f <= cap { f } else { cap * (f / cap).powf(0.35) }
}

fn axes(f: f32, b: &Bone) -> [f32; 3] {
    let f = f.clamp(STEPS[0], STEPS[STEPS.len() - 1]);
    if b.counter {
        return b.shape.map(|e| (1.0 / f.powf(e)).clamp(NIPPLE_MIN, 1.0));
    }
    if b.share < 0.0 {
        return [(1.0 + b.share * (f - 1.0).max(0.0)).max(SHRINK_MIN); 3];
    }
    let g = if b.soft { 1.0 + b.share * (f - 1.0) } else { f.powf(b.gain) };
    b.shape.map(|e| g.powf(e))
}

/// The lane's natural value: the recorded original while the lane still holds what was written
/// there, or what was last written for the same bone anywhere (a pose copied from a scaled one),
/// else the lane itself.
///
/// "Holds what was written" allows float rounding: a ped can be posed by more than one pose block
/// a frame (aiming adds an upper body pass), and a block built from an already scaled one holds
/// the written value blended with itself, which can be a bit or two off. With an exact match that
/// lane was taken as natural and scaled once more, so an enlarged part grew to about its size
/// squared while aiming. Each bone also keeps the last few writes, one per pose block, instead of
/// only the latest, so a block whose natural value differs from the other's is still recognised.
fn orig_of(cur: [u32; 3], at_slot: Option<([u32; 3], [u32; 3])>, seen: &Recent) -> [u32; 3] {
    if let Some((o, w)) = at_slot
        && near(w, cur)
    {
        return o;
    }
    seen.0.iter().flatten().find(|(o, w)| o != w && near(*w, cur)).map_or(cur, |&(o, _)| o)
}

/// Same three lanes, or the same values within float rounding (the "bone default" mark only
/// matches itself).
fn near(a: [u32; 3], b: [u32; 3]) -> bool {
    (0..3).all(|i| {
        if a[i] == b[i] {
            return true;
        }
        if a[i] == MARK || b[i] == MARK {
            return false;
        }
        let (x, y) = (f32::from_bits(a[i]), f32::from_bits(b[i]));
        x.is_finite() && y.is_finite() && (x - y).abs() <= NEAR_TOL * x.abs().max(y.abs()).max(1e-3)
    })
}

/// Relative tolerance for "holds what was written": far above float rounding, far below any
/// size step or shift this file writes.
const NEAR_TOL: f32 = 1e-5;

/// Writes kept per bone and lane kind (more than the pose blocks a ped gets in one frame).
const RECENT: usize = 4;

/// The last (original, written) pairs for one bone and lane kind, newest first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Recent([Option<([u32; 3], [u32; 3])>; RECENT]);

impl From<([u32; 3], [u32; 3])> for Recent {
    fn from(p: ([u32; 3], [u32; 3])) -> Self {
        let mut r = Recent::default();
        r.0[0] = Some(p);
        r
    }
}

impl Recent {
    /// A new write: replaces the pair with the same original (the same block next frame), else
    /// goes in front and the oldest drops out.
    fn push(&mut self, orig: [u32; 3], new: [u32; 3]) {
        let at = self.0.iter().position(|e| e.is_some_and(|(o, _)| o == orig)).unwrap_or(RECENT - 1);
        self.0.copy_within(0..at, 1);
        self.0[0] = Some((orig, new));
    }
}

fn seen_now(e: &mut Entry<'_, (usize, u32, u8), Recent>) -> Recent {
    match e {
        Entry::Occupied(o) => *o.get(),
        Entry::Vacant(_) => Recent::default(),
    }
}

fn remember(e: Entry<'_, (usize, u32, u8), Recent>, orig: [u32; 3], new: [u32; 3]) {
    e.or_default().push(orig, new);
}

/// Clothes changed on the ped at entity address `ped` (outfit.rs): that ped's next pose update
/// resets its bone maps and measured natural sizes, once soon and once after the new kits have
/// streamed in. Other peds (the player, when an NPC is undressed) are left alone. 0 does nothing.
pub fn outfit_changed(ped: u64) {
    if ped == 0 {
        return;
    }
    let now = std::time::Instant::now();
    if let Ok(mut p) = OUTFIT_AT.lock() {
        if p.len() > 256 {
            p.retain(|&(_, t)| t > now);
        }
        p.extend([(ped, now + std::time::Duration::from_millis(300)), (ped, now + std::time::Duration::from_millis(1500))]);
    }
}

static OUTFIT_AT: Mutex<Vec<(u64, std::time::Instant)>> = Mutex::new(Vec::new());

/// The ped at entity address `ped` is gone (a plugin deleted it): its pending clothes-change
/// resets go, so a new ped the game puts at the same address is not reset for it. Its size slot,
/// if any, is freed with set_ped_sizes(ped, 0, None).
pub fn forget_entity(ped: u64) {
    if ped == 0 {
        return;
    }
    if let Ok(mut p) = OUTFIT_AT.lock() {
        p.retain(|&(e, _)| e != ped);
    }
}

/// Whether a clothes-change reset is still pending for the ped at `ped`.
#[cfg(test)]
pub(crate) fn outfit_pending(ped: u64) -> bool {
    OUTFIT_AT.lock().unwrap().iter().any(|&(e, _)| e == ped)
}

/// Whether a reset for the ped at `ped` fell due since the last call for it.
fn outfit_due(ped: u64) -> bool {
    let Ok(mut p) = OUTFIT_AT.try_lock() else { return false };
    let now = std::time::Instant::now();
    let n = p.len();
    p.retain(|&(e, t)| e != ped || t > now);
    p.len() != n
}

/// Undo one ped's writes and forget its bone maps, springs and last-written lanes.
/// A plugin ped's slot is let go (the ped is gone or has no sizes any more): its caches are
/// dropped without writing to its pose (the ped may no longer exist).
fn drop_slot(h: &mut Hook, who: usize) {
    h.wrote[who].clear();
    h.cache.retain(|_, c| c.who != who);
    h.springs.retain(|k, _| k.0 != who);
    h.last.retain(|k, _| k.0 != who);
}

/// The body and face codes of a size set, as the settings write them: `body` as in
/// body_sizes (11 digits, the lift in 2, the rest 1 each), `face` as in face_sizes (11 digits).
pub fn sizes_code(body: &[u8; N], face: &[u8; NF]) -> String {
    format!(
        "{}{:02x}{}/{}",
        body.iter().take(LIFT).map(|x| format!("{x:x}")).collect::<String>(),
        body[LIFT],
        body[LIFT + 1..].iter().map(|x| format!("{x:x}")).collect::<String>(),
        face.iter().map(|x| format!("{x:x}")).collect::<String>()
    )
}

/// A size code back (body/face); the defaults for a missing or bad half.
pub fn parse_code(code: &str) -> ([u8; N], [u8; NF]) {
    let (b, f) = code.split_once('/').unwrap_or((code, ""));
    let body = parse(&format!("1:{b}")).remove(&1).unwrap_or(DEF);
    let face = face_parse(&format!("1:{f}")).remove(&1).unwrap_or(FDEF);
    (body, face)
}

/// The player's own size code (their current model's sliders).
pub fn player_code() -> String {
    let m = MODEL[0].load(Ordering::Relaxed);
    let body = STORE.lock().unwrap().as_ref().and_then(|s| s.get(&m)).copied().unwrap_or(DEF);
    let face = FSTORE.lock().unwrap().as_ref().and_then(|s| s.get(&m)).copied().unwrap_or(FDEF);
    sizes_code(&body, &face)
}

/// Gives the ped at `ped` (its address) sizes of its own, from a size code, or (None, or the
/// defaults) takes them away and frees its slot. False when every plugin slot is in use.
pub fn set_ped_sizes(ped: u64, model: u32, code: Option<&str>) -> bool {
    let mat = ped + 0x40;
    let have = (2..SLOTS).find(|&w| TARGET[w].load(Ordering::Relaxed) == mat);
    let sizes = code.map(parse_code).filter(|(b, f)| *b != DEF || *f != FDEF);
    let Some((body, face)) = sizes else {
        if let Some(w) = have {
            TARGET[w].store(0, Ordering::SeqCst);
            for f in FACTOR[w].iter().chain(&FFACTOR[w]) {
                f.store(1.0f32.to_bits(), Ordering::SeqCst);
            }
            if let Ok(mut h) = HOOKS[w].lock() {
                drop_slot(h.get_or_insert_with(Hook::default), w);
            }
            DIRTY[w].store(true, Ordering::SeqCst);
        }
        return true;
    };
    let Some(w) = have.or_else(|| (2..SLOTS).find(|&w| TARGET[w].load(Ordering::Relaxed) == 0)) else { return false };
    for (p, k) in body.iter().enumerate() {
        FACTOR[w][p].store(value(p, usize::from(*k)).to_bits(), Ordering::SeqCst);
    }
    for (p, k) in face.iter().enumerate() {
        FFACTOR[w][p].store(FACE_STEPS[usize::from(*k).clamp(FACE_LO[p], FACE_HI[p])].to_bits(), Ordering::SeqCst);
    }
    // the model's hash (model_of): the heavy-mesh and natural-size rules key on it
    MODEL[w].store(model, Ordering::SeqCst);
    for n in &NATURAL[w] {
        n.store(f32::NAN.to_bits(), Ordering::Relaxed);
    }
    DIRTY[w].store(true, Ordering::SeqCst);
    TARGET[w].store(mat, Ordering::SeqCst);
    true
}

/// One ped is back at the game's sizes: its recorded lanes get their originals back and it is
/// marked clean, so the hook skips it from now on. This used to undo every ped's writes, forget
/// every ped's last-written lanes and mark every ped clean, from the update of the one ped that
/// went to 1x: an unscaled partner or puppet reaching the hook for the first time (every slot
/// starts dirty) put the scaled player's shift and turn lanes back from another ped's update,
/// possibly while the player's own update ran on another thread, and wrote to pose pool
/// addresses recorded for other peds on a frame that had nothing to do with them.
fn back_to_game(h: &mut Hook, who: usize) {
    restore_all(&mut h.wrote[who]);
    h.last.retain(|k, _| k.0 != who);
    DIRTY[who].store(false, Ordering::Relaxed);
}

fn forget_ped(h: &mut Hook, who: usize) {
    restore_all(&mut h.wrote[who]);
    h.cache.retain(|_, c| c.who != who);
    h.springs.retain(|k, _| k.0 != who);
    h.last.retain(|k, _| k.0 != who);
}

fn apply(slot: u64, def: [f32; 3], f: [f32; 3], wrote: &mut HashMap<u64, ([u32; 3], [u32; 3])>, mut seen: Entry<'_, (usize, u32, u8), Recent>) {
    let Some(cur) = read::<[u32; 3]>(slot) else { return };
    let prev = wrote.get(&slot).copied();
    let orig = orig_of(cur, prev, &seen_now(&mut seen));
    if f == [1.0; 3] {
        if let Some((o, w)) = prev {
            if w == cur {
                let _ = put(slot, w, o);
            }
            wrote.remove(&slot);
        }
        return;
    }
    // (bigger natural sizes take less growth: natural_share, measured from these same lanes)
    let Some(new) = scaled(orig, def, f) else { return };
    if put(slot, cur, new) {
        note(slot, new, 0);
        APPLIED.fetch_add(1, Ordering::Relaxed);
        SAMPLE.store(u64::from(orig[0]) | (u64::from(new[0]) << 32), Ordering::Relaxed);
        wrote.insert(slot, (orig, new));
        remember(seen, orig, new);
    } else {
        wrote.remove(&slot);
    }
}

fn scaled(orig: [u32; 3], def: [f32; 3], f: [f32; 3]) -> Option<[u32; 3]> {
    let mut out = [0u32; 3];
    for i in 0..3 {
        // the all-ones NaN marks "bone default": use the skeleton's default; any other
        // non-finite value is refused (sane() below)
        let base = if orig[i] == MARK { def[i] } else { f32::from_bits(orig[i]) };
        if !sane(base) {
            return None;
        }
        out[i] = (base * f[i].clamp(STEPS[0], STEPS[STEPS.len() - 1])).to_bits();
    }
    Some(out)
}

fn sane(s: f32) -> bool {
    s.is_finite() && (0.05..=20.0).contains(&s)
}

/// Swap three lanes from `old` to `new`, lane by lane, only while they still hold `old`.
fn put(slot: u64, old: [u32; 3], new: [u32; 3]) -> bool {
    if !ptr_ok(slot) || read::<[u32; 3]>(slot).is_none() {
        return false;
    }
    let lane = |i: usize| unsafe { &*((slot + 4 * i as u64) as *const AtomicU32) };
    for i in 0..3 {
        if old[i] != new[i] && lane(i).compare_exchange(old[i], new[i], Ordering::SeqCst, Ordering::SeqCst).is_err() {
            // partial write: roll back the lanes that went through, so nothing is left scaled
            // without a record of its original
            for j in 0..i {
                let _ = lane(j).compare_exchange(new[j], old[j], Ordering::SeqCst, Ordering::SeqCst);
            }
            return false;
        }
    }
    true
}

/// Write every recorded original back where the lane still holds the value written, then forget
/// them all. Rotation keys (slot | 1) get their w lane recomputed so the quaternion stays unit.
fn restore_all(wrote: &mut HashMap<u64, ([u32; 3], [u32; 3])>) {
    for (k, (o, w)) in wrote.drain() {
        let slot = k & !1;
        if read::<[u32; 3]>(slot) == Some(w) && put(slot, w, o) && k & 1 == 1 && o.iter().all(|&x| x != MARK) {
            let v = o.map(f32::from_bits);
            let n = v.iter().map(|x| x * x).sum::<f32>();
            if n <= 1.0 && let Some(cw) = read::<u32>(slot + 12) {
                let ww = (1.0 - n).sqrt().copysign(f32::from_bits(cw));
                let at = unsafe { &*((slot + 12) as *const AtomicU32) };
                let _ = at.compare_exchange(cw, ww.to_bits(), Ordering::SeqCst, Ordering::SeqCst);
            }
        }
    }
}

/// Why a context cannot be the posed skeleton this file reads, or None when it looks right.
fn why_not(ctx: u64) -> Option<&'static str> {
    let p = |o: u64| read::<u64>(ctx + o).filter(|&v| ptr_ok(v));
    let Some(s) = p(0xc8) else { return Some("no skeleton at +0xc8") };
    if p(0xc0).is_none() {
        return Some("no track table at +0xc0");
    }
    if p(0xd8).is_none() {
        return Some("no pool at +0xd8");
    }
    let Some(n) = bone_count(s) else { return Some("skeleton header unreadable") };
    if n == 0 || n > MAX_BONES {
        return Some("bone count out of range");
    }
    if read_bytes(ctx + 0xe0, n as usize * 2).is_none() {
        return Some("bone map at +0xe0 unreadable");
    }
    let known = [joaat("SKEL_Head"), joaat("SKEL_Pelvis"), 0xB9F6_05FE, 0x3082_960E];
    if !known.iter().any(|&h| matches!(bone_lookup(s, h), Some(Some(_)))) {
        return Some("no head, pelvis, chest or butt bone");
    }
    None
}

fn build(ctx: u64) -> Option<Cache> {
    let tracks = read::<u64>(ctx + 0xc0).filter(|&p| ptr_ok(p))?;
    let s = read::<u64>(ctx + 0xc8).filter(|&p| ptr_ok(p))?;
    let pool = read::<u64>(ctx + 0xd8).filter(|&p| ptr_ok(p))?;
    let total = bone_count(s)?;
    if !(100..=MAX_BONES).contains(&total) {
        return None;
    }
    // This build keeps one track record per bone, in bone order (record n is bone n).
    let track = |b: u32| b as u16;
    let mut uses: HashMap<u16, u32> = HashMap::default();
    for b in 0..total {
        let t = track(b);
        if t & 0x8000 == 0
            && let Some(w) = read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(t))
        {
            *uses.entry(w[2] & 0x7fff).or_insert(0) += 1;
        }
    }
    let mut uses_any: HashMap<u16, u32> = HashMap::default();
    for b in 0..total {
        if let Some(w) = read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(track(b))) {
            for i in [w[0], w[1]] {
                if i & 0x8000 == 0 {
                    *uses_any.entry(i & 0x7fff).or_insert(0) += 1;
                }
            }
        }
    }
    let resolve = |hash: u32| -> Option<Bone> {
        let (b, k, v) = bone_lookup(s, hash)??;
        if b >= total {
            return None;
        }
        let t = track(b);
        if t & 0x8000 != 0 {
            return None;
        }
        let w = read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(t))?;
        if u32::from(w[4] & 0x3f) != k || u32::from(w[5] & 0x7ff) != v {
            return None;
        }
        let idx = w[2] & 0x7fff;
        if uses.get(&idx) != Some(&1) {
            return None;
        }
        let slot = pool + 4 * u64::from(idx);
        let lane = 4 * u64::from(idx);
        let sd = read::<u64>(s + 0x18 + 8 * u64::from(k)).filter(|&p| ptr_ok(p))?;
        let defs = read::<u64>(sd + 0x28).filter(|&p| ptr_ok(p))?;
        let d = read::<[f32; 4]>(defs + 0x50 * u64::from(v) + 0x20)?;
        let def = [d[0], d[1], d[2]];
        let q = read::<[f32; 4]>(defs + 0x50 * u64::from(v))?;
        let t = read::<[f32; 4]>(defs + 0x50 * u64::from(v) + 0x10)?;
        let (chain, own, rest) = chain_of(k, v, w[1], tracks, defs, total);
        let lane_of = |i: u16| (i & 0x8000 == 0 && uses_any.get(&(i & 0x7fff)) == Some(&1)).then(|| 4 * u64::from(i & 0x7fff)).filter(|l| l % 16 == 0);
        let rot = lane_of(w[1]).filter(|_| q.iter().all(|x| x.is_finite()) && (q.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 0.01).map(|l| (l, q));
        let pos = lane_of(w[0]).filter(|_| t[..3].iter().all(|x| x.is_finite() && x.abs() < 2.0)).map(|l| (l, [t[0], t[1], t[2]]));
        (slot % 16 == 0 && def.iter().all(|&x| sane(x)) && read::<[u32; 3]>(slot).is_some()).then_some(Bone { soft: false, hash, lower: false, counter: false, zout: 1.0, chain, own, rest, spring: false, gain: 1.0, share: 0.6, push: [0.0; 3], rot, pos, shape: EVEN, slot: lane, def })
    };
    let taken = std::cell::RefCell::new(std::collections::HashSet::new());
    let parts = BONES
        .iter()
        .enumerate()
        .map(|(pi, part)| {
            // a bone can be listed under its name hash and its short tag: keep one per lane
            let resolve = |h: u32| resolve(h).filter(|b| taken.borrow_mut().insert(b.slot));
            let mut v: Vec<Bone> = part.main.iter().filter_map(|&h| resolve(h)).map(|b| Bone { zout: zout_of(&b), shape: limb_shape(part, &b), gain: part.gain, push: outward(part.push, &b), spring: SPRING_PARTS.contains(&pi), ..b }).collect();
            let nm = v.len();
            v.extend(part.soft.iter().filter_map(|&h| resolve(h)).map(|b| Bone { soft: true, shape: part.shape, share: part.share, ..b }));
            // the outer hip helpers grow sideways with a larger share (fuller hips, outer cheeks)
            for bone in v.iter_mut().skip(nm) {
                let h = bone.hash;
                if OUTER_HIPS.contains(&h) {
                    bone.shape = HIP;
                    bone.share = HIP_SHARE;
                }
                // 496 / 503 turned out to be lower-breast volume, not the nipple (clip test 5):
                // there is no scalable nipple bone, it follows the main breast bone
                let _ = NIPPLES;
                if ISO_ONLY.contains(&h) {
                    bone.share = 0.0;
                }
                if UNDER.contains(&h) {
                    bone.share = UNDER_SHARE;
                    bone.shape = EVEN;
                }
                bone.lower = LOWER_BREAST.contains(&h);
                // outer hip (78 / 84, waistband height) less, upper thigh (29 / 65) more: growth
                // tapers toward the waistband and sits low on the outer cheek
                if OUTER_HIPS.contains(&h) {
                    let low = LOW_HIPS.contains(&h);
                    // the outer hip helpers reach the waistband: keep them small
                    bone.share = if low { 1.0 } else { 0.4 };
                    // the upper-thigh helpers would also grow inward and close the thigh gap:
                    // little sideways scale, the width comes from an outward shift instead
                    if low {
                        bone.shape = [0.7, 0.6, 0.5];
                    }
                    bone.push = outward([0.0, 0.0, if low { HIP_OUT_M } else { HIP_OUT_M * 0.3 }], bone);
                }
                if TUCKS.iter().any(|t| t.0 == h && !UNDER.contains(&h)) || [0x4FE9_3649_u32, 0x3AC8_C682].contains(&h) {
                    bone.share = SHRINK;
                    bone.push = [0.0; 3];
                    bone.shape = EVEN;
                }
            }
            v
        })
        .collect();
    // face bones: a scale lane is not required (most face bones only move); keep the scale and
    // position lanes the bone has, if they are its own (one bone per lane)
    let mut face: Vec<FaceBone> = Vec::new();
    for spec in &FACE_BONES {
        let hash = joaat(spec.name);
        let known = face.iter().position(|b| b.hash == hash);
        let i = match known {
            Some(i) => i,
            None => {
                let Some(Some((b, k, v))) = bone_lookup(s, hash) else { continue };
                if b >= total {
                    continue;
                }
                let Some(w) = read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(track(b))) else { continue };
                if u32::from(w[4] & 0x3f) != k || u32::from(w[5] & 0x7ff) != v {
                    continue;
                }
                let Some(defs) = read::<u64>(s + 0x18 + 8 * u64::from(k)).filter(|&p| ptr_ok(p)).and_then(|sd| read::<u64>(sd + 0x28)).filter(|&p| ptr_ok(p)) else { continue };
                let sc = (w[2] & 0x8000 == 0 && uses.get(&(w[2] & 0x7fff)) == Some(&1)).then(|| 4 * u64::from(w[2] & 0x7fff)).filter(|l| (pool + l) % 16 == 0 && !taken.borrow().contains(l));
                let d = read::<[f32; 4]>(defs + 0x50 * u64::from(v) + 0x20).unwrap_or([f32::NAN; 4]);
                let scale = sc.filter(|_| d[..3].iter().all(|&x| sane(x)) && read::<[u32; 3]>(pool + sc.unwrap_or(0)).is_some()).map(|l| (l, [d[0], d[1], d[2]]));
                let t = read::<[f32; 4]>(defs + 0x50 * u64::from(v) + 0x10).unwrap_or([f32::NAN; 4]);
                let pl = (w[0] & 0x8000 == 0 && uses_any.get(&(w[0] & 0x7fff)) == Some(&1)).then(|| 4 * u64::from(w[0] & 0x7fff)).filter(|l| l % 16 == 0);
                let pos = pl.filter(|_| t[..3].iter().all(|x| x.is_finite() && x.abs() < 2.0)).map(|l| (l, [t[0], t[1], t[2]]));
                if scale.is_none() && pos.is_none() {
                    continue;
                }
                let (chain, own, rest) = chain_of(k, v, w[1], tracks, defs, total);
                face.push(FaceBone { hash, name: spec.name, uses: Vec::new(), scale, pos, chain, own: own.1, rest });
                face.len() - 1
            }
        };
        let b = &mut face[i];
        let e = face_local_exp(spec.scale, &b.chain, b.own);
        let probe = Bone { soft: false, hash, lower: false, counter: false, zout: 1.0, chain: b.chain.clone(), own: (None, b.own), rest: b.rest, spring: false, gain: 1.0, share: 0.6, push: [0.0; 3], rot: None, pos: None, shape: EVEN, slot: 0, def: [1.0; 3] };
        let sh = tuck(spec.shift, &probe);
        b.uses.push((spec.part, e, sh));
    }
    Some(Cache { tracks, who: 0, age: 0, parts, face })
}

fn bone_count(s: u64) -> Option<u32> {
    let datas = read::<u32>(s + 0x14)?;
    if datas > 16 {
        return None;
    }
    let mut n = 0u32;
    for k in 0..u64::from(datas) {
        let sd = read::<u64>(s + 0x18 + 8 * k).filter(|&p| ptr_ok(p))?;
        n += u32::from(read::<u16>(sd + 0x6c)?);
    }
    Some(n)
}

/// As `jiggle::bone_index`, also returning the skeleton data index and the bone inside it.
fn bone_lookup(s: u64, hash: u32) -> Option<Option<(u32, u32, u32)>> {
    let datas = read::<u32>(s + 0x14)?;
    if datas > 16 {
        return None;
    }
    let mut base = 0u32;
    for k in 0..datas {
        let sd = read::<u64>(s + 0x18 + 8 * u64::from(k)).filter(|&p| ptr_ok(p))?;
        let (size, used, tab) = (read::<u32>(sd + 0x18)?, read::<u32>(sd + 0x1c)?, read::<u64>(sd + 0x20)?);
        if used != 0 && size != 0 {
            if !size.is_power_of_two() || size > 0x1_0000 || !ptr_ok(tab) {
                return None;
            }
            let mut i = hash & (size - 1);
            for _ in 0..size {
                let [h, v] = read::<[u32; 2]>(tab + 8 * u64::from(i))?;
                if h == u32::MAX {
                    break;
                }
                if h == hash {
                    return Some(Some((base + v, k, v)));
                }
                i = (i + 1) & (size - 1);
            }
        }
        base += u32::from(read::<u16>(sd + 0x6c)?);
    }
    Some(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests that take or mark size slots run one at a time (the slots are statics).
    static SLOT_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn padding_nan_in_the_entity_matrix_keeps_the_natural_shape() {
        // an upright entity at (10, 20, 5) whose row padding holds NaN bit patterns
        let mut m = [1.0, 0.0, 0.0, f32::NAN, 0.0, 1.0, 0.0, f32::from_bits(u32::MAX), 0.0, 0.0, 1.0, f32::INFINITY, 10.0, 20.0, 5.0, f32::NAN];
        let e = entity_matrix(m).expect("a NaN in the padding must not turn the shaping off");
        assert_eq!([e[3], e[7], e[11], e[15]], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!([e[12], e[13], e[14]], [10.0, 20.0, 5.0]);
        // the shaping it feeds: a 3x chest gets its gravity sag, its turn and its forward
        // projection, and a 3x butt its cheek turn (rotation lanes written, not only scale)
        let bone = Bone {
            soft: false,
            hash: 0xB9F6_05FE,
            lower: false,
            counter: false,
            chain: vec![(None, QI)],
            own: (None, QI),
            rest: [0.1, -0.1, 1.3],
            zout: 1.0,
            spring: false,
            gain: 0.62,
            share: 0.6,
            push: [0.0; 3],
            rot: None,
            pos: None,
            shape: EVEN,
            slot: 0,
            def: [1.0; 3],
        };
        let mut sp = Spring { p: [f32::NAN; 3], v: [0.0; 3], at: std::time::Instant::now() };
        let (d, turn) = natural(0, &bone, 0, 3.0, 0.0, 1.0, 1.0, 1.0, &e, &mut sp);
        assert!(d.iter().any(|x| x.abs() > 1e-4), "chest sag shift {d:?}");
        assert!(turn != QI, "chest turn");
        let (_, bt) = natural(0, &bone, 2, 3.0, 0.0, 1.0, 1.0, 1.0, &e, &mut sp);
        assert!(bt != QI, "butt turn");
        // a broken transform is still refused
        m[13] = f32::NAN;
        assert!(entity_matrix(m).is_none());
    }

    #[test]
    fn a_mistyped_hour_or_heading_changes_nothing() {
        assert_eq!(hour_arg("7"), Some(7));
        assert_eq!(hour_arg("0"), Some(0));
        assert_eq!(hour_arg("23"), Some(23));
        for bad in ["24", "-1", "noon", "7pm", ""] {
            assert_eq!(hour_arg(bad), None, "{bad}");
        }
        // no game here: the words are checked before the player is looked up
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        assert_eq!(run_line(&g, "hour x"), "hour <0-23>");
        assert_eq!(run_line(&g, "heading north"), "heading <degrees>");
    }

    #[test]
    fn size_codes_round_trip_and_slots_are_per_ped() {
        let _one = SLOT_TESTS.lock().unwrap_or_else(|p| p.into_inner());
        let mut body = DEF;
        body[0] = 7;
        body[LIFT] = 24;
        let mut face = FDEF;
        face[3] = 7;
        let code = sizes_code(&body, &face);
        assert_eq!(parse_code(&code), (body, face));
        assert_eq!(parse_code("junk"), (DEF, FDEF));
        // two peds get two slots; the defaults free a slot
        let (a, b) = (0x7000_0000u64, 0x7000_1000u64);
        let leads = || [0, 1].map(|w| (TARGET[w].load(Ordering::Relaxed), FACTOR[w][0].load(Ordering::Relaxed), FFACTOR[w][3].load(Ordering::Relaxed)));
        let before = leads();
        assert!(set_ped_sizes(a, 0, Some(&code)) && set_ped_sizes(b, 0, Some(&code)));
        let slot = |ped: u64| (2..SLOTS).find(|&w| TARGET[w].load(Ordering::Relaxed) == ped + 0x40);
        let (sa, sb) = (slot(a).unwrap(), slot(b).unwrap());
        assert_ne!(sa, sb);
        assert_eq!(f32::from_bits(FACTOR[sa][0].load(Ordering::Relaxed)), value(0, 7));
        assert!(set_ped_sizes(a, 0, Some(&code)), "same ped, same slot");
        assert_eq!(slot(a), Some(sa));
        assert!(set_ped_sizes(a, 0, None));
        assert_eq!(slot(a), None, "freed");
        assert!(set_ped_sizes(b, 0, Some(&sizes_code(&DEF, &FDEF))));
        assert_eq!(slot(b), None, "the defaults free it too");
        assert_eq!(leads(), before, "you and the partner untouched");
    }

    #[test]
    fn probe_matrix_match() {
        let mut a = [0.0f32; 16];
        a[0] = 1.0;
        a[5] = 1.0;
        a[10] = 1.0;
        a[12] = 100.0;
        a[15] = 1.0;
        let mut b = a;
        assert!(same_matrix(&a, &b, 1e-3));
        b[12] += 0.5;
        assert!(!same_matrix(&a, &b, 1e-3));
        b = a;
        b[3] = f32::NAN;
        assert!(!same_matrix(&a, &b, 1e-3));
    }

    #[test]
    fn joaat_matches_known_bones() {
        assert_eq!(joaat("MH_L_Butt"), 0x3082_960E);
        assert_eq!(joaat("jason"), crate::garage::joaat("jason"));
        assert_eq!(joaat("SKEL_L_Thigh"), crate::garage::joaat("skel_l_thigh"));
    }

    #[test]
    fn copied_scaled_lane_is_not_natural() {
        let n = [1.0f32, 1.1, 0.9].map(f32::to_bits);
        let w = [1.5f32, 1.65, 1.35].map(f32::to_bits);
        let other = [1.2f32, 1.0, 1.0].map(f32::to_bits);
        // same slot still holding our write: the recorded original (unchanged behaviour)
        assert_eq!(orig_of(w, Some((n, w)), &Recent::default()), n);
        // a fresh natural value: itself, whatever was written before
        assert_eq!(orig_of(other, Some((n, w)), &(n, w).into()), other);
        assert_eq!(orig_of(other, None, &Recent::default()), other);
        // a new pool holding exactly the last value written for this bone: the original, not a second 1.5x
        assert_eq!(orig_of(w, None, &(n, w).into()), n);
        // nothing written (orig == written) is no evidence of a copy
        assert_eq!(orig_of(n, None, &(n, n).into()), n);
    }

    /// One pose lane in memory the hook can read and write, as the game's pose pool holds it.
    fn lane(v: [f32; 3]) -> Box<[u32; 4]> {
        let v = v.map(f32::to_bits);
        Box::new([v[0], v[1], v[2], 0])
    }

    fn lane_now(b: &[u32; 4]) -> [f32; 3] {
        [b[0], b[1], b[2]].map(f32::from_bits)
    }

    #[test]
    fn the_hook_twice_on_one_bone_in_a_frame_is_the_same_as_once() {
        let mut wrote = HashMap::default();
        let mut last: HashMap<(usize, u32, u8), Recent> = HashMap::default();
        let natural = [1.0, 1.1, 0.9];
        let f = [2.0; 3];
        let want = [2.0, 2.2, 1.8];
        // the same pool updated twice
        let a = lane(natural);
        let at = a.as_ptr() as u64;
        apply(at, [1.0; 3], f, &mut wrote, last.entry((0, 7, 0)));
        assert_eq!(lane_now(&a), want);
        apply(at, [1.0; 3], f, &mut wrote, last.entry((0, 7, 0)));
        assert_eq!(lane_now(&a), want, "a second pass must set, not multiply");
        // an aiming pass in another pool, built from the scaled pose: the written value blended
        // with itself, a rounding step off
        let blended = want.map(|x: f32| f32::from_bits(x.to_bits() + 1));
        let b = lane(blended);
        apply(b.as_ptr() as u64, [1.0; 3], f, &mut wrote, last.entry((0, 7, 0)));
        for (got, w) in lane_now(&b).iter().zip(want) {
            assert!((got - w).abs() < 1e-4, "aim pass scaled the scaled lane again: {:?}", lane_now(&b));
        }
    }

    #[test]
    fn two_pose_blocks_with_their_own_natural_sizes_are_both_recognised() {
        let mut wrote = HashMap::default();
        let mut last: HashMap<(usize, u32, u8), Recent> = HashMap::default();
        let f = [3.0; 3];
        // block A (natural 1.0) and block B (natural 1.2) of the same ped, same frame
        let a = lane([1.0; 3]);
        let b = lane([1.2; 3]);
        apply(a.as_ptr() as u64, [1.0; 3], f, &mut wrote, last.entry((0, 7, 0)));
        apply(b.as_ptr() as u64, [1.0; 3], f, &mut wrote, last.entry((0, 7, 0)));
        // next frame both pools moved and each holds a copy of its own scaled output
        let a2 = lane(lane_now(&a));
        let b2 = lane(lane_now(&b));
        let mut fresh = HashMap::default();
        apply(a2.as_ptr() as u64, [1.0; 3], f, &mut fresh, last.entry((0, 7, 0)));
        apply(b2.as_ptr() as u64, [1.0; 3], f, &mut fresh, last.entry((0, 7, 0)));
        assert_eq!(lane_now(&a2), [3.0; 3]);
        for x in lane_now(&b2) {
            assert!((x - 3.6).abs() < 1e-4, "{x}");
        }
        // a value far from anything written is natural
        let c = lane([1.5; 3]);
        apply(c.as_ptr() as u64, [1.0; 3], f, &mut fresh, last.entry((0, 7, 0)));
        assert_eq!(lane_now(&c), [4.5; 3]);
    }

    #[test]
    fn near_allows_rounding_only() {
        let a = [1.5f32, 2.0, 0.5].map(f32::to_bits);
        assert!(near(a, a));
        assert!(near(a, a.map(|x| x + 2)));
        assert!(!near(a, [1.51f32, 2.0, 0.5].map(f32::to_bits)));
        assert!(!near([MARK; 3], [1.0f32; 3].map(f32::to_bits)));
        assert!(near([MARK; 3], [MARK; 3]));
    }

    #[test]
    fn recent_keeps_one_pair_per_block() {
        let p = |x: u32| ([x; 3], [x + 100; 3]);
        let mut r = Recent::default();
        for x in [1, 2, 1, 3, 4, 5] {
            r.push(p(x).0, p(x).1);
        }
        assert_eq!(r.0, [Some(p(5)), Some(p(4)), Some(p(3)), Some(p(1))]);
    }

    #[test]
    fn outfit_change_is_due_twice() {
        let (npc, me) = (0x7000_1000u64, 0x7000_2000u64);
        outfit_changed(npc);
        outfit_changed(0);
        assert!(!outfit_due(npc));
        std::thread::sleep(std::time::Duration::from_millis(350));
        assert!(!outfit_due(me), "an NPC's clothes change must not reset the player");
        assert!(!outfit_due(0));
        assert!(outfit_due(npc));
        assert!(!outfit_due(npc));
        std::thread::sleep(std::time::Duration::from_millis(1200));
        assert!(!outfit_due(me));
        assert!(outfit_due(npc));
        assert!(!outfit_due(npc));
    }

    #[test]
    fn forget_ped_keeps_the_other_ped() {
        let mut h = Hook::default();
        let c = |who| Cache { tracks: 1, who, age: 0, parts: Vec::new(), face: Vec::new() };
        h.cache.insert(1, c(0));
        h.cache.insert(2, c(1));
        h.last.insert((0, 7, 0), ([1; 3], [2; 3]).into());
        h.last.insert((1, 7, 0), ([1; 3], [2; 3]).into());
        h.springs.insert((0, 5), Spring { p: [0.0; 3], v: [0.0; 3], at: std::time::Instant::now() });
        h.springs.insert((1, 5), Spring { p: [0.0; 3], v: [0.0; 3], at: std::time::Instant::now() });
        forget_ped(&mut h, 1);
        assert!(h.cache.contains_key(&1) && !h.cache.contains_key(&2));
        assert!(h.last.contains_key(&(0, 7, 0)) && !h.last.contains_key(&(1, 7, 0)));
        assert!(h.springs.contains_key(&(0, 5)) && !h.springs.contains_key(&(1, 5)));
    }

    #[test]
    fn a_ped_back_at_the_games_sizes_leaves_the_others_alone() {
        // lane addresses that cannot be read: restore_all only forgets them
        let _one = SLOT_TESTS.lock().unwrap_or_else(|p| p.into_inner());
        let mut h = Hook::default();
        let (me, puppet) = (2, 3);
        for who in [me, puppet] {
            h.wrote[who].insert(0x10, ([1; 3], [2; 3]));
            h.last.insert((who, 7, 0), ([1; 3], [2; 3]).into());
            DIRTY[who].store(true, Ordering::Relaxed);
        }
        back_to_game(&mut h, puppet);
        assert!(h.wrote[puppet].is_empty() && !h.last.contains_key(&(puppet, 7, 0)));
        assert!(!DIRTY[puppet].load(Ordering::Relaxed));
        assert_eq!(h.wrote[me].len(), 1, "the other ped's recorded lanes stay");
        assert!(h.last.contains_key(&(me, 7, 0)), "and what was last written for it");
        assert!(DIRTY[me].load(Ordering::Relaxed), "and it still has writes to undo");
        DIRTY[puppet].store(true, Ordering::Relaxed);
    }

    #[test]
    fn reset_rows_clear_only_you_and_the_partner() {
        let mut models = [0u32; SLOTS];
        models[0] = 0x11;
        models[1] = 0x22;
        models[2] = 0x33;
        models[SLOTS - 1] = 0x44;
        assert_eq!(reset_models(&models), [0x11, 0x22], "a puppet's model is not reset");
    }

    #[test]
    fn a_full_party_of_puppets_all_get_a_size_slot() {
        // 7 other players in a party of 8, each with sliders of their own
let _one = SLOT_TESTS.lock().unwrap_or_else(|p| p.into_inner());
        assert!(PLUGIN_SLOTS >= 7);
        let mut body = DEF;
        body[5] = 7;
        let code = sizes_code(&body, &FDEF);
        let peds: Vec<u64> = (0..7).map(|k| 0x7100_0000u64 + k * 0x1000).collect();
        for &p in &peds {
            assert!(set_ped_sizes(p, 0, Some(&code)), "{p:#x}");
        }
        for &p in &peds {
            assert!(set_ped_sizes(p, 0, None));
        }
        assert!(peds.iter().all(|p| (2..SLOTS).all(|w| TARGET[w].load(Ordering::Relaxed) != p + 0x40)));
    }

    #[test]
    fn two_peds_updated_at_once_do_not_wait_for_each_other() {
        let _one = SLOT_TESTS.lock().unwrap_or_else(|p| p.into_inner());
        let (a, b) = (SLOTS - 2, SLOTS - 1);
        // ped a's skeleton update is in the hook, on another thread, and stays there
        let (tx, rx) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let t = std::thread::spawn(move || {
            let held = hook_of(a);
            tx.send(held.is_some()).unwrap();
            let _ = wait.recv();
        });
        assert!(rx.recv().unwrap());
        // ped b's update gets its own state at once; a second pose block of ped a is skipped
        assert!(hook_of(b).is_some(), "another ped is not held up");
        assert!(hook_of(a).is_none(), "the same ped's state is taken");
        // giving a slot back (set_ped_sizes) takes only that slot's lock: b's, while a's is held
        TARGET[b].store(0x7200_0040, Ordering::SeqCst);
        assert!(set_ped_sizes(0x7200_0000, 0, None));
        assert_eq!(TARGET[b].load(Ordering::SeqCst), 0);
        go.send(()).unwrap();
        t.join().unwrap();
        assert!(hook_of(a).is_some());
    }

    #[test]
    fn butt_cap_only_on_large_bodies() {
        // slim and reference bodies: untouched
        assert_eq!(butt_cap(1.02, 1.4), 1.4);
        assert_eq!(butt_cap(BUTT_REF, 1.4), 1.4);
        // glamheavy (1.34): capped below BUTT_TOTAL_MAX / 1.34, monotonic, never below 1
        let c = butt_cap(1.34, 1.4);
        assert!(c < BUTT_TOTAL_MAX / 1.34 + 1e-4 && c > 1.0, "{c}");
        assert!(butt_cap(1.34, 1.5) >= c);
        assert!(butt_cap(1.34, 10.0) <= BUTT_TOTAL_MAX / 1.34 + 1e-4);
        assert_eq!(butt_cap(1.34, 1.05), 1.05);
        // mandy (1.19) at her usual size keeps nearly all of it
        assert!(butt_cap(1.19, 1.3) > 1.29);
        // shrinking is never capped
        assert_eq!(butt_cap(1.5, 0.8), 0.8);
        assert_eq!(butt_cap(f32::NAN, 1.4), 1.4);
    }

    #[test]
    fn normal_bodies_unchanged_by_heavy_guard() {
        // Lucia, Vicki, Mandy (model hashes and butt gauges from measure.log / matrix.log): the
        // cap input, the cap output and the motion scale are exactly what they were before
        for (model, m) in [(0xae24_49efu32, 1.0172786f32), (0x13ee_48c8, 1.0), (0xd7c0_cdff, 1.1943698)] {
            assert_eq!(heavy_gauge(m, model).to_bits(), m.to_bits());
            assert_eq!(heavy_motion(model), 1.0);
            for eff in [0.8f32, 1.0, 1.2, 1.3, 1.5, 2.0, 3.0] {
                assert_eq!(butt_cap(heavy_gauge(m, model), eff).to_bits(), butt_cap(m, eff).to_bits());
            }
        }
        // trailerpark (gauge 1.004): now capped and motion halved
        let t = 0x1bca_28f9;
        assert!(butt_cap(heavy_gauge(1.0042802, t), 1.5) <= BUTT_TOTAL_MAX / HEAVY_GAUGE + 1e-4);
        assert_eq!(heavy_motion(t), HEAVY_MOTION);
        assert_eq!(heavy_gauge(f32::NAN, t), HEAVY_GAUGE);
    }

    #[test]
    fn every_female_xxl_model_is_heavy() {
        // joaat of each a_f_*_xxl_* name in ped-models.tsv (build 1.0.2.1)
        for n in ["a_f_x_aa_fitness_sport_xxl_mid_00", "a_f_x_aa_genpoprural_casual_xxl_low_00", "a_f_x_aa_genpoprural_casual_xxl_mid_00", "a_f_x_aa_tourist_casual_xxl_low_00", "a_f_x_aa_tourist_swim_xxl_low_00", "a_f_x_aa_tourist_swim_xxl_mid_00", "a_f_x_aa_touristbeachwear_casual_xxl_low_00", "a_f_x_aa_trailerpark_casual_xxl_low_00"] {
            assert_eq!(heavy_motion(joaat(n)), HEAVY_MOTION, "{n}");
        }
    }

    #[test]
    fn every_male_xxl_model_is_heavy() {
        for n in ["a_m_x_aa_genpoprural_casual_xxl_low_00", "a_m_x_aa_genpoprural_casual_xxl_mid_00", "a_m_x_aa_tourist_casual_xxl_low_00", "a_m_x_aa_tourist_swim_xxl_low_00", "a_m_x_aa_tourist_swim_xxl_mid_00", "a_m_x_aa_touristbeachwear_casual_xxl_low_00", "a_m_x_aa_trailerpark_casual_xxl_low_00"] {
            assert_eq!(heavy_motion(joaat(n)), HEAVY_MOTION, "{n}");
        }
        // non-XXL stays untouched
        assert_eq!(heavy_motion(joaat("a_m_y_aa_localsexy_swim_athletic_mid_00")), 1.0);
    }

    #[test]
    fn male_names() {
        assert!(male_name("a_m_x_aa_trailerpark_casual_xxl_low_00"));
        assert!(male_name("s_m_y_cop_01"));
        assert!(male_name("ag_beu_player01_m_00"));
        assert!(!male_name("a_f_x_aa_trailerpark_casual_xxl_low_00"));
        assert!(!male_name("ag_beu_player02_f_00"));
        assert!(!male_name("m_bil_x_00"));
        assert!(!male_name("player_story000_01"));
        let t = "# h\tj\tname\n3425175ea74efae5\t1bca28f9\ta_f_x_aa_trailerpark_casual_xxl_low_00\tx\nc7b77bd15cc17384\t09d94618\ta_m_x_aa_trailerpark_casual_xxl_low_00\tx\n";
        let m = male_models(t);
        assert!(m.contains(&0x09d9_4618) && !m.contains(&0x1bca_28f9) && m.len() == 1);
    }

    #[test]
    fn sex_sources() {
        let (jason, lucia) = (crate::character::LEADS[0], crate::character::LEADS[1]);
        // Lucia: female whatever the native or the name says (her shaping stays bit-identical)
        assert!(sex_female(lucia, Some(true), true));
        assert!(sex_female(lucia, None, false));
        // Jason: male even with no native answer and a name without a sex token
        assert!(!sex_female(jason, None, false));
        assert!(!sex_female(jason, Some(false), false));
        // other models: the native wins over the name
        assert!(!sex_female(0x1234, Some(true), false));
        assert!(sex_female(0x1234, Some(false), true));
        // no native: the name pattern, else female
        assert!(!sex_female(0x1234, None, true));
        assert!(sex_female(0x1234, None, false));
        assert!(sex_female(0, None, male_name("player_story000_01")));
    }

    #[test]
    fn sex_slot_falls_back_to_name() {
        SEX[1].store(0, Ordering::Relaxed);
        MODEL[1].store(0, Ordering::Relaxed);
        assert!(female_now(1));
        SEX[1].store(2, Ordering::Relaxed);
        assert!(!female_now(1));
        SEX[1].store(1, Ordering::Relaxed);
        assert!(female_now(1));
        SEX[1].store(0, Ordering::Relaxed);
    }

    #[test]
    fn real_tsv_sexes() {
        // the shipped list: female XXL models are never male, the male ones are
        let Ok(t) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lists-extract/out/ped-models.tsv")) else { return };
        let m = male_models(&t);
        for &h in &HEAVY_MODELS[..8] {
            assert!(!m.contains(&h), "{h:08x}");
        }
        for &h in &HEAVY_MODELS[8..] {
            assert!(m.contains(&h), "{h:08x}");
        }
    }

    #[test]
    fn every_ambient_xxl_is_heavy_and_heavy_builds_are_reviewed() {
        // newpeds5: every a_*_xxl_* model is in HEAVY_MODELS. The "heavy" build is not (their
        // gauge already reads high, e.g. touristglam 1.34); the four of them are listed here so a
        // new xxl / heavy model in the data fails this test and gets a decision.
        let Ok(t) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lists-extract/out/ped-models.tsv")) else { return };
        const HEAVY_BUILD: [u32; 4] = [0x5110_428c, 0x7a13_f53f, 0xd55e_5d8c, 0x52b8_f360];
        let mut xxl = 0;
        for l in t.lines().filter(|l| !l.starts_with('#')) {
            let w: Vec<&str> = l.split('\t').collect();
            let (Some(j), Some(n)) = (w.get(1).and_then(|j| u32::from_str_radix(j, 16).ok()), w.get(2)) else { continue };
            if !n.starts_with("a_") {
                continue;
            }
            if n.contains("_xxl_") {
                xxl += 1;
                assert!(HEAVY_MODELS.contains(&j), "{n}");
            } else if n.contains("_heavy_") {
                assert!(HEAVY_BUILD.contains(&j) && !HEAVY_MODELS.contains(&j), "{n}");
            }
        }
        assert_eq!(xxl, HEAVY_MODELS.len());
    }

    #[test]
    fn top_damp_fades_with_size() {
        // vicki-like gauge 1.17
        let full = 1.0 - CHEST_TOP_DAMP * 0.85;
        assert!((top_damp(1.17, 1.5) - full).abs() < 1e-4);
        assert!((top_damp(1.17, 1.25) - full).abs() < 1e-4);
        let mid = top_damp(1.17, 1.75);
        assert!(mid > full && mid < 1.0, "{mid}");
        assert_eq!(top_damp(1.17, 2.0), 1.0);
        assert_eq!(top_damp(1.17, 5.0), 1.0);
        // slim chest: never damped
        assert_eq!(top_damp(1.0, 1.5), 1.0);
    }

    /// The chest as the hook sees it for a body with no natural share at `slider` (Lucia), with
    /// the default shape, no lift and no underboob change.
    fn lucia(slider: f32) -> ChestNow {
        let mut f = [1.0; N];
        f[0] = knee(slider, BONES[0].cap);
        f[CSHAPE] = value(CSHAPE, usize::from(CSHAPE_DEF));
        f[LIFT] = value(LIFT, usize::from(LIFT_ZERO));
        ChestNow { g: f[0] - 1.0, shape: f[CSHAPE], cd: 1.0, steps: f[LIFT] - 1.0, low: lower_extra(&f, 1.0) }
    }

    /// Underside height with everything applied, as in the game.
    fn fixed(c: ChestNow) -> f32 {
        underside(c, true) + hem_lift(c)
    }

    #[test]
    fn hem_hold_leaves_the_approved_sizes_alone() {
        let r = hem_from();
        assert!((r - 0.4315).abs() < 1e-3, "{r}");
        for s in [0.5, 1.0, 1.25, 1.5] {
            let c = lucia(s);
            assert!(c.g <= r + 1e-6);
            assert_eq!(hem_trade(c.g, BONES[0].gain, BREAST[0]), 1.0);
            assert_eq!(hem_low(c.g, UNDER_SHARE), (1.0, 1.0));
            assert_eq!(hem_lift(c), 0.0);
            assert_eq!(underside(c, true), underside(c, false));
        }
        // approved 1.5x silhouette: main bone scale per axis and the underside, as before
        let c = lucia(1.5);
        let m = (1.0 + c.g).powf(BONES[0].gain);
        let plain = [m.powf(BREAST[0]), m.powf(BREAST[1]), m.powf(BREAST[2])];
        let a = main_axes(plain, c, BONES[0].gain, BREAST[0], true);
        let want = [1.2353, 1.2353, 1.2216 / (1.0 + MED_FLAT * (c.g - MED_FROM))];
        for i in 0..3 {
            assert!((a[i] - want[i]).abs() < 2e-3, "axis {i}: {} vs {}", a[i], want[i]);
        }
        assert_eq!(a, main_axes(plain, c, BONES[0].gain, BREAST[0], false));
        let rest = LOWER_AT[0] - UNDER_R_M;
        let drop = rest - fixed(c);
        assert!((drop - 0.026).abs() < 0.002, "1.5x underside drop {drop}");
    }

    #[test]
    fn hem_hold_keeps_the_underside_above_the_hem_line() {
        // hem line: the 1.5x underside (approved, no clipping) with 1.5 cm of room; up to 5x the
        // underside stays above it, and above 2.5 cm of room up to 10x
        let line = fixed(lucia(1.5));
        let mut last = f32::INFINITY;
        for s in [1.75, 2.0, 2.5, 3.0, 4.0, 5.0, 7.5, 10.0] {
            let c = lucia(s);
            let now = fixed(c);
            let room = if s <= 5.0 { 0.015 } else { 0.025 };
            assert!(now >= line - room, "{s}x: underside {now} vs hem line {line}");
            // it still moves down a little with size (no jump, no lift above the 1.5x place)
            assert!(now <= line + 1e-4 && now <= last + 1e-4, "{s}x: {now} (last {last})");
            last = now;
            // without the hold the underside crossed the line from 2x up (the reported clip)
            if s >= 2.0 {
                assert!(underside(c, false) < line - 0.015, "{s}x old underside {}", underside(c, false));
            }
        }
        // the move up is bounded: at most 5 cm at 5x, 7 cm at 10x
        assert!(hem_lift(lucia(5.0)) < 0.05 && hem_lift(lucia(10.0)) < 0.07);
        // the shape sliders keep working with it: lifting the chest leaves less to take back
        let mut lifted = lucia(5.0);
        lifted.steps = 5.0;
        assert!(hem_lift(lifted) < hem_lift(lucia(5.0)));
        let mut implant = lucia(5.0);
        implant.shape = 1.0 + 10.0 - f32::from(CSHAPE_DEF);
        assert!(fixed(implant) >= line - 0.015);
    }

    #[test]
    fn hem_hold_trades_down_for_forward() {
        let c = lucia(5.0);
        let m = (1.0 + c.g).powf(BONES[0].gain);
        let plain = [m.powf(BREAST[0]), m.powf(BREAST[1]), m.powf(BREAST[2])];
        let old = main_axes(plain, c, BONES[0].gain, BREAST[0], false);
        let new = main_axes(plain, c, BONES[0].gain, BREAST[0], true);
        assert!(new[0] < old[0] && new[1] > old[1] && new[2] == old[2]);
        // same volume
        assert!((new[0] * new[1] - old[0] * old[1]).abs() < 1e-4);
        // the lower bone holds most of its height and grows forward instead
        let (v, w) = hem_low(c.g, UNDER_SHARE);
        assert!(v < 1.0 && w > 1.0 && (w - 1.0 / v.sqrt()).abs() < 1e-6);
        // and every factor is finite and moves smoothly from 1 at the 1.5x size
        let r = hem_from();
        assert!((hem_trade(r + 1e-3, BONES[0].gain, BREAST[0]) - 1.0).abs() < 1e-3);
        assert!((hem_low(r + 1e-3, UNDER_SHARE).0 - 1.0).abs() < 1e-3);
        assert!(hem_lift(ChestNow { g: r + 1e-3, ..c }) < 1e-3);
        for g in [0.0, 0.5, 1.0, 2.0, 9.0] {
            assert!(hem_lift(ChestNow { g, ..c }).is_finite() && hem_trade(g, 0.62, 0.95).is_finite());
        }
    }

    #[test]
    fn body_axes_follow_the_rest_rotation() {
        let mut b = Bone { soft: true, hash: LOWER_BREAST[0], lower: true, counter: false, chain: vec![(None, QI)], own: (None, QI), rest: [0.1, -0.1, 1.2], zout: 1.0, spring: false, gain: 1.0, share: UNDER_SHARE, push: [0.0; 3], rot: None, pos: None, shape: EVEN, slot: 0, def: [1.0; 3] };
        // unrotated: root z is up, -y forward
        assert_eq!(body_axes(&b), Some((2, 1)));
        // turned 90 degrees about y: local x now points along root z (up)
        let h = std::f32::consts::FRAC_PI_4;
        b.own = (None, [0.0, -h.sin(), 0.0, h.cos()]);
        assert_eq!(body_axes(&b), Some((0, 1)));
        b.chain.clear();
        assert_eq!(body_axes(&b), None);
    }

    #[test]
    fn chest_pose_terms() {
        assert_eq!(chest_pose(0.0), (0.0, 0.0));
        assert_eq!(chest_pose(1.0), (1.0, 0.0));
        assert_eq!(chest_pose(-1.0), (0.0, 1.0));
        let (d, u) = chest_pose(0.3);
        assert!(d == 0.0 && u == 0.0);
    }

    #[test]
    fn steps_and_range() {
        assert_eq!(STEPS[ONE as usize], 1.0);
        assert_eq!(STEPS[0], 0.25);
        assert_eq!(STEPS[STEPS.len() - 1], 10.0);
        assert!(STEPS.windows(2).all(|w| w[0] < w[1]));
        assert!(STEPS.len() <= 16);
        assert_eq!(RESET, ACTIONS + 2 * N);
    }

    #[test]
    fn size_command_reports_the_step_it_stored() {
        // `size 0 200`: the top step is stored, and the answer is its factor (10x), not the
        // factor of step 200 wrapped round the table
        let top = size_step(0, 200);
        assert_eq!(usize::from(top), STEPS.len() - 1);
        assert_eq!(value(0, usize::from(top)), 10.0);
        assert_ne!(value(0, 200), 10.0, "what the answer used to show");
        assert_eq!(size_step(0, 3), 3);
        assert_eq!(usize::from(size_step(LIFT, 200)), LIFT_MAX);
        let (lo, hi, _) = range(N - 1);
        assert_eq!((usize::from(size_step(N - 1, 0)), usize::from(size_step(N - 1, 99))), (lo, hi));
    }

    #[test]
    fn scale_math() {
        let one = 1.0f32.to_bits();
        assert_eq!(scaled([one, one, one], [1.0; 3], [2.0; 3]), Some([2.0f32.to_bits(); 3]));
        assert_eq!(scaled([MARK, MARK, MARK], [1.0; 3], [0.5; 3]), Some([0.5f32.to_bits(); 3]));
        assert_eq!(scaled([0x7fc0_0000, MARK, MARK], [1.0; 3], [0.5; 3]), None);
        assert_eq!(scaled([f32::NAN.to_bits(), one, one], [1.0; 3], [2.0; 3]), None);
        assert_eq!(scaled([0.0f32.to_bits(), one, one], [1.0; 3], [2.0; 3]), None);
        assert_eq!(scaled([one, one, one], [1.0; 3], [100.0; 3]), Some([10.0f32.to_bits(); 3]));
    }

    #[test]
    fn settings_round_trip() {
        let m = parse("2fe5af54:4444444444d, 257e5bac:0123456789a,bad,00000000:5,deadbeef:44444444444");
        assert_eq!(m.len(), 2);
        assert_eq!(m[&0x2fe5_af54][10], 13);
        assert_eq!(m[&0x257e_5bac][3], 3);
        *STORE.lock().unwrap() = Some(m.clone());
        let line = to_settings();
        let back = parse(line.lines().next().unwrap().strip_prefix("body_sizes=").unwrap());
        assert_eq!(back, m);
        *STORE.lock().unwrap() = None;
    }

    #[test]
    fn face_settings_and_limits() {
        let m = face_parse("2fe5af54:95555555555,257e5bac:55555555555,00000000:9,deadbeef:c5f50000000");
        assert_eq!(m.len(), 2);
        assert_eq!(m[&0x2fe5_af54][0], 9);
        // lip width tops out at 1.5x, eyes at 1.35x, the bony parts at least 0.7x
        assert_eq!(m[&0xdead_beef][0], 12);
        assert_eq!(m[&0xdead_beef][2], FACE_HI[2] as u8);
        assert_eq!(m[&0xdead_beef][4], FACE_LO[4] as u8);
        *FSTORE.lock().unwrap() = Some(m.clone());
        let line = face_to_settings();
        assert_eq!(face_parse(line.trim().strip_prefix("face_sizes=").unwrap()), m);
        *FSTORE.lock().unwrap() = None;
        assert_eq!(FACE_STEPS[usize::from(FONE)], 1.0);
        assert_eq!(FACE_STEPS[face_step_for(0, 1.5)], 1.5);
        assert_eq!(FACE_STEPS[face_step_for(9, 3.0)], 1.35);
        assert_eq!(FACE_STEPS[face_step_for(5, 0.1)], 0.7);
        assert!(FACE_BONES.iter().all(|b| b.part < NF) && (0..NF).all(|p| FACE_BONES.iter().any(|b| b.part == p)));
        assert!((0..NF).all(|p| FACE_LO[p] <= usize::from(FONE) && usize::from(FONE) <= FACE_HI[p] && FACE_HI[p] < FACE_STEPS.len()));
    }

    #[test]
    fn face_amount_composes_parts() {
        let b = FaceBone { hash: 1, name: "t", uses: vec![(0, [0.4, 1.0, 1.0], [0.0, -0.006, 0.004]), (1, [0.4, 1.0, 1.0], [0.0, -0.006, 0.004])], scale: None, pos: None, chain: Vec::new(), own: QI, rest: [0.0; 3] };
        let mut f = [1.0; NF];
        assert_eq!(face_amount(&b, &f), ([1.0; 3], [0.0; 3]));
        f[0] = 1.5;
        let (s, d) = face_amount(&b, &f);
        assert!((s[1] - 1.5).abs() < 1e-6 && (d[1] + 0.003).abs() < 1e-6 && (d[2] - 0.002).abs() < 1e-6);
        f[1] = 2.0;
        let (s, _) = face_amount(&b, &f);
        assert!((s[1] - 3.0).abs() < 1e-6);
        // no rest chain: exponents stay on the bone's own axes
        assert_eq!(face_local_exp([1.0, 0.0, 0.5], &[], QI), [1.0, 0.0, 0.5]);
        // a 90 degree turn about z swaps x and y
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let e = face_local_exp([1.0, 0.0, 0.0], &[(None, [0.0, 0.0, h, h])], QI);
        assert!(e[0].abs() < 1e-5 && (e[1] - 1.0).abs() < 1e-5 && e[2].abs() < 1e-5);
    }

    #[test]
    fn stub_layout() {
        let c = stub(0x1122_3344_5566_7788, 0xaabb);
        assert_eq!(&c[2..10], &0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(&c[16..24], &EXPECT.to_le_bytes());
        assert_eq!(&c[24..26], &[0xff, 0x25]);
        assert_eq!(&c[30..38], &0xaabbu64.to_le_bytes());
    }

    #[test]
    fn entry_bytes_match_exe() {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW};
        let Some(exe) = std::env::var_os("WORLDSMITH_GAME_EXE") else { return };
        let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str()).chain([0]).collect();
        let h = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_IMAGE_RESOURCE) };
        assert!(!h.is_null());
        let base = h as u64 & !3;
        let got = read::<u64>(base + crate::build::BUILDS[0].offsets.skel_update);
        unsafe { windows_sys::Win32::Foundation::FreeLibrary(h) };
        assert_eq!(got, Some(EXPECT));
    }
}
