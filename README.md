<p align="center">
  <img src="images/banner.png" alt="WorldSmith trainer" width="100%">
  <br><sub>Banner and logo art by <b>Cavs</b></sub>
</p>

# wstrainer-expanded

wstrainer-expanded is a fork of **worldsmith by worldsmithh**, an in-game trainer menu for the
single player game, loaded by the emulator builds (launchers) Darner, VIctory and its forks, Larp
and CNF Larp. It runs on the game's own script commands and does not patch the game's code. The
fork keeps everything upstream has and adds a chat box with slash commands, random events and
robberies on demand, body sizes, a Director scene builder, a handling editor, multiplayer and other
extras through plugin DLLs, and more; the list below says how well each part is tested. Single
player only, no game files included: you bring your own copy of the game.

Version 0.1.0. Menu > Plugins shows the version on its first row. What changed:
[CHANGELOG.md](CHANGELOG.md).

## Documentation

- [INSTALL.md](INSTALL.md): what you need, where each file goes, update, remove, antivirus, logs,
  bug reports.
- [docs/FEATURES.md](docs/FEATURES.md): every added feature, how to use it and its test status.
  Where any other page differs, this one is right.
- [docs/CHAT-COMMANDS.md](docs/CHAT-COMMANDS.md): every chat command.
- [docs/EVENTS.md](docs/EVENTS.md): starting the game's random events, with test results.
- [docs/PLUGINS.md](docs/PLUGINS.md): installing plugins, the plugin API (1.9), a minimal example.
- [CHANGELOG.md](CHANGELOG.md), [RELEASE.md](RELEASE.md) (how a release is made),
  [THIRD-PARTY.md](THIRD-PARTY.md) (dependency licences), [CONTRIBUTING.md](CONTRIBUTING.md).

## The four repositories

| Repository | What it is |
|---|---|
| [wstrainer-expanded](https://github.com/Altify-Developing/wstrainer-expanded) (this one) | The trainer: `worldsmith.dll`, the menu, the chat box and the plugin loader. |
| [altify-mp](https://github.com/Altify-Developing/altify-mp) | Altify MP plugin: multiplayer, peer to peer with a pass (`/host`, `/join`). |
| [altify-map](https://github.com/Altify-Developing/altify-map) | Altify M.A.P plugin: the F2 map with a 3D mode, layers, search and teleports. |
| [altify-lua](https://github.com/Altify-Developing/altify-lua) | Altify Lua Executor plugin: Lua 5.4 scripts and the F4 Lua console. |

Upstream: [worldsmithh/WorldSmithTrainerVI](https://github.com/worldsmithh/WorldSmithTrainerVI).

## Features added by the fork, and their status

Status words, as in [docs/FEATURES.md](docs/FEATURES.md): **verified** (seen working in the game),
**log only** (the log says it worked, nobody looked at the screen), **untested** (built and unit
tested at most). Back up your saves before you try anything that is not verified.

| Feature | How to use it | Status |
|---|---|---|
| Block game saves | Story > Block game saves (on by default), `/nosave` | verified |
| Body sizes and face sliders | Character & body > Body sizes, `/size`, `/face` | verified |
| Partner swap, Play as Vicki or Mandy | Character & body, `/playas` | verified (the swap's repair path untested) |
| Street racers | World > Spawn street racers, `/racers` | verified (cruise mode) |
| Emotes and twerk styles | Actions, `/e` | verified |
| Group activities | Actions, `/group` | some verified |
| Skip checkpoint | Story | verified; pass mission log only |
| Random events | World > Random events, `/event` | yard sale verified, about 22 log only, 5 weak, 7 fail, rest untested |
| Event name matching, save hold, `/event back` | `/event start`, `/event back` | verified |
| Height | Body sizes > Height, `/height` | partly verified: feet float or sink |
| Gear ratios | `/gears set`, `/gears preset` | verified on two cars (driving not checked) |
| Handling editor | Vehicles > Handling | reading log only; writes switched off |
| Teleports (sky, vehicle, nearest, landmarks) | Teleport, `/tp`, `/sky`, `/tpv`, `/tpnear` | log only, a few seen working |
| Chat box and commands | `/`, `/help` | commands log only; the box untested by eye |
| Plugins | `plugins` folder beside `worldsmith.log`, Menu > Plugins | log only |
| Walk styles and moods, performance counters | `/walk`, `/mood`, `/perf` | log only |
| Director scene builder | `/dir` | untested in play; presets placed in the log |
| Robberies | Story > Robberies, `/rob` | untested |
| Plate text, weapon attachments | `/plate`, `/attach` | untested |
| Freeroam | Story > Freeroam, `/freeroam` | untested |
| Combat suite, custom workouts and poses | Weapons > Combat, Actions | untested |
| Trainer extras (force field, airstrike gun, time scale, car hop and more) | menus, chat | untested |
| Seat switch, doors, cruise control, wanted hold, `/ammo`, `/lastcar`, speedometer units, key binder, spawn options | Vehicles, Police, Weapons, Teleport, chat | untested |
| Run and swim speed, clock, named positions, favourite vehicles, chat macros, panic | Player, World, Teleport, Vehicles, Menu, chat | untested |

Known limits: the mission check before events, robberies and `/dv` does not detect missions yet;
keep those features out of missions you care about. More in [docs/FEATURES.md](docs/FEATURES.md#read-this-first).

## Keys and commands

| Key | What it does |
|---|---|
| F8 | Open or close the menu (Menu > Keys changes it) |
| Up / Down, Page Up / Page Down, Home / End | Move |
| Right or Enter | Open a section, use a row |
| Left / Right | Change a value |
| Left, Backspace | Back |
| Tab | Search every row |
| F6 | Do what the prompt suggests |
| `/` | Open the chat box (`/chatkey t` moves it to T) |
| F2 | Altify M.A.P (plugin) |
| F4 | Altify Lua Executor console (plugin) |
| Y | Altify MP chat (plugin) |

The numpad works too (8 / 2 / 4 / 6 move, 5 use, 0 back). On a controller: RB + D-pad left opens
the menu, the D-pad moves, A uses, B goes back, Y searches; RB + D-pad down switches first person.

Chat commands are typed in the chat box. `/help` lists them a page at a time, `/help <command>`
shows one, and [docs/CHAT-COMMANDS.md](docs/CHAT-COMMANDS.md) has them all. Some to start with:
`/tp` (waypoint), `/car <model>`, `/event list`, `/nosave status`, `/bind F9 /heal`, `/panic`.

## Install

Short version: download the `worldsmith-….zip` from Releases, close the game, run `Install.cmd`
(larp builds: drag the larp folder onto it), start the game and press F8. Plugins go in the
`plugins` folder inside the trainer's data folder, the folder that holds `worldsmith.log`
(usually `%LOCALAPPDATA%\worldsmith`). The full steps for every launcher, updating, removing and
reporting a bug are in [INSTALL.md](INSTALL.md).

## Upstream features

Everything upstream worldsmith has is still in the fork:

| Section | What you get |
|---|---|
| **Player** | God mode, bulletproof, fireproof, explosion proof, no ragdoll, stagger proof, no fall damage, infinite ammo, no reload, explosive ammo, unlimited focus, infinite stamina, fast regen, armor vest, noclip with 4 fly speeds, first person, heal, give weapons, weapons anywhere, cash, fill the bank, Jason & Lucia relationship (max, keep max), no clothes |
| **Police** | Clear wanted level and heat, wanted +1, never wanted, police ignore me, everyone ignores me, criminal status (pick, lock) |
| **Vehicles** | Spawn any of 327 vehicles (cars, bikes, planes, helicopters, boats), get in, bring nearest, lock / unlock, remove spawned, customise, flying car, My music as the radio |
| **My cars** | Make the car you're in yours, call any car from your garages, copy, remove, remove trackers |
| **Car tuning** | Fix, flip upright, boost, refuel, infinite fuel, can't be damaged, auto-repair, always clean, make it filthy, nitrous, more power, paint, finish, unique looks, randomize, randomize maxed out |
| **World** | ESP, people and traffic levels, weather, no rain, slow motion, time of day, freeze time, skip cutscenes, spawn people and enemies from 2,715 models, outfits, clothing layers, bodyguards, nearby people: freeze, invincible, flee, calm, angry |
| **Teleport** | Map waypoint, mission objective, skip checkpoint, 50 m forward, 20 m up, saved positions |
| **Camera** | Field of view, graphics sliders, game speed, hide me |

## Translations

The menu is translated by players: one file per language in [`translations/`](translations),
picked in game under Menu > Language. A change that adds a menu string adds it to every language
in the same change ([AGENTS.md](AGENTS.md), [CONTRIBUTING.md](CONTRIBUTING.md)).

## Building

Rust (stable), Windows x64:

```powershell
cargo test --release --locked
cargo build --release --locked
```

`target\release` then holds `worldsmith.dll` (the loader a launcher loads) and
`worldsmith_core.dll` (the trainer, hot-reloaded while the game runs: put a `worldsmith.dev` file
holding the core's path beside the loader). The player release is one DLL with the core built in:
`python tools\package.py`. It carries no data lists: those are made from the game, so they are
never in this repository or a release (`--data <folder>` builds them in for a private build). CI ([.github/workflows/ci.yml](.github/workflows/ci.yml))
runs the same test and build on every push.

## Credits

- **worldsmith by worldsmithh and the worldsmith contributors**: the trainer this fork is built on
  (<https://github.com/worldsmithh/WorldSmithTrainerVI>).
- **Cavs**: banner, logo and menu theme art ([assets/CREDITS.md](assets/CREDITS.md)).
- Translations and fixes credited upstream: Português (Brasil) by STuchu, status messages in every
  language by Coalmeow, a crash fix with Pedro-Ponteiro, the menu under Wine by nullexxx.
- [openrage](https://github.com/ragetools/openrage) (MIT): archive and script tools used for
  research.
- The reverse-engineering community index and the native databases it lists.
- Fonts in the images: [Lilita One](https://fonts.google.com/specimen/Lilita+One) and
  [Fredoka](https://fonts.google.com/specimen/Fredoka), SIL Open Font License.
- Rust crates: [THIRD-PARTY.md](THIRD-PARTY.md).

## License

[GPL-3.0-or-later](LICENSE). Banner and logo art by Cavs ([assets/CREDITS.md](assets/CREDITS.md)).
Reusing, porting or re-implementing anything from here (code or method)? Credit **"worldsmith by worldsmithh"**: see [NOTICE.md](NOTICE.md).

---

<p align="center"><sub>Single player only. Not affiliated with the game's publisher or with any launcher.</sub></p>
