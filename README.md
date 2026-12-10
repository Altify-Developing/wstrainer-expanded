<p align="center">
  <img src="images/banner.png" alt="WorldSmith trainer" width="100%">
  <br><sub>Banner and logo art by <b>Cavs</b></sub>
</p>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/worldsmithh/WorldSmithTrainerVI?label=DOWNLOAD&style=for-the-badge&color=e5533d" alt="Download"></a>
  <img src="https://img.shields.io/badge/WORKS%20WITH-DARNER%20%C2%B7%20LARP%20%C2%B7%20CNF%20LARP%20%C2%B7%20EVERY%20VICTORY%20FORK-17a398?style=for-the-badge" alt="Darner, Larp, CNF Larp and every VIctory fork">
  <img src="https://img.shields.io/badge/MENU-F8-f2b134?style=for-the-badge&labelColor=16130f" alt="F8">
  <img src="https://img.shields.io/badge/ONE-DLL-3d7be5?style=for-the-badge" alt="One DLL">
</p>

<h3 align="center">Press F8. It knows what you need.</h3>
<p align="center">Not a cheat list: a menu that reads the room, built on the game's own commands.</p>

---

## Documentation

This is wstrainer-expanded, a fork of worldsmith by worldsmithh with extra features. The pages below cover what the fork adds and how well each part is tested.

- [docs/FEATURES.md](docs/FEATURES.md): every added feature, how to use it, and its test status.
- [docs/CHAT-COMMANDS.md](docs/CHAT-COMMANDS.md): all chat commands.
- [docs/EVENTS.md](docs/EVENTS.md): starting the game's random events, with test results and warnings.
- [docs/PLUGINS.md](docs/PLUGINS.md): installing plugins, the plugin API, and a minimal example.
- [docs/CHANGELOG.md](docs/CHANGELOG.md): what changed in the fork, by date.

FEATURES.md is the single source of truth for the fork: where an older guide says otherwise, FEATURES.md is right.

The sections below are upstream's: [Install](#install), [New in this update](#new-in-this-update), [Only in worldsmith](#only-in-worldsmith), [The menu](#the-menu), [Everything else](#everything-else), [Keys](#keys), [Translations](#translations), [Building](#building), [Built the game's way](#built-the-games-way), [Credits](#credits), [License](#license).

## Install

Before you start, **back up your saves** (in Darner: F1 › PAGE › TOOLS › EXPORT SAVE).

**Which launcher do you start the game with?** Find your row, then follow only that section.

| Your launcher | How you start the game | Install with |
|---|---|---|
| **Darner** | `darner.exe` | [A. `Install.cmd`](#a-darner-victory-and-its-forks-larp-installcmd) |
| **VIctory**, VIctory-NVIDIA, ReVictory and the launchers built on them | `victory.exe` | [A. `Install.cmd`](#a-darner-victory-and-its-forks-larp-installcmd) |
| **Larp** | `larp.exe`, installed by its own installer | [A. `Install.cmd`](#a-darner-victory-and-its-forks-larp-installcmd) |
| **CNF Larp** and other larp builds (LarpCity, larp-amd, ...) | `series-x.cmd` | [B. Drag the larp folder onto `Install.cmd`](#b-cnf-larp-and-other-larp-builds) |

Your settings, saved positions and saved people are shared by every launcher: switch launchers and
they come along.

### A. Darner, VIctory and its forks, Larp: `Install.cmd`

<p align="center"><img src="images/install.svg" alt="Download, double-click Install.cmd, press F8" width="100%"></p>

**1. Download.** Open **[Releases](../../releases/latest)** and, under *Assets*, click the
**`worldsmith-….zip`**. Right-click it › **Extract All**, then open the `worldsmith` folder inside. (Or click just
**`worldsmith.dll`** and **`Install.cmd`**: they land side by side in Downloads.)

**2. Double-click `Install.cmd`.** It finds your launcher, creates the `mods` folder if it's missing,
copies the mod in, and tells you where it went:

```
  [OK] Installed for darner:  C:\Users\you\AppData\Local\darner\mods\worldsmith.dll
  Done. Start the game and press F8 to open the menu.
```

**3. Start the game and press F8** (controller: **RB + D-pad left**). The menu opens at the top left.

**Updating:** download the new zip and run its `Install.cmd`. It replaces the old version and keeps
your settings.

<details>
<summary><b>Rather do it by hand?</b></summary>

Copy `worldsmith.dll` into your launcher's `mods` folder (paste the path into the File Explorer
address bar). **No `mods` folder yet? Just create it.**

| Launcher | Folder |
|---|---|
| Darner | `%LOCALAPPDATA%\darner\mods\` |
| VIctory and its forks | `%LOCALAPPDATA%\victory\mods\` (ReVictory: `%LOCALAPPDATA%\revictory\mods\`) |
| Larp | `%LOCALAPPDATA%\larp\mods\` |

</details>

### B. CNF Larp and other larp builds

These builds keep no mods folder in `%LOCALAPPDATA%`, so `Install.cmd` needs to be told where your
larp folder is. After that **the game loads the mod by itself**: nothing to run before each play.

**1. Download.** From **[Releases](../../releases/latest)**, download the **`worldsmith-….zip`**,
right-click it › **Extract All**, and open the `worldsmith` folder inside.

**2. Close the game, then drag your larp folder** (the one with `series-x.cmd` and `bin`) **onto
`Install.cmd`.** It finds `larp.exe` and picks the right spot by itself:

- a build with its **own `mods` folder** (LarpCity and the like): `worldsmith.dll` goes into `mods`;
- a **[VI-DLL-Loader](https://github.com/outcome/VI-DLL-Loader)** install (a `DLL_Loader` folder
  beside `larp.exe`): `worldsmith.dll` goes into `DLL_Loader\dlls`, next to your other mods;
- otherwise: a **`winmm.dll`** next to `larp.exe` (the same file as `worldsmith.dll`), which the
  game loads on its own at startup.

It **never replaces a `winmm.dll` that isn't ours** (other mod loaders use that name too); it tells
you where to put `worldsmith.dll` instead.

**3. Start the game as usual** (`series-x.cmd`) and press **F8** (controller: **RB + D-pad left**).

**By hand:** copy `winmm.dll` next to `larp.exe` (CNF Larp's `bin` folder), or `worldsmith.dll` into
the build's `mods` folder. **Linux (Wine/Proton):** set `WINEDLLOVERRIDES="winmm=n,b"` so the game
uses that `winmm.dll`.
**Updating:** drag the folder onto the new `Install.cmd`. **Removing:** drag it onto `Uninstall.cmd`
(it only removes files that are ours).

### Windows warnings and problems

> **Windows says "Windows protected your PC"?** That's the normal warning for any downloaded
> script. Click **More info** › **Run anyway**. `Install.cmd` and `Uninstall.cmd` are short text
> files: right-click › **Edit** to read every line first.

<details>
<summary><b>Something not working?</b></summary>

| What you see | What to do |
|---|---|
| F8 does nothing (A) | Make sure the DLL is in the `mods` folder of the launcher you actually start, then restart the game. |
| F8 does nothing (larp builds) | Drag the larp folder onto `Install.cmd` again and check it printed `[OK]`. On Linux, set `WINEDLLOVERRIDES="winmm=n,b"`. |
| `Install.cmd` says a `winmm.dll` *is already there* | Another mod loader uses that name. Put `worldsmith.dll` in that loader's own mods folder instead. |
| `Install.cmd` says *no launcher folder found* | Start your launcher once and close it, then run `Install.cmd` again. On a larp build, use B instead. |
| `Install.cmd` says *could not copy* | Close the game first: it keeps the DLL open while running. |
| The menu stays off after a game update | worldsmith only runs on game versions it knows. Grab the newest release. |
| You want it gone | A: double-click `Uninstall.cmd` (in the zip). B: drag the larp folder onto `Uninstall.cmd`. Your settings stay in `%LOCALAPPDATA%\worldsmith`; delete it too for a clean slate. |

</details>

---

## New in this update

- **Larp builds load the mod by themselves**: CNF Larp, LarpCity and the others need no loader window any more ([Install › B](#b-cnf-larp-and-other-larp-builds)). `Install.cmd` works with VI-DLL-Loader and with builds that have their own `mods` folder, and never replaces another mod's files.
- **Wardrobe & Appearance**: any clothing piece, hair and tattoos for the character you play; **What you wear**, **Saved looks**, **Body shape**, **Jiggle fine tune**.
- **Weapons**: every weapon and variant, loadouts, carry all, no spread, infinite ammo.
- **Vehicles**: **Customise** like the customs shop, **Flying car**, **My music** as the radio.
- **Bodyguards** page (presets, invincible), **Play as an animal**, **Dances & emotes**, **Teleport gun**, **Into the nearest train**, **Go back**.
- **World**: clock & date, every weather type, interiors, traffic switches, the whole props catalogue; **Skip intro movies**, **Skip mission**.
- **Camera**: **Field of view**, **Graphics** sliders (depth of field, motion blur, colour filter, chromatic aberration), **Game speed**, **Hide me**.
- **Português (Brasil)** by STuchu, and every status message now in your language (by Coalmeow).
- **Fixes**: a Riot crash (with Pedro-Ponteiro), the menu under Wine (nullexxx), the free camera, undressing.

---

## Only in worldsmith

<table>
<tr>
<td width="50%" valign="top">
<img src="images/art-fp.svg" alt="First person" width="100%">
<h3>First person, anytime</h3>
The game only gave you first person through a phone glitch, and then patched it out.
worldsmith makes it a switch: on foot and behind the wheel, and back to your normal camera
whenever you want.
</td>
<td width="50%" valign="top">
<img src="images/art-rep.svg" alt="Your reputation" width="100%">
<h3>Your reputation, your call</h3>
Set <b>Jason &amp; Lucia's relationship</b> to the max and keep it there, whatever the story does.
Pick your <b>criminal status</b>, the tier the law knows you by, and lock it: no more drifting up or down.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="images/art-mine.svg" alt="Make any car yours" width="100%">
<h3>Make any car yours. For real.</h3>
Sit in any car and make it your <b>active car</b>: it gets your map marker, your old one goes
back to the garage, and the game's own phone app treats it as yours. Call any car from any
garage, with its exact look. Advanced trackers? Gone.
</td>
<td width="50%" valign="top">
<img src="images/art-guards.svg" alt="Bodyguards that fight" width="100%">
<h3>Bodyguards that fight</h3>
Five guards who follow you the way your partner does: they keep up, jump in your car, and
open fire on whoever comes for you. Pick from <b>2,715 people</b>, story characters included,
or run a <b>Mandy &amp; Vicki</b> squad. Every guard gets a different gun and outfit.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="images/art-aware.svg" alt="A menu that knows" width="100%">
<h3>A menu that knows</h3>
Rows show up only when they make sense: <i>Fix car</i> when it's damaged, <i>Flip upright</i>
when it's on its roof, <i>Unlock</i> next to a locked car. With the menu closed, a prompt pops up
when something needs you: <b>F6</b> does it, <b>F8</b> opens the menu right on it
(<i>Camera &amp; GUI &rsaquo; Hide prompts</i> turns the prompts off).
</td>
<td width="50%" valign="top">
<img src="images/art-heat.svg" alt="Clear wanted and heat" width="100%">
<h3>Clear wanted <i>and</i> heat</h3>
Other menus drop your stars and leave the rest. worldsmith clears what the police remember:
crime records, <b>outfit heat</b> and <b>appearance heat</b>, the same way the game does after a
mission reset. Want a reputation instead? Pick a criminal tier and lock it.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="images/art-skip.svg" alt="Skip the hard part" width="100%">
<h3>Skip the hard part</h3>
Stuck on a stage? <b>Skip checkpoint</b> uses the game's own skip. Or let it skip for you when you
fail. Skip cutscenes, and teleport straight to the mission objective.
</td>
<td width="50%" valign="top">
<img src="images/art-esp.svg" alt="ESP" width="100%">
<h3>ESP that lines up</h3>
Boxes and labels on people, police, hostiles and vehicles, through walls, up to 400 m. Drawn on
its own overlay and matched to the game's own screen math, so the boxes sit exactly on target.
</td>
</tr>
</table>

## The menu

<p align="center">
  <img src="images/menu-main.png" alt="Main menu" width="32%">
  <img src="images/menu-player.png" alt="Player" width="32%">
  <img src="images/menu-world.png" alt="People" width="32%">
</p>
<p align="center"><sub>Real renders from the mod. ON / OFF switches, a hint for every row, one row per feature.</sub></p>

## Everything else

<p align="center">
  <img src="images/features.svg" alt="All features" width="100%">
</p>

<details>
<summary><b>The full list</b></summary>

| Section | What you get |
|---|---|
| **Player** | God mode · bulletproof · fireproof · explosion proof · no ragdoll · stagger proof · no fall damage · infinite ammo · no reload · explosive ammo · unlimited focus · infinite stamina · fast regen · armor vest · noclip with 4 fly speeds · first person · heal · give weapons · weapons anywhere · cash · fill the bank · Jason & Lucia relationship (max, keep max) · no clothes |
| **Police** | Clear wanted level and heat · wanted +1 · never wanted · police ignore me · everyone ignores me · criminal status (pick, lock) |
| **Vehicles** | Spawn any of 327 vehicles (cars, bikes, planes, helicopters, boats) · get in · bring nearest · lock / unlock · remove spawned |
| **My cars** | Make the car you're in yours · call any car from your garages · copy · remove · remove trackers |
| **Car tuning** | Fix · flip upright · boost · refuel · infinite fuel · can't be damaged · auto-repair · always clean · make it filthy · nitrous · more power · paint · finish · unique looks · randomize · randomize maxed out |
| **World** | ESP · people and traffic levels · weather · no rain · slow motion · time of day · freeze time · skip cutscenes · spawn people and enemies ×1 / ×10 / ×20 from 2,715 models · outfits · clothing layers · bodyguards · nearby people: freeze, invincible, flee, calm, angry |
| **Teleport** | Map waypoint · mission objective · skip checkpoint · 50 m forward · 20 m up · saved positions |

</details>

## Keys

| Key | |
|---|---|
| **F8** | open / close the menu |
| **↑ ↓** | move |
| **→ / Enter** | open, run, switch |
| **← / Backspace** | back |
| **F6** | do what the prompt suggests |
| **F2** | open / close Altify M.A.P (plugin: altify_map.dll) |
| **F4** | open / close the Altify Lua Executor console (plugin: altify_lua.dll) |

Plugins: put plugin DLLs in `mods\worldsmith\plugins\`; they load with worldsmith and Menu > Plugins lists them with their versions. Altify M.A.P (https://github.com/Altify-Developing/altify-map) and the Altify Lua Executor (https://github.com/Altify-Developing/altify-lua) are plugins.

Numpad works too (8 / 2 / 4 / 6 move, 5 open or run, 0 back). Your settings are saved between sessions.

**On a controller** the whole menu works too:

| Button | |
|---|---|
| **RB + D-pad left** | open / close the menu (the controller drives it) |
| **D-pad ↑ ↓** | move (hold to scroll) |
| **D-pad → / A** | open, run, switch |
| **D-pad ←** | back, or less on a slider |
| **B** | back (closes on the first page) |
| **Y** | search |
| **RB + D-pad down** | first person (not while the controller drives the menu; Menu › Keys: pick another or Off) |

While the controller drives the menu, the game ignores those buttons (no phone, no jumping) and
your character stands still; the right stick still looks around. A menu opened with F8 leaves the
controller to the game.

## Translations

The menu can speak your language, and the translations are made by players: one file per
language in [`translations/`](translations), picked in game under **Menu > Language**. Every
release includes every language that's there. Want to add yours, or fix one? See
[CONTRIBUTING.md](CONTRIBUTING.md).

## Building

The source is all here: Rust, Windows x64. You need [Rust](https://rustup.rs) (stable).

```powershell
cargo test --release
cargo build --release
```

`target\release` then holds `worldsmith.dll` (the loader a launcher loads) and `worldsmith_core.dll`
(the mod, hot-reloaded while the game runs: put a `worldsmith.dev` file holding the core's path
beside the loader). The release is one DLL with the core and its data lists built in:
`python tools\package.py --data <folder>`. Those lists (model names, vehicles, liveries, ...) are
made from the game, so they are never in this repository.

## Built the game's way

worldsmith runs on the game's own script commands, the same ones its missions use. That's why
your cars, your guards and your money behave like the real thing. It never patches the game's
code, it runs beside the launcher's own features, and if anything inside the mod goes wrong it
stops that one thing, never the game.

## Credits

- [openrage](https://github.com/ragetools/openrage) (MIT): archive and script tools used for research.
- The reverse-engineering community index and the native databases it lists.
- Fonts in the images: [Lilita One](https://fonts.google.com/specimen/Lilita+One) and [Fredoka](https://fonts.google.com/specimen/Fredoka), SIL Open Font License.

## License

[GPL-3.0-or-later](LICENSE). Banner and logo art by Cavs ([assets/CREDITS.md](assets/CREDITS.md)).
Reusing, porting or re-implementing anything from here (code or method)? Credit **"worldsmith by worldsmithh"**: see [NOTICE.md](NOTICE.md).

---

<p align="center"><sub>Single player only. Not affiliated with the game's publisher or with any launcher.</sub></p>
