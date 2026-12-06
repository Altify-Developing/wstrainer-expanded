# worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.
"""Build the one-DLL release: the core with its data lists built in (feature `embed`), then the
loader carrying that core.

The lists (model names, vehicles, liveries, ...) are made from the game, so they are never part of
this repository: give their folder with --data. Without them only a development build can be made
(`cargo build --release`), which reads the lists from beside the DLL instead.

usage: python tools/package.py --data <lists folder> [out dir]   (out: default ../dist)
Writes <out>/worldsmith-<date>-<commit>/ (worldsmith.dll, Install.cmd, Uninstall.cmd, the CNF Larp
loader, README.txt, NOTICE.md, LICENSE) and <out>/worldsmith-<date>-<commit>.zip: the release asset,
those files in a folder named worldsmith.
"""
import argparse, datetime, os, pathlib, shutil, subprocess, sys, zipfile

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
(d / 'README.txt').write_text(r'''worldsmith - in-game trainer menu. worldsmith by worldsmithh.
https://github.com/worldsmithh/WorldSmithTrainerVI (source, help, issues)

Back up your saves first (Darner: F1 > PAGE > TOOLS > EXPORT SAVE). Single player only.

WHICH LAUNCHER DO YOU START THE GAME WITH?
  Darner (darner.exe), VIctory / VIctory-NVIDIA / ReVictory and other forks (victory.exe),
  Larp (larp.exe from its own installer)  ->  A
  CNF Larp (CNF's build of Larp, started with series-x.cmd)  ->  B

A. Darner, VIctory and its forks, Larp: Install.cmd
  1. Close the game.
  2. Double-click Install.cmd. It finds your launcher, creates its mods folder and copies
     worldsmith.dll in ([OK] for each one).
  3. Start the game and press F8 (controller: RB + D-pad left).
  Update: run Install.cmd of the new version. Remove: Uninstall.cmd.
  By hand: copy worldsmith.dll into %LOCALAPPDATA%\darner\mods\, %LOCALAPPDATA%\victory\mods\
  (ReVictory: %LOCALAPPDATA%\revictory\mods\) or %LOCALAPPDATA%\larp\mods\ (create mods if missing).

B. CNF Larp: the loader (that build has no mods folder)
  1. Keep this folder (for example in Documents); keep its files together.
  2. Double-click cnf-larp-inject.cmd. It waits for larp.exe.
  3. Start the game as usual (series-x.cmd). The window says "loaded"; press F8 in game.
  Every time you play: run cnf-larp-inject.cmd first. No admin rights, nothing installed.
  Update: replace this folder with the new one. Remove: delete this folder.

"Windows protected your PC"? The usual warning for downloaded scripts: More info > Run anyway.
The .cmd / .ps1 files are short text files: right-click > Edit to read them first.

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
CRLF = '\r\n'
for src, dst in (('install.cmd', 'Install.cmd'), ('uninstall.cmd', 'Uninstall.cmd'), ('cnf-larp-inject.cmd', 'cnf-larp-inject.cmd'), ('cnf-larp-inject.ps1', 'cnf-larp-inject.ps1')):
    lines = (ws / 'tools' / src).read_text(encoding='utf-8').splitlines()
    (d / dst).write_bytes((CRLF.join(lines) + CRLF).encode('ascii'))
for f in ('NOTICE.md', 'LICENSE'):
    src = ws.parent / 'worldsmith-public' / f
    if src.is_file():
        shutil.copy(src, d / f)
zip_path = out / f'{name}.zip'
with zipfile.ZipFile(zip_path, 'w', zipfile.ZIP_DEFLATED) as z:
    for f in sorted(d.iterdir()):
        if f.name != 'RELEASE-NOTES.md':
            z.write(f, f'worldsmith/{f.name}')
print(f'{d / "worldsmith.dll"} ({(d / "worldsmith.dll").stat().st_size // 1024} KB), {zip_path}')
