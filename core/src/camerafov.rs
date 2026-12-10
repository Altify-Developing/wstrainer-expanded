// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Camera: field of view and camera shake off. GTA VI has no command to set the gameplay camera's
//! FOV, so a script camera copies the gameplay camera's position and angle every frame with the
//! chosen FOV (paused while the free camera is on). Experimental.

use crate::lang::tr;
use crate::scriptthread::{native, to_v3, v3};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const CREATE_CAMERA: u64 = 0x15B9_93B9_A832_0786;
const DEFAULT_SCRIPTED_CAMERA: u64 = 0x0192_86A9;
const SET_CAM_ACTIVE: u64 = 0x9EC7_FF37_78D6_A435;
const RENDER_SCRIPT_CAMS: u64 = 0x1B6B_D1B0_CCD7_EE98;
const SET_CAM_COORD: u64 = 0x611B_6219_0611_82BE;
const SET_CAM_ROT: u64 = 0xF528_78E6_9C20_597E;
const SET_CAM_FOV: u64 = 0x7726_2BD6_D899_91A6;
const DESTROY_CAM: u64 = 0x2802_AEBA_B198_1F49;
const GET_GAMEPLAY_CAM_COORD: u64 = 0xF467_A691_A6AC_DFDF;
const GET_GAMEPLAY_CAM_ROT: u64 = 0xA7D6_A859_FDAD_2D4A;
const SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE: u64 = 0x3B5B_B7C7_A8F1_CA0A;
const SET_CINEMATIC_CAM_SHAKE_AMPLITUDE: u64 = 0x3536_80C7_EFF9_88BE;
// gaps3: a shake already running is stopped too (natives-gta6-merged.json, listing; as combat.rs)
const IS_GAMEPLAY_CAM_SHAKING: u64 = 0x5F5B_2410_15B3_A0B5;
const STOP_GAMEPLAY_CAM_SHAKING: u64 = 0x6F04_9A06_1F21_BC2D;
/// toggles.rs "Free camera".
const FREECAM_TOGGLE: usize = 35;

pub const BASE: usize = 4030;
pub const FOV: usize = BASE;
pub const SHAKE: usize = BASE + 1;
pub const END: usize = BASE + 2;
pub const IDS: [usize; 2] = [FOV, SHAKE];

/// Index 0 is the game's own FOV.
const FOVS: [f32; 10] = [0.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0];
static K: AtomicUsize = AtomicUsize::new(0);
static NO_SHAKE: AtomicBool = AtomicBool::new(false);
static CAM: AtomicU64 = AtomicU64::new(0);

pub fn label(i: usize) -> String {
    match i {
        FOV => match K.load(Ordering::Relaxed) {
            0 => format!("{}: {}", tr("Field of view"), tr("game")),
            k => format!("{}: {:.0}\u{b0}", tr("Field of view"), FOVS[k]),
        },
        _ => format!("{}: {}", tr("No camera shake"), crate::worldx::on_off(NO_SHAKE.load(Ordering::Relaxed))),
    }
}

pub fn help(i: usize) -> &'static str {
    match i {
        FOV => tr("Left / Right: game, or 30 to 110 degrees (a copy of the game camera; experimental)"),
        _ => tr("Stops the gameplay and cinematic camera from shaking"),
    }
}

/// No camera shake is on.
pub fn no_shake() -> bool {
    NO_SHAKE.load(Ordering::Relaxed)
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    (i == FOV).then(|| (Some(K.load(Ordering::Relaxed)), FOVS.len()))
}

pub fn activate(i: usize, fwd: bool) -> String {
    if i == FOV {
        let n = FOVS.len();
        K.store((K.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n, Ordering::Relaxed);
    } else if fwd {
        NO_SHAKE.fetch_xor(true, Ordering::Relaxed);
    }
    label(i)
}

fn release(render_off: bool) {
    let cam = CAM.swap(0, Ordering::Relaxed);
    if cam != 0 {
        if render_off {
            native(RENDER_SCRIPT_CAMS, &[0, 0, 0, 1, 0, 0]);
        }
        native(SET_CAM_ACTIVE, &[cam, 0]);
        native(DESTROY_CAM, &[cam, 0]);
    }
}

/// Script-thread frame.
pub fn frame() {
    if NO_SHAKE.load(Ordering::Relaxed) {
        native(SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE, &[0]);
        native(SET_CINEMATIC_CAM_SHAKE_AMPLITUDE, &[0]);
        if native(IS_GAMEPLAY_CAM_SHAKING, &[]).is_some_and(|r| r[0] & 0xff != 0) {
            native(STOP_GAMEPLAY_CAM_SHAKING, &[1]);
        }
    }
    let k = K.load(Ordering::Relaxed);
    if k == 0 || crate::toggles::is_on(FREECAM_TOGGLE) {
        release(k == 0);
        return;
    }
    let mut cam = CAM.load(Ordering::Relaxed);
    if cam == 0 {
        cam = native(CREATE_CAMERA, &[DEFAULT_SCRIPTED_CAMERA, 0]).map_or(0, |r| r[0] & 0xffff_ffff);
        if cam == 0 || cam == 0xffff_ffff {
            K.store(0, Ordering::Relaxed);
            return crate::log!("camerafov: camera not created, FOV back to game");
        }
        CAM.store(cam, Ordering::Relaxed);
        native(SET_CAM_ACTIVE, &[cam, 1]);
        native(RENDER_SCRIPT_CAMS, &[1, 0, 0, 1, 0, 0]);
        crate::log!("camerafov: camera {cam:#x}, FOV {}", FOVS[k]);
    }
    let (Some(at), Some(rot)) = (native(GET_GAMEPLAY_CAM_COORD, &[]), native(GET_GAMEPLAY_CAM_ROT, &[2])) else { return };
    let (p, r) = (v3(to_v3(&at)), v3(to_v3(&rot)));
    native(SET_CAM_COORD, &[cam, p[0], p[1], 0]);
    native(SET_CAM_ROT, &[cam, r[0], r[1], 2, 0]);
    native(SET_CAM_FOV, &[cam, u64::from(FOVS[k].to_bits())]);
}

/// Reset everything: game FOV (the next frame releases the camera), shake back on.
pub fn reset() {
    K.store(0, Ordering::Relaxed);
    NO_SHAKE.store(false, Ordering::Relaxed);
}

/// Unload: give the game its camera back.
pub fn shutdown() {
    K.store(0, Ordering::Relaxed);
    crate::scriptthread::call(|| release(true));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fov_row_wraps_and_resets() {
        assert_eq!(FOVS[0], 0.0, "step 0 is the game's own");
        assert!(FOVS[1..].windows(2).all(|w| w[0] < w[1]) && FOVS[1..].iter().all(|&f| (1.0..=130.0).contains(&f)));
        assert_eq!(slider(SHAKE), None);
        activate(FOV, false);
        assert_eq!(K.load(Ordering::Relaxed), FOVS.len() - 1, "Left from game goes to the widest");
        assert!(label(FOV).contains("110"));
        activate(FOV, true);
        assert_eq!(K.load(Ordering::Relaxed), 0);
        activate(SHAKE, false);
        assert!(!NO_SHAKE.load(Ordering::Relaxed), "Left does not flip the switch");
        activate(SHAKE, true);
        assert!(NO_SHAKE.load(Ordering::Relaxed));
        reset();
        assert!(!NO_SHAKE.load(Ordering::Relaxed) && K.load(Ordering::Relaxed) == 0);
        assert!(IDS.iter().all(|&i| !help(i).is_empty()));
    }
}
