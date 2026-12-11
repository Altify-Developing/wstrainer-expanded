// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Plugin DLLs: every `*.dll` in `mods\worldsmith\plugins\` is loaded after core init and gets a
//! versioned C ABI table (`abi::Api`) through its `worldsmith_plugin_init`. Plugins register
//! per-frame script-thread ticks, an overlay picture, a key handler, chat and devcmd verbs, and
//! call natives, teleport, settings and the rest through the table. Every call into a plugin is
//! guarded against panics and counted; unload (core unload or hot swap) calls each plugin's
//! `unloading`, closes the gate, waits for calls in flight, calls each plugin's shutdown, then frees the DLLs before the hooks go.
//!
//! The `abi` module is the contract: plugins copy it (see the altify-map and altify-lua repos).

use crate::locate::Game;
use crate::log;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod abi {
    use std::ffi::{c_char, c_void};

    /// Major changes break plugins; minor ones only add fields at the end of `Api`.
    pub const ABI_MAJOR: u32 = 1;
    pub const ABI_MINOR: u32 = 9;
    pub const ABI_VERSION: u32 = ABI_MAJOR << 16 | ABI_MINOR;
    pub const INIT_SYMBOL: &str = "worldsmith_plugin_init";

    /// UTF-8 text, not NUL terminated. Valid only for the duration of the call it is passed to.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Str {
        pub ptr: *const u8,
        pub len: usize,
    }

    impl Str {
        pub fn new(s: &str) -> Self {
            Str { ptr: s.as_ptr(), len: s.len() }
        }
        /// # Safety
        /// `ptr` must point at `len` readable bytes (or be null).
        pub unsafe fn to_string_lossy(&self) -> String {
            if self.ptr.is_null() || self.len == 0 {
                return String::new();
            }
            String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(self.ptr, self.len) }).into_owned()
        }
    }

    /// Receives text the host gives back (setting values, paths, replies).
    pub type Sink = unsafe extern "C" fn(ctx: *mut c_void, text: Str);
    /// Per frame on the game script thread: natives may be called synchronously in here.
    pub type TickFn = unsafe extern "C" fn(user: *mut c_void);
    /// Overlay window thread. Draw into `frame` (GDI on `hdc` or straight into `bits`,
    /// premultiplied BGRA, top-down). Return 1 if a picture was drawn, 0 to show nothing.
    pub type DrawFn = unsafe extern "C" fn(user: *mut c_void, frame: *mut Frame) -> i32;
    /// Low-level keyboard hook thread: be quick. Return 1 to capture the key (the game and the
    /// menu do not see it), 0 to pass it on.
    pub type KeyFn = unsafe extern "C" fn(user: *mut c_void, vk: u32, down: i32, alt: i32) -> i32;
    /// A chat or devcmd verb on the worker thread. `line` is the whole line (verb first, no
    /// slash). Write the reply to `sink`. Return 1 if handled, 0 to let the host try others.
    pub type VerbFn = unsafe extern "C" fn(user: *mut c_void, line: Str, sink: Sink, sink_ctx: *mut c_void) -> i32;
    /// An async native finished (script thread). `ret` is 4 return slots, null when it failed.
    pub type NativeDone = unsafe extern "C" fn(user: *mut c_void, ok: i32, ret: *const u64);
    /// An async teleport or command line finished (worker thread).
    pub type ReplyFn = unsafe extern "C" fn(user: *mut c_void, text: Str);
    pub type ShutdownFn = unsafe extern "C" fn();

    pub const VERB_CHAT: u32 = 1;
    pub const VERB_DEVCMD: u32 = 2;
    pub const LINE_CHAT: u32 = 0;
    pub const LINE_DEVCMD: u32 = 1;

    /// `ui_state` bits.
    pub const UI_MENU_OPEN: u32 = 1;
    pub const UI_CHAT_TYPING: u32 = 2;
    pub const UI_CHAT_VISIBLE: u32 = 4;
    /// Another plugin's (or a host) full-screen overlay is showing.
    pub const UI_OTHER_OVERLAY: u32 = 8;
    pub const UI_GAME_FOCUSED: u32 = 16;

    pub const OK: i32 = 1;
    pub const ERR_NO_NATIVE: i32 = 0;
    pub const ERR_WRONG_THREAD: i32 = -1;
    pub const ERR_BAD_ARGS: i32 = -2;
    pub const ERR_NOT_READY: i32 = -3;

    #[repr(C)]
    pub struct Frame {
        /// A memory DC with a 32-bit top-down DIB of `width` x `height` selected.
        pub hdc: *mut c_void,
        pub bits: *mut u32,
        pub width: i32,
        pub height: i32,
        /// The game window's client size (the frame covers all of it).
        pub client_w: i32,
        pub client_h: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Player {
        /// The player ped's game pointer (0 if none).
        pub ped: u64,
        /// The vehicle the player is in, 0 on foot.
        pub vehicle: u64,
        pub pos: [f32; 3],
    }

    #[repr(C)]
    pub struct PluginInfo {
        /// The ABI_VERSION the plugin was built against.
        pub abi_version: u32,
        /// size_of::<PluginInfo>() of the plugin's build.
        pub size: u32,
        /// NUL-terminated UTF-8, static for the plugin's life.
        pub name: *const c_char,
        pub version: *const c_char,
        pub description: *const c_char,
        /// Called once at unload, after the host stopped calling the plugin's callbacks. Join any
        /// thread the plugin started: its code is unmapped right after.
        pub shutdown: Option<ShutdownFn>,
        /// Called once at unload before `shutdown`, while every callback (the script-thread tick
        /// too) still runs: give the game back what the plugin holds (cameras, frozen entities).
        pub unloading: Option<ShutdownFn>,
    }

    /// The host's table. Every function takes the plugin's own `handle` first.
    #[repr(C)]
    pub struct Api {
        pub abi_version: u32,
        pub size: u32,
        pub handle: *mut c_void,
        /// NUL-terminated worldsmith core version.
        pub host_version: *const c_char,

        pub log: unsafe extern "C" fn(h: *mut c_void, text: Str),
        /// Script thread only (inside a TickFn or NativeDone). `out` gets 4 slots.
        pub native: unsafe extern "C" fn(h: *mut c_void, id: u64, args: *const u64, argc: u32, out: *mut u64) -> i32,
        /// Any thread: runs on the next script frame, then calls `done` there.
        pub native_async: unsafe extern "C" fn(h: *mut c_void, id: u64, args: *const u64, argc: u32, done: Option<NativeDone>, user: *mut c_void) -> i32,
        pub on_script_thread: unsafe extern "C" fn() -> i32,
        pub on_tick: unsafe extern "C" fn(h: *mut c_void, f: TickFn, user: *mut c_void) -> i32,
        pub on_overlay: unsafe extern "C" fn(h: *mut c_void, f: DrawFn, user: *mut c_void) -> i32,
        /// Show (1) or hide (0) this plugin's overlay. While shown it takes the screen like the map.
        pub overlay_visible: unsafe extern "C" fn(h: *mut c_void, on: i32),
        /// The picture changed: the DrawFn is called again on the next overlay tick.
        pub request_redraw: unsafe extern "C" fn(h: *mut c_void),
        pub on_key: unsafe extern "C" fn(h: *mut c_void, f: KeyFn, user: *mut c_void) -> i32,
        /// `flags`: VERB_CHAT | VERB_DEVCMD.
        pub add_verb: unsafe extern "C" fn(h: *mut c_void, verb: Str, flags: u32, help: Str, f: VerbFn, user: *mut c_void) -> i32,
        /// 1 and the value to `sink` if the key is set.
        pub setting_get: unsafe extern "C" fn(h: *mut c_void, key: Str, sink: Sink, ctx: *mut c_void) -> i32,
        pub setting_set: unsafe extern "C" fn(h: *mut c_void, key: Str, value: Str) -> i32,
        /// The mod's data folder (mods\worldsmith), no trailing slash.
        pub data_dir: unsafe extern "C" fn(h: *mut c_void, sink: Sink, ctx: *mut c_void),
        /// Memory reads, any thread.
        pub player: unsafe extern "C" fn(h: *mut c_void, out: *mut Player) -> i32,
        /// Not on the script thread: blocks until done, reply to `sink`.
        pub teleport: unsafe extern "C" fn(h: *mut c_void, x: f32, y: f32, z: f32, in_vehicle: i32, sink: Option<Sink>, ctx: *mut c_void) -> i32,
        /// Any thread: queued to the worker, `done` called there.
        pub teleport_async: unsafe extern "C" fn(h: *mut c_void, x: f32, y: f32, z: f32, in_vehicle: i32, done: Option<ReplyFn>, user: *mut c_void) -> i32,
        /// Not on the script thread: runs a chat (LINE_CHAT) or devcmd (LINE_DEVCMD) line.
        pub run_line: unsafe extern "C" fn(h: *mut c_void, kind: u32, line: Str, sink: Option<Sink>, ctx: *mut c_void) -> i32,
        pub run_line_async: unsafe extern "C" fn(h: *mut c_void, kind: u32, line: Str, done: Option<ReplyFn>, user: *mut c_void) -> i32,
        /// The menu language's text for an English menu string (the string itself if none).
        pub translate: unsafe extern "C" fn(h: *mut c_void, text: Str, sink: Sink, ctx: *mut c_void),
        /// A line in the chat box.
        pub say: unsafe extern "C" fn(h: *mut c_void, text: Str),
        pub ui_state: unsafe extern "C" fn(h: *mut c_void) -> u32,
        /// Claim a virtual key as this plugin's open key (0 releases). 0 if another owner has it.
        pub claim_key: unsafe extern "C" fn(h: *mut c_void, vk: u32) -> i32,
        /// 1 if the menu or another plugin owns `vk`.
        pub key_taken: unsafe extern "C" fn(h: *mut c_void, vk: u32) -> i32,
        /// The menu's UI font face for the current language.
        pub font: unsafe extern "C" fn(h: *mut c_void, sink: Sink, ctx: *mut c_void),
        /// Not on the script thread: the ground height under x, y probing down from `from_z`.
        pub ground_z: unsafe extern "C" fn(h: *mut c_void, x: f32, y: f32, from_z: f32, out: *mut f32) -> i32,

        // ---- 1.1 ----
        /// Not on the script thread: a person from `model` (a ped-models.tsv name or a hex model
        /// key) at x, y, z facing `heading` degrees. Kept by the mod, invincible, standing still
        /// and deaf to events: the plugin moves it. Its handle goes to `out` (2 slots).
        pub spawn_ped: unsafe extern "C" fn(h: *mut c_void, model: Str, x: f32, y: f32, z: f32, heading: f32, out: *mut u64) -> i32,
        /// Not on the script thread: a vehicle from a 64-bit model key at x, y, z facing `heading`,
        /// no driver. Its handle goes to `out` (2 slots).
        pub spawn_vehicle: unsafe extern "C" fn(h: *mut c_void, model: u64, x: f32, y: f32, z: f32, heading: f32, out: *mut u64) -> i32,
        /// Not on the script thread: deletes a ped or vehicle this plugin spawned.
        pub delete_entity: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64) -> i32,
        /// Script thread: puts an entity this plugin spawned at `pos` (3 floats) facing `heading` degrees, moving at
        /// `vel` (3 floats, m/s; null leaves the velocity alone).
        pub place_entity: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, pos: *const f32, heading: f32, vel: *const f32) -> i32,
        /// Not on the script thread: plays a named action (the `act` list) on a ped this plugin
        /// spawned; an empty name stops what it plays. The reply goes to `sink`.
        pub ped_action: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, name: Str, sink: Option<Sink>, ctx: *mut c_void) -> i32,
        /// Script thread: up to `max` peds (`kind` NEARBY_PEDS, the player left out) or vehicles
        /// (NEARBY_VEHICLES) within `r` m of x, y, z, into `out`. Returns how many, or an error.
        pub nearby: unsafe extern "C" fn(h: *mut c_void, kind: u32, x: f32, y: f32, z: f32, r: f32, out: *mut Nearby, max: u32) -> i32,

        // ---- 1.2 ----
        /// How this plugin's overlay shows: OVERLAY_HIDDEN, OVERLAY_FULL (takes the screen, as
        /// `overlay_visible(1)`), or OVERLAY_HUD: drawn over the game and the menu's own corner
        /// pictures without taking the screen. A HUD frame starts transparent; draw only what you
        /// show and return 0 when there is nothing. HUDs of every plugin are layered together;
        /// they are not drawn while the menu or a full overlay is up.
        pub overlay_layer: unsafe extern "C" fn(h: *mut c_void, mode: u32),

        // ---- 1.3 ----
        /// Any thread: a ped this plugin spawned walks (`blend` about 1), runs (2) or sprints
        /// (3) straight to `pos` (3 floats) and ends facing `heading`; `blend` 0 stands and turns
        /// to `heading`. The game moves it (its own animation, gravity, collision). Queued: the
        /// latest order per ped is applied on the thread that owns the ped within a frame or two.
        pub ped_move: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, pos: *const f32, blend: f32, heading: f32) -> i32,

        // ---- 1.4 ----
        /// Not on the script thread: the paint (the game's paint hash, 0 if unknown) of a vehicle
        /// within 300 m of the player.
        pub vehicle_paint: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64) -> u32,
        /// Not on the script thread: resprays a vehicle this plugin spawned with that paint hash.
        pub set_vehicle_paint: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, paint: u32) -> i32,
        /// Any thread: seats a ped this plugin spawned in a vehicle it spawned (`seat` -1 the
        /// driver, 0.. passengers). Queued to the ped's own thread, like `ped_move`.
        pub ped_seat: unsafe extern "C" fn(h: *mut c_void, p0: u64, p1: u64, v0: u64, v1: u64, seat: i32) -> i32,

        // ---- 1.5 ----
        /// Not on the script thread: dresses a ped this plugin spawned in an outfit (the game's
        /// outfit hash, as GET_EQUIPPED_OUTFIT_FOR_PED gives it).
        pub ped_outfit: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, outfit: u32) -> i32,

        // ---- 1.6 ----
        /// Not on the script thread: the player's look to `sink`, as `S=<sizes>;K=<kits>`: the
        /// body and face slider code (bodyscale) and the worn kits `kit:variant,...` (hex), body
        /// parts left out (so clothes taken off are simply missing).
        pub player_look: unsafe extern "C" fn(h: *mut c_void, sink: Sink, ctx: *mut c_void) -> i32,
        /// Not on the script thread: gives a ped this plugin spawned a look in that form. `S=`
        /// sets its own body and face sizes (other peds of the model keep theirs), `S=` empty takes
        /// them away; `K=` undresses it and puts those kits on. A part left out is left alone.
        pub ped_look: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, look: Str) -> i32,

        // ---- 1.7 ----
        /// Any thread: a ped this plugin spawned holds that weapon (the game's weapon hash, 0
        /// unarmed), armed like the trainer's bodyguards: the guards' loadout the first time, the
        /// weapon itself given when the ped lacks it, then drawn into its hand.
        pub ped_weapon: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, weapon: u32) -> i32,

        // ---- 1.8 ----
        /// Any thread: a ped this plugin spawned aims its weapon at `at` (x, y, z), and fires at
        /// it while `fire` is 1; `at` null stops aiming. It keeps aiming while `ped_move` walks it.
        pub ped_aim: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, at: *const f32, fire: i32) -> i32,
        /// Any thread: a ped this plugin spawned gets out of its vehicle (the game's leave task,
        /// door and all). `ped_seat` walks a ped that is near the car in through the door too.
        pub ped_leave: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64) -> i32,

        // ---- 1.9 ----
        /// Any thread: a ped this plugin spawned that is aiming (`ped_aim`) fires one shot at `at`
        /// (x, y, z): the game's own shot, with the animation, the flash and the sound. Its
        /// bullets do no damage (the plugin decides who was hit). Queued to the ped's own thread;
        /// a few shots may wait per ped; when that many wait the call answers 0 and the shot is
        /// not taken (ask again a little later). A shot waits until the ped's aiming task has
        /// run for a quarter of a second, and is dropped after 1.5 s without one.
        pub ped_shoot: unsafe extern "C" fn(h: *mut c_void, e0: u64, e1: u64, at: *const f32) -> i32,
    }

    pub const OVERLAY_HIDDEN: u32 = 0;
    pub const OVERLAY_FULL: u32 = 1;
    pub const OVERLAY_HUD: u32 = 2;

    pub const NEARBY_PEDS: u32 = 0;
    pub const NEARBY_VEHICLES: u32 = 1;

    /// One entity from `nearby`.
    #[repr(C)]
    #[derive(Clone, Copy, Default, Debug, PartialEq)]
    pub struct Nearby {
        /// Its script handle (2 slots), for natives.
        pub handle: [u64; 2],
        /// The 64-bit model key.
        pub model: u64,
        pub pos: [f32; 3],
        pub dist: f32,
    }

    /// Accepts a plugin built against `v`: same major, minor not newer than this host's.
    pub fn compatible(v: u32) -> bool {
        v >> 16 == ABI_MAJOR && (v & 0xffff) <= ABI_MINOR
    }
}

use abi::*;

// ---------------------------------------------------------------------------------------------
// state

struct Callback<F> {
    plugin: usize,
    f: F,
    user: usize,
}

#[derive(Default)]
struct Overlay {
    f: Option<(DrawFn, usize)>,
    visible: bool,
    /// A HUD layer (OVERLAY_HUD), not a full-screen overlay.
    hud: bool,
    dirty: bool,
    cache: Option<(i32, i32, Arc<Vec<u32>>)>,
}

struct Plugin {
    file: String,
    name: String,
    version: String,
    description: &'static str,
    module: usize,
    shutdown: Option<ShutdownFn>,
    unloading: Option<ShutdownFn>,
    api: Box<Api>,
    overlay: Overlay,
    key: u32,
    settings: Vec<(String, String)>,
    /// Failed or timed out at load: registrations from it are refused.
    dead: bool,
}

// the raw pointers in Api are the host's own statics and handles
unsafe impl Send for Plugin {}

/// Shown in the Plugins menu: loaded ones and files that were refused (with why).
struct Listed {
    label: String,
    help: &'static str,
}

static PLUGINS: Mutex<Vec<Plugin>> = Mutex::new(Vec::new());
static LISTED: Mutex<Vec<Listed>> = Mutex::new(Vec::new());
static TICKS: Mutex<Vec<Callback<TickFn>>> = Mutex::new(Vec::new());
static KEYS: Mutex<Vec<Callback<KeyFn>>> = Mutex::new(Vec::new());
static VERBS: Mutex<Vec<(String, u32, String, Callback<VerbFn>)>> = Mutex::new(Vec::new());
type NativeJob = (u64, Vec<u64>, Option<NativeDone>, usize);
static NATIVE_Q: Mutex<Vec<NativeJob>> = Mutex::new(Vec::new());
type WorkJob = Box<dyn FnOnce(&Game) + Send>;
static WORK_Q: Mutex<Vec<WorkJob>> = Mutex::new(Vec::new());
static GAME: Mutex<Option<Game>> = Mutex::new(None);
/// Peds and vehicles made through `spawn_ped` / `spawn_vehicle`: (plugin index, handle, is a
/// vehicle). Only these may be moved, deleted or acted on.
static PEDS: Mutex<Vec<(usize, [u64; 2], bool)>> = Mutex::new(Vec::new());
const MAX_PLUGIN_PEDS: usize = 64;
/// The latest move order per plugin ped: (handle, pos, blend, heading); applied in batches on the
/// thread that owns the peds (their tasks are refused from any other script thread).
type PedMove = ([u64; 2], [f32; 3], f32, f32);
static PED_MOVES: Mutex<Vec<PedMove>> = Mutex::new(Vec::new());
static PED_MOVES_BUSY: AtomicBool = AtomicBool::new(false);
/// Weapon orders: (ped, weapon hash); and the peds already given the collections.
static PED_WEAPONS: Mutex<Vec<([u64; 2], u32)>> = Mutex::new(Vec::new());
static ARMED: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// Seat orders: (ped, vehicle, seat).
static PED_SEATS: Mutex<Vec<([u64; 2], [u64; 2], i32)>> = Mutex::new(Vec::new());
/// Arming runs on a thread of its own (the give task blocks a while).
static ARMS_BUSY: AtomicBool = AtomicBool::new(false);
/// Who aims where: (ped, point, firing), kept while aiming; and the changes not yet applied.
static AIMS: Mutex<Vec<([u64; 2], [f32; 3], bool)>> = Mutex::new(Vec::new());
static PED_AIM_Q: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// Leave orders.
static PED_LEAVES: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// Peds whose last move order was a walk (not a stand): an aim change on its own must not stop them.
static WALKING: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// Shots waiting: (ped, point, when it was asked for); and the peds whose bullets were already
/// made harmless.
type Shot = ([u64; 2], [f32; 3], std::time::Instant);
static PED_SHOTS: Mutex<Vec<Shot>> = Mutex::new(Vec::new());
static HARMLESS: Mutex<Vec<[u64; 2]>> = Mutex::new(Vec::new());
/// Shots that may wait per ped.
const MAX_SHOTS_WAITING: usize = 4;
/// When each aiming ped's aiming task was last given (a new aim, or a move order while it aims).
static AIM_TASKED: Mutex<Vec<([u64; 2], std::time::Instant)>> = Mutex::new(Vec::new());
/// A ped fires only once its aiming task has run this long: the shot command makes no task of
/// its own, it tells the running aiming task to fire, and a task given this frame is not aiming
/// yet (the game's aiming walk starts every new order with a pause).
const SHOT_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);
/// A shot that has waited this long is dropped (its ped stopped aiming, or never did).
const SHOT_KEEP: std::time::Duration = std::time::Duration::from_millis(1500);
/// Shots since load, for `plugaim`: taken from plugins, refused (the ped's queue was full), told
/// to the game, batches in which a shot waited for the aim, dropped (too old or the ped not aiming).
static SHOT_STATS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];

/// Which waiting shots go to the game in this batch. `aim_age`: how long the ped's aiming task
/// has been running (None: it is not aiming). Out: the shots to fire now (one per ped, oldest
/// first), the shots left waiting, how many of those wait for the aim, how many were dropped.
///
/// Every waiting shot used to go out with the batch it was in, right after that batch's move and
/// aim orders: a ped whose aiming task had just been given again (at every aim change, so at the
/// start of every burst, and on every move order of an aiming ped) was told to fire in the same
/// script frame, before the new task aimed, and that shot was never seen.
fn shots_for_batch(q: Vec<Shot>, now: std::time::Instant, aim_age: impl Fn([u64; 2]) -> Option<std::time::Duration>) -> (Vec<Shot>, Vec<Shot>, usize, usize) {
    let (mut fire, mut keep): (Vec<Shot>, Vec<Shot>) = (Vec::new(), Vec::new());
    let (mut held, mut dropped) = (0, 0);
    let mut waits: Vec<[u64; 2]> = Vec::new();
    for s in q {
        if now.saturating_duration_since(s.2) > SHOT_KEEP {
            dropped += 1;
            continue;
        }
        let ready = aim_age(s.0).is_some_and(|a| a >= SHOT_SETTLE);
        if ready && !fire.iter().any(|f| f.0 == s.0) {
            fire.push(s);
            continue;
        }
        if !ready && !waits.contains(&s.0) {
            waits.push(s.0);
            held += 1;
        }
        keep.push(s);
    }
    (fire, keep, held, dropped)
}

/// The peds whose aiming task this batch gives (again): the aiming peds with a move order, and
/// the peds whose aim changed and that are not walking (a walking ped's aim rides on its next
/// move order).
fn aim_tasked_by(moves: &[PedMove], aim_q: &[[u64; 2]], aims: &[([u64; 2], [f32; 3], bool)], walking: &[[u64; 2]]) -> Vec<[u64; 2]> {
    let aiming = |e: &[u64; 2]| aims.iter().any(|a| a.0 == *e);
    let mut v: Vec<[u64; 2]> = moves.iter().map(|m| m.0).filter(aiming).collect();
    for e in aim_q {
        if aiming(e) && !walking.contains(e) && !v.contains(e) {
            v.push(*e);
        }
    }
    v
}
/// Within this (m) of the car a ped walks to the door and gets in; farther it is put in.
const ENTER_RANGE: f32 = 12.0;

/// Plugin peds that got sizes of their own: (handle, address), let go when the ped is deleted.
static SIZED: Mutex<Vec<([u64; 2], u64)>> = Mutex::new(Vec::new());
/// Plugin peds whose look was set: (handle, address), so a delete can drop the records bodyscale
/// keeps by address (the address is not known any more once the ped is gone).
static LOOKED: Mutex<Vec<([u64; 2], u64)>> = Mutex::new(Vec::new());
const MAX_LOOK: usize = 2048;
const MAX_KITS: usize = 96;

/// A look string's parts: the size code (Some("") to clear) and the kits.
fn parse_look(look: &str) -> Result<(Option<String>, Option<Vec<(u32, u32)>>), ()> {
    if look.len() > MAX_LOOK {
        return Err(());
    }
    let (mut sizes, mut kits) = (None, None);
    for part in look.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some(("S", v)) => {
                if !v.chars().all(|c| c.is_ascii_hexdigit() || c == '/') || v.len() > 64 {
                    return Err(());
                }
                sizes = Some(v.to_string());
            }
            Some(("K", v)) => {
                let k: Vec<(u32, u32)> = v
                    .split(',')
                    .filter(|x| !x.is_empty())
                    .map(|x| {
                        let (a, b) = x.split_once(':').ok_or(())?;
                        Ok((u32::from_str_radix(a, 16).map_err(|_| ())?, u32::from_str_radix(b, 16).map_err(|_| ())?))
                    })
                    .collect::<Result<_, ()>>()?;
                if k.len() > MAX_KITS {
                    return Err(());
                }
                kits = Some(k);
            }
            _ => return Err(()),
        }
    }
    Ok((sizes, kits))
}

/// Vehicles from the trainer's spawn: (handle, address), for its delete by address.
static VEH_ADDR: Mutex<Vec<([u64; 2], u64)>> = Mutex::new(Vec::new());

/// Gate for calls into plugin code: closed at unload, then the calls in flight drain.
static OPEN: AtomicBool = AtomicBool::new(false);
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
/// Bumped at each load so a handle from an earlier load is refused.
static EPOCH: AtomicU64 = AtomicU64::new(0);
const UNLOAD_WAIT: Duration = Duration::from_secs(5);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Runs `f` (a call into plugin code) if the gate is open, counted and panic-guarded.
fn enter<R: Default>(what: &'static str, f: impl FnOnce() -> R) -> R {
    if !OPEN.load(Ordering::SeqCst) {
        return R::default();
    }
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    let r = if OPEN.load(Ordering::SeqCst) { crate::guard(what, f) } else { R::default() };
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    r
}

/// handle = epoch << 16 | index + 1.
fn handle_of(i: usize) -> *mut c_void {
    ((EPOCH.load(Ordering::SeqCst) << 16) | (i as u64 + 1)) as usize as *mut c_void
}

fn index_of(h: *mut c_void) -> Option<usize> {
    let h = h as usize as u64;
    (h >> 16 == EPOCH.load(Ordering::SeqCst) && h & 0xffff != 0).then(|| (h & 0xffff) as usize - 1)
}

fn game() -> Option<Game> {
    *lock(&GAME)
}

unsafe fn s(t: Str) -> String {
    unsafe { t.to_string_lossy() }
}

fn give(sink: Sink, ctx: *mut c_void, text: &str) {
    unsafe { sink(ctx, Str::new(text)) }
}

pub fn plugins_dir() -> Option<PathBuf> {
    crate::log::beside("plugins")
}

fn data_dir_path() -> Option<PathBuf> {
    crate::log::beside("x").and_then(|p| p.parent().map(PathBuf::from))
}

// ---------------------------------------------------------------------------------------------
// the API functions

unsafe extern "C" fn api_log(h: *mut c_void, text: Str) {
    let name = index_of(h).and_then(|i| lock(&PLUGINS).get(i).map(|p| p.name.clone())).unwrap_or_else(|| "?".into());
    log!("plugin {name}: {}", unsafe { s(text) });
}

unsafe extern "C" fn api_native(_h: *mut c_void, id: u64, args: *const u64, argc: u32, out: *mut u64) -> i32 {
    if !crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    if argc > 32 || (argc > 0 && args.is_null()) {
        return ERR_BAD_ARGS;
    }
    let a = if argc == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(args, argc as usize) } };
    match crate::scriptthread::native(id, a) {
        Some(r) => {
            if !out.is_null() {
                unsafe { std::ptr::copy_nonoverlapping(r.as_ptr(), out, 4) };
            }
            OK
        }
        None => ERR_NO_NATIVE,
    }
}

unsafe extern "C" fn api_native_async(h: *mut c_void, id: u64, args: *const u64, argc: u32, done: Option<NativeDone>, user: *mut c_void) -> i32 {
    if index_of(h).is_none() || argc > 32 || (argc > 0 && args.is_null()) {
        return ERR_BAD_ARGS;
    }
    if !crate::scriptthread::is_open() {
        return ERR_NOT_READY;
    }
    let a = if argc == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(args, argc as usize) }.to_vec() };
    lock(&NATIVE_Q).push((id, a, done, user as usize));
    OK
}

unsafe extern "C" fn api_on_script_thread() -> i32 {
    i32::from(crate::scriptthread::on_script_thread())
}

unsafe extern "C" fn api_on_tick(h: *mut c_void, f: TickFn, user: *mut c_void) -> i32 {
    let Some(plugin) = live(h) else { return ERR_BAD_ARGS };
    lock(&TICKS).push(Callback { plugin, f, user: user as usize });
    OK
}

unsafe extern "C" fn api_on_overlay(h: *mut c_void, f: DrawFn, user: *mut c_void) -> i32 {
    let Some(i) = live(h) else { return ERR_BAD_ARGS };
    match lock(&PLUGINS).get_mut(i) {
        Some(p) => {
            p.overlay.f = Some((f, user as usize));
            OK
        }
        None => ERR_BAD_ARGS,
    }
}

unsafe extern "C" fn api_overlay_visible(h: *mut c_void, on: i32) {
    if let Some(i) = index_of(h)
        && let Some(p) = lock(&PLUGINS).get_mut(i)
    {
        p.overlay.visible = on != 0;
        p.overlay.hud = false;
        p.overlay.dirty = true;
        if !p.overlay.visible {
            p.overlay.cache = None;
        }
    }
    crate::menu::poke();
}

unsafe extern "C" fn api_overlay_layer(h: *mut c_void, mode: u32) {
    if let Some(i) = index_of(h)
        && let Some(p) = lock(&PLUGINS).get_mut(i)
    {
        p.overlay.visible = matches!(mode, OVERLAY_FULL | OVERLAY_HUD);
        p.overlay.hud = mode == OVERLAY_HUD;
        p.overlay.dirty = true;
        if !p.overlay.visible {
            p.overlay.cache = None;
        }
    }
    crate::menu::poke();
}

unsafe extern "C" fn api_request_redraw(h: *mut c_void) {
    if let Some(i) = index_of(h)
        && let Some(p) = lock(&PLUGINS).get_mut(i)
    {
        p.overlay.dirty = true;
    }
    crate::menu::poke();
}

unsafe extern "C" fn api_on_key(h: *mut c_void, f: KeyFn, user: *mut c_void) -> i32 {
    let Some(plugin) = live(h) else { return ERR_BAD_ARGS };
    lock(&KEYS).push(Callback { plugin, f, user: user as usize });
    OK
}

unsafe extern "C" fn api_add_verb(h: *mut c_void, verb: Str, flags: u32, help: Str, f: VerbFn, user: *mut c_void) -> i32 {
    let Some(plugin) = live(h) else { return ERR_BAD_ARGS };
    let verb = unsafe { s(verb) }.trim().trim_start_matches('/').to_ascii_lowercase();
    if verb.is_empty() || verb.contains(char::is_whitespace) || flags & (VERB_CHAT | VERB_DEVCMD) == 0 {
        return ERR_BAD_ARGS;
    }
    let mut v = lock(&VERBS);
    if v.iter().any(|(w, fl, _, _)| *w == verb && fl & flags != 0) {
        return ERR_BAD_ARGS;
    }
    v.push((verb, flags, unsafe { s(help) }, Callback { plugin, f, user: user as usize }));
    OK
}

fn settings_path(file: &str) -> Option<PathBuf> {
    plugins_dir().map(|d| d.join(format!("{file}.settings.txt")))
}

fn parse_settings(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.to_string())).filter(|(k, _)| !k.is_empty()).collect()
}

fn settings_text(kv: &[(String, String)]) -> String {
    kv.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
}

unsafe extern "C" fn api_setting_get(h: *mut c_void, key: Str, sink: Sink, ctx: *mut c_void) -> i32 {
    let key = unsafe { s(key) };
    let v = index_of(h).and_then(|i| lock(&PLUGINS).get(i).and_then(|p| p.settings.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())));
    match v {
        Some(v) => {
            give(sink, ctx, &v);
            OK
        }
        None => 0,
    }
}

unsafe extern "C" fn api_setting_set(h: *mut c_void, key: Str, value: Str) -> i32 {
    let (key, value) = unsafe { (s(key), s(value)) };
    if key.trim().is_empty() || key.contains(['=', '\n', '\r']) || value.contains(['\n', '\r']) {
        return ERR_BAD_ARGS;
    }
    let Some(i) = index_of(h) else { return ERR_BAD_ARGS };
    let (file, text) = {
        let mut ps = lock(&PLUGINS);
        let Some(p) = ps.get_mut(i) else { return ERR_BAD_ARGS };
        match p.settings.iter_mut().find(|(k, _)| *k == key) {
            Some(e) if e.1 == value => return OK,
            Some(e) => e.1 = value,
            None => p.settings.push((key.trim().to_string(), value)),
        }
        (p.file.clone(), settings_text(&p.settings))
    };
    match settings_path(&file).map(|p| std::fs::write(p, text)) {
        Some(Ok(())) => OK,
        _ => {
            log!("plugin {file}: could not write its settings");
            0
        }
    }
}

unsafe extern "C" fn api_data_dir(_h: *mut c_void, sink: Sink, ctx: *mut c_void) {
    give(sink, ctx, &data_dir_path().map(|p| p.display().to_string()).unwrap_or_default());
}

fn player_now(g: &Game) -> Option<Player> {
    let ped = crate::game::player_ped(g).ok()?;
    let pos = crate::game::world_position(ped)?;
    // the vehicle lookup may wait on the script thread: never from there
    let vehicle = if crate::scriptthread::on_script_thread() { 0 } else { crate::vehx::my_vehicle(g).unwrap_or(0) };
    Some(Player { ped, vehicle, pos })
}

unsafe extern "C" fn api_player(_h: *mut c_void, out: *mut Player) -> i32 {
    let Some(g) = game() else { return ERR_NOT_READY };
    match player_now(&g) {
        Some(p) if !out.is_null() => {
            unsafe { *out = p };
            OK
        }
        _ => 0,
    }
}

fn teleport_now(g: &Game, p: [f32; 3], car: bool) -> String {
    let what = format!("{:.1}, {:.1}, {:.1}", p[0], p[1], p[2]);
    if car { crate::tpx::tpv(g, p, &what) } else { crate::teleports::to_point(g, p, &what) }
}

unsafe extern "C" fn api_teleport(_h: *mut c_void, x: f32, y: f32, z: f32, in_vehicle: i32, sink: Option<Sink>, ctx: *mut c_void) -> i32 {
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    if ![x, y, z].iter().all(|c| c.is_finite()) {
        return ERR_BAD_ARGS;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    let r = teleport_now(&g, [x, y, z], in_vehicle != 0);
    if let Some(sink) = sink {
        give(sink, ctx, &r);
    }
    OK
}

fn queue_reply(done: Option<ReplyFn>, user: usize, job: impl FnOnce(&Game) -> String + Send + 'static) {
    lock(&WORK_Q).push(Box::new(move |g| {
        let r = job(g);
        if let Some(done) = done {
            enter("plugin reply", || unsafe { done(user as *mut c_void, Str::new(&r)) });
        }
    }));
}

unsafe extern "C" fn api_teleport_async(h: *mut c_void, x: f32, y: f32, z: f32, in_vehicle: i32, done: Option<ReplyFn>, user: *mut c_void) -> i32 {
    if index_of(h).is_none() || ![x, y, z].iter().all(|c| c.is_finite()) {
        return ERR_BAD_ARGS;
    }
    queue_reply(done, user as usize, move |g| teleport_now(g, [x, y, z], in_vehicle != 0));
    OK
}

fn line_now(g: &Game, kind: u32, line: &str) -> String {
    if kind == LINE_DEVCMD { crate::chat::dev(g, line) } else { crate::chat::run_line(g, line) }
}

unsafe extern "C" fn api_run_line(_h: *mut c_void, kind: u32, line: Str, sink: Option<Sink>, ctx: *mut c_void) -> i32 {
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    let r = crate::guard("plugin run_line", || line_now(&g, kind, &unsafe { s(line) }));
    if let Some(sink) = sink {
        give(sink, ctx, &r);
    }
    OK
}

unsafe extern "C" fn api_run_line_async(h: *mut c_void, kind: u32, line: Str, done: Option<ReplyFn>, user: *mut c_void) -> i32 {
    if index_of(h).is_none() {
        return ERR_BAD_ARGS;
    }
    let line = unsafe { s(line) };
    queue_reply(done, user as usize, move |g| line_now(g, kind, &line));
    OK
}

unsafe extern "C" fn api_translate(_h: *mut c_void, text: Str, sink: Sink, ctx: *mut c_void) {
    let t = unsafe { s(text) };
    give(sink, ctx, crate::lang::lookup(&t).unwrap_or(&t));
}

unsafe extern "C" fn api_say(_h: *mut c_void, text: Str) {
    crate::chat::say(&unsafe { s(text) });
}

fn ui_state_for(me: Option<usize>) -> u32 {
    let mut b = 0;
    if crate::menu::is_open() {
        b |= UI_MENU_OPEN;
    }
    if crate::chat::typing() {
        b |= UI_CHAT_TYPING;
    }
    if crate::chat::visible() {
        b |= UI_CHAT_VISIBLE;
    }
    // a HUD layer leaves the screen to everyone else
    let other_plugin = lock(&PLUGINS).iter().enumerate().any(|(i, p)| Some(i) != me && p.overlay.visible && !p.overlay.hud);
    if other_plugin {
        b |= UI_OTHER_OVERLAY;
    }
    if crate::game_focused() {
        b |= UI_GAME_FOCUSED;
    }
    b
}

unsafe extern "C" fn api_ui_state(h: *mut c_void) -> u32 {
    ui_state_for(index_of(h))
}

fn taken_by_host(vk: u32) -> bool {
    let vk16 = vk as u16;
    [crate::menu::KEY_OPEN.load(Ordering::Relaxed), crate::menu::KEY_ACT.load(Ordering::Relaxed)].contains(&vk16)
}

fn taken_for(me: Option<usize>, vk: u32) -> bool {
    vk != 0 && (taken_by_host(vk) || lock(&PLUGINS).iter().enumerate().any(|(i, p)| Some(i) != me && p.key == vk))
}

unsafe extern "C" fn api_claim_key(h: *mut c_void, vk: u32) -> i32 {
    let Some(i) = live(h) else { return ERR_BAD_ARGS };
    if taken_for(Some(i), vk) {
        return 0;
    }
    if let Some(p) = lock(&PLUGINS).get_mut(i) {
        p.key = vk;
    }
    OK
}

unsafe extern "C" fn api_key_taken(h: *mut c_void, vk: u32) -> i32 {
    i32::from(taken_for(index_of(h), vk))
}

unsafe extern "C" fn api_font(_h: *mut c_void, sink: Sink, ctx: *mut c_void) {
    give(sink, ctx, crate::lang::font("Segoe UI"));
}

unsafe extern "C" fn api_ground_z(_h: *mut c_void, x: f32, y: f32, from_z: f32, out: *mut f32) -> i32 {
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    match crate::spawn::ground_z(&g, x, y, from_z) {
        Some(z) if !out.is_null() => {
            unsafe { *out = z };
            OK
        }
        _ => 0,
    }
}

fn owns_ped(plugin: usize, ped: [u64; 2]) -> bool {
    lock(&PEDS).iter().any(|&(p, e, _)| p == plugin && e == ped)
}

fn owned_kind(plugin: usize, ent: [u64; 2]) -> Option<bool> {
    lock(&PEDS).iter().find(|&&(p, e, _)| p == plugin && e == ent).map(|e| e.2)
}

fn spawned_count(plugin: usize) -> usize {
    lock(&PEDS).iter().filter(|e| e.0 == plugin).count()
}

/// A model key from a ped-models.tsv name or a hex key.
fn model_key(name: &str) -> Option<u64> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    crate::people::key_of(name).filter(|&k| k != 0)
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|c| c.is_finite())
}

unsafe extern "C" fn api_spawn_ped(h: *mut c_void, model: Str, x: f32, y: f32, z: f32, heading: f32, out: *mut u64) -> i32 {
    let Some(plugin) = live(h) else { return ERR_BAD_ARGS };
    if out.is_null() || !finite(&[x, y, z, heading]) {
        return ERR_BAD_ARGS;
    }
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(key) = model_key(&unsafe { s(model) }) else { return ERR_BAD_ARGS };
    if spawned_count(plugin) >= MAX_PLUGIN_PEDS {
        return 0;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    match crate::people::spawn_for_plugin(&g, key, [x, y, z], heading) {
        Ok(ped) => {
            lock(&PEDS).push((plugin, ped, false));
            unsafe { std::ptr::copy_nonoverlapping(ped.as_ptr(), out, 2) };
            OK
        }
        Err(e) => {
            log!("plugin spawn_ped: {e}");
            0
        }
    }
}

unsafe extern "C" fn api_spawn_vehicle(h: *mut c_void, model: u64, x: f32, y: f32, z: f32, heading: f32, out: *mut u64) -> i32 {
    let Some(plugin) = live(h) else { return ERR_BAD_ARGS };
    if out.is_null() || model == 0 || !finite(&[x, y, z, heading]) {
        return ERR_BAD_ARGS;
    }
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    if spawned_count(plugin) >= MAX_PLUGIN_PEDS {
        return 0;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    // the trainer's own car spawn first (what /car uses), the script spawn as the fallback
    let real = crate::spawn::model_by_hash(&g, model).and_then(|index| crate::spawn::spawn_vehicle_real(&g, index, [x, y, z], [0.0, 1.0])).and_then(|addr| {
        let base = g.base;
        let h = crate::scriptthread::call(move || crate::scriptthread::handle_of(base, addr)).filter(|h| h[0] != 0)?;
        lock(&VEH_ADDR).push((h, addr));
        Some(h)
    });
    match real.or_else(|| crate::scriptspawn::vehicle(&g, model, [x, y, z], heading)) {
        Some(v) if v[0] != 0 => {
            lock(&PEDS).push((plugin, v, true));
            unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), out, 2) };
            OK
        }
        _ => {
            log!("plugin spawn_vehicle: no vehicle from {model:016x}");
            0
        }
    }
}

/// Script thread: deletes a vehicle by handle (spawn.rs script_delete, from the handle).
fn delete_vehicle_now(h: [u64; 2]) -> bool {
    let n = crate::scriptthread::native;
    const SET_ENTITY_AS_MISSION_ENTITY: u64 = 0xF7D1_A791_23E6_3D77;
    const DELETE_VEHICLE: u64 = 0x73B5_8F07_1DF5_6F62;
    const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
    if !n(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0) {
        return true;
    }
    n(SET_ENTITY_AS_MISSION_ENTITY, &[h[0], h[1], 0, 1]);
    let mut cell = h;
    n(DELETE_VEHICLE, &[cell.as_mut_ptr() as u64]);
    !n(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0)
}

unsafe extern "C" fn api_ped_move(h: *mut c_void, e0: u64, e1: u64, pos: *const f32, blend: f32, heading: f32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if pos.is_null() || owned_kind(plugin, [e0, e1]) != Some(false) {
        return ERR_BAD_ARGS;
    }
    let p = unsafe { *(pos as *const [f32; 3]) };
    if !finite(&p) || !blend.is_finite() || !heading.is_finite() || !(0.0..=3.0).contains(&blend) {
        return ERR_BAD_ARGS;
    }
    queue_move(([e0, e1], p, blend, heading));
    OK
}

/// The latest order per ped replaces an older one still waiting.
fn queue_move(m: PedMove) {
    let mut q = lock(&PED_MOVES);
    q.retain(|o| o.0 != m.0);
    q.push(m);
}

/// Worker tick: the waiting move orders, on the ped thread, from a thread of their own so a slow
/// ped thread never holds the worker.
fn run_ped_arms() {
    if lock(&PED_WEAPONS).is_empty() || ARMS_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let weapons = std::mem::take(&mut *lock(&PED_WEAPONS));
    let spawned = std::thread::Builder::new().name("plugin ped arms".into()).spawn(move || {
        if let Some(g) = game() {
            for (ped, w) in weapons {
                let first = {
                    let mut a = lock(&ARMED);
                    let new = w != 0 && !a.contains(&ped);
                    if new {
                        a.push(ped);
                    }
                    new
                };
                let r = crate::people::arm_plugin_ped(&g, ped, w, first);
                log!("plugin ped weapon {ped:x?}: {r}");
            }
        }
        ARMS_BUSY.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        ARMS_BUSY.store(false, Ordering::SeqCst);
    }
}

/// The tail of the aiming walk task after (ped, go to, aim at): pace, fire, then these. Tunable
/// with the `plugaim` devcmd for tests.
static AIM_TAIL: Mutex<[u64; 5]> = Mutex::new([0x3f00_0000, 0x4000_0000, 1, 0, 1]);
const TASK_GO_TO_COORD_WHILE_AIMING_AT_COORD: u64 = 0xC7A4_753F_EECE_A54C;
const CLEAR_PED_TASKS: u64 = 0xE950_0D32_1E10_C3ED;

/// Ped thread: walk toward `to` while aiming at `at`; pace 0 stands and aims. Standing, the
/// go-to target is put 4 m toward the aim with pace 0: a target on the spot drops the aim at
/// once, while pace 0 keeps the ped in place with its weapon up (tested live).
fn aim_walk(e: [u64; 2], to: [f32; 3], blend: f32, at: [f32; 3], fire: bool) {
    let to = if blend > 0.0 {
        to
    } else {
        let (dx, dy) = (at[0] - to[0], at[1] - to[1]);
        let l = dx.hypot(dy).max(0.01);
        [to[0] + dx / l * 4.0, to[1] + dy / l * 4.0, to[2]]
    };
    let (v, a) = (crate::scriptthread::v3(to), crate::scriptthread::v3(at));
    let t = *lock(&AIM_TAIL);
    let mut c = vec![e[0], e[1], v[0], v[1], a[0], a[1], u64::from(blend.to_bits()), u64::from(fire)];
    c.extend_from_slice(&t);
    crate::scriptthread::native(TASK_GO_TO_COORD_WHILE_AIMING_AT_COORD, &c);
}

/// devcmd `plugaim [radius slow navmesh flags instant]`: shows or sets the aiming task's tail.
pub fn aim_cmd(w: &[&str]) -> String {
    let mut t = lock(&AIM_TAIL);
    for (i, x) in w.iter().take(5).enumerate() {
        t[i] = if i < 2 { u64::from(x.parse::<f32>().unwrap_or(0.0).to_bits()) } else { x.parse::<i64>().unwrap_or(0) as u64 };
    }
    let n = |k: usize| SHOT_STATS[k].load(Ordering::Relaxed);
    format!(
        "aim tail {:x?}; aiming {:?}; shots taken {} refused {} told to the game {} waited for the aim {} dropped {} waiting {}",
        *t,
        lock(&AIMS).iter().map(|a| (a.0, a.2)).collect::<Vec<_>>(),
        n(0),
        n(1),
        n(2),
        n(3),
        n(4),
        lock(&PED_SHOTS).len()
    )
}

/// devcmd `pnat <hash> [args]`: a native on every plugin ped, on the ped thread, the ped's handle
/// first. Args: f1.5, i3, hname, a plain integer; `vme[:dx,dy,dz]` / `vped[:...]` the player's or
/// that ped's position (+ offset) as a vector; `veh` the nearest plugin vehicle. For probing.
pub fn probe(w: &[&str]) -> String {
    let Some(id) = w.first().and_then(|h| u64::from_str_radix(h.trim_start_matches("0x"), 16).ok()) else { return "pnat <hash> [args]".into() };
    let args: Vec<String> = w[1..].iter().map(|s| s.to_string()).collect();
    let peds: Vec<[u64; 2]> = lock(&PEDS).iter().filter(|e| !e.2).map(|e| e.1).collect();
    let cars: Vec<[u64; 2]> = lock(&PEDS).iter().filter(|e| e.2).map(|e| e.1).collect();
    let r = crate::people::on_ped_thread(0, move || {
        let n = crate::scriptthread::native;
        let pos = |e: [u64; 2]| n(crate::scriptthread::GET_ENTITY_COORDS, &[e[0], e[1], 0]).map_or([0.0; 3], |r| crate::scriptthread::to_v3(&r));
        let me = n(crate::scriptthread::PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
        peds.iter()
            .map(|&e| {
                let mut c = vec![e[0], e[1]];
                for a in &args {
                    let off = |s: &str| -> [f32; 3] {
                        let v: Vec<f32> = s.split(',').filter_map(|x| x.parse().ok()).collect();
                        [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)]
                    };
                    let vec_at = |base: [f32; 3], rest: &str| {
                        let o = off(rest.trim_start_matches(':'));
                        crate::scriptthread::v3([base[0] + o[0], base[1] + o[1], base[2] + o[2]])
                    };
                    if let Some(rest) = a.strip_prefix("vme") {
                        c.extend(vec_at(pos(me), rest));
                    } else if let Some(rest) = a.strip_prefix("vped") {
                        c.extend(vec_at(pos(e), rest));
                    } else if a == "veh" {
                        let p = pos(e);
                        let d = |v: &[u64; 2]| {
                            let q = pos(*v);
                            (q[0] - p[0]).hypot(q[1] - p[1])
                        };
                        let near = cars.iter().min_by(|a, b| d(a).total_cmp(&d(b))).copied().unwrap_or([0, 0]);
                        c.extend(near);
                    } else {
                        let (k, v) = a.split_at(1);
                        c.push(match k {
                            "f" => u64::from(v.parse::<f32>().unwrap_or(0.0).to_bits()),
                            "h" => u64::from(crate::garage::joaat(v)),
                            "i" => v.parse::<i64>().unwrap_or(0) as u64,
                            _ => a.parse::<i64>().unwrap_or(0) as u64,
                        });
                    }
                }
                format!("{e:x?} -> {:x?}", n(id, &c))
            })
            .collect::<Vec<_>>()
            .join("; ")
    });
    r.unwrap_or_else(|| "the ped thread did not run it".into())
}

fn run_ped_moves() {
    run_ped_arms();
    if (lock(&PED_MOVES).is_empty() && lock(&PED_SEATS).is_empty() && lock(&PED_AIM_Q).is_empty() && lock(&PED_LEAVES).is_empty() && lock(&PED_SHOTS).is_empty()) || PED_MOVES_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let moves = std::mem::take(&mut *lock(&PED_MOVES));
    // who walks and who stands, as of these orders
    let walking: Vec<[u64; 2]> = {
        let mut w = lock(&WALKING);
        for m in &moves {
            w.retain(|p| *p != m.0);
            if m.2 > 0.0 {
                w.push(m.0);
            }
        }
        w.clone()
    };
    let seats = std::mem::take(&mut *lock(&PED_SEATS));
    let aim_q = std::mem::take(&mut *lock(&PED_AIM_Q));
    let leaves = std::mem::take(&mut *lock(&PED_LEAVES));
    let aims = lock(&AIMS).clone();
    // the aiming tasks this batch gives count as started now; a ped that stopped aiming has none
    let now = std::time::Instant::now();
    let aim_age = {
        let mut t = lock(&AIM_TASKED);
        t.retain(|x| aims.iter().any(|a| a.0 == x.0));
        for e in aim_tasked_by(&moves, &aim_q, &aims, &walking) {
            t.retain(|x| x.0 != e);
            t.push((e, now));
        }
        t.clone()
    };
    // one shot per ped per batch, oldest first, and only from a ped whose aiming task has had
    // time to aim (the rest wait for a later batch)
    let shots: Vec<([u64; 2], [f32; 3])> = {
        let mut q = lock(&PED_SHOTS);
        let (fire, keep, held, dropped) = shots_for_batch(std::mem::take(&mut *q), now, |e| aim_age.iter().find(|x| x.0 == e).map(|x| now.saturating_duration_since(x.1)));
        *q = keep;
        SHOT_STATS[2].fetch_add(fire.len(), Ordering::Relaxed);
        SHOT_STATS[3].fetch_add(held, Ordering::Relaxed);
        SHOT_STATS[4].fetch_add(dropped, Ordering::Relaxed);
        fire.into_iter().map(|s| (s.0, s.1)).collect()
    };
    let harmless: Vec<[u64; 2]> = {
        let mut h = lock(&HARMLESS);
        let new: Vec<[u64; 2]> = shots.iter().map(|s| s.0).filter(|p| !h.contains(p)).collect();
        h.extend(new.iter().copied());
        new
    };
    let spawned = std::thread::Builder::new().name("plugin ped moves".into()).spawn(move || {
        static BATCHES: AtomicUsize = AtomicUsize::new(0);
        let k = BATCHES.fetch_add(1, Ordering::Relaxed);
        let count = moves.len();
        let done = crate::people::on_ped_thread(0, move || {
            let mut alive = 0;
            const TASK_GO_TO_COORD_ANY_MEANS: u64 = 0x8705_C177_A43B_B734;
            const TASK_ACHIEVE_HEADING: u64 = 0x6780_E0C2_6C46_C5C8;
            const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
            let n = crate::scriptthread::native;
            let f = |x: f32| u64::from(x.to_bits());
            let exists = |e: &[u64; 2]| n(DOES_ENTITY_EXIST, e).is_some_and(|r| r[0] & 0xff != 0);
            let pos = |e: [u64; 2]| n(crate::scriptthread::GET_ENTITY_COORDS, &[e[0], e[1], 0]).map(|r| crate::scriptthread::to_v3(&r));
            let aim_of = |e: [u64; 2]| aims.iter().find(|a| a.0 == e).map(|a| (a.1, a.2));
            let moved: Vec<[u64; 2]> = moves.iter().map(|m| m.0).collect();
            for (e, p, blend, heading) in moves {
                if !exists(&e) {
                    continue;
                }
                alive += 1;
                if let Some((at, fire)) = aim_of(e) {
                    // aiming: the walk aims as it goes; standing, it aims where it is
                    let to = if blend > 0.0 { p } else { pos(e).unwrap_or(p) };
                    aim_walk(e, to, blend, at, fire);
                } else if blend > 0.0 {
                    // TASK_GO_TO_COORD_ANY_MEANS(ped, coords, speed, entity, p6, walkingStyle, p8): 10 cells
                    let v = crate::scriptthread::v3(p);
                    n(TASK_GO_TO_COORD_ANY_MEANS, &[e[0], e[1], v[0], v[1], f(blend), 0, 0, 0, 0, f(0.0)]);
                } else {
                    n(TASK_ACHIEVE_HEADING, &[e[0], e[1], f(heading), 2000]);
                }
            }
            // aim changes of peds that did not move this batch. A ped that is walking keeps
            // walking: its next move order aims as it goes (a stand-and-aim here would stop it)
            for e in aim_q.into_iter().filter(|e| !moved.contains(e) && exists(e)) {
                match (aim_of(e), pos(e)) {
                    (Some(_), _) if walking.contains(&e) => {}
                    (Some((at, fire)), Some(here)) => aim_walk(e, here, 0.0, at, fire),
                    (None, _) => {
                        n(CLEAR_PED_TASKS, &[e[0], e[1], 1, 0]);
                    }
                    _ => {}
                }
            }
            const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D;
            const TASK_ENTER_VEHICLE: u64 = 0xB92F_6357_3DF1_AF55;
            const IS_PED_IN_ANY_VEHICLE: u64 = 0xE2DA_35F4_6685_4298;
            for (ped, veh, seat) in seats {
                if !exists(&ped) || !exists(&veh) {
                    continue;
                }
                let near = match (pos(ped), pos(veh)) {
                    (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) < ENTER_RANGE && (a[2] - b[2]).abs() < 4.0,
                    _ => false,
                };
                let inside = n(IS_PED_IN_ANY_VEHICLE, &[ped[0], ped[1], 0, 0, 0]).is_some_and(|r| r[0] & 0xff != 0);
                if near && !inside {
                    // to the door and in, as a person gets in (seat -1 the driver)
                    n(TASK_ENTER_VEHICLE, &[ped[0], ped[1], veh[0], veh[1], 10000, u64::from(seat as u32), f(1.0), 1]);
                } else {
                    n(SET_PED_INTO_VEHICLE, &[ped[0], ped[1], veh[0], veh[1], seat as i64 as u64]);
                }
            }
            const TASK_LEAVE_ANY_VEHICLE: u64 = 0xC090_DDB8_AFB2_AB20;
            for ped in leaves.into_iter().filter(|p| exists(p)) {
                n(TASK_LEAVE_ANY_VEHICLE, &[ped[0], ped[1], 0, 0]);
            }
            // shots: the aiming task is told to fire once at the point (it creates no task of its
            // own, so only a ped that is aiming shoots). Before a ped's first shot its bullets are
            // made harmless and its clip endless: who was hit is the plugin's business.
            const SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER: u64 = 0xEE48_4EF5_2885_1B79;
            const SET_AI_PED_DAMAGE_MODIFIER: u64 = 0xF14E_F105_8EFF_53D6;
            const SET_PED_INFINITE_AMMO_CLIP: u64 = 0x4943_58BE_0455_E1F9;
            const TASK_FORCE_SHOOT_AT_COORD_WHILE_AIMING: u64 = 0xF3B5_16B4_BECD_C0B1;
            const FIRING_PATTERN_FULL_AUTO: u64 = 0xC6EE_6B4C;
            for ped in harmless.into_iter().filter(|p| exists(p)) {
                n(SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER, &[ped[0], ped[1], f(0.0)]);
                n(SET_AI_PED_DAMAGE_MODIFIER, &[ped[0], ped[1], f(0.0)]);
                n(SET_PED_INFINITE_AMMO_CLIP, &[ped[0], ped[1], 1]);
            }
            for (ped, at) in shots.into_iter().filter(|s| exists(&s.0)) {
                let v = crate::scriptthread::v3(at);
                n(TASK_FORCE_SHOOT_AT_COORD_WHILE_AIMING, &[ped[0], ped[1], v[0], v[1], 3000, FIRING_PATTERN_FULL_AUTO, 1]);
            }
            alive
        });
        if k < 5 || k % 200 == 0 {
            log!("plugin ped moves: batch {k}: {count} orders, {done:?} peds moved on the ped thread");
        }
        PED_MOVES_BUSY.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        PED_MOVES_BUSY.store(false, Ordering::SeqCst);
    }
}

/// The address of a vehicle by its handle: the vehicles near the player, matched on the script
/// thread.
fn vehicle_address(g: &Game, h: [u64; 2]) -> Option<u64> {
    if let Some(a) = lock(&VEH_ADDR).iter().find(|v| v.0 == h).map(|v| v.1) {
        return Some(a);
    }
    let me = crate::game::player_ped(g).ok()?;
    let p = crate::game::world_position(me)?;
    let near = crate::spawn::vehicles_near(g, [p[0], p[1]], 300.0);
    let base = g.base;
    crate::scriptthread::call(move || near.into_iter().find(|&a| crate::scriptthread::handle_of(base, a) == h)).flatten()
}

unsafe extern "C" fn api_vehicle_paint(h: *mut c_void, e0: u64, e1: u64) -> u32 {
    if index_of(h).is_none() || crate::scriptthread::on_script_thread() {
        return 0;
    }
    let Some(g) = game() else { return 0 };
    vehicle_address(&g, [e0, e1]).and_then(|a| crate::spawn::paint_now(&g, a, 0x38)).unwrap_or(0)
}

unsafe extern "C" fn api_set_vehicle_paint(h: *mut c_void, e0: u64, e1: u64, paint: u32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if paint == 0 || owned_kind(plugin, [e0, e1]) != Some(true) {
        return ERR_BAD_ARGS;
    }
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    match vehicle_address(&g, [e0, e1]).and_then(|a| crate::spawn::set_paint(&g, a, Some(paint))) {
        Some(_) => OK,
        None => 0,
    }
}

unsafe extern "C" fn api_ped_seat(h: *mut c_void, p0: u64, p1: u64, v0: u64, v1: u64, seat: i32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if owned_kind(plugin, [p0, p1]) != Some(false) || owned_kind(plugin, [v0, v1]) != Some(true) || !(-1..=8).contains(&seat) {
        return ERR_BAD_ARGS;
    }
    let mut q = lock(&PED_SEATS);
    q.retain(|o| o.0 != [p0, p1]);
    q.push(([p0, p1], [v0, v1], seat));
    OK
}

unsafe extern "C" fn api_ped_outfit(h: *mut c_void, e0: u64, e1: u64, outfit: u32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if outfit == 0 || owned_kind(plugin, [e0, e1]) != Some(false) {
        return ERR_BAD_ARGS;
    }
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    i32::from(crate::outfit::wear_hash(&g, [e0, e1], outfit))
}

unsafe extern "C" fn api_player_look(_h: *mut c_void, sink: Sink, ctx: *mut c_void) -> i32 {
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    let Ok(me) = crate::game::player_ped(&g) else { return ERR_NOT_READY };
    let kits = crate::outfit::worn_kits(&g, me).iter().map(|(k, v)| format!("{k:x}:{v:x}")).collect::<Vec<_>>().join(",");
    give(sink, ctx, &format!("S={};K={kits}", crate::bodyscale::player_code()));
    OK
}

unsafe extern "C" fn api_ped_look(h: *mut c_void, e0: u64, e1: u64, look: Str) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if owned_kind(plugin, [e0, e1]) != Some(false) {
        return ERR_BAD_ARGS;
    }
    let Ok((sizes, kits)) = parse_look(&unsafe { s(look) }) else { return ERR_BAD_ARGS };
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    let ped = [e0, e1];
    let Some(addr) = crate::outfit::entity_of(&g, ped) else { return 0 };
    {
        let mut looked = lock(&LOOKED);
        looked.retain(|x| x.0 != ped);
        looked.push((ped, addr));
    }
    if let Some(code) = sizes {
        let model = crate::bodyscale::model_of(&g, addr).unwrap_or(0);
        if !crate::bodyscale::set_ped_sizes(addr, model, (!code.is_empty()).then_some(code.as_str())) {
            log!("plugin ped_look: every plugin size slot is in use");
        }
        let mut sized = lock(&SIZED);
        sized.retain(|x| x.0 != ped);
        if !code.is_empty() {
            sized.push((ped, addr));
        }
    }
    if let Some(kits) = kits {
        crate::outfit::undress(&g, addr, ped);
        crate::outfit::wear_kits(&g, ped, &kits);
    }
    OK
}

unsafe extern "C" fn api_ped_weapon(h: *mut c_void, e0: u64, e1: u64, weapon: u32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if owned_kind(plugin, [e0, e1]) != Some(false) {
        return ERR_BAD_ARGS;
    }
    let mut q = lock(&PED_WEAPONS);
    q.retain(|o| o.0 != [e0, e1]);
    q.push(([e0, e1], weapon));
    OK
}

unsafe extern "C" fn api_ped_aim(h: *mut c_void, e0: u64, e1: u64, at: *const f32, fire: i32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if owned_kind(plugin, [e0, e1]) != Some(false) || !(0..=1).contains(&fire) {
        return ERR_BAD_ARGS;
    }
    let ped = [e0, e1];
    let at = if at.is_null() { None } else { Some(unsafe { *(at as *const [f32; 3]) }) };
    if at.is_some_and(|p| !finite(&p)) {
        return ERR_BAD_ARGS;
    }
    {
        let mut a = lock(&AIMS);
        a.retain(|x| x.0 != ped);
        if let Some(p) = at {
            a.push((ped, p, fire == 1));
        }
    }
    let mut q = lock(&PED_AIM_Q);
    if !q.contains(&ped) {
        q.push(ped);
    }
    OK
}

unsafe extern "C" fn api_ped_leave(h: *mut c_void, e0: u64, e1: u64) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if owned_kind(plugin, [e0, e1]) != Some(false) {
        return ERR_BAD_ARGS;
    }
    lock(&PED_SEATS).retain(|o| o.0 != [e0, e1]);
    let mut q = lock(&PED_LEAVES);
    if !q.contains(&[e0, e1]) {
        q.push([e0, e1]);
    }
    OK
}

unsafe extern "C" fn api_ped_shoot(h: *mut c_void, e0: u64, e1: u64, at: *const f32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if at.is_null() || owned_kind(plugin, [e0, e1]) != Some(false) {
        return ERR_BAD_ARGS;
    }
    let p = unsafe { *(at as *const [f32; 3]) };
    if !finite(&p) {
        return ERR_BAD_ARGS;
    }
    let mut q = lock(&PED_SHOTS);
    if q.iter().filter(|s| s.0 == [e0, e1]).count() >= MAX_SHOTS_WAITING {
        SHOT_STATS[1].fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    q.push(([e0, e1], p, std::time::Instant::now()));
    SHOT_STATS[0].fetch_add(1, Ordering::Relaxed);
    OK
}

unsafe extern "C" fn api_delete_entity(h: *mut c_void, e0: u64, e1: u64) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    let Some(vehicle) = owned_kind(plugin, [e0, e1]) else { return ERR_BAD_ARGS };
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    // a ped with sizes of its own gives its size slot back first
    let sized = lock(&SIZED).iter().find(|x| x.0 == [e0, e1]).map(|x| x.1);
    if let Some(a) = sized {
        crate::bodyscale::set_ped_sizes(a, 0, None);
        lock(&SIZED).retain(|x| x.0 != [e0, e1]);
    }
    let gone = if vehicle {
        let addr = lock(&VEH_ADDR).iter().find(|v| v.0 == [e0, e1]).map(|v| v.1);
        let by_handle = crate::scriptthread::call(move || delete_vehicle_now([e0, e1])).unwrap_or(false);
        // a car from the trainer's spawn: its own delete, by address, if the natives left it
        if !by_handle && let (Some(a), Some(g)) = (addr, game()) {
            crate::spawn::delete_one(&g, a);
        }
        lock(&VEH_ADDR).retain(|v| v.0 != [e0, e1]);
        by_handle || addr.is_some()
    } else {
        !crate::people::delete([e0, e1]).contains("still there")
    };
    lock(&PEDS).retain(|&(p, e, _)| !(p == plugin && e == [e0, e1]));
    if !vehicle {
        forget_ped_looks([e0, e1], sized);
    }
    // nothing still waits for it or remembers it: the game hands the handle out again, and the
    // next ped with it must not come out armed, aiming or with an old order
    forget_entity([e0, e1]);
    i32::from(gone)
}

/// A deleted plugin ped's clothes and body records (outfit.rs by handle, bodyscale.rs by
/// address), dropped without a native on it: they stayed behind and a new ped given the same
/// handle could be dressed back in the old one's pieces. `sized` is its size slot's address.
fn forget_ped_looks(ped: [u64; 2], sized: Option<u64>) {
    crate::outfit::forget(ped);
    let mut addrs: Vec<u64> = lock(&LOOKED).iter().filter(|x| x.0 == ped).map(|x| x.1).collect();
    addrs.extend(sized);
    for a in addrs {
        crate::bodyscale::forget_entity(a);
    }
    lock(&LOOKED).retain(|x| x.0 != ped);
}

unsafe extern "C" fn api_place_entity(h: *mut c_void, e0: u64, e1: u64, pos: *const f32, heading: f32, vel: *const f32) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    if pos.is_null() || !owns_ped(plugin, [e0, e1]) {
        return ERR_BAD_ARGS;
    }
    let p = unsafe { *(pos as *const [f32; 3]) };
    let v = if vel.is_null() { None } else { Some(unsafe { *(vel as *const [f32; 3]) }) };
    if !finite(&p) || !heading.is_finite() || v.is_some_and(|v| !finite(&v)) {
        return ERR_BAD_ARGS;
    }
    if !crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    const SET_ENTITY_COORDS: u64 = crate::scriptthread::SET_ENTITY_COORDS;
    const SET_ENTITY_HEADING: u64 = 0xBA3B_9AE4_30D4_63F9;
    const SET_ENTITY_VELOCITY: u64 = 0x9169_2E90_E366_4484;
    let f = |x: f32| u64::from(x.to_bits());
    let w = crate::scriptthread::v3(p);
    if crate::scriptthread::native(SET_ENTITY_COORDS, &[e0, e1, w[0], w[1], 0, 1, 1, 0, f(-1.0)]).is_none() {
        return ERR_NO_NATIVE;
    }
    crate::scriptthread::native(SET_ENTITY_HEADING, &[e0, e1, f(heading)]);
    if let Some(v) = v {
        let a = crate::scriptthread::v3(v);
        crate::scriptthread::native(SET_ENTITY_VELOCITY, &[e0, e1, a[0], a[1]]);
    }
    OK
}

unsafe extern "C" fn api_ped_action(h: *mut c_void, e0: u64, e1: u64, name: Str, sink: Option<Sink>, ctx: *mut c_void) -> i32 {
    let Some(plugin) = index_of(h) else { return ERR_BAD_ARGS };
    let name = unsafe { s(name) }.trim().to_ascii_lowercase();
    if owned_kind(plugin, [e0, e1]) != Some(false) || name.len() > 64 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == ' ') {
        return ERR_BAD_ARGS;
    }
    if crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    let Some(ent) = crate::outfit::entity_of(&g, [e0, e1]) else { return 0 };
    // /e names that are bone poses on the player (moves.rs), not actions, and /e dance (a
    // scenario: scenarios do not start on plugin peds, tested live): a clip that reads the same
    let name = match name.as_str() {
        "wave" => "cheer_gesture".to_string(),
        "dance" => "dance_sexy_techno".to_string(),
        _ => name,
    };
    // an act name, a variant (twerk:3), or what /e would pick for it; its task calls run on the
    // ped thread that owns plugin peds (the game ignores them from the main script thread)
    let r = crate::scriptthread::routed(crate::people::has_ped_task, || if name.is_empty() {
        crate::actions::stop_on(&g, ent, true)
    } else if let Some((label, v)) = crate::dances::variant_of(&name) {
        crate::actions::play_variant_on_puppet(&g, &label, v, ent)
    } else if crate::actions::names().contains(&name.as_str()) {
        crate::actions::run_on_puppet(&g, &name, ent)
    } else {
        match crate::chat::resolve_emote(&g, &name) {
            Some(a) => crate::actions::run_on_puppet(&g, &a, ent),
            None => format!("no action or emote like {name}"),
        }
    });
    log!("plugin ped action {name:?}: {r}");
    if let Some(sink) = sink {
        give(sink, ctx, &r);
    }
    OK
}

/// The nearest first, at most `max`, entities closer than `r`.
fn nearest(mut v: Vec<Nearby>, r: f32, max: usize) -> Vec<Nearby> {
    v.retain(|e| e.dist.is_finite() && e.dist <= r);
    v.sort_by(|a, b| a.dist.total_cmp(&b.dist));
    v.truncate(max);
    v
}

unsafe extern "C" fn api_nearby(h: *mut c_void, kind: u32, x: f32, y: f32, z: f32, r: f32, out: *mut Nearby, max: u32) -> i32 {
    if index_of(h).is_none() || out.is_null() || max == 0 || max > 1024 || !finite(&[x, y, z, r]) || r <= 0.0 || r > 2000.0 || kind > NEARBY_VEHICLES {
        return ERR_BAD_ARGS;
    }
    if !crate::scriptthread::on_script_thread() {
        return ERR_WRONG_THREAD;
    }
    let Some(g) = game() else { return ERR_NOT_READY };
    let at = [x, y, z];
    let ptr = |a: u64| crate::mem::read::<u64>(a).filter(|&v| crate::mem::ptr_ok(v)).unwrap_or(0);
    let addrs = if kind == NEARBY_PEDS {
        let Ok(me) = crate::game::player_ped(&g) else { return ERR_NOT_READY };
        crate::people::peds_near(&g, me, at, r)
    } else {
        crate::spawn::vehicles_near(&g, [x, y], r)
    };
    let list: Vec<Nearby> = addrs
        .into_iter()
        .filter_map(|e| {
            let pos = crate::game::world_position(e)?;
            let model = if kind == NEARBY_PEDS { crate::mem::read::<u64>(ptr(e + 0x20) + 0x60)? } else { crate::spawn::vehicle_model_hash(e)? };
            let handle = crate::scriptthread::handle_of(g.base, e);
            let d = [pos[0] - x, pos[1] - y, pos[2] - z];
            (handle[0] != 0).then(|| Nearby { handle, model, pos, dist: (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() })
        })
        .collect();
    let list = nearest(list, r, max as usize);
    unsafe { std::ptr::copy_nonoverlapping(list.as_ptr(), out, list.len()) };
    list.len() as i32
}

static HOST_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");

fn new_api(handle: *mut c_void) -> Box<Api> {
    Box::new(Api {
        abi_version: ABI_VERSION,
        size: std::mem::size_of::<Api>() as u32,
        handle,
        host_version: HOST_VERSION.as_ptr().cast(),
        log: api_log,
        native: api_native,
        native_async: api_native_async,
        on_script_thread: api_on_script_thread,
        on_tick: api_on_tick,
        on_overlay: api_on_overlay,
        overlay_visible: api_overlay_visible,
        request_redraw: api_request_redraw,
        on_key: api_on_key,
        add_verb: api_add_verb,
        setting_get: api_setting_get,
        setting_set: api_setting_set,
        data_dir: api_data_dir,
        player: api_player,
        teleport: api_teleport,
        teleport_async: api_teleport_async,
        run_line: api_run_line,
        run_line_async: api_run_line_async,
        translate: api_translate,
        say: api_say,
        ui_state: api_ui_state,
        claim_key: api_claim_key,
        key_taken: api_key_taken,
        font: api_font,
        ground_z: api_ground_z,
        spawn_ped: api_spawn_ped,
        spawn_vehicle: api_spawn_vehicle,
        delete_entity: api_delete_entity,
        place_entity: api_place_entity,
        ped_action: api_ped_action,
        nearby: api_nearby,
        overlay_layer: api_overlay_layer,
        ped_move: api_ped_move,
        vehicle_paint: api_vehicle_paint,
        set_vehicle_paint: api_set_vehicle_paint,
        ped_seat: api_ped_seat,
        ped_outfit: api_ped_outfit,
        player_look: api_player_look,
        ped_look: api_ped_look,
        ped_weapon: api_ped_weapon,
        ped_aim: api_ped_aim,
        ped_leave: api_ped_leave,
        ped_shoot: api_ped_shoot,
    })
}

// ---------------------------------------------------------------------------------------------
// load and unload

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain([0]).collect()
}

unsafe fn cstr(p: *const std::ffi::c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// Checks a plugin's answer to init: Ok((name, version, description, shutdown)) or why not.
type Checked = (String, String, String, Option<ShutdownFn>, Option<ShutdownFn>);

fn check_info(info: Option<&PluginInfo>) -> Result<Checked, String> {
    let Some(info) = info else { return Err("init returned nothing (the plugin refused this host)".into()) };
    if !compatible(info.abi_version) {
        return Err(format!("built for plugin ABI {}.{}, this worldsmith has {ABI_MAJOR}.{ABI_MINOR}", info.abi_version >> 16, info.abi_version & 0xffff));
    }
    if (info.size as usize) < std::mem::size_of::<PluginInfo>() {
        return Err("plugin info too small".into());
    }
    let (name, version, desc) = unsafe { (cstr(info.name), cstr(info.version), cstr(info.description)) };
    if name.trim().is_empty() {
        return Err("plugin has no name".into());
    }
    Ok((name, version, desc, info.shutdown, info.unloading))
}

fn refuse(file: &str, why: &str) {
    log!("plugins: {file} not loaded: {why}");
    lock(&LISTED).push(Listed { label: format!("{file}: {} ({why})", crate::lang::tr("not loaded")), help: "" });
}

/// After core init (lib.rs run): load every DLL in the plugins folder.
pub fn load_all(g: &Game) {
    *lock(&GAME) = Some(*g);
    EPOCH.fetch_add(1, Ordering::SeqCst);
    OPEN.store(true, Ordering::SeqCst);
    let Some(dir) = plugins_dir() else { return };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll"))).collect();
    files.sort();
    for path in files {
        let file = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let index = lock(&PLUGINS).len();
        if index >= MAX_ROWS {
            refuse(&file, "too many plugins");
            continue;
        }
        let settings = settings_path(&file).and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_settings(&t)).unwrap_or_default();
        // listed before init: the plugin registers its callbacks from inside init
        lock(&PLUGINS).push(Plugin {
            file: file.clone(),
            name: file.clone(),
            version: String::new(),
            description: "",
            module: 0,
            shutdown: None,
            unloading: None,
            api: new_api(handle_of(index)),
            overlay: Overlay::default(),
            key: 0,
            settings,
            dead: false,
        });
        let api = api_of(index);
        log!("plugin: loading {file}");
        let t0 = Instant::now();
        match open_within(&path, api, INIT_WAIT) {
            Opened::Ready(module, info) => match check_info(unsafe { (info as *const PluginInfo).as_ref() }) {
                Ok((name, version, desc, shutdown, unloading)) => {
                    let desc: &'static str = Box::leak(desc.into_boxed_str());
                    log!("plugin: {name} {version} ({file}.dll) ready in {} ms", t0.elapsed().as_millis());
                    lock(&LISTED).push(Listed { label: format!("{name}  {version}"), help: desc });
                    let mut ps = lock(&PLUGINS);
                    let p = &mut ps[index];
                    (p.name, p.version, p.description, p.shutdown, p.unloading, p.module) = (name, version, desc, shutdown, unloading, module);
                }
                Err(why) => {
                    // drop what init registered; the module stays mapped (its init may have left threads)
                    kill(index);
                    refuse(&file, &why);
                }
            },
            Opened::Failed(why) => {
                kill(index);
                refuse(&file, &why);
            }
            Opened::TimedOut => {
                // init may still be running: whatever it registers from now on is refused
                kill(index);
                refuse(&file, &format!("did not finish loading in {} s, skipped", INIT_WAIT.as_secs()));
            }
        }
    }
    let n = lock(&PLUGINS).iter().filter(|p| p.module != 0).count();
    if n > 0 {
        log!("plugins: {n} loaded from {}", dir.display());
    }
}

/// The plugin's API table. The guard drops before return: `&*lock(..)[i].api` in a `let` would
/// keep PLUGINS locked to the end of the block (temporary lifetime extension), and init calls
/// back into the API, which locks PLUGINS again: the worker deadlocked on itself.
fn api_of(index: usize) -> usize {
    let ps = lock(&PLUGINS);
    &*ps[index].api as *const Api as usize
}

/// How long one plugin may take to load and init before it is skipped.
const INIT_WAIT: Duration = Duration::from_secs(5);

enum Opened {
    /// (module, PluginInfo pointer)
    Ready(usize, usize),
    Failed(String),
    TimedOut,
}

/// LoadLibrary and init on their own thread, so a plugin that blocks (in DllMain, on the loader
/// lock or in init) costs the worker at most `wait`. A late thread is left running, detached; its
/// init counts as a call in flight, so unload pins the core instead of freeing code under it.
fn open_within(path: &std::path::Path, api: usize, wait: Duration) -> Opened {
    let (tx, rx) = std::sync::mpsc::channel();
    let path = path.to_path_buf();
    let spawned = std::thread::Builder::new().name("plugin load".into()).spawn(move || {
        let _ = tx.send(open_and_init(&path, api as *const Api));
    });
    if let Err(e) = spawned {
        return Opened::Failed(format!("no thread to load it on ({e})"));
    }
    rx.recv_timeout(wait).unwrap_or(Opened::TimedOut)
}

fn open_and_init(path: &std::path::Path, api: *const Api) -> Opened {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let module = unsafe { LoadLibraryW(wide(path.as_os_str()).as_ptr()) };
    if module.is_null() {
        return Opened::Failed(format!("LoadLibrary failed ({})", std::io::Error::last_os_error()));
    }
    let sym = format!("{INIT_SYMBOL}\0");
    let Some(init) = (unsafe { GetProcAddress(module, sym.as_ptr()) }) else {
        unsafe { FreeLibrary(module) };
        return Opened::Failed("no worldsmith_plugin_init: not a worldsmith plugin".into());
    };
    let init: unsafe extern "C" fn(*const Api) -> *const PluginInfo = unsafe { std::mem::transmute(init) };
    let info = enter("plugin init", || unsafe { init(api) } as usize);
    Opened::Ready(module as usize, info)
}

/// A plugin that failed or timed out: its callbacks go and later registrations are refused.
fn kill(index: usize) {
    if let Some(p) = lock(&PLUGINS).get_mut(index) {
        p.dead = true;
        p.module = 0;
        p.name = format!("({})", p.file);
    }
    forget(index);
}

/// Index of a live plugin's handle (one that has not been skipped).
fn live(h: *mut c_void) -> Option<usize> {
    index_of(h).filter(|&i| lock(&PLUGINS).get(i).is_some_and(|p| !p.dead))
}

/// Drops every order and note about a plugin ped or vehicle that is gone.
fn forget_entity(e: [u64; 2]) {
    lock(&PED_MOVES).retain(|m| m.0 != e);
    lock(&PED_WEAPONS).retain(|m| m.0 != e);
    lock(&ARMED).retain(|m| *m != e);
    lock(&PED_SEATS).retain(|m| m.0 != e && m.1 != e);
    lock(&AIMS).retain(|m| m.0 != e);
    lock(&PED_AIM_Q).retain(|m| *m != e);
    lock(&PED_LEAVES).retain(|m| *m != e);
    lock(&PED_SHOTS).retain(|m| m.0 != e);
    lock(&AIM_TASKED).retain(|m| m.0 != e);
    lock(&HARMLESS).retain(|m| *m != e);
    lock(&WALKING).retain(|m| *m != e);
    lock(&LOOKED).retain(|m| m.0 != e);
}

fn forget(index: usize) {
    let gone: Vec<[u64; 2]> = lock(&PEDS).iter().filter(|e| e.0 == index).map(|e| e.1).collect();
    for e in gone {
        forget_entity(e);
    }
    lock(&PEDS).retain(|e| e.0 != index);
    lock(&TICKS).retain(|c| c.plugin != index);
    lock(&KEYS).retain(|c| c.plugin != index);
    lock(&VERBS).retain(|v| v.3.plugin != index);
    if let Some(p) = lock(&PLUGINS).get_mut(index) {
        p.overlay = Overlay::default();
        p.key = 0;
    }
}

/// Unload (ws_stop, before any hook is removed): stop calling plugins, wait for calls in flight,
/// shut each down, free the DLLs. A call that never returns keeps its DLL and the core mapped.
pub fn unload_all() {
    use windows_sys::Win32::Foundation::FreeLibrary;
    // first, with the gate still open: each plugin gives back what it holds in the game
    let unloading: Vec<ShutdownFn> = lock(&PLUGINS).iter().filter(|p| p.module != 0).filter_map(|p| p.unloading).collect();
    for f in unloading {
        enter("plugin unloading", || unsafe { f() });
    }
    OPEN.store(false, Ordering::SeqCst);
    let end = Instant::now() + UNLOAD_WAIT;
    while IN_FLIGHT.load(Ordering::SeqCst) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let stuck = IN_FLIGHT.load(Ordering::SeqCst) != 0;
    lock(&TICKS).clear();
    lock(&KEYS).clear();
    lock(&VERBS).clear();
    lock(&NATIVE_Q).clear();
    lock(&WORK_Q).clear();
    lock(&PEDS).clear();
    lock(&VEH_ADDR).clear();
    lock(&PED_MOVES).clear();
    lock(&PED_SEATS).clear();
    lock(&PED_WEAPONS).clear();
    lock(&ARMED).clear();
    lock(&AIMS).clear();
    lock(&PED_AIM_Q).clear();
    lock(&PED_LEAVES).clear();
    lock(&PED_SHOTS).clear();
    lock(&AIM_TASKED).clear();
    lock(&HARMLESS).clear();
    lock(&WALKING).clear();
    lock(&LOOKED).clear();
    for (_, a) in std::mem::take(&mut *lock(&SIZED)) {
        crate::bodyscale::set_ped_sizes(a, 0, None);
    }
    let plugins = std::mem::take(&mut *lock(&PLUGINS));
    lock(&LISTED).clear();
    if stuck {
        let pinned = crate::pin_module();
        log!("plugins: a plugin call did not return in {} s: plugins left loaded{}", UNLOAD_WAIT.as_secs(), if pinned { ", core pinned" } else { "" });
        std::mem::forget(plugins);
        return;
    }
    for p in plugins {
        if p.module == 0 {
            continue;
        }
        if let Some(f) = p.shutdown {
            crate::guard("plugin shutdown", || unsafe { f() });
        }
        unsafe { FreeLibrary(p.module as _) };
        log!("plugins: unloaded {}", p.name);
    }
    EPOCH.fetch_add(1, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------------------------
// host hooks

/// Per frame on the game script thread (scriptthread.rs).
pub fn frame() {
    if !OPEN.load(Ordering::SeqCst) {
        return;
    }
    let jobs = std::mem::take(&mut *lock(&NATIVE_Q));
    for (id, args, done, user) in jobs {
        let r = crate::scriptthread::native(id, &args);
        if let Some(done) = done {
            enter("plugin native done", || unsafe { done(user as *mut c_void, i32::from(r.is_some()), r.as_ref().map_or(std::ptr::null(), |r| r.as_ptr())) });
        }
    }
    let ticks: Vec<(TickFn, usize)> = lock(&TICKS).iter().map(|c| (c.f, c.user)).collect();
    for (f, user) in ticks {
        enter("plugin tick", || unsafe { f(user as *mut c_void) });
    }
}

/// Worker tick: async teleports and command lines.
pub fn tick(g: &Game) {
    run_ped_moves();
    let jobs = std::mem::take(&mut *lock(&WORK_Q));
    for j in jobs {
        crate::guard("plugin job", || j(g));
    }
}

/// Keyboard hook (menu.rs): 1 if a plugin captured the key.
pub fn on_key(vk: u16, down: bool, alt: bool) -> bool {
    if !OPEN.load(Ordering::SeqCst) {
        return false;
    }
    let keys: Vec<(KeyFn, usize)> = match KEYS.try_lock() {
        Ok(k) => k.iter().map(|c| (c.f, c.user)).collect(),
        Err(_) => return false,
    };
    keys.into_iter().any(|(f, user)| enter("plugin key", || unsafe { f(user as *mut c_void, u32::from(vk), i32::from(down), i32::from(alt)) }) == 1)
}

/// Whether a plugin overlay or HUD is up (menu.rs keeps the overlay window ticking).
pub fn overlay_visible() -> bool {
    OPEN.load(Ordering::SeqCst) && PLUGINS.try_lock().is_ok_and(|p| p.iter().any(|p| p.overlay.visible && p.overlay.f.is_some()))
}

/// The pictures of every HUD layer that drew something, full client size, in load order.
pub fn render_huds(client_w: i32, client_h: i32) -> Vec<Arc<Vec<u32>>> {
    if !OPEN.load(Ordering::SeqCst) || client_w <= 0 || client_h <= 0 {
        return Vec::new();
    }
    let huds: Vec<(usize, DrawFn, usize, Option<Arc<Vec<u32>>>)> = match PLUGINS.try_lock() {
        Ok(ps) => ps
            .iter()
            .enumerate()
            .filter(|(_, p)| p.overlay.visible && p.overlay.hud)
            .filter_map(|(i, p)| {
                let (f, user) = p.overlay.f?;
                let fresh = !p.overlay.dirty && p.overlay.cache.as_ref().is_some_and(|c| (c.0, c.1) == (client_w, client_h));
                Some((i, f, user, if fresh { p.overlay.cache.as_ref().map(|c| c.2.clone()) } else { None }))
            })
            .collect(),
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for (i, f, user, cached) in huds {
        if let Some(c) = cached {
            if !c.is_empty() {
                out.push(c);
            }
            continue;
        }
        // nothing drawn: an empty picture is cached so the frame is not composited for it
        let px = Arc::new(draw_into(f, user, client_w, client_h).unwrap_or_default());
        if let Some(p) = lock(&PLUGINS).get_mut(i) {
            p.overlay.dirty = false;
            p.overlay.cache = Some((client_w, client_h, px.clone()));
        }
        if !px.is_empty() {
            out.push(px);
        }
    }
    out
}

/// One full-client picture: the menu's own picture (`base`: x, y in the client, w, h, pixels)
/// with the HUD layers over it. Premultiplied BGRA, source over.
pub fn compose(client_w: i32, client_h: i32, base: Option<(i32, i32, i32, i32, &[u32])>, huds: &[Arc<Vec<u32>>]) -> Vec<u32> {
    let (cw, ch) = (client_w.max(0) as usize, client_h.max(0) as usize);
    let mut out = vec![0u32; cw * ch];
    if let Some((x0, y0, w, h, px)) = base {
        for y in 0..h.max(0) {
            let ty = y0 + y;
            if ty < 0 || ty as usize >= ch {
                continue;
            }
            for x in 0..w.max(0) {
                let tx = x0 + x;
                if tx >= 0 && (tx as usize) < cw
                    && let Some(&p) = px.get((y * w + x) as usize)
                {
                    out[ty as usize * cw + tx as usize] = p;
                }
            }
        }
    }
    let n = out.len();
    for hud in huds.iter().filter(|h| h.len() == n) {
        for (d, &s) in out.iter_mut().zip(hud.iter()) {
            let a = s >> 24;
            if a == 0 {
                continue;
            }
            if a == 255 {
                *d = s;
                continue;
            }
            let inv = 255 - a;
            let ch = |sh: u32| ((s >> sh & 0xff) + (*d >> sh & 0xff) * inv / 255).min(255) << sh;
            *d = ch(24) | ch(16) | ch(8) | ch(0);
        }
    }
    out
}

/// As [`compose`], shared: the same client size, menu picture and HUD layers as the last call give
/// back the last picture itself. A full client picture at 4K is 33 MB; composing it anew on every
/// overlay tick and then comparing it with the window's pixel by pixel cost tens of milliseconds
/// while nothing changed (a speedometer or prompt under a HUD that had not redrawn).
pub fn compose_shared(client_w: i32, client_h: i32, base: Option<(i32, i32, i32, i32, &[u32])>, huds: &[Arc<Vec<u32>>]) -> Arc<Vec<u32>> {
    struct Last {
        size: (i32, i32),
        at: Option<(i32, i32, i32, i32)>,
        base: Vec<u32>,
        huds: Vec<std::sync::Weak<Vec<u32>>>,
        out: Arc<Vec<u32>>,
    }
    static LAST: Mutex<Option<Last>> = Mutex::new(None);
    let at = base.map(|b| (b.0, b.1, b.2, b.3));
    let base_px = base.map_or(&[][..], |b| b.4);
    let mut last = lock(&LAST);
    if let Some(l) = last.as_ref()
        && l.size == (client_w, client_h)
        && l.at == at
        && l.huds.len() == huds.len()
        && l.huds.iter().zip(huds).all(|(w, h)| std::ptr::eq(w.as_ptr(), Arc::as_ptr(h)) && w.strong_count() > 0)
        && l.base == base_px
    {
        return l.out.clone();
    }
    let out = Arc::new(compose(client_w, client_h, base, huds));
    *last = Some(Last { size: (client_w, client_h), at, base: base_px.to_vec(), huds: huds.iter().map(Arc::downgrade).collect(), out: out.clone() });
    out
}

/// Overlay window thread (menu.rs draw): the first visible full-screen plugin overlay's picture.
pub fn render(client_w: i32, client_h: i32) -> Option<(i32, i32, Arc<Vec<u32>>)> {
    if !OPEN.load(Ordering::SeqCst) || client_w <= 0 || client_h <= 0 {
        return None;
    }
    let (i, f, user, cached) = {
        let ps = PLUGINS.try_lock().ok()?;
        let (i, p) = ps.iter().enumerate().find(|(_, p)| p.overlay.visible && !p.overlay.hud && p.overlay.f.is_some())?;
        let (f, user) = p.overlay.f?;
        let fresh = !p.overlay.dirty && p.overlay.cache.as_ref().is_some_and(|c| (c.0, c.1) == (client_w, client_h));
        (i, f, user, if fresh { p.overlay.cache.clone() } else { None })
    };
    if let Some(c) = cached {
        return Some(c);
    }
    let px = draw_into(f, user, client_w, client_h)?;
    let out = (client_w, client_h, Arc::new(px));
    if let Some(p) = lock(&PLUGINS).get_mut(i) {
        p.overlay.dirty = false;
        p.overlay.cache = Some(out.clone());
    }
    Some(out)
}

fn draw_into(f: DrawFn, user: usize, w: i32, h: i32) -> Option<Vec<u32>> {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let mut out = None;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            let n = (w * h) as usize;
            std::ptr::write_bytes(bits as *mut u32, 0, n);
            let mut frame = Frame { hdc: dc as *mut c_void, bits: bits as *mut u32, width: w, height: h, client_w: w, client_h: h };
            if enter("plugin overlay", || f(user as *mut c_void, &mut frame)) == 1 {
                GdiFlush();
                out = Some(std::slice::from_raw_parts(bits as *const u32, n).to_vec());
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        out
    }
}

/// Chat (`devcmd` false) or devcmd verb lines: Some(reply) if a plugin handled it.
pub fn verb(devcmd: bool, line: &str) -> Option<String> {
    if !OPEN.load(Ordering::SeqCst) {
        return None;
    }
    let line = line.trim().trim_start_matches('/').trim();
    let word = line.split_whitespace().next()?.to_ascii_lowercase();
    let flag = if devcmd { VERB_DEVCMD } else { VERB_CHAT };
    let hits: Vec<(VerbFn, usize)> = lock(&VERBS).iter().filter(|v| v.0 == word && v.1 & flag != 0).map(|v| (v.3.f, v.3.user)).collect();
    for (f, user) in hits {
        let mut out = String::new();
        unsafe extern "C" fn collect(ctx: *mut c_void, t: Str) {
            unsafe { (*(ctx as *mut String)).push_str(&t.to_string_lossy()) };
        }
        let handled = enter("plugin verb", || unsafe { f(user as *mut c_void, Str::new(line), collect, &mut out as *mut String as *mut c_void) });
        if handled == 1 {
            return Some(out);
        }
    }
    None
}

/// Chat `/help` lines for plugin verbs.
pub fn verb_help() -> Vec<String> {
    lock(&VERBS).iter().filter(|v| v.1 & VERB_CHAT != 0).map(|v| if v.2.is_empty() { format!("/{}", v.0) } else { format!("/{}  {}", v.0, v.2) }).collect()
}

// ---------------------------------------------------------------------------------------------
// menu: Menu > Plugins

pub const MAX_ROWS: usize = 24;
pub const BASE: usize = 7000;
pub const FOLDER: usize = BASE;
pub const END: usize = BASE + 1 + MAX_ROWS;
pub const IDS: [usize; 1 + MAX_ROWS] = {
    let mut a = [0; 1 + MAX_ROWS];
    let mut i = 0;
    while i < a.len() {
        a[i] = BASE + i;
        i += 1;
    }
    a
};

pub fn shown(i: usize) -> bool {
    i == FOLDER || lock(&LISTED).len() > i - BASE - 1
}

pub fn label(i: usize) -> String {
    use crate::lang::tr;
    if i == FOLDER {
        let n = lock(&PLUGINS).iter().filter(|p| p.module != 0).count();
        return format!("{}: {n}  (mods\\worldsmith\\plugins)", tr("Plugins loaded"));
    }
    lock(&LISTED).get(i - BASE - 1).map(|l| l.label.clone()).unwrap_or_default()
}

pub fn help(i: usize) -> &'static str {
    if i == FOLDER {
        return "Plugin DLLs in the plugins folder load and unload with worldsmith";
    }
    lock(&LISTED).get(i.wrapping_sub(BASE + 1)).map_or("", |l| l.help)
}

pub fn activate(i: usize) -> String {
    label(i)
}

/// Menu strings the first-party plugins (Altify M.A.P, the Altify Lua Executor) translate through
/// `Api::translate`: kept in translations/*.toml although no host code shows them any more.
pub const PLUGIN_STRINGS: &[&str] = &[
    "(taken by the menu)",
    "+300 m",
    "All layers",
    "Altify M.A.P key",
    "Altify marker: not on the game's map",
    "Altify markers",
    "Arrows / WASD pan  ·  + / - zoom  ·  Tab next pin  ·  Enter card  ·  T teleport  ·  V in vehicle  ·  H +300 m  ·  L layers  ·  / search  ·  M done  ·  P pin  ·  F follow  ·  R measure  ·  G 3D  ·  Esc close",
    "Confidence",
    "Coordinates",
    "Distance",
    "Done",
    "Enter show / hide",
    "Enter: the full card",
    "Fly to pin",
    "From camera",
    "HIDDEN",
    "In vehicle",
    "L to edit",
    "Layer",
    "Layers",
    "Lua console key",
    "Mark done",
    "No locations.json beside the log: build it with map_locations.py",
    "No pin selected: Tab picks the nearest",
    "Not done",
    "Notes",
    "R again marks the second point",
    "Remove pin",
    "Source",
    "Starting the map camera...",
    "Up / Down move  ·  Enter / Space show or hide  ·  A show all  ·  Esc or L back",
    "WASD move  ·  Q / E down / up  ·  mouse or arrows look  ·  Z / C roll  ·  Shift fast  ·  + / - speed  ·  1 top-down  2 orbit  3 first-person  4 free  ·  Tab pin  ·  F fly to  ·  B back to you  ·  P pin  ·  R measure  ·  L layers  ·  / search  ·  G flat  ·  O pause  ·  Esc exit",
    "You",
    "dropped",
    "first-person",
    "following you",
    "found",
    "free flight",
    "free look",
    "game paused",
    "height",
    "interior",
    "no ground in view: 300 m ahead",
    "no",
    "not paused",
    "orbit",
    "time stopped",
    "top-down",
    "type to search  ·  Up / Down pick  ·  Enter fly to it  ·  Esc back",
    "type to search  ·  Up / Down pick  ·  Enter go to it  ·  Esc back",
    "yes",
    "your pin",
    "zoom",
];

#[cfg(test)]
mod tests {

    use super::*;

    /// Tests that bump EPOCH, flip OPEN or register plugins run one at a time: a handle made
    /// just before another test's EPOCH bump is refused, which read as a deadlock.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        lock(&SERIAL)
    }

    #[test]
    fn abi_versions() {
        assert!(compatible(ABI_VERSION));
        assert!(compatible(ABI_MAJOR << 16));
        assert!(!compatible((ABI_MAJOR + 1) << 16));
        assert!(!compatible(ABI_MAJOR << 16 | (ABI_MINOR + 1)));
        assert!(check_info(None).is_err());
        let bad = PluginInfo { abi_version: 2 << 16, size: std::mem::size_of::<PluginInfo>() as u32, name: c"x".as_ptr(), version: c"1".as_ptr(), description: std::ptr::null(), shutdown: None, unloading: None };
        assert!(check_info(Some(&bad)).unwrap_err().contains("ABI 2.0"));
        let good = PluginInfo { abi_version: ABI_VERSION, ..bad };
        assert_eq!(check_info(Some(&good)).unwrap().0, "x");
        let small = PluginInfo { size: 4, ..good };
        assert!(check_info(Some(&small)).is_err());
    }

    #[test]
    fn handles_from_an_old_load_are_refused() {
        let _serial = serial();
        let h = handle_of(3);
        assert_eq!(index_of(h), Some(3));
        EPOCH.fetch_add(1, Ordering::SeqCst);
        assert_eq!(index_of(h), None);
        assert_eq!(index_of(std::ptr::null_mut()), None);
    }

    #[test]
    fn deleting_a_ped_drops_its_outfit_and_body_records() {
        let _serial = serial();
        // handles and addresses no game hands out, so nothing else here touches them
        let (ped, other) = ([0x7E57_0001, 0x51], [0x7E57_0002, 0x52]);
        let (addr, sized, other_addr) = (0x7E57_0000_1000, 0x7E57_0000_2000, 0x7E57_0000_3000);
        crate::outfit::note_for_test(ped);
        crate::outfit::note_for_test(other);
        lock(&LOOKED).extend([(ped, addr), (other, other_addr)]);
        for a in [addr, sized, other_addr] {
            crate::bodyscale::outfit_changed(a);
        }
        forget_ped_looks(ped, Some(sized));
        assert!(!crate::outfit::tracks(ped), "outfit records of the deleted ped stayed behind");
        assert!(!crate::bodyscale::outfit_pending(addr) && !crate::bodyscale::outfit_pending(sized));
        assert!(!lock(&LOOKED).iter().any(|x| x.0 == ped));
        // another ped's records are left alone
        assert!(crate::outfit::tracks(other) && crate::bodyscale::outfit_pending(other_addr));
        assert!(lock(&LOOKED).iter().any(|x| x.0 == other));
        forget_ped_looks(other, None);
        assert!(!crate::outfit::tracks(other) && !crate::bodyscale::outfit_pending(other_addr));
        // the delete runs it for peds, before the handle's other notes go
        let src = include_str!("plugin.rs");
        let at = src.find("unsafe extern \"C\" fn api_delete_entity(").unwrap();
        let body = &src[at..at + src[at..].find("\n}").unwrap()];
        assert!(body.contains("forget_ped_looks([e0, e1], sized)"));
    }

    #[test]
    fn settings_round_trip() {
        let kv = parse_settings("key=F2\nbad line\n=x\nzoom=3=4\n");
        assert_eq!(kv, [("key".to_string(), "F2".to_string()), ("zoom".to_string(), "3=4".to_string())]);
        assert_eq!(parse_settings(&settings_text(&kv)), kv);
    }

    #[test]
    fn closed_gate_calls_nothing_and_panics_are_caught() {
        let _serial = serial();
        OPEN.store(false, Ordering::SeqCst);
        assert_eq!(enter("t", || 7), 0);
        OPEN.store(true, Ordering::SeqCst);
        assert_eq!(enter("t", || 7), 7);
        assert_eq!(enter("t", || -> i32 { panic!("boom") }), 0);
        assert_eq!(IN_FLIGHT.load(Ordering::SeqCst), 0);
        OPEN.store(false, Ordering::SeqCst);
    }

    #[test]
    fn init_can_call_back_into_the_api() {
        let _serial = serial();
        OPEN.store(true, Ordering::SeqCst);
        // index and push under one lock: tests run in parallel and push too
        let index = {
            let mut ps = lock(&PLUGINS);
            let i = ps.len();
            ps.push(Plugin { file: "t".into(), name: "t".into(), version: String::new(), description: "", module: 0, shutdown: None, unloading: None, api: new_api(handle_of(i)), overlay: Overlay::default(), key: 0, settings: Vec::new(), dead: false });
            i
        };
        let api = api_of(index);
        // what a plugin's init does: register an overlay and log, both lock PLUGINS
        unsafe extern "C" fn draw(_: *mut c_void, _: *mut Frame) -> i32 {
            0
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let a = unsafe { &*(api as *const Api) };
            let r = unsafe { (a.on_overlay)(a.handle, draw, std::ptr::null_mut()) };
            let _ = tx.send(r);
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(OK), "init deadlocked on PLUGINS");
        kill(index);
        let a = unsafe { &*(api as *const Api) };
        assert_eq!(unsafe { (a.on_overlay)(a.handle, draw, std::ptr::null_mut()) }, ERR_BAD_ARGS, "a skipped plugin registers nothing");
        OPEN.store(false, Ordering::SeqCst);
    }

    #[test]
    fn example_plugin_copies_the_abi_as_it_is() {
        // examples/hello-plugin copies the 1.0 part of `abi`: every field and type line of its
        // copy must still be in this file, so the example in docs/PLUGINS.md stays loadable
        let here = include_str!("plugin.rs");
        let example = include_str!("../../examples/hello-plugin/src/lib.rs");
        let abi = &example[example.find("pub mod abi").unwrap()..example.find("use abi::*").unwrap()];
        let mut n = 0;
        for line in abi.lines().map(str::trim).filter(|l| l.starts_with("pub ") && !l.starts_with("pub mod") && !l.starts_with("pub const ABI_MINOR")) {
            assert!(here.contains(line), "examples/hello-plugin has a line plugin.rs no longer has: {line}");
            n += 1;
        }
        assert!(n > 40, "the example's abi copy was not found ({n} lines)");
    }

    #[test]
    fn abi_1_1_keeps_1_0_plugins() {
        assert_eq!(ABI_VERSION, 1 << 16 | 9);
        assert!(compatible(1 << 16), "a 1.0 plugin still loads");
        assert!(compatible(1 << 16 | 1));
        // 1.1 fields come after every 1.0 field: a 1.0 plugin's smaller table is a prefix
        assert!(std::mem::offset_of!(Api, spawn_ped) > std::mem::offset_of!(Api, ground_z));
        assert!(std::mem::offset_of!(Api, overlay_layer) > std::mem::offset_of!(Api, nearby), "1.2 after 1.1");
        assert!(std::mem::offset_of!(Api, ped_move) > std::mem::offset_of!(Api, overlay_layer), "1.3 after 1.2");
        assert!(std::mem::offset_of!(Api, vehicle_paint) > std::mem::offset_of!(Api, ped_move), "1.4 after 1.3");
        assert!(std::mem::offset_of!(Api, ped_outfit) > std::mem::offset_of!(Api, ped_seat), "1.5 after 1.4");
        assert!(std::mem::offset_of!(Api, player_look) > std::mem::offset_of!(Api, ped_outfit), "1.6 after 1.5");
        assert!(std::mem::offset_of!(Api, ped_weapon) > std::mem::offset_of!(Api, ped_look), "1.7 after 1.6");
        assert!(std::mem::offset_of!(Api, ped_aim) > std::mem::offset_of!(Api, ped_weapon), "1.8 after 1.7");
        assert_eq!(std::mem::offset_of!(Api, ped_shoot) + std::mem::size_of::<usize>(), std::mem::size_of::<Api>(), "1.9 last");
        assert!(std::mem::offset_of!(Api, ped_shoot) > std::mem::offset_of!(Api, ped_leave));
        assert_eq!(std::mem::size_of::<Nearby>(), 40);
    }

    #[test]
    fn plugin_ped_calls_check_their_arguments() {
        let _serial = serial();
        OPEN.store(true, Ordering::SeqCst);
        // index and push under one lock: tests run in parallel and push too
        let index = {
            let mut ps = lock(&PLUGINS);
            let i = ps.len();
            ps.push(Plugin { file: "p".into(), name: "p".into(), version: String::new(), description: "", module: 0, shutdown: None, unloading: None, api: new_api(handle_of(i)), overlay: Overlay::default(), key: 0, settings: Vec::new(), dead: false });
            i
        };
        let a = unsafe { &*(api_of(index) as *const Api) };
        let mut out = [0u64; 2];
        let m = Str::new("a_m_y_test");
        unsafe {
            assert_eq!((a.spawn_ped)(a.handle, m, 0.0, 0.0, 0.0, 0.0, std::ptr::null_mut()), ERR_BAD_ARGS, "no out");
            assert_eq!((a.spawn_ped)(a.handle, m, f32::NAN, 0.0, 0.0, 0.0, out.as_mut_ptr()), ERR_BAD_ARGS, "NaN position");
            assert_eq!((a.spawn_ped)(a.handle, Str::new("bad name!"), 0.0, 0.0, 0.0, 0.0, out.as_mut_ptr()), ERR_BAD_ARGS, "bad model");
            assert_eq!((a.spawn_ped)(std::ptr::null_mut(), m, 0.0, 0.0, 0.0, 0.0, out.as_mut_ptr()), ERR_BAD_ARGS, "bad handle");
        }
        // only peds this plugin spawned can be deleted, moved or animated
        let pos = [1.0f32, 2.0, 3.0];
        unsafe {
            assert_eq!((a.delete_entity)(a.handle, 5, 6), ERR_BAD_ARGS);
            assert_eq!((a.spawn_vehicle)(a.handle, 0, 0.0, 0.0, 0.0, 0.0, out.as_mut_ptr()), ERR_BAD_ARGS, "no model");
            assert_eq!((a.spawn_vehicle)(a.handle, 7, 0.0, f32::INFINITY, 0.0, 0.0, out.as_mut_ptr()), ERR_BAD_ARGS, "bad position");
            assert_eq!((a.place_entity)(a.handle, 5, 6, pos.as_ptr(), 0.0, std::ptr::null()), ERR_BAD_ARGS);
            assert_eq!((a.ped_action)(a.handle, 5, 6, Str::new("wave"), None, std::ptr::null_mut()), ERR_BAD_ARGS);
        }
        lock(&PEDS).push((index, [5, 6], false));
        lock(&PEDS).push((index, [8, 9], true));
        let nan = [f32::NAN, 0.0, 0.0];
        unsafe {
            assert_eq!((a.place_entity)(a.handle, 5, 6, std::ptr::null(), 0.0, std::ptr::null()), ERR_BAD_ARGS, "no position");
            assert_eq!((a.place_entity)(a.handle, 5, 6, nan.as_ptr(), 0.0, std::ptr::null()), ERR_BAD_ARGS, "NaN position");
            assert_eq!((a.place_entity)(a.handle, 5, 6, pos.as_ptr(), 0.0, nan.as_ptr()), ERR_BAD_ARGS, "NaN velocity");
            assert_eq!((a.place_entity)(a.handle, 5, 6, pos.as_ptr(), 0.0, std::ptr::null()), ERR_WRONG_THREAD, "script thread only");
            assert_eq!((a.ped_action)(a.handle, 5, 6, Str::new("wave; rm"), None, std::ptr::null_mut()), ERR_BAD_ARGS, "bad action name");
            assert_eq!((a.ped_action)(a.handle, 8, 9, Str::new("wave"), None, std::ptr::null_mut()), ERR_BAD_ARGS, "a vehicle plays no action");
            assert_eq!((a.ped_move)(a.handle, 8, 9, pos.as_ptr(), 1.0, 0.0), ERR_BAD_ARGS, "a vehicle does not walk");
            assert_eq!((a.ped_move)(a.handle, 5, 6, pos.as_ptr(), 4.0, 0.0), ERR_BAD_ARGS, "pace out of range");
            assert_eq!((a.ped_move)(a.handle, 5, 6, nan.as_ptr(), 1.0, 0.0), ERR_BAD_ARGS, "NaN target");
            assert_eq!((a.ped_move)(a.handle, 5, 6, std::ptr::null(), 1.0, 0.0), ERR_BAD_ARGS, "no target");
            assert_eq!((a.ped_move)(a.handle, 5, 6, pos.as_ptr(), 1.0, 90.0), OK);
            assert_eq!((a.ped_move)(a.handle, 5, 6, pos.as_ptr(), 2.0, 90.0), OK);
            assert_eq!((a.ped_seat)(a.handle, 8, 9, 5, 6, -1), ERR_BAD_ARGS, "ped and vehicle swapped");
            assert_eq!((a.ped_seat)(a.handle, 5, 6, 8, 9, 9), ERR_BAD_ARGS, "no such seat");
            assert_eq!((a.ped_seat)(a.handle, 5, 6, 8, 9, -1), OK);
            assert_eq!((a.set_vehicle_paint)(a.handle, 5, 6, 7), ERR_BAD_ARGS, "a ped has no paint");
            assert_eq!((a.set_vehicle_paint)(a.handle, 8, 9, 0), ERR_BAD_ARGS, "no paint given");
            assert_eq!((a.ped_outfit)(a.handle, 8, 9, 7), ERR_BAD_ARGS, "a vehicle wears no outfit");
            assert_eq!((a.ped_outfit)(a.handle, 5, 6, 0), ERR_BAD_ARGS, "no outfit given");
            assert_eq!((a.ped_look)(a.handle, 8, 9, Str::new("S=")), ERR_BAD_ARGS, "a vehicle has no look");
            assert_eq!((a.ped_weapon)(a.handle, 8, 9, 1), ERR_BAD_ARGS, "a vehicle holds no weapon");
            assert_eq!((a.ped_weapon)(a.handle, 5, 6, 0x1234), OK);
            assert_eq!((a.ped_aim)(a.handle, 8, 9, pos.as_ptr(), 0), ERR_BAD_ARGS, "a vehicle does not aim");
            assert_eq!((a.ped_aim)(a.handle, 5, 6, nan.as_ptr(), 0), ERR_BAD_ARGS, "NaN aim");
            assert_eq!((a.ped_aim)(a.handle, 5, 6, pos.as_ptr(), 2), ERR_BAD_ARGS, "fire is 0 or 1");
            assert_eq!((a.ped_aim)(a.handle, 5, 6, pos.as_ptr(), 1), OK);
            assert_eq!(lock(&AIMS).iter().find(|x| x.0 == [5, 6]).map(|x| x.2), Some(true));
            assert_eq!((a.ped_aim)(a.handle, 5, 6, std::ptr::null(), 0), OK, "stop aiming");
            assert!(!lock(&AIMS).iter().any(|x| x.0 == [5, 6]));
            assert_eq!((a.ped_leave)(a.handle, 8, 9), ERR_BAD_ARGS, "a vehicle does not get out");
            assert_eq!((a.ped_leave)(a.handle, 5, 6), OK);
            // shots: only this plugin's peds, a finite point, a few waiting at most
            let at = [1.0f32, 2.0, 3.0];
            assert_eq!((a.ped_shoot)(a.handle, 8, 9, at.as_ptr()), ERR_BAD_ARGS, "a vehicle does not shoot");
            assert_eq!((a.ped_shoot)(a.handle, 5, 6, std::ptr::null()), ERR_BAD_ARGS);
            assert_eq!((a.ped_shoot)(a.handle, 5, 6, [f32::NAN, 0.0, 0.0].as_ptr()), ERR_BAD_ARGS);
            for _ in 0..MAX_SHOTS_WAITING {
                assert_eq!((a.ped_shoot)(a.handle, 5, 6, at.as_ptr()), OK);
            }
            assert_eq!((a.ped_shoot)(a.handle, 5, 6, at.as_ptr()), 0, "no endless queue");
            lock(&PED_SHOTS).clear();
            assert_eq!((a.ped_look)(a.handle, 5, 6, Str::new("X=1")), ERR_BAD_ARGS, "unknown part");
            assert_eq!((a.ped_look)(a.handle, 5, 6, Str::new("K=zz:1")), ERR_BAD_ARGS, "bad kit");
        }
        assert_eq!(lock(&PED_MOVES).iter().filter(|m| m.0 == [5, 6]).map(|m| m.2).collect::<Vec<_>>(), [2.0], "the latest order replaces the waiting one");
        unsafe {
        }
        assert!(owns_ped(index, [5, 6]) && !owns_ped(index + 1, [5, 6]));
        kill(index);
        assert!(!owns_ped(index, [5, 6]), "a dropped plugin's peds are forgotten");
        OPEN.store(false, Ordering::SeqCst);
    }

    #[test]
    fn nearby_keeps_the_nearest_in_range() {
        let e = |d: f32| Nearby { dist: d, ..Nearby::default() };
        let got: Vec<f32> = nearest(vec![e(50.0), e(5.0), e(f32::NAN), e(500.0), e(20.0)], 100.0, 2).iter().map(|n| n.dist).collect();
        assert_eq!(got, [5.0, 20.0]);
        let mut out = [Nearby::default(); 4];
        let a = new_api(std::ptr::null_mut());
        assert_eq!(unsafe { (a.nearby)(a.handle, 0, 0.0, 0.0, 0.0, 10.0, out.as_mut_ptr(), 4) }, ERR_BAD_ARGS, "bad handle");
    }

    #[test]
    fn huds_layer_over_the_menu_picture() {
        // a 4 x 2 client, the menu's 2 x 1 picture at (1, 1)
        let base = [0xff00_00ffu32, 0x8000_0080];
        let hud = Arc::new(vec![0, 0xffff_ffff, 0, 0, 0, 0, 0x8080_0000, 0]);
        let out = compose(4, 2, Some((1, 1, 2, 1, &base)), &[hud]);
        assert_eq!(out[1], 0xffff_ffff, "opaque HUD pixel");
        assert_eq!(out[5], 0xff00_00ff, "menu pixel where the HUD is clear");
        // half red over half blue: premultiplied source over
        assert_eq!(out[6], 0xbf80_003f);
        assert_eq!(out[0], 0, "clear stays clear");
        let wrong = Arc::new(vec![0xffff_ffff; 3]);
        assert_eq!(compose(4, 2, None, &[wrong]), vec![0; 8], "a HUD of another size is skipped");
        let off = compose(2, 1, Some((1, 0, 2, 1, &base)), &[]);
        assert_eq!(off, [0, 0xff00_00ff], "clipped at the edge");
    }

    #[test]
    fn an_unchanged_hud_frame_is_not_composed_again() {
        // one test drives LAST: other tests use compose only
        let hud = Arc::new(vec![0u32, 0xffff_ffff, 0, 0, 0, 0, 0, 0]);
        let base = [0xff00_00ffu32, 0x8000_0080];
        let a = compose_shared(4, 2, Some((1, 1, 2, 1, &base)), std::slice::from_ref(&hud));
        let b = compose_shared(4, 2, Some((1, 1, 2, 1, &base.clone())), std::slice::from_ref(&hud));
        assert!(Arc::ptr_eq(&a, &b), "same inputs: the same picture");
        assert_eq!(*a, compose(4, 2, Some((1, 1, 2, 1, &base)), std::slice::from_ref(&hud)));
        let moved = compose_shared(4, 2, Some((0, 1, 2, 1, &base)), std::slice::from_ref(&hud));
        assert!(!Arc::ptr_eq(&a, &moved) && moved[4] == 0xff00_00ff, "the menu picture moved");
        let other = [0xff00_ff00u32, 0x8000_0080];
        let c = compose_shared(4, 2, Some((0, 1, 2, 1, &other)), std::slice::from_ref(&hud));
        assert_eq!(c[4], 0xff00_ff00, "new menu pixels");
        let redrawn = Arc::new((*hud).clone());
        let d = compose_shared(4, 2, Some((0, 1, 2, 1, &other)), std::slice::from_ref(&redrawn));
        assert!(!Arc::ptr_eq(&c, &d), "a HUD that drew again is composed again");
        let e = compose_shared(4, 2, Some((0, 1, 2, 1, &other)), &[]);
        assert_eq!(e[1], 0, "the HUD gone");
    }

    /// cargo test --release -- --ignored --nocapture hud_frame_cost: one overlay tick with a
    /// plugin HUD layer at 3840 x 2160 and the speedometer, nothing changed since the last tick.
    #[test]
    #[ignore]
    fn hud_frame_cost() {
        let (w, h) = (3840, 2160);
        let mut px = vec![0u32; (w * h) as usize];
        for y in 100..140 {
            for x in 1800..2040 {
                px[(y * w + x) as usize] = 0xc020_2020;
            }
        }
        let hud = Arc::new(px);
        let gauge = vec![0x8010_1010u32; 300 * 300];
        let base = Some((3400, 1700, 300, 300, &gauge[..]));
        let huds = [hud];
        let t = std::time::Instant::now();
        let mut last = Arc::new(compose(w, h, base, &huds));
        for _ in 0..10 {
            let f = Arc::new(compose(w, h, base, &huds));
            assert!(*f == *last);
            last = f;
        }
        let before = t.elapsed().as_secs_f64() * 100.0;
        let mut last = compose_shared(w, h, base, &huds);
        let t = std::time::Instant::now();
        for _ in 0..10 {
            let f = compose_shared(w, h, base, &huds);
            assert!(Arc::ptr_eq(&f, &last) || *f == *last);
            last = f;
        }
        let now = t.elapsed().as_secs_f64() * 100.0;
        println!("4K HUD frame, nothing changed: {before:.2} ms before (compose + compare), {now:.3} ms now");
    }

    #[test]
    fn a_hud_does_not_take_the_screen() {
        let _serial = serial();
        OPEN.store(true, Ordering::SeqCst);
        let index = {
            let mut ps = lock(&PLUGINS);
            let i = ps.len();
            ps.push(Plugin { file: "hud".into(), name: "hud".into(), version: String::new(), description: "", module: 0, shutdown: None, unloading: None, api: new_api(handle_of(i)), overlay: Overlay::default(), key: 0, settings: Vec::new(), dead: false });
            i
        };
        let a = unsafe { &*(api_of(index) as *const Api) };
        unsafe extern "C" fn draw(_: *mut c_void, _: *mut Frame) -> i32 {
            0
        }
        unsafe {
            (a.on_overlay)(a.handle, draw, std::ptr::null_mut());
            (a.overlay_layer)(a.handle, OVERLAY_HUD);
        }
        assert_eq!(ui_state_for(None) & UI_OTHER_OVERLAY, 0, "others still own the screen");
        assert!(render(64, 64).is_none(), "not a full overlay");
        unsafe { (a.overlay_layer)(a.handle, OVERLAY_FULL) };
        assert_ne!(ui_state_for(None) & UI_OTHER_OVERLAY, 0);
        unsafe { (a.overlay_layer)(a.handle, OVERLAY_HIDDEN) };
        kill(index);
        OPEN.store(false, Ordering::SeqCst);
    }

    #[test]
    fn a_deleted_ped_leaves_no_order_or_note_behind() {
        let (ped, car, other) = ([7u64, 1], [8u64, 1], [9u64, 1]);
        queue_move((ped, [0.0; 3], 1.0, 0.0));
        queue_move((other, [0.0; 3], 1.0, 0.0));
        lock(&PED_WEAPONS).push((ped, 5));
        lock(&ARMED).push(ped);
        lock(&PED_SEATS).push((ped, car, 0));
        lock(&PED_SEATS).push((other, car, 1));
        lock(&AIMS).push((ped, [1.0; 3], true));
        lock(&PED_AIM_Q).push(ped);
        lock(&PED_LEAVES).push(ped);
        forget_entity(ped);
        assert!(lock(&PED_MOVES).iter().all(|m| m.0 != ped) && lock(&PED_MOVES).iter().any(|m| m.0 == other), "the others keep theirs");
        assert!(!lock(&PED_WEAPONS).iter().any(|m| m.0 == ped) && !lock(&ARMED).contains(&ped), "a new ped with the handle is not taken for armed");
        assert!(!lock(&AIMS).iter().any(|m| m.0 == ped) && !lock(&PED_AIM_Q).contains(&ped) && !lock(&PED_LEAVES).contains(&ped));
        assert_eq!(lock(&PED_SEATS).len(), 1);
        // the car goes: nobody is still told to sit in it
        forget_entity(car);
        assert!(lock(&PED_SEATS).is_empty());
        forget_entity(other);
    }

    #[test]
    fn a_shot_waits_until_the_aiming_task_has_had_time_to_aim() {
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let (a, b, c) = ([1u64, 1], [2u64, 2], [3u64, 3]);
        let p = [0.0f32; 3];
        // a: aiming for a second; b: its aiming task was given this batch; c: not aiming
        let age = |e: [u64; 2]| if e == a { Some(Duration::from_secs(1)) } else if e == b { Some(Duration::ZERO) } else { None };
        let q = vec![(a, p, at(900)), (a, p, at(950)), (b, p, at(990)), (c, p, at(990))];
        let (fire, keep, held, dropped) = shots_for_batch(q, at(1000), age);
        assert_eq!(fire.iter().map(|s| s.0).collect::<Vec<_>>(), [a], "one shot per ped per batch, only from the ped that aims");
        assert_eq!(fire[0].2, at(900), "the oldest first");
        assert_eq!(keep.iter().map(|s| s.0).collect::<Vec<_>>(), [a, b, c], "the rest wait: nothing is told to a task that cannot fire yet");
        assert_eq!((held, dropped), (2, 0));
        // b's task has run long enough a little later; c never aimed and its shot is dropped in the end
        let age = |e: [u64; 2]| if e == c { None } else { Some(SHOT_SETTLE) };
        let (fire, keep, _, dropped) = shots_for_batch(keep, at(1000) + SHOT_SETTLE, age);
        assert_eq!(fire.iter().map(|s| s.0).collect::<Vec<_>>(), [a, b]);
        assert_eq!((keep.len(), dropped), (1, 0));
        let (fire, keep, _, dropped) = shots_for_batch(keep, at(990) + SHOT_KEEP + Duration::from_millis(1), age);
        assert!(fire.is_empty() && keep.is_empty());
        assert_eq!(dropped, 1, "no shot waits for ever");
    }

    #[test]
    fn a_batch_knows_whose_aiming_task_it_gives_again() {
        let (a, b, c, d) = ([1u64, 1], [2u64, 2], [3u64, 3], [4u64, 4]);
        let aims = [(a, [0.0f32; 3], true), (b, [0.0; 3], false), (c, [0.0; 3], false)];
        // a moves while aiming; b's aim changed and it stands; c's aim changed while it walks
        // (its next move order carries the aim); d moves and does not aim
        let moves: Vec<PedMove> = vec![(a, [0.0; 3], 1.0, 0.0), (d, [0.0; 3], 1.0, 0.0)];
        assert_eq!(aim_tasked_by(&moves, &[a, b, c, d], &aims, &[c]), [a, b]);
        assert!(aim_tasked_by(&[], &[], &aims, &[]).is_empty(), "no order: the tasks run on");
    }

    #[test]
    fn looks_parse_strictly() {
        assert_eq!(parse_look("S=7444/5555;K=1a:2,ff:0"), Ok((Some("7444/5555".into()), Some(vec![(0x1a, 2), (0xff, 0)]))));
        assert_eq!(parse_look("K="), Ok((None, Some(vec![]))), "no clothes at all");
        assert_eq!(parse_look("S="), Ok((Some(String::new()), None)), "sizes cleared");
        assert!(parse_look("S=../x").is_err());
        assert!(parse_look(&format!("K={}", vec!["1:1"; MAX_KITS + 1].join(","))).is_err());
        assert!(parse_look(&"S=1".repeat(1000)).is_err());
    }

    #[test]
    fn model_names_are_checked() {
        assert_eq!(model_key(""), None);
        assert_eq!(model_key("a b"), None);
        assert_eq!(model_key("../x"), None);
        assert_eq!(model_key(&"a".repeat(65)), None);
        assert_eq!(model_key("3fdca8bfd9f800ae"), Some(0x3fdc_a8bf_d9f8_00ae));
    }

    #[test]
    fn a_missing_dll_fails_fast() {
        let t0 = Instant::now();
        assert!(matches!(open_within(std::path::Path::new("C:/no/such/plugin.dll"), 0, Duration::from_secs(5)), Opened::Failed(_)));
        assert!(t0.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn menu_ids_and_rows() {
        assert!(crate::events::END <= BASE && END <= 8000);
        assert!(shown(FOLDER));
        assert!(!shown(BASE + 1) || !lock(&LISTED).is_empty());
    }
}
