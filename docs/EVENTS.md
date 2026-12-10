# Events on demand

The game runs random events in the open world: street racers, police stops, car crashes, yard sales and many more. This trainer can start them when you want, stop them, and show what is around them.

Read the warnings first.

## Warnings

- **Not during a mission.** Every way in (the menu, random and auto starts, `event start`, `event go`, `event tp`, `event tpstart`, `event back`, `event <name>` and spot visits) goes through the mission check, but the check finds no mission for now (2026-12-10 live round: the program types it looked for are taken by ambient programs too, so it refused everything in free roam). Do not start events in a mission you care about.
  What is detected: nothing; the check never refuses, and `force` is accepted but changes nothing. What was tried (live round 21): the mission HUD state, the GPS mission route slots and `SET_MISSION_FLAG` (no getter exists) read the same in free roam, during a yard sale and with an ambient robbery running; and programs of story missions run in free roam near their start points (for example `survivalcompoundtrap`, `motelrecoverrent`, `dealercontact`), so "a mission program is running" is no signal either. No mission could be started by script to sample one from the inside. `event mission` logs all of these readings at once, for the next try.
- **Saves are blocked while an event runs.** A save request followed each yard sale start in testing. Game saves are now blocked from the moment an event start arms until the event is let go (it ends, `event stop`, you go more than 250 m away, 20 minutes, or unload), and for 60 seconds after that. The same holds for event programs started with `event <name>`. If the save blocker cannot be installed, no event is started. Keep a backup of your saves anyway: a save queued before the start is not undone.
- **It may teleport you.** A start point more than 120 m away moves you to a road about 80 m short of it. `event back` takes you back to where you were; every reply that moved you says so.
- **Results are mostly from the log.** In round 16 the game window was minimized. A "pass" means the event's script ran and script people or vehicles stood at its point. Nothing was judged by eye except the yard sale (round 14).
- **`force` is not tested in game.** Its cooldown lift and restore never ran live.
- Earlier builds crashed the game on some far teleports. That was fixed, but treat this feature as experimental.

## Menu

World > Random events:

- **Stop event**: ends the event you started.
- **Auto random event**: off, 2, 5, 10, 15, 30 or 60 minutes. Saved.
- **Event row press**: what pressing an event row does: start here, teleport to the event spot, or teleport then start. Saved.
- **Start a random event now**: an event that needs no special place, with a start point within 400 m.
- **Reload event spots**: reads `eventspots.txt` again.
- One row per event, as `Friendly name [info]`.

A menu start never uses `force`, so it refuses during a mission.

## Commands

Type these in the chat box (`/event ...`) or as a line in `devcmd.txt`. Write `start`, `stop` and `force` in lower case. Event names match in any case.

| Command | What it does |
|---|---|
| `event list` | Lists the events, as `+program=Friendly name [info]`. `+` means the game has a start point for it loaded now, `-` means not. The info says how many start points, or that it needs a freeway, water, or you in your car. |
| `event start <name> [which] [force]` | Starts an event. `which` (1 to 64) picks the nth nearest definition. `force` must be the last word: it skips the mission check and lifts the event's cooldowns (put back afterwards). A name may also be a `0x` hash. |
| `event stop` | Cancels a start that is still being set up, then makes the game end the event you started. Prints how many it stopped. |
| `event defs [name \| 0x hash \| near [m]]` | Read only. With nothing: how many event definitions the game has. With a name or hash: its definitions, nearest first. `near` lists those within 150 m (or the metres given). |
| `event scene [m [x y]]` | Read only. Counts people and vehicles around the event you started (or the point given, or you): script owned, dead, burning, models, health, speed. Radius 5 to 400 m, 60 by default. |
| `event map <name>` | Read only. Shows the game ids tied to an event's program. In this build it says "no event table" (see below). |
| `event running [all]` | Lists the event scripts running now, or every script with `all`. |
| `event random` | Starts a random event near you, like the menu row. |
| `event auto <minutes>` | Starts a random event every N minutes. 0 turns it off. |
| `event info <name>` | Name, program, info and known spots of one event. |
| `event tp <name> [force]` | Teleports you to the next known spot of an event. |
| `event go <name> [force]` / `event tpstart <name> [force]` | Teleport to a spot, then watch for the game to start it / start its program there. |
| `event back [force]` | Takes you (and the vehicle you are in) back to where you were before the first event teleport. Several starts in a row go back to where the first one began. |

How a name is found: the exact program or friendly name (any case; spaces and punctuation do not count, and a name in quotes is one word), or the start of a name when only one event fits, or the `0x` hash of an unnamed program. Anything else starts nothing: the answer names the three closest events. A command word (`tp`, `go`, `stop` ...) is never read as a name, so `event tp` with the name left out shows the usage.

When an event has no start point loaded but has known spots, `event start` takes you to the next spot and watches for the game to start it there. `which` and `force` do nothing in that case.

A started event is kept until it ends, you go more than 250 m away, you run `event stop`, you start another, the trainer unloads, or 20 minutes pass.

`event start` gives up with a message when: the game build is not known, a mission runs (without `force`), another start is still waiting, you are not in free roam yet, no definition of that event is loaded near you, it already runs, or the game did not create it within 12 s.

## The event table

Some events are not named like their program (a gang or place variant, or only a hash). A table read from the game ties them to their program. This build does not carry that table: such an event is found by its name, a cooldown id or a component value instead, as before the table existed (that is how round 14 found the yard sale), and `event map` and a start that finds nothing say "no event table". Of the events below, these were tied by the table in round 16, so their results are not confirmed for this build: `yardsale`, `coppatdown`, `swatraid`, `fightchallenge`, `nakedjohn`, `stuntinfluencer`, `bridgejumpers`, `runawaycow`, `carcrash`, `freewaychallenge`, `hopoutambush`, `drivebyplayer`, `vehiclehitsquad`, `freewayprotests`.

## Which events start

The game has 218 startable programs in this list. How many have a start point loaded depends on where you are (152 and then 165 of 218 in round 16). Events that need a freeway, water, or your own car are not picked by random or auto starts.

Results from test rounds 16 and 25 (log only, see the warnings):

| Event (name for `event start`) | Result | Note |
|---|---|---|
| `yardsale` | pass | Also seen in game in round 14, with screenshots. |
| `coppatdown` | pass | 2 police cars and 3 people at the point. Ended 5 s after `event stop`. |
| `swatraid` | pass | 12 people, 5 vehicles. |
| `fightchallenge` | pass | Also passed from the menu row. |
| `touristphoto` | pass | 3 people and a car. |
| `brokendowncarracer` | pass | Car on the point, person next to it. |
| `nakedjohn` | pass | One person 20 m away. |
| `stuntinfluencer` | pass | Person on the point, vehicle 8 m away. |
| `dogthief` | pass | One person on the point. |
| `bridgejumpers` | pass | Script ran until `event stop`. |
| `runawaycow` | pass | Vehicles, trailer and one person. |
| `streetracermeet` | pass | Started by the game's own race script after a spot visit; six tuner cars. |
| `carcrash` | weak | Round 25: runs for minutes since the start switches the event's mode on; a car with four people in it 20 m from the point, no wreck shown by the numbers. A start right after a long teleport can still end at once: start it again from where you stand. |
| `freewaychallenge` | weak | Script ran on foot and in a car; the challenger's car was not identified. Needs a freeway. |
| `vehicleracing` | weak | The game runs it by itself near its spots; a race under way was not confirmed. |
| `dronerace` | fail | No script at its one spot. |
| `hopoutambush` | fail | The game made it, but no script ran (rounds 16, 19 and 25, on foot and in a car). |
| `drivebyplayer` | weak | Round 25, in your own car: the script runs and stays; whether the gang car came is not clear. On foot no script starts. |
| `vehiclehitsquad` | fail | The script ends itself within a second, standing or driving (round 25). |
| `freewayprotests` | fail | No script ran. |
| `gangexecution` | pass | Round 25: people at the point, 2 vehicles. |
| `gasfillupconfrontation` | pass | Round 25: ran 45 s. |
| `huntingaccident` | pass | Round 25: a hurt person near the point. |
| `stuckvehicle` | pass | Round 25: a car and 3 people. |
| `drivebyai` | pass | Round 25: 19 people, 4 vehicles. |
| `copscatter` | pass | Round 25: 15 people, a car on the point. |
| `seniorvigilante` | pass | Round 25: 6 people. |
| `separatedcouple` | pass | Round 25: a car with a person in it, 7 people. |
| `couchloader` | pass | Round 25: a car on the point, one person. |
| `dirtycopshakedownfoundcash` | pass | Round 25: a person on the point, a car next to it. |
| `carbomb` | weak | Round 25: script ran 29 s. |
| `alleyambush` | weak | Round 25: script ran, nothing seen near the point. |
| `dumpsterped` | fail | Round 25: the script ends itself within 2 s. |
| `nervousclerk`, `cashierquits` | fail | Round 25: the game made it, but no script ran. |

"Weak" means the script ran but the numbers cannot show that the event really happened. Every other event in `event list` is untested.

Robberies are separate: Story > Robberies and `/rob`. No recorded test has started one.
