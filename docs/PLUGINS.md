# Plugins

A plugin is a Windows DLL that the trainer loads next to its own core. Plugins can add chat commands, run code every game frame, call game natives, draw an overlay and read keys.

## Plugins by Altify

| Plugin | What it adds | Repository |
|---|---|---|
| Altify MP | Play with other people: `/host`, `/join`, `/leave`, `/players` and more. | [Altify-Developing/altify-mp](https://github.com/Altify-Developing/altify-mp) |
| Altify M.A.P | A map overlay with places to teleport to (`/map`). | [Altify-Developing/altify-map](https://github.com/Altify-Developing/altify-map) |
| Altify Lua Executor | A Lua console and `/lua`, `/luarun`, `/luastop`, `/luaconsole`. | [Altify-Developing/altify-lua](https://github.com/Altify-Developing/altify-lua) |

See [FEATURES.md](FEATURES.md) for what has been tested.

## Installing a plugin

1. Find the folder that holds `worldsmith.log`: the trainer's data folder, the same for every launcher. It is `%WORLDSMITH_DATA_DIR%` if that variable is set, else `%LOCALAPPDATA%\worldsmith` (the usual case), else `%USERPROFILE%\AppData\LocalLow\worldsmith`, else a `worldsmith` folder next to the trainer's DLL. See [INSTALL.md](../INSTALL.md#the-trainers-data-folder).
2. Make a `plugins` folder in it if there is none.
3. Copy the plugin's `.dll` into `plugins`.
4. Start the game, or reload the trainer core.

Menu > Plugins shows "Plugins loaded: N" and one row per plugin with its name, version and description. A plugin that refused to load shows "not loaded" and the reason.

## How loading works

- Every `.dll` file directly in `plugins` is loaded (not subfolders), in name order, at most 24.
- Plugins load once the player has been in the world for about 10 seconds, after the settings load.
- The trainer calls the DLL's `worldsmith_plugin_init`. It has 5 seconds to return. A plugin that panics, times out or returns null is not loaded.
- A plugin keeps its own settings in `plugins\<file name>.settings.txt`.
- On unload (closing the game, unloading the trainer, or a core hot swap) each plugin first gets `unloading`, then the trainer waits up to 5 seconds for calls in flight, then calls `shutdown` and frees the DLL.
- There is no plugin hot reload of its own. A core reload unloads every plugin and loads the folder again. The DLLs are locked while loaded: to replace one, close the game or reload the core.

## API version

The API is a C table of functions (`abi::Api` in `core/src/plugin.rs`).

- The current version is **1.9** (`ABI_MAJOR = 1`, `ABI_MINOR = 9`, `ABI_VERSION = 1 << 16 | 9`).
- The trainer loads a plugin built for the same major version and a minor version not newer than its own. A plugin built for 1.0 loads on a 1.9 trainer.
- Minor versions only add functions at the end of the table. A plugin should check that the table is at least as long as the part it uses (`api.size`).
- There is no SDK crate. Each plugin copies the `abi` module from `core/src/plugin.rs` into its own source and keeps it in step.

What the table offers, by version:

- 1.0: log, natives (on the script thread or queued), per frame tick, overlay, keys, chat and devcmd commands, settings, data folder, player position, teleport, run a chat or devcmd line, translate, chat line, UI state, key claims, font, ground height.
- 1.1: spawn and delete people and vehicles, place them, play an action on a person, find nearby people or vehicles.
- 1.2: overlay layer. 1.3: move a person. 1.4: vehicle paint and seats. 1.5: outfits. 1.6: looks. 1.7: weapons. 1.8: aiming and leaving a vehicle. 1.9: shooting.

Rules that matter:

- Natives may only be called from inside a tick (`on_tick`) or a `native_async` callback, on the game's script thread.
- Chat commands run on the trainer's worker thread. Write the answer through the `sink` you are given and return 1, or return 0 to let others try.
- Release builds of the trainer keep only log lines that look like errors ("error", "fail", "could not", "refused", "panic"). A plain log line shows only in dev mode (a `worldsmith.dev` file next to the loader).
- Catch your own panics and join your own threads in `shutdown`: the DLL is unmapped right after.

## A minimal plugin

The example in [`examples/hello-plugin`](../examples/hello-plugin) logs one line when it loads and adds `/hello [name]`. It copies the 1.0 part of the table, so it loads on any 1.x trainer. A test in `core/src/plugin.rs` fails if the example's copy of the table no longer matches the trainer.

`Cargo.toml`:

```toml
[package]
name = "hello-plugin"
version = "0.1.0"
edition = "2024"

[workspace]

[lib]
crate-type = ["cdylib", "rlib"]

[profile.release]
panic = "unwind"
```

The heart of `src/lib.rs` (the `abi` module is in the example file):

```rust
use abi::*;
use std::ffi::c_void;

struct Info(PluginInfo);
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

unsafe extern "C" fn on_hello(_user: *mut c_void, line: Str, sink: Sink, sink_ctx: *mut c_void) -> i32 {
    let out = reply_to(&unsafe { line.to_string_lossy() });
    unsafe { sink(sink_ctx, Str::new(&out)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn worldsmith_plugin_init(api: *const Api) -> *const PluginInfo {
    let Some(a) = (unsafe { api.as_ref() }) else { return std::ptr::null() };
    if !host_ok(a.abi_version, a.size) {
        return std::ptr::null();
    }
    unsafe {
        (a.log)(a.handle, Str::new("hello plugin loaded"));
        (a.add_verb)(a.handle, Str::new("hello"), VERB_CHAT, Str::new("/hello [name]: a greeting"), on_hello, std::ptr::null_mut());
    }
    &INFO.0
}
```

Build it with `cargo build --release` in `examples/hello-plugin` and copy `target\release\hello_plugin.dll` into the `plugins` folder. The example builds and its unit tests pass; it has not been loaded in the game.

For a larger plugin with a safe wrapper around the table, read `src/ws_api.rs` in the altify-lua repository.
