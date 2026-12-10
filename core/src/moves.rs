// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
//! Workout moves and held body poses.
//!
//! Game scenarios are used where the 1.0.2.1 scenario table has them (kneel_pushups_ground,
//! lying_ground_situps, lying_plank, stand_squats, stand_stretch_arms, sit_ground_meditate: all
//! members of the script scenario enum). Everything else is procedural: bodyscale's per-skeleton
//! hook calls `on_pose` before the update composes the skeleton, and this file rewrites the
//! rotation lanes (and the root's translation lane) of the main SKEL bones on top of the game's
//! own animation. Deltas are given in the body frame (x right, y forward, z up, entity space),
//! turned into each bone's local frame with the animated parent chain:
//! q' = P^-1 * D * P * q, P the parent's rotation in entity space.
//! Signs: about +x, a limb hanging down swings forward (hip / shoulder / elbow flexion +, knee -),
//! the spine bends forward with -, backward (arch) with +. Abduction is given outward-positive and
//! flipped per side. Body pitch -90 lies face down, +90 face up.
//! Lanes that held the "bone default" NaN are written back as that NaN when the move stops.

use crate::locate::Game;
use crate::mem::{ptr_ok, read};
use crate::scriptthread::{self as st, native};
use crate::perf::FastMap as HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use crate::log;
use crate::posetune;
use std::sync::{Mutex, RwLock};
use std::time::Instant;

const MARK: u32 = u32::MAX;
const TASK_START_SCENARIO_IN_PLACE_HASH: u64 = 0xEDD6_EAB0_ADB4_ABC9;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const TASK_STAND_STILL: u64 = 0x126C_E6A6_6E64_1EC1;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
/// TASK::SET_ANIM_RATE (ped, rate, bool), 4 cells, layout-guessed.
const SET_ANIM_RATE: u64 = 0xA694_87C4_11F1_0BD8;
const SET_PED_MOVE_RATE_OVERRIDE: u64 = 0x5AF5_C62E_F7A4_07F0;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
const CLEAR_PED_MOVE_RATE_OVERRIDE: u64 = 0xA61F_8F08_4BE6_748A;

// ---- bones -------------------------------------------------------------------------------
const NAMES: [&str; 21] = [
    "SKEL_ROOT", "SKEL_Pelvis", "SKEL_Spine_Root", "SKEL_Spine0", "SKEL_Spine1", "SKEL_Spine2", "SKEL_Spine3", "SKEL_Neck_1", "SKEL_Head",
    "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_R_Foot",
    "SKEL_L_Clavicle", "SKEL_L_UpperArm", "SKEL_L_Forearm", "SKEL_R_Clavicle", "SKEL_R_UpperArm", "SKEL_R_Forearm",
];
const NB: usize = NAMES.len();
const ROOT: usize = 0;
const PELVIS: usize = 1;
const SROOT: usize = 2;
const SPINE: [usize; 4] = [3, 4, 5, 6];
const NECK: usize = 7;
const THIGH: [usize; 2] = [9, 12];
const CALF: [usize; 2] = [10, 13];
const FOOT: [usize; 2] = [11, 14];
const UPPER: [usize; 2] = [16, 19];
const FORE: [usize; 2] = [17, 20];
/// Side sign for abduction: left (index 0) outward is +y rotation, right is -y.
const SIDE: [f32; 2] = [1.0, -1.0];

const fn joaat(s: &str) -> u32 {
    crate::actions::joaat(s)
}

#[derive(Clone)]
struct B {
    idx: u32,
    rot: Option<u64>,
    pos: Option<u64>,
    qdef: [f32; 4],
    tdef: [f32; 3],
    /// Ancestors (root first): rotation lane and rest rotation.
    chain: Vec<(u32, Option<u64>, [f32; 4])>,
}

struct Layout {
    bones: [Option<B>; NB],
}

// ---- moves and poses ---------------------------------------------------------------------
/// Body-frame deltas in degrees per bone: [flex about x, abduction/roll about y, twist about z].
/// For ROOT it is the whole-body turn. `lift` is the root shift in metres (entity space).
#[derive(Clone, Copy)]
struct Frame {
    r: [[f32; 3]; NB],
    lift: [f32; 3],
}
impl Frame {
    fn new() -> Self {
        Frame { r: [[0.0; 3]; NB], lift: [0.0; 3] }
    }
    fn flex(&mut self, b: usize, d: f32) -> &mut Self {
        self.r[b][0] += d;
        self
    }
    fn both(&mut self, b: [usize; 2], d: f32) -> &mut Self {
        self.r[b[0]][0] += d;
        self.r[b[1]][0] += d;
        self
    }
    fn abd(&mut self, b: [usize; 2], d: f32) -> &mut Self {
        self.r[b[0]][1] += SIDE[0] * d;
        self.r[b[1]][1] += SIDE[1] * d;
        self
    }
    fn spine(&mut self, d: f32) -> &mut Self {
        for s in SPINE {
            self.r[s][0] += d / 4.0;
        }
        self
    }
    fn body(&mut self, pitch: f32, roll: f32) -> &mut Self {
        self.r[ROOT][0] += pitch;
        self.r[ROOT][1] += roll;
        self
    }
    fn lift(&mut self, y: f32, z: f32) -> &mut Self {
        self.lift[1] += y;
        self.lift[2] += z;
        self
    }
    fn scaled(mut self, k: f32) -> Self {
        for r in self.r.iter_mut() {
            *r = r.map(|x| x * k);
        }
        self.lift = self.lift.map(|x| x * k);
        self
    }
}

/// 0..1..0 over one cycle.
fn wave(ph: f32) -> f32 {
    (1.0 - ph.cos()) * 0.5
}

/// Procedural workout moves: (devcmd name, label, cycles per second at 1x).
pub const MOVES: [(&str, &str, f32); 7] = [
    ("jacks", "Jumping jacks", 1.0),
    ("squats", "Squats", 0.4),
    ("calf", "Calf raises", 0.6),
    ("lunges", "Lunges (alternating)", 0.3),
    ("circles", "Arm circles", 0.8),
    ("pushups", "Push-ups", 0.45),
    ("situps", "Sit-ups", 0.4),
];

fn move_frame(m: usize, ph: f32) -> Frame {
    let s = wave(ph);
    let mut f = Frame::new();
    match m {
        0 => {
            f.abd(UPPER, 160.0 * s).abd(THIGH, 18.0 * s).lift(0.0, 0.08 * (ph * 2.0).sin().abs());
        }
        1 => {
            f.both(THIGH, 95.0 * s).both(CALF, -125.0 * s).both(FOOT, 30.0 * s).spine(-30.0 * s).both(UPPER, 90.0 * s).lift(-0.22 * s, -0.5 * s);
        }
        2 => {
            f.both(FOOT, -25.0 * s).lift(0.0, 0.07 * s);
        }
        3 => {
            // one leg per half cycle: the phase picks the side
            let lead = if (ph / std::f32::consts::TAU).fract() < 0.5 { 1 } else { 0 };
            let s = (ph * 2.0).sin().abs();
            let back = 1 - lead;
            f.flex(THIGH[lead], 80.0 * s).flex(CALF[lead], -85.0 * s).flex(FOOT[lead], 5.0 * s);
            f.flex(THIGH[back], -15.0 * s).flex(CALF[back], -85.0 * s).flex(FOOT[back], -40.0 * s);
            f.lift(0.0, -0.4 * s);
        }
        4 => {
            f.abd(UPPER, 85.0 + 20.0 * ph.cos()).both(UPPER, 25.0 * ph.sin());
        }
        5 => {
            f.body(-82.0, 0.0).lift(0.0, -0.62 - 0.2 * s).both(UPPER, 90.0 - 70.0 * s).both(FORE, 70.0 * s).abd(UPPER, 15.0);
        }
        _ => {
            f.body(90.0, 0.0).lift(0.0, -0.86).both(THIGH, 50.0).both(CALF, -100.0).both(FOOT, 30.0);
            f.flex(SROOT, -20.0 * s).spine(-60.0 * s).flex(NECK, -15.0 * s).both(UPPER, 150.0).both(FORE, 130.0).abd(UPPER, 35.0);
        }
    }
    f
}

/// Held poses: (devcmd name, label).
pub const POSES: [(&str, &str); 45] = [
    ("back_legs_up", "Lying on the back, legs raised"),
    ("face_down", "Lying face down"),
    ("side_leg", "Side-lying, leg lifted"),
    ("all_fours", "On all fours"),
    ("puppy", "Chest down, hips up (puppy pose)"),
    ("kneel_up", "Kneeling upright"),
    ("kneel_back", "Kneeling, sitting back"),
    ("straddle_arch", "Seated straddle, arched back"),
    ("deep_squat", "Deep squat"),
    ("lean_back", "Leaning far back"),
    ("bridge", "Back arch / bridge"),
    ("plank", "Plank"),
    ("cobra", "Cobra"),
    ("child", "Child's pose"),
    ("down_dog", "Downward dog"),
    ("splits", "Splits"),
    ("seated_wide", "Seated, legs wide"),
    ("forward_bend", "Standing forward bend"),
    ("arms_up", "Arms overhead stretch"),
    ("side_bend", "Standing side bend"),
    // poses4: everyday photo / Director poses, built from SPECS below (first guesses, tune live)
    ("arms_crossed", "Arms crossed"),
    ("hands_hips", "Hands on hips"),
    ("wave", "Wave (arm raised)"),
    ("salute", "Salute"),
    ("point", "Point forward"),
    ("thinking", "Thinking (hand to chin)"),
    ("lean_knee", "Foot up, leaning on the knee (needs a step)"),
    ("watch", "Look at watch"),
    ("shrug", "Shrug"),
    ("thumbs_up", "Thumbs up (arm only)"),
    ("peace", "Peace sign (arm only)"),
    ("cheer", "Cheering, arms up"),
    ("sit_cross", "Sitting cross-legged on the ground"),
    ("kneel_one", "Kneeling on one knee (proposal)"),
    ("stretch", "Stretch, arms forward"),
    ("hands_head", "Stretch, hands behind head"),
    ("rest_knees", "Bent over, hands on knees"),
    // director6: everyday sitting / crouching / standing poses; held above the floor by floor_clamp
    ("sit_ledge", "Sitting on a ledge or bench (seat about 0.45 m)"),
    ("sit_hug_knees", "Sitting on the ground, hugging the knees"),
    ("sit_lean_back", "Sitting on the ground, leaning back on the hands"),
    ("crouch", "Crouching on the heels"),
    ("lean_rail", "Forearms on a rail (rail about 1.1 m)"),
    ("phone_ear", "On the phone (hand to ear, arm only)"),
    ("hands_back", "Hands behind the back"),
    ("beckon", "Beckoning (come here)"),
];
/// POSES from this index on are director6's: their frame goes through `floor_clamp` every tick.
const D6_POSES: usize = 37;
/// POSES before this index have hand-written frames in `pose_frame`; the rest come from SPECS.
const LEGACY_POSES: usize = 20;

const GROUND: f32 = -0.86;
/// Splits root height: 12 cm above the lying floor, so the flat legs stay on top of the ground.
const SPLITS_Z: f32 = GROUND + 0.12;

/// The frame of pose `p` with poses.toml's tuning (director5) on top.
fn pose_frame(p: usize) -> Frame {
    let mut f = pose_frame_base(p);
    if let Some(e) = POSES.get(p) {
        tuned(e.0, &mut f);
    }
    f
}

fn pose_frame_base(p: usize) -> Frame {
    if p >= LEGACY_POSES {
        return spec_frame(POSES.get(p).map_or("", |e| e.0));
    }
    let mut f = Frame::new();
    match p {
        0 => {
            f.body(90.0, 0.0).lift(0.0, GROUND).both(THIGH, 90.0).both(CALF, -60.0).abd(THIGH, 35.0).abd(UPPER, 30.0);
        }
        1 => {
            f.body(-90.0, 0.0).lift(0.0, GROUND).both(UPPER, 160.0).abd(UPPER, 20.0).both(FORE, 40.0).abd(THIGH, 8.0);
        }
        2 => {
            f.body(0.0, 90.0).lift(0.0, -0.8).r[THIGH[0]][1] += 45.0;
            f.flex(UPPER[1], 160.0).flex(FORE[1], 60.0).flex(THIGH[1], 15.0).flex(CALF[1], -30.0);
        }
        3 => {
            f.body(-90.0, 0.0).lift(0.0, -0.5).both(THIGH, 90.0).both(CALF, -90.0).both(UPPER, 90.0);
        }
        4 => {
            f.body(-125.0, 0.0).lift(0.0, -0.5).both(THIGH, 125.0).both(CALF, -90.0).both(UPPER, 170.0).spine(15.0);
        }
        5 => {
            f.both(CALF, -90.0).both(FOOT, -40.0).lift(0.0, -0.45);
        }
        6 => {
            f.both(THIGH, 80.0).both(CALF, -160.0).both(FOOT, -40.0).lift(0.0, -0.72).spine(-10.0);
        }
        7 => {
            f.both(THIGH, 90.0).abd(THIGH, 45.0).lift(0.0, GROUND).spine(25.0).both(UPPER, -40.0).flex(NECK, 10.0);
        }
        8 => {
            f.both(THIGH, 120.0).both(CALF, -150.0).both(FOOT, 30.0).lift(-0.1, -0.7).spine(-20.0).both(UPPER, 60.0);
        }
        9 => {
            f.spine(40.0).flex(NECK, 10.0).abd(UPPER, 40.0).both(CALF, -15.0).lift(0.0, -0.05);
        }
        10 => {
            f.body(115.0, 0.0).lift(0.0, -0.55).both(THIGH, -25.0).both(CALF, -90.0).both(FOOT, 0.0).spine(10.0);
        }
        11 => {
            f.body(-80.0, 0.0).lift(0.0, -0.7).both(UPPER, 80.0).both(FORE, 90.0);
        }
        12 => {
            f.body(-90.0, 0.0).lift(0.0, GROUND).spine(40.0).flex(NECK, 10.0).both(UPPER, 40.0);
        }
        13 => {
            f.both(THIGH, 80.0).both(CALF, -160.0).both(FOOT, -40.0).lift(0.0, -0.72).spine(-100.0).both(UPPER, 170.0);
        }
        14 => {
            f.body(-135.0, 0.0).lift(0.15, -0.35).both(THIGH, 90.0).both(UPPER, 170.0);
        }
        15 => {
            // splits: -0.9 put the pelvis below the lying floor (GROUND) and the flat legs sank into
            // the sand in the catalog; the legs lie at thigh thickness above the floor
            f.flex(THIGH[1], 90.0).flex(THIGH[0], -90.0).lift(0.0, SPLITS_Z).abd(UPPER, 80.0);
        }
        16 => {
            f.both(THIGH, 90.0).abd(THIGH, 50.0).lift(0.0, GROUND).spine(-10.0).both(UPPER, 30.0);
        }
        17 => {
            f.spine(-100.0).both(UPPER, 100.0);
        }
        18 => {
            f.both(UPPER, 175.0).spine(10.0);
        }
        _ => {
            for s in SPINE {
                f.r[s][1] += 10.0;
            }
            f.abd(UPPER, 20.0).r[UPPER[1]][1] -= 150.0;
        }
    }
    f
}

// ---- poses4: data-driven everyday poses --------------------------------------------------
// Bone names, all from NAMES (a test checks every spec against it).
const LCL: &str = "SKEL_L_Clavicle";
const RCL: &str = "SKEL_R_Clavicle";
const LUA: &str = "SKEL_L_UpperArm";
const RUA: &str = "SKEL_R_UpperArm";
const LFA: &str = "SKEL_L_Forearm";
const RFA: &str = "SKEL_R_Forearm";
const LTH: &str = "SKEL_L_Thigh";
const RTH: &str = "SKEL_R_Thigh";
const LCA: &str = "SKEL_L_Calf";
const RCA: &str = "SKEL_R_Calf";
const RFO: &str = "SKEL_R_Foot";
const LFO: &str = "SKEL_L_Foot";
const NCK: &str = "SKEL_Neck_1";

/// A pose given as data: per bone [flex about x, out, swing] in degrees (body axes, same signs
/// as the hand-written poses). On _L_ / _R_ bones `out` (abduction, a hanging limb swings away
/// from the body) and `swing` (about the vertical, a forward-pointing limb swings away from the
/// body) are outward-positive and flipped per side; on centre bones they are raw y / z.
/// `spine` is the total spine bend split over the four spine bones (- forward, + arch back).
/// Every value is a first guess from the sign tests, not yet seen in game.
struct Spec {
    name: &'static str,
    bones: &'static [(&'static str, [f32; 3])],
    spine: f32,
    lift: [f32; 3],
}

const fn sp(name: &'static str, bones: &'static [(&'static str, [f32; 3])], spine: f32, lift_z: f32) -> Spec {
    Spec { name, bones, spine, lift: [0.0, 0.0, lift_z] }
}

/// Arm pieces reused below.
const HIP_L: [(&str, [f32; 3]); 2] = [(LUA, [-10.0, 40.0, 0.0]), (LFA, [0.0, -75.0, 0.0])];
const HIP_R: [(&str, [f32; 3]); 2] = [(RUA, [-10.0, 40.0, 0.0]), (RFA, [0.0, -75.0, 0.0])];

const SPECS: [Spec; 31] = [
    // poses (names match POSES)
    sp("arms_crossed", &[(LUA, [20.0, -8.0, 0.0]), (RUA, [20.0, -8.0, 0.0]), (LFA, [72.0, 0.0, -82.0]), (RFA, [66.0, 0.0, -82.0])], 0.0, 0.0),
    sp("hands_hips", &[HIP_L[0], HIP_L[1], HIP_R[0], HIP_R[1]], 0.0, 0.0),
    sp("wave", &[(RUA, [15.0, 95.0, 0.0]), (RFA, [0.0, 55.0, 0.0])], 0.0, 0.0),
    sp("salute", &[(RUA, [30.0, 75.0, 0.0]), (RFA, [0.0, 120.0, 0.0])], 0.0, 0.0),
    sp("point", &[(RUA, [88.0, -5.0, 0.0]), (RFA, [4.0, 0.0, 0.0])], 0.0, 0.0),
    sp("thinking", &[(RUA, [40.0, 0.0, -15.0]), (RFA, [115.0, 0.0, -15.0]), (LUA, [15.0, -8.0, 0.0]), (LFA, [75.0, 0.0, -80.0]), (NCK, [-8.0, 0.0, 0.0])], 0.0, 0.0),
    sp("lean_knee", &[(RTH, [75.0, 0.0, 0.0]), (RCA, [-75.0, 0.0, 0.0]), (RUA, [55.0, 0.0, 0.0]), (RFA, [25.0, 0.0, 0.0]), HIP_L[0], HIP_L[1]], -25.0, 0.0),
    sp("watch", &[(LUA, [35.0, -5.0, -10.0]), (LFA, [60.0, 0.0, -70.0]), (NCK, [-20.0, 0.0, 0.0])], -5.0, 0.0),
    sp("shrug", &[(LCL, [0.0, 12.0, 0.0]), (RCL, [0.0, 12.0, 0.0]), (LUA, [5.0, 15.0, 0.0]), (RUA, [5.0, 15.0, 0.0]), (LFA, [75.0, 0.0, 35.0]), (RFA, [75.0, 0.0, 35.0])], 0.0, 0.0),
    sp("thumbs_up", &[(RUA, [25.0, 8.0, 0.0]), (RFA, [70.0, 0.0, 0.0])], 0.0, 0.0),
    sp("peace", &[(RUA, [60.0, 35.0, 0.0]), (RFA, [70.0, 0.0, -20.0])], 0.0, 0.0),
    sp("cheer", &[(LUA, [10.0, 150.0, 0.0]), (RUA, [10.0, 150.0, 0.0]), (LFA, [0.0, 10.0, 0.0]), (RFA, [0.0, 10.0, 0.0]), (NCK, [10.0, 0.0, 0.0])], 6.0, 0.0),
    sp("sit_cross", &[(LTH, [88.0, 0.0, 45.0]), (RTH, [88.0, 0.0, 45.0]), (LCA, [0.0, 0.0, -135.0]), (RCA, [0.0, 0.0, -135.0]), (LUA, [30.0, 0.0, 0.0]), (RUA, [30.0, 0.0, 0.0]), (LFA, [35.0, 0.0, 0.0]), (RFA, [35.0, 0.0, 0.0])], -10.0, GROUND),
    sp("kneel_one", &[(LTH, [90.0, 0.0, 0.0]), (LCA, [-90.0, 0.0, 0.0]), (RCA, [-90.0, 0.0, 0.0]), (RFO, [-30.0, 0.0, 0.0]), (RUA, [65.0, 0.0, 0.0]), (RFA, [20.0, 0.0, 0.0]), (LUA, [35.0, 0.0, 0.0]), (LFA, [45.0, 0.0, 0.0])], 0.0, -0.45),
    sp("stretch", &[(LUA, [90.0, 0.0, -8.0]), (RUA, [90.0, 0.0, -8.0])], -8.0, 0.0),
    sp("hands_head", &[(LUA, [-10.0, 130.0, 0.0]), (RUA, [-10.0, 130.0, 0.0]), (LFA, [0.0, 120.0, 0.0]), (RFA, [0.0, 120.0, 0.0]), (NCK, [5.0, 0.0, 0.0])], 5.0, 0.0),
    sp("rest_knees", &[(LTH, [25.0, 0.0, 0.0]), (RTH, [25.0, 0.0, 0.0]), (LCA, [-30.0, 0.0, 0.0]), (RCA, [-30.0, 0.0, 0.0]), (LFO, [5.0, 0.0, 0.0]), (RFO, [5.0, 0.0, 0.0]), (LUA, [45.0, 0.0, 0.0]), (RUA, [45.0, 0.0, 0.0])], -35.0, -0.06),
    // director6 (lift: root height so the lowest point of the floor model below sits on the ground)
    sp("sit_ledge", &[(LTH, [90.0, 0.0, 0.0]), (RTH, [90.0, 0.0, 0.0]), (LCA, [-90.0, 0.0, 0.0]), (RCA, [-90.0, 0.0, 0.0]), (LUA, [20.0, 0.0, 0.0]), (RUA, [20.0, 0.0, 0.0]), (LFA, [40.0, 0.0, 0.0]), (RFA, [40.0, 0.0, 0.0])], -5.0, -0.42),
    sp("sit_hug_knees", &[(LTH, [130.0, 0.0, 0.0]), (RTH, [130.0, 0.0, 0.0]), (LCA, [-165.0, 0.0, 0.0]), (RCA, [-165.0, 0.0, 0.0]), (LUA, [60.0, -10.0, 0.0]), (RUA, [60.0, -10.0, 0.0]), (LFA, [70.0, 0.0, -20.0]), (RFA, [70.0, 0.0, -20.0]), (NCK, [-10.0, 0.0, 0.0])], -25.0, -0.82),
    sp("sit_lean_back", &[(LTH, [90.0, 0.0, 0.0]), (RTH, [90.0, 0.0, 0.0]), (LUA, [-53.0, 10.0, 0.0]), (RUA, [-53.0, 10.0, 0.0]), (NCK, [-10.0, 0.0, 0.0])], 30.0, -0.87),
    sp("crouch", &[(LTH, [120.0, 0.0, 0.0]), (RTH, [120.0, 0.0, 0.0]), (LCA, [-150.0, 0.0, 0.0]), (RCA, [-150.0, 0.0, 0.0]), (LFO, [30.0, 0.0, 0.0]), (RFO, [30.0, 0.0, 0.0]), (LUA, [45.0, 0.0, 0.0]), (RUA, [45.0, 0.0, 0.0]), (LFA, [30.0, 0.0, 0.0]), (RFA, [30.0, 0.0, 0.0])], -20.0, -0.72),
    sp("lean_rail", &[(LUA, [70.0, 0.0, -10.0]), (RUA, [70.0, 0.0, -10.0]), (LFA, [60.0, 0.0, -30.0]), (RFA, [60.0, 0.0, -30.0]), (NCK, [10.0, 0.0, 0.0])], -25.0, 0.0),
    sp("phone_ear", &[(RUA, [35.0, 25.0, 0.0]), (RFA, [135.0, 0.0, -10.0]), (NCK, [0.0, 0.0, 0.0])], 0.0, 0.0),
    sp("hands_back", &[(LUA, [-25.0, 5.0, 0.0]), (RUA, [-25.0, 5.0, 0.0]), (LFA, [20.0, 0.0, -80.0]), (RFA, [20.0, 0.0, -80.0])], 0.0, 0.0),
    sp("beckon", &[(RUA, [70.0, 10.0, 0.0]), (RFA, [80.0, 0.0, 0.0])], 0.0, 0.0),
    // group-only roles
    sp("huddle_lean", &[(LUA, [60.0, 70.0, 0.0]), (RUA, [60.0, 70.0, 0.0]), (LFA, [0.0, 0.0, -30.0]), (RFA, [0.0, 0.0, -30.0]), (NCK, [-15.0, 0.0, 0.0]), (LTH, [15.0, 0.0, 0.0]), (RTH, [15.0, 0.0, 0.0]), (LCA, [-25.0, 0.0, 0.0]), (RCA, [-25.0, 0.0, 0.0])], -30.0, -0.04),
    sp("shoulder_both", &[(LUA, [-15.0, 90.0, 0.0]), (RUA, [-15.0, 90.0, 0.0]), (LFA, [0.0, -20.0, 0.0]), (RFA, [0.0, -20.0, 0.0])], 0.0, 0.0),
    sp("shoulder_l", &[(LUA, [-15.0, 90.0, 0.0]), (LFA, [0.0, -20.0, 0.0]), HIP_R[0], HIP_R[1]], 0.0, 0.0),
    sp("shoulder_r", &[(RUA, [-15.0, 90.0, 0.0]), (RFA, [0.0, -20.0, 0.0]), HIP_L[0], HIP_L[1]], 0.0, 0.0),
    sp("cheer_one", &[(RUA, [10.0, 160.0, 0.0]), HIP_L[0], HIP_L[1]], 0.0, 0.0),
    sp("kneel_team", &[(LTH, [90.0, 0.0, 0.0]), (LCA, [-90.0, 0.0, 0.0]), (RCA, [-90.0, 0.0, 0.0]), (RFO, [-30.0, 0.0, 0.0]), (LUA, [40.0, 0.0, 0.0]), (LFA, [50.0, 0.0, -20.0]), HIP_R[0], HIP_R[1]], 0.0, -0.45),
];

/// poses4 group roles: per new group (GROUPS index - LEGACY_GROUPS), per role (spec, bounce m).
const GROUP_ROLES: [[(&str, f32); 4]; 5] = [
    [("hands_hips", 0.0), ("arms_crossed", 0.0), ("thumbs_up", 0.0), ("peace", 0.0)],
    [("huddle_lean", 0.0), ("huddle_lean", 0.0), ("huddle_lean", 0.0), ("huddle_lean", 0.0)],
    [("shoulder_r", 0.0), ("shoulder_both", 0.0), ("shoulder_both", 0.0), ("shoulder_l", 0.0)],
    [("cheer", 0.05), ("cheer_one", 0.05), ("cheer", 0.05), ("cheer", 0.05)],
    [("hands_hips", 0.0), ("kneel_team", 0.0), ("kneel_team", 0.0), ("arms_crossed", 0.0)],
];

fn side_of(bone: &str) -> f32 {
    if bone.contains("_L_") {
        SIDE[0]
    } else if bone.contains("_R_") {
        SIDE[1]
    } else {
        1.0
    }
}

/// The Frame for a SPECS entry; an unknown spec or bone name adds nothing.
fn spec_frame(name: &str) -> Frame {
    let mut f = Frame::new();
    let Some(s) = SPECS.iter().find(|s| s.name == name) else { return f };
    for &(bone, d) in s.bones {
        let Some(i) = NAMES.iter().position(|n| *n == bone) else { continue };
        let k = side_of(bone);
        f.r[i][0] += d[0];
        f.r[i][1] += k * d[1];
        f.r[i][2] += k * d[2];
    }
    if s.spine != 0.0 {
        f.spine(s.spine);
    }
    f.lift = s.lift;
    f
}

// ---- director6: floor model ----------------------------------------------------------------
// A side-on stick figure in entity space, metres above the ground the ped stands on (root lift 0
// = standing). Only good for an upright body (no ROOT pitch / roll; those poses return None).
// Lengths are human-sized guesses: hip joint 0.97 m, thigh 0.45, shin 0.45, ankle 0.07 above the
// sole, kneecap 0.05, buttocks 0.10 below the hip joint, hip to shoulder 0.50, upper arm 0.30,
// forearm + hand 0.28. Abduction ("out") shortens a limb's drop by cos(out); twist is ignored.
const HIP_Z: f32 = 0.97;
const THIGH_LEN: f32 = 0.45;
const SHIN_LEN: f32 = 0.45;
const ANKLE_Z: f32 = 0.07;
const KNEE_R: f32 = 0.05;
const SEAT: f32 = 0.10;
const TORSO: f32 = 0.50;
const UPPER_LEN: f32 = 0.30;
const FORE_LEN: f32 = 0.28;

/// Lowest point (sole, knee, buttocks, hand) of a frame above the ground, metres; None when the
/// whole body is pitched or rolled (lying poses: the model does not cover them).
fn lowest(f: &Frame) -> Option<f32> {
    if f.r[ROOT][0].abs() > 1.0 || f.r[ROOT][1].abs() > 1.0 {
        return None;
    }
    let c = |d: f32| d.to_radians().cos();
    let hip = HIP_Z + f.lift[2];
    let mut low = hip - SEAT;
    for s in 0..2 {
        let (t, k) = (f.r[THIGH[s]], f.r[CALF[s]]);
        let out = c(t[1]);
        let knee = hip - THIGH_LEN * c(t[0]) * out;
        let ankle = knee - SHIN_LEN * c(t[0] + k[0]) * out;
        low = low.min(knee - KNEE_R).min(ankle - ANKLE_Z);
    }
    // spine bend: sum of the four spine x lanes, - forward; an arm's world angle from straight
    // down (forward +) is its flex plus the spine bend
    let bend: f32 = SPINE.iter().map(|&b| f.r[b][0]).sum();
    let shoulder = hip + TORSO * c(bend);
    for s in 0..2 {
        let (u, fo) = (f.r[UPPER[s]], f.r[FORE[s]]);
        let a = u[0] + bend;
        let elbow = shoulder - UPPER_LEN * c(a) * c(u[1]);
        let hand = elbow - FORE_LEN * c(a + fo[0]) * c(u[1] + fo[1]);
        low = low.min(hand);
    }
    Some(low)
}

/// Raises the root so no modelled point is below the ground; never lowers it. Lying (pitched)
/// frames are left alone. Returns how far it raised (metres).
fn floor_clamp(f: &mut Frame) -> f32 {
    match lowest(f) {
        Some(z) if z.is_finite() && z < 0.0 => {
            let up = (-z).min(1.5);
            f.lift[2] += up;
            up
        }
        _ => 0.0,
    }
}

// ---- director5: poses.toml (live tuning without a rebuild) ---------------------------------
/// Tunes read from mods\worldsmith\poses.toml. The hook only try-reads it (a reload in progress
/// leaves that frame untuned).
static TUNES: RwLock<Vec<posetune::Tune>> = RwLock::new(Vec::new());
/// (modified time, length) of poses.toml when it was last read; None = never read / no file.
static TUNE_STAMP: Mutex<Option<(Option<std::time::SystemTime>, u64)>> = Mutex::new(None);
static TUNE_REPORT: Mutex<String> = Mutex::new(String::new());

/// A pose (POSES) or group role (SPECS) name poses.toml may tune.
fn tunable(name: &str) -> bool {
    POSES.iter().any(|e| e.0 == name) || SPECS.iter().any(|s| s.name == name)
}

fn side_at(i: usize) -> f32 {
    NAMES.get(i).map_or(1.0, |n| side_of(n))
}

/// Puts a tune over a frame: spine first (the x lane of the four spine bones), then each listed
/// bone replaced (so a listed spine bone wins), then lift. Values are taken as at intensity 1.
fn apply_tune(f: &mut Frame, t: &posetune::Tune) {
    if let Some(sp) = t.spine {
        for s in SPINE {
            f.r[s][0] = sp / 4.0;
        }
    }
    for &(i, d) in &t.bones {
        if i < NB {
            let k = side_at(i);
            f.r[i] = [d[0], k * d[1], k * d[2]];
        }
    }
    for (a, v) in t.lift.iter().enumerate() {
        if let Some(v) = v {
            f.lift[a] = *v;
        }
    }
}

fn tuned(name: &str, f: &mut Frame) {
    let Ok(t) = TUNES.try_read() else { return };
    if let Some(t) = t.iter().find(|t| t.name == name) {
        apply_tune(f, t);
    }
}

/// Reads poses.toml again when it changed since the last read (or `force`). Returns a report
/// when it was read (or found gone), None when nothing changed.
fn reload_tunes(force: bool) -> Option<String> {
    let path = crate::log::beside("poses.toml")?;
    let stamp = std::fs::metadata(&path).ok().map(|m| (m.modified().ok(), m.len()));
    {
        let mut last = TUNE_STAMP.lock().unwrap();
        if !force && *last == stamp {
            return None;
        }
        *last = stamp;
    }
    let r = match std::fs::read_to_string(&path) {
        Ok(text) => {
            let (t, warn) = posetune::parse(&text, tunable, &NAMES);
            let n = t.len();
            *TUNES.write().unwrap_or_else(|e| e.into_inner()) = t;
            let mut r = format!("poses.toml: {n} pose(s) tuned");
            if !warn.is_empty() {
                r += &format!("; skipped {}: {}", warn.len(), warn.iter().take(8).cloned().collect::<Vec<_>>().join("; "));
            }
            r
        }
        Err(_) => {
            TUNES.write().unwrap_or_else(|e| e.into_inner()).clear();
            "no poses.toml (built-in angles)".into()
        }
    };
    log!("moves: {r}");
    *TUNE_REPORT.lock().unwrap() = r.clone();
    Some(r)
}

/// A pose or role as a poses.toml table (current values, tuning included, intensity 1).
fn dump(name: &str) -> Option<String> {
    let f = match POSES.iter().position(|e| e.0 == name) {
        Some(p) => pose_frame(p),
        None if SPECS.iter().any(|s| s.name == name) => {
            let mut f = spec_frame(name);
            tuned(name, &mut f);
            f
        }
        None => return None,
    };
    Some(posetune::format(name, &NAMES, &f.r, side_at, 0.0, f.lift))
}

/// Intensity as every entry point stores it: 0..=1.5, NaN gives 0.
pub fn safe_k(k: f32) -> f32 {
    if k.is_nan() { 0.0 } else { k.clamp(0.0, 1.5) }
}

// ---- state -------------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Move(usize),
    Pose(usize),
    /// Group activity, role.
    Group(usize, usize),
}

struct Run {
    what: What,
    /// Intensity 0..=1.5 (poses; moves use 1).
    k: f32,
    speed: f32,
    sway: bool,
    phase: f32,
    at: Instant,
    stopping: bool,
    /// lane address -> (original, written)
    wrote: HashMap<u64, ([u32; 4], [u32; 4])>,
    /// Model info of the ped when the run started, to tell it from a ped that took its pool slot.
    model: Option<u64>,
}

/// Whether the run of `p` survives the clean up when `ped` starts one: it is `ped` itself, or
/// `there` says that ped is still in the game and still the one recorded with `model`.
fn keep_run(p: u64, ped: u64, model: Option<u64>, there: impl Fn(u64, Option<u64>) -> bool) -> bool {
    p == ped || there(p, model)
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static RUNS: Mutex<Option<HashMap<u64, Run>>> = Mutex::new(None);
static LAYOUTS: Mutex<Option<HashMap<u64, Layout>>> = Mutex::new(None);
static REPORT: Mutex<String> = Mutex::new(String::new());

pub const SPEEDS: [f32; 10] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
pub const INTENSITIES: [f32; 7] = [0.25, 0.5, 0.75, 1.0, 1.15, 1.3, 1.5];
pub static SPEED: AtomicUsize = AtomicUsize::new(3);
pub static INTENSITY: AtomicUsize = AtomicUsize::new(3);
pub static SWAY: AtomicBool = AtomicBool::new(false);
/// The ped the menu started something on (ped pointer).
static MINE: AtomicU64 = AtomicU64::new(0);

fn speed() -> f32 {
    SPEEDS[SPEED.load(Ordering::Relaxed).min(SPEEDS.len() - 1)]
}
fn intensity() -> f32 {
    INTENSITIES[INTENSITY.load(Ordering::Relaxed).min(INTENSITIES.len() - 1)]
}

// ---- public API (Director mode and the menu) ---------------------------------------------
/// Starts a held pose on a ped (entity pointer) at intensity 0..=1.5. The ped is frozen in place
/// while it holds. Replaces whatever pose or move the ped had.
pub fn pose_start(g: &Game, ped: u64, name: &str, k: f32) -> Result<(), String> {
    let p = POSES.iter().position(|e| e.0 == name).ok_or_else(|| format!("no pose {name}"))?;
    start(g, ped, What::Pose(p), k, speed(), SWAY.load(Ordering::Relaxed))
}

/// Changes intensity, sway speed and sway of a ped's running pose or move; None keeps a value.
pub fn pose_set(ped: u64, k: Option<f32>, speed: Option<f32>, sway: Option<bool>) -> bool {
    let mut r = RUNS.lock().unwrap();
    let Some(run) = r.as_mut().and_then(|m| m.get_mut(&ped)) else { return false };
    if let Some(k) = k.filter(|k| k.is_finite()) {
        run.k = safe_k(k);
    }
    if let Some(s) = speed.filter(|s| s.is_finite()) {
        run.speed = s.clamp(0.25, 3.0);
    }
    if let Some(w) = sway {
        run.sway = w;
    }
    true
}

/// Ends the pose or move on a ped: the bones go back to the game's animation, the ped is unfrozen.
pub fn pose_stop(g: &Game, ped: u64) {
    let had = {
        let mut r = RUNS.lock().unwrap();
        r.as_mut().and_then(|m| m.get_mut(&ped)).map(|run| run.stopping = true).is_some()
    };
    if had {
        // the hook restores the lanes on the next update; drop the entry if it never comes
        std::thread::sleep(std::time::Duration::from_millis(150));
        if let Some(m) = RUNS.lock().unwrap().as_mut() {
            m.remove(&ped);
            ACTIVE.store(!m.is_empty(), Ordering::SeqCst);
        }
        unfreeze(g, ped);
    }
}

/// The ped is gone: drop its pose entry without touching it (pose_stop would unfreeze a stale
/// entity address through handle_of).
pub fn pose_forget(ped: u64) {
    if let Some(m) = RUNS.lock().unwrap().as_mut() {
        m.remove(&ped);
        ACTIVE.store(!m.is_empty(), Ordering::SeqCst);
    }
}

/// What a ped is doing now, if anything.
pub fn pose_of(ped: u64) -> Option<(What, f32)> {
    RUNS.lock().unwrap().as_ref()?.get(&ped).map(|r| (r.what, r.k))
}

fn start(g: &Game, ped: u64, what: What, k: f32, speed: f32, sway: bool) -> Result<(), String> {
    if !ptr_ok(ped) || !k.is_finite() || !speed.is_finite() {
        return Err("bad ped or value".into());
    }
    crate::bodyscale::ensure_pose_hook(g);
    let _ = reload_tunes(false);
    if !crate::bodyscale::hooked() {
        return Err("skeleton hook not installed".into());
    }
    // entries of peds that are gone (deleted or despawned while posing) are never seen by the
    // hook again, so stopping never drops them: they would keep ACTIVE on and pose whatever ped
    // the game later puts at the same address (same pool slot check and model as the Director)
    if let Some(m) = RUNS.lock().unwrap().as_mut() {
        m.retain(|&p, run| keep_run(p, ped, run.model, crate::director::still_there));
    }
    // a running entry for this ped gets its lanes restored first
    if RUNS.lock().unwrap().as_ref().is_some_and(|m| m.contains_key(&ped)) {
        pose_stop(g, ped);
    }
    freeze(g, ped, speed);
    let run = Run { what, k: safe_k(k), speed: speed.clamp(0.25, 3.0), sway, phase: 0.0, at: Instant::now(), stopping: false, wrote: HashMap::default(), model: crate::director::archetype(ped) };
    RUNS.lock().unwrap().get_or_insert_with(HashMap::default).insert(ped, run);
    ACTIVE.store(true, Ordering::SeqCst);
    Ok(())
}

fn cell(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn freeze(g: &Game, ped: u64, speed: f32) {
    let base = g.base;
    st::call(move || {
        let h = st::handle_of(base, ped);
        let c = |id: u64, rest: &[u64]| {
            native(id, &[&h[..], rest].concat());
        };
        c(CLEAR_PED_TASKS, &[1, 0]);
        c(TASK_STAND_STILL, &[0xffff_ffff]);
        c(FREEZE_ENTITY_POSITION, &[1]);
        c(SET_ANIM_RATE, &[cell(speed), 0]);
    });
}

fn unfreeze(g: &Game, ped: u64) {
    let base = g.base;
    st::call(move || {
        let h = st::handle_of(base, ped);
        let c = |id: u64, rest: &[u64]| {
            native(id, &[&h[..], rest].concat());
        };
        c(FREEZE_ENTITY_POSITION, &[0]);
        c(CLEAR_PED_TASKS, &[1, 0]);
        c(SET_ANIM_RATE, &[cell(1.0), 0]);
    });
}

/// Applies the speed slider to the game's own animation on a ped (scenarios).
fn rate(g: &Game, ped: u64, s: f32) {
    let base = g.base;
    st::call(move || {
        let h = st::handle_of(base, ped);
        native(SET_ANIM_RATE, &[h[0], h[1], cell(s), 0]);
        if (s - 1.0).abs() < 1e-3 {
            native(CLEAR_PED_MOVE_RATE_OVERRIDE, &h);
        } else {
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], cell(s)]);
        }
    });
}


// ---- group activities --------------------------------------------------------------------
/// Group activities for 2..=4 people: (devcmd name, label, roles, cycles per second at 1x,
/// per role [right m, forward m, up m, heading offset deg] from role 0 (you)).
pub const GROUPS: [(&str, &str, usize, f32, [[f32; 4]; 4]); 23] = [
    ("volleyball", "Beach volleyball: set, spike, bump", 4, 0.5, [[0.0, 0.0, 0.0, 0.0], [1.6, 0.4, 0.0, 0.0], [0.0, 6.0, 0.0, 180.0], [1.6, 6.0, 0.0, 180.0]]),
    ("frisbee", "Frisbee throw and catch", 2, 0.4, [[0.0; 4], [0.0, 8.0, 0.0, 180.0], [0.0; 4], [0.0; 4]]),
    ("tug", "Tug of war", 4, 0.3, [[0.0; 4], [0.0, -0.8, 0.0, 0.0], [0.0, 3.0, 0.0, 180.0], [0.0, 3.8, 0.0, 180.0]]),
    ("photo", "Group photo (arms around, peace signs)", 4, 0.2, [[0.0; 4], [0.55, 0.0, 0.0, 0.0], [1.1, 0.0, 0.0, 0.0], [1.65, 0.0, 0.0, 0.0]]),
    ("pyramid", "Cheer pyramid", 3, 0.2, [[0.0; 4], [0.8, 0.0, 0.0, 0.0], [0.4, -0.1, 0.95, 0.0], [0.0; 4]]),
    ("piggyback", "Piggyback", 2, 0.3, [[0.0; 4], [0.0, -0.28, 0.35, 0.0], [0.0; 4], [0.0; 4]]),
    ("fireman", "Fireman's carry", 2, 0.3, [[0.0; 4], [0.05, 0.05, 0.62, 90.0], [0.0; 4], [0.0; 4]]),
    ("dance_lift", "Dance partner lift and spin", 2, 0.25, [[0.0; 4], [0.0, 0.3, 0.55, 180.0], [0.0; 4], [0.0; 4]]),
    ("high_five", "High five", 2, 0.6, [[0.0; 4], [0.0, 0.9, 0.0, 180.0], [0.0; 4], [0.0; 4]]),
    ("chest_bump", "Chest bump", 2, 0.6, [[0.0; 4], [0.0, 0.7, 0.0, 180.0], [0.0; 4], [0.0; 4]]),
    ("circle_dance", "Circle dance", 4, 0.5, [[0.0; 4], [0.8, 0.8, 0.0, 90.0], [0.0, 1.6, 0.0, 180.0], [-0.8, 0.8, 0.0, -90.0]]),
    ("sunbathe", "Sunbathing side by side", 4, 0.1, [[0.0; 4], [0.8, 0.0, 0.0, 0.0], [1.6, 0.0, 0.0, 0.0], [2.4, 0.0, 0.0, 0.0]]),
    ("ball_toss", "Beach ball toss", 4, 0.5, [[0.0; 4], [0.0, 4.0, 0.0, 180.0], [2.0, 2.0, 0.0, 90.0], [-2.0, 2.0, 0.0, -90.0]]),
    ("chicken_fight", "Chicken fight (shoulder ride)", 4, 0.4, [[0.0; 4], [0.0, -0.05, 0.75, 0.0], [0.0, 1.4, 0.0, 180.0], [0.0, 1.45, 0.75, 180.0]]),
    ("leapfrog", "Leapfrog", 2, 0.3, [[0.0; 4], [0.0, -0.7, 0.45, 0.0], [0.0; 4], [0.0; 4]]),
    ("back_to_back", "Partner stretch: seated back-to-back pull", 2, 0.25, [[0.0; 4], [0.0, -0.45, 0.0, 180.0], [0.0; 4], [0.0; 4]]),
    ("hamstring", "Partner stretch: assisted hamstring", 2, 0.2, [[0.0; 4], [0.15, -0.35, 0.0, 180.0], [0.0; 4], [0.0; 4]]),
    ("trust_fall", "Trust fall", 2, 0.25, [[0.0; 4], [0.0, -1.0, 0.0, 0.0], [0.0; 4], [0.0; 4]]),
    // poses4 (roles in GROUP_ROLES; headings turn the outer people toward a camera ~4 m ahead of you)
    ("lineup", "Group photo line-up (staggered, face the way you face)", 4, 0.15, [[0.0; 4], [0.7, -0.25, 0.0, 9.0], [-0.7, -0.25, 0.0, -9.0], [1.4, -0.5, 0.0, 17.0]]),
    ("huddle", "Huddle", 4, 0.2, [[0.0; 4], [0.55, 0.55, 0.0, 90.0], [0.0, 1.1, 0.0, 180.0], [-0.55, 0.55, 0.0, -90.0]]),
    ("shoulder_line", "Arm-over-shoulder line", 4, 0.2, [[0.0; 4], [0.55, 0.0, 0.0, 0.0], [1.1, 0.0, 0.0, 0.0], [1.65, 0.0, 0.0, 0.0]]),
    ("cheer_crowd", "Cheering crowd", 4, 1.0, [[0.0; 4], [0.9, -0.2, 0.0, 5.0], [-0.9, -0.2, 0.0, -5.0], [0.4, -0.9, 0.0, 0.0]]),
    ("team_photo", "Team photo (front row kneeling)", 4, 0.15, [[0.0; 4], [-0.1, 0.75, 0.0, 0.0], [0.8, 0.75, 0.0, 0.0], [0.7, 0.0, 0.0, 0.0]]),
];
/// GROUPS before this index have hand-written frames in `group_frame`; the rest use GROUP_ROLES.
const LEGACY_GROUPS: usize = 18;

fn group_frame(gi: usize, role: usize, ph: f32) -> Frame {
    let s = wave(ph);
    if gi >= LEGACY_GROUPS {
        let Some(roles) = GROUP_ROLES.get(gi - LEGACY_GROUPS) else { return Frame::new() };
        let (spec, bounce) = roles[role.min(3)];
        let mut f = spec_frame(spec);
        tuned(spec, &mut f);
        f.lift[2] += bounce * s;
        return f;
    }
    let sn = ph.sin();
    let mut f = Frame::new();
    let carry = |f: &mut Frame| {
        f.both(THIGH, 80.0).abd(THIGH, 30.0).both(CALF, -90.0).both(UPPER, 90.0).both(FORE, 60.0);
    };
    match (gi, role) {
        (0, 0) => { f.both(UPPER, 160.0).both(FORE, 40.0).both(CALF, -30.0 * s).both(THIGH, 20.0 * s).lift(0.0, -0.08 * s); }
        (0, 1) => { f.flex(UPPER[1], 175.0).flex(UPPER[0], 60.0).spine(15.0 * s).lift(0.0, 0.25 * s); }
        (0, _) => { f.both(UPPER, 60.0).abd(UPPER, -10.0).both(THIGH, 50.0).both(CALF, -70.0).both(FOOT, 20.0).spine(-15.0).lift(0.0, -0.2 - 0.05 * s); }
        (1, 0) | (12, 0) | (12, 2) => { f.r[SPINE[1]][2] += 30.0 * sn; f.flex(UPPER[1], 70.0 + 50.0 * s).abd(UPPER, 20.0); }
        (1, _) | (12, _) => { f.both(UPPER, 100.0 + 40.0 * s).abd(UPPER, 10.0).both(CALF, -15.0 * s).lift(0.0, -0.03 * s); }
        (2, _) => { f.spine(35.0 + 5.0 * sn).both(UPPER, 80.0).both(FORE, 20.0).both(THIGH, 40.0).both(CALF, -55.0).both(FOOT, 15.0).lift(-0.15, -0.15); }
        (3, r) => {
            // inner arms over the neighbours' shoulders, the outer arm of each end throws a peace sign
            if r > 0 { f.abd([UPPER[0], UPPER[0]], 50.0).flex(FORE[0], 30.0); }
            if r < 3 { f.r[UPPER[1]][1] -= 100.0; f.flex(FORE[1], 30.0); }
            if r == 0 { f.flex(UPPER[0], 100.0).flex(FORE[0], 120.0); }
            if r == 3 { f.r[UPPER[1]][1] = 0.0; f.flex(UPPER[1], 100.0).flex(FORE[1], 120.0); }
            f.spine(3.0 * sn);
        }
        (4, 2) => { f.abd(UPPER, 145.0 + 10.0 * sn); }
        (4, _) => { f.both(THIGH, 70.0).both(CALF, -80.0).both(FOOT, 10.0).abd(THIGH, 20.0).both(UPPER, 160.0).lift(0.0, -0.25); }
        (5, 0) | (13, 0) | (13, 2) => { f.both(UPPER, -30.0).both(FORE, 90.0).spine(-10.0).both(CALF, -10.0); }
        (5, _) => { carry(&mut f); f.spine(-10.0 + 3.0 * sn); }
        (13, _) => { carry(&mut f); f.both(UPPER, 20.0 * s).both(FORE, -40.0 * s); }
        (6, 0) => { f.flex(UPPER[1], 160.0).flex(FORE[1], 60.0).both(CALF, -10.0); }
        (6, _) => { f.body(-90.0, 0.0).both(UPPER, 90.0).both(THIGH, 70.0).both(CALF, -40.0).flex(NECK, -10.0); }
        (7, 0) => { f.both(UPPER, 150.0).both(FORE, 20.0).r[ROOT][2] += 20.0 * sn; }
        (7, _) => { f.abd(UPPER, 120.0).flex(THIGH[0], 40.0).flex(CALF[0], -90.0).spine(20.0).r[ROOT][2] += 20.0 * sn; }
        (8, _) => { f.flex(UPPER[1], 120.0 + 40.0 * s).abd([UPPER[1], UPPER[1]], 10.0); }
        (9, _) => { f.spine(20.0 * s).both(UPPER, -30.0 * s).abd(UPPER, 50.0).lift(0.0, 0.2 * s); }
        (10, _) => { f.abd(UPPER, 55.0).both(FORE, 10.0).both(THIGH, 15.0 * s).both(CALF, -25.0 * s).lift(0.0, -0.05 * s); }
        (11, _) => { f.body(90.0, 0.0).lift(0.0, GROUND).both(UPPER, 160.0).both(FORE, 130.0).abd(UPPER, 40.0).flex(THIGH[1], 30.0).flex(CALF[1], -50.0); }
        (14, 0) => { f.spine(-80.0).both(THIGH, 40.0).both(CALF, -60.0).both(UPPER, 70.0).lift(-0.1, -0.3); }
        (14, _) => { f.abd(THIGH, 60.0).both(UPPER, 60.0).spine(-20.0).lift(0.0, 0.25 * s); }
        (15, _) => { f.both(THIGH, 90.0).lift(0.0, GROUND).both(UPPER, -60.0).spine(if role == 0 { -40.0 * s } else { 40.0 * s } ); }
        (16, 0) => { f.body(90.0, 0.0).lift(0.0, GROUND).flex(THIGH[1], 80.0 + 10.0 * s).abd(UPPER, 20.0); }
        (16, _) => { f.both(CALF, -90.0).both(FOOT, -40.0).lift(0.0, -0.45).both(UPPER, 80.0).spine(-10.0 - 5.0 * s); }
        (17, 0) => { f.body(35.0 * s, 0.0).both(UPPER, 70.0).abd(UPPER, -40.0).both(FORE, 100.0); }
        (17, _) => { f.flex(THIGH[1], 50.0).flex(CALF[1], -60.0).flex(THIGH[0], -15.0).both(UPPER, 90.0).lift(0.0, -0.15); }
        _ => {}
    }
    f
}

/// Starts a group activity on the given peds (entity pointers), role 0 first; they are placed
/// relative to the first one. Director mode calls this with its placed peds.
pub fn group_start(g: &Game, gi: usize, peds: &[u64], k: f32) -> Result<usize, String> {
    let (_, _, roles, _, offs) = *GROUPS.get(gi).ok_or("no such group")?;
    let peds: Vec<u64> = peds.iter().copied().filter(|&p| ptr_ok(p)).take(roles).collect();
    let lead = *peds.first().ok_or("nobody to play it")?;
    let p0 = crate::game::world_position(lead).ok_or("no position")?;
    let h0 = st::entity_cmd(g.base, lead, GET_ENTITY_HEADING, &[]).map(|r| f32::from_bits(r[0] as u32)).filter(|h| h.is_finite()).unwrap_or(0.0);
    let (sh, ch) = h0.to_radians().sin_cos();
    for (r, &ped) in peds.iter().enumerate() {
        let o = offs[r];
        if r > 0 {
            let at = [p0[0] + o[0] * ch - o[1] * sh, p0[1] + o[0] * sh + o[1] * ch, p0[2] + o[2]];
            if at.iter().all(|x| x.is_finite()) {
                crate::spawn::teleport(g, ped, at);
            }
        }
        st::entity_cmd(g.base, ped, SET_ENTITY_HEADING, &[cell(h0 + o[3])]);
        start(g, ped, What::Group(gi, r), k, speed(), false)?;
    }
    GROUP.lock().unwrap().clone_from(&peds);
    Ok(peds.len())
}

/// Ends a group activity (and anything else) on these peds.
pub fn group_stop(g: &Game, peds: &[u64]) {
    for &p in peds {
        pose_stop(g, p);
    }
}

static GROUP: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// The peds to put back at reset: every posed one and the menu's own, once each, still in the game.
/// A posed ped carries the model recorded when its run started: `live` checks it is still that ped
/// (the menu's own has none recorded).
fn to_put_back(posed: &[(u64, Option<u64>)], mine: u64, live: impl Fn(u64, Option<u64>) -> bool) -> Vec<u64> {
    let mut v: Vec<u64> = posed.iter().copied().chain((mine != 0).then_some((mine, None))).filter(|&(p, m)| p != 0 && live(p, m)).map(|x| x.0).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Reset everything and unload (the skeleton hook and this DLL's list of runs go away): every
/// pose, move, group and workout ends, and each ped still in the game is unfrozen with its own
/// tasks and animation speed back. Returns how many were put back.
pub fn stop_all(g: &Game) -> usize {
    let posed: Vec<(u64, Option<u64>)> = {
        let mut r = RUNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let m = r.as_mut();
        m.map(|m| m.iter_mut().map(|(&p, run)| {
            run.stopping = true;
            (p, run.model)
        }).collect())
        .unwrap_or_default()
    };
    let mine = MINE.swap(0, Ordering::Relaxed);
    GROUP.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    if posed.is_empty() && mine == 0 {
        return 0;
    }
    if !posed.is_empty() {
        // the hook restores the written bone lanes on its next update
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    if let Some(m) = RUNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
        m.clear();
    }
    ACTIVE.store(false, Ordering::SeqCst);
    // the same check the runs themselves use: a pool slot the game gave to another model since is
    // not that ped, and is left alone
    let peds = to_put_back(&posed, mine, crate::director::still_there);
    for &p in &peds {
        unfreeze(g, p);
        rate(g, p, 1.0);
    }
    peds.len()
}

fn run_group(g: &Game, me: u64, gi: usize) -> String {
    let old = std::mem::take(&mut *GROUP.lock().unwrap());
    group_stop(g, &old);
    let roles = GROUPS[gi].2;
    let mut peds = vec![me];
    if let Some(p) = crate::game::world_position(me) {
        let mut near: Vec<(f32, u64)> = crate::people::peds_near(g, me, p, 20.0)
            .into_iter()
            .filter(|&e| e != me)
            .filter_map(|e| crate::game::world_position(e).map(|q| ((q[0] - p[0]).hypot(q[1] - p[1]), e)))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        peds.extend(near.into_iter().take(roles - 1).map(|x| x.1));
    }
    MINE.store(me, Ordering::Relaxed);
    match group_start(g, gi, &peds, 1.0) {
        Ok(n) if n < 2 => format!("{}: nobody near to join", GROUPS[gi].1),
        Ok(n) => format!("{}: {n} people", GROUPS[gi].1),
        Err(e) => e,
    }
}

/// devcmd: `group <name>`, `group stop`, `group list`.
pub fn group_cmd(g: &Game, w: &[&str]) -> String {
    let Ok(me) = crate::game::current_player_ped(g) else { return "no player".into() };
    match w {
        ["stop"] => {
            let old = std::mem::take(&mut *GROUP.lock().unwrap());
            group_stop(g, &old);
            stop_me(g, me)
        }
        ["list"] => GROUPS.iter().map(|e| e.0).collect::<Vec<_>>().join(" "),
        [n, ..] => match GROUPS.iter().position(|e| e.0 == *n) {
            Some(i) => run_group(g, me, i),
            None => format!("no group {n} (group list)"),
        },
        _ => "group <name> | group stop | group list".into(),
    }
}

// ---- game scenarios ----------------------------------------------------------------------
/// Workout menu entries: (devcmd name, label, entry).
#[derive(Clone, Copy)]
enum Entry {
    Scen(u32),
    Proc(usize),
}
const WORKOUT: [(&str, &str, Entry); 14] = [
    ("pushups_game", "Push-ups (game)", Entry::Scen(joaat("kneel_pushups_ground"))),
    ("situps_game", "Sit-ups (game)", Entry::Scen(joaat("lying_ground_situps"))),
    ("plank_game", "Plank (game)", Entry::Scen(joaat("lying_plank"))),
    ("squats_game", "Squats (game)", Entry::Scen(joaat("stand_squats"))),
    ("stretch_arms", "Stretch arms (game)", Entry::Scen(joaat("stand_stretch_arms"))),
    ("stretch", "Stretch (game)", Entry::Scen(joaat("stand_stretch"))),
    ("meditate", "Meditate (game)", Entry::Scen(joaat("sit_ground_meditate"))),
    (MOVES[0].0, MOVES[0].1, Entry::Proc(0)),
    (MOVES[1].0, MOVES[1].1, Entry::Proc(1)),
    (MOVES[2].0, MOVES[2].1, Entry::Proc(2)),
    (MOVES[3].0, MOVES[3].1, Entry::Proc(3)),
    (MOVES[4].0, MOVES[4].1, Entry::Proc(4)),
    (MOVES[5].0, MOVES[5].1, Entry::Proc(5)),
    (MOVES[6].0, MOVES[6].1, Entry::Proc(6)),
];

fn scenario(g: &Game, ped: u64, hash: u32) -> String {
    let base = g.base;
    let s = speed();
    let ok = st::call(move || {
        let h = st::handle_of(base, ped);
        native(CLEAR_PED_TASKS, &[h[0], h[1], 1, 0]);
        native(TASK_START_SCENARIO_IN_PLACE_HASH, &[h[0], h[1], u64::from(hash), 0, 1, 0, cell(-1.0), 0]);
    });
    if ok.is_none() {
        return "the script thread did not answer".into();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    rate(g, ped, s);
    String::new()
}

// ---- menu ids ----------------------------------------------------------------------------
pub const BASE: usize = 2700;
pub const SPEED_ID: usize = BASE;
pub const STOP_ID: usize = BASE + 1;
pub const INTENSITY_ID: usize = BASE + 2;
pub const SWAY_ID: usize = BASE + 3;
const W0: usize = BASE + 10;
const P0: usize = BASE + 40;
const G0: usize = BASE + 100;
pub const END: usize = G0 + GROUPS.len();

pub const WORKOUT_IDS: [usize; WORKOUT.len() + 2] = {
    let mut a = [0; WORKOUT.len() + 2];
    a[0] = SPEED_ID;
    a[1] = STOP_ID;
    let mut i = 0;
    while i < WORKOUT.len() {
        a[i + 2] = W0 + i;
        i += 1;
    }
    a
};
pub const POSE_IDS: [usize; POSES.len() + 4] = {
    let mut a = [0; POSES.len() + 4];
    a[0] = INTENSITY_ID;
    a[1] = SPEED_ID;
    a[2] = SWAY_ID;
    a[3] = STOP_ID;
    let mut i = 0;
    while i < POSES.len() {
        a[i + 4] = P0 + i;
        i += 1;
    }
    a
};

pub const GROUP_IDS: [usize; GROUPS.len() + 2] = {
    let mut a = [0; GROUPS.len() + 2];
    a[0] = SPEED_ID;
    a[1] = STOP_ID;
    let mut i = 0;
    while i < GROUPS.len() {
        a[i + 2] = G0 + i;
        i += 1;
    }
    a
};

pub fn label(id: usize) -> String {
    match id {
        SPEED_ID => format!("Action speed: {}x", speed()),
        STOP_ID => "Stop workout / pose".into(),
        INTENSITY_ID => format!("Pose intensity: {:.0}%", intensity() * 100.0),
        SWAY_ID => format!("Slow sway loop: {}", if SWAY.load(Ordering::Relaxed) { "on" } else { "off" }),
        i if (W0..W0 + WORKOUT.len()).contains(&i) => WORKOUT[i - W0].1.into(),
        i if (P0..P0 + POSES.len()).contains(&i) => POSES[i - P0].1.into(),
        i if (G0..END).contains(&i) => GROUPS[i - G0].1.into(),
        _ => String::new(),
    }
}

pub fn help(id: usize) -> &'static str {
    match id {
        SPEED_ID => "Left / Right: 0.25x to 3x, for game animations and the custom moves",
        STOP_ID => "Ends the move or pose and unfreezes you",
        INTENSITY_ID => "Left / Right: how far the custom pose goes",
        SWAY_ID => "Custom poses breathe / sway slowly at the action speed",
        i if (W0..W0 + WORKOUT.len()).contains(&i) => match WORKOUT[i - W0].2 {
            Entry::Scen(_) => "The game's own exercise scenario",
            Entry::Proc(_) => "Custom bone animation on top of standing; you are held in place",
        },
        i if (G0..END).contains(&i) => "You and the nearest 1 to 3 people, placed together; Stop ends it for all",
        _ => "Custom held pose; you are held in place",
    }
}

pub fn slider(id: usize) -> Option<(Option<usize>, usize)> {
    match id {
        SPEED_ID => Some((Some(SPEED.load(Ordering::Relaxed)), SPEEDS.len())),
        INTENSITY_ID => Some((Some(INTENSITY.load(Ordering::Relaxed)), INTENSITIES.len())),
        _ => None,
    }
}

pub fn step(g: &Game, id: usize, up: bool) -> String {
    let bump = |a: &AtomicUsize, n: usize| {
        let v = a.load(Ordering::Relaxed);
        a.store(if up { (v + 1).min(n - 1) } else { v.saturating_sub(1) }, Ordering::Relaxed);
    };
    match id {
        SPEED_ID => {
            bump(&SPEED, SPEEDS.len());
            apply_speed(g);
        }
        INTENSITY_ID => {
            bump(&INTENSITY, INTENSITIES.len());
            let me = MINE.load(Ordering::Relaxed);
            pose_set(me, Some(intensity()), None, None);
        }
        _ => return activate(g, id),
    }
    label(id)
}

fn apply_speed(g: &Game) {
    let s = speed();
    if let Ok(me) = crate::game::current_player_ped(g) {
        pose_set(me, None, Some(s), None);
        rate(g, me, s);
    }
}

pub fn activate(g: &Game, id: usize) -> String {
    let Ok(me) = crate::game::current_player_ped(g) else { return "no player".into() };
    match id {
        SPEED_ID | INTENSITY_ID => step(g, id, true),
        STOP_ID => {
            let old = std::mem::take(&mut *GROUP.lock().unwrap());
            group_stop(g, &old);
            stop_me(g, me)
        }
        SWAY_ID => {
            let v = !SWAY.fetch_xor(true, Ordering::Relaxed);
            pose_set(me, None, None, Some(v));
            label(id)
        }
        i if (W0..W0 + WORKOUT.len()).contains(&i) => run_workout(g, me, i - W0, speed()),
        i if (P0..P0 + POSES.len()).contains(&i) => run_pose(g, me, i - P0, intensity()),
        i if (G0..END).contains(&i) => run_group(g, me, i - G0),
        _ => String::new(),
    }
}

fn stop_me(g: &Game, me: u64) -> String {
    pose_stop(g, me);
    MINE.store(0, Ordering::Relaxed);
    let base = g.base;
    st::call(move || native(CLEAR_PED_TASKS, &[&st::handle_of(base, me)[..], &[1, 0]].concat()));
    rate(g, me, 1.0);
    "stopped".into()
}

fn run_workout(g: &Game, me: u64, i: usize, s: f32) -> String {
    pose_stop(g, me);
    MINE.store(me, Ordering::Relaxed);
    let (_, name, e) = WORKOUT[i];
    match e {
        Entry::Scen(h) => {
            let e = scenario(g, me, h);
            if e.is_empty() { format!("{name} at {s}x") } else { e }
        }
        Entry::Proc(m) => match start(g, me, What::Move(m), 1.0, s, false) {
            Ok(()) => format!("{name} at {s}x"),
            Err(e) => e,
        },
    }
}

fn run_pose(g: &Game, me: u64, p: usize, k: f32) -> String {
    MINE.store(me, Ordering::Relaxed);
    match start(g, me, What::Pose(p), k, speed(), SWAY.load(Ordering::Relaxed)) {
        Ok(()) => format!("{} ({:.0}%)", POSES[p].1, k * 100.0),
        Err(e) => e,
    }
}

/// What devcmd takes (also `/help move`).
pub(crate) const USAGE: &str = "move <name> [speed] | move stop | move list | move probe";

/// devcmd: `move <name> [speed]`, `move stop`, `move list`, `move probe`.
pub fn devcmd(g: &Game, w: &[&str]) -> String {
    let Ok(me) = crate::game::current_player_ped(g) else { return "no player".into() };
    match w {
        ["stop"] => stop_me(g, me),
        ["list"] => WORKOUT.iter().map(|e| e.0).collect::<Vec<_>>().join(" "),
        ["probe"] => {
            // copy REPORT out before pose_of takes RUNS: the skeleton hook holds RUNS while it
            // writes REPORT, so holding both here in the other order deadlocked the game thread
            let report = REPORT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            format!("{report} | runs {:?}", pose_of(me))
        }
        [n, rest @ ..] => {
            let Some(i) = WORKOUT.iter().position(|e| e.0 == *n) else { return format!("no move {n} (move list)") };
            if let Some(s) = rest.first().and_then(|s| s.parse::<f32>().ok()).filter(|s| s.is_finite()) {
                let k = SPEEDS.iter().position(|&x| x >= s.clamp(0.25, 3.0) - 1e-3).unwrap_or(SPEEDS.len() - 1);
                SPEED.store(k, Ordering::Relaxed);
            }
            run_workout(g, me, i, speed())
        }
        _ => USAGE.into(),
    }
}

/// devcmd: `pose <name> [intensity]`, `pose stop`, `pose list`, `pose sway`.
pub fn pose_cmd(g: &Game, w: &[&str]) -> String {
    let Ok(me) = crate::game::current_player_ped(g) else { return "no player".into() };
    match w {
        ["stop"] => stop_me(g, me),
        ["list"] => POSES.iter().map(|e| e.0).collect::<Vec<_>>().join(" "),
        ["sway"] => activate(g, SWAY_ID),
        ["reload"] => reload_tunes(true).unwrap_or_else(|| "no log folder".into()),
        ["tune"] => {
            let _ = reload_tunes(false);
            let t = TUNES.read().unwrap_or_else(|e| e.into_inner()).iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(" ");
            format!("{} | tuned: {}", TUNE_REPORT.lock().unwrap(), if t.is_empty() { "none" } else { &t })
        }
        ["dump", n] => {
            let _ = reload_tunes(false);
            dump(n).unwrap_or_else(|| format!("no pose {n} (pose list; group roles: {})", SPECS[SPECS.len() - 6..].iter().map(|s| s.name).collect::<Vec<_>>().join(" ")))
        }
        [n, rest @ ..] => {
            let Some(p) = POSES.iter().position(|e| e.0 == *n) else { return format!("no pose {n} (pose list)") };
            let k = rest.first().and_then(|s| s.parse::<f32>().ok()).filter(|k| k.is_finite()).unwrap_or(intensity());
            run_pose(g, me, p, safe_k(k))
        }
        _ => "pose <name> [intensity 0..1.5] | pose stop | pose list | pose sway | pose reload | pose tune | pose dump <name>".into(),
    }
}

// ---- the per-skeleton hook ---------------------------------------------------------------
/// Called by bodyscale's skeleton-update hook for every posed skeleton, before the update
/// composes it. `mat` is the entity matrix pointer (ped + 0x40).
pub fn on_pose(ctx: u64, mat: u64) {
    if !ACTIVE.load(Ordering::Relaxed) || !ptr_ok(mat) {
        return;
    }
    let ped = mat - 0x40;
    let Ok(mut runs) = RUNS.try_lock() else { return };
    let Some(map) = runs.as_mut() else { return };
    let Some(run) = map.get_mut(&ped) else { return };
    let (Some(tracks), Some(skel), Some(pool)) = (read::<u64>(ctx + 0xc0), read::<u64>(ctx + 0xc8), read::<u64>(ctx + 0xd8)) else { return };
    if !ptr_ok(tracks) || !ptr_ok(skel) || !ptr_ok(pool) {
        return;
    }
    if run.stopping {
        restore(&mut run.wrote);
        map.remove(&ped);
        ACTIVE.store(!map.is_empty(), Ordering::SeqCst);
        return;
    }
    let Ok(mut lay) = LAYOUTS.try_lock() else { return };
    let lay = lay.get_or_insert_with(HashMap::default);
    let key = tracks ^ skel.rotate_left(16);
    if !lay.contains_key(&key) {
        if lay.len() > 32 {
            lay.clear();
        }
        let Some(l) = build(tracks, skel) else { return };
        // game thread: never block on REPORT (the probe devcmd reads it on the worker)
        if let Ok(mut r) = REPORT.try_lock() {
            *r = NAMES
            .iter()
            .zip(l.bones.iter())
            .map(|(n, b)| format!("{n}:{}", b.as_ref().map_or("-".into(), |b| format!("{}{}", if b.rot.is_some() { "R" } else { "" }, if b.pos.is_some() { "T" } else { "" }))))
            .collect::<Vec<_>>()
            .join(" ");
        }
        lay.insert(key, l);
    }
    let Some(l) = lay.get(&key) else { return };
    // advance the phase with the current speed
    let now = Instant::now();
    let dt = now.duration_since(run.at).as_secs_f32().clamp(0.0, 0.25);
    run.at = now;
    let hz = match run.what {
        What::Move(m) => MOVES[m].2,
        What::Pose(_) => 0.15,
        What::Group(g, _) => GROUPS[g].3,
    };
    run.phase = (run.phase + dt * hz * run.speed * std::f32::consts::TAU) % (std::f32::consts::TAU * 64.0);
    let f = match run.what {
        What::Move(m) => move_frame(m, run.phase).scaled(run.k),
        What::Pose(p) => {
            let k = if run.sway { run.k * (0.9 + 0.1 * run.phase.sin()) } else { run.k };
            let mut f = pose_frame(p).scaled(k);
            if p >= D6_POSES {
                floor_clamp(&mut f);
            }
            f
        }
        What::Group(g, r) => group_frame(g, r, run.phase).scaled(run.k),
    };
    apply(pool, l, &f, &mut run.wrote);
}

fn apply(pool: u64, l: &Layout, f: &Frame, wrote: &mut HashMap<u64, ([u32; 4], [u32; 4])>) {
    // the body turn goes on the root, or on the pelvis and spine root when the root has no lane
    let has_root = l.bones[ROOT].as_ref().is_some_and(|b| b.rot.is_some());
    let qb = euler(f.r[ROOT]);
    let body_on: Vec<usize> = if has_root { vec![ROOT] } else { vec![PELVIS, SROOT] };
    let pelvis_idx = l.bones[PELVIS].as_ref().map(|b| b.idx);
    for (i, b) in l.bones.iter().enumerate() {
        let Some(b) = b else { continue };
        let is_body = body_on.contains(&i) && !(i == SROOT && pelvis_idx.is_some_and(|p| b.chain.iter().any(|c| c.0 == p)));
        let d = if is_body {
            if i == ROOT || is_body { qb } else { QI }
        } else if i == ROOT {
            QI
        } else {
            let d = euler(f.r[i]);
            if d == QI { continue } else { qmul(qmul(qb, d), conj(qb)) }
        };
        if d == QI || !d.iter().all(|x| x.is_finite()) {
            continue;
        }
        let Some(lane) = b.rot else { continue };
        let slot = pool + lane;
        let Some(cur) = read::<[u32; 4]>(slot) else { continue };
        let orig = match wrote.get(&slot) {
            Some(&(o, w)) if w == cur => o,
            _ => cur,
        };
        let q = std::array::from_fn(|k| if orig[k] == MARK { b.qdef[k] } else { f32::from_bits(orig[k]) });
        let Some(q) = unit(q) else { continue };
        let p = parent_rot(pool, b);
        let n = qmul(qmul(qmul(conj(p), d), p), q);
        let Some(n) = unit(n) else { continue };
        let nb = n.map(f32::to_bits);
        if write4(slot, cur, nb) {
            wrote.insert(slot, (orig, nb));
        }
    }
    // the root shift (entity space): on the root's translation lane, else on the pelvis's
    if f.lift.iter().any(|x| *x != 0.0) && f.lift.iter().all(|x| x.is_finite() && x.abs() < 2.0) {
        let t = [ROOT, PELVIS].into_iter().find_map(|i| l.bones[i].as_ref().filter(|b| b.pos.is_some()));
        if let Some(b) = t {
            let slot = pool + b.pos.unwrap_or(0);
            if let Some(c3) = read::<[u32; 3]>(slot) {
                let cur = [c3[0], c3[1], c3[2], 0];
                let orig = match wrote.get(&slot) {
                    Some(&(o, w)) if w[..3] == cur[..3] => o,
                    _ => cur,
                };
                let base: [f32; 3] = std::array::from_fn(|k| if orig[k] == MARK { b.tdef[k] } else { f32::from_bits(orig[k]) });
                let dl = qrot(conj(parent_rot(pool, b)), f.lift);
                let new: [f32; 3] = std::array::from_fn(|k| base[k] + dl[k]);
                if base.iter().all(|x| x.is_finite() && x.abs() < 3.0) && new.iter().all(|x| x.is_finite()) {
                    let nb = [new[0].to_bits(), new[1].to_bits(), new[2].to_bits(), 0];
                    if write3(slot, c3, [nb[0], nb[1], nb[2]]) {
                        wrote.insert(slot, (orig, nb));
                    }
                }
            }
        }
    }
    if wrote.len() > 256 {
        wrote.clear();
    }
}

/// Puts the game's values (or the default NaN) back where a lane still holds what we wrote.
fn restore(wrote: &mut HashMap<u64, ([u32; 4], [u32; 4])>) {
    for (slot, (o, w)) in wrote.drain() {
        if let Some(cur) = read::<[u32; 4]>(slot) {
            if cur == w {
                write4(slot, cur, o);
            } else if cur[..3] == w[..3] && w[3] == 0 {
                write3(slot, [cur[0], cur[1], cur[2]], [o[0], o[1], o[2]]);
            }
        }
    }
}

fn write4(slot: u64, cur: [u32; 4], new: [u32; 4]) -> bool {
    if !ptr_ok(slot) || slot % 16 != 0 || read::<[u32; 4]>(slot) != Some(cur) {
        return false;
    }
    // never a non-finite value, except the default marker the lane held before
    if new.iter().any(|&x| x != MARK && !f32::from_bits(x).is_finite()) {
        return false;
    }
    unsafe { std::ptr::write_volatile(slot as *mut [u32; 4], new) };
    true
}

fn write3(slot: u64, cur: [u32; 3], new: [u32; 3]) -> bool {
    if !ptr_ok(slot) || read::<[u32; 3]>(slot) != Some(cur) {
        return false;
    }
    if new.iter().any(|&x| x != MARK && !f32::from_bits(x).is_finite()) {
        return false;
    }
    unsafe { std::ptr::write_volatile(slot as *mut [u32; 3], new) };
    true
}

fn parent_rot(pool: u64, b: &B) -> [f32; 4] {
    let mut p = QI;
    for &(_, lane, def) in &b.chain {
        let q = lane
            .and_then(|l| read::<[u32; 4]>(pool + l))
            .and_then(|r| unit(std::array::from_fn(|i| if r[i] == MARK { def[i] } else { f32::from_bits(r[i]) })))
            .unwrap_or(def);
        p = qmul(p, q);
    }
    p
}

// ---- layout ------------------------------------------------------------------------------
fn build(tracks: u64, s: u64) -> Option<Layout> {
    let total = bone_count(s)?;
    if !(100..=0x478).contains(&total) {
        return None;
    }
    let rec = |b: u32| read::<[u16; 6]>(tracks + 0x20 + 12 * u64::from(b));
    // lanes used by exactly one bone (shared lanes are left alone)
    let mut uses: HashMap<u16, u32> = HashMap::default();
    for b in 0..total {
        if let Some(w) = rec(b) {
            for i in [w[0], w[1]] {
                if i & 0x8000 == 0 {
                    *uses.entry(i & 0x7fff).or_insert(0) += 1;
                }
            }
        }
    }
    let lane = |i: u16| (i & 0x8000 == 0 && uses.get(&(i & 0x7fff)) == Some(&1)).then(|| 4 * u64::from(i & 0x7fff)).filter(|l| l % 16 == 0);
    let sd = read::<u64>(s + 0x18).filter(|&p| ptr_ok(p))?;
    let defs = read::<u64>(sd + 0x28).filter(|&p| ptr_ok(p))?;
    let rest_q = |b: u32| read::<[f32; 4]>(defs + 0x50 * u64::from(b)).and_then(unit);
    let bones = std::array::from_fn(|i| {
        let (b, k, v) = bone_lookup(s, joaat(NAMES[i]))?;
        if k != 0 || b >= total || b != v {
            return None;
        }
        let w = rec(b)?;
        if u32::from(w[5] & 0x7ff) != v {
            return None;
        }
        let qdef = rest_q(v)?;
        let t = read::<[f32; 4]>(defs + 0x50 * u64::from(v) + 0x10)?;
        let tdef = [t[0], t[1], t[2]];
        if !tdef.iter().all(|x| x.is_finite() && x.abs() < 3.0) {
            return None;
        }
        let mut chain = Vec::new();
        let mut c = b;
        for _ in 0..64 {
            let cw = rec(c)?;
            let parent = u32::from(cw[3] & 0x7ff);
            if parent == 0x7ff || parent >= total {
                break;
            }
            c = parent;
            let pw = rec(c)?;
            chain.push((c, lane(pw[1]), rest_q(c).unwrap_or(QI)));
        }
        chain.reverse();
        Some(B { idx: b, rot: lane(w[1]), pos: lane(w[0]), qdef, tdef, chain })
    });
    Some(Layout { bones })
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

/// (bone index, skeleton data, bone in data), as bodyscale::bone_lookup.
fn bone_lookup(s: u64, hash: u32) -> Option<(u32, u32, u32)> {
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
                    return Some((base + v, k, v));
                }
                i = (i + 1) & (size - 1);
            }
        }
        base += u32::from(read::<u16>(sd + 0x6c)?);
    }
    None
}

// ---- quaternions -------------------------------------------------------------------------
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
fn axis(ax: usize, deg: f32) -> [f32; 4] {
    let h = deg.to_radians() / 2.0;
    let mut q = [0.0, 0.0, 0.0, h.cos()];
    q[ax] = h.sin();
    q
}
/// Flex about x first, then abduction about y, then twist about z (all body axes).
fn euler(r: [f32; 3]) -> [f32; 4] {
    if r == [0.0; 3] {
        return QI;
    }
    qmul(axis(2, r[2]), qmul(axis(1, r[1]), axis(0, r[0])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_drops_runs_of_peds_whose_slot_was_reused() {
        // 0x10 still the same ped, 0x20 slot now holds another model, 0x30 gone
        let now = |p: u64| match p {
            0x10 => Some(0xA),
            0x20 => Some(0xC),
            _ => None,
        };
        let there = |p: u64, rec: Option<u64>| now(p).is_some() && crate::director::same_entity(rec, now(p));
        assert!(keep_run(0x10, 0x99, Some(0xA), there), "same ped, same model");
        assert!(!keep_run(0x20, 0x99, Some(0xB), there), "a reused slot is not the old ped");
        assert!(!keep_run(0x30, 0x99, Some(0xD), there), "gone");
        assert!(keep_run(0x20, 0x20, Some(0xB), there), "the ped being started keeps its entry");
        assert!(keep_run(0x20, 0x99, None, there), "no model recorded: any ped there counts");
    }

    #[test]
    fn reset_puts_back_live_peds_once() {
        let live = |p: u64, _: Option<u64>| p != 0x30;
        assert_eq!(to_put_back(&[(0x20, None), (0x10, None), (0x30, None)], 0x10, live), [0x10, 0x20], "the gone one is not touched");
        assert_eq!(to_put_back(&[], 0x40, live), [0x40], "a workout on you");
        assert!(to_put_back(&[], 0, live).is_empty());
    }

    #[test]
    fn reset_leaves_a_slot_that_now_holds_another_model() {
        // 0x10 still the posed ped, 0x20's slot now holds another model, 0x40 is you (none recorded)
        let now = |p: u64| match p {
            0x10 => Some(0xA),
            0x20 => Some(0xC),
            0x40 => Some(0xE),
            _ => None,
        };
        let there = |p: u64, rec: Option<u64>| now(p).is_some() && crate::director::same_entity(rec, now(p));
        assert_eq!(to_put_back(&[(0x10, Some(0xA)), (0x20, Some(0xB)), (0x30, Some(0xD))], 0x40, there), [0x10, 0x40]);
        // stop_all uses the same check as the runs (director::still_there), not a slot check alone
        let src = include_str!("moves.rs");
        let body = &src[src.find("pub fn stop_all(g: &Game)").unwrap()..];
        assert!(body[..body.find("\n}").unwrap()].contains("to_put_back(&posed, mine, crate::director::still_there)"));
    }

    #[test]
    fn signs() {
        // hip flexion swings a hanging leg forward
        let v = qrot(euler([90.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        assert!(v[1] > 0.99);
        // right-side abduction (negative y) moves a hanging arm out to +x
        let v = qrot(euler([0.0, SIDE[1] * 90.0, 0.0]), [0.0, 0.0, -1.0]);
        assert!(v[0] > 0.99);
        // body pitch -90: face down (front goes down)
        let v = qrot(euler([-90.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        assert!(v[2] < -0.99);
    }

    #[test]
    fn frames_finite() {
        for m in 0..MOVES.len() {
            for i in 0..20 {
                let f = move_frame(m, i as f32 * 0.7);
                assert!(f.r.iter().flatten().chain(f.lift.iter()).all(|x| x.is_finite()));
            }
        }
        for gi in 0..GROUPS.len() {
            for r in 0..4 {
                let f = group_frame(gi, r, 1.3);
                assert!(f.r.iter().flatten().all(|x| x.is_finite()));
            }
        }
        for p in 0..POSES.len() {
            let f = pose_frame(p).scaled(1.5);
            assert!(f.r.iter().flatten().all(|x| x.is_finite()));
        }
        assert_eq!(WORKOUT_IDS.len(), WORKOUT.len() + 2);
        assert!(P0 + POSES.len() <= G0 && END <= crate::height::BASE);
    }

    #[test]
    fn poses4_intensity_is_clamped_and_safe() {
        assert_eq!((safe_k(-1.0), safe_k(0.5), safe_k(9.0), safe_k(f32::INFINITY), safe_k(f32::NAN)), (0.0, 0.5, 1.5, 1.5, 0.0));
        let ks = [-2.0, 0.0, 0.25, 1.0, 1.5, 3.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
        let check = |f: Frame, what: &str| {
            for (i, r) in f.r.iter().enumerate() {
                // conservative: no bone turns more than 180 deg at 1x, so at most 270 at the 1.5 cap
                assert!(r.iter().all(|x| x.is_finite() && x.abs() <= 270.0), "{what}: {} {r:?}", NAMES[i]);
            }
            // apply() only writes a lift under 2 m in every axis
            assert!(f.lift.iter().all(|x| x.is_finite() && x.abs() < 2.0), "{what}: lift {:?}", f.lift);
        };
        for p in LEGACY_POSES..POSES.len() {
            for &k in &ks {
                check(pose_frame(p).scaled(safe_k(k)), POSES[p].0);
            }
        }
        for gi in LEGACY_GROUPS..GROUPS.len() {
            for r in 0..4 {
                for &k in &ks {
                    check(group_frame(gi, r, 2.1).scaled(safe_k(k)), GROUPS[gi].0);
                }
            }
        }
        for s in &SPECS {
            assert!(s.bones.iter().all(|b| b.1.iter().all(|x| x.abs() <= 180.0)) && s.spine.abs() <= 60.0, "{} is not conservative", s.name);
        }
    }

    #[test]
    fn poses4_name_only_known_bones() {
        for s in &SPECS {
            for (bone, _) in s.bones {
                assert!(NAMES.contains(bone), "{}: unknown bone {bone}", s.name);
            }
            assert!(SPECS.iter().filter(|t| t.name == s.name).count() == 1, "duplicate spec {}", s.name);
        }
        // every new pose and group role has a spec that moves something
        for p in &POSES[LEGACY_POSES..] {
            let s = SPECS.iter().find(|s| s.name == p.0).unwrap_or_else(|| panic!("no spec for pose {}", p.0));
            assert!(!s.bones.is_empty());
        }
        assert_eq!(GROUP_ROLES.len(), GROUPS.len() - LEGACY_GROUPS);
        for (n, roles) in GROUP_ROLES.iter().enumerate() {
            assert_eq!(GROUPS[LEGACY_GROUPS + n].2, roles.len());
            for (spec, b) in roles {
                assert!(SPECS.iter().any(|s| s.name == *spec), "group {} names unknown spec {spec}", GROUPS[LEGACY_GROUPS + n].0);
                assert!((0.0..=0.1).contains(b));
            }
        }
        // names stay unique (devcmd, menu and Director look them up by name)
        for (i, p) in POSES.iter().enumerate() {
            assert!(POSES[..i].iter().all(|q| q.0 != p.0), "duplicate pose {}", p.0);
        }
        for (i, g) in GROUPS.iter().enumerate() {
            assert!(GROUPS[..i].iter().all(|q| q.0 != g.0), "duplicate group {}", g.0);
        }
        // the mirror rule: a left value turns the same way as the right value on the other side
        let f = spec_frame("hands_hips");
        let (l, r) = (NAMES.iter().position(|n| *n == LUA).unwrap(), NAMES.iter().position(|n| *n == RUA).unwrap());
        assert_eq!(f.r[l][1], -f.r[r][1]);
        assert_eq!(f.r[l][0], f.r[r][0]);
        let v = qrot(euler(f.r[r]), [0.0, 0.0, -1.0]);
        assert!(v[0] > 0.5, "right elbow goes out to +x: {v:?}");
    }

    #[test]
    fn scenario_hashes() {
        assert_eq!(joaat("stand_squats"), 0x72CD_03E6);
    }

    #[test]
    fn director5_tune_replaces_and_mirrors() {
        let ua = |n: &str| NAMES.iter().position(|x| *x == n).unwrap();
        let text = "[salute]
SKEL_L_UpperArm = [20, 30, 10]
SKEL_R_UpperArm = [20, 30, 10]
spine = -8
SKEL_Spine1 = [7]
lift = -0.4
";
        let (t, w) = posetune::parse(text, tunable, &NAMES);
        assert!(w.is_empty(), "{w:?}");
        let p = POSES.iter().position(|e| e.0 == "salute").unwrap();
        let mut f = pose_frame_base(p);
        let before_ra = f.r[ua(RFA)];
        apply_tune(&mut f, &t[0]);
        // listed bones are replaced, out / swing mirrored per side
        assert_eq!(f.r[ua(LUA)], [20.0, 30.0, 10.0]);
        assert_eq!(f.r[ua(RUA)], [20.0, -30.0, -10.0]);
        // spine split over the four bones, a listed spine bone wins
        assert_eq!([f.r[SPINE[0]][0], f.r[SPINE[1]][0], f.r[SPINE[2]][0], f.r[SPINE[3]][0]], [-2.0, 7.0, -2.0, -2.0]);
        // lift: a plain number sets z only; unlisted bones keep the built-in values
        assert_eq!(f.lift, [0.0, 0.0, -0.4]);
        assert_eq!(f.r[ua(RFA)], before_ra);
        // every pose and role name is tunable, nothing else
        assert!(POSES.iter().all(|e| tunable(e.0)) && SPECS.iter().all(|s| tunable(s.name)) && !tunable("nope"));
    }

    #[test]
    fn director5_tuned_extremes_stay_inside_hook_limits() {
        // the most a file can ask for, on every bone, at the 1.5 intensity cap
        let mut text = String::from("[cheer]
spine = 9999
lift = [-99, 99, -99]
");
        for n in NAMES {
            if !n.starts_with("SKEL_Spine") {
                text += &format!("{n} = [9999, -9999, 9999]
");
            }
        }
        let (t, w) = posetune::parse(&text, tunable, &NAMES);
        assert!(w.is_empty(), "{w:?}");
        let mut f = Frame::new();
        apply_tune(&mut f, &t[0]);
        let f = f.scaled(safe_k(9.0));
        assert!(f.r.iter().flatten().all(|x| x.is_finite() && x.abs() <= 270.0), "{:?}", f.r);
        assert!(f.lift.iter().all(|x| x.is_finite() && x.abs() < 2.0), "{:?}", f.lift);
    }

    /// director6 frame as tick() builds it: tuned, scaled, clamped.
    fn d6_frame(p: usize, k: f32) -> Frame {
        let mut f = pose_frame_base(p).scaled(safe_k(k));
        floor_clamp(&mut f);
        f
    }

    #[test]
    fn director6_floor_model_basics() {
        // standing: soles on the ground
        let z = lowest(&Frame::new()).unwrap();
        assert!(z.abs() < 0.011, "standing lowest {z}");
        // a lying frame is not modelled and not touched
        let mut f = Frame::new();
        f.body(90.0, 0.0).lift(0.0, -3.0);
        assert_eq!(lowest(&f), None);
        assert_eq!(floor_clamp(&mut f), 0.0);
        assert_eq!(f.lift[2], -3.0);
        // sunk 0.5 m: raised exactly back to the ground
        let mut f = Frame::new();
        f.lift(0.0, -0.5);
        let up = floor_clamp(&mut f);
        assert!((up - 0.5).abs() < 0.011 && lowest(&f).unwrap().abs() < 1e-4, "{up}");
        // never lowers a floating body
        let mut f = Frame::new();
        f.lift(0.0, 0.3);
        assert_eq!(floor_clamp(&mut f), 0.0);
        assert_eq!(f.lift[2], 0.3);
        // a hand reaching below the soles (deep forward bend) counts
        let mut f = Frame::new();
        f.spine(-90.0).both(UPPER, 0.0);
        f.r[SPINE[0]][0] = -60.0;
        assert!(lowest(&f).is_some());
        // NaN lift never moves anything
        let mut f = Frame::new();
        f.lift[2] = f32::NAN;
        assert_eq!(floor_clamp(&mut f), 0.0);
    }

    #[test]
    fn director6_no_limb_through_the_ground() {
        let ks = [-1.0, 0.0, 0.25, 0.5, 0.75, 1.0, 1.15, 1.3, 1.5, 9.0, f32::NAN];
        for p in D6_POSES..POSES.len() {
            for &k in &ks {
                let f = d6_frame(p, k);
                let z = lowest(&f).unwrap_or_else(|| panic!("{} is not upright", POSES[p].0));
                assert!(z >= -1e-4, "{} at {k}: lowest point {z} below the ground", POSES[p].0);
                assert!(f.lift.iter().all(|x| x.is_finite() && x.abs() < 2.0), "{}: lift {:?}", POSES[p].0, f.lift);
            }
        }
        // the ground poses rest on the ground at full intensity (not floating), the ledge sit
        // leaves the seat height under the buttocks and the feet on the ground
        for (name, max) in [("sit_hug_knees", 0.06), ("sit_lean_back", 0.06), ("crouch", 0.06), ("sit_ledge", 0.06)] {
            let p = POSES.iter().position(|e| e.0 == name).unwrap();
            let z = lowest(&d6_frame(p, 1.0)).unwrap();
            assert!(z <= max, "{name} floats {z} m above the ground");
        }
        let p = POSES.iter().position(|e| e.0 == "sit_ledge").unwrap();
        let seat = HIP_Z + d6_frame(p, 1.0).lift[2] - SEAT;
        assert!((0.38..=0.52).contains(&seat), "ledge seat {seat}");
        // standing director6 poses keep the root where it is
        for name in ["lean_rail", "phone_ear", "hands_back", "beckon"] {
            let p = POSES.iter().position(|e| e.0 == name).unwrap();
            assert!(d6_frame(p, 1.0).lift[2].abs() < 0.02, "{name} moved the root");
        }
    }

    #[test]
    fn director6_clamp_leaves_older_poses_alone() {
        // the runtime clamp is only for director6 poses: older poses (and poses.toml tuning of
        // them) keep their values; every one is still finite
        for p in 0..D6_POSES {
            let f = pose_frame_base(p);
            assert!(f.lift.iter().all(|x| x.is_finite()), "{}", POSES[p].0);
        }
        assert_eq!(POSES[D6_POSES].0, "sit_ledge");
        assert_eq!(POSES[D6_POSES - 1].0, "rest_knees");
    }

    #[test]
    fn splits_stays_above_the_floor() {
        let p = POSES.iter().position(|e| e.0 == "splits").unwrap();
        let z = pose_frame_base(p).lift[2];
        assert!(z > GROUND + 0.05, "splits root {z} sinks the legs");
    }

    #[test]
    fn director5_dump_round_trips_every_pose() {
        for p in 0..POSES.len() {
            let f = pose_frame_base(p);
            let s = posetune::format(POSES[p].0, &NAMES, &f.r, side_at, 0.0, f.lift);
            let (t, w) = posetune::parse(&s, tunable, &NAMES);
            assert!(w.is_empty(), "{}: {w:?}", POSES[p].0);
            let mut g = Frame::new();
            if let Some(t) = t.first() {
                apply_tune(&mut g, t);
            }
            for (a, b) in f.r.iter().flatten().chain(&f.lift).zip(g.r.iter().flatten().chain(&g.lift)) {
                assert!((a - b).abs() < 0.006, "{}: {a} vs {b}", POSES[p].0);
            }
        }
    }
}
