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
| Ragdoll yourself on demand | MY, ENT, VM | missing | needs RE (no SET_PED_TO_RAGDOLL; `_REQUEST_RAGDOLL_FOR_PED` unverified) |
| Kill yourself | ENT, ST, VM | **new** | known |
| Never wanted, wanted level | all | have | known |
| Heal, armor, health regen | all | have | known |
| Explosive melee, super strength | ENT, ST | have | known |
| Force field | MY, ST | **new** | known |
| Clone yourself | MY, ENT | partial (copy of the nearest person) | likely (`_CLONE_PED_ASYNC`) |
| Fast respawn / no death screen | ENT | missing | needs RE |
| Parachute / skydive from height | MY, ENT, ST | partial (cheat list has parachute) | likely (TASK_PARACHUTE) |

## Ped / model, outfits and saving

| Feature | Trainers | worldsmith | Feasibility |
|---|---|---|---|
| Change model / play as any ped | all | have (play as nearest, Vicki, Mandy) | known |
| Spawn any ped | all | have | known |
| Outfit / component editor | MY, ENT, ST, VM | partial (next outfit, remove / put back pieces) | known |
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
| Vehicle weapons (rockets, guns) | MY, ENT, ST | missing | likely (SHOOT_SINGLE_BULLET_BETWEEN_COORDS; weapon hashes unknown) |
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
| Money ammo | ENT | missing (skipped: tied to cash pickups) | needs RE |
| Vehicle / ped gun (shoots cars or people) | MY, ENT, ST | missing | needs RE (model spawn ok; launch from the barrel unknown) |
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
| Waves | MY, ENT | missing | likely (SET_CALMED_WAVE_HEIGHT_SCALER, semantics unclear) |
| Time of day, freeze, lock | all | have | known |
| Clear area | all | have | known |
| Ped / traffic density sliders | MY, ENT, VM | partial (on / off density toggles) | known |
| Gravity (world) | MY, ST | missing (per car only) | needs RE (SET_GRAVITY_LEVEL named, hash not found) |
| Time scale / slow-mo | all | have (slow motion) + **new** time scale slider | known |
| Timecycle / screen FX | MY, ENT | missing | likely (SET_TIMECYCLE_MODIFIER takes an index; names unknown) |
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
| Profiles / save settings | MY, ENT, VM | partial (some picks saved) | known |
| Radio / music | MY, ENT | missing | needs RE |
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

Every function returns the status text the menu shows.
