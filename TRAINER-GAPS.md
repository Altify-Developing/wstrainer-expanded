# worldsmith vs well-known GTA trainers: single-player gap analysis

Reference set: Menyoo (MY), Enhanced Native Trainer (ENT), Simple Trainer for GTA V (ST), Native Trainer for GTA IV / V (NT), FiveM vMenu-style admin and dev menus (VM).
Scope: single-player only. Online-only features, cheating against other players, online money recovery and anti-cheat features are left out.

Status: **have**, **partial**, **missing**, **new** (added in branch `trainergaps`, module `core/src/trainerx.rs`; experimental, not tested in game).
Feasibility in GTA VI: **known** (the command is in natives-gta6-merged.json and used in the repo), **likely** (the command is in the native list but unused or unverified), **needs RE** (no command found; needs reverse engineering).

## Player

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| God mode, damage proofs | all | have | known |
| Infinite stamina, fast run, super jump, fast swim | all | have | known |
| Noclip / fly | MY, ENT, ST, VM | have | known |
| Invisible, opacity | MY, ENT, VM | have | known |
| No ragdoll | all | have | known |
| Ragdoll yourself on demand | MY, ENT, VM | **new** | likely (`_REQUEST_RAGDOLL_FOR_PED` with the scripts' struct {0x4349E22B, min ms, max ms}) |
| Kill yourself | ENT, ST, VM | **new** | known |
| Never wanted, wanted level | all | have | known |
| Heal, armor, health regen | all | have | known |
| Explosive melee, super strength | ENT, ST | have | known |
| Force field | MY, ST | **new** | known |
| Clone yourself | MY, ENT | partial (copy of the nearest person) | needs RE (`_CLONE_PED_ASYNC` is async: it takes a script type handle and returns a task the mod cannot yet poll; scriptspawn.rs would need a clone task type) |
| Fast respawn / no death screen | ENT | missing | impossible for now: respawn runs inside the game's death / wasted scripts; no respawn-time command for the player exists (only `_SET_RESPAWN_TIME_OF_COMPOUND` / territory ones) |
| Parachute / skydive from height | MY, ENT, ST | partial (cheat list has parachute) | likely (TASK_PARACHUTE) |

## Ped / model, outfits and saving

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Change model / play as any ped | all | have (play as nearest, Vicki, Mandy) | known |
| Spawn any ped | all | have | known |
| Outfit / component editor | MY, ENT, ST, VM | partial (next outfit, remove / put back pieces) | known |
| Saved outfits | MY, ENT, VM | partial (Saved people keeps a person's whole look) | needs RE: VI outfits are kit + variant hashes set through a script task (outfit.rs); reading back what is worn is not solved |
| Save / load outfits and peds | MY, ENT, VM | have (saved people, 10 slots) | known |
| Body / face shape | MY | have (body sizes, body type) | known |
| Walk style, mood | MY, ENT, VM | have | known |
| Animations / scenarios | MY, ENT, VM | have | known |

## Animals

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Spawn animals | MY, ENT, ST | have (bear, panther, gator in Quick pick; full person list) | known |
| Play as an animal | MY, ENT | partial (play as nearest) | known |

## Vehicles

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Spawner by class | all | have | known |
| Favorites / saved vehicles | MY, ENT, VM | have (5 slots) | known |
| LS-customs depth (every mod slot, colours, wheels, neon, plate) | MY, ENT, ST, VM | partial (max out, next paint / finish / wheels / neon, no plate text) | likely |
| Vehicle weapons (rockets, guns) | MY, ENT, ST | **new** (4 weapon hashes the scripts fire; names unknown, may not be rockets) | likely |
| Boost / nitrous / horn boost | all | have | known |
| Autopilot to waypoint | MY, ENT, VM | have (My vehicles) | known |
| Doors open / shut | all | have | known |
| Windows down / up | MY, ENT, VM | **new** | known |
| Auto-repair, fix | all | have | known |
| Flip upright | all | have | known |
| Auto-flip | ENT, ST | **new** | known |
| Instant stop | ST, VM | **new** | known |
| Car hop / jump | MY, ST | **new** | known |
| Invincible car, seat belt, drive on water | ENT, ST | have | known |
| Handling editor | MY, VM | partial (read-only) | needs RE for writes |
| Speedometer | ENT, VM | have | known |
| Engine power / top speed | ENT, ST | have | known |
| Lock doors | all | have | known |

## Weapons

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Give all weapons | all | have | known |
| Saved loadouts | MY, ENT, VM | **new** (3 slots) | known |
| Infinite ammo, no reload | all | have | known |
| Explosive / fire ammo | all | have | known |
| Money ammo | ENT | missing | needs RE: `CREATE_PICKUP` (12 cells) exists but no cash pickup hash was found in the scripts |
| Vehicle / ped gun (shoots cars or people) | MY, ENT, ST | missing | needs RE: spawning works, but vehicle spawns go through an async script task (spawn.rs) that takes seconds, too slow per shot; a pre-spawned pool could work |
| Airstrike (gun or at waypoint) | MY, ST | **new** (airstrike gun); Nuke the waypoint | known |
| Gravity / force / delete / teleport gun | MY, ST | have | known |
| Laser sight / scopes / suppressors | MY, ENT | missing (weaponmods: tint, flashlight only) | needs RE |
| One-shot kill, damage multiplier | all | have | known |
| Rapid fire, no recoil | ST, VM | have | known |

## World

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Weather | all | have | known |
| Snow | MY, ENT, ST | **new** (may do nothing in Leonida) | likely (SET_SNOW) |
| Waves | MY, ENT | **new** | likely (SET_CALMED_WAVE_HEIGHT_SCALER; scripts reset it with 1.0) |
| Time of day, freeze, lock | all | have | known |
| Clear area | all | have | known |
| Ped / traffic density sliders | MY, ENT, VM | have (World > Traffic: people and traffic as percent levels) | known |
| Gravity (world) | MY, ST | missing (per car only) | impossible for now: SET_GRAVITY_LEVEL has no handler in rvamap.tsv and no script calls it; only per-entity gravity on / off (`SET_ENTITY_HAS_GRAVITY`, `SET_PED_GRAVITY`) exists |
| Time scale / slow-mo | all | have (slow motion) + **new** time scale slider | known |
| Timecycle / screen FX | MY, ENT | **new** (8 filters, 7 effects; names from joaat matches) | likely (`SET_TIMECYCLE_MODIFIER(hash)`, `_PLAY_ANIMPOSTFX_STACKHASH(hash)`) |
| Lightning | MY | **new** (flash) | known |
| Blackout | MY, ENT | partial (distant lights) | known |
| Wind | MY | have | known |
| Riot, kill all | MY, ENT, ST | have | known |

## Teleport

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| To waypoint, objective | all | have | known |
| Saved positions, landmarks, coordinates | all | have | known |
| Interiors list | MY, ENT, VM | partial (strip club, safehouses in Landmarks) | known |
| Into nearest vehicle | MY, ENT, VM | **new** | known |
| Bring nearest vehicle | MY, ENT | have | known |

## Misc

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Photo mode / free camera | MY, VM | have (free camera, hide HUD) | known |
| Hotkey binder | ENT, ST, VM | partial (menu and prompt keys only) | known |
| Profiles / save settings | MY, ENT, VM | partial (some picks saved) | known; not done: needs every module to export its switches |
| Radio / music | MY, ENT | partial **new** (next track, car radio on / off) | likely; picking a station needs RE (no SET_RADIO_TO_STATION command; only `_PUSH_*_RADIO_OVERRIDE` with unknown arguments) |
| Phone | ENT | partial (phone off) | known |
| Map editor / spooner | MY | have (Director, Menyoo XML import / export) | known |
| ESP | VM | have | known |
| Coordinates / FPS overlay | MY, VM | have | known |

## New in this branch (menu place, and the plain function chat aliases can call)

All in `crate::trainerx`. Functions that need the game take `&Game`.

| Feature | Menu | Function |
|---|---|---|
| Auto-flip | Vehicles > Vehicle tuning | `toggle_auto_flip()` |
| Weapon loadouts (3 slots, `weapon-loadouts.txt`) | Weapons | `save_loadout(slot)`, `load_loadout(g, slot)` (slot 0-based) |
| Give all weapons (existing) | Weapons | `crate::people::give_weapons(g)` |
| Force field | Player | `toggle_force_field(g)` |
| Kill yourself | Player | `kill_me()` |
| Airstrike gun | Weapons | `toggle_airstrike()` |
| Time scale | World | `set_time_scale(k)` (0 game, 1-5 = 0.8x-0.1x) |
| Snow | World | `set_snow(k)` (0 game, 1-3 light-heavy) |
| Lightning flash | World | `lightning()` |
| Into nearest vehicle | Teleport | `into_nearest_vehicle(g)` |
| Windows down / up | Vehicles > Controls | `toggle_windows()` |
| Stop the car dead | Vehicles > Vehicle tuning | `stop_car()` |
| Car hop | Vehicles > Vehicle tuning | `car_hop()` |

Part 2, all in `crate::trainerfx` (`core/src/trainerfx.rs`):

| Feature | Menu | Function |
|---|---|---|
| Screen filter (timecycle) | World | `set_timecycle(k)` (0 off, 1-8) |
| Screen effect (anim post FX) | World | `set_postfx(k)` (0 off, 1-7) |
| Waves | World | `set_waves(k)` (0 game, 1-4 flat-storm) |
| Ragdoll me | Player | `ragdoll_me()` |
| Vehicle guns (hold fire while driving) | Vehicles > Vehicle tuning | `toggle_vehicle_guns()` |
| Radio: next track | Vehicles > Controls | `radio_skip()` |
| Car radio on / off | Vehicles > Controls | `toggle_radio()` |

Where the hashes come from: the decompiled scripts call natives by handler address; rvamap.tsv maps those to hashes. Effect names are joaat matches of the hashes against openrage names-text.tsv and vocabulary.txt; three post effects have no name.

## Still impossible or not done, and why

- World gravity: no handler, no script use (see table).
- Fast respawn: no player respawn-time command.
- Money ammo: no cash pickup hash.
- Vehicle and ped guns: spawning is an async script task, too slow per shot.
- Clone yourself: the clone command is async and needs a task type the mod lacks.
- Radio station picking: no station-set command.
- Laser sight, scopes, suppressors: no weapon-component command found (weaponmods.rs is owned by another helper).
- Saved outfits and profiles: need outfit read-back and a shared settings export.

Every function returns the status text the menu shows.
