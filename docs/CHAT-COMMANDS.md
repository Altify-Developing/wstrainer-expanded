# Chat commands

Press `/` in the game to open the chat box (`/chatkey t` moves it to T). Type a command and press Enter. Tab completes a command name. `/help` lists the commands a page at a time, `/help <command>` shows how to use one and `/help search <word>` finds commands.

This table comes from `core/src/chat.rs` (the `COMMANDS` and `USAGE` lists). A unit test in that file fails when a command is missing here.

Notes:

- The slash is optional inside the chat box. Command names match in any case.
- A name with spaces can be typed in double quotes: `/car "Grotti Cheetah"`, `/tp "strip club"`.
- A word the chat does not know is run as a dev command line (the same lines `devcmd.txt` takes). If nothing handles it, the chat answers `unknown command`.
- Plugins add their own commands (for example `/host` and `/join` from Altify MP). `/help` lists them at the end.
- Status of each feature (verified in game, by log only, or untested) is in [FEATURES.md](FEATURES.md).
- The first time the menu opens after an update, a three line tip points at `/help`, `/help search` and these docs. It shows once per version.

## Chat and help

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/help` | `/?`, `/commands` | `/help [page\|command]`, `/help search <word>` | Lists the commands a page at a time (`/help 2` for the next page; a page fits the chat), shows how to use one command, or with `search` (or `find`) lists every command whose name, alias or usage holds all the words typed (up to 8 lines). |
| `/clear` | | `/clear` | Empties the chat log. |
| `/chatkey` | | `/chatkey slash\|t\|<vk hex>` | Sets the key that opens the chat. |
| `/bind` | | `/bind <key> <command>` | Binds a chat command to a key: F1 to F12, Num0 to Num9, Num*, Num/, Insert, Delete, Pause. The key runs the command while the menu and the chat are closed. The trainer's own keys (menu, prompt, chat, first person, map and Lua keys, and the menu's navigation keys Num8, Num2, Num4, Num6, Num5, Num0, Home, End, Page Up, Page Down) are refused. Up to 12, saved. |
| `/unbind` | | `/unbind <key>\|all` | Removes a key binding, or all of them. |
| `/binds` | | `/binds` | Lists the key bindings. |
| `/profile` | `/profiles` | `/profile save\|load\|del <name>`, `/profile list` | Settings profiles, kept in `settings-profiles.txt` beside the settings (up to 20; Reset everything keeps them). A profile holds only harmless switches and sliders: Unlimited nitrous, Invincible vehicle, Auto-repair vehicle, Always clean vehicle, Infinite fuel, Speedometer and its units, Fast run, Hide HUD, No black bars, Hide prompts, Coordinates & FPS, the spawn options, run, swim and fly speed, field of view, No camera shake and the key bindings. It never holds body sizes, face, height, partner or Play as, god mode, never wanted or the wanted hold, save blocking, freeroam, language, multiplayer or plugin settings, or the event and robbery schedulers; such lines in a hand edited file are dropped. `load` sets each value through its own setter (the key bindings in it replace yours) and says how many were applied. `load` and `del` take the exact name only; a typo lists the closest names. Also Menu > Settings profiles. |
| `/macro` | `/macros` | `/macro <name> = cmd1 ; cmd2 ; wait 500 ; cmd3`, `/macro run\|show\|del <name>`, `/macro stop`, `/macro list` | Chat command macros, kept in `chat-macros.txt` beside the settings (up to 30, 20 steps each; Reset everything keeps them). Steps are split by `;` and run one after another through the normal chat command path, the same as typed lines. `wait <ms>` pauses 1 to 10000 ms; a macro waits at most 60 s in all. A step cannot run `/macro` (no macro inside a macro) or a command that needs the word `confirm` (`/passmission`, `/skipobj`). One macro runs at a time; `/macro stop` and `/panic` stop it. `/macro <name>` alone shows its steps. Names: 1 to 24 letters, digits, `_` or `-`. Bind one to a key with `/bind F9 /macro run <name>`. |
| `/me` | | `/me <text>` | Shows an action line. |
| `/ooc` | | `/ooc <text>` | Shows an out of character line. |
| `/report` | | `/report <text>` | Writes the text to the worldsmith log. Nobody else reads it in single player. |

## Emotes, dances and scenes

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/e` | `/emote` | `/e <emote> \| list [filter] \| stop \| <dance family> [n\|list\|random]` | Plays an emote. Dance families are twerk, pole, dance and the like. |
| `/emotes` | | `/emotes [filter]` | Lists the emotes. |
| `/dance` | | `/dance [name]` | Plays a dance, the first one when no name is given. |
| `/pose` | | `/pose <name> \| list [filter] \| stop` | Holds a pose. |
| `/scene` | | `/scene <name> \| list [filter] \| stop` | Plays a scene. |
| `/stop` | | `/stop` | Ends the emote. In a car it stops the car. |
| `/walk` | | `/walk <style>` | Sets your walk style. No style lists them. |
| `/mood` | | `/mood <mood>` | Sets your facial mood. No mood lists them. |
| `/act` | | `/act <name> [all] \| <dance family> ...` | Plays a game animation by name, on you or on everyone near. |
| `/group` | | `/group <activity> \| list` | Starts a group activity with the nearest people. |
| `/move` | | `/move <name> [speed] \| move stop \| move list \| move probe` | A custom workout move on you (`list` names them; speed 0.25 to 3), stop it, or show the skeleton hook's last report (`probe`). |

## Teleports and map

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/tp` | `/teleport` | `/tp [waypoint\|objective\|<landmark>\|x y z]` | Teleports you. Nothing means the waypoint. `x,y,z` works too. A landmark must be its exact name or fit one landmark (`/tp airport`); otherwise the answer names the three closest and you stay where you are. |
| `/sky` | | `/sky` | Puts you 300 m straight up with a parachute. |
| `/skyv` | | `/skyv` | Puts your vehicle 300 m up, moving forward. |
| `/tpv` | | `/tpv [x y z [heading]]` | Teleports you with your vehicle. No numbers means the waypoint. |
| `/tpnear` | | `/tpnear <category>` | Teleports you to the nearest place of a map category. |
| `/lastcar` | | `/lastcar` | Puts you back into the vehicle you used last, wherever it is: the driver's seat if free, else a free passenger seat. |
| `/pos` | `/position`, `/positions` | `/pos save\|go\|del <name>`, `/pos rename <old> <new>`, `/pos list` | Named saved positions, kept in `named-positions.txt` beside the settings (up to 50; Reset everything keeps them). `save` stores where you stand, or your car when you are in one (the same name again replaces it). `go` takes you there; in a vehicle the car comes along and is set down on its wheels there. It takes the exact name, else the one name that starts with or contains what you typed; a typo goes nowhere and lists the closest names. `del` and `rename` take the exact name only. Quote names with spaces: `/pos rename "old spot" "new spot"`. Names: 1 to 24 letters, digits, spaces, `_`, `-`, `.`. The 10 numbered slots in Teleport are separate and unchanged. |
| `/map` | | `/map` | Opens the map overlay (Altify M.A.P plugin). |
| `/goto` | | `/goto` | Takes you to the selected person, or the nearest within 30 m. |
| `/bring` | | `/bring` | Brings the selected person, or the nearest within 30 m, to you. |
| `/heading` | | `/heading <degrees>` | Turns you to face a heading. |

## Vehicles

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/car` | `/spawn`, `/veh` | `/car <model>` | Spawns a car in front of you. |
| `/givecar` | | `/givecar <model>` | Spawns a car and seats you in it. |
| `/spawnopt` | | `/spawnopt [inside\|upgraded\|replace [on\|off]]` | Vehicle spawn options for `/car` and the menu's vehicle list: `inside` seats you in the new car, `upgraded` fits every upgrade, `replace` removes the car you spawned before (not one you sit in). A word alone switches it; nothing shows all three. Saved. |
| `/callcar` | | `/callcar [list\|n]` | Your newest (or nth) spawned car drives to you. |
| `/dv` | `/delveh` | `/dv [force]` | Deletes the car you are in, or the nearest within 6 m. Meant to refuse during a mission unless you add `force`; the mission check does not detect missions yet. |
| `/fix` | `/repair` | `/fix` | Repairs your vehicle. |
| `/clean` | | `/clean` | Turns "always clean vehicle" on or off. |
| `/dirty` | | `/dirty` | Makes your vehicle filthy. |
| `/flip` | | `/flip [auto]` | Puts your car back on its wheels. `auto` turns auto flip on or off. |
| `/getin` | | `/getin` | Puts you in the nearest vehicle. |
| `/windows` | | `/windows` | Rolls the car windows down or up. |
| `/hop` | | `/hop` | Makes the car jump. |
| `/fav` | `/favs`, `/favourite`, `/favorite` | `/fav add [name]`, `/fav add model <model>`, `/fav spawn <n\|name>`, `/fav del <n\|name>`, `/fav list` | Favourite vehicles, kept in `favourite-vehicles.txt` beside the settings (up to 30; Reset everything keeps them). `add` keeps the car you are in or within 3 m of: its model, paint, finish, fitted parts and plate text, under the name you type or the model's name (the same name again replaces it). On foot, `add <model>` (or `add model <model>` anywhere) keeps only the model. `spawn` puts one in front of you with its look, by its number in `list` or by name (a typo spawns nothing and lists the closest names). `del` takes the number or the exact name. |
| `/cruise` | | `/cruise [on\|off\|<10-250>]` | Cruise control: holds the speed you drive at, or the speed in km/h you type. Accelerate to go faster, brake to let go. Nothing turns it on, or off when it is on. |
| `/door` | | `/door [fl\|fr\|rl\|rr\|hood\|trunk\|all]` | Opens that door of your car, or shuts it when it is open. Nothing means the door picked in Vehicles > Controls; `all` opens or shuts every door. |
| `/seat` | | `/seat [next\|driver\|<n>]` | Moves you to the next free seat of your vehicle, or to seat n: 1 is the driver's seat, 2 the front passenger seat, 3 and up the rear seats. |
| `/speedo` | | `/speedo [both\|kmh\|mph]` | Sets what the speedometer shows: km/h with mph below (both), km/h only or mph only. Saved. Nothing shows the setting. |
| `/plate` | | `/plate [text]` | Shows your car's plate, or sets it to 1 to 8 letters, digits or spaces. |
| `/gears` | | `/gears [list\|set <i> <r>\|preset close\|long\|stock]` | Shows the gearbox of your car. `set` and `preset` change only the car you sit in (checked in game on two cars of one model); `preset stock` puts the model's ratios back. |
| `/handling` | | `/handling chain \| handling dump \| handling gears [set <i> <ratio> \| preset close\|long\|stock] [dry] \| handling diff save <tag> \| handling diff <a> <b\|now> \| handling diff list \| handling verify <field\|Part+0xOFF\|all> \| handling preset list \| handling preset <name> [dry] \| handling preset stock \| handling fields [page] \| handling file save [tag] \| handling file load [tag] [dry] \| handling file list` | Dev commands for vehicle handling: read and log the car's handling, gear ratios, snapshots, diffs and presets. |
| `/vehicle` | | `/vehicle mods ...` | Dev commands for vehicle mods. |
| `/racers` | `/streetrace` | `/racers <1-4> [cruise\|race\|chase] [100-800] \| clear` | Spawns 1 to 4 street racers at 100 to 800 m, or removes them. |

## Player and body

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/panic` | | `/panic` | Stops every trainer effect that is running in the world or on you, in one go, without changing a saved setting. The full list of what it stops and what it leaves is in [FEATURES.md](FEATURES.md) (Trainer parity, part 4). Also Menu > Stop all trainer effects (panic); bindable with `/bind`. |
| `/heal` | | `/heal` | Full health. |
| `/armor` | `/armour` | `/armor` | Full armor. |
| `/revive` | | `/revive` | Back to full health. |
| `/god` | | `/god` | God mode on or off. |
| `/wanted` | | `/wanted [<0-5> [hold]\|off]` | Shows your wanted level, or sets it (0 clears it). `hold` puts it back to that level every second until `/wanted off`; the hold is saved. Never wanted wins over a hold. |
| `/noclip` | `/fly` | `/noclip` | Noclip on or off. |
| `/runspeed` | | `/runspeed [1.1-2]` | Sets how fast the Fast run switch makes you run, 1.1x to 2x (the nearest of 1.1, 1.25, 1.5, 1.75, 2). Saved. Nothing shows the speed. |
| `/swimspeed` | | `/swimspeed [1.2-2.4]` | Sets how fast the Fast swim switch makes you swim, 1.2x to 2.4x (the nearest of 1.2, 1.5, 1.8, 2.1, 2.4). Saved. Nothing shows the speed. |
| `/kill` | | `/kill` | You die and respawn. |
| `/forcefield` | | `/forcefield` | Pushes people and cars away from you, on or off. |
| `/size` | | `/size <part> <k>` | Sets the size of one body part (name or number; `face_<part>` for the face). |
| `/face` | | `/face <part> <factor>` | Sets the size of one face part, for example `/face lips 1.5`. |
| `/height` | | `/height <k> \| partner <k> \| selected <k> \| near <k> \| off` | Sets a height factor for you, your partner, the selected or nearest person, or turns it off. |
| `/undress` | | `/undress` | Takes your clothes off. |
| `/dress` | | `/dress` | Puts your clothes back on. |
| `/outfit` | `/outfits` | `/outfit save\|load\|del <name>`, `/outfit rename <old> <new>`, `/outfit list` | Named outfits, kept in `named-outfits.txt` beside the settings (up to 40; Reset everything keeps them). `save` keeps every piece you wear now (body parts left out) with the character you are; the same name again replaces it. `load` puts the pieces on and then takes off whatever you wear that is not in the outfit; it is refused on another character than the one it was saved on, and while your clothes are off (`/dress` first). `load`, `del` and `rename` take the exact name only; a typo lists the closest names. `list` marks outfits saved on another character. Quote names with spaces. Names: 1 to 24 letters, digits, spaces, `_`, `-`, `.`. Also Character & body > Clothes > Named outfits. |
| `/restore` | | `/restore` | Puts every changed outfit back. |
| `/playas` | | `/playas <model hex> <name>` | Plays as another character model. |
| `/spawnped` | `/ped` | `/spawnped <model>` | Spawns a person (names from ped-models.tsv). |

## Weapons and combat

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/giveweapon` | `/weapons` | `/giveweapon` | Gives you the weapons. |
| `/weapon` | | `/weapon` or `/weapon attach\|detach <n\|hash>` | Alone it gives you the weapons. With words it is the weapon dev command. |
| `/ammo` | | `/ammo` | Fills the ammo of the weapon in your hand to the most it can carry. |
| `/giveall` | | `/giveall` | Gives weapons to the people around you. |
| `/loadout` | | `/loadout save\|load <1-3>`, `/loadout name <1-3> [text]`, `/loadout list` | Saves your weapons to a slot, or gives you the weapons in a slot. `name` gives a slot a name (up to 24 characters; no text clears it), shown on the Weapons slot row; `list` shows every slot. |
| `/attach` | | `/attach [list\|<n\|hash>]` | Lists or puts on a mod for the weapon in your hand. |
| `/detach` | | `/detach <n\|hash>` | Takes a mod off the weapon in your hand. |
| `/airstrike` | | `/airstrike` | Airstrike gun on or off. |
| `/combat` | | `/combat status \| on\|off <aimbot\|cops\|trigger\|oneshot\|rapid\|norecoil\|gravity\|delete\|force\|teleport> \| bone head\|chest \| targets hostile\|all \| fov <0-4> \| smooth <0-4> \| aim` | The combat options (Weapons > Combat) from chat. |

## World

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/weather` | | `/weather [type]` | Sets the weather. No type lists them. |
| `/time` | `/clock` | `/time [<hh[:mm]>\|+1h\|-1h\|+30m\|freeze on\|off]` | Nothing shows the time and whether it is frozen. `7` or `7:30` sets the time to the minute. `+1h`, `-1h`, `+30m`, `-1h30m` step it from now (at most a day). `freeze on` and `freeze off` set Freeze time of day. While World > Lock time at holds an hour, the time is not set. |
| `/freeze` | | `/freeze` | Freezes the time of day, or lets it run. |
| `/timescale` | | `/timescale [1\|0.8\|0.6\|0.4\|0.2\|0.1]` | Sets the game speed. Nothing means normal speed. |
| `/snow` | | `/snow off\|light\|medium\|heavy` | Sets snow from 0 to 3. |
| `/lightning` | | `/lightning` | A flash of lightning. |
| `/event` | | `/event list\|stop\|running [all]\|scene [m [x y]]\|spots\|random\|auto <min>\|info <name>\|tp <name> [force]\|tpstart <name> [force]\|go <name> [force]\|back [force]\|entries <name>\|defs [name\|0x hash\|near [m]]\|map <name>\|start <name\|0x hash> [which] [force]\|<name> [entry, decimal or 0x hex] [force]` | Starts and stops the game's random events; `/event back` returns you to where you were. See [EVENTS.md](EVENTS.md). |
| `/rob` | | `/rob list\|check\|status\|stop\|keep <n>\|start <program> [stack] [force]\|sched off\|sched every <min>\|sched hour <h>\|sched now\|pick rotate\|random\|<program>\|cooldown <min>\|reset [program]\|tp <program> [force]` | Starts and stops robberies. Starts and `tp` take `force` as the last word to pass the mission check, which does not detect missions yet. |
| `/dir` | | `/dir list \| ...` | Director dev commands (place people, props and vehicles). |

## Story and saves

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/passmission` | | `/passmission confirm` | Passes the current mission. Without `confirm` it only says what it would do: this cannot be undone. |
| `/skipobj` | | `/skipobj confirm` | Skips the current mission objective. Without `confirm` it only says what it would do: this cannot be undone. |
| `/objective` | | `/objective` | Teleports you to the mission objective, as `/tp objective` and Teleport > To mission objective. |
| `/unlock` | | `/unlock map\|skills` | Reveals the map or unlocks skills. |
| `/maxskills` | | `/maxskills` | Sets every skill to the maximum. |
| `/nosave` | | `/nosave on\|off\|status` | `on` blocks game saves, `off` allows them again. `status`, or nothing, only shows the switch and whether saves are blocked right now; nothing also shows the usage. |
| `/freeroam` | | `/freeroam [on\|off]` | Shows or sets freeroam mode. |

## Lua (Altify Lua plugin)

These commands are listed by the core but run by the altify-lua plugin. Without the plugin they do nothing useful.

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/lua` | | `/lua <code>` | Runs one line of Lua. |
| `/luarun` | | `/luarun <file>` | Runs `scripts/<file>.lua`. |
| `/luastop` | | `/luastop` | Stops the running Lua scripts. |
| `/luaconsole` | | `/luaconsole` | Opens the Lua console window (F4 by default). |

## Tools and debugging

| Command | Aliases | Usage | What it does |
|---|---|---|---|
| `/perf` | | `/perf [reset]` | Shows the timings of the hooks and the worker, or resets them. |
| `/cam` | | `/cam off \| <angle> <distance> <z> <pitch>` | Sets a fixed camera, or turns it off. |
| `/nat` | | `/nat <native hash> [args]` | Calls a game native on your ped. For testing. |
| `/menu` | | `/menu up\|down\|left\|right\|select\|back\|open\|close\|rows \| menu goto <section> [row \| #id]` | Drives the menu as its keys do, or jumps to a section and row. |
| `/mark` | | `/mark` | Writes a marker line in the log. |
| `/pedtest` | | `/pedtest <n> [female\|male\|any] [seed] \| stop \| status` | Person spawn test commands. |
| `/stress` | | `/stress spawn\|toggle\|reload [n] [seconds] \| status \| stop` | Stress test commands. |
