// A minimal worldsmith plugin: logs one line when it loads and adds the chat command /hello.
//
// Build: cargo build --release (in this folder). Copy target\release\hello_plugin.dll into the
// plugins folder next to worldsmith.log, then reload the core or restart the game.
//
// The `abi` module below is the 1.0 part of `abi` in worldsmith's core/src/plugin.rs, copied
// field for field. A 1.9 host accepts a 1.0 plugin: minor versions only add fields at the end of
// `Api`, so a plugin that needs a newer call copies more of the table and raises ABI_MINOR.

#![allow(clippy::missing_safety_doc)]

pub mod abi {
    use std::ffi::{c_char, c_void};

    pub const ABI_MAJOR: u32 = 1;
    pub const ABI_MINOR: u32 = 0;
    pub const ABI_VERSION: u32 = ABI_MAJOR << 16 | ABI_MINOR;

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

    pub type Sink = unsafe extern "C" fn(ctx: *mut c_void, text: Str);
    pub type TickFn = unsafe extern "C" fn(user: *mut c_void);
    pub type DrawFn = unsafe extern "C" fn(user: *mut c_void, frame: *mut Frame) -> i32;
    pub type KeyFn = unsafe extern "C" fn(user: *mut c_void, vk: u32, down: i32, alt: i32) -> i32;
    pub type VerbFn = unsafe extern "C" fn(user: *mut c_void, line: Str, sink: Sink, sink_ctx: *mut c_void) -> i32;
    pub type NativeDone = unsafe extern "C" fn(user: *mut c_void, ok: i32, ret: *const u64);
    pub type ReplyFn = unsafe extern "C" fn(user: *mut c_void, text: Str);
    pub type ShutdownFn = unsafe extern "C" fn();

    pub const VERB_CHAT: u32 = 1;
    pub const VERB_DEVCMD: u32 = 2;
    pub const OK: i32 = 1;

    #[repr(C)]
    pub struct Frame {
        pub hdc: *mut c_void,
        pub bits: *mut u32,
        pub width: i32,
        pub height: i32,
        pub client_w: i32,
        pub client_h: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Player {
        pub ped: u64,
        pub vehicle: u64,
        pub pos: [f32; 3],
    }

    #[repr(C)]
    pub struct PluginInfo {
        pub abi_version: u32,
        pub size: u32,
        pub name: *const c_char,
        pub version: *const c_char,
        pub description: *const c_char,
        pub shutdown: Option<ShutdownFn>,
        pub unloading: Option<ShutdownFn>,
    }

    #[repr(C)]
    pub struct Api {
        pub abi_version: u32,
        pub size: u32,
        pub handle: *mut c_void,
        pub host_version: *const c_char,

        pub log: unsafe extern "C" fn(h: *mut c_void, text: Str),
        pub native: unsafe extern "C" fn(h: *mut c_void, id: u64, args: *const u64, argc: u32, out: *mut u64) -> i32,
        pub native_async: unsafe extern "C" fn(h: *mut c_void, id: u64, args: *const u64, argc: u32, done: Option<NativeDone>, user: *mut c_void) -> i32,
        pub on_script_thread: unsafe extern "C" fn() -> i32,
        pub on_tick: unsafe extern "C" fn(h: *mut c_void, f: TickFn, user: *mut c_void) -> i32,
        pub on_overlay: unsafe extern "C" fn(h: *mut c_void, f: DrawFn, user: *mut c_void) -> i32,
        pub overlay_visible: unsafe extern "C" fn(h: *mut c_void, on: i32),
        pub request_redraw: unsafe extern "C" fn(h: *mut c_void),
        pub on_key: unsafe extern "C" fn(h: *mut c_void, f: KeyFn, user: *mut c_void) -> i32,
        pub add_verb: unsafe extern "C" fn(h: *mut c_void, verb: Str, flags: u32, help: Str, f: VerbFn, user: *mut c_void) -> i32,
        pub setting_get: unsafe extern "C" fn(h: *mut c_void, key: Str, sink: Sink, ctx: *mut c_void) -> i32,
        pub setting_set: unsafe extern "C" fn(h: *mut c_void, key: Str, value: Str) -> i32,
        pub data_dir: unsafe extern "C" fn(h: *mut c_void, sink: Sink, ctx: *mut c_void),
        pub player: unsafe extern "C" fn(h: *mut c_void, out: *mut Player) -> i32,
        pub teleport: unsafe extern "C" fn(h: *mut c_void, x: f32, y: f32, z: f32, in_vehicle: i32, sink: Option<Sink>, ctx: *mut c_void) -> i32,
        pub teleport_async: unsafe extern "C" fn(h: *mut c_void, x: f32, y: f32, z: f32, in_vehicle: i32, done: Option<ReplyFn>, user: *mut c_void) -> i32,
        pub run_line: unsafe extern "C" fn(h: *mut c_void, kind: u32, line: Str, sink: Option<Sink>, ctx: *mut c_void) -> i32,
        pub run_line_async: unsafe extern "C" fn(h: *mut c_void, kind: u32, line: Str, done: Option<ReplyFn>, user: *mut c_void) -> i32,
        pub translate: unsafe extern "C" fn(h: *mut c_void, text: Str, sink: Sink, ctx: *mut c_void),
        pub say: unsafe extern "C" fn(h: *mut c_void, text: Str),
        pub ui_state: unsafe extern "C" fn(h: *mut c_void) -> u32,
        pub claim_key: unsafe extern "C" fn(h: *mut c_void, vk: u32) -> i32,
        pub key_taken: unsafe extern "C" fn(h: *mut c_void, vk: u32) -> i32,
        pub font: unsafe extern "C" fn(h: *mut c_void, sink: Sink, ctx: *mut c_void),
        pub ground_z: unsafe extern "C" fn(h: *mut c_void, x: f32, y: f32, from_z: f32, out: *mut f32) -> i32,
    }
}

use abi::*;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

/// The host's table, kept from init until shutdown.
static API: AtomicPtr<Api> = AtomicPtr::new(std::ptr::null_mut());

struct Info(PluginInfo);
// the pointers in it are static strings
unsafe impl Sync for Info {}

static INFO: Info = Info(PluginInfo {
    abi_version: ABI_VERSION,
    size: size_of::<PluginInfo>() as u32,
    name: c"Hello".as_ptr(),
    version: c"0.1.0".as_ptr(),
    description: c"Example plugin: /hello".as_ptr(),
    shutdown: Some(shutdown),
    unloading: None,
});

/// Whether this plugin can use the host's table: same major version, a minor at least ours, and
/// a table at least as long as the one this plugin reads.
pub fn host_ok(abi_version: u32, size: u32) -> bool {
    abi_version >> 16 == ABI_MAJOR && (abi_version & 0xffff) >= ABI_MINOR && size as usize >= size_of::<Api>()
}

/// What /hello answers.
pub fn reply_to(line: &str) -> String {
    let name = line.split_whitespace().nth(1).unwrap_or("there");
    format!("hello {name}, from a plugin")
}

unsafe extern "C" fn on_hello(_user: *mut c_void, line: Str, sink: Sink, sink_ctx: *mut c_void) -> i32 {
    let line = unsafe { line.to_string_lossy() };
    let out = reply_to(&line);
    unsafe { sink(sink_ctx, Str::new(&out)) };
    1
}

unsafe extern "C" fn shutdown() {
    // nothing to join: this plugin starts no thread
    API.store(std::ptr::null_mut(), Ordering::Release);
}

/// The one symbol the host looks for. Return null to refuse the host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn worldsmith_plugin_init(api: *const Api) -> *const PluginInfo {
    let Some(a) = (unsafe { api.as_ref() }) else { return std::ptr::null() };
    if !host_ok(a.abi_version, a.size) {
        return std::ptr::null();
    }
    API.store(api as *mut Api, Ordering::Release);
    unsafe {
        (a.log)(a.handle, Str::new("hello plugin loaded"));
        (a.add_verb)(a.handle, Str::new("hello"), VERB_CHAT, Str::new("/hello [name]: a greeting from the example plugin"), on_hello, std::ptr::null_mut());
    }
    &INFO.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_newer_minor_hosts_only_with_the_same_major() {
        let n = size_of::<Api>() as u32;
        assert!(host_ok(1 << 16 | 9, n + 64), "a 1.9 host with a longer table");
        assert!(host_ok(1 << 16, n));
        assert!(!host_ok(2 << 16, n), "another major");
        assert!(!host_ok(1 << 16, n - 8), "a table shorter than ours");
    }

    #[test]
    fn hello_answers() {
        assert_eq!(reply_to("hello"), "hello there, from a plugin");
        assert_eq!(reply_to("hello Lucia"), "hello Lucia, from a plugin");
    }
}
