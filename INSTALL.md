# Installing wstrainer-expanded

This page is for players. It covers the trainer and its three plugins: what you need, where each
file goes, how to update, how to remove, and how to report a bug.

No game files are in this repository or in any release: not the game, not its data, not lists
taken from it. You bring your own copy of the game.

## What you need

1. **Your own copy of the game**, installed and working.
2. **An emulator build (launcher) the trainer supports**: Darner, VIctory and the launchers built on
   it (VIctory-NVIDIA, ReVictory), Larp, or CNF Larp and the other larp builds (LarpCity,
   larp-amd). Start the game with it once before you install, so its folders exist.
3. **The trainer**: the `worldsmith-….zip` from the
   [Releases page](https://github.com/Altify-Developing/wstrainer-expanded/releases). It holds
   `worldsmith.dll`, `winmm.dll` (the same trainer under the name larp builds load), `Install.cmd`,
   `Uninstall.cmd`, `README.txt`, `NOTICE.md`, `LICENSE` and `THIRD-PARTY.md`.

   The zip carries no data lists made from the game (model names, vehicle names, liveries,
   wardrobe, prop and emote lists and the like), because they cannot be published. Menus and
   commands that pick from those lists show nothing or say the list is missing; the rest works.
4. **Plugins, if you want them** (each is one DLL, from its own Releases page):

   | Plugin | File | What it adds |
   |---|---|---|
   | [Altify MP](https://github.com/Altify-Developing/altify-mp) | `altify_mp.dll` | Multiplayer: `/host`, `/join` |
   | [Altify M.A.P](https://github.com/Altify-Developing/altify-map) | `altify_map.dll` | The F2 map with a 3D mode |
   | [Altify Lua Executor](https://github.com/Altify-Developing/altify-lua) | `altify_lua.dll` | Lua scripts and the F4 Lua console |

Back up your saves before you start (in Darner: F1 > PAGE > TOOLS > EXPORT SAVE). The trainer
blocks game saves by default (Story > Block game saves), but keep a backup anyway.

## Install the trainer

Close the game first.

**Darner, VIctory and its forks, Larp:** unzip, then double-click `Install.cmd`. It copies
`worldsmith.dll` into the `mods` folder of every launcher it finds and prints `[OK]` with the path.
By hand, copy `worldsmith.dll` into (make `mods` if it is missing):

| Launcher | Folder |
|---|---|
| Darner | `%LOCALAPPDATA%\darner\mods\` |
| VIctory and its forks | `%LOCALAPPDATA%\victory\mods\` (ReVictory: `%LOCALAPPDATA%\revictory\mods\`) |
| Larp | `%LOCALAPPDATA%\larp\mods\` |

**CNF Larp and other larp builds:** drag your larp folder (the one with `series-x.cmd` and `bin`)
onto `Install.cmd`. It puts `worldsmith.dll` in the build's own `mods` folder if it has one, in
`DLL_Loader\dlls` if VI-DLL-Loader is installed, and otherwise `winmm.dll` next to `larp.exe`. It
never replaces a `winmm.dll` that is not the trainer's. On Linux (Wine or Proton) set
`WINEDLLOVERRIDES="winmm=n,b"`.

Start the game and press **F8** (controller: RB + D-pad left). The menu opens at the top left.

## The trainer's data folder

The trainer keeps its settings, its log and its plugins in one folder, the same for every
launcher. It is the folder that holds `worldsmith.log`. The loader picks it in this order
(`loader/src/lib.rs`, `data_dir`):

1. the folder in the environment variable `WORLDSMITH_DATA_DIR`, if it is set;
2. `%LOCALAPPDATA%\worldsmith`, if it can be written (the usual case);
3. `%USERPROFILE%\AppData\LocalLow\worldsmith`, if it can be written;
4. a `worldsmith` folder next to the trainer's DLL.

(Developers only: with a file `worldsmith.dev` next to the trainer's DLL, the DLL's own folder is
used.)

To find it: paste `%LOCALAPPDATA%\worldsmith` into the File Explorer address bar. If there is no
`worldsmith.log` there, search your launcher's folders for `worldsmith.log`.

What is in it:

| File or folder | What it is |
|---|---|
| `worldsmith.log` | the log (see [Logs](#logs)) |
| `settings.txt` | your menu settings |
| `plugins\` | plugin DLLs and their settings files (`<plugin>.settings.txt`) |
| `scripts\` | Lua scripts (Altify Lua Executor) |
| `locations.json`, `altmap-base.bin` | map data you build yourself (Altify M.A.P) |
| `saved-vehicles.txt`, `landmarks.txt`, `named-positions.txt`, `favourite-vehicles.txt`, `chat-macros.txt`, `weapon-loadouts.txt`, `director-*.txt`, `handling-*.toml` | things you saved from the menu or chat |

## Install a plugin

1. Close the game.
2. Open the data folder (above) and make a folder named `plugins` in it if there is none.
3. Copy the plugin's DLL into `plugins` (for example
   `%LOCALAPPDATA%\worldsmith\plugins\altify_mp.dll`).
4. Start the game. Plugins load about 10 seconds after you are in the world.
5. Open Menu > Plugins. The first row shows how many plugins loaded and the trainer's version
   (`Plugins loaded: 3  (wstrainer-expanded 0.1.0)`); each plugin has a row with its name and
   version. A plugin that did not load shows "not loaded" and the reason.

Only DLLs directly in `plugins` load (not subfolders), at most 24, in name order. Do not put the
trainer's own DLL there.

## Update

- **Trainer:** close the game, then run `Install.cmd` from the new zip (larp builds: drag the
  folder onto it again). It replaces the old DLL and keeps your settings.
- **Plugin:** close the game, then replace the DLL in `plugins`. A loaded DLL is locked, so it
  cannot be replaced while the game runs.
- Check the versions on Menu > Plugins afterwards. Every player in a multiplayer party needs the
  same Altify MP protocol (shown next to its version).

## Remove

- **Trainer:** close the game, then double-click `Uninstall.cmd` (larp builds: drag the folder
  onto it). It removes only the trainer's own files from the launchers' `mods` folders and the
  `winmm.dll` it placed. Your data folder stays; delete it too for a clean slate.
- **Plugin:** close the game and delete its DLL from `plugins`. Delete
  `plugins\<plugin>.settings.txt` too if you want its settings gone.

Neither the trainer nor the plugins change the game's own files. Saves made while the trainer ran
can hold changes you made in game (clothes, a partner swap), which is why saves are blocked by
default.

## Antivirus warnings

The trainer is a DLL that the launcher loads into the game process. It reads and writes the
game's memory and calls the game's own script functions. Antivirus programs often flag such DLLs
by behaviour ("injected DLL", "hack tool", "generic trojan"), and Windows may warn about
`Install.cmd` because it was downloaded ("Windows protected your PC": More info > Run anyway).
Altify MP also opens network connections, which can add to the score.

Why you can check it instead of trusting it:

- All of the source is public under the GPL: this repository and the three plugin repositories.
  `Install.cmd` and `Uninstall.cmd` are short text files; right-click > Edit to read them.
- The plugin DLLs on the Releases pages are built from the tagged source with `cargo build
  --release --locked` and come with `SHA-256SUMS.txt`. Check a download with `certutil -hashfile altify_mp.dll SHA256`.
- The trainer's player zip is built with `tools/package.py` from the tagged source, without any
  data from the game, and comes with its SHA-256 hash. You can build the same code yourself
  (README, Building).

If your antivirus removes the DLL, restore it and add an exception for that one file only, or
build it yourself. Do not turn your antivirus off.

## Logs

Everything goes to `worldsmith.log` in the data folder. Plugins write there too; their lines
start with `plugin <name>:` (for example `plugin Altify MP:`), and lines about loading them with
`plugin:` or `plugins:`. The line `game build ...` says which game build the trainer found.

A normal release build keeps only lines that look like problems (lines holding "error", "fail",
"could not", "cannot", "refused", "panic", "timeout", "not found", "unsupported", "unknown build",
"game build"), so a short or empty log is normal. The log is cleared at start once it is over
1 MB. The Altify MP host and join lines are never written to it, so your pass stays out of it.

## Report a bug

Open an issue on the repository of the part that misbehaves:
[trainer](https://github.com/Altify-Developing/wstrainer-expanded/issues),
[Altify MP](https://github.com/Altify-Developing/altify-mp/issues),
[Altify M.A.P](https://github.com/Altify-Developing/altify-map/issues),
[Altify Lua Executor](https://github.com/Altify-Developing/altify-lua/issues).
If you are not sure which, use the trainer's.

Attach or paste:

1. **Versions:** the first row of Menu > Plugins (the trainer's version) and each plugin's row.
   Also the launcher you use and its version.
2. **The log lines:** the lines of `worldsmith.log` from the session where it happened, or the
   whole file if it is small. Lines with `game build`, `loader:`, `plugin` and `error` matter most.
3. **What you did:** the menu rows or chat commands, in order, what you expected and what
   happened. Whether you were in a mission, an event or a cutscene.
4. For Altify MP: how many players, LAN or internet, and what `/players` showed. **Never post
   your pass.**

Before you post, read the lines once: the log can hold your Windows user name in file paths.
