// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::log;
use crate::mem::read;
use crate::scriptthread::{self as st, native};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const EVENT_TYPE: u64 = 0xB73A_81DD_DB2C_9477;
pub const SKIP_STAGE: u32 = 4;
const SUBMIT_SCRIPT_EVENT: u64 = 0xE220_C232_4E22_7F3C;
const GET_PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;

fn owns_event() -> bool {
    crate::scriptspawn::owns(EVENT_TYPE)
}

pub fn send(code: u32) -> String {
    match submit(EVENT_TYPE, owns_event, code) {
        Some((Ok(s), t)) => {
            log!("mission: event {code} sent from thread {t}: {s}");
            if code == SKIP_STAGE { tr("skip sent (mission stages only)").into() } else { tr("mission event {code} sent").replacen("{code}", &code.to_string(), 1) }
        }
        Some((Err(e), _)) => format!("{}: {e}", tr("skip failed")),
        None => tr("skip failed: no script thread with the mission event type").into(),
    }
}

pub fn submit(ty: u64, want: fn() -> bool, code: u32) -> Option<(Result<String, String>, u64)> {
    st::call_in(0, want, Duration::from_secs(5), move || {
        let rec = crate::scriptspawn::type_record(ty);
        if rec == 0 {
            return Err(tr("no event type in this script program").to_string());
        }
        let size = read::<u16>(rec + 0x70).unwrap_or(0);
        let id = read::<u32>(rec + 0x18).unwrap_or(0);
        let mut payload = [0u64; 0x1b0 / 8];
        payload[0] = u64::from(code);
        let tyo = [0u64, 0, rec];
        let player = native(GET_PLAYER_INDEX, &[]).map_or(0, |r| r[0]);
        let mut bits = 1u64 << (player & 63);
        native(SUBMIT_SCRIPT_EVENT, &[payload.as_ptr() as u64, tyo.as_ptr() as u64, &mut bits as *mut u64 as u64]).ok_or(tr("command not bound"))?;
        Ok(format!("record {rec:#x} id {id:#x} size {size}"))
    })
}

/// Skip checkpoint (the game's own pause-menu skip). Event codes, from the mission base
/// class's handler (program 0x0206057F, Method_22): 1 retry_checkpoint, 2 restart_mission,
/// 3 quit_mission, 4 skip_checkpoint. A stage skip can end in a pass and the flow controller's
/// autosave, so the save guard goes up first (and stays 3 min).
pub fn skip() -> String {
    if let Err(e) = crate::nosave::guard(180) {
        return e;
    }
    send(SKIP_STAGE)
}

pub fn skip_unguarded() -> String {
    send(SKIP_STAGE)
}

/// Whether a mission is running. Always false for now, with what the scripts say logged.
///
/// The old check (does the calling thread's program take the mission event) ran on the worker,
/// where it read the worker's own thread storage and once called through a stray pointer: the
/// round 20 crash on `event start`. Asked of the script threads instead, it is no signal either:
/// the story flow, random events, robberies and ambient area programs all take the mission event
/// (round 20: 0x33CD097C at home, 0xAB25EE93 by the strip club), so every event start, `event tp`
/// and `event back` was refused in free roam. Until a real mission signal is found this answers
/// "no mission", as the old check did in practice, and logs when a program outside those lists
/// takes the event, to find one.
///
/// Round 21 (live, `event mission` probe, sampled in free roam, during a started yard sale, with
/// the ambient atmmugging robbery running, and at all 32 blipped mission starts): no candidate
/// tells a mission apart yet. SET_MISSION_FLAG has no getter and its handler only locks and calls
/// on (no flag byte in reach); the mission HUD bytes (+0x192 31, +0x197 0, +0x1B8 1, +0x1BC 0),
/// the two mission HUD getters (0) and the GPS route slots (only slot 4) read the same in all
/// those states; and programs from the mission start list (survivalcompoundtrap, motelrecoverrent,
/// syntheticslab, dealercontact, mechaniccontact, aftermathkeysstash) run in free roam, so a
/// program list would refuse events there. No mission could be started by script to sample the
/// inside of one, so this stays "no mission".
pub fn running() -> bool {
    if !st::on_script_thread() {
        let t = st::call_in(0, mission_thread, MISSION_ASK, || ()).map_or(0, |(_, t)| t);
        static LAST: AtomicU64 = AtomicU64::new(0);
        if t != 0 && LAST.swap(t, Ordering::Relaxed) != t {
            log!("mission: script thread {t} takes the mission event (not treated as a mission: no reliable signal yet)");
        }
    }
    false
}

/// The story flow program (`story000`): it runs all the time and takes the mission event too,
/// so it alone says nothing about a mission (round 20: every event start was refused in free roam).
const STORY_FLOW: u32 = 0x5B5E_EFFE;

/// Whether a program that takes the mission event is a mission: not the story flow and not a
/// random event or robbery (an atmmugging nearby made every event start refuse in round 20).
fn is_mission_program(h: u32) -> bool {
    h != STORY_FLOW && !crate::randevents::is_event_program(h) && !crate::robbery::is_robbery_program(h)
}

/// On a script thread: this thread takes the mission event and runs a mission program.
fn mission_thread() -> bool {
    owns_event() && native(st::GET_ID_OF_THIS_THREAD, &[]).and_then(|r| crate::randevents::program_of_thread(st::game_base(), r[0] as u32)).is_some_and(is_mission_program)
}

/// SET_MISSION_FLAG's handler (natives-gta6-merged.json, 6 script calls) and the mission HUD
/// object the HUD getters read (Ghidra 0x149E24DE0).
const SET_MISSION_FLAG_RVA: u64 = 0x03E9_0DF0;
const MISSION_HUD_RVA: u64 = 0x09E2_4DE0;
const IS_MISSION_HUD_SECTION_VISIBLE: u64 = 0x6060_94A7_5093_6A9A;
const IS_MISSION_HUD_ITEM_VISIBLE: u64 = 0x2500_C6A2_BC6D_F401;
const IS_GPS_SLOT_ACTIVE: u64 = 0xA622_71C0_366E_CBA9;
const IS_CUTSCENE_PLAYING: u64 = 0x5729_0336_25ED_A6F2;

/// The byte a store instruction near the start of a handler writes: `mov [rip+d], r8` (88 05/0D/
/// 15/1D/25/2D/35/3D, optionally with a REX 40..4F) or `mov byte [rip+d], imm8` (C6 05). Returns
/// the target's offset from the handler's start.
fn rip_store_target(code: &[u8]) -> Option<i64> {
    let mut i = 0;
    while i + 6 <= code.len() {
        let (o, m) = (code[i], code[i + 1]);
        let rex = (0x40..=0x4f).contains(&o) && i + 7 <= code.len() && code[i + 1] == 0x88 && code[i + 2] & 0xc7 == 0x05;
        let (at, len) = if rex {
            (i + 3, 7)
        } else if o == 0x88 && m & 0xc7 == 0x05 {
            (i + 2, 6)
        } else if o == 0xc6 && m == 0x05 && i + 7 <= code.len() {
            (i + 2, 7)
        } else {
            i += 1;
            continue;
        };
        let d = i32::from_le_bytes(code[at..at + 4].try_into().ok()?);
        return Some(i as i64 + len as i64 + i64::from(d));
    }
    None
}

/// `event mission`: logs every mission signal candidate once (round 21 research, read only).
pub fn probe(g: &crate::locate::Game) -> String {
    let b = g.base;
    let code = crate::mem::read_bytes(b + SET_MISSION_FLAG_RVA, 48).unwrap_or_default();
    let flag = rip_store_target(&code).map(|o| (b + SET_MISSION_FLAG_RVA).wrapping_add_signed(o));
    let flag_v = flag.and_then(read::<u8>);
    let hud = b + MISSION_HUD_RVA;
    let h = |o: u64| read::<u8>(hud + o).map_or(-1, i32::from);
    let h32 = |o: u64| read::<u32>(hud + o).map_or(-1, |v| v as i64);
    let sc = st::call(|| {
        let y = |n: u64, a: &[u64]| native(n, a).map_or(-1, |r| i32::from(r[0] & 0xff != 0));
        let gps: Vec<i32> = (0..5).map(|s| y(IS_GPS_SLOT_ACTIVE, &[s])).collect();
        (y(IS_MISSION_HUD_SECTION_VISIBLE, &[]), y(IS_MISSION_HUD_ITEM_VISIBLE, &[]), gps, y(IS_CUTSCENE_PLAYING, &[]))
    });
    let threads = crate::randevents::all_threads(g).map_or_else(|| "?".into(), |v| v.iter().map(|t| format!("{:x}", t.1)).collect::<Vec<_>>().join(" "));
    let hex: String = code.iter().take(32).map(|x| format!("{x:02x}")).collect();
    let out = format!(
        "mission probe: flag {:?}={:?} (code {hex}); hud +192={} +197={} +1b8={} +1bc={}; script {:?}; threads {threads}",
        flag.map(|f| format!("{:#x}", f.wrapping_sub(b))),
        flag_v,
        h(0x192),
        h(0x197),
        h32(0x1b8),
        h32(0x1bc),
        sc
    );
    log!("{out}");
    out.chars().take(300).collect()
}

/// How long a worker check waits for a mission script thread to answer.
const MISSION_ASK: Duration = Duration::from_millis(500);

const IS_PED_DEAD_OR_DYING: u64 = 0x7736_AFC7_CCE8_2124;
const IS_PLAYER_BEING_ARRESTED: u64 = 0x9C3A_7C8B_37E7_C516;
const IS_SCREEN_FADED_OUT: u64 = 0x20D0_07B8_0AB8_D37F;
const SET_CONTROL_VALUE_NEXT_FRAME: u64 = 0x045C_4FA1_175D_A798;
const INPUT_GAME_MENU_OPTION: u64 = 0xFBD7_B3E6;
const WINDOW_MS: u64 = 30_000;
static FAIL: AtomicU64 = AtomicU64::new(0);
const FADED: u64 = 1 << 63;

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

pub fn fail_tick(ped: [u64; 2]) {
    let b = |r: Option<[u64; 4]>| r.is_some_and(|r| r[0] & 0xff != 0);
    let failing = b(native(IS_PED_DEAD_OR_DYING, &[ped[0], ped[1], 1])) || b(native(IS_PLAYER_BEING_ARRESTED, &[ped[0], ped[1], 1]));
    let now = now_ms();
    let mut f = FAIL.load(Ordering::Relaxed);
    if f != 0 && now - (f & !FADED) > WINDOW_MS {
        f = 0;
    }
    if f == 0 {
        if failing {
            log!("mission: player down, auto-skip armed");
            f = now;
        }
    } else if f & FADED == 0 && b(native(IS_SCREEN_FADED_OUT, &[])) {
        f |= FADED;
    }
    FAIL.store(f, Ordering::Relaxed);
    if f & FADED == 0 {
        return;
    }
    let t = (now - (f & !FADED)) % 1000;
    if t % 500 < 200 {
        native(SET_CONTROL_VALUE_NEXT_FRAME, &[if t < 500 { 0 } else { 2 }, INPUT_GAME_MENU_OPTION, u64::from(1.0f32.to_bits())]);
    }
}

const CONTROLLER: u32 = 0xB63F_E7D7;
const SCRIPT_THREADS: u64 = 0x09DF_7858;
const SCRIPT_THREAD_COUNT: u64 = 0x09DF_7860;
const JCC: usize = 0x1_FF47;
static ORIG: [u8; 25] = [
    0xD7, 0x32, 0x94, 0x19, 0xB7, 0xB2, 0xC9, 0xC5, 0xF1, 0xB1, 0xB3, 0x11, 0x46, 0xB9, 0xD3, 0xC1, 0x20, 0xA6, 0x44, 0x1F, 0xCD, 0x45, 0xFC, 0x46, 0x99,
];
static PAYLOAD: [u8; 22] = [0x19, 0xB7, 0x1A, 0x90, 0xDD, 0x0B, 0xF6, 0xC2, 0xD5, 0x0B, 0x5E, 0x67, 0xB1, 0xB3, 0x85, 0x1D, 0xA7, 0x7C, 0xC1, 0x69, 0x19, 0x65];
const ARM: u8 = 0xE0;

fn module_code(g: &crate::locate::Game, hash: u32) -> Option<(u64, usize)> {
    let n = read::<u16>(g.base + SCRIPT_THREAD_COUNT)? as u64;
    let table = read::<u64>(g.base + SCRIPT_THREADS).filter(|&t| crate::mem::ptr_ok(t))?;
    let mut progs: Vec<u64> = Vec::new();
    for i in 0..n.min(1024) {
        let Some(p) = read::<u64>(table + 8 * i).filter(|&p| crate::mem::ptr_ok(p)) else { continue };
        let Some(prog) = read::<u64>(p + 0x270).filter(|&p| crate::mem::ptr_ok(p)) else { continue };
        if !progs.contains(&prog) {
            progs.push(prog);
        }
    }
    let mut k = 0;
    while k < progs.len() && progs.len() < 400 {
        let p = progs[k];
        k += 1;
        let count = read::<u32>(p + 0x144).unwrap_or(0).min(1000) as u64;
        let Some(list) = read::<u64>(p + 0x148).filter(|&l| crate::mem::ptr_ok(l)) else { continue };
        for j in 0..count {
            if let Some(m) = read::<u64>(list + 24 * j).filter(|&m| crate::mem::ptr_ok(m))
                && !progs.contains(&m)
            {
                progs.push(m);
            }
        }
    }
    progs.into_iter().find(|&p| read::<u32>(p + 0x10) == Some(hash)).and_then(|p| {
        let code = read::<u64>(p + 0xE8).filter(|&c| crate::mem::ptr_ok(c))?;
        let len = read::<u32>(p + 0xF8)? as usize;
        (len > JCC + ORIG.len() && len < 32 << 20).then_some((code, len))
    })
}

fn write(at: u64, bytes: &'static [u8]) {
    crate::gamethread::call(move || unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) });
}

pub fn skip_mission(g: &crate::locate::Game) -> String {
    let Some((code, _)) = module_code(g, CONTROLLER) else { return tr("No active mission to skip").into() };
    let at = code + JCC as u64;
    if crate::mem::read_bytes(at, ORIG.len()).as_deref() != Some(&ORIG[..]) {
        log!("mission: skip refused, controller bytes at {at:#x} are not the expected ones");
        return format!("{}: {}", tr("Not done"), tr("this game version's mission code is not the one expected"));
    }
    write(at + 3, &PAYLOAD);
    write(at + 2, &[ARM]);
    log!("mission: skip armed at {at:#x}");
    crate::nap(Duration::from_millis(150));
    if module_code(g, CONTROLLER).is_some_and(|c| c.0 == code) {
        write(at + 2, &ORIG[2..3]);
        crate::nap(Duration::from_millis(50));
        if module_code(g, CONTROLLER).is_some_and(|c| c.0 == code) {
            write(at + 3, &ORIG[3..]);
        }
    }
    tr("Skipping mission...").into()
}

const OPENING_FLAG: u64 = 0x074F_C238;
const OPENING_READER_A: u64 = 0x0234_8F72;
const OPENING_READER_B: u64 = 0x0234_8FD2;
static OPENING_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn opening_ok() -> bool {
    let base = st::game_base();
    [OPENING_READER_A, OPENING_READER_B].into_iter().all(|r| {
        let mut want = vec![0x80, 0x3d];
        want.extend(((OPENING_FLAG as i64 - (r + 7) as i64) as i32).to_le_bytes());
        want.push(1);
        crate::mem::read_bytes(base + r, 7).is_some_and(|b| b == want)
    })
}

pub fn set_opening(on: bool) {
    if !opening_ok() {
        return log!("opening: this build's scene code is not the expected one: not set");
    }
    if on || OPENING_SET.swap(false, Ordering::Relaxed) {
        unsafe { ((st::game_base() + OPENING_FLAG) as *mut u8).write_volatile(u8::from(on)) };
        OPENING_SET.store(on, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_mission_check_off_the_script_thread_never_reads_this_threads_context() {
        // no script thread is open in tests: the answer is "no mission" at once, from the queue,
        // not from a script context looked up in this thread's storage
        crate::scriptthread::pretend_script_thread(false);
        let t = std::time::Instant::now();
        assert!(!super::running());
        assert!(t.elapsed() < super::MISSION_ASK);
    }

    #[test]
    fn a_byte_store_relative_to_the_handler_is_found() {
        // mov [rip+0x10], al at offset 2: the target is 2 + 6 + 0x10 from the handler's start
        assert_eq!(super::rip_store_target(&[0x90, 0x90, 0x88, 0x05, 0x10, 0, 0, 0]), Some(0x18));
        // REX form, and mov byte [rip-4], 1
        assert_eq!(super::rip_store_target(&[0x40, 0x88, 0x3d, 0x00, 0x01, 0, 0, 0]), Some(0x107));
        assert_eq!(super::rip_store_target(&[0xc6, 0x05, 0xfc, 0xff, 0xff, 0xff, 1]), Some(3));
        // the live SET_MISSION_FLAG handler starts with a lock and a call: no store in reach
        let live = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x2b, 0x48, 0x8d, 0x3d, 0xda, 0x36, 0xc4, 0x06];
        assert_eq!(super::rip_store_target(&live), None);
    }

    #[test]
    fn the_story_flow_and_random_events_are_not_missions() {
        assert!(!super::is_mission_program(super::STORY_FLOW));
        assert!(!super::is_mission_program(0x9055_121A)); // atmmugging
        assert!(!super::is_mission_program(crate::randevents::program_hash("yardsale")));
        assert!(super::is_mission_program(0x1234_5678));
    }
}
