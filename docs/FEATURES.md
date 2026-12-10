# Features added in this fork

This fork (wstrainer-expanded) builds on worldsmith by worldsmithh. Everything upstream has is still here; see the main [README](../README.md). This page lists what was added on top, how to use it, and how well it is tested.

Status words:

- **Verified in game**: seen working in the game, with screenshots or by eye.
- **Log only**: the trainer's log or command output says it worked; nobody looked at the screen.
- **Untested**: built and unit tested at most. It may not work.

Menu paths are written as Section > Row. Press F8 for the menu. Chat commands are typed in the chat box (press `/`); the full list is in [CHAT-COMMANDS.md](CHAT-COMMANDS.md).

Back up your saves before you try anything marked log only or untested.

## Chat box

- **Use:** press `/` to open it. `/chatkey t` moves it to T. `/help` lists commands, `/help <command>` shows one. Tab completes names. A word the chat does not know runs as a dev command.
- **Status:** the box itself is untested by eye. The commands were run through `devcmd.txt` and checked in the log (log only).
- **Limits:** US keyboard layout only. It does not open while the menu is open. Game keys are blocked while you type.

## Events on demand

- **Use:** World > Random events, or `/event list`, `/event start <name>`, `/event stop`. Details in [EVENTS.md](EVENTS.md).
- **Status:** yard sale verified in game. About 12 other events pass by log only, 3 are weak, 5 fail. The rest are untested.
- **Limits:** not during a mission. Keep game saves blocked. Some events need a freeway, water, or your own car.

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

- **Use:** Vehicles > Handling (values of the car you are in, presets, reset), plus Engine power, Top speed boost, Speed limit, Car gravity, Top gear, Livery, Gearbox and drive info, Save handling to file, Load handling file. Chat: `/gears`, `/gears set <i> <r>`, `/gears preset close|long|stock`, `/handling ...`.
- **Status:** reading values is log only (checked on three cars). Writing handling and gears is switched off in this build: those rows and `/gears set` only write a plan to the log. The engine power, top speed, speed limit, gravity, top gear, livery and file rows are untested.
- **Limits:** handling is shared by every car of the same model. A livery change cannot be undone. Stock values are taken the first time a car is seen.

## Plate text

- **Use:** chat only. `/plate` shows your car's plate. `/plate <text>` sets 1 to 8 letters, digits or spaces.
- **Status:** untested. Only a test plan exists.
- **Limits:** the car may need to leave view and come back before the new plate shows. Bikes and emergency vehicles should refuse.

## Weapon attachments

- **Use:** Weapons > Attachments (the mods the weapon in your hand can take, on or off), Weapons > Weapon part, Weapon tint, Weapon flashlight. Chat: `/attach list`, `/attach <n|hash>`, `/detach <n|hash>`.
- **Status:** untested.
- **Limits:** only the weapon in your hand changes, not your inventory, so the game may put the stock look back when you switch weapons. Rows switch themselves off for the session if a read looks wrong.

## Teleports and Altify M.A.P

- **Use:** Teleport > Sky (300 m up with a parachute), Sky in vehicle, Waypoint in vehicle, Nearest of: <category>, Get into the nearest vehicle, Landmarks, typed coordinates, Altify M.A.P. Chat: `/tp`, `/sky`, `/skyv`, `/tpv`, `/tpnear <category>`, `/map`.
- **Status:** teleports are log only, with a few seen working (sky, vehicle teleport on open ground, nearest robbery spot). The Altify M.A.P plugin loads (log); its 3D map mode is untested.
- **Limits:** a vehicle teleport to an indoor landmark can leave the car on its roof. Some landmarks land indoors. Landmark positions come from game data and are not all checked.

## Lua console

- **Use:** Teleport > Lua console (F4 by default). Chat: `/lua <code>`, `/luarun <file>` (runs `scripts/<file>.lua`), `/luastop`, `/luaconsole`. Needs the Altify Lua Executor plugin.
- **Status:** untested in game. The plugin loads (log) and its own unit tests pass.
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

## Save guard

- **Use:** Story > Block game saves. Chat: `/nosave`. Saved.
- **What it does:** the game's save requests are blocked but reported to the game as done, so no error dialog shows.
- **Status:** verified in game.
- **Limits:** saves are not blocked before the trainer hooks in at game start, and for a moment while the core reloads. One autosave got through in that gap. Keep a backup of your saves.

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
- **Vehicle tuning:** Auto flip (`/flip auto`), Stop the car dead (`/stop` in a car), Car hop (`/hop`), Vehicle guns, Vehicle gun type.
- **Vehicle controls:** Windows down or up (`/windows`), Car radio on or off, Radio next track.
- **Teleport:** Get into the nearest vehicle (`/getin`). Seen working in the log.

## Other additions

These are described as additions in the notes. Status from the same notes:

- **Emotes and twerk styles** (Actions > Twerk styles, `/e twerk:<n>`): verified in game. Railing, booth and pole variants have nothing to lean on.
- **Group activities** (Actions, `/group`): some verified in game (group photo, picnic, push ups, cheer line).
- **Walk style and mood** (Player > Walk style, `/walk`, `/mood`): log only.
- **Custom workout and poses**: untested.
- **Director** (place people, props and vehicles; `/dir`): untested in play; placing presets worked in the log.
- **Combat** (Weapons > Combat): untested in play.
- **Robberies** (Story > Robberies, `/rob`): no recorded test has started one.
- **Call back a spawned car** (`/callcar`): untested.
