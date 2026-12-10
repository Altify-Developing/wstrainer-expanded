# Features added in this fork

This fork (wstrainer-expanded) builds on worldsmith by worldsmithh. Everything upstream has is still here; see the main [README](../README.md). This page lists what was added on top, how to use it, and how well it is tested.

Status words:

- **Verified in game**: seen working in the game, with screenshots or by eye.
- **Log only**: the trainer's log or command output says it worked; nobody looked at the screen.
- **Untested**: built and unit tested at most. It may not work.

Menu paths are written as Section > Row. Press F8 for the menu. Chat commands are typed in the chat box (press `/`); the full list is in [CHAT-COMMANDS.md](CHAT-COMMANDS.md).

Back up your saves before you try anything marked log only or untested.

**This page is the one place that says what the fork has and how well it works.** Player guides kept outside this repository (for example an older `GUIDE.md`) are out of date: they still say that plate text and weapon attachments cannot be done and that Lua is built into the core. Where they and this page differ, this page is right. [CHANGELOG.md](../CHANGELOG.md) lists what changed in each release.

## Read this first

| Rule | Why |
|---|---|
| Do not save the game while you try body sizes, partner swaps, Play as, clothes changes, events or robberies. Keep Story > Block game saves on (it is on by default). | These changes can be written into the save (a partner's outfit became Lucia's look). The game can also autosave by itself; the save guard refuses those saves and tells the game they worked. |
| Do not open the phone while you play as someone else. Go back to yourself first. | The phone in a borrowed body can break the game state. Phone off turns on by itself while you play as someone else, but a story call can still bring the phone up. |
| Load saves from the title screen, not from the pause menu. | Loading mid-play leaves trainer state on the old world. The F6 prompt afterwards takes you back to where you were. |
| Change one thing at a time and wait a moment between steps. | Play as, back, clothes off and on quickly in a row can leave a mixed body. A game restart clears it. |
| Keep partner swap, Play as, Anyone can die, Kill everyone near, Riot, Lock time at, random events and robberies out of missions and cutscenes. | They can break a mission. Events, robberies, `/dv` and their teleports go through a mission check, but it does not detect missions yet: do not use them in a mission you care about. |
| Read twice before Empty the bank, Remove an owned car, Delete gun, Kill everyone near, Delete selected, `/dv`, `/passmission` and `/skipobj`. | They cannot be undone. `/passmission` and `/skipobj` only run as `/passmission confirm` and `/skipobj confirm`. |

## Menu controls

| Do this | Keyboard | Controller |
|---|---|---|
| Open or close | F8 (Menu > Keys changes it) | RB + Left |
| Move | Up / Down (or Numpad 8 / 2) | D-pad up / down |
| Jump 10 rows, first row, last row | Page Up / Page Down / Home / End | |
| Open a section or use a row | Right or Enter (Numpad 6 / 5) | A / Cross |
| Change a value | Left / Right | D-pad left / right |
| Back | Left, Backspace or Numpad 0 | B / Circle |
| Search every row | Tab, then type a few letters | Y / Triangle |
| Act on a prompt (F6 resume and others) | F6 (Menu > Keys changes it) | |

A row ending in `: on` or `: off` is a switch. A row with a value is a slider: Left / Right. The value `game` means the trainer leaves that thing alone, so setting it back to `game` undoes it. The help line under the menu explains the highlighted row.

## How to undo things

| To | Do this |
|---|---|
| Undo a slider | Set it to `game`, `off` or 1.00x. |
| Reset every menu choice | Menu > Reset everything (press twice). It also stops events and robberies, dismisses guards and puts back handling, paint and player extras. Saved positions and cars stay. |
| Unload the trainer for this session | Menu > Unload worldsmith (press twice). |
| Undo skin, walk, mood or criminal profile | Clear skin; set `game`; pick Natural. |
| Let frozen people go | People > Nearby people: pick Release with Left / Right, then press the row. |
| Stop actions, poses, scenes, events, robberies | Stop actions; Stop workout / pose; Stop event (`/event stop`); Stop robberies I started (`/rob stop`). |
| Go back after an event or robbery teleport | `/event back` (with the vehicle you are in). |
| Remove saved files | Delete `saved-vehicles.txt`, `landmarks.txt`, `director-quick.txt` / `.xml` and `handling-*.toml` beside `worldsmith.log`. |

Cannot be undone: Empty the bank, Remove an owned car, what Delete gun hits, Kill everyone near, Delete selected, `/dv`, a livery change, `/passmission confirm`, `/skipobj confirm`.

## Chat box

- **Use:** press `/` to open it. `/chatkey t` moves it to T. `/help` lists commands, `/help <command>` shows one. Tab completes names. A word the chat does not know runs as a dev command.
- **Status:** the box itself is untested by eye. The commands were run through `devcmd.txt` and checked in the log (log only).
- **Limits:** US keyboard layout only. It does not open while the menu is open. Game keys are blocked while you type.

## Events on demand

- **Use:** World > Random events, or `/event list`, `/event start <name>`, `/event stop`, `/event back`. Details in [EVENTS.md](EVENTS.md).
- **Status:** yard sale verified in game. About 22 other events pass by log only (10 more in round 25), 5 are weak, 7 fail. The rest are untested. Those round 16 and 25 results were taken with the event table, which this build does not carry (see [EVENTS.md](EVENTS.md#the-event-table)). Round 25: world point events now stay while held (the car crash used to end within 3 s). Vehicles > Race: accept any car patched the race program while the street racer meet ran (log); a race was not started. Strict name matching, the save hold, `event back` and a stop right after a start were checked in game on 2026-12-10; the mission check is off (no reliable mission signal found).
- **Limits:** the mission check on every start and event teleport does not detect missions yet (it never refuses); `force` is still accepted as the last word. The same check is why `/passmission confirm` answers "no mission running" for now, while `/skipobj confirm` sends the game's skip anyway. Round 21 tried the mission HUD state, the GPS mission route slots, `SET_MISSION_FLAG` (no getter) and the list of running programs: the first three read the same in free roam, during an event and with an ambient robbery, and story mission programs also run in free roam near their start points. No mission could be started by script to check the inside of one; `event mission` logs every reading for the next try. A name must be exact, the start of one event's name, or a `0x` hash; a typo starts nothing and names the three closest events. Game saves are blocked while an event the trainer started or holds is alive and for 60 seconds after; with no save blocker, no event starts. Some events need a freeway, water, or your own car.

## Street racers

- **Use:** World > Spawn street racers, Racer mode (cruise ahead, race me, chase me), Racer count (1 to 4), Racer distance (100 to 800 m), Remove street racers. Chat: `/racers <1-4> [cruise|race|chase] [100-800]`, `/racers clear` (or `/streetrace`).
- **Status:** verified in game (cruise mode with screenshots). Chase mode was broken and then fixed.
- **Limits:** after a core hot swap, `/racers clear` cannot remove the old cars.

## Body sizes and face

- **Use:** Character & body > Body sizes: one row per body part (chest, stomach, hips, thighs, calves, arms, hands, feet, neck, head and a few shape rows), for you and your partner, 0.25x to 10x, and Reset body sizes. Body sizes > Face: lips, cheekbones, jaw, chin, nose, eyes and brows. Chat: `/size <part> <k>`, `/face <part> <factor>`.
- **What it does:** scales body parts of the character model. Values are saved per character.
- **Status:** verified in game. Values were kept across about 20 core hot swaps (log). Face rows verified in game on a held pose.
- **Limits:** large values can stretch tight clothes badly. Parts that are already large grow less per step.

## Height

- **Use:** Character & body > Body sizes > Height (you), Height (partner); Director > Height (selected). Chat: `/height <k>`, `/height partner <k>`, `/height selected <k>`, `/height near <k>`, `/height off` (0.70 to 1.30).
- **Status:** partly verified in game: the height changes and `height off` brings it back. Feet do not meet the ground correctly (short floats, tall sinks). The later leg and ground fixes are untested.
- **Limits:** the collision and camera height do not change. Hand placement is not checked.

## Handling and gears

- **Use:** Vehicles > Handling: the values of the car you are in, presets and reset, and on the same page Engine power, Top speed boost, Speed limit, Car gravity, Top gear, Livery, Gearbox and drive info, Save handling to file, Load handling file. Chat: `/gears`, `/gears set <i> <r>`, `/gears preset close|long|stock`, `/handling ...`.
- **Status:** reading values is log only (checked on three cars). Writing handling is switched off in this build: those rows only write a plan to the log. Gear ratio writes are on: `/gears set` and `preset` change only the car you sit in, stay after getting out and back in, and `preset stock` restores them (checked in game in round 21; how the car drives with them was not, as no one drove it). The engine power, top speed, speed limit, gravity, top gear, livery and file rows are untested.
- **Limits:** handling is shared by every car of the same model. A livery change cannot be undone. Stock values are taken the first time a car is seen.

## Plate text

- **Use:** chat only. `/plate` shows your car's plate. `/plate <text>` sets 1 to 8 letters, digits or spaces. (Older guides say plate text cannot be set; it can.)
- **Status:** untested. Only a test plan exists.
- **Limits:** the car may need to leave view and come back before the new plate shows. Bikes and emergency vehicles should refuse.

## Weapon attachments

- **Use:** Weapons > Attachments (the mods the weapon in your hand can take, on or off), Weapons > Weapon part, Weapon tint, Weapon flashlight. Chat: `/attach list`, `/attach <n|hash>`, `/detach <n|hash>`. (Older guides say scopes, suppressors and grips are not available; they are, on the weapon in your hand.)
- **Status:** untested.
- **Limits:** only the weapon in your hand changes, not your inventory, so the game may put the stock look back when you switch weapons. Rows switch themselves off for the session if a read looks wrong.

## Teleports and Altify M.A.P

- **Use:** Teleport > Sky (300 m up with a parachute), Sky in vehicle, Waypoint in vehicle, Nearest of: <category>, Get into the nearest vehicle, Landmarks, typed coordinates, Altify M.A.P. Chat: `/tp`, `/sky`, `/skyv`, `/tpv`, `/tpnear <category>`, `/map`.
- **Status:** teleports are log only, with a few seen working (sky, vehicle teleport on open ground, nearest robbery spot). The Altify M.A.P plugin loads (log); its 3D map mode is untested.
- **Limits:** `/tp <landmark>` takes the exact name, or a word that fits only one landmark (`/tp airport`); a typo answers with the three closest landmarks and you stay put. A vehicle teleport to an indoor landmark can leave the car on its roof. Some landmarks land indoors. Landmark positions come from game data and are not all checked.

## Lua console

- **Use:** Teleport > Lua console (F4 by default). Chat: `/lua <code>`, `/luarun <file>` (runs `scripts/<file>.lua`), `/luastop`, `/luaconsole`. Needs the Altify Lua Executor plugin: Lua is not built into the core any more (it moved to the plugin on 2026-12-08; older guides still describe it as built in). Without the plugin these commands answer that it is missing.
- **Status:** log only (2026-12-10, plugin build with the script helpers): `/lua` one-liners for the player's position, health, vehicle, the waypoint, nearby vehicles and people, `chat(...)`, a `json` round trip and an `every` timer ended by `/luastop` all answered in the game. Eight of the example scripts ran 10 s each and stopped cleanly; the four that wait for a key press were not run. The console window itself is untested by eye.
- **Limits:** a script gets at most 2,000,000 Lua instructions per step. `wait`, `devcmd` and `teleport` do not work inside `on_tick`. US keyboard layout.

## Plugins

- **Use:** put plugin DLLs in the `plugins` folder next to `worldsmith.log`. Menu > Plugins lists them. Details in [PLUGINS.md](PLUGINS.md).
- **Status:** log only. Three plugins load and unload cleanly across core hot swaps.

## Multiplayer (Altify MP plugin)

- **Use:** chat `/host <pass>`, `/join <pass> [ip]`, `/leave`, `/players`, `/say`, `/name`, `/kick`. See the plugin's README.
- **Status:** verified in game only with test bots on one PC. Two real players on two networks is untested.
- **Limits:** up to 8 players. Shared car driving is not synced. Clothes only fit the same body model.

## Freeroam

- **Use:** Story > Freeroam. Chat: `/freeroam on`, `/freeroam off`. Saved.
- **Status:** untested.
- **Limits:** it stops the story hub scripts and some phone calls and skips cutscenes; other missions, calls and texts can still come. It does not turn on during a mission. Saves stay blocked while it is on and for 2 minutes after. If missions do not come back, load your save again.

## Story actions

- **Use:** Story > Pass current mission, Reveal the whole map, Max skills. Chat: `/passmission confirm`, `/skipobj confirm`, `/unlock map|skills`, `/maxskills`.
- **What it does:** pass sends the game's own skip checkpoint stage after stage (at most 30); skip objective sends one. Saves are blocked meanwhile and for 5 minutes after a pass.
- **Status:** skip checkpoint verified in game; pass mission is log only.
- **Limits:** `/passmission` and `/skipobj` without `confirm` only explain what they would do, because neither can be undone. Weapons, vehicles, properties and collectibles cannot be unlocked (no safe setter was found).

## Save guard

- **Use:** Story > Block game saves (the row switches it). Chat: `/nosave on`, `/nosave off`; `/nosave status` or plain `/nosave` only shows how it stands and changes nothing. Saved.
- **What it does:** the game's save requests are blocked but reported to the game as done, so no error dialog shows.
- **Status:** verified in game.
- **Limits:** saves are not blocked before the trainer hooks in at game start, and for a moment while the core reloads. One autosave got through in that gap. Keep a backup of your saves. Events, robberies and freeroam hold the guard up on their own while they run, even with the switch off (a robbery for at most 30 minutes, then it lets go; no robbery starts if the guard cannot be installed); mission skips put it up for a few minutes.

## Performance

- **Use:** chat `/perf` shows the average and worst time of each hook and worker step; `/perf reset` clears them.
- **What changed:** slow work (event and robbery starts, model searches for the partner swap and Play as) runs in the background so the game does not stall. Unload waits for it, up to about 10 seconds.
- **Status:** log only.
- **Limits:** a long step right after loading a save was seen before the background search change; that change is not yet confirmed in game.

## Partner swap and Play as

- **Use:** Character & body > Set nearest person as my partner, Clear partner replacement. Character & body > Playable characters: Play as Vicki, Mandy, or back to yourself. Chat: `/playas`.
- **Status:** Play as is verified in game. The partner swap is verified in game; the repair for a swap that lost its record (it logged "Lucia's slot already holds the partner" again and again) is untested in game.
- **Limits:** after you set or clear a partner, switch to Jason and back (or load a save) to see it.

## Trainer extras

All untested in game unless noted.

- **Player:** Force field (`/forcefield`), Kill yourself (`/kill`), Ragdoll me.
- **Weapons:** Weapon loadout slot, Save my weapons to the loadout slot, Give me the loadout in the slot (`/loadout save|load <1-3>`), Airstrike gun (`/airstrike`), give weapons to people near you (`/giveall`).
- **World:** Time scale (`/timescale`), Snow (`/snow`; may do nothing in this map), Lightning flash (`/lightning`), Screen filter, Screen effect, Waves.
- **Vehicles > Vehicle tuning:** Auto-flip (`/flip auto`), Stop the car dead (`/stop` in a car), Car hop (`/hop`), Vehicle guns, Vehicle gun type.
- **Vehicles > Controls:** Windows down / Windows up (`/windows`), Car radio on / off, Radio: next track.
- **Teleport:** Get into the nearest vehicle (`/getin`). Seen working in the log.

## Trainer parity (part 3)

Untested in game, except cruise control, speedometer units and the key binder, which were checked in the running game on 2026-12-10 by their answers and log (log only). Built only from game commands the trainer already uses elsewhere.

- **Seat switch:** Vehicles > Controls > Move to the next free seat, or `/seat [next|driver|<n>]` (1 is the driver's seat, 2 the front passenger seat, 3 and up the rear seats). Taken seats are skipped; a car you leave the wheel of rolls on.
- **Each door on its own:** Vehicles > Controls > Door (Left / Right picks front left, front right, rear left, rear right, hood or trunk) and Open / shut that door, or `/door fl|fr|rl|rr|hood|trunk|all`. The game only shuts all doors at once, so shutting one shuts all and opens the others again at once.
- **Cruise control:** Vehicles > Vehicle tuning > Cruise control, or `/cruise [on|off|<10-250 km/h>]`. Holds the speed you drive at (at least 10 km/h); accelerating raises it, the brake, a crash or leaving the wheel lets go. It is per drive, so it is not saved.
- **Wanted level set and hold:** Police > Hold wanted level at (off, 1 to 5 stars; saved), or `/wanted <0-5>` to set it once and `/wanted <1-5> hold` / `/wanted off`. The level is put back once a second. Never wanted turns the hold off.
- **Ammo for the weapon in hand:** Weapons > Refill ammo of the weapon in hand, or `/ammo`. Fills it to the game's maximum for that weapon; melee weapons and bare hands answer that they take no ammo.
- **Loadout names:** `/loadout name <1-3> <text>` names a weapon loadout slot (up to 24 characters; no text clears it), `/loadout list` shows every slot. The name shows on Weapons > Weapon loadout slot and is kept in `weapon-loadouts.txt`. Naming is chat only: the menu has no text input.
- **Back into my last vehicle:** Teleport > Back into my last vehicle, or `/lastcar`. Puts you into the vehicle you used last, wherever it is, if the game still has it and it is not wrecked: the driver's seat if free, else a free passenger seat.
- **Speedometer units:** Vehicles > Controls > Speedometer units (km/h and mph, km/h only, mph only; saved), or `/speedo both|kmh|mph`. In mph the dial is drawn in mph too.
- **Key binder:** `/bind <key> <command>` (for example `/bind F9 /heal`, `/bind Num1 /car "Grotti Cheetah"`), `/unbind <key>|all`, `/binds`; Menu > Key bindings lists them. Keys: F1 to F12, Num0 to Num9, Num*, Num/, Insert, Delete, Pause. The trainer's own keys (menu, prompt, chat, first person, the map and Lua plugin keys, the menu's navigation keys) are refused, and a key the trainer takes later stops firing its binding. A bound key runs its command while the menu and the chat are closed. Up to 12, saved; Reset everything keeps them.
- **Vehicle spawn options:** Vehicles > Spawn: sit in the new vehicle, Spawn: every upgrade fitted, Spawn: remove the car spawned before (switches, saved), or `/spawnopt inside|upgraded|replace [on|off]`. They apply to `/car`, `/givecar` and the menu's vehicle list when the real (drivable) spawn works; variant and upgrade respawns, unique looks, saved vehicle slots and the cheat spawns keep their own look and are left alone. Replace never removes a car you sit in.

## Trainer parity (part 4)

Each row gives its own status. Built only from game commands and memory the trainer already uses elsewhere.

- **Run and swim speed:** Player > Fast run speed (1.1x, 1.25x, 1.5x, 1.75x, 2x) and Player > Fast swim speed (1.2x, 1.5x, 1.8x, 2.1x, 2.4x), or `/runspeed <x>` and `/swimspeed <x>`. Saved. They set how fast the existing Fast run and Fast swim switches make you go; the defaults are the old fixed speeds (1.5x, 1.8x). Turning a switch off, Reset everything (which also puts the sliders back to the defaults) and unloading put the game's own speed back. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Clock:** World > Clock: one hour forward and Clock: one hour back, or `/time <hh[:mm]>` (to the minute), `/time +1h`, `/time -1h`, `/time +30m`, `/time freeze on|off`; `/time` alone shows the time. Lock time at wins: while it holds an hour, the clock is not set. Not saved (the game keeps its own clock). Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Named positions:** Teleport > Named positions (Save where I stand as a named position, which picks the name Spot 1, Spot 2 and so on, then one row per saved name, the first 12 by name), or `/pos save <name>`, `/pos go <name>`, `/pos list`, `/pos del <name>`, `/pos rename <old> <new>`. Kept in `named-positions.txt` beside the settings (up to 50); Reset everything keeps them. Going there in a vehicle takes the car along, held and set down on its wheels like the landmarks and `/tpv`. A typo goes nowhere and lists the closest names. The 10 numbered slots are unchanged. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Favourite vehicles:** Vehicles > Favourite vehicles (Add this car to my favourites, then one row per favourite, the first 12 by name; Enter spawns it), or `/fav add [name]`, `/fav add model <model>`, `/fav spawn <n|name>`, `/fav del <n|name>`, `/fav list`. A favourite keeps the model and what the trainer can read back: paint, finish, the fitted parts (as the 5 saved vehicle slots do) and the plate text. Kept in `favourite-vehicles.txt` beside the settings (up to 30); Reset everything keeps them. Spawning one does not use the spawn options (as the saved vehicle slots). Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Chat macros:** `/macro <name> = cmd1 ; cmd2 ; wait 500 ; cmd3` saves a macro, `/macro run <name>` runs it, `/macro show|del <name>`, `/macro stop`, `/macro list`; Menu > Chat macros lists them. Each step goes through the normal chat command path (the same checks as a typed line). `wait` is in milliseconds, at most 10 s a step and 60 s a macro. A macro cannot run `/macro` or a command that needs `confirm`. Bindable: `/bind F9 /macro run <name>`. Kept in `chat-macros.txt` beside the settings (up to 30); Reset everything keeps them. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Panic:** Menu > Stop all trainer effects (panic), or `/panic` (bindable: `/bind F9 /panic`). It is built from the unload steps, not from Reset everything, and changes no saved setting. It stops, in this order: a running chat macro; actions and scenes started from the menu or chat (you and the people they were played on get their own tasks back); poses, moves, group activities and workouts (posed people are unfrozen); random events and robberies the trainer started; the street racers (removed); cruise control; car autopilot; the player extras (super jump, fast swim, invisible, opacity, explosive melee, low gravity); the vehicle extras (drift, seat belt, drive on water, horn boost, rainbow paint, whose old paint goes back); the vehicle tuning sliders (engine power, top speed boost, speed limit, gravity, top gear, back to stock on the cars they touched); the trainer extras (force field, airstrike gun and its queued strikes, auto-flip, vehicle guns, time scale, snow, screen filter, screen effect, waves); the drunk cheat; wind, wind direction, blackout, Lock time at and Calm water. It leaves alone: every saved switch and slider (noclip, slow motion, riot, anyone can die, fast run, freeze time and the rest), god mode, infinite ammo and stamina, never wanted and the wanted level hold, body sizes, height, clothes, Play as and the partner, the handling editor, combat options, the robbery and random event schedulers, bodyguards, Director placements and everything else you spawned. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Help pages and search:** `/help` now shows the command list a page at a time (`/help 2`, `/help 3` ...; each page fits the chat), and `/help search <word>` (or `/help find`) lists every command whose name, alias or usage text holds the words typed. `/help <command>` is unchanged. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

## Trainer parity (part 5)

All untested in game. Built only from game commands and memory the trainer already uses elsewhere.

- **Named outfits:** Character & body > Clothes > Named outfits (Save what I wear as a named outfit, which picks the name Outfit 1, Outfit 2 and so on, then one row per saved outfit, the first 12 by name; Enter wears it), or `/outfit save <name>`, `/outfit load <name>`, `/outfit list`, `/outfit del <name>`, `/outfit rename <old> <new>`. An outfit keeps the pieces you wear (read the way the plugin API's player look reads them, body parts left out) and the character model it was saved on. Wearing it puts its pieces on, then takes off what you wear that is not in it, so you are never bare in between; nothing else about your body changes. It is refused on another character (the answer names both) and while your clothes are off. Kept in `named-outfits.txt` beside the settings (up to 40); Reset everything keeps them. Load, delete and rename take the exact name; a typo lists the closest names. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Settings profiles:** Menu > Settings profiles (Save these settings as a profile, which picks the name Profile 1, Profile 2 and so on, then one row per profile, the first 8 by name; Enter loads it), or `/profile save <name>`, `/profile load <name>`, `/profile list`, `/profile del <name>`. A profile holds only the safe subset: the vehicle switches (Unlimited nitrous, Invincible vehicle, Auto-repair vehicle, Always clean vehicle, Infinite fuel), Speedometer and its units, Fast run, Hide HUD, No black bars, Hide prompts, Coordinates & FPS, the vehicle spawn options, run, swim and fly speed, field of view, No camera shake and the key bindings. Body sizes and face, height, partner and Play as, god mode, never wanted and the wanted hold, save blocking, freeroam, language, multiplayer and plugin settings and the event and robbery schedulers are never saved in or loaded from a profile; a hand edited file cannot add them (unit tests check every key settings.txt has). Loading sets each value through that setting's own setter, and the key bindings in a profile replace yours; values a setter refuses are skipped and logged. Kept in `settings-profiles.txt` beside the settings (up to 20); Reset everything keeps them. Status: log only (checked in the running game on 2026-12-10 by its answers and log).

- **Review fixes:** Reset everything, unload and `/panic` put back a posed person only when its pool slot still holds the model recorded when the pose started (as the running poses already checked), so a person the game put in that slot since is left alone. Director XML import refuses a placement with absurd numbers: a position outside the map's plausible bounds (more than 20000 m out, or below -500 m or above 5000 m), an angle beyond 100 turns, or an attachment offset beyond 100 m; it counts as a bad placement. `/help <command>` for `/move`, `/menu`, `/handling`, `/pedtest`, `/stress`, `/combat`, `/event` and `/rob` now shows the exact syntax each parser takes, and `/objective`, which no parser handled (it answered unknown command), now teleports you to the mission objective like `/tp objective`. Status: untested in game (unit tested).

- **First run tip:** the first time the menu opens after an update (or on a first run) it shows a three line note: that `/help` lists the chat commands a page at a time, that `/help search <word>` finds one, and that every feature is in docs/FEATURES.md. The version it was shown for is saved in settings.txt (`tip_seen`), so it does not come back until the next update. Status: untested in game (unit tested).

- **Help coverage:** every chat command is now on some `/help` page (`/emote`, `/emotes`, `/dirty`, `/objective`, `/detach`, `/help` itself and the dev verbs `/move`, `/handling`, `/vehicle mods`, `/heading`, `/playas`, `/pedtest`, `/stress`, `/mark` were missing), and a unit test keeps it that way. Status: unit tested.

## Other additions

These are described as additions in the notes. Status from the same notes:

- **Emotes and twerk styles** (Actions > Twerk styles, `/e twerk:<n>`): verified in game. Railing, booth and pole variants have nothing to lean on.
- **Group activities** (Actions, `/group`): some verified in game (group photo, picnic, push ups, cheer line).
- **Walk style and mood** (Player > Walk style, `/walk`, `/mood`): log only.
- **Custom workout and poses**: untested.
- **Director** (place people, props and vehicles; `/dir`): untested in play; placing presets worked in the log.
- **Combat** (Weapons > Combat): untested in play.
- **Robberies** (Story > Robberies, `/rob`): no recorded test has started one. Starts, the scheduler, keep running and `rob tp` refuse during a mission unless `force` is the last word.
- **Call back a spawned car** (`/callcar`): untested.

## Dev command files

For testing and scripting. They work only in dev mode (a file `worldsmith.dev` beside `worldsmith.log`). Write one command per line into the file beside `worldsmith.log`; the trainer runs each line once, deletes the file and writes each answer to `worldsmith.log`. Every chat command also works here as `chat <line>`.

| File | Takes |
|---|---|
| `devcmd.txt` | Everything: the dev verbs below, `event ...`, `rob ...`, `racers ...`, `combat ...`, `chat <line>` |
| `eventcmd.txt` | `event ...` lines only |
| `robcmd.txt` | `rob ...` lines only |
| `combatcmd.txt` | `combat ...` lines only |

Dev verbs (log only unless a section above says more): `press <button> <ms>`, `toggle <i>`, `level 0|1 <n>`, `hour <0-23>`, `heading <degrees>`, `tp <x> <y> <z>`, `cam <angle> <dist> <z> <pitch>` / `cam off` / `camrot`, `size <part> <k>`, `face <part> <factor>`, `height ...`, `undress`, `restore`, `playas <model hex> <name>`, `back`, `lead`, `skin ...`, `act <name> [all]`, `scene ...`, `move ...`, `pose ...`, `group ...`, `menu up|down|left|right|select|back|open|close|rows`, `menu goto <section> [row]`, `handling ...`, `vehicle mods ...`, `weapon attach|detach ...`, `dir ...` (Director, see DIRECTOR.md), `pedtest ...`, `stress ...`, `bones <name|0xhash|all>`, `probe`, `nat <hash> [args]`, `mark <text>`, `perf [reset]`, `waypoint <x> <y>`.

A mistyped number in `hour` or `heading` is refused (it used to set noon or turn you to 0 degrees). The event and robbery lines that start or teleport take `force` as the last word to get past the mission check.