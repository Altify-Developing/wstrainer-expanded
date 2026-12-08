// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Actions: the game's own scenarios and animations played on you or on the people around you,
//! like the emote menus of role-play servers. Every scenario below is one the 1.0.2.1 scripts
//! start themselves (its hash is a constant passed to TASK_START_SCENARIO_IN_PLACE_HASH, _AT_POSITION
//! or CREATE_SCENARIO_POINT_HASH), named by joaat of the name that hashes to it. Every
//! animation is a dictionary and clip pair a script plays with PLAY_ENTITY_SCRIPTED_ANIM.
//! Scene entries play anim scenes (strip club dances, robots) through scene.rs.

use crate::locate::Game;
use crate::scriptthread::{self as st, PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const TASK_START_SCENARIO_IN_PLACE_HASH: u64 = 0xEDD6_EAB0_ADB4_ABC9;
const PLAY_ENTITY_SCRIPTED_ANIM: u64 = 0xB818_030E_885E_113A;
const REQUEST_ANIM_DICT: u64 = 0xCDE0_6B4B_579D_5D52;
const HAS_ANIM_DICT_LOADED: u64 = 0xFF64_BF35_D800_9017;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const TASK_JUMP: u64 = 0xFB1F_984E_F51B_F79E;
const TASK_CLIMB: u64 = 0xBCAE_ED0E_7626_033D;
const TASK_SKY_DIVE: u64 = 0x1AC9_4F5F_9FE8_C930;
const TASK_COWER: u64 = 0x716F_71EA_C14E_0161;
const TASK_HANDS_UP: u64 = 0x8658_06EF_0D15_4CE6;
const SET_PED_KEEP_TASK: u64 = 0xF043_FD10_68E2_C789;
const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;

const RADIUS: f32 = 15.0;
const MAX_PEOPLE: usize = 10;
/// Animation flags as the scripts pass them: 1 loops, 2 holds the last frame.
const LOOP: u64 = 1;
const HOLD: u64 = 2;

pub const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i].to_ascii_lowercase();
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

#[derive(Clone, Copy)]
enum Kind {
    Scenario(u32),
    Anim(u32, u32, u64),
    Jump,
    Climb,
    SkyDive,
    Cower,
    HandsUp,
    /// An anim scene of crate::scene::LIST, cast by crate::scene::CAST.
    Scene(usize),
    /// Cycles who plays scenes.
    SceneCast,
}
use Kind::*;

const fn s(name: &str) -> Kind {
    Scenario(joaat(name))
}
const fn a(dict: &str, clip: &str, flags: u64) -> Kind {
    Anim(joaat(dict), joaat(clip), flags)
}

pub const CATEGORIES: [&str; 9] = [
    "Idle & smoking",
    "Gestures & emotes",
    "Dances",
    "Club & sexy dances",
    "Poses: lean",
    "Poses: sit, lie, crouch, bend",
    "Sports & swimming",
    "Jumps & dives",
    "Others",
];

/// (devcmd name, label, category, what it plays)
const LIST: &[(&str, &str, usize, Kind)] = &[
    // idle & smoking
    ("smoke", "Smoke", 0, s("stand_smoke")),
    ("smoke_gang", "Smoke (gang style)", 0, s("stand_smoke_gangvibe")),
    ("smoke_drunk", "Smoke (drunk)", 0, s("stand_smoke_drunk")),
    ("smoke_arms", "Smoke, arms crossed", 0, s("stand_armscrossed_gangvibe_smoke")),
    ("smoke_idle_a", "Smoking idle A", 0, a("ambient@scenarios@stand@smoke@gangvibe@male_a@average@idles@idle_lo", "idle_a", LOOP)),
    ("smoke_idle_b", "Smoking idle B", 0, a("ambient@scenarios@stand@smoke@gangvibe@male_a@average@idles@idle_lo", "idle_b", LOOP)),
    ("drink", "Drink", 0, s("stand_drink")),
    ("drink_gang", "Drink (gang style)", 0, s("stand_drink_gangvibe")),
    ("drink_drunk", "Drink (drunk)", 0, s("stand_drink_drunk")),
    ("drink_phone", "Drink and phone", 0, s("stand_drink_cellphone")),
    ("phone", "Phone", 0, s("stand_cellphone")),
    ("phone_gang", "Phone (gang style)", 0, s("stand_cellphone_gangvibe")),
    ("phone_camera", "Phone camera", 0, s("stand_cellphone_camera")),
    ("selfie", "Selfie", 0, s("stand_cellphone_camera_selfie")),
    ("wait", "Wait", 0, s("stand_wait")),
    ("wait2", "Wait (relaxed)", 0, s("rsp_stand_wait")),
    ("stand", "Stand", 0, s("stand")),
    ("stand_generic", "Stand around", 0, s("stand_generic")),
    ("stand_gang", "Stand (gang style)", 0, s("stand_generic_gangvibe")),
    ("arms_crossed", "Arms crossed", 0, s("stand_armscrossed")),
    ("arms_crossed_gang", "Arms crossed (gang style)", 0, s("stand_armscrossed_gangvibe")),
    ("guard", "Guard", 0, s("stand_guard_unarmed")),
    ("guard_rifle", "Guard with rifle", 0, s("stand_guard_rifle")),
    ("guard_bored", "Bored guard", 0, s("stand_guard_rifle_bored")),
    ("police_guard", "Police guard", 0, s("stand_police_guard")),
    ("browse_table", "Browse a table", 0, s("stand_browse_table")),
    ("browse_window", "Window shop", 0, s("stand_browse_window")),
    ("browse_glass", "Browse a glass case", 0, s("stand_counter_browse_glasscase")),
    ("clean_counter", "Clean a counter", 0, s("stand_clean_counter")),
    ("clean_bar", "Clean the bar", 0, s("stand_clean_bar")),
    ("pee", "Pee", 0, s("stand_pee")),
    // gestures & emotes
    ("cheer", "Cheer", 1, s("stand_cheer")),
    ("cheer_drink", "Cheer with a drink", 1, s("stand_cheer_drink")),
    ("cheer_gesture", "Cheer gesture", 1, a("gameplay@gestures@amb@male@neutral@standing", "mnu_pos_cheer_fronthigh_lr_001", LOOP)),
    ("point", "Point / make a point", 1, a("gameplay@gestures@amb@male@neutral@standing", "neut_pos_punct_frontmid_lr_014", LOOP)),
    ("despair", "Despair gesture", 1, a("gameplay@gestures@amb@male@neutral@standing", "neut_desp_punct_frontmid_lr_001", LOOP)),
    ("angry", "Angry dismiss", 1, Anim(0x76B0_322E, joaat("sr_ang_dismiss_fronthigh_r_001"), LOOP)),
    ("shocked", "Shocked", 1, a("gameplay@locomotion@male_generic@emotion@shocked@reaction@to_generic@stance_neutral", "var01", HOLD)),
    ("hands_up", "Hands up", 1, HandsUp),
    ("cower", "Cower", 1, Cower),
    ("zip_tied", "Cower, hands tied", 1, a("gameplay@interaction_ped@cower@male@normal@direct@zip_tied@1@idle", "idle", LOOP)),
    ("hostage", "Hostage", 1, a("gameplay@interaction_ped@intimidation@on_foot@idle_hostage@var_e", "idle", LOOP)),
    ("cash", "Flash cash", 1, a("ambient@iteminteraction@misc@moneystack@righthand@male@1h@mid", "base", LOOP)),
    ("radio", "Police radio", 1, a("ambient@iteminteraction@policeradio@lh@male", "base_buttonheld", LOOP)),
    // dances
    ("dance_hiphop_low", "Hip hop (low)", 2, s("stand_dance_hiphop_low")),
    ("dance_hiphop_med", "Hip hop (medium)", 2, s("stand_dance_hiphop_med")),
    ("dance_hiphop_high", "Hip hop (high)", 2, s("stand_dance_hiphop_high")),
    ("dance_hiphop_smoke", "Hip hop, smoking", 2, s("stand_dance_hiphop_smoke")),
    ("dance_techno", "Techno", 2, s("stand_dance_techno_low")),
    ("dance_latin_low", "Latin (low)", 2, s("stand_dance_latin_low")),
    ("dance_latin_high", "Latin (high)", 2, s("stand_dance_latin_high")),
    ("dance_drunk", "Drunk dance", 2, s("stand_dance_drunk_med")),
    // club & sexy dances
    ("twerk", "Twerk", 3, s("stand_dance_twerk")),
    ("dance_sexy_hiphop", "Sexy hip hop", 3, s("stand_dance_hiphop_sexy_low")),
    ("dance_sexy_techno", "Sexy techno", 3, s("stand_dance_techno_sexy_low")),
    // lean
    ("lean_wall", "Lean on a wall", 4, s("lean_wall_back")),
    ("lean_wall_phone", "Lean on a wall, phone", 4, s("lean_wall_back_cellphone")),
    ("lean_wall_drink", "Lean on a wall, drink", 4, s("lean_wall_back_drink")),
    ("lean_wall_smoke", "Lean on a wall, smoke", 4, s("lean_wall_back_smoke")),
    ("lean_wall_gang", "Lean on a wall (gang style)", 4, s("lean_wall_back_gangvibe")),
    ("lean_wall_interested", "Lean on a wall, interested", 4, s("rsp_lean_wall_back_interested")),
    ("lean_left_smoke", "Lean left side, smoke", 4, s("lean_wall_onleft_smoke")),
    ("lean_right_smoke", "Lean right side, smoke", 4, s("lean_wall_onright_smoke")),
    ("lean_wall2", "Lean on a wall (relaxed)", 4, s("dps_lean_wall")),
    ("lean_wall_left", "Lean on a wall, left side", 4, s("dps_lean_wall_onleft")),
    ("lean_wall_right", "Lean on a wall, right side", 4, s("dps_lean_wall_onright")),
    ("lean_rail", "Lean on a railing (front)", 4, s("lean_railing_front")),
    ("lean_rail_phone", "Lean on a railing, phone", 4, s("lean_railing_front_cellphone")),
    ("lean_rail_smoke", "Lean on a railing, smoke", 4, s("lean_railing_front_smoke")),
    ("lean_rail_drunk", "Lean on a railing, drunk", 4, s("lean_railing_front_drunk")),
    ("lean_rail_back", "Lean back on a railing", 4, s("lean_railing_onback")),
    ("lean_rail_back_drink", "Lean back on a railing, drink", 4, s("lean_railing_onback_drink")),
    ("lean_rail_back_smoke", "Lean back on a railing, smoke", 4, s("lean_railing_onback_smoke")),
    ("lean_rail_right_drink", "Lean right on a railing, drink", 4, s("lean_railing_onright_drink")),
    ("lean_rail2", "Lean on a railing (relaxed)", 4, s("dps_lean_railing")),
    ("lean_rail_left", "Lean on a railing, left side", 4, s("dps_lean_railing_onleft")),
    ("lean_bar", "Lean back on the bar, drink", 4, s("lean_bar_onback_drink")),
    ("lean_car", "Lean on a car", 4, s("vehicle_exterior_car_lean_backonsidepanel")),
    // sit, lie, crouch, bend
    ("bend_over", "Bend over (low shelf)", 5, s("stand_browse_lowshelf")),
    ("inspect", "Bend and inspect", 5, s("stand_inspect")),
    ("kneel", "Kneel and inspect", 5, s("kneel_inspect")),
    ("kneel_ground", "Kneel, inspect the ground", 5, s("kneel_inspect_ground")),
    ("kneel_hold", "Kneel (hold)", 5, a("ambient@scenarios@kneel@inspect@ground@male_a@average@base", "base", HOLD)),
    ("crouch", "Crouch / squat", 5, s("squat_ground")),
    ("sit", "Sit", 5, s("sit_chair")),
    ("sit_table", "Sit at a table", 5, s("sit_chair_attable")),
    ("sit_table_drink", "Sit at a table, drink", 5, s("sit_chair_attable_drink")),
    ("sit_table_drunk", "Sit at a table, drunk", 5, s("sit_chair_attable_drink_drunk")),
    ("sit_table_phone", "Sit at a table, phone", 5, s("sit_chair_attable_cellphone")),
    ("sit_table_wait", "Sit at a table, wait", 5, s("sit_chair_attable_wait")),
    ("sit_table_out", "Passed out at a table", 5, s("sit_chair_attable_passedout")),
    ("sit_bored", "Sit, bored", 5, s("sit_chair_bored")),
    ("sit_laptop", "Sit with a laptop", 5, s("sit_chair_laptop")),
    ("sit_out", "Passed out in a chair", 5, s("sit_chair_passedout")),
    ("sit_barstool", "Sit on a bar stool", 5, s("sit_barstool")),
    ("sit_bench", "Sit on a bench", 5, s("sit_bench")),
    ("sit_bench_bored", "Sit on a bench, bored", 5, s("sit_bench_bored")),
    ("sit_bench_phone", "Sit on a bench, phone", 5, s("sit_bench_cellphone")),
    ("sit_bench_drink", "Sit on a bench, drink", 5, s("sit_bench_drink")),
    ("sit_sofa", "Sit on a sofa (left)", 5, s("sit_sofa_leftside")),
    ("sit_sofa_middle", "Sit on a sofa (middle)", 5, s("sit_sofa_middle")),
    ("sit_ground_phone", "Sit on the ground, phone", 5, s("sit_ground_cellphone")),
    ("sit_ground_drink", "Sit on the ground, drink", 5, s("sit_ground_drink")),
    ("sit_homeless", "Sit on the ground (homeless)", 5, s("sit_ground_homeless")),
    ("lie_passed_out", "Lie passed out", 5, s("lying_ground_passedout")),
    ("lie_out_f", "Lie passed out (female clip, hold)", 5, a("ambient@scenarios@lying@ground@passedout@female_a@average@base", "base", HOLD)),
    ("lie_out_m", "Lie passed out (male clip, hold)", 5, a("ambient@scenarios@lying@ground@passedout@male_a@average@base", "base", HOLD)),
    ("lie_side", "Lie on the left side", 5, s("lying_ground_onleft")),
    ("lie_bench", "Sleep on a bench", 5, s("lying_bench_sleep")),
    ("sunbathe", "Sunbathe face down", 5, s("lying_beachchair_flat_sunbathe_facedown")),
    ("play_dead", "Play dead", 5, a("gameplay@behaviors@dead@_legacy@base", "dead_a", HOLD)),
    ("injured", "Hold an injury", 5, a("gameplay@locomotion@male_generic@injured@standing@generic@hold_injury@face", "loop", LOOP)),
    // sports & swimming
    ("yoga", "Yoga", 6, s("sit_ground_yoga")),
    ("stretch", "Stretch", 6, s("stand_stretch")),
    ("fake_drown", "Fake drowning", 6, Anim(joaat("scripted@interactive_events@ie_lgtow@ig3_fake_drown"), 0x04B8_8109, LOOP)),
    ("pool_exit", "Pool exit", 6, a("gameplay@sports@pool@proto@outro", "outro_fwd_0", 0)),
    // jumps & dives
    ("jump", "Jump", 7, Jump),
    ("climb", "Vault / climb", 7, Climb),
    ("skydive", "Sky dive", 7, SkyDive),
    ("kick", "Kick a door", 7, a("gameplay@interaction_doors@locked@generic@break@static@normal@fail@kick", "kick_0", 0)),
    // others
    ("teeter", "Teeter on an edge", 8, s("teeter")),
    ("inspect_item", "Use an item", 8, s("dps_stand_itemuse")),
    ("smoke_ufo", "Smoking (UFO event)", 8, Anim(joaat("scripted@interactive_events@ie_ufos@ig1_smoking"), 0x76B2_477F, LOOP)),
    // Scenes (anim scenes, see scene.rs): club dances in "Club & sexy dances", robots in "Others".
    ("scene_cast", "Scenes played by", 3, SceneCast),
    ("scene_private", "Scene: private dance", 3, Scene(0)),
    ("scene_private2", "Scene: private dance (two customers)", 3, Scene(1)),
    ("scene_lapdance", "Scene: VIP lap dance", 3, Scene(2)),
    ("scene_vipdance", "Scene: VIP dance 1", 3, Scene(3)),
    ("scene_vipdance2", "Scene: VIP dance 2", 3, Scene(4)),
    ("scene_vipdance3", "Scene: VIP dance 3", 3, Scene(5)),
    ("scene_vipdance4", "Scene: VIP dance 4", 3, Scene(6)),
    ("scene_vipseat", "Scene: VIP seat", 3, Scene(7)),
    ("scene_vipfinale", "Scene: VIP finale", 3, Scene(8)),
    ("scene_vipfinale2", "Scene: VIP finale (couple, two dancers)", 3, Scene(9)),
    ("scene_vippole", "Scene: VIP pole dance", 3, Scene(10)),
    ("scene_vipintro", "Scene: VIP dance intro", 3, Scene(11)),
    ("scene_vipwait", "Scene: VIP waiting", 3, Scene(12)),
    ("scene_lapdance2", "Scene: lap dance (booth)", 3, Scene(13)),
    ("scene_stage", "Scene: stage dance 1", 3, Scene(14)),
    ("scene_stage2", "Scene: stage dance 2", 3, Scene(15)),
    ("scene_stage3", "Scene: stage dance 3", 3, Scene(16)),
    ("scene_cage", "Scene: cage dance", 3, Scene(17)),
    ("scene_tip", "Scene: stage tip 1", 3, Scene(18)),
    ("scene_tip2", "Scene: stage tip 2", 3, Scene(19)),
    ("scene_tip3", "Scene: stage tip 3", 3, Scene(20)),
    ("scene_tip4", "Scene: stage tip 4", 3, Scene(21)),
    ("scene_tip5", "Scene: cage tip", 3, Scene(22)),
    ("scene_storylap", "Scene: lap dance (story)", 3, Scene(23)),
    ("scene_story23", "Scene: club dance (story 1)", 3, Scene(24)),
    ("scene_story24", "Scene: club dance (story 2)", 3, Scene(25)),
    ("scene_hug", "Scene: couple hug", 3, Scene(26)),
    ("scene_sexbot", "Scene: sex bot (story)", 3, Scene(27)),
    ("scene_cast_o", "Scenes played by", 8, SceneCast),
    ("scene_robots", "Scene: sex robots", 8, Scene(28)),
    ("scene_robot1", "Scene: sex robot 1", 8, Scene(29)),
    ("scene_robot2", "Scene: sex robot 2", 8, Scene(30)),
    ("scene_robot3", "Scene: sex robot 3", 8, Scene(31)),
    ("scene_robotsyou", "Scene: robots with you", 8, Scene(32)),
    ("scene_robotsfour", "Scene: four robots", 8, Scene(33)),
    ("scene_robotsolo", "Scene: robot solo", 8, Scene(34)),
    // Scenes from the other programs (see SCENES.md), each category with its own cast toggle.
    ("scene_cast_i", "Scenes played by", 0, SceneCast),
    ("scene_cast_d", "Scenes played by", 2, SceneCast),
    ("scene_cast_p", "Scenes played by", 5, SceneCast),
    ("scene_cast_s", "Scenes played by", 6, SceneCast),
    ("scene_beachflirt", "Scene: beach flirt", 8, Scene(35)),
    ("scene_pickuphug", "Scene: pickup hug", 8, Scene(36)),
    ("scene_bardrink", "Scene: drinks at the bar", 0, Scene(37)),
    ("scene_weedsmoke", "Scene: smoking together", 0, Scene(38)),
    ("scene_celebdance", "Scene: club dance with the celeb", 2, Scene(39)),
    ("scene_clubdance1", "Scene: club dance (friend 1)", 2, Scene(40)),
    ("scene_clubdance2", "Scene: club dance (friend 2)", 2, Scene(41)),
    ("scene_clubdance3", "Scene: club dance (Lucia)", 2, Scene(42)),
    ("scene_dancefloor", "Scene: couple onto the dance floor", 2, Scene(43)),
    ("scene_tennis", "Scene: tennis players", 6, Scene(44)),
    ("scene_tyrelift", "Scene: gym tyre lift", 6, Scene(45)),
    ("scene_workout", "Scene: gym workout (three)", 6, Scene(46)),
    ("scene_yoga", "Scene: yoga shoot", 6, Scene(47)),
    ("scene_crawl", "Scene: crawling 1", 5, Scene(48)),
    ("scene_crawl2", "Scene: crawling 2", 5, Scene(49)),
    ("scene_crawl3", "Scene: crawling ped", 5, Scene(50)),
    ("scene_bedped", "Scene: lying in bed", 5, Scene(51)),
    ("scene_bedroom", "Scene: bedroom (two)", 5, Scene(52)),
    ("scene_kiss", "Scene: breakfast kiss", 8, Scene(53)),
    ("scene_standhug", "Scene: standing hug", 8, Scene(54)),
    ("scene_liedown", "Scene: lying down together", 5, Scene(55)),
    ("scene_wallbeer", "Scene: wall lean with a beer", 0, Scene(56)),
    ("scene_roadcrawl", "Scene: crawling on the road", 5, Scene(57)),
    ("scene_misstcrawl", "Scene: crawling (strand)", 5, Scene(58)),
    ("scene_carcrawl", "Scene: crawling on a car", 5, Scene(59)),
    ("scene_ventcrawl", "Scene: crawling in a vent 1", 5, Scene(60)),
    ("scene_ventcrawl2", "Scene: crawling in a vent 2", 5, Scene(61)),
    ("scene_carlean", "Scene: leaning on a car together", 0, Scene(62)),
    ("scene_planekneel", "Scene: kneeling (plane)", 5, Scene(63)),
    ("scene_rspground", "Scene: on the ground together", 5, Scene(64)),
    ("scene_railing", "Scene: at a railing together", 4, Scene(65)),
    ("scene_walllean", "Scene: leaning on a wall together", 4, Scene(66)),
    ("scene_standtogether", "Scene: standing together", 0, Scene(67)),
    ("scene_shoulderlean", "Scene: leaning on a shoulder", 4, Scene(68)),
    ("scene_carrespawn", "Scene: by a car together", 0, Scene(69)),
];

/// Menu item ids: STOP and TARGET, then one per action.
pub const BASE: usize = 2000;
pub const STOP: usize = BASE;
pub const TARGET: usize = BASE + 1;
pub const FIRST: usize = BASE + 2;
pub const END: usize = FIRST + LIST.len();

pub static ALL: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());

pub const fn count(cat: usize) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < LIST.len() {
        if LIST[i].2 == cat {
            n += 1;
        }
        i += 1;
    }
    n
}

/// The menu ids of one category, padded with STOP (callers take the first count(cat)).
pub const fn ids<const N: usize>(cat: usize) -> [usize; N] {
    let mut out = [STOP; N];
    let (mut i, mut j) = (0, 0);
    while i < LIST.len() && j < N {
        if LIST[i].2 == cat {
            out[j] = FIRST + i;
            j += 1;
        }
        i += 1;
    }
    out
}

pub fn label(id: usize) -> String {
    match id {
        STOP => "Stop actions".into(),
        TARGET => format!("Play on: {}", if ALL.load(Ordering::Relaxed) { "all nearby people" } else { "you" }),
        i if (FIRST..END).contains(&i) && matches!(LIST[i - FIRST].3, SceneCast) => format!("Scenes played by: {}", crate::scene::CAST.lock().unwrap().label()),
        // Paired respawn scenes have translated labels (scene::tr_labels); tr leaves the rest as they are.
        i if (FIRST..END).contains(&i) && matches!(LIST[i - FIRST].3, Scene(_)) => crate::lang::tr(LIST[i - FIRST].1).into(),
        i if (FIRST..END).contains(&i) => LIST[i - FIRST].1.into(),
        _ => String::new(),
    }
}

pub fn help(id: usize) -> &'static str {
    match id {
        STOP => "Ends the action on you and on the people you made act",
        TARGET => "Enter / Left / Right: you, or up to 10 people within 15 m",
        i if (FIRST..END).contains(&i) && matches!(LIST[i - FIRST].3, SceneCast) => "Enter: you + nearest, nearest people, or the two nearest",
        i if (FIRST..END).contains(&i) && matches!(LIST[i - FIRST].3, Scene(_)) => "Plays the game's own multi-person scene; Stop actions ends it",
        _ => "Plays this game animation; loops or holds where it can",
    }
}

pub fn activate(g: &Game, id: usize) -> String {
    match id {
        STOP => stop(g),
        TARGET => {
            ALL.fetch_xor(true, Ordering::Relaxed);
            label(TARGET)
        }
        i if (FIRST..END).contains(&i) => match LIST[i - FIRST].3 {
            SceneCast => {
                let mut c = crate::scene::CAST.lock().unwrap();
                *c = c.next();
                format!("Scenes played by: {}", c.label())
            }
            Scene(k) => crate::scene::play(g, k, *crate::scene::CAST.lock().unwrap()),
            _ => play(g, i - FIRST, ALL.load(Ordering::Relaxed)),
        },
        _ => String::new(),
    }
}

/// devcmd: `act <name>`, `act <name> all`, `act stop`, `act list`.
pub fn run_by_name(g: &Game, name: &str, all: bool) -> String {
    match name {
        "stop" => stop(g),
        "list" => LIST.iter().map(|e| e.0).collect::<Vec<_>>().join(" "),
        n => match LIST.iter().position(|e| e.0 == n) {
            Some(i) => match LIST[i].3 {
                Scene(k) => crate::scene::play(g, k, *crate::scene::CAST.lock().unwrap()),
                SceneCast => String::new(),
                _ => play(g, i, all),
            },
            None => format!("no action {n} (act list)"),
        },
    }
}

fn targets(g: &Game, all: bool) -> Vec<u64> {
    if !all {
        return Vec::new();
    }
    let Ok(me) = crate::game::player_ped(g) else { return Vec::new() };
    let Some(p) = crate::game::world_position(me) else { return Vec::new() };
    let mut near: Vec<(f32, u64)> = crate::people::peds_near(g, me, p, RADIUS)
        .into_iter()
        .filter_map(|e| crate::game::world_position(e).map(|q| ((q[0] - p[0]).hypot(q[1] - p[1]), e)))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().take(MAX_PEOPLE * 2).map(|x| x.1).collect()
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

/// PLAY_ENTITY_SCRIPTED_ANIM (3 cells: the ped's two-cell handle, then the object) takes a script
/// object of class 0x01666BEF06C0E884 (program 0x48391B87), derived straight from System.Object:
/// its first 8 bytes are the managed object header (the class's type pointer), not a field; the
/// scripts never write it and the engine reads fields from +8. Full field list as the scripts set it:
/// +1C, +34 i32, +40/+48 u64, +58/+68 position/rotation, +84, +89/+8A bytes (meanings unknown).
/// Used:_ENTITY_SCRIPTED_ANIM
/// +8 dictionary, +0xC clip, +0x10 start phase, +0x14/+0x18 rates, +0x20/+0x24 blend in/out,
/// +0x28 duration, +0x38 flags, +0x50 -1.0.
fn anim_params(dict: u32, clip: u32, flags: u64) -> [u8; 0xA0] {
    let mut b = [0u8; 0xA0];
    let put = |b: &mut [u8; 0xA0], at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(&mut b, 0x08, &dict.to_le_bytes());
    put(&mut b, 0x0C, &clip.to_le_bytes());
    put(&mut b, 0x10, &0.0f32.to_le_bytes());
    put(&mut b, 0x14, &1.0f32.to_le_bytes());
    put(&mut b, 0x18, &1.0f32.to_le_bytes());
    put(&mut b, 0x20, &0.25f32.to_le_bytes());
    put(&mut b, 0x24, &0.25f32.to_le_bytes());
    put(&mut b, 0x28, &(-1i32).to_le_bytes());
    put(&mut b, 0x38, &flags.to_le_bytes());
    put(&mut b, 0x50, &(-1.0f32).to_le_bytes());
    b
}

fn load_dict(dict: u32) -> bool {
    for _ in 0..120 {
        let ok = st::call(move || {
            if native(HAS_ANIM_DICT_LOADED, &[u64::from(dict)]).is_some_and(|r| r[0] & 0xff != 0) {
                return true;
            }
            native(REQUEST_ANIM_DICT, &[u64::from(dict)]);
            false
        });
        match ok {
            Some(true) => return true,
            None => return false,
            _ => {}
        }
        if !crate::nap(std::time::Duration::from_millis(25)) {
            return false;
        }
    }
    false
}

fn play(g: &Game, i: usize, all: bool) -> String {
    play_list(g, i, targets(g, all), all)
}

/// Devcmd names of the actions that play on one person (scenes excluded).
pub fn names() -> Vec<&'static str> {
    LIST.iter().filter(|e| !matches!(e.3, Scene(_) | SceneCast)).map(|e| e.0).collect()
}

/// Director: plays action `name` on one ped (entity address), not on you.
pub fn run_on(g: &Game, name: &str, ped: u64) -> String {
    match LIST.iter().position(|e| e.0 == name) {
        Some(i) if matches!(LIST[i].3, Scene(_) | SceneCast) => format!("{name} is a scene: use dir scene"),
        Some(i) => play_list(g, i, vec![ped], true),
        None => format!("no action {name} (act list)"),
    }
}

/// Director: clears the tasks of one ped.
pub fn stop_on(g: &Game, ped: u64) -> String {
    let base = g.base;
    let r = st::call(move || {
        let p = st::handle_of(base, ped);
        native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]).is_some()
    });
    if r == Some(true) { "stopped".into() } else { "the script thread did not answer".into() }
}

fn play_list(g: &Game, i: usize, others: Vec<u64>, all: bool) -> String {
    let (_, name, _, kind) = LIST[i];
    if let Anim(dict, _, _) = kind
        && !load_dict(dict)
    {
        return format!("{name}: the animation did not load");
    }
    let base = g.base;
    let done = st::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        let mut peds = vec![me];
        let mut n = 0;
        for e in others {
            if n >= MAX_PEOPLE {
                break;
            }
            let p = st::handle_of(base, e);
            let yes = |id: u64, rest: &[u64]| native(id, &[&p[..], rest].concat()).is_some_and(|r| r[0] & 0xff != 0);
            if p[0] == 0 || p == me || !yes(DOES_ENTITY_EXIST, &[]) || yes(IS_PED_DEAD_OR_DYING, &[1]) || !yes(IS_PED_HUMAN, &[]) {
                continue;
            }
            peds.push(p);
            n += 1;
        }
        if all {
            peds.remove(0);
        }
        for &p in &peds {
            let c = |id: u64, rest: &[u64]| {
                native(id, &[&p[..], rest].concat());
            };
            if p != me {
                c(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[1]);
            }
            c(CLEAR_PED_TASKS, &[1, 0]);
            match kind {
                Scenario(h) => c(TASK_START_SCENARIO_IN_PLACE_HASH, &[u64::from(h), 0, 1, 0, f(-1.0), 0]),
                Anim(d, k, fl) => {
                    let prm = anim_params(d, k, fl);
                    c(PLAY_ENTITY_SCRIPTED_ANIM, &[prm.as_ptr() as u64]);
                }
                Jump => c(TASK_JUMP, &[1]),
                Climb => c(TASK_CLIMB, &[1]),
                SkyDive => c(TASK_SKY_DIVE, &[1]),
                Cower => c(TASK_COWER, &[0xffff_ffff, me[0], me[1], 0]),
                HandsUp => c(TASK_HANDS_UP, &[0xffff_ffff, 0, 0, 0xffff_ffff, 0]),
                Scene(_) | SceneCast => {}
            }
            if p != me {
                c(SET_PED_KEEP_TASK, &[1]);
            }
        }
        Some(peds)
    })
    .flatten();
    match done {
        Some(peds) => {
            let n = peds.len();
            *LAST.lock().unwrap() = peds;
            if all { format!("{name}: {n} people") } else { name.to_string() }
        }
        None => "the script thread did not answer".into(),
    }
}

fn stop(_g: &Game) -> String {
    if crate::scene::running() > 0 {
        crate::scene::stop();
    }
    let others = std::mem::take(&mut *LAST.lock().unwrap());
    let r = st::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        let mut n = 0;
        for p in std::iter::once(me).chain(others.into_iter().filter(|&p| p != me)) {
            if native(DOES_ENTITY_EXIST, &p).is_some_and(|r| r[0] & 0xff != 0) {
                native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]);
                if p != me {
                    native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[p[0], p[1], 0]);
                }
                n += 1;
            }
        }
        Some(n)
    })
    .flatten();
    match r {
        Some(n) => format!("actions stopped ({n})"),
        None => "the script thread did not answer".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each scene row plays the scene its devcmd name and label say, and every scene has a row.
    #[test]
    fn scene_rows_match_the_scene_table() {
        let mut seen = vec![false; crate::scene::LIST.len()];
        for &(name, label, cat, kind) in LIST {
            assert!(cat < CATEGORIES.len(), "{name}");
            if let Scene(k) = kind {
                let d = &crate::scene::LIST[k];
                assert_eq!(name, format!("scene_{}", d.name));
                assert_eq!(label, d.label);
                seen[k] = true;
            }
        }
        assert!(seen.iter().all(|&s| s), "a scene without a menu row");
    }
}
