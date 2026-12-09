// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::scriptthread::native;
use crate::values::F32;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const PLAYER_PED_ID: u64 = crate::scriptthread::PLAYER_PED_ID;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const VEHICLE_SEAT_OCCUPANT: u64 = 0x8F49_AC99_44BF_22DD;
const GET_ENTITY_SPEED: u64 = 0x5ACC_207E_0494_5AEF;
const GET_ENTITY_ROTATION: u64 = 0x3CD3_4B70_1F63_5079;
const SET_ENTITY_ROTATION: u64 = 0x0121_BBE1_6337_CEB2;
const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;

pub static ON: AtomicBool = AtomicBool::new(false);
pub static TAKEOFF: F32 = F32::new(18.0);
pub static CRUISE: F32 = F32::new(65.0);
pub static THRUST: F32 = F32::new(7.0);
pub static BANK: F32 = F32::new(65.0);
pub static CLIMB: F32 = F32::new(9.0);

struct Flight {
    veh: [u64; 2],
    speed: f32,
    yaw: f32,
    pitch: f32,
    roll: f32,
    at: std::time::Instant,
}

static FLIGHT: Mutex<Option<Flight>> = Mutex::new(None);
static ARMED: AtomicBool = AtomicBool::new(true);

fn input() -> (f32, f32, f32, f32) {
    if crate::menu::is_open() || !crate::game_focused() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let k = |vk: u16| if crate::pressed(vk) { 1.0f32 } else { 0.0 };
    let (lx, ly, lt, rt) = crate::hotkey::pad_axes();
    let throttle = k(0x57).max(rt);
    let brake = k(0x53).max(lt);
    let pull = (k(0x28) - k(0x26) - ly).clamp(-1.0, 1.0);
    let bank = (k(0x27) - k(0x25) + lx).clamp(-1.0, 1.0);
    (throttle, brake, pull, bank)
}

pub fn frame() {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mut fl = FLIGHT.lock().unwrap();
    let Some(p) = native(PLAYER_PED_ID, &[]) else { return };
    let veh = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).map(|r| [r[0], r[1]]).filter(|v| v[0] != 0);
    let driver = veh.is_some_and(|v| native(VEHICLE_SEAT_OCCUPANT, &[v[0], v[1], u64::from(u32::MAX)]).is_some_and(|r| r[0] == p[0] && r[1] == p[1]));
    let (throttle, brake, pull, bank) = input();
    if pull <= 0.1 {
        ARMED.store(true, Ordering::Relaxed);
    }
    let (Some(v), true) = (veh, driver) else {
        *fl = None;
        return;
    };
    if fl.as_ref().is_some_and(|x| x.veh != v) {
        *fl = None;
    }
    let speed_now = native(GET_ENTITY_SPEED, &v).map_or(0.0, |r| f32::from_bits(r[0] as u32));
    if fl.is_none() {
        if !(throttle > 0.5 && pull > 0.5 && speed_now >= TAKEOFF.get() && ARMED.load(Ordering::Relaxed)) {
            return;
        }
        let yaw = native(GET_ENTITY_ROTATION, &[v[0], v[1], 2]).map_or(0.0, |r| f32::from_bits(r[1] as u32));
        *fl = Some(Flight { veh: v, speed: speed_now, yaw, pitch: 0.0, roll: 0.0, at: std::time::Instant::now() });
        ARMED.store(false, Ordering::Relaxed);
    }
    let Some(s) = fl.as_mut() else { return };
    let dt = s.at.elapsed().as_secs_f32().clamp(0.001, 0.1);
    s.at = std::time::Instant::now();
    let ease = (dt * 3.0).min(1.0);
    let max_pitch = (CLIMB.get() / s.speed.max(1.0)).clamp(0.05, 1.0).asin();
    s.pitch += (pull * max_pitch * if pull < 0.0 { 7.0 / 6.0 } else { 1.0 } - s.pitch) * ease;
    s.roll += (bank * BANK.get().to_radians() - s.roll) * ease;
    s.yaw -= (9.81 * s.roll.tan() / s.speed.max(5.0)).clamp(-1.5, 1.5) * dt;
    s.speed += THRUST.get() * (throttle - brake) * dt;
    if s.speed > CRUISE.get() {
        s.speed -= (s.speed - CRUISE.get()) * 0.5 * dt;
    }
    s.speed -= 9.81 * s.pitch.sin() * dt * 0.5;
    if throttle < 0.1 && s.speed < TAKEOFF.get() {
        *fl = None;
        return;
    }
    s.speed = s.speed.max(0.0);
    let (cp, sp) = (s.pitch.cos(), s.pitch.sin());
    let vel = [-s.yaw.sin() * cp * s.speed, s.yaw.cos() * cp * s.speed, sp * s.speed];
    let rot = crate::scriptthread::v3([s.pitch, -s.roll, s.yaw]);
    native(SET_ENTITY_ROTATION, &[v[0], v[1], rot[0], rot[1], 2, 1]);
    native(SET_ENTITY_VELOCITY, &[&v[..], &crate::scriptthread::v3(vel)[..]].concat());
}

pub fn label() -> String {
    format!("{}: {}", tr("Flying car"), if ON.load(Ordering::Relaxed) { "on" } else { "off" })
}

pub fn toggle() -> String {
    let on = !ON.fetch_xor(true, Ordering::Relaxed);
    if !on {
        crate::scriptthread::call(|| *FLIGHT.lock().unwrap() = None);
    }
    if on { tr("Flying car: on (drive fast, hold the throttle, pull back)").into() } else { format!("{} {}", tr("Flying car:"), tr("off")) }
}

pub fn to_settings() -> String {
    format!("flycar.on={}\n", u8::from(ON.load(Ordering::Relaxed)))
}

pub fn from_settings(text: &str) {
    ON.store(text.lines().any(|l| l.trim() == "flycar.on=1"), Ordering::Relaxed);
}

pub fn reset() {
    ON.store(false, Ordering::Relaxed);
    for (v, d) in [(&TAKEOFF, 18.0), (&CRUISE, 65.0), (&THRUST, 7.0), (&BANK, 65.0), (&CLIMB, 9.0)] {
        v.put(d);
    }
}
