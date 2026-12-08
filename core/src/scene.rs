// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Anim scenes: the game's multi-actor scenes (strip club dances, the sex robots, ...), played on
//! you or the people near you. See mod-src/SCENES.md for how this was found.
//!
//! CREATE_ANIM_SCENE (0x6E60C14FB1196778) returns a managed script object of class
//! 0xC4C00828E4029999 (AnimScene). Everything else is a method of that class. The class is an
//! interface the engine fills at boot (0x1d7b380): for each slot it looks up the method hash and
//! binds a native-style handler, `fn(ctx)` with ctx = {args, ret, argc, retc} like any native.
//! args[0] is the object; the handler reads the engine scene id at object+0x10 and ignores the rest
//! of the object, so we keep only the id and hand the handlers a small fake object holding it
//! (the managed object may be collected or moved; the id stays valid while the scene lives).

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{self as st, PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::time::Duration;

const CREATE_ANIM_SCENE: u64 = 0x6E60_C14F_B119_6778;
const IS_PED_MALE: u64 = 0x8B77_45B9_9260_A055;
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;
const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: u64 = 0x9268_240B_6075_56B2;
const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PED_HUMAN: u64 = 0x566D_8862_467F_F9E2;
/// The vehicle the scripts pass for a vehicle role (hauntedfreeway func_009D8E): the one the ped is
/// using (rva 0x4BF5050), else the last one it used (rva 0x4BCB520).
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const GET_LAST_VEHICLE_PED_WAS_USING: u64 = 0x1BAF_6545_A8D3_4CFD;
/// How far (m) from the first actor a vehicle may be to take a vehicle role.
const VEHICLE_RANGE: f32 = 20.0;

/// AnimScene method handlers (RVA in game_scarlett_master.exe 1.0.2.1, first 8 bytes for a check).
/// Script slot -> method hash -> name (openrage names-methods.tsv).
struct M(u64, [u8; 8]);
const LOAD: M = M(0x019a_b850, [0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x01, 0x48]); // slot 0, 0x903552FE Load()
const IS_LOADING: M = M(0x05ab_f7b0, [0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8b, 0x01]); // slot 1, 0x152D01D0 IsLoading(0)
const IS_LOADED: M = M(0x04bf_d760, [0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8b, 0x01]); // slot 2, 0xC5177966 IsLoaded(0)
const START: M = M(0x04bf_e460, [0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x01, 0x48]); // slot 26, 0xB72C5E85 Start()
const ABORT: M = M(0x04bf_e530, [0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x11, 0x4c]); // slot 28, 0xB0DE2385 Abort(1,0,0)
const IS_FINISHED: M = M(0x04bf_e790, [0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8b, 0x01]); // slot 31, 0x656E7CC9 IsFinished(0)
const SET_ORIGIN: M = M(0x04bf_f370, [0x48, 0x83, 0xec, 0x58, 0x48, 0x8b, 0x11, 0x4c]); // slot 48, 0x5EC0ED81 SetOrigin(pos, rot, 2)
const SET_ENTITY: M = M(0x04bf_fc30, [0x56, 0x48, 0x83, 0xec, 0x40, 0x48, 0x89, 0xce]); // slot 56, 0xD54B0BF6 SetEntity(role, ped, 0)
const SET_BOOL: M = M(0x04c0_0420, [0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x11, 0x4c]); // slot 63, 0x21CAE173 SetBool(key, b, 0)
const SET_STRING: M = M(0x05bb_5700, [0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce]); // slot 72, 0x9F72484A SetString(key, hash, 0)

/// Roles as the strip club script (0x074C5C69) uses them.
const CUSTOMER_M: u32 = 0x257E_5BAC;
const CUSTOMER_F: u32 = 0x2FE5_AF54;
const DANCER: u32 = 0x611C_A455;
/// Second club role: the player on a stage or cage scene, the second dancer in the VIP finale.
const SECOND: u32 = 0x2F85_C120;
/// Private dance (0x4369A9E0): the dancer, and the second dancer when two customers watch.
const PRIVATE_DANCER: u32 = 0xD5D7_3112;
const PRIVATE_DANCER2: u32 = 0x8988_AA2D;
/// VIP dance mood (SetString 0xBC27D5D4): 0x3A423FE8 (enjoying), 0x0C801D6C (the other one).
const MOOD: u32 = 0xBC27_D5D4;
const MOVE: u32 = 0xBD60_2C74;

#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// Customer: male or female role by IS_PED_MALE of whoever plays it.
    Customer,
    Fixed(u32),
    /// A further role the first actor also takes (no extra person). Listed after the other roles.
    Also(u32),
    /// A vehicle, not a person: the one the first actor is using, else the last one it used, else the
    /// nearest to it (within VEHICLE_RANGE). Listed after the people roles.
    Vehicle(u32),
}


pub struct Def {
    pub name: &'static str,
    pub label: &'static str,
    /// Scene for a male customer (or first actor without a customer role), then for a female one.
    scene: [u32; 2],
    flags: u64,
    roles: &'static [Role],
    /// SetString key, then its value for a male and for a female customer (or first actor).
    strings: &'static [(u32, [u32; 2])],
    bools: &'static [(u32, u64)],
    /// Role index whose actor (or vehicle) gives the origin (position and heading), as the scripts do.
    origin: usize,
}

const CF: u64 = 0x808_0000;

/// The paired respawn scenes (the switch in 0x08D17348 func_37EB0A and story000 func_1679A3 /
/// func_2BDC1D): ground, ground_lie_down, wall_lean_beer, bench, railing, wall_lean, car, stand,
/// car_lean, stand_hug, stand_lean_shoulder. All set the player and the partner as Jason / Lucia by
/// sex and SetString 0x4BAE1903 (func_37EDED) the same way.
pub const PAIRED: [u32; 11] = [0x3616_ACCB, 0x61A3_3391, 0x6F83_6F5B, 0xEB51_FEA7, 0x2D30_548B, 0x3196_DB56, 0xC2CE_ECCE, 0xD448_6189, 0xDB7D_0728, 0xA03F_A52A, 0xB321_B165];
/// Respawn point kinds (the record's +0xBC): rsp_sit_bench, rsp_lean_car.
pub const RSP_SIT_BENCH: u32 = 0xD764_A948;
pub const RSP_LEAN_CAR: u32 = 0xD467_6F9C;

pub const fn is_paired(scene: u32) -> bool {
    let mut i = 0;
    while i < PAIRED.len() {
        if PAIRED[i] == scene {
            return true;
        }
        i += 1;
    }
    false
}

/// CREATE_ANIM_SCENE flags a respawn scene gets (story000 0x0E8E47D1 func_0CEFE8): `scene` is the
/// respawn record's +0xB8 (the scene), `kind` its +0xBC (the point kind; 0 = none of the two below).
/// 32 always; 64 unless the point is a bench (kind rsp_sit_bench or one of the four rsp_sit_bench
/// scenes) or a car lean; 1024 only for a car lean (kind rsp_lean_car, rsp_leancar 0x86D62180, the
/// paired car 0xC2CEECCE or car_lean 0xDB7D0728).
pub const fn respawn_flags(scene: u32, kind: u32) -> u64 {
    let lean_car = kind == RSP_LEAN_CAR || matches!(scene, 0x86D6_2180 | 0xC2CE_ECCE | 0xDB7D_0728);
    let bench = kind == RSP_SIT_BENCH || matches!(scene, 0xBAEE_DAB0 | 0xE76A_98C3 | 0x096D_9DAB | 0x4176_6395);
    let mut f = 32;
    if !bench && !lean_car {
        f |= 64;
    }
    if lean_car {
        f |= 1024;
    }
    f
}
/// A paired respawn played away from a respawn point: no point kind.
const fn rsp(scene: u32) -> u64 {
    respawn_flags(scene, 0)
}
/// SetString 0x4BAE1903 ("s_trigger") at create for the paired respawns on a plain vehicle (func_37EDED).
const RSP_TRIGGER: (u32, [u32; 2]) = (0x4BAE_1903, [0xB853_4739, 0xB676_DE89]);
use Role::*;
/// Every role, SetString/SetBool and create flag below is what the scripts pass (see SCENES.md).
pub const LIST: [Def; 70] = [
    // Strip club: private dance; customer = player, dancer 0xD5D73112 (set when the dancer arrives).
    Def { name: "private", label: "Scene: private dance", scene: [0x4369_A9E0; 2], flags: 0, roles: &[Customer, Fixed(PRIVATE_DANCER)], strings: &[(0xDB78_C9B2, [0xBF13_2336, 0x201F_1818])], bools: &[(0xC14F_2D02, 0)], origin: 1 },
    Def { name: "private2", label: "Scene: private dance (two customers)", scene: [0xB26A_9C1C; 2], flags: 0, roles: &[Customer, Customer, Fixed(PRIVATE_DANCER), Fixed(PRIVATE_DANCER2)], strings: &[(0xDB78_C9B2, [0xBF13_2336, 0x201F_1818])], bools: &[(0xC14F_2D02, 0), (0xEA3E_8444, 1)], origin: 2 },
    // VIP room: lap dance (dancer + customer), the VIP dances picked by func_021811 (move, mood).
    Def { name: "lapdance", label: "Scene: VIP lap dance", scene: [0x6800_0986, 0x0FEE_68B9], flags: CF, roles: &[Customer, Fixed(DANCER)], strings: &[], bools: &[], origin: 1 },
    Def { name: "vipdance", label: "Scene: VIP dance 1", scene: [0xCFB4_4967; 2], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(MOVE, [0x1B34_0004, 0x9921_C5BF]), (MOOD, [0x3A42_3FE8, 0x0C80_1D6C])], bools: &[], origin: 1 },
    Def { name: "vipdance2", label: "Scene: VIP dance 2", scene: [0xAEC0_D95F; 2], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(MOVE, [0x5528_9213; 2]), (MOOD, [0x3A42_3FE8; 2])], bools: &[], origin: 1 },
    Def { name: "vipdance3", label: "Scene: VIP dance 3", scene: [0xD97A_AA1B; 2], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(MOVE, [0xB0DC_C97A; 2]), (MOOD, [0x3A42_3FE8; 2])], bools: &[], origin: 1 },
    Def { name: "vipdance4", label: "Scene: VIP dance 4", scene: [0x6421_72BD; 2], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(MOVE, [0xD4D1_916F; 2]), (MOOD, [0x3A42_3FE8; 2])], bools: &[], origin: 1 },
    Def { name: "vipseat", label: "Scene: VIP seat", scene: [0xAA72_DC4C; 2], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(0x4BAE_1903, [0x23F1_7BD6, 0x2D46_487F])], bools: &[], origin: 1 },
    Def { name: "vipfinale", label: "Scene: VIP finale", scene: [0x75FD_1A0F; 2], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(0xDA06_10B5, [CUSTOMER_M, CUSTOMER_F])], bools: &[], origin: 1 },
    Def { name: "vipfinale2", label: "Scene: VIP finale (couple, two dancers)", scene: [0x75FD_1A0F; 2], flags: 0, roles: &[Customer, Customer, Fixed(SECOND), Fixed(DANCER)], strings: &[(0xDA06_10B5, [0x36E0_E421; 2])], bools: &[], origin: 3 },
    Def { name: "vippole", label: "Scene: VIP pole dance", scene: [0x2762_7F73; 2], flags: CF, roles: &[Fixed(DANCER)], strings: &[], bools: &[], origin: 0 },
    Def { name: "vipintro", label: "Scene: VIP dance intro", scene: [0x385F_5F7C, 0xB851_DF63], flags: CF, roles: &[Fixed(DANCER)], strings: &[], bools: &[], origin: 0 },
    Def { name: "vipwait", label: "Scene: VIP waiting", scene: [0xAFE3_77A8; 2], flags: 0, roles: &[Fixed(0x6F07_83F5)], strings: &[], bools: &[], origin: 0 },
    // Booth lap dance (func_0BFF29).
    Def { name: "lapdance2", label: "Scene: lap dance (booth)", scene: [0x3CEF_4E9A, 0xBA5D_E801], flags: 0, roles: &[Customer, Fixed(DANCER)], strings: &[(MOVE, [0x0C37_3021; 2])], bools: &[], origin: 1 },
    // Stages and cage: dancer + the watching player (0x2F85C120); tip scenes have only the customer.
    Def { name: "stage", label: "Scene: stage dance 1", scene: [0x4C3B_92F4; 2], flags: 0, roles: &[Fixed(DANCER), Fixed(SECOND)], strings: &[], bools: &[], origin: 0 },
    Def { name: "stage2", label: "Scene: stage dance 2", scene: [0xB81F_0D9A; 2], flags: 0, roles: &[Fixed(DANCER), Fixed(SECOND)], strings: &[], bools: &[], origin: 0 },
    Def { name: "stage3", label: "Scene: stage dance 3", scene: [0x682F_23C3; 2], flags: 0, roles: &[Fixed(DANCER), Fixed(SECOND)], strings: &[], bools: &[], origin: 0 },
    Def { name: "cage", label: "Scene: cage dance", scene: [0x44C3_F0F2; 2], flags: 0, roles: &[Fixed(DANCER), Fixed(SECOND)], strings: &[(0xC5AC_48B2, [0xBCA4_0C14; 2])], bools: &[], origin: 0 },
    Def { name: "tip", label: "Scene: stage tip 1", scene: [0x3D95_4E08; 2], flags: 0, roles: &[Customer], strings: &[], bools: &[], origin: 0 },
    Def { name: "tip2", label: "Scene: stage tip 2", scene: [0xD658_DBCD; 2], flags: 0, roles: &[Customer], strings: &[], bools: &[], origin: 0 },
    Def { name: "tip3", label: "Scene: stage tip 3", scene: [0x28E1_64A9; 2], flags: 0, roles: &[Customer], strings: &[], bools: &[], origin: 0 },
    Def { name: "tip4", label: "Scene: stage tip 4", scene: [0x71DF_0C40; 2], flags: 0, roles: &[Customer], strings: &[], bools: &[], origin: 0 },
    Def { name: "tip5", label: "Scene: cage tip", scene: [0x6225_AA95; 2], flags: 0, roles: &[Customer], strings: &[], bools: &[], origin: 0 },
    // Story program 0xCFBACD79 (func_0424B5): index 25 lap dance, 23 and 24 club scenes.
    Def { name: "storylap", label: "Scene: lap dance (story)", scene: [0xD4A4_9832; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(CUSTOMER_F), Fixed(0xA645_EFD0), Fixed(0x0E3B_32B6), Fixed(0xFFFD_963B)], strings: &[], bools: &[], origin: 2 },
    Def { name: "story23", label: "Scene: club dance (story 1)", scene: [0x586C_B487; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(0xF76C_C7D3)], strings: &[], bools: &[], origin: 1 },
    Def { name: "story24", label: "Scene: club dance (story 2)", scene: [0x42B5_8919; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(0x3E57_D5A8)], strings: &[], bools: &[], origin: 1 },
    // Couple scenes in other programs: collectible hug (0x3B13D5CD: Jason + Lucia roles) and the
    // rob_veh sex bot (0x87478AB6 func_0099A3 case 19: Lucia + bot role 0xF1E49BF1; flags 0x220).
    Def { name: "hug", label: "Scene: couple hug", scene: [0xB02D_1C80; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(CUSTOMER_F)], strings: &[], bools: &[], origin: 0 },
    Def { name: "sexbot", label: "Scene: sex bot (story)", scene: [0x2DF4_8CFC; 2], flags: 0x220, roles: &[Fixed(CUSTOMER_F), Fixed(0xF1E4_9BF1)], strings: &[], bools: &[], origin: 0 },
    // sexrobots (program 0xF78BC0FA): func_000753 roles; singles also set SetString 0x4BAE1903.
    Def { name: "robots", label: "Scene: sex robots", scene: [0x1DA9_953D; 2], flags: 0, roles: &[Fixed(0x5C84_F793), Fixed(0x3033_9EF5), Fixed(0x1A61_7351)], strings: &[], bools: &[], origin: 0 },
    Def { name: "robot1", label: "Scene: sex robot 1", scene: [0x0058_C61A; 2], flags: 0, roles: &[Fixed(0x5C84_F793)], strings: &[(0x4BAE_1903, [0x506F_9148; 2])], bools: &[], origin: 0 },
    Def { name: "robot2", label: "Scene: sex robot 2", scene: [0x0EFE_6365; 2], flags: 0, roles: &[Fixed(0x3033_9EF5)], strings: &[(0x4BAE_1903, [0x166F_C97F; 2])], bools: &[], origin: 0 },
    Def { name: "robot3", label: "Scene: sex robot 3", scene: [0xDDDB_8120; 2], flags: 0, roles: &[Fixed(0x1A61_7351)], strings: &[(0x4BAE_1903, [0x2F6C_E475; 2])], bools: &[], origin: 0 },
    Def { name: "robotsyou", label: "Scene: robots with you", scene: [0x5C7F_AB24; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(0xC2A1_43D2), Fixed(0xADCF_9A2F)], strings: &[], bools: &[], origin: 1 },
    Def { name: "robotsfour", label: "Scene: four robots", scene: [0x562C_6E44; 2], flags: 0, roles: &[Fixed(0xFAE7_B45E), Fixed(0xE429_6DD2), Fixed(0xCD76_406C), Fixed(0x8AA0_BABA)], strings: &[], bools: &[], origin: 0 },
    Def { name: "robotsolo", label: "Scene: robot solo", scene: [0x44FF_D552; 2], flags: 0, roles: &[Fixed(0xB408_A6A1)], strings: &[], bools: &[], origin: 0 },
    // Other programs (all CREATE_ANIM_SCENE calls scanned; role names from names-text.tsv). Props
    // the scripts also pass (beds, tools, phones) are left out; roles are in script order.
    // ie_qqflt beach flirt (0x1EADE3C7 func_014B14): Lucia role 0x2FE5AF54 = player, 0x34D90761 "ped".
    Def { name: "beachflirt", label: "Scene: beach flirt", scene: [0xF9F3_12E6; 2], flags: 0, roles: &[Fixed(CUSTOMER_F), Fixed(0x34D9_0761)], strings: &[], bools: &[], origin: 0 },
    // ie_pracq pickup hug (0xDAA797D0 func_0369A9 case 2, roles at line ~1834): Lucia = player, 0x8AC3DDC1.
    Def { name: "pickuphug", label: "Scene: pickup hug", scene: [0x9110_D6CF; 2], flags: 0, roles: &[Fixed(CUSTOMER_F), Fixed(0x8AC3_DDC1)], strings: &[], bools: &[], origin: 0 },
    // ci_up_fridrink bar (0x9A215B09 func_00C003): Jason + "cal" (other friends are optional roles).
    Def { name: "bardrink", label: "Scene: drinks at the bar", scene: [0x1E9E_7C52; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(0xF755_0E55)], strings: &[], bools: &[], origin: 0 },
    // discowc peds smoke (0x645A1B58 func_001616): "smoker", "loader"; SetString 0x6DEAF282 = 0x1DC8247E.
    Def { name: "weedsmoke", label: "Scene: smoking together", scene: [0xD820_0C5A; 2], flags: 548, roles: &[Fixed(0x6F2A_504F), Fixed(0x6949_32DD)], strings: &[(0x6DEA_F282, [0x1DC8_247E; 2])], bools: &[], origin: 0 },
    // clb_party ig17 (0xDA8B7054 func_01BA63 / 01BFDA / 01C0DE / 039F96): celeb + Jason, friends, Lucia.
    Def { name: "celebdance", label: "Scene: club dance with the celeb", scene: [0x20CA_E178; 2], flags: 0x800_0020, roles: &[Fixed(CUSTOMER_M), Fixed(0xA990_280E)], strings: &[], bools: &[(0x7B76_77FA, 1)], origin: 1 },
    Def { name: "clubdance1", label: "Scene: club dance (friend 1)", scene: [0xE528_53CC; 2], flags: 0, roles: &[Fixed(0x4E05_9FE4)], strings: &[], bools: &[(0x7B76_77FA, 1)], origin: 0 },
    Def { name: "clubdance2", label: "Scene: club dance (friend 2)", scene: [0xD669_B64F; 2], flags: 0, roles: &[Fixed(0x7834_F442)], strings: &[], bools: &[(0x7B76_77FA, 1)], origin: 0 },
    Def { name: "clubdance3", label: "Scene: club dance (Lucia)", scene: [0xB59D_7D5D; 2], flags: 544, roles: &[Fixed(CUSTOMER_F)], strings: &[], bools: &[], origin: 0 },
    // int_priso ig62 group enters the dance floor (0x541853B2 func_088B23): "brian", "lori".
    Def { name: "dancefloor", label: "Scene: couple onto the dance floor", scene: [0x7991_71B2; 2], flags: 32, roles: &[Fixed(0x2913_C629), Fixed(0x025A_BBB7)], strings: &[], bools: &[], origin: 0 },
    // mny_hotel tennis players (0x3CBE07F9 func_0183F2): "male_player", "female_player".
    Def { name: "tennis", label: "Scene: tennis players", scene: [0x25E5_CBF1; 2], flags: 32, roles: &[Fixed(0xDA8A_1A87), Fixed(0x07F4_2D91)], strings: &[], bools: &[], origin: 0 },
    // gym: tyre lift (0x8BBF08B3 func_003698, SetBool 0x7109B712), hotwdgy exercise (0x735A10C5:
    // player as Jason/Lucia by sex, "celine", "fernando").
    Def { name: "tyrelift", label: "Scene: gym tyre lift", scene: [0x3469_788B; 2], flags: 512, roles: &[Fixed(0x34D9_0761)], strings: &[], bools: &[(0x7109_B712, 1)], origin: 0 },
    Def { name: "workout", label: "Scene: gym workout (three)", scene: [0xA9C4_C69E; 2], flags: 32, roles: &[Customer, Fixed(0x69B2_8079), Fixed(0xAC49_36F9)], strings: &[], bools: &[], origin: 0 },
    // ban_safe yoga scene p2 (0xFC5335B8 func_02C7DC): Jason, "director", "gil".
    Def { name: "yoga", label: "Scene: yoga shoot", scene: [0x1E5F_3900; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(0x1C98_9167), Fixed(0xF7CB_901C)], strings: &[], bools: &[], origin: 0 },
    // Crawling: bil_pent ig4 (0x8F03F4F9: "jasir"), cmp_seed crawling ped (0x0043448F: 0x5CDF8C31, SetBool 0xE130BA46).
    Def { name: "crawl", label: "Scene: crawling 1", scene: [0x9ADA_EDAF; 2], flags: 0, roles: &[Fixed(0x6BBE_65AF)], strings: &[], bools: &[], origin: 0 },
    Def { name: "crawl2", label: "Scene: crawling 2", scene: [0x888C_4912; 2], flags: 0, roles: &[Fixed(0x6BBE_65AF)], strings: &[], bools: &[], origin: 0 },
    Def { name: "crawl3", label: "Scene: crawling ped", scene: [0xFB54_0B94; 2], flags: 0, roles: &[Fixed(0x5CDF_8C31)], strings: &[], bools: &[(0xE130_BA46, 1)], origin: 0 },
    // Lying down: discomdd bed ped (0x704BF457 func_00278D: 0x26F62A24), ie_tubed bedroom (0x8F5EF958
    // func_016FBE: "ped" + player whose role SetString 0xC3809C09 names; bed object not passed).
    Def { name: "bedped", label: "Scene: lying in bed", scene: [0x9879_E24F; 2], flags: 516, roles: &[Fixed(0x26F6_2A24)], strings: &[], bools: &[], origin: 0 },
    Def { name: "bedroom", label: "Scene: bedroom (two)", scene: [0xB425_74A3; 2], flags: 16, roles: &[Customer, Fixed(0x34D9_0761)], strings: &[(0xC380_9C09, [CUSTOMER_M, CUSTOMER_F])], bools: &[], origin: 0 },
    // ho_par_dtowk breakfast kiss (0x7A1DF6CC func_01A82C case 5): 0x257E5BAC = player (set for every
    // scene there after the switch), partner 0x2FE5AF54 (joins by a task on load); coffee_cup prop left out.
    Def { name: "kiss", label: "Scene: breakfast kiss", scene: [0xB23C_F6D1; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Fixed(CUSTOMER_F)], strings: &[], bools: &[], origin: 0 },
    // Paired respawns (story000 0x0E8E47D1 around line 499900): player and partner each Jason/Lucia
    // role by sex, SetString 0x4BAE1903 by the player's sex, flags func_0CEFE8 (respawn_flags: 0x60
    // here; scenes2 had 0x460, but 1024 is only for the car leans). The exit ("action") string the
    // respawn sets on input is not set, so they hold until Stop.
    Def { name: "standhug", label: "Scene: standing hug", scene: [0xA03F_A52A; 2], flags: rsp(0xA03F_A52A), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    Def { name: "liedown", label: "Scene: lying down together", scene: [0x61A3_3391; 2], flags: rsp(0x61A3_3391), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    Def { name: "wallbeer", label: "Scene: wall lean with a beer", scene: [0x6F83_6F5B; 2], flags: rsp(0x6F83_6F5B), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    // ie_haufw road crawl (0xCDC14107 func_009D8E case 1): "ghost" 0xA5030132 only.
    Def { name: "roadcrawl", label: "Scene: crawling on the road", scene: [0x7722_8279; 2], flags: 0, roles: &[Fixed(0xA503_0132)], strings: &[], bools: &[], origin: 0 },
    // css_misst ig16 crawl (0x68F2E830 func_00667E): the player in Jason, Lucia and 0x6F0783F5 roles,
    // SetString 0xC3809C09 = the role by model.
    Def { name: "misstcrawl", label: "Scene: crawling (strand)", scene: [0xD68F_71D6; 2], flags: 0, roles: &[Fixed(CUSTOMER_M), Also(CUSTOMER_F), Also(0x6F07_83F5)], strings: &[(0xC380_9C09, [CUSTOMER_M, CUSTOMER_F])], bools: &[], origin: 0 },
    // ie_haufw car crawl (0xCDC14107 func_009D8E case 2, created by func_0144C2 with flags 0): "ghost"
    // 0xA5030132, "Car" 0x69697274 = the player's vehicle (using, else last), the player as Jason or
    // Lucia by model; Method_51(vehicle) puts the origin on the car. You first, then the ghost.
    Def { name: "carcrawl", label: "Scene: crawling on a car", scene: [0x1E1C_BF24; 2], flags: 0, roles: &[Customer, Fixed(0xA503_0132), Vehicle(0x6969_7274)], strings: &[], bools: &[], origin: 2 },
    // mny_party ig15 vent crawl 01/02 (moneypartyhard 0xCF4876EA func_055EFD(.., 1, 2, 0, 0): flags 0;
    // roles func_047DFB: "player" 0x6F0783F5 = Lucia; SetString 0x5166BFFE before Start, no origin set).
    Def { name: "ventcrawl", label: "Scene: crawling in a vent 1", scene: [0xB1E2_6739; 2], flags: 0, roles: &[Fixed(0x6F07_83F5)], strings: &[(0x5166_BFFE, [0xE6C6_CF47; 2])], bools: &[], origin: 0 },
    Def { name: "ventcrawl2", label: "Scene: crawling in a vent 2", scene: [0x02E0_090F; 2], flags: 0, roles: &[Fixed(0x6F07_83F5)], strings: &[(0x5166_BFFE, [0x5621_5F16; 2])], bools: &[], origin: 0 },
    // Paired respawn car lean (story000 func_2BDA40 / 0x08D17348 func_37ECB5): player and partner by
    // sex, "vehicle" 0xDD245B9C = the respawn car, SetString 0x4BAE1903 by the player's sex, flags
    // func_0CEFE8 = 32 | 1024 for this scene. The script places the car itself; origin = the car here.
    Def { name: "carlean", label: "Scene: leaning on a car together", scene: [0xDB7D_0728; 2], flags: rsp(0xDB7D_0728), roles: &[Customer, Customer, Vehicle(0xDD24_5B9C)], strings: &[RSP_TRIGGER], bools: &[], origin: 2 },
    // com_kbos_plndate ig22 trans to kneel (0x15AA1361 func_02EA94, flags 32): Jason, Lucia, "plane"
    // 0x198530F1 (Method_51 on the plane puts the origin there); "coke" prop left out.
    Def { name: "planekneel", label: "Scene: kneeling (plane)", scene: [0xC01F_ABA9; 2], flags: 32, roles: &[Fixed(CUSTOMER_M), Fixed(CUSTOMER_F), Vehicle(0x1985_30F1)], strings: &[], bools: &[], origin: 2 },
    // The other paired respawns (scenes4; same code path as standhug: story000 func_2BDA40 makes the
    // scene, func_0CEFE8 the flags, the role switch ~line 499924 sets player and partner by sex,
    // func_37EDED the 0x4BAE1903 string). Origin = the respawn point at the first actor here.
    Def { name: "rspground", label: "Scene: on the ground together", scene: [0x3616_ACCB; 2], flags: rsp(0x3616_ACCB), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    Def { name: "railing", label: "Scene: at a railing together", scene: [0x2D30_548B; 2], flags: rsp(0x2D30_548B), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    Def { name: "walllean", label: "Scene: leaning on a wall together", scene: [0x3196_DB56; 2], flags: rsp(0x3196_DB56), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    Def { name: "standtogether", label: "Scene: standing together", scene: [0xD448_6189; 2], flags: rsp(0xD448_6189), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    Def { name: "shoulderlean", label: "Scene: leaning on a shoulder", scene: [0xB321_B165; 2], flags: rsp(0xB321_B165), roles: &[Customer, Customer], strings: &[RSP_TRIGGER], bools: &[], origin: 0 },
    // Paired car respawn: "vehicle" 0xDD245B9C and the default 0x4BAE1903 string are what
    // func_37ECB5 / func_37EDED give a vehicle without the SUV or sport class tags (func_04235A);
    // for those the game uses "suv" 0xB9835CC6 / "sport" 0x18C3233D and other strings, not done here.
    Def { name: "carrespawn", label: "Scene: by a car together", scene: [0xC2CE_ECCE; 2], flags: rsp(0xC2CE_ECCE), roles: &[Customer, Customer, Vehicle(0xDD24_5B9C)], strings: &[RSP_TRIGGER], bools: &[], origin: 2 },
];

/// Scene labels that are menu strings in translations/ (the paired respawns; menu::tests::en_toml).
pub fn tr_labels() -> impl Iterator<Item = &'static str> {
    LIST.iter().filter(|d| is_paired(d.scene[0])).map(|d| d.label)
}

/// People a scene needs (roles other than the first actor's extra ones and vehicles).
fn actors(d: &Def) -> usize {
    d.roles.iter().filter(|r| !matches!(r, Also(_) | Vehicle(_))).count()
}

fn vehicle_role(d: &Def) -> Option<u32> {
    d.roles.iter().find_map(|r| if let Vehicle(h) = *r { Some(h) } else { None })
}

/// Vehicle for a vehicle role, on the game thread: the one `p` is using, else the last one it used
/// (both as hauntedfreeway does for the player), if within VEHICLE_RANGE of `p`; else the nearest of `near`.
fn vehicle_for(p: [u64; 2], near: &[[u64; 2]]) -> Option<[u64; 2]> {
    let at = native(GET_ENTITY_COORDS, &[p[0], p[1], 1]).map(|r| st::to_v3(&r))?;
    let dist = |v: [u64; 2]| native(GET_ENTITY_COORDS, &[v[0], v[1], 1]).map(|r| st::to_v3(&r)).map_or(f32::MAX, |q| (q[0] - at[0]).hypot(q[1] - at[1]));
    let usable = |v: [u64; 2]| v[0] != 0 && yes(DOES_ENTITY_EXIST, &v);
    if let Some(v) = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).map(|r| [r[0], r[1]]).filter(|&v| usable(v)) {
        return Some(v);
    }
    if let Some(v) = native(GET_LAST_VEHICLE_PED_WAS_USING, &p).map(|r| [r[0], r[1]]).filter(|&v| usable(v) && dist(v) < VEHICLE_RANGE) {
        return Some(v);
    }
    near.iter().copied().filter(|&v| usable(v)).map(|v| (dist(v), v)).filter(|x| x.0 < VEHICLE_RANGE).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// Who plays the roles.
#[derive(Clone, Copy, PartialEq)]
pub enum Cast {
    /// You take the first role, the nearest people the rest.
    You,
    /// The nearest people take every role.
    Nearest,
    /// The two nearest people (a two-role scene without you; one-role scenes play on both).
    TwoNearest,
}

impl Cast {
    pub fn label(self) -> &'static str {
        match self {
            Cast::You => tr("you + nearest"),
            Cast::Nearest => tr("nearest people"),
            Cast::TwoNearest => tr("two nearest"),
        }
    }
    pub fn next(self) -> Cast {
        match self {
            Cast::You => Cast::Nearest,
            Cast::Nearest => Cast::TwoNearest,
            Cast::TwoNearest => Cast::You,
        }
    }
    pub fn parse(s: &str) -> Option<Cast> {
        match s {
            "you" | "me" => Some(Cast::You),
            "near" | "nearest" => Some(Cast::Nearest),
            "two" | "pair" => Some(Cast::TwoNearest),
            _ => None,
        }
    }
}

pub static CAST: Mutex<Cast> = Mutex::new(Cast::You);
/// Scenes we started (engine ids) and the people in them.
static LIVE: Mutex<Vec<(u64, Vec<[u64; 2]>)>> = Mutex::new(Vec::new());
/// At this many remembered scenes, a new play first drops the finished ones.
const LIVE_PRUNE_AT: usize = 16;

fn ok(base: u64) -> bool {
    [&LOAD, &IS_LOADING, &IS_LOADED, &START, &ABORT, &IS_FINISHED, &SET_ORIGIN, &SET_ENTITY, &SET_BOOL, &SET_STRING]
        .iter()
        .all(|m| crate::mem::read::<[u8; 8]>(base + m.0) == Some(m.1))
}

/// Calls a method handler on the scene with engine id `id`. Game thread only.
fn method(m: &M, id: u64, rest: &[u64]) -> u64 {
    #[repr(C)]
    struct Ctx {
        args: *mut u64,
        ret: *mut u64,
        argc: i32,
        retc: i32,
    }
    // The fake object: header, one word, then the id at +0x10.
    let obj = [0u64, 0, id, 0];
    let mut a = [0u64; 16];
    a[0] = obj.as_ptr() as u64;
    a[1..=rest.len()].copy_from_slice(rest);
    let mut ret = [0u64; 4];
    let mut ctx = Ctx { args: a.as_mut_ptr(), ret: ret.as_mut_ptr(), argc: rest.len() as i32 + 1, retc: 1 };
    let f: unsafe extern "system" fn(*mut Ctx) = unsafe { std::mem::transmute(st::game_base() + m.0) };
    unsafe { f(&mut ctx) };
    ret[0]
}

fn yes(id: u64, args: &[u64]) -> bool {
    native(id, args).is_some_and(|r| r[0] & 0xff != 0)
}

fn nearest(g: &Game, n: usize) -> Vec<u64> {
    let Ok(me) = crate::game::current_player_ped(g) else { return Vec::new() };
    let Some(p) = crate::game::world_position(me) else { return Vec::new() };
    let mut near: Vec<(f32, u64)> = crate::people::peds_near(g, me, p, 15.0)
        .into_iter()
        .filter_map(|e| crate::game::world_position(e).map(|q| ((q[0] - p[0]).hypot(q[1] - p[1]), e)))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().take(n * 3 + 4).map(|x| x.1).collect()
}

/// How far a ped this mod spawned may be and still be cast.
const SPAWNED_RANGE: f32 = 40.0;

/// The role the player takes when cast as "you": the customer, else the club's second role (the
/// watching player on a stage / cage scene), else the first role.
fn player_role(d: &Def) -> usize {
    d.roles.iter().position(|r| *r == Customer).or_else(|| d.roles.iter().position(|r| *r == Fixed(SECOND))).unwrap_or(0)
}

/// Casting order: peds the mod spawned (nearest first), then the nearest live people; never the
/// player (`me`), no one twice, only those `valid` accepts.
fn order_cast(me: [u64; 2], spawned: &[(f32, [u64; 2])], ambient: &[[u64; 2]], valid: impl Fn([u64; 2]) -> bool) -> Vec<[u64; 2]> {
    let mut s: Vec<(f32, [u64; 2])> = spawned.iter().filter(|x| x.0 <= SPAWNED_RANGE).copied().collect();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<[u64; 2]> = Vec::new();
    for p in s.into_iter().map(|x| x.1).chain(ambient.iter().copied()) {
        if p[0] != 0 && p != me && !out.contains(&p) && valid(p) {
            out.push(p);
        }
    }
    out
}

/// Role index -> actor. `You`: the player takes `player_role`; every other role (and every role
/// for the other modes) goes to the candidates in order. Roles nobody fills are left out. Only the
/// people roles (the first `actors(d)`) are cast; Also roles go to the first actor and the vehicle
/// role to a vehicle, in `play`.
fn assign(d: &Def, cast: Cast, me: [u64; 2], cands: &[[u64; 2]]) -> Vec<Vec<(usize, [u64; 2])>> {
    if actors(d) == 1 {
        // One-role scene: you, the nearest one, or one scene each for the two nearest.
        let n = if cast == Cast::TwoNearest { 2 } else { 1 };
        return match cast {
            Cast::You => vec![vec![(0, me)]],
            _ => cands.iter().take(n).map(|&p| vec![(0, p)]).collect(),
        };
    }
    let mine = (cast == Cast::You).then(|| player_role(d));
    let mut it = cands.iter().copied();
    let grp: Vec<(usize, [u64; 2])> = (0..actors(d))
        .filter_map(|k| if Some(k) == mine { Some((k, me)) } else { it.next().map(|p| (k, p)) })
        .collect();
    if grp.is_empty() { Vec::new() } else { vec![grp] }
}

/// Where a scene belongs. `authored`: the scene is placed in the world by the game (the club script
/// never calls SetOrigin on it), so we do not either and it only plays there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: [f32; 3],
    pub authored: bool,
}

/// Club spots from program 0x074C5C69 (SCENES.md "Scene locations").
const MAIN_STAGE: [f32; 3] = [-6368.23, 3558.76, 7.09];
const CAGE: [f32; 3] = [-6371.40, 3589.69, 7.09];
const SECOND_STAGE: [f32; 3] = [-6365.5, 3573.4, 7.54];
const CLUB_FLOOR: [f32; 3] = [-6382.16, 3563.26, 6.69];

pub fn spot(name: &str) -> Option<Spot> {
    let (at, authored) = match name {
        "stage" | "stage3" | "tip" | "tip2" | "tip3" | "tip4" => (MAIN_STAGE, true),
        "stage2" => (SECOND_STAGE, true),
        "cage" | "tip5" => (CAGE, true),
        "private" | "private2" | "lapdance" | "lapdance2" | "vipdance" | "vipdance2" | "vipdance3" | "vipdance4" | "vipseat" | "vipfinale"
        | "vipfinale2" | "vippole" | "vipintro" | "vipwait" => (CLUB_FLOOR, false),
        _ => return None,
    };
    Some(Spot { at, authored })
}

/// Puts the player (and the spawned peds within 20 m of them, same offsets) at `at`.
fn go_to(g: &Game, at: [f32; 3]) -> Result<(), String> {
    let me = crate::game::current_player_ped(g).map_err(|_| tr("no player").to_string())?;
    let p = crate::game::world_position(me).ok_or(tr("no player"))?;
    if !crate::spawn::teleport(g, me, [at[0], at[1], at[2] + 0.5]) {
        return Err(tr("teleport failed").into());
    }
    let list = crate::people::spawned();
    st::call(move || {
        for e in list {
            if !yes(DOES_ENTITY_EXIST, &e) {
                continue;
            }
            let Some(q) = native(GET_ENTITY_COORDS, &[e[0], e[1], 1]).map(|r| st::to_v3(&r)) else { continue };
            if (q[0] - p[0]).hypot(q[1] - p[1]) > 20.0 {
                continue;
            }
            let w = st::v3([at[0] + q[0] - p[0], at[1] + q[1] - p[1], at[2] + 0.5]);
            native(st::SET_ENTITY_COORDS, &[e[0], e[1], w[0], w[1], 0, 1, 1, 0, u64::from((-1.0f32).to_bits())]);
        }
    });
    // Let the interior and the people settle before the scene is made.
    crate::nap(Duration::from_millis(1500));
    Ok(())
}

pub fn play(g: &Game, i: usize, cast: Cast) -> String {
    play_flags(g, i, cast, None)
}

/// `play` with the CREATE_ANIM_SCENE flags replaced (devcmd `flags=`), to try other flags live.
pub fn play_flags(g: &Game, i: usize, cast: Cast, over: Option<u64>) -> String {
    let d = &LIST[i];
    let flags = over.unwrap_or(d.flags);
    if !ok(g.base) {
        return tr("scenes: game build differs (method handlers not where expected)").into();
    }
    let need = match cast {
        Cast::You => actors(d).saturating_sub(1),
        Cast::Nearest => actors(d),
        Cast::TwoNearest => actors(d).max(2),
    };
    let authored = spot(d.name).is_some_and(|s| s.authored);
    let (base, near) = (g.base, nearest(g, need));
    let spawned = crate::people::spawned();
    // Vehicles around you for a vehicle role (the first actor is you or one of the people near you).
    let pos = crate::game::current_player_ped(g).ok().and_then(crate::game::world_position);
    let cars: Vec<u64> = match (vehicle_role(d), pos) {
        (Some(_), Some(p)) => crate::spawn::vehicles_near(g, [p[0], p[1]], VEHICLE_RANGE + 15.0),
        _ => Vec::new(),
    };
    let started = st::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]])?;
        let here = native(GET_ENTITY_COORDS, &[me[0], me[1], 1]).map(|r| st::to_v3(&r))?;
        let valid = |p: [u64; 2]| yes(DOES_ENTITY_EXIST, &p) && !yes(IS_PED_DEAD_OR_DYING, &[p[0], p[1], 1]) && yes(IS_PED_HUMAN, &p);
        let mine: Vec<(f32, [u64; 2])> = spawned
            .iter()
            .filter(|&&p| yes(DOES_ENTITY_EXIST, &p))
            .filter_map(|&p| native(GET_ENTITY_COORDS, &[p[0], p[1], 1]).map(|r| st::to_v3(&r)).map(|q| ((q[0] - here[0]).hypot(q[1] - here[1]), p)))
            .collect();
        let ambient: Vec<[u64; 2]> = near.iter().map(|&e| st::handle_of(base, e)).collect();
        let cands = order_cast(me, &mine, &ambient, valid);
        let groups = assign(d, cast, me, &cands);
        if groups.is_empty() || (cast != Cast::You && groups.iter().all(|g| g.is_empty())) {
            return Some(Err(tr("nobody near enough").to_string()));
        }
        let from_spawned = groups.iter().flatten().filter(|x| mine.iter().any(|m| m.1 == x.1)).count();
        let cars: Vec<[u64; 2]> = cars.into_iter().map(|v| st::handle_of(base, v)).collect();
        let mut ids = Vec::new();
        for grp in groups {
            // The vehicle role (hauntedfreeway car crawl, the car respawns): found before anything is made.
            let car = match vehicle_role(d) {
                Some(_) => match vehicle_for(grp[0].1, &cars) {
                    Some(v) => Some(v),
                    None => return Some(Err(format!("{}: {}", tr(d.label), tr("no vehicle within {m} m").replacen("{m}", &format!("{VEHICLE_RANGE:.0}"), 1)))),
                },
                None => None,
            };
            // Variant by the customer's sex, or by the first actor's when there is no customer role.
            let who = d.roles.iter().position(|r| *r == Customer).and_then(|k| grp.iter().find(|x| x.0 == k)).or(grp.first()).map(|x| x.1);
            let male = who.is_none_or(|p| yes(IS_PED_MALE, &p));
            let hash = d.scene[usize::from(!male)];
            // The club script's order (SCENES.md "Call order"): create, SetOrigin, SetEntity per
            // role, SetString / SetBool, Load, poll IsLoaded, Start.
            let r = native(CREATE_ANIM_SCENE, &[u64::from(hash), flags, 0, 0, 1])?;
            if r[0] == 0 {
                return Some(Err(format!("{}: {}", tr(d.label), tr("the game made no scene {id}").replacen("{id}", &format!("{hash:#x}"), 1))));
            }
            let id = crate::mem::read::<u64>(r[0] + 0x10).unwrap_or(0);
            if id == 0 {
                return Some(Err(format!("{}: {}", tr(d.label), tr("scene object without an id"))));
            }
            if !authored {
                // Where the dancer / robot (or the scene's vehicle) stands, facing as they face
                // (rotation order 2); the first actor if that role is not cast.
                let o = match (d.roles.get(d.origin), car) {
                    (Some(Vehicle(_)), Some(v)) => v,
                    _ => grp.iter().find(|x| x.0 == d.origin).unwrap_or(&grp[0]).1,
                };
                let at = native(GET_ENTITY_COORDS, &[o[0], o[1], 1])?;
                let rot = native(GET_ENTITY_ROTATION, &[o[0], o[1], 2])?;
                method(&SET_ORIGIN, id, &[at[0], at[1], rot[0], rot[1], 2]);
            }
            for &(k, p) in &grp {
                let role = match d.roles[k] {
                    Customer => if yes(IS_PED_MALE, &p) { CUSTOMER_M } else { CUSTOMER_F },
                    Fixed(h) | Also(h) | Vehicle(h) => h,
                };
                if p != me {
                    native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[p[0], p[1], 1]);
                }
                // Someone sitting in the scene's car keeps their seat (clearing tasks would pull them out).
                let seated = car.is_some_and(|v| native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).is_some_and(|r| [r[0], r[1]] == v));
                if !seated {
                    native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]);
                }
                method(&SET_ENTITY, id, &[u64::from(role), p[0], p[1], 0]);
            }
            // Extra roles of the first actor (strand crawl), then the vehicle.
            let first = grp[0].1;
            for r in d.roles {
                if let Also(h) = *r {
                    method(&SET_ENTITY, id, &[u64::from(h), first[0], first[1], 0]);
                }
            }
            if let (Some(h), Some(v)) = (vehicle_role(d), car) {
                method(&SET_ENTITY, id, &[u64::from(h), v[0], v[1], 0]);
            }
            for &(k, v) in d.strings {
                method(&SET_STRING, id, &[u64::from(k), u64::from(v[usize::from(!male)]), 0]);
            }
            for &(k, v) in d.bools {
                method(&SET_BOOL, id, &[u64::from(k), v, 0]);
            }
            method(&LOAD, id, &[]);
            ids.push((id, grp.iter().map(|x| x.1).collect::<Vec<_>>()));
        }
        Some(Ok((ids, from_spawned)))
    })
    .flatten();
    let (ids, from_spawned) = match started {
        Some(Ok(v)) => v,
        Some(Err(e)) => return e,
        None => return tr("the script thread did not answer").into(),
    };
    // Poll IsLoaded(0) like the script (up to 10 s); if it is neither loaded nor loading, Load again.
    let want: Vec<u64> = ids.iter().map(|x| x.0).collect();
    let mut loaded = false;
    for _ in 0..400 {
        let w = want.clone();
        let r = st::call(move || {
            let mut all = true;
            for &id in &w {
                if method(&IS_LOADED, id, &[0]) & 0xff == 0 {
                    all = false;
                    if method(&IS_LOADING, id, &[0]) & 0xff == 0 {
                        method(&LOAD, id, &[]);
                    }
                }
            }
            all
        });
        match r {
            Some(true) => {
                loaded = true;
                break;
            }
            None => break,
            _ => {}
        }
        if !crate::nap(Duration::from_millis(25)) {
            break;
        }
    }
    let n: usize = ids.iter().map(|x| x.1.len()).sum();
    let w = want.clone();
    st::call(move || {
        for &id in &w {
            method(&START, id, &[]);
        }
    });
    // only running() drops finished scenes: past a few, drop them here so plays in a long
    // session do not pile up ids (and their people) that stop() would then abort for nothing
    if LIVE.lock().unwrap().len() >= LIVE_PRUNE_AT {
        running();
    }
    LIVE.lock().unwrap().extend(ids);
    let who = tr("{n} people, {s} spawned").replacen("{n}", &n.to_string(), 1).replacen("{s}", &from_spawned.to_string(), 1);
    let tag = if over.is_some() { format!(" (flags {flags:#x})") } else { String::new() };
    if loaded { format!("{}{tag}: {who}", tr(d.label)) } else { format!("{}{tag}: {} ({who})", tr(d.label), tr("started before it reported loaded")) }
}

pub fn stop() -> String {
    let live = std::mem::take(&mut *LIVE.lock().unwrap());
    let n = live.len();
    let r = st::call(move || {
        let me = native(PLAYER_PED_ID, &[]).map(|r| [r[0], r[1]]);
        for (id, people) in live {
            method(&ABORT, id, &[1, 0, 0]);
            for p in people {
                if yes(DOES_ENTITY_EXIST, &p) {
                    native(CLEAR_PED_TASKS, &[p[0], p[1], 1, 0]);
                    if Some(p) != me {
                        native(SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, &[p[0], p[1], 0]);
                    }
                }
            }
        }
    });
    match r {
        Some(()) => format!("{} ({n})", tr("scenes stopped")),
        None => tr("the script thread did not answer").into(),
    }
}

/// pedtest: whether a running scene cast this ped (two-cell handle).
pub fn has_cast(ped: [u64; 2]) -> bool {
    LIVE.lock().unwrap().iter().any(|x| x.1.contains(&ped))
}

/// Finished scenes drop out of the list.
pub fn running() -> usize {
    let live: Vec<u64> = LIVE.lock().unwrap().iter().map(|x| x.0).collect();
    let done = st::call(move || live.into_iter().filter(|&id| method(&IS_FINISHED, id, &[0]) & 0xff != 0).collect::<Vec<_>>()).unwrap_or_default();
    let mut l = LIVE.lock().unwrap();
    l.retain(|x| !done.contains(&x.0));
    l.len()
}

/// devcmd `flags=<n>` (decimal or 0x hex): the CREATE_ANIM_SCENE flags to use instead of the table's.
fn parse_flags(s: &str) -> Option<u64> {
    let v = s.strip_prefix("flags=")?;
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => v.parse().ok(),
    }
}

/// Splits the devcmd words after the scene name into who plays it and a flags override.
fn parse_opts(rest: &[&str]) -> Result<(Option<Cast>, Option<u64>), String> {
    let (mut cast, mut flags) = (None, None);
    for w in rest {
        if w.starts_with("flags=") {
            flags = Some(parse_flags(w).ok_or_else(|| format!("flags=<number>, not {w}"))?);
        } else {
            cast = Some(Cast::parse(w).ok_or_else(|| format!("roles: you | near | two [flags=0x..] [at club], not {w}"))?);
        }
    }
    Ok((cast, flags))
}

/// devcmd: `scene <name> [you|near|two] [flags=0x60] [at club]`, `scene stop`, `scene list`,
/// `scene where <name>`, `scene flags <name>`.
/// `at club` (or `club`) first moves you, and the peds you spawned within 20 m, to the scene's spot.
pub fn run_by_name(g: &Game, args: &[&str]) -> String {
    let (args, club) = split_club(args);
    match args.as_slice() {
        ["stop"] => stop(),
        ["list"] | [] => LIST.iter().map(|d| d.name).collect::<Vec<_>>().join(" "),
        ["status"] => format!("{} scenes running", running()),
        ["flags", n] => match LIST.iter().find(|d| d.name == *n) {
            Some(d) => format!("{}: flags {:#x}", d.name, d.flags),
            None => format!("no scene {n} (scene list)"),
        },
        ["where", n] => match spot(n) {
            Some(s) => format!("{n}: {:.2}, {:.2}, {:.2}{}", s.at[0], s.at[1], s.at[2], if s.authored { " (placed by the game)" } else { "" }),
            None => format!("{n}: no known spot (plays where its first actor stands)"),
        },
        [n, rest @ ..] => {
            let (cast, over) = match parse_opts(rest) {
                Ok(x) => x,
                Err(e) => return e,
            };
            let cast = cast.unwrap_or_else(|| *CAST.lock().unwrap());
            let Some(i) = LIST.iter().position(|d| d.name == *n) else { return format!("no scene {n} (scene list)") };
            if club {
                let Some(s) = spot(n) else { return format!("{n}: not a club scene (scene where {n})") };
                if let Err(e) = go_to(g, s.at) {
                    return e;
                }
            }
            play_flags(g, i, cast, over)
        }
    }
}

/// Takes a trailing `at club` / `club` off the arguments.
fn split_club<'a>(args: &[&'a str]) -> (Vec<&'a str>, bool) {
    let mut v = args.to_vec();
    if v.last() == Some(&"club") {
        v.pop();
        if v.last() == Some(&"at") {
            v.pop();
        }
        return (v, true);
    }
    (v, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: [u64; 2] = [1, 0];

    #[test]
    fn spawned_peds_come_first_then_ambient_never_me() {
        let spawned = [(5.0, [30, 0]), (2.0, [20, 0]), (60.0, [90, 0])];
        let ambient = [[10, 0], ME, [20, 0], [11, 0]];
        let c = order_cast(ME, &spawned, &ambient, |p| p != [11, 0]);
        assert_eq!(c, vec![[20, 0], [30, 0], [10, 0]]);
    }

    #[test]
    fn player_takes_the_players_role() {
        let stage = LIST.iter().find(|d| d.name == "stage").unwrap();
        assert_eq!(assign(stage, Cast::You, ME, &[[20, 0]]), vec![vec![(0, [20, 0]), (1, ME)]]);
        let lap = LIST.iter().find(|d| d.name == "lapdance").unwrap();
        assert_eq!(assign(lap, Cast::You, ME, &[[20, 0]]), vec![vec![(0, ME), (1, [20, 0])]]);
        assert_eq!(assign(lap, Cast::Nearest, ME, &[[20, 0], [21, 0]]), vec![vec![(0, [20, 0]), (1, [21, 0])]]);
        let pole = LIST.iter().find(|d| d.name == "vippole").unwrap();
        assert_eq!(assign(pole, Cast::TwoNearest, ME, &[[20, 0], [21, 0]]), vec![vec![(0, [20, 0])], vec![(0, [21, 0])]]);
    }

    #[test]
    fn club_spots_and_at_club() {
        assert_eq!(spot("stage"), Some(Spot { at: MAIN_STAGE, authored: true }));
        assert_eq!(spot("cage").unwrap().at, [-6371.40, 3589.69, 7.09]);
        assert!(!spot("lapdance").unwrap().authored);
        assert_eq!(spot("robots"), None);
        assert_eq!(split_club(&["stage", "near", "at", "club"]), (vec!["stage", "near"], true));
        assert_eq!(split_club(&["stage", "club"]), (vec!["stage"], true));
        assert_eq!(split_club(&["stage", "you"]), (vec!["stage", "you"], false));
        for d in &LIST {
            assert!(d.origin < d.roles.len() && player_role(d) < d.roles.len(), "{}", d.name);
        }
    }

    #[test]
    fn table_is_consistent() {
        for d in &LIST {
            assert!(LIST.iter().filter(|e| e.name == d.name).count() == 1, "{} twice", d.name);
            // People roles first: play() pairs people with d.roles by index.
            let people = actors(d);
            assert!(people >= 1, "{}", d.name);
            assert!(d.roles[..people].iter().all(|r| matches!(r, Customer | Fixed(_))), "{}: people roles must come first", d.name);
            assert!(d.roles.iter().filter(|r| matches!(r, Vehicle(_))).count() <= 1, "{}", d.name);
            assert!(d.origin < d.roles.len() && !matches!(d.roles[d.origin], Also(_)), "{}: origin", d.name);
        }
        let car = |n: &str| LIST.iter().find(|d| d.name == n).unwrap();
        assert_eq!(vehicle_role(car("carcrawl")), Some(0x6969_7274));
        assert_eq!(actors(car("carcrawl")), 2);
        assert_eq!(vehicle_role(car("carlean")), Some(0xDD24_5B9C));
        assert_eq!(car("carlean").flags, 0x420);
        assert_eq!(vehicle_role(car("ventcrawl")), None);
        assert_eq!(actors(car("misstcrawl")), 1);
    }

    /// func_0CEFE8 of story000, case by case.
    #[test]
    fn respawn_flags_follow_the_script() {
        // stand_hug, ground_lie_down, wall_lean_beer and the other non-car paired scenes: 32 | 64.
        for h in [0xA03F_A52A, 0x61A3_3391, 0x6F83_6F5B, 0x3616_ACCB, 0x2D30_548B, 0x3196_DB56, 0xD448_6189, 0xB321_B165, 0xEB51_FEA7] {
            assert_eq!(respawn_flags(h, 0), 0x60, "{h:#x}");
        }
        // Car leans: 32 | 1024, by scene or by point kind.
        for h in [0xDB7D_0728, 0xC2CE_ECCE, 0x86D6_2180] {
            assert_eq!(respawn_flags(h, 0), 0x420, "{h:#x}");
        }
        assert_eq!(respawn_flags(0xA03F_A52A, RSP_LEAN_CAR), 0x420);
        // Benches: 32 only.
        for h in [0xBAEE_DAB0, 0xE76A_98C3, 0x096D_9DAB, 0x4176_6395] {
            assert_eq!(respawn_flags(h, 0), 0x20, "{h:#x}");
        }
        assert_eq!(respawn_flags(0xEB51_FEA7, RSP_SIT_BENCH), 0x20);
        // A bench kind with a car scene is still a car lean (1024, no 64).
        assert_eq!(respawn_flags(0xDB7D_0728, RSP_SIT_BENCH), 0x420);
        // Names: joaat("rsp_sit_bench") / ("rsp_lean_car").
        assert_eq!(crate::actions::joaat("rsp_sit_bench"), RSP_SIT_BENCH);
        assert_eq!(crate::actions::joaat("rsp_lean_car"), RSP_LEAN_CAR);
    }

    /// Every paired respawn in the table uses the script's flags, both roles by sex, and the s_trigger string.
    #[test]
    fn paired_respawns_are_set_up_like_the_script() {
        let paired: Vec<&Def> = LIST.iter().filter(|d| is_paired(d.scene[0])).collect();
        assert_eq!(paired.len(), 10, "every paired respawn but the bench (needs its seat locator)");
        assert!(!LIST.iter().any(|d| d.scene[0] == 0xEB51_FEA7));
        for d in paired {
            assert_eq!(d.scene[0], d.scene[1], "{}", d.name);
            assert_eq!(d.flags, respawn_flags(d.scene[0], 0), "{}", d.name);
            assert!(d.roles[..2] == [Customer, Customer], "{}", d.name);
            assert_eq!(d.strings, &[RSP_TRIGGER], "{}", d.name);
        }
        let f = |n: &str| LIST.iter().find(|d| d.name == n).unwrap().flags;
        assert_eq!((f("standhug"), f("liedown"), f("wallbeer"), f("carlean"), f("carrespawn")), (0x60, 0x60, 0x60, 0x420, 0x420));
        assert_eq!(vehicle_role(LIST.iter().find(|d| d.name == "carrespawn").unwrap()), Some(0xDD24_5B9C));
        assert_eq!(crate::actions::joaat("vehicle"), 0xDD24_5B9C);
        assert_eq!(crate::actions::joaat("s_trigger"), 0x4BAE_1903);
    }

    #[test]
    fn devcmd_flags_override() {
        assert_eq!(parse_flags("flags=0x460"), Some(0x460));
        assert_eq!(parse_flags("flags=0X60"), Some(0x60));
        assert_eq!(parse_flags("flags=96"), Some(96));
        assert_eq!(parse_flags("flags="), None);
        assert_eq!(parse_flags("flags=0xzz"), None);
        assert_eq!(parse_flags("0x60"), None);
        assert!(matches!(parse_opts(&["you", "flags=0x460"]), Ok((Some(Cast::You), Some(0x460)))));
        assert!(matches!(parse_opts(&["flags=0x60", "two"]), Ok((Some(Cast::TwoNearest), Some(0x60)))));
        assert!(matches!(parse_opts(&[]), Ok((None, None))));
        assert!(parse_opts(&["flags=x"]).is_err());
        assert!(parse_opts(&["everyone"]).is_err());
    }

    /// Vehicle and Also roles are not cast on people; the first actor takes the Also roles in play().
    #[test]
    fn people_roles_only_are_cast() {
        let carcrawl = LIST.iter().find(|d| d.name == "carcrawl").unwrap();
        assert_eq!(assign(carcrawl, Cast::You, ME, &[[20, 0], [21, 0]]), vec![vec![(0, ME), (1, [20, 0])]]);
        let misst = LIST.iter().find(|d| d.name == "misstcrawl").unwrap();
        assert_eq!(assign(misst, Cast::TwoNearest, ME, &[[20, 0], [21, 0]]), vec![vec![(0, [20, 0])], vec![(0, [21, 0])]]);
        let hug = LIST.iter().find(|d| d.name == "standhug").unwrap();
        assert_eq!(assign(hug, Cast::You, ME, &[[20, 0]]), vec![vec![(0, ME), (1, [20, 0])]]);
    }
}
