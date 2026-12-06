# worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
"""Build the one-DLL release: the core with its data lists built in (feature `embed`), then the
loader carrying that core.

The lists (model names, vehicles, liveries, ...) are made from the game, so they are never part of
this repository: give their folder with --data. Without them only a development build can be made
(`cargo build --release`), which reads the lists from beside the DLL instead.

usage: python tools/package.py --data <lists folder> [out dir]   (out: default ../dist)
Writes <out>/worldsmith-<date>-<commit>/ (worldsmith.dll, Install.cmd, Uninstall.cmd, README.txt)
and a zip of that folder.
"""
import argparse, datetime, os, pathlib, shutil, subprocess, sys

ws = pathlib.Path(__file__).resolve().parents[1]
LISTS = ['names.txt', 'names2.txt', 'vehicles.txt', 'props.txt', 'vehicle-names.txt', 'property-names.tsv',
         'liveries.tsv', 'unique-variants.tsv', 'vehicle-presets.tsv', 'ped-models.tsv', 'weapon-models.txt']
ap = argparse.ArgumentParser(description='Build the worldsmith release.')
ap.add_argument('--data', type=pathlib.Path, required=True, help='folder holding the data lists (never in this repo)')
ap.add_argument('out', nargs='?', type=pathlib.Path, default=ws.parent / 'dist')
a = ap.parse_args()
missing = [f for f in LISTS if not (a.data / f).is_file()]
if missing:
    sys.exit(f'{a.data}: missing {", ".join(missing)}')
out = a.out
target = ws / 'target' / 'package'
env = dict(os.environ, WORLDSMITH_DATA=str(a.data.resolve()))

def cargo(*args, **extra):
    subprocess.run(['cargo', 'build', '--release', '--target-dir', str(target), *args], cwd=ws, check=True, env=dict(env, **extra))

features = 'embed'
cargo('-p', 'worldsmith-core', '--no-default-features', '--features', features)
core = target / 'release' / 'worldsmith_core.dll'
cargo('-p', 'worldsmith', '--features', 'embed', WORLDSMITH_CORE=str(core))

commit = subprocess.run(['git', 'rev-parse', '--short', 'HEAD'], cwd=ws, capture_output=True, text=True).stdout.strip()
name = f'worldsmith-{datetime.date.today()}-{commit}'
d = out / name
shutil.rmtree(d, ignore_errors=True)
d.mkdir(parents=True)
shutil.copy(target / 'release' / 'worldsmith.dll', d / 'worldsmith.dll')
(d / 'README.txt').write_text('''worldsmith (experimental) - in-game trainer menu

Easiest: double-click Install.cmd. It finds Darner (in every place it keeps its home), VIctory and
its forks, and Larp, creates the mods folder and copies the DLL; run it again to update.
Uninstall.cmd removes it.

A launcher with no mods folder (the CNF build of Larp): keep this folder, double-click cnf-larp-inject.cmd,
then start the game as usual (series-x.cmd). It waits for larp.exe and loads worldsmith.dll from
here into it; run it before each game start. Another launcher's exe: cnf-larp-inject.cmd <exe name>.

By hand: copy worldsmith.dll into your launcher's mods folder (Darner: %LOCALAPPDATA%\\darner\\mods\\;
create the folder if it is not there) and start the game. That one file is the whole mod. Settings,
saved positions and a small error log are kept in %LOCALAPPDATA%\\worldsmith, one set for every launcher.

F8 opens the menu. Arrows or numpad: up/down move, right or Enter open/run, left or Backspace back,
PgUp/PgDn jump 10 rows, Home/End go to the top/bottom. Rows with a value (speeds, counts, levels,
weather, time of day, menu position) are sliders: left/right change the value, Backspace goes back.
Rows marked > open a sub-category.
Search: Tab on any page (or Enter on the search bar at the top of the main menu), then type a few
letters (wanted, god, car, teleport, cash): every row of every section is found as you type. Up/Down
pick a result, Enter runs it (or opens it), Esc or Backspace on an empty search goes back to where
you were. While you type, the game does not see your keys.
Rows only show when they apply (Fix car when the car is damaged, Unlock when it is locked, ...).
With the menu closed, a small prompt appears when something it can handle turns up (a tracker in
your car, a car on its side, a locked car, a wanted level): F6 does it, F8 opens the menu on it.

  Player       invincible (god mode), Damage proofs > (bullet, fire, explosion, stagger, fall),
               infinite stamina and focus, fast run, super strength, no ragdoll, noclip + speed,
               fly (jetpack), heal, armor (vest), fast regen, Camera > (first person, free camera,
               hide HUD, see-through me). Noclip, fly and free camera close the menu when turned on.
  Character & body  switch Jason / Lucia, play as the nearest person, Vicki or Mandy, back to
               yourself, Clothes > (take all off, put back on), Body shape > (chest and other body physics)
  Reputation   Jason/Lucia relationship, criminal status of each
  Weapons      give weapons, infinite ammo, no reload, explosive ammo, fire ammo, weapons anywhere
  Police       clear wanted level and heat, wanted +1, never wanted, police ignore me,
               everyone ignores me, max wanted level, suspect stars (lock)
  People       spawn people (x1 / x10 / x20) and enemies, spawn a copy of the nearest person,
               Saved people > (10 slots: Enter spawns, an empty slot saves the closest person,
               Right saves over), bodyguards, outfits and clothes, nearby people
  Vehicles     My vehicles > (bring mine, make this one mine, call from a garage, copy, remove,
               tracker, autopilot to the waypoint), Vehicle tuning > (fix, flip, max out, boost,
               refuel, infinite fuel, invincible, auto-repair, nitrous), Vehicle looks > (always clean,
               filthy, random looks, paint, finish, unique looks, variants, dirt colour), spawn any of
               327 vehicles, get in, bring nearest, lock/unlock, remove spawned, Controls > (engine,
               lights, doors, hazard lights, speedometer: a dial, bottom right)
  World        ESP (people, vehicles, loot: guns, ammo, cash, drugs; range), weather, no rain, time of
               day, freeze time, slow motion, people and traffic levels, aggressive traffic, riot
               (people around fight each other), anyone can die (story characters too: missions may
               break), clear area, kill everyone near, nuke the waypoint, props, buildings
  Story        to the mission objective, skip checkpoint, auto-skip checkpoint on fail, skip
               cutscenes
  Teleport     waypoint, 50 m forward, 20 m up, 10 saved positions (Enter: save an empty slot
               or go to a saved one, Right: save over it; in a car, the car comes along)
  Money & clothes  wallet & bank status, cash, no wallet limit, fill the bank, empty the bank
               (Enter twice), your clothes
  Menu: corner where the menu sits. Keys >: rebind F8 (open the menu) and F6 (act on a prompt) to
  any F-key. Settings are kept between sessions; Reset everything (main page, Enter twice) turns
  every feature off and puts the picks back (saved positions, saved people and keys stay).
  Unload worldsmith (main page, Enter twice) takes the mod out of the running game; it is back
  after a game restart.

Credits: banner and logo art by Cavs.

Experimental: back up your saves first (Darner F1 > PAGE > TOOLS > EXPORT SAVE).
It checks the game's version and stays off if it does not match.
''')
CRLF = '\r\n'
for src, dst in (('install.cmd', 'Install.cmd'), ('uninstall.cmd', 'Uninstall.cmd'), ('cnf-larp-inject.cmd', 'cnf-larp-inject.cmd'), ('cnf-larp-inject.ps1', 'cnf-larp-inject.ps1')):
    lines = (ws / 'tools' / src).read_text(encoding='utf-8').splitlines()
    (d / dst).write_bytes((CRLF.join(lines) + CRLF).encode('ascii'))
zip_path = shutil.make_archive(str(out / name), 'zip', d)
print(f'{d / "worldsmith.dll"} ({(d / "worldsmith.dll").stat().st_size // 1024} KB), {zip_path}')
