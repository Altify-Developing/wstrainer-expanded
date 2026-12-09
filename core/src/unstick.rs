// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::mem::read;
use crate::scriptthread::{PLAYER_PED_ID, native};

const GET_CURRENT_PLAYER_ID: u64 = 0x726F_FB79_50D1_EB82;
const SET_PLAYER_CONTROL: u64 = 0xD9EE_36D7_A7D5_5161;
const CLEAR_STATE_REQUEST: u64 = 0xCCFB_5B18_4D93_61EA;
const FREEZE_ENTITY_POSITION: u64 = 0x294E_68AB_8261_0485;
const SET_ENTITY_COLLISION: u64 = 0xF6BA_C473_0990_7DF6;
const RENDER_SCRIPT_CAMS: u64 = 0x1B6B_D1B0_CCD7_EE98;
const CLEAR_FOCUS: u64 = 0x1B6C_1041_7933_5083;
const REMOVE_CONTROL_REQUEST: u64 = 0xB02B_860C_01D7_3770;
const NO_PLAYER_CONTROL: u32 = 0x250A_2665;
const DOES_CAM_EXIST: u64 = 0x89B0_28FB_EAC5_2BA8;
const IS_CAM_RENDERING: u64 = 0x3AC9_2C60_BBEA_0759;
const SET_CAM_ACTIVE: u64 = 0x9EC7_FF37_78D6_A435;
const DESTROY_CAM: u64 = 0x2802_AEBA_B198_1F49;
const OUR_CAMS: &str = "WORLDSMITH_FREE_CAMS";
const PLAYER_RECORD: u64 = 0x01B3_6C20;
const ERASE_REQUEST: u64 = 0x019D_0A70;
const PRESET_INDEX: u64 = 0x041C_A110;
const INPUT_LISTS: u64 = 0x0AB7_78D0;
const INPUT_LIST_COUNT: u64 = 0x0AB7_8814;
const OWNER: u64 = 0x5753_4D54;

fn base() -> u64 {
    crate::scriptthread::game_base()
}

fn no_control_requests() -> Vec<u64> {
    let index: unsafe extern "system" fn(u32) -> u16 = unsafe { std::mem::transmute(base() + PRESET_INDEX) };
    let want = unsafe { index(NO_PLAYER_CONTROL) };
    let mut out = Vec::new();
    if want == 0xffff {
        return out;
    }
    for s in 0..u64::from(read::<u32>(base() + INPUT_LIST_COUNT).unwrap_or(0).min(256)) {
        let list = base() + INPUT_LISTS + s * 0x60 + 0xf48;
        let (Some(n), Some(at)) = (read::<u32>(list + 0x24), read::<u64>(list + 0x28)) else { continue };
        for k in 0..u64::from(n.min(1024)) {
            if let Some(e) = read::<[u8; 8]>(at + 16 * k)
                && u16::from_le_bytes([e[0], e[1]]) == want
            {
                out.push(u64::from(u32::from_le_bytes([e[2], e[3], e[4], e[5]])));
            }
        }
    }
    out
}

fn keys(set: u64) -> Vec<u64> {
    let (Some(groups), Some(table)) = (read::<u32>(set), read::<u64>(set + 8)) else { return Vec::new() };
    let mut out = Vec::new();
    for g in 0..u64::from(groups.min(64)) {
        let at = table + g * 0x90;
        let Some(ctrl) = read::<[u8; 16]>(at) else { break };
        for (k, c) in ctrl.iter().enumerate() {
            if c & 0x80 == 0
                && let Some(key) = read::<u64>(at + 0x10 + 8 * k as u64)
            {
                out.push(key);
            }
        }
    }
    out
}

fn release_holds(player: u64) -> bool {
    let record: unsafe extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(base() + PLAYER_RECORD) };
    let erase: unsafe extern "system" fn(u64, u32, u64) -> u64 = unsafe { std::mem::transmute(base() + ERASE_REQUEST) };
    let r = unsafe { record(player as u32) };
    if r == 0 {
        return false;
    }
    let sets = r + 0x10;
    let mut found = false;
    for slot in 0..3u32 {
        let set = sets + 8 + u64::from(slot) * 16;
        if read::<u32>(set + 4).unwrap_or(0) == 0 {
            continue;
        }
        found = true;
        for key in keys(set) {
            unsafe { erase(sets, slot, key) };
        }
        if read::<u32>(set + 4).unwrap_or(0) != 0 && keys(set).is_empty() {
            unsafe { ((set + 4) as *mut u32).write_volatile(0) };
        }
        native(SET_PLAYER_CONTROL, &[player, u64::from(slot), OWNER]);
        native(CLEAR_STATE_REQUEST, &[player, u64::from(slot), OWNER]);
    }
    found
}

fn our_cams() -> Vec<u64> {
    std::env::var(OUR_CAMS).unwrap_or_default().split(',').filter_map(|x| u64::from_str_radix(x, 16).ok()).collect()
}

pub fn remember_cam(cam: u64) {
    let mut v = our_cams();
    v.push(cam);
    let s = v.iter().map(|c| format!("{c:x}")).collect::<Vec<_>>().join(",");
    unsafe { std::env::set_var(OUR_CAMS, s) };
}

pub fn drop_cams() {
    for cam in our_cams() {
        if native(DOES_CAM_EXIST, &[cam]).is_some_and(|r| r[0] & 0xff != 0) {
            native(SET_CAM_ACTIVE, &[cam, 0]);
            native(DESTROY_CAM, &[cam, 0]);
        }
    }
    unsafe { std::env::remove_var(OUR_CAMS) };
}

pub fn here() {
    drop_cams();
    stray_cams();
    native(RENDER_SCRIPT_CAMS, &[0, 0, 0, 1, 0, 0]);
    native(CLEAR_FOCUS, &[]);
    if let Some(p) = native(PLAYER_PED_ID, &[]) {
        native(FREEZE_ENTITY_POSITION, &[p[0], p[1], 0]);
        native(SET_ENTITY_COLLISION, &[p[0], p[1], 1, 0, 0]);
    }
    let inputs = no_control_requests();
    for &h in &inputs {
        native(REMOVE_CONTROL_REQUEST, &[h]);
    }
    let player = native(GET_CURRENT_PLAYER_ID, &[]).map_or(0, |r| r[0] & 0xffff_ffff);
    let holds = player != 0 && release_holds(player);
    crate::log!("unstick: {} input requests removed, holds {}", inputs.len(), if holds { "released" } else { "none" });
}

fn stray_cams() {
    for h in (0..64u64).flat_map(|g| (0..16).map(move |i| g << 8 | i)) {
        if native(IS_CAM_RENDERING, &[h]).is_some_and(|r| r[0] & 0xff != 0) {
            native(SET_CAM_ACTIVE, &[h, 0]);
            crate::log!("unstick: camera {h:#x} was still rendering");
        }
    }
}

pub fn run() -> String {
    let done = crate::scriptthread::call(|| {
        here();
    });
    if done.is_some() { tr("Unstick me").into() } else { "script thread not ready".into() }
}
