// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::locate::Game;
use crate::mem::read;
use crate::scriptthread::{cmd, entity_cmd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const DAMAGE_TYPES: i32 = 19;
const INFINITE_STAMINA_FLAG: u32 = 540;
const SET_ENTITY_INVINCIBLE: u64 = 0x3BD9_0347_5A3C_78C9;
const SET_PED_INFINITE_AMMO_ALL_WEAPONS: u64 = 0xB974_9640_0434_A90C;
const SET_PED_CONFIG_FLAG: u64 = 0x40BE_3B9C_E6EC_01B3;
const SET_ENTITY_HEALTH: u64 = 0x7420_54EA_53D8_9812;
const GET_PED_MAX_HEALTH: u64 = 0x17CD_B10C_B8FF_5BE9;
const SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D;
const SET_VEHICLE_DIRT_LEVEL: u64 = 0x116E_A2F5_8A73_CB9F;
const SET_CLOCK_TIME: u64 = 0x04D2_1127_C5AD_3A60;

pub static GOD: AtomicBool = AtomicBool::new(false);
pub static AMMO: AtomicBool = AtomicBool::new(false);
pub static STAMINA: AtomicBool = AtomicBool::new(false);

fn on_game<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    crate::gamethread::call(f)
}

pub fn set_god(g: &Game, ped: u64, on: bool) {
    if entity_cmd(g.base, ped, SET_ENTITY_INVINCIBLE, &[u64::from(on)]).is_some() {
        return;
    }
    god_on_game(g, ped, on);
}

fn god_on_game(g: &Game, ped: u64, on: bool) {
    let base = g.base;
    on_game(move || unsafe {
        let f: unsafe extern "system" fn(u64, i32, f32) = std::mem::transmute(base + 0x04be_3640);
        for t in 0..DAMAGE_TYPES {
            f(ped, t, if on { 0.0 } else { 1.0 });
        }
    });
}

const GET_CURRENT_PED_WEAPON: u64 = 0x465F_E2AB_C578_1BB4;
const GET_AMMO_IN_CLIP: u64 = 0x767F_0AE9_9870_FF7A;
const SET_AMMO_IN_CLIP: u64 = 0x29A3_4B68_232D_56CB;

const SET_PED_INFINITE_AMMO_CLIP: u64 = 0x4943_58BE_0455_E1F9;

pub fn install(g: &Game) {
    if let Ok(ped) = crate::game::player_ped(g) {
        entity_cmd(g.base, ped, SET_PED_INFINITE_AMMO_CLIP, &[0]);
    }
    crate::events::on(g, crate::events::Event::PlayerShot, refill_clip);
}

pub fn refill_clip(g: &Game) {
    if crate::toggles::is_on(crate::toggles::AMMO) {
        top_up(g);
    }
}

fn weapon_ref(key: &[u8; 16]) -> [u64; 4] {
    let q0 = u64::from_le_bytes(key[..8].try_into().unwrap());
    let q1 = u64::from_le_bytes(key[8..].try_into().unwrap());
    [(q0 >> 32) | (q0 & 0xffff_ffff) << 32, (q1 >> 32) | (q1 & 0xffff_ffff) << 32, 0, 0]
}

pub fn top_up(g: &Game) -> String {
    let cached = KEYS.lock().unwrap().clone();
    match fill_held(cached) {
        Ok(done) => done,
        Err(held) if held != 0 => {
            let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
            let keys: Vec<[u8; 16]> = crate::garage::items(g, ped).into_iter().filter(|i| i.hash == held).map(|i| i.key).collect();
            *KEYS.lock().unwrap() = (held, keys.clone());
            fill_held((held, keys)).unwrap_or_else(|h| format!("{h:08x}: no item fills"))
        }
        Err(_) => "no weapon in hand".into(),
    }
}

static KEYS: std::sync::Mutex<(u32, Vec<[u8; 16]>)> = std::sync::Mutex::new((0, Vec::new()));

fn fill_held((cached, keys): (u32, Vec<[u8; 16]>)) -> Result<String, u32> {
    crate::scriptthread::call(move || {
        use crate::scriptthread::{native, PLAYER_PED_ID};
        let Some(p) = native(PLAYER_PED_ID, &[]) else { return Err(0) };
        let mut w = [0u64; 4];
        let held = native(GET_CURRENT_PED_WEAPON, &[p[0], p[1], w.as_mut_ptr() as u64, 0, 0]).filter(|r| r[0] & 0xff != 0).map(|_| w[0] as u32).unwrap_or(0);
        if held == 0 || held != cached {
            return Err(held);
        }
        let clip = |r: &mut [u64; 4]| {
            let mut n = 0u64;
            native(GET_AMMO_IN_CLIP, &[p[0], p[1], &mut n as *mut u64 as u64, r.as_mut_ptr() as u64]).filter(|x| x[0] & 0xff != 0).map(|_| n & 0xffff_ffff)
        };
        let mut out = Vec::new();
        for k in &keys {
            let mut r = weapon_ref(k);
            let Some(before) = clip(&mut r) else { continue };
            native(SET_AMMO_IN_CLIP, &[p[0], p[1], r.as_mut_ptr() as u64, 9999]);
            out.push(format!("{before} -> {:?}", clip(&mut r)));
        }
        if out.is_empty() {
            return Err(held);
        }
        Ok(format!("{held:08x}: {}", out.join(", ")))
    })
    .unwrap_or(Err(0))
}

pub fn set_ammo(g: &Game, ped: u64, on: bool) {
    if entity_cmd(g.base, ped, SET_PED_INFINITE_AMMO_ALL_WEAPONS, &[u64::from(on)]).is_some() {
        return;
    }
    ammo_on_game(g, ped, on);
}

fn ammo_on_game(g: &Game, ped: u64, on: bool) {
    let (base, id) = (g.base, read::<u32>(ped + 0x9c).unwrap_or(0));
    on_game(move || unsafe {
        let inv_of: unsafe extern "system" fn(u32) -> u64 = std::mem::transmute(base + 0x050a_b0d0);
        let inv = inv_of(id);
        if inv == 0 {
            return;
        }
        let ammo: unsafe extern "system" fn(u64, u8) = std::mem::transmute(base + 0x01db_4130);
        ammo(inv + 0x190, u8::from(on));
    });
}

pub fn set_stamina(g: &Game, ped: u64, on: bool) {
    if entity_cmd(g.base, ped, SET_PED_CONFIG_FLAG, &[u64::from(INFINITE_STAMINA_FLAG), u64::from(on)]).is_some() {
        return;
    }
    stamina_on_game(g, ped, on);
}

fn stamina_on_game(g: &Game, ped: u64, on: bool) {
    let base = g.base;
    on_game(move || unsafe {
        let f: unsafe extern "system" fn(u64, u32, u8) = std::mem::transmute(base + 0x0126_7370);
        f(ped, INFINITE_STAMINA_FLAG, u8::from(on));
    });
}

pub fn heal(g: &Game, ped: u64) -> bool {
    let base = g.base;
    let by_cmd = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, ped);
        let max = crate::scriptthread::native(GET_PED_MAX_HEALTH, &h)?[0] as u32;
        crate::scriptthread::native(SET_ENTITY_HEALTH, &[h[0], h[1], u64::from(max), 0, 0, 1, 1])
    })
    .flatten();
    if by_cmd.is_some() {
        return true;
    }
    let base = g.base;
    on_game(move || unsafe {
        let max: unsafe extern "system" fn(u64) -> f32 = std::mem::transmute(base + 0x0088_b860);
        let set: unsafe extern "system" fn(u64, f32, u8) = std::mem::transmute(base + 0x0191_d9b0);
        set(ped, max(ped), 0);
    })
    .is_some()
}

pub fn fix_car(g: &Game, veh: u64) -> bool {
    if entity_cmd(g.base, veh, SET_VEHICLE_FIXED, &[]).is_some() {
        entity_cmd(g.base, veh, SET_VEHICLE_DIRT_LEVEL, &[u64::from(0.0f32.to_bits())]);
        return true;
    }
    let base = g.base;
    on_game(move || unsafe {
        let f: unsafe extern "system" fn(u64) = std::mem::transmute(base + 0x01d1_b1c0);
        f(veh);
    })
    .is_some()
}

pub fn set_time(g: &Game, hour: i32) {
    if cmd(SET_CLOCK_TIME, &[hour as u32 as u64, 0, 0, 0]).is_some() {
        return;
    }
    let base = g.base;
    on_game(move || unsafe {
        let f: unsafe extern "system" fn(i32, i32, i32) = std::mem::transmute(base + 0x01ab_9b20);
        f(hour, 0, 0);
    });
}

pub fn tick(g: &Game) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if now < LAST.load(Ordering::Relaxed) + 2 {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    crate::perf::time(&crate::perf::PLAYER_STEPS[crate::perf::P_SWAP], || crate::swap::tick(g));
    crate::perf::time(&crate::perf::PLAYER_STEPS[crate::perf::P_TOGGLES], || toggles_tick(g));
}

/// God mode, infinite ammo and stamina, reapplied every 2 s.
fn toggles_tick(g: &Game) {
    let (god, ammo, stamina) = (GOD.load(Ordering::Relaxed), AMMO.load(Ordering::Relaxed), STAMINA.load(Ordering::Relaxed));
    if !(god || ammo || stamina) {
        return;
    }
    let Ok(ped) = crate::game::player_ped(g) else { return };
    // Every 2 s on the worker: one script-thread job for all three, bounded by POLL (not the 5 s
    // of entity_cmd), so a stalled script thread (loading, pause) does not hold the menu.
    let open = crate::scriptthread::is_open();
    let base = g.base;
    let ran = if open {
        crate::scriptthread::call_for(crate::scriptthread::POLL, move || {
            use crate::scriptthread::{handle_of, native};
            let h = handle_of(base, ped);
            let one = |id: u64, rest: &[u64]| native(id, &[&h[..], rest].concat()).is_some();
            [
                !god || one(SET_ENTITY_INVINCIBLE, &[1]),
                !ammo || (one(SET_PED_INFINITE_AMMO_CLIP, &[1]) && one(SET_PED_INFINITE_AMMO_ALL_WEAPONS, &[1])),
                !stamina || one(SET_PED_CONFIG_FLAG, &[u64::from(INFINITE_STAMINA_FLAG), 1]),
            ]
        })
    } else {
        None
    };
    static STALLED: AtomicBool = AtomicBool::new(false);
    let stalled = open && ran.is_none();
    if STALLED.swap(stalled, Ordering::Relaxed) != stalled {
        if stalled {
            crate::log!("player: script thread did not answer in {:?}; god mode / ammo / stamina keep their last state, retried every 2 s", crate::scriptthread::POLL);
        } else {
            crate::log!("player: script thread answers again; god mode / ammo / stamina reapplied");
        }
    }
    let fallbacks: [(bool, fn(&Game, u64, bool)); 3] = [(god, god_on_game), (ammo, ammo_on_game), (stamina, stamina_on_game)];
    for (i, (want, on_game_fn)) in fallbacks.into_iter().enumerate() {
        if want && after_poll(open, ran.map(|r| r[i])) == Reapply::GameThread {
            on_game_fn(g, ped, true);
        }
    }
}

/// What the player tick does for one switch after asking the script thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reapply {
    /// The script thread set it.
    Done,
    /// No script-thread hook, or the command is not bound: set it on the game thread.
    GameThread,
    /// The hook is there but did not answer within POLL: leave it as last applied, the next tick
    /// tries again (a game-thread write while the game is stalled would only wait too).
    KeepLast,
}

/// `open`: the script-thread hook takes jobs; `ran`: None = no answer in time, Some(bound) = the
/// job ran and the command was (or was not) bound.
fn after_poll(open: bool, ran: Option<bool>) -> Reapply {
    match (open, ran) {
        (false, _) | (true, Some(false)) => Reapply::GameThread,
        (true, None) => Reapply::KeepLast,
        (true, Some(true)) => Reapply::Done,
    }
}

#[cfg(test)]
mod tests {
    use super::{Reapply, after_poll};

    #[test]
    fn timeout_keeps_the_last_state() {
        assert_eq!(after_poll(true, None), Reapply::KeepLast);
    }

    #[test]
    fn no_hook_or_unbound_command_uses_the_game_thread() {
        assert_eq!(after_poll(false, None), Reapply::GameThread);
        assert_eq!(after_poll(true, Some(false)), Reapply::GameThread);
    }

    #[test]
    fn answered_is_done() {
        assert_eq!(after_poll(true, Some(true)), Reapply::Done);
    }

    #[test]
    fn hook_is_closed_in_tests() {
        assert!(!crate::scriptthread::is_open());
    }
}
