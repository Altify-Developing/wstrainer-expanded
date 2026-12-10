# worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
"""Build the one-DLL release: the core with its data lists built in (feature `embed`), then the
loader carrying that core.

The lists (model names, vehicles, liveries, ...) are made from the game, so they are never part of
this repository: give their folder with --data. Without --data the core is built without lists
(it reads them from the data folder if a player puts them there, and the menus that need them
stay empty) and the loader still carries it, so the zip installs the same way.

usage: python tools/package.py [--data <lists folder>] [out dir]   (out: default ../dist)
Writes <out>/worldsmith-<date>-<commit>/ (worldsmith.dll, winmm.dll for CNF Larp, Install.cmd,
Uninstall.cmd, README.txt, NOTICE.md, LICENSE) and <out>/worldsmith-<date>-<commit>.zip: the release
asset, those files in a folder named worldsmith.
"""
import argparse, datetime, os, pathlib, shutil, subprocess, sys, zipfile

ws = pathlib.Path(__file__).resolve().parents[1]
LISTS = ['names.txt', 'names2.txt', 'vehicles.txt', 'props.txt', 'vehicle-names.txt', 'property-names.tsv',
         'liveries.tsv', 'unique-variants.tsv', 'vehicle-presets.tsv', 'ped-models.tsv', 'weapon-models.txt',
         'wardrobe.txt', 'appearance.txt', 'emotes.tsv', 'weapon-presets.txt', 'vehicle-slots.tsv', 'prop-catalogue.tsv', 'ipl-names.tsv', 'animals.tsv']
ap = argparse.ArgumentParser(description='Build the worldsmith release.')
ap.add_argument('--data', type=pathlib.Path, help='folder holding the data lists (never in this repo); leave out for a zip without them')
ap.add_argument('out', nargs='?', type=pathlib.Path, default=ws.parent / 'dist')
a = ap.parse_args()
if a.data is not None:
    missing = [f for f in LISTS if not (a.data / f).is_file()]
    if missing:
        sys.exit(f'{a.data}: missing {", ".join(missing)}')
out = a.out
target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR') or ws / 'target') / 'package'
env = dict(os.environ)
if a.data is not None:
    env['WORLDSMITH_DATA'] = str(a.data.resolve())

def cargo(*args, **extra):
    subprocess.run(['cargo', 'build', '--release', '--target-dir', str(target), *args], cwd=ws, check=True, env=dict(env, **extra))

if a.data is not None:
    cargo('-p', 'worldsmith-core', '--no-default-features', '--features', 'embed')
else:
    cargo('-p', 'worldsmith-core', '--no-default-features')
core = target / 'release' / 'worldsmith_core.dll'
cargo('-p', 'worldsmith', '--features', 'embed', WORLDSMITH_CORE=str(core))

commit = subprocess.run(['git', 'rev-parse', '--short', 'HEAD'], cwd=ws, capture_output=True, text=True).stdout.strip()
name = f'worldsmith-{datetime.date.today()}-{commit}'
d = out / name
shutil.rmtree(d, ignore_errors=True)
d.mkdir(parents=True)
shutil.copy(target / 'release' / 'worldsmith.dll', d / 'worldsmith.dll')
shutil.copy(d / 'worldsmith.dll', d / 'winmm.dll')
(d / 'README.txt').write_text(r'''worldsmith - in-game trainer menu. worldsmith by worldsmithh.
https://github.com/Altify-Developing/wstrainer-expanded (source, help, issues)
wstrainer-expanded is a fork of worldsmith by worldsmithh: https://github.com/worldsmithh/WorldSmithTrainerVI

Back up your saves first (Darner: F1 > PAGE > TOOLS > EXPORT SAVE). Single player only.

WHICH LAUNCHER DO YOU START THE GAME WITH?
  Darner (darner.exe), VIctory / VIctory-NVIDIA / ReVictory and other forks (victory.exe),
  Larp (larp.exe from its own installer)  ->  A
  CNF Larp and other larp builds started with series-x.cmd (LarpCity, larp-amd, ...)  ->  B

A. Darner, VIctory and its forks, Larp: Install.cmd
  1. Close the game.
  2. Double-click Install.cmd. It finds your launcher, creates its mods folder and copies
     worldsmith.dll in ([OK] for each one).
  3. Start the game and press F8 (controller: RB + D-pad left).
  Update: run Install.cmd of the new version. Remove: Uninstall.cmd.
  By hand: copy worldsmith.dll into %LOCALAPPDATA%\darner\mods\, %LOCALAPPDATA%\victory\mods\
  (ReVictory: %LOCALAPPDATA%\revictory\mods\) or %LOCALAPPDATA%\larp\mods\ (create mods if missing).

B. CNF Larp and other larp builds (no %LOCALAPPDATA% mods folder)
  Drag your larp folder onto Install.cmd. It finds larp.exe and picks the right spot by itself:
   - build with its own mods\ folder (LarpCity and the like): worldsmith.dll goes in mods\;
   - a VI-DLL-Loader install (a DLL_Loader\ folder beside larp.exe): worldsmith.dll goes in
     DLL_Loader\dlls\, so it loads alongside your other mods;
   - otherwise: a winmm.dll proxy next to larp.exe, which the game loads on its own at startup.
  It never replaces a winmm.dll that is not ours (another loader) - it tells you where to put
  worldsmith.dll instead. Then start the game as usual (series-x.cmd) and press F8.
  By hand: copy worldsmith.dll into the build's mods\ folder, or winmm.dll next to larp.exe.
  Update: run Install.cmd again. Remove: Uninstall.cmd (or delete the file it placed).

"Windows protected your PC"? The usual warning for downloaded scripts: More info > Run anyway.
The .cmd files are short text files: right-click > Edit to read them first.

KEYS
  F8 / RB + D-pad left       open / close the menu
  Up Down / D-pad            move (hold to scroll); PgUp/PgDn 10 rows, Home/End top/bottom
  Right, Enter / D-pad -> A  open, switch, run
  Left, Backspace / D-pad <- B  back; on a slider Left/Right change the value
  Tab / Y                    search every row (type: wanted, car, teleport, cash, body ...)
  F6                         do what the prompt at the screen edge suggests (menu closed)
  F5 / RB + D-pad down       first person (Menu > Keys: other keys, other combo or Off)
  While the controller drives the menu, the game ignores those buttons; a menu opened with F8
  leaves the controller to the game.

Settings, saved positions, saved people and the log (worldsmith.log) are in
%LOCALAPPDATA%\worldsmith, one set for every launcher. The mod checks the game's version and
stays off if it does not know it.

Credits: worldsmith by worldsmithh. Banner, logo and menu art by Cavs (who also tests every build).
GCSC666 (first person hotkey, Simplified Chinese, ideas), sysrootix (Russian). Controller input gate
from Z-ROX plus5. Licence: GPL-3.0-or-later with the attribution term in NOTICE.md (LICENSE).
''')
if a.data is None:
    with open(d / 'README.txt', 'a', encoding='utf-8') as f:
        f.write('''
This build carries no data lists made from the game (model names, vehicle names, liveries, wardrobe,
prop and emote lists and the like), because they cannot be published. Menus and commands that pick
from those lists show nothing or answer that the list is missing; everything else works.
''')
CRLF = '\r\n'
for src, dst in (('install.cmd', 'Install.cmd'), ('uninstall.cmd', 'Uninstall.cmd')):
    lines = (ws / 'tools' / src).read_text(encoding='utf-8').splitlines()
    (d / dst).write_bytes((CRLF.join(lines) + CRLF).encode('ascii'))
for f in ('NOTICE.md', 'LICENSE', 'THIRD-PARTY.md'):
    src = next((p for p in (ws / f, ws.parent / 'worldsmith-public' / f) if p.is_file()), None)
    if src is None:
        sys.exit(f'{f} not found: the zip must carry the licence and notice')
    shutil.copy(src, d / f)
zip_path = out / f'{name}.zip'
with zipfile.ZipFile(zip_path, 'w', zipfile.ZIP_DEFLATED) as z:
    for f in sorted(d.iterdir()):
        if f.name != 'RELEASE-NOTES.md':
            z.write(f, f'worldsmith/{f.name}')
print(f'{d / "worldsmith.dll"} ({(d / "worldsmith.dll").stat().st_size // 1024} KB), {zip_path}')
