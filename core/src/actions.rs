// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Actions: the game's own scenarios and animations played on you or on the people around you,
//! like the emote menus of role-play servers. Every scenario below is one the 1.0.2.1 scripts
//! start themselves (its hash is a constant passed to TASK_START_SCENARIO_IN_PLACE_HASH, _AT_POSITION
//! or CREATE_SCENARIO_POINT_HASH), named by joaat of the name that hashes to it. Every
//! animation is a dictionary and clip pair a script plays with PLAY_ENTITY_SCRIPTED_ANIM.
//! Scene entries play anim scenes (strip club dances, robots) through scene.rs.

use crate::lang::tr;
use crate::log;
use crate::locate::Game;
use crate::scriptthread::{self as st, PLAYER_PED_ID, native};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const TASK_START_SCENARIO_IN_PLACE_HASH: u64 = 0xEDD6_EAB0_ADB4_ABC9;
const PLAY_ENTITY_SCRIPTED_ANIM: u64 = 0xB818_030E_885E_113A;
const REQUEST_ANIM_DICT: u64 = 0xCDE0_6B4B_579D_5D52;
const HAS_ANIM_DICT_LOADED: u64 = 0xFF64_BF35_D800_9017;
// STREAMING::REMOVE_ANIM_DICT (handler rva 0x04469C50). Game scripts call it with the same dict
// hash right after REQUEST_ANIM_DICT / HAS_ANIM_DICT_LOADED once the clip is started.
const REMOVE_ANIM_DICT: u64 = 0xAC5C_C2B9_B89C_EBAF;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const TASK_JUMP: u64 = 0xFB1F_984E_F51B_F79E;
const TASK_CLIMB: u64 = 0xBCAE_ED0E_7626_033D;
const TASK_SKY_DIVE: u64 = 0x1AC9_4F5F_9FE8_C930;
const TASK_COWER: u64 = 0x716F_71EA_C14E_0161;
const TASK_HANDS_UP: u64 = 0x8658_06EF_0D15_4CE6;
const SET_PED_KEEP_TASK: u64 = 0xF043_FD10_68E2_C789;
const GET_ENTITY_HEADING: u64 = 0x91D0_AAF8_3DCF_226A;
const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;

const RADIUS: f32 = 15.0;
const MAX_PEOPLE: usize = 10;
/// Animation flags as the scripts pass them: 1 loops, 2 holds the last frame.
const LOOP: u64 = 1;
const HOLD: u64 = 2;
/// Our own marker bits above the game's flags, stripped before the clip plays.
/// GROUND: the clip's mover sits on the floor, so the ped's origin (normally ~1 m up, the capsule
/// centre) is moved down to the ground and frozen there; without it ground clips float.
const GROUND: u64 = 1 << 40;
/// SLOW: blend in over 1 s instead of 0.25 s, so a full-body clip settles instead of popping back.
const SLOW: u64 = 1 << 41;
const OUR_BITS: u64 = GROUND | SLOW;
/// Ground clips: the ped's origin goes this far above the probed ground.
const GROUND_LIFT: f32 = 0.02;
/// `act clear_near`: peds within this many metres of you are deleted (capture spot cleanup).
const CLEAR_RADIUS: f32 = 8.0;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
// as director.rs / combat.rs (handlers.tsv); was 0xAD73_8C3C_7C30_C61B, a hash no handler answers
const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
const DELETE_PED: u64 = 0x066C_9A3A_33F1_0EBF;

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
    /// Teleports you to crate::scenespot::spots()[k] (scenes placed by the game only play there).
    SpotGo(usize),
    /// A group activity of GROUPS: you and the nearest people, placed around you.
    Group(usize),
}
use Kind::*;

const fn s(name: &str) -> Kind {
    Scenario(joaat(name))
}
const fn a(dict: &str, clip: &str, flags: u64) -> Kind {
    Anim(joaat(dict), joaat(clip), flags)
}

pub const CATEGORIES: [&str; 10] = [
    "Idle & smoking",
    "Gestures & emotes",
    "Dances",
    "Club & sexy dances",
    "Poses: lean",
    "Poses: sit, lie, crouch, bend",
    "Sports & swimming",
    "Jumps & dives",
    "Others",
    "Group activities (game)",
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
    // twerk and sexy techno play the scenario's own base clip: the scenarios (stand_dance_twerk,
    // stand_dance_techno_sexy_low) left the ped idle in the catalog (0 of 24 / 8 of 24); a clip's
    // dictionary is loaded and waited for (load_dict) before it starts, a scenario is not
    ("twerk", "Twerk", 3, a("ambient@scenarios@stand@dance@twerk@female_a@average@base", "base", LOOP)),
    ("dance_sexy_hiphop", "Sexy hip hop", 3, s("stand_dance_hiphop_sexy_low")),
    ("dance_sexy_techno", "Sexy techno", 3, a("ambient@scenarios@stand@dance@techno@sexy@low@female_a@average@base", "base", LOOP)),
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
    ("spot_club_floor", "Go to scene spot", 3, SpotGo(0)),
    ("spot_main_stage", "Go to scene spot", 3, SpotGo(1)),
    ("spot_second_stage", "Go to scene spot", 3, SpotGo(2)),
    ("spot_cage", "Go to scene spot", 3, SpotGo(3)),
    ("spot_vip_booth", "Go to scene spot", 3, SpotGo(4)),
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
    // Ground lying clips played directly. "sunbathe" above is a beach-chair scenario: started in place
    // without a chair it never begins, so the ped stays standing. These need no surface or prop.
    // GROUND: snapped to the floor (they floated 0.5-1 m at the capsule height before).
    ("lie_up", "Lie face up (sunbathe on the ground)", 5, a("ambient@scenarios@lying@ground@sunbathe@faceup@female_a@average@base", "base", LOOP | GROUND)),
    ("lie_down", "Lie face down (sunbathe on the ground)", 5, a("ambient@scenarios@lying@ground@sunbathe@facedown@female_a@average@base", "base", LOOP | GROUND)),
    // Clip versions of sit_ground_drink / bend_over: the scenarios want a prop (can) or a shelf and
    // mostly left her standing. These need neither.
    ("sit_ground_clip", "Sit on the ground (clip, no prop)", 5, a("ambient@scenarios@sit@ground@bored@female_a@average@base", "base", LOOP | GROUND)),
    ("bend_hold", "Bend over (clip, held)", 5, a("ambient@scenarios@stand@browse@lowshelf@female_a@average@base", "base", LOOP | SLOW)),
    // More solo scenarios. Every name below hashes to a member of the 1.0.2.1 scenario enum
    // (checked by joaat against its 1557 hashes; see MOVES.md, "Group activities (game)").
    ("cheer_smoke", "Cheer with a cigarette", 1, s("stand_cheer_smoke")),
    ("photograph", "Kneel and take a photo", 1, s("kneel_photograph")),
    ("phone_kneel", "Kneel, phone camera", 1, s("kneel_cellphone_camera")),
    ("dance_latin_med", "Latin (medium)", 2, s("stand_dance_latin_med")),
    ("dance_techno_med", "Techno (medium)", 2, s("stand_dance_techno_med")),
    ("dance_techno_high", "Techno (high)", 2, s("stand_dance_techno_high")),
    ("tablet", "Use a tablet", 0, s("stand_tablet")),
    ("read_magazine", "Read a magazine", 0, s("stand_read_magazine")),
    ("binoculars", "Binoculars", 0, s("stand_binoculars")),
    ("browse_arms", "Browse, arms crossed", 0, s("stand_browse_armscrossed")),
    ("sit_ground", "Sit on the ground", 5, s("sit_ground")),
    ("sit_ground_bored", "Sit on the ground, bored", 5, s("sit_ground_bored")),
    ("sit_ground_read", "Sit on the ground, read a book", 5, s("sit_ground_read_book")),
    ("sit_ground_smoke", "Sit on the ground, smoke", 5, s("sit_ground_smoke")),
    ("lie_back", "Lie on the back", 5, s("lying_ground_onback")),
    ("lie_back_phone", "Lie on the back, phone", 5, s("lying_ground_onback_cellphone")),
    ("lie_back_read", "Lie on the back, read", 5, s("lying_ground_onback_read")),
    ("lie_front_laptop", "Lie on the front, laptop", 5, s("lying_ground_facedown_laptop")),
    ("fishing", "Fishing (standing)", 6, s("stand_fishing")),
    ("basketball", "Hold a basketball", 6, s("stand_basketball_hold")),
    ("rail_stretch", "Stretch on a railing", 6, s("lean_railing_stretch")),
    // Group activities (category 9): rows of GROUPS below.
    ("grp_beach_chat", "Beach chat: sitting in a circle", 9, Group(0)),
    ("grp_picnic", "Picnic: four sitting around", 9, Group(1)),
    ("grp_card_circle", "Card circle: four sitting close (no card prop)", 9, Group(2)),
    ("grp_beach_read", "Beach: lie back and read together", 9, Group(3)),
    ("grp_beach_tan", "Beach: sunbathe on the ground, row of four", 9, Group(4)),
    ("grp_group_photo", "Group photo: you kneel and shoot, three pose", 9, Group(5)),
    ("grp_phone_crowd", "Film a dancer: you dance, three film", 9, Group(6)),
    ("grp_dance_circle", "Dance circle: hip hop", 9, Group(7)),
    ("grp_latin_pair", "Latin dance pair", 9, Group(8)),
    ("grp_techno_crew", "Techno crew", 9, Group(9)),
    ("grp_party_mix", "Party: mixed dancers", 9, Group(10)),
    ("grp_cheer_line", "Cheer squad line", 9, Group(11)),
    ("grp_sports_fans", "Sports fans: cheer, drink, smoke", 9, Group(12)),
    ("grp_toast", "Toast: circle cheering with drinks", 9, Group(13)),
    ("grp_high_five", "Cheer face to face (cheer gesture clip)", 9, Group(14)),
    ("grp_bar_chat", "Standing chat with drinks", 9, Group(15)),
    ("grp_street_crew", "Street crew hanging out", 9, Group(16)),
    ("grp_pushups", "Workout pair: push-ups side by side", 9, Group(17)),
    ("grp_situps", "Workout pair: sit-ups facing", 9, Group(18)),
    ("grp_circuit", "Workout circuit: push-ups, sit-ups, squats, plank", 9, Group(19)),
    ("grp_stretch_pair", "Stretching pair facing", 9, Group(20)),
    ("grp_yoga_class", "Yoga class: instructor and three", 9, Group(21)),
    ("grp_meditation", "Meditation circle", 9, Group(22)),
    ("grp_fishing", "Fishing buddies", 9, Group(23)),
    ("grp_birdwatch", "Bird watching pair", 9, Group(24)),
    ("grp_queue", "Waiting in line", 9, Group(25)),
];

/// One group role: [right m, forward m, up m, heading offset deg] from you (role 0, always at
/// [0; 4]), and what that person plays.
type Role = ([f32; 4], Kind);
const O: [f32; 4] = [0.0; 4];
/// Four around a point `r` metres in front of you, all facing it.
const fn ring(r: f32) -> [[f32; 4]; 4] {
    [O, [r, r, 0.0, 90.0], [0.0, 2.0 * r, 0.0, 180.0], [-r, r, 0.0, -90.0]]
}
const R09: [[f32; 4]; 4] = ring(0.9);
const R07: [[f32; 4]; 4] = ring(0.7);
const R12: [[f32; 4]; 4] = ring(1.2);
/// Facing you, `d` metres ahead.
const fn face(d: f32) -> [f32; 4] {
    [0.0, d, 0.0, 180.0]
}
/// Side by side, `x` metres to your right, same heading.
const fn side(x: f32) -> [f32; 4] {
    [x, 0.0, 0.0, 0.0]
}
const CHEER_CLIP: Kind = a("gameplay@gestures@amb@male@neutral@standing", "mnu_pos_cheer_fronthigh_lr_001", LOOP);

/// Group activities for 2..=4 people, built only from the game's own scenarios and clips (no new
/// animation). (devcmd name, roles). Labels are the LIST rows that point here.
const GROUPS: [(&str, &[Role]); 26] = [
    ("beach_chat", &[(O, s("sit_ground")), (R09[1], s("sit_ground_drink")), (R09[2], s("sit_ground_cellphone"))]),
    ("picnic", &[(O, s("sit_ground_drink")), (R09[1], s("sit_ground")), (R09[2], s("sit_ground_drink")), (R09[3], s("sit_ground_read_book"))]),
    ("card_circle", &[(O, s("sit_ground_bored")), (R07[1], s("sit_ground")), (R07[2], s("sit_ground_bored")), (R07[3], s("sit_ground"))]),
    ("beach_read", &[(O, s("lying_ground_onback_read")), (side(1.0), s("lying_ground_onback_cellphone")), (side(2.0), s("lying_ground_onleft_read"))]),
    ("beach_tan", &[(O, s("lying_ground_sunbathe_faceup")), (side(0.9), s("lying_ground_sunbathe_facedown")), (side(1.8), s("lying_ground_sunbathe_faceup")), (side(2.7), s("lying_ground_sunbathe_facedown"))]),
    ("group_photo", &[(O, s("kneel_photograph")), ([-0.8, 3.0, 0.0, 180.0], s("stand_armscrossed")), (face(3.0), s("stand_cheer")), ([0.8, 3.0, 0.0, 180.0], s("stand_generic"))]),
    ("phone_crowd", &[(O, s("stand_dance_hiphop_med")), ([-1.2, 2.2, 0.0, 165.0], s("stand_cellphone_camera")), (face(2.4), s("stand_cellphone_camera")), ([1.2, 2.2, 0.0, -165.0], s("stand_cellphone_camera"))]),
    ("dance_circle", &[(O, s("stand_dance_hiphop_med")), (R12[1], s("stand_dance_hiphop_low")), (R12[2], s("stand_dance_hiphop_high")), (R12[3], s("stand_dance_hiphop_med"))]),
    ("latin_pair", &[(O, s("stand_dance_latin_med")), (face(1.0), s("stand_dance_latin_low"))]),
    ("techno_crew", &[(O, s("stand_dance_techno_med")), (R12[1], s("stand_dance_techno_low")), (R12[2], s("stand_dance_techno_high")), (R12[3], s("stand_dance_techno_med"))]),
    ("party_mix", &[(O, s("stand_dance_hiphop_high")), (R12[1], s("stand_dance_latin_high")), (R12[2], s("stand_dance_techno_high")), (R12[3], s("stand_dance_drunk_med"))]),
    ("cheer_line", &[(O, s("stand_cheer")), (side(0.8), s("stand_cheer")), (side(1.6), s("stand_cheer")), (side(2.4), s("stand_cheer"))]),
    ("sports_fans", &[(O, s("stand_cheer")), (side(0.8), s("stand_cheer_drink")), (side(1.6), s("stand_cheer_smoke"))]),
    ("toast", &[(O, s("stand_cheer_drink")), (R07[1], s("stand_cheer_drink")), (R07[2], s("stand_cheer_drink")), (R07[3], s("stand_cheer_drink"))]),
    ("high_five", &[(O, CHEER_CLIP), (face(0.9), CHEER_CLIP)]),
    ("bar_chat", &[(O, s("stand_drink")), (R07[1], s("stand_drink_gangvibe")), (R07[2], s("stand_smoke"))]),
    ("street_crew", &[(O, s("stand_generic_gangvibe")), (R09[1], s("stand_armscrossed_gangvibe")), (R09[2], s("stand_smoke_gangvibe")), (R09[3], s("stand_cellphone_gangvibe"))]),
    ("pushups", &[(O, s("kneel_pushups_ground")), (side(1.2), s("kneel_pushups_ground"))]),
    ("situps", &[(O, s("lying_ground_situps")), (face(2.2), s("lying_ground_situps"))]),
    ("circuit", &[(O, s("kneel_pushups_ground")), (side(1.5), s("lying_ground_situps")), (side(3.0), s("stand_squats")), (side(4.5), s("lying_plank"))]),
    ("stretch_pair", &[(O, s("stand_stretch")), (face(1.5), s("stand_stretch_arms"))]),
    ("yoga_class", &[(O, s("stand_stretch")), ([-1.4, 2.0, 0.0, 180.0], s("sit_ground_yoga")), (face(2.0), s("sit_ground_yoga")), ([1.4, 2.0, 0.0, 180.0], s("sit_ground_yoga"))]),
    ("meditation", &[(O, s("sit_ground_meditate")), (R09[1], s("sit_ground_meditate")), (R09[2], s("sit_ground_meditate")), (R09[3], s("sit_ground_meditate"))]),
    ("fishing", &[(O, s("stand_fishing")), (side(1.5), s("stand_fishing"))]),
    ("birdwatch", &[(O, s("stand_binoculars")), (side(0.8), s("stand_binoculars"))]),
    ("queue", &[(O, s("stand_wait")), ([0.0, -0.9, 0.0, 0.0], s("stand_cellphone")), ([0.0, -1.8, 0.0, 0.0], s("stand_armscrossed")), ([0.0, -2.7, 0.0, 0.0], s("stand_wait"))]),
];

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
        let spots: Vec<_> = LIST.iter().filter_map(|e| if let SpotGo(k) = e.3 { Some((e.0, k)) } else { None }).collect();
        assert_eq!(spots.len(), crate::scenespot::spots().len());
        for (name, k) in spots {
            assert_eq!(name, format!("spot_{}", crate::scenespot::spots()[k].name));
        }
    }

    #[test]
    fn anim_dict_holds_release_only_unused() {
        let mut h = Vec::new();
        assert!(hold_in(&mut h, Owner::Last, &[1, 2]).is_empty());
        assert!(hold_in(&mut h, Owner::Ped(9), &[2]).is_empty());
        // Last moves to dict 3: 1 is free, 2 is still used by the ped
        assert_eq!(hold_in(&mut h, Owner::Last, &[3]), vec![1]);
        assert_eq!(hold_in(&mut h, Owner::Ped(9), &[]), vec![2]);
        assert_eq!(hold_in(&mut h, Owner::Last, &[3]), Vec::<u32>::new());
        assert_eq!(hold_in(&mut h, Owner::Last, &[]), vec![3]);
        assert!(h.is_empty());
        for p in 0..(MAX_PED_HOLDS as u64 + 1) {
            let free = hold_in(&mut h, Owner::Ped(p), &[100 + p as u32]);
            assert_eq!(free, if p == MAX_PED_HOLDS as u64 { vec![100] } else { vec![] });
        }
    }

    #[test]
    fn unload_releases_each_held_dict_once() {
        let mut h = vec![(5, Owner::Last), (2, Owner::Ped(1)), (5, Owner::Ped(2))];
        assert_eq!(take_all(&mut h), vec![2, 5]);
        assert!(h.is_empty());
        assert!(take_all(&mut h).is_empty());
    }

    #[test]
    fn director_actions_keep_the_stop_list() {
        assert!(replaces_last(Owner::Last));
        assert!(!replaces_last(Owner::Ped(7)));
    }

    #[test]
    fn gone_director_peds_release_their_dicts() {
        let mut h = Vec::new();
        hold_in(&mut h, Owner::Last, &[1]);
        hold_in(&mut h, Owner::Ped(7), &[1, 2]);
        hold_in(&mut h, Owner::Ped(8), &[3]);
        hold_in(&mut h, Owner::Ped(9), &[3]);
        // 7 and 8 deleted: 2 is free, 1 is still Last's, 3 still ped 9's
        assert_eq!(drop_gone(&mut h, |p| p == 9), vec![2]);
        assert_eq!(h, vec![(1, Owner::Last), (3, Owner::Ped(9))]);
        assert_eq!(drop_gone(&mut h, |_| false), vec![3]);
        assert_eq!(h, vec![(1, Owner::Last)]);
    }

    #[test]
    fn a_reused_slot_is_not_the_held_ped() {
        let (mut h, mut ids) = (Vec::new(), Vec::new());
        hold_in(&mut h, Owner::Ped(7), &[2]);
        note_holder(&mut ids, &h, Owner::Ped(7), Some(0xA));
        hold_in(&mut h, Owner::Ped(8), &[3]);
        note_holder(&mut ids, &h, Owner::Ped(8), Some(0xB));
        assert_eq!(ids, vec![(7, 0xA), (8, 0xB)]);
        // 7's slot now holds another model, 8 is the same ped: a position alone would keep both
        let now = |p: u64| match p {
            7 => Some(0xC),
            8 => Some(0xB),
            _ => None,
        };
        let there = |p: u64, rec: Option<u64>| now(p).is_some() && crate::director::same_entity(rec, now(p));
        assert_eq!(drop_gone(&mut h, |p| ped_alive_in(&ids, p, there)), vec![2]);
        assert_eq!(h, vec![(3, Owner::Ped(8))]);
        // a stopped ped's record goes with its hold
        hold_in(&mut h, Owner::Ped(8), &[]);
        note_holder(&mut ids, &h, Owner::Ped(8), Some(0xB));
        assert!(ids.is_empty());
    }

    #[test]
    fn names_are_unique() {
        for (i, x) in LIST.iter().enumerate() {
            assert!(LIST[i + 1..].iter().all(|y| y.0 != x.0), "duplicate action {}", x.0);
        }
    }

    #[test]
    fn reset_stops_only_what_ran() {
        assert!(!needs_reset(&[], 0), "nothing ran: the player is not touched");
        assert!(needs_reset(&[[1, 0]], 0));
        assert!(needs_reset(&[], 1));
    }

    #[test]
    fn groups_are_well_formed() {
        assert!(GROUPS.len() >= 20);
        for (i, (n, roles)) in GROUPS.iter().enumerate() {
            assert!(GROUPS[i + 1..].iter().all(|y| y.0 != *n), "duplicate group {n}");
            assert!((2..=4).contains(&roles.len()), "{n}: {} roles", roles.len());
            assert_eq!(roles[0].0, O, "{n}: role 0 is you, at the anchor");
            for (o, k) in roles.iter() {
                assert!(o.iter().all(|x| x.is_finite()) && o[..3].iter().all(|x| x.abs() <= 6.0), "{n}: offset {o:?}");
                assert!(matches!(k, Scenario(_) | Anim(..)), "{n}: roles play scenarios or clips only");
            }
            // exactly one menu row points at each group, in the group category
            let rows: Vec<_> = LIST.iter().filter(|e| matches!(e.3, Group(g) if g == i)).collect();
            assert_eq!(rows.len(), 1, "{n}: menu rows");
            assert_eq!(rows[0].2, 9);
        }
        assert!(LIST.iter().all(|e| !matches!(e.3, Group(g) if g >= GROUPS.len())));
    }

    #[test]
    fn ring_faces_the_centre() {
        // the person at a ring offset, turned by its heading, looks at the ring centre
        let c = (0.0f32, 0.9f32);
        for o in &R09[1..] {
            let h = o[3].to_radians();
            let look = (-h.sin(), h.cos());
            let to = (c.0 - o[0], c.1 - o[1]);
            let n = to.0.hypot(to.1);
            assert!((look.0 * to.0 / n + look.1 * to.1 / n - 1.0).abs() < 1e-4, "{o:?}");
        }
    }

    #[test]
    fn ground_lying_poses_are_clips() {
        for n in ["lie_up", "lie_down"] {
            let k = &LIST.iter().find(|x| x.0 == n).unwrap().3;
            assert!(matches!(k, Anim(..)), "{n} must play a clip, not a scenario that needs a chair");
        }
    }

    #[test]
    fn catalog_dances_are_loaded_clips() {
        let k = |n: &str| LIST.iter().find(|x| x.0 == n).unwrap().3;
        assert!(matches!(k("twerk"), Anim(d, c, fl) if d == joaat("ambient@scenarios@stand@dance@twerk@female_a@average@base") && c == joaat("base") && fl & LOOP != 0));
        assert!(matches!(k("dance_sexy_techno"), Anim(d, _, fl) if d == joaat("ambient@scenarios@stand@dance@techno@sexy@low@female_a@average@base") && fl & LOOP != 0));
    }

    #[test]
    fn ground_clips_snap_and_bend_holds() {
        let k = |n: &str| LIST.iter().find(|x| x.0 == n).unwrap().3;
        for n in ["lie_up", "lie_down", "sit_ground_clip"] {
            assert!(matches!(k(n), Anim(_, _, fl) if fl & GROUND != 0 && fl & LOOP != 0), "{n}");
        }
        assert!(matches!(k("sit_ground_clip"), Anim(d, ..) if d == joaat("ambient@scenarios@sit@ground@bored@female_a@average@base")));
        let Anim(d, c, fl) = k("bend_hold") else { panic!("bend_hold must be a clip") };
        assert!(fl & LOOP != 0 && fl & SLOW != 0);
        let b = anim_params(d, c, fl);
        assert_eq!(f32::from_le_bytes(b[0x20..0x24].try_into().unwrap()), 1.0);
        // our marker bits never reach the game
        assert_eq!(u64::from_le_bytes(b[0x38..0x40].try_into().unwrap()), LOOP);
        let Anim(d, c, fl) = k("lie_up") else { panic!() };
        assert_eq!(u64::from_le_bytes(anim_params(d, c, fl)[0x38..0x40].try_into().unwrap()), LOOP);
    }
}

/// Menu item ids: STOP and TARGET, then one per action.
pub const BASE: usize = 2000;
pub const STOP: usize = BASE;
pub const TARGET: usize = BASE + 1;
pub const FIRST: usize = BASE + 2;
pub const END: usize = FIRST + LIST.len();

pub static ALL: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());

/// Who holds a requested anim dict: the menu/devcmd action (the one `stop` ends) or a director
/// ped (ended by `stop_on` or by its next action).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    Last,
    Ped(u64),
}

/// Requested anim dicts and the running action that uses each.
static HELD: Mutex<Vec<(u32, Owner)>> = Mutex::new(Vec::new());
/// Director peds remembered in HELD; past this the oldest hold is dropped.
const MAX_PED_HOLDS: usize = 64;

/// Makes `dicts` the dicts `owner` uses (empty: it stopped) and returns the dicts nobody uses
/// any more, which the caller then releases. Done before loading so a release cannot undo
/// the request of a dict that the new action needs.
fn hold_in(held: &mut Vec<(u32, Owner)>, owner: Owner, dicts: &[u32]) -> Vec<u32> {
    let mut old: Vec<u32> = held.iter().filter(|h| h.1 == owner).map(|h| h.0).collect();
    held.retain(|h| h.1 != owner);
    for &d in dicts {
        if !held.contains(&(d, owner)) {
            held.push((d, owner));
        }
    }
    while held.iter().filter(|h| matches!(h.1, Owner::Ped(_))).count() > MAX_PED_HOLDS {
        let i = held.iter().position(|h| matches!(h.1, Owner::Ped(_))).unwrap();
        old.push(held.remove(i).0);
    }
    old.sort_unstable();
    old.dedup();
    old.retain(|d| !held.iter().any(|h| h.0 == *d));
    old
}

/// Drops the holds of director peds that `alive` says are gone (deleted without `stop`) and
/// returns the dicts nobody uses any more.
fn drop_gone(held: &mut Vec<(u32, Owner)>, alive: impl Fn(u64) -> bool) -> Vec<u32> {
    let mut old = Vec::new();
    held.retain(|h| match h.1 {
        Owner::Ped(p) if !alive(p) => {
            old.push(h.0);
            false
        }
        _ => true,
    });
    old.sort_unstable();
    old.dedup();
    old.retain(|d| !held.iter().any(|h| h.0 == *d));
    old
}

fn replaces_last(owner: Owner) -> bool {
    owner == Owner::Last
}

/// Model info of each director ped in HELD when it took its hold, to tell it from a ped that
/// later took its freed pool slot (the Director's own check). Kept to the peds in HELD.
static PED_IDENT: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

/// The ped is still in the game and still the one recorded in `idents`, as `there` judges it.
fn ped_alive_in(idents: &[(u64, u64)], p: u64, there: impl Fn(u64, Option<u64>) -> bool) -> bool {
    there(p, idents.iter().find(|x| x.0 == p).map(|x| x.1))
}

fn ped_alive(p: u64) -> bool {
    ped_alive_in(&PED_IDENT.lock().unwrap(), p, crate::director::still_there)
}

/// Keeps `idents` to the peds holding dicts in `held`, recording `owner`'s model `arch` if it holds.
fn note_holder(idents: &mut Vec<(u64, u64)>, held: &[(u32, Owner)], owner: Owner, arch: Option<u64>) {
    let peds: Vec<u64> = held.iter().filter_map(|h| match h.1 {
        Owner::Ped(p) => Some(p),
        Owner::Last => None,
    }).collect();
    match owner {
        Owner::Ped(p) if peds.contains(&p) => crate::director::note_ident(idents, &peds, p, arch),
        _ => idents.retain(|e| peds.contains(&e.0)),
    }
}

fn hold(owner: Owner, dicts: &[u32]) {
    let free = {
        let mut held = HELD.lock().unwrap();
        let mut free = drop_gone(&mut held, |p| Owner::Ped(p) == owner || ped_alive(p));
        free.extend(hold_in(&mut held, owner, dicts));
        let arch = match owner {
            Owner::Ped(p) => crate::director::archetype(p),
            Owner::Last => None,
        };
        note_holder(&mut PED_IDENT.lock().unwrap(), &held, owner, arch);
        free.sort_unstable();
        free.dedup();
        free
    };
    if !free.is_empty() {
        st::call(move || {
            for d in free {
                native(REMOVE_ANIM_DICT, &[u64::from(d)]);
            }
        });
    }
}

/// Every dict still held, once each, and the list emptied (unload).
fn take_all(held: &mut Vec<(u32, Owner)>) -> Vec<u32> {
    let mut v: Vec<u32> = std::mem::take(held).into_iter().map(|h| h.0).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Unload (script thread still open, lib.rs ws_stop): release every anim dict we still hold. The
/// list lives in this DLL, so after a hot reload nobody would ever REMOVE_ANIM_DICT these (stress4).
pub fn release_all() {
    let free = take_all(&mut HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    if free.is_empty() {
        return;
    }
    let n = free.len();
    let ok = st::call(move || {
        for d in free {
            native(REMOVE_ANIM_DICT, &[u64::from(d)]);
        }
    })
    .is_some();
    crate::log::line(&format!("actions: unload: {n} anim dict(s) {}", if ok { "released" } else { "NOT released, script thread did not answer" }));
}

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
        STOP => tr("Stop actions").into(),
        TARGET => format!("{}: {}", tr("Play on"), if ALL.load(Ordering::Relaxed) { tr("all nearby people") } else { tr("you") }),
        i if (FIRST..END).contains(&i) => match LIST[i - FIRST].3 {
            SceneCast => format!("{}: {}", tr("Scenes played by"), crate::scene::CAST.lock().unwrap().label()),
            // Paired respawn scenes have translated labels (scene::tr_labels); tr leaves the rest as they are.
            Scene(_) => crate::lang::tr(LIST[i - FIRST].1).into(),
            SpotGo(k) => format!("{}: {}", tr("Go to scene spot"), tr(crate::scenespot::spots()[k].label)),
            _ => LIST[i - FIRST].1.into(),
        },
        _ => String::new(),
    }
}

pub fn help(id: usize) -> &'static str {
    match id {
        STOP => tr("Ends the action on you and on the people you made act"),
        TARGET => tr("Enter / Left / Right: you, or up to 10 people within 15 m"),
        i if (FIRST..END).contains(&i) => match LIST[i - FIRST].3 {
            SceneCast => tr("Enter: you + nearest, nearest people, or the two nearest"),
            Scene(k) => crate::scenespot::hint(crate::scene::LIST[k].name).unwrap_or_else(|| tr("Plays the game's own multi-person scene; Stop actions ends it")),
            SpotGo(_) => tr("Teleports the player you control now to this spot (ground probe, else the script's z); the scenes listed for it only play there"),
            Group(_) => tr("You and the 1 to 3 nearest people, placed around you, each playing a game animation; Stop actions ends it"),
            _ => tr("Plays this game animation; loops or holds where it can"),
        },
        _ => tr("Plays this game animation; loops or holds where it can"),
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
                format!("{}: {}", tr("Scenes played by"), c.label())
            }
            Scene(k) => crate::scene::play(g, k, *crate::scene::CAST.lock().unwrap()),
            SpotGo(k) => crate::scenespot::go(g, crate::scenespot::spots()[k].name),
            Group(k) => play_group(g, k),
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
        "clear_near" => clear_near(g),
        n if let Some(r) = crate::dances::run_name(g, n, all) => r,
        n => match LIST.iter().position(|e| e.0 == n) {
            Some(i) => match LIST[i].3 {
                Scene(k) => crate::scene::play(g, k, *crate::scene::CAST.lock().unwrap()),
                SceneCast => String::new(),
                SpotGo(k) => crate::scenespot::go(g, crate::scenespot::spots()[k].name),
                Group(k) => play_group(g, k),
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
    let Ok(me) = crate::game::current_player_ped(g) else { return Vec::new() };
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
    let blend = if flags & SLOW != 0 { 1.0f32 } else { 0.25 };
    put(&mut b, 0x20, &blend.to_le_bytes());
    put(&mut b, 0x24, &blend.to_le_bytes());
    put(&mut b, 0x28, &(-1i32).to_le_bytes());
    put(&mut b, 0x38, &(flags & !OUR_BITS).to_le_bytes());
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
    play_list(g, i, targets(g, all), all, Owner::Last)
}

/// Devcmd names of the actions that play on one person (scenes excluded).
pub fn names() -> Vec<&'static str> {
    LIST.iter().filter(|e| !matches!(e.3, Scene(_) | SceneCast | SpotGo(_) | Group(_))).map(|e| e.0).collect()
}

/// Director: plays action `name` on one ped (entity address), not on you.
pub fn run_on(g: &Game, name: &str, ped: u64) -> String {
    match LIST.iter().position(|e| e.0 == name) {
        Some(i) if matches!(LIST[i].3, Scene(_) | SceneCast | SpotGo(_)) => format!("{name} is a scene: use dir scene"),
        Some(i) if matches!(LIST[i].3, Group(_)) => format!("{name} is a group activity: play it with act {name}"),
        Some(i) => play_list(g, i, vec![ped], true, Owner::Ped(ped)),
        None => format!("no action {name} (act list)"),
    }
}

/// Plugin puppets: as `run_on`, but a scenario plays as its own base clip (the game does not start
/// scenarios on plugin peds), so `/e` always shows something on a puppet.
pub fn run_on_puppet(g: &Game, name: &str, ped: u64) -> String {
    match LIST.iter().position(|e| e.0 == name) {
        Some(i) if matches!(LIST[i].3, Scenario(_)) => {
            let (_, label, _, kind) = LIST[i];
            play_kind(g, label, puppet_kind(g, kind, ped), vec![ped], true, Owner::Ped(ped))
        }
        _ => run_on(g, name, ped),
    }
}

/// Plugin puppets: a numbered variant, a scenario one played as its base clip.
pub(crate) fn play_variant_on_puppet(g: &Game, name: &str, v: crate::dances::V, ped: u64) -> String {
    match v {
        crate::dances::V::S(n) => play_kind(g, name, puppet_kind(g, Scenario(joaat(n)), ped), vec![ped], true, Owner::Ped(ped)),
        _ => play_variant_on(g, name, v, ped),
    }
}

const IS_PED_MALE: u64 = 0x8B77_45B9_9260_A055;

/// A scenario as the clip a puppet can play (puppetclips.rs); anything else as it is.
fn puppet_kind(g: &Game, kind: Kind, ped: u64) -> Kind {
    let Scenario(h) = kind else { return kind };
    let base = g.base;
    let male = st::call(move || {
        let p = st::handle_of(base, ped);
        native(IS_PED_MALE, &[p[0], p[1]]).map(|r| r[0] & 0xff != 0)
    })
    .flatten()
    .unwrap_or(false);
    match crate::puppetclips::clip_dict(h, male) {
        Some(d) => {
            log!("actions: puppet scenario {h:#x} as the clip {d} base (male {male})");
            Anim(joaat(d), joaat("base"), LOOP | if crate::puppetclips::on_ground(d) { GROUND } else { 0 })
        }
        None => {
            log!("actions: puppet scenario {h:#x} has no clip, started as a scenario");
            kind
        }
    }
}

/// Director: the ped is being deleted (or is gone): release the dicts only it used, no task call.
pub fn forget_ped(ped: u64) {
    hold(Owner::Ped(ped), &[]);
}

/// Director: clears the tasks of one ped; `unfreeze` also lets go of a ped a ground clip froze
/// (false when the director froze it on purpose).
pub fn stop_on(g: &Game, ped: u64, unfreeze: bool) -> String {
    let base = g.base;
    let r = st::call(move || {
        let p = st::handle_of(base, ped);
        let ok = native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]).is_some();
        // a ground clip (lie_up, lie_down, sit_ground_clip) froze the ped on the floor
        if unfreeze {
            native(FREEZE_ENTITY_POSITION, &[p[0], p[1], 0]);
        }
        ok
    });
    hold(Owner::Ped(ped), &[]);
    if r == Some(true) { "stopped".into() } else { tr("the script thread did not answer").into() }
}

fn play_list(g: &Game, i: usize, others: Vec<u64>, all: bool, owner: Owner) -> String {
    let (_, name, _, kind) = LIST[i];
    play_kind(g, name, kind, others, all, owner)
}

/// dances.rs: plays one numbered variant (a scenario, or a looped clip whose dict is loaded first)
/// on you, or on the nearby people when `all`.
/// Plays one numbered variant on one ped (entity address), not on the player.
pub(crate) fn play_variant_on(g: &Game, name: &str, v: crate::dances::V, ped: u64) -> String {
    let kind = match v {
        crate::dances::V::S(n) => Scenario(joaat(n)),
        crate::dances::V::C(d, c) => Anim(joaat(d), joaat(c), LOOP),
    };
    play_kind(g, name, kind, vec![ped], true, Owner::Ped(ped))
}

pub(crate) fn play_variant(g: &Game, name: &str, v: crate::dances::V, all: bool) -> String {
    let kind = match v {
        crate::dances::V::S(n) => Scenario(joaat(n)),
        crate::dances::V::C(d, c) => Anim(joaat(d), joaat(c), LOOP),
    };
    play_kind(g, name, kind, targets(g, all), all, Owner::Last)
}

fn play_kind(g: &Game, name: &str, kind: Kind, others: Vec<u64>, all: bool, owner: Owner) -> String {
    let dicts: Vec<u32> = if let Anim(d, _, _) = kind { vec![d] } else { Vec::new() };
    hold(owner, &dicts);
    if let Anim(dict, _, _) = kind
        && !load_dict(dict)
    {
        return format!("{name}: {}", tr("the animation did not load"));
    }
    let base = g.base;
    // ground clips: each ped's ground position, probed before the script-thread call
    let grounded = matches!(kind, Anim(_, _, fl) if fl & GROUND != 0);
    let mut floor: Vec<(u64, [f32; 3])> = Vec::new();
    if grounded {
        let me_ent = crate::game::current_player_ped(g).ok();
        for e in me_ent.into_iter().filter(|_| !all).chain(others.iter().copied()).take(MAX_PEOPLE + 1) {
            if let Some(p) = crate::game::world_position(e)
                && let Some(gz) = crate::spawn::ground_z(g, p[0], p[1], p[2] + 1.5)
            {
                floor.push((e, [p[0], p[1], gz + GROUND_LIFT]));
            }
        }
    }
    let done = st::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        let floor: Vec<([u64; 2], [f32; 3])> = floor.into_iter().map(|(e, w)| (st::handle_of(base, e), w)).collect();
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
                    let at = floor.iter().find(|x| x.0 == p).map(|x| x.1);
                    if let Some(w) = at {
                        let v = st::v3(w);
                        c(st::SET_ENTITY_COORDS, &[v[0], v[1], 0, 1, 1, 0, f(-1.0)]);
                        c(FREEZE_ENTITY_POSITION, &[1]);
                    }
                    let prm = anim_params(d, k, fl);
                    c(PLAY_ENTITY_SCRIPTED_ANIM, &[prm.as_ptr() as u64]);
                }
                Jump => c(TASK_JUMP, &[1]),
                Climb => c(TASK_CLIMB, &[1]),
                SkyDive => c(TASK_SKY_DIVE, &[1]),
                Cower => c(TASK_COWER, &[0xffff_ffff, me[0], me[1], 0]),
                HandsUp => c(TASK_HANDS_UP, &[0xffff_ffff, 0, 0, 0xffff_ffff, 0]),
                Scene(_) | SceneCast | SpotGo(_) | Group(_) => {}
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
            // Only your own actions become what Stop actions undoes: a director action on one ped
            // must not replace that list (its people would stay frozen / blocking events).
            if replaces_last(owner) {
                *LAST.lock().unwrap() = peds;
            }
            if all { format!("{name}: {}", tr("{n} people").replacen("{n}", &n.to_string(), 1)) } else { name.to_string() }
        }
        None => tr("the script thread did not answer").into(),
    }
}

/// Plays group activity `gi` of GROUPS: you are role 0 and stay where you are; the nearest
/// people take the other roles, moved to their offset and turned to their heading relative to you.
fn play_group(g: &Game, gi: usize) -> String {
    let Some(&(_, roles)) = GROUPS.get(gi) else { return tr("no such group").into() };
    let label = LIST.iter().find(|e| matches!(e.3, Group(k) if k == gi)).map_or("group", |e| e.1);
    let dicts: Vec<u32> = roles.iter().filter_map(|r| if let Anim(d, _, _) = r.1 { Some(d) } else { None }).collect();
    hold(Owner::Last, &dicts);
    for (_, k) in roles {
        if let Anim(d, _, _) = *k
            && !load_dict(d)
        {
            return format!("{label}: {}", tr("the animation did not load"));
        }
    }
    let Ok(me) = crate::game::current_player_ped(g) else { return tr("no player").into() };
    let Some(p0) = crate::game::world_position(me) else { return tr("no position").into() };
    let mut peds = vec![me];
    peds.extend(group_candidates(g, me, p0).into_iter().take(roles.len() - 1));
    let h0 = st::entity_cmd(g.base, me, GET_ENTITY_HEADING, &[]).map(|r| f32::from_bits(r[0] as u32)).filter(|h| h.is_finite()).unwrap_or(0.0);
    let (sh, ch) = h0.to_radians().sin_cos();
    for (r, &ped) in peds.iter().enumerate().skip(1) {
        let o = roles[r].0;
        let at = [p0[0] + o[0] * ch - o[1] * sh, p0[1] + o[0] * sh + o[1] * ch, p0[2] + o[2]];
        if at.iter().all(|x| x.is_finite()) {
            crate::spawn::teleport(g, ped, at);
        }
        st::entity_cmd(g.base, ped, SET_ENTITY_HEADING, &[f(h0 + o[3])]);
    }
    let base = g.base;
    let kinds: Vec<Kind> = roles.iter().map(|r| r.1).collect();
    let done = st::call(move || {
        let me_h = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        let mut out = Vec::new();
        for (r, ped) in peds.into_iter().enumerate() {
            let p = st::handle_of(base, ped);
            let c = |id: u64, rest: &[u64]| {
                native(id, &[&p[..], rest].concat());
            };
            if p != me_h {
                c(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[1]);
            }
            c(CLEAR_PED_TASKS, &[1, 0]);
            match kinds[r] {
                Scenario(h) => c(TASK_START_SCENARIO_IN_PLACE_HASH, &[u64::from(h), 0, 1, 0, f(-1.0), 0]),
                Anim(d, k, fl) => {
                    let prm = anim_params(d, k, fl);
                    c(PLAY_ENTITY_SCRIPTED_ANIM, &[prm.as_ptr() as u64]);
                }
                _ => {}
            }
            if p != me_h {
                c(SET_PED_KEEP_TASK, &[1]);
            }
            out.push(p);
        }
        Some(out)
    })
    .flatten();
    match done {
        Some(h) => {
            let n = h.len();
            *LAST.lock().unwrap() = h;
            if n < 2 { format!("{label}: {}", tr("nobody near to join")) } else { format!("{label}: {}", tr("{n} people").replacen("{n}", &n.to_string(), 1)) }
        }
        None => tr("the script thread did not answer").into(),
    }
}

/// Living humans near you (entity pointers), nearest first.
fn group_candidates(g: &Game, me: u64, p: [f32; 3]) -> Vec<u64> {
    let base = g.base;
    let mut near: Vec<(f32, u64)> = crate::people::peds_near(g, me, p, RADIUS)
        .into_iter()
        .filter(|&e| e != me)
        .filter_map(|e| crate::game::world_position(e).map(|q| ((q[0] - p[0]).hypot(q[1] - p[1]), e)))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let near: Vec<u64> = near.into_iter().take(MAX_PEOPLE).map(|x| x.1).collect();
    st::call(move || {
        near.into_iter()
            .filter(|&e| {
                let h = st::handle_of(base, e);
                let yes = |id: u64, rest: &[u64]| native(id, &[&h[..], rest].concat()).is_some_and(|r| r[0] & 0xff != 0);
                h[0] != 0 && yes(DOES_ENTITY_EXIST, &[]) && !yes(IS_PED_DEAD_OR_DYING, &[1]) && yes(IS_PED_HUMAN, &[])
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default()
}

/// Deletes every ped within CLEAR_RADIUS of you (not you, not the people you play as).
fn clear_near(g: &Game) -> String {
    let Ok(me) = crate::game::current_player_ped(g) else { return tr("no player").into() };
    let Some(p) = crate::game::world_position(me) else { return tr("no position").into() };
    let near: Vec<u64> = crate::people::peds_near(g, me, p, CLEAR_RADIUS).into_iter().filter(|&e| e != me).collect();
    let base = g.base;
    // your own ped stays alive while you play as someone else: Back to yourself needs it
    let own = crate::swap::original();
    let n = st::call(move || {
        let mine = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]);
        let mut n = 0;
        for e in near {
            let mut h = st::handle_of(base, e);
            if h[0] == 0 || Some(h) == mine || Some(h) == own || native(DOES_ENTITY_EXIST, &h).is_none_or(|r| r[0] & 0xff == 0) {
                continue;
            }
            native(SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 1, 1]);
            native(DELETE_PED, &[h.as_mut_ptr() as u64]);
            n += 1;
        }
        n
    });
    match n {
        Some(n) => tr("{n} people cleared within {r} m").replacen("{n}", &n.to_string(), 1).replacen("{r}", &CLEAR_RADIUS.to_string(), 1),
        None => tr("the script thread did not answer").into(),
    }
}

/// Something to undo by Reset everything: your own action ran (LAST lists you and the people
/// it played on), or a scene runs.
fn needs_reset(last: &[[u64; 2]], scenes: usize) -> bool {
    !last.is_empty() || scenes > 0
}

/// Menu > Reset everything: as Stop actions (unfreezes a ground clip, gives people their own
/// tasks back), but only when an action or scene ran, so a player in a car is not touched.
pub fn reset(g: &Game) {
    if needs_reset(&LAST.lock().unwrap(), crate::scene::running()) {
        crate::log!("actions: reset: {}", stop(g));
    }
}

fn stop(_g: &Game) -> String {
    if crate::scene::running() > 0 {
        crate::scene::stop();
    }
    let others = std::mem::take(&mut *LAST.lock().unwrap());
    hold(Owner::Last, &[]);
    let r = st::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        let mut n = 0;
        for p in std::iter::once(me).chain(others.into_iter().filter(|&p| p != me)) {
            if native(DOES_ENTITY_EXIST, &p).is_some_and(|r| r[0] & 0xff != 0) {
                native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]);
                // ground clips froze the ped on the floor
                native(FREEZE_ENTITY_POSITION, &[p[0], p[1], 0]);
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
        Some(n) => format!("{} ({n})", tr("actions stopped")),
        None => tr("the script thread did not answer").into(),
    }
}
