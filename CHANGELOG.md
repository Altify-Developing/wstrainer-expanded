# Changelog

All notable changes to wstrainer-expanded, the fork of worldsmith by worldsmithh, are listed here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the version numbers
follow [Semantic Versioning](https://semver.org/). The commit messages hold the details.

Each entry says how well it is tested, with the words of [docs/FEATURES.md](docs/FEATURES.md):

- **verified in game**: seen working in the game;
- **log only**: the trainer's log or command output says it worked, nobody looked at the screen;
- **untested**: built and unit tested at most.

The version is in the workspace `Cargo.toml` and shows in game on the first row of Menu > Plugins
(`Plugins loaded: N  (wstrainer-expanded 0.1.0)`). The plugin API has its own number (1.9), see
[docs/PLUGINS.md](docs/PLUGINS.md).

## [Unreleased]

## [0.1.0] - 2026-12-10

First release of the fork. It starts from upstream worldsmith as of commit `ef4f3ca` (2026-12-07)
and keeps everything upstream has.

### Added

- Plugin DLLs: every DLL in the `plugins` folder beside `worldsmith.log` is loaded, listed with its version on Menu > Plugins, and unloaded cleanly on a core hot swap. The plugin API went from 1.0 to 1.9 in this release (people and vehicles, paint, seats, outfits, looks, weapons, aiming and shots for plugin peds). Log only.
- A small example plugin in `examples/hello-plugin`, with a test that keeps its copy of the API in step with the trainer. Untested in game.
- The chat box (`/` opens it) with slash commands, Tab completion, quoted names, per command help, help pages (`/help 2`) and `/help search`. The commands were checked through the dev command file (log only); the box itself is untested by eye.
- Block game saves (Story > Block game saves, `/nosave on|off|status`), saved and on by default. Blocked saves are reported to the game as done so no error dialog shows. Verified in game.
- Random events on demand (World > Random events, `/event list|start|stop|back`) with 218 event programs. The yard sale is verified in game, about 22 others pass by log only, 5 are weak, 7 fail and the rest are untested; see [docs/EVENTS.md](docs/EVENTS.md).
- Robberies (Story > Robberies, `/rob`). Untested: no recorded test has started one.
- Street racers (World > Spawn street racers, `/racers`) in cruise, race and chase modes. Verified in game in cruise mode.
- Body sizes per body part for you and your partner, and face sliders (`/size`, `/face`). Verified in game.
- Height for you, the partner, the selected person or people near you (`/height`). Partly verified in game: the height changes and `height off` undoes it, but feet do not meet the ground correctly.
- The handling editor (Vehicles > Handling), which reads values (log only) and writes only a plan to the log, because writes stay switched off until checked live.
- Gear ratio writes (`/gears set`, `/gears preset`), checked in game on two cars; how the car drives with them was not checked.
- Plate text (`/plate <text>`). Untested.
- Weapon attachments for the weapon in your hand (Weapons > Attachments, `/attach`, `/detach`). Untested.
- Teleports: sky, sky in vehicle, waypoint in vehicle, nearest of a category, get into the nearest vehicle, landmarks and typed coordinates (`/tp`, `/sky`, `/skyv`, `/tpv`, `/tpnear`). Log only, a few seen working.
- Partner swap (set the nearest person as the partner) and Play as Vicki or Mandy (`/playas`). Both verified in game.
- Freeroam mode (Story > Freeroam, `/freeroam`). Untested.
- Story actions: pass mission, skip objective, reveal the map, max skills (`/passmission confirm`, `/skipobj confirm`, `/unlock`, `/maxskills`). Skip checkpoint is verified in game, pass mission is log only.
- People > Actions (the game's own scenarios and animations), anim scenes and paired scenes, dances and emotes with twerk styles, workouts, custom poses and group activities. Emotes and twerk styles verified in game, some group activities verified in game, custom workouts and poses untested.
- Walk styles and facial moods (`/walk`, `/mood`). Log only.
- The Director: place, move, attach and group people, props and vehicles, undo, and Menyoo XML import and export (`/dir`). Untested in play; placing presets worked in the log.
- The combat suite (Weapons > Combat). Untested in play.
- Trainer extras: force field, kill yourself, ragdoll, weapon loadouts, airstrike gun, give weapons to people near you, time scale, snow, lightning, screen filter and effect, waves, auto flip, stop the car dead, car hop, vehicle guns, windows, car radio. Untested in game, except get into the nearest vehicle (log only).
- Seat switch (`/seat`), each car door on its own (`/door`), cruise control (`/cruise`), wanted level set and hold (`/wanted`), ammo for the weapon in hand (`/ammo`), loadout names (`/loadout name`), back into my last vehicle (`/lastcar`), speedometer units (`/speedo`), a key binder (`/bind`, `/unbind`, `/binds`) and vehicle spawn options (`/spawnopt`). Cruise control, speedometer units and the key binder were checked in the running game on 2026-12-10 by their answers and log (log only); the rest is untested in game.
- Run and swim speed sliders (`/runspeed`, `/swimspeed`), setting the clock to the minute (`/time`), named positions (`/pos`), favourite vehicles (`/fav`), chat macros (`/macro`) and a panic command that stops every running trainer effect (`/panic`). All checked in the running game on 2026-12-10 by their answers and log (log only).
- Named outfits for the character you play (Character & body > Clothes > Named outfits, `/outfit save|load|list|del|rename`). An outfit is refused on another character. Log only: save, list, load, a typo refused with the closest name, and delete were checked in the running game on 2026-12-10.
- Settings profiles that keep only the harmless switches and sliders (Menu > Settings profiles, `/profile save|load|list|del`). Body sizes, god mode, save blocking, language and plugin settings are never saved in a profile. Log only: save, load and delete were checked in the running game on 2026-12-10.
- A reader for the game's settings screen (which page is open and which row has the focus) that checks the game's code before it reads anything, with the dev commands `frontend check` and `frontend state`. Log only: the code check passed in the running game on 2026-12-10.
- The first time the menu opens after an update it shows a short tip about `/help`, `/help search` and the docs, once per version. Untested in game.
- Every chat command now shows on a help page, with a test that keeps it so, and `/help` for the dev commands shows each parser's exact syntax. `/objective` teleports to the mission objective like `/tp objective`.
- Call back a spawned car (`/callcar`); spawned cars count as your own. Untested.
- Camera field of view and HUD coordinates, the phone switch, and the `perf` counters (`/perf`). Performance counters are log only.
- Dev command files (`devcmd.txt`, `eventcmd.txt`, `robcmd.txt`, `combatcmd.txt`) for scripted tests in dev mode.
- Ported from upstream worldsmith: the game event hooks, the weapons module, vehicle customise, flying car, My music, weather, time, speed and camera tools, body shape, number values and the people pages.
- Brazilian Portuguese, and every language filled in for every row this release adds.
- User documentation: [docs/FEATURES.md](docs/FEATURES.md), [docs/CHAT-COMMANDS.md](docs/CHAT-COMMANDS.md), [docs/EVENTS.md](docs/EVENTS.md) and [docs/PLUGINS.md](docs/PLUGINS.md), with tests that keep them in step with the code. INSTALL.md, RELEASE.md and THIRD-PARTY.md.

### Changed

- The map and the Lua console moved out of the core into the Altify M.A.P and Altify Lua Executor plugins. Without those plugins `/map` and the Lua commands answer that the plugin is missing.
- Every way an event is started or reached goes through one mission check, and only `force` gets past it. The check only logs for now: no reliable mission signal was found, so it never refuses.
- Event names must be exact, the start of one event's name, or a `0x` hash. A typo starts nothing and names the three closest events. The same rule holds for `/tp <landmark>`, named positions, favourites and macros. Checked in game on 2026-12-10 for events.
- Game saves stay blocked while an event or robbery the trainer started or holds is alive, and for a while after it ends. Checked in game for events.
- `/passmission` and `/skipobj` ask for the word `confirm` first. `/dv` refuses during a mission unless forced. Plain `/nosave` only reports and changes nothing.
- Partner swap and Play as model searches run in the background, so loading a save no longer stalls the trainer. Log only.
- Event teleports remember where you stood, and `/event back` takes you there with your vehicle. Checked in game.
- Host and join lines of the multiplayer plugin, and any answer holding a word of the pass, are kept out of `worldsmith.log`.
- Menu > Plugins shows the trainer's own version on its first row.
- A favourite or saved slot taken from a car in the world is named after its model from the vehicle catalog instead of a model hash. Checked in the running game on 2026-12-10 (log only).

### Fixed

- A deadlock while a plugin loaded, and a crash when a plugin ped had its own body sizes.
- Height lift goes on the root bone. Feet still float or sink: see Added.
- Teleporting a car holds it until the floor loads and sets it upright.
- Block game saves can no longer drop when the switch is set between two ticks.
- Street racers are removed when the trainer unloads, and their drivers through another script thread when their own has ended.
- Pass mission can be started again after a skip failed.
- Several body size fixes when more than one ped is sized at once.
- A crash when reading the worker's own script context during an event start.
- Pool slots that read as free are no longer counted as taken, and Director items, held animation peds and posed peds are checked by pool slot and model, so a reused slot is never taken for the old person.
- Reset everything and unload give back the cars' handling extras, end every pose, move, workout, action and scene, drop waiting airstrikes and unfreeze people; a real unload gives back the game's god mode, ammo, stamina and wanted level.
- Street racers and called back cars use a checked forward direction, so a bad read cannot place a car at NaN.
- The FPS box no longer shows millions of FPS after being switched on while paused.
- Director scene files with NaN numbers place at 0, and files larger than 16 MB are refused.
- The plate command checks that the car still exists before it reads or writes.
- Auto repair leaves a car with an opened door alone, cruise control no longer lets go on its first frame when set high, and the seat switch skips the front passenger seat when nobody else drives.
- Jobs that may be dropped are not queued while no scripts run, so the worker no longer waits seconds on the title screen.
- Cruise control holds the way the car is going: a car driving ahead here moves against its forward vector and was taken for reversing, so cruise refused to start. Checked in the running game on 2026-12-10 (log only).
- Poses are put back only on the person they started on, and Director imports refuse positions far off the map, absurd angles and attachment offsets. Unit tested.

[Unreleased]: https://github.com/Altify-Developing/wstrainer-expanded/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Altify-Developing/wstrainer-expanded/releases/tag/v0.1.0
