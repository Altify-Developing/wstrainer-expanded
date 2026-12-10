# Releasing wstrainer-expanded

The checklist for one release. Replace `0.1.0` with the version you release.

Remotes in a clone of this fork: `fork` is `Altify-Developing/wstrainer-expanded` (where releases
go), `origin` is upstream `worldsmithh/WorldSmithTrainerVI`. **Never push to `origin`.** Every
`gh` command below names the repository with `-R` for the same reason.

Commands below use `$env:RELEASE_WORK`: the maintainer's release folder, which holds
`tools\licences-report.py` (the script that writes THIRD-PARTY.md from `cargo metadata` and
`cargo tree`) and the worktrees of the four repositories. Set it first, for example
`$env:RELEASE_WORK = "D:\release"`.

## 1. Live checks that must pass first

Run them with the build you are about to tag, on a launcher players use, with a backed up save and
Story > Block game saves on. Write the results into docs/FEATURES.md (status words: verified, log
only, untested) and into the changelog entry.

1. **Install from the player zip** (built in step 3) on a profile without the trainer:
   `Install.cmd` prints `[OK]`, the game starts, F8 opens the menu, and `worldsmith.log` has a
   `game build ...` line and no `error` line. `Uninstall.cmd` removes it again.
2. **Version and plugins:** Menu > Plugins shows `Plugins loaded: 3  (wstrainer-expanded 0.1.0)`
   and one row for each plugin with its version (Altify MP with `(protocol 5)`).
3. **Save guard:** `/nosave status` says saves are blocked; a save from the pause menu is refused
   without an error dialog.
4. **Unload:** Menu > Unload worldsmith (twice): the plugins unload (`plugin` lines, no `panic`),
   the game keeps running.
5. **Events:** `/event start yardsale`, `/event stop`, `/event back`; a typo such as
   `/event start yardsal` starts nothing and names the closest events.
6. **Reset everything and panic:** turn on a few extras, then `/panic` and Menu > Reset everything;
   each puts back what docs/FEATURES.md says it does.
7. **Spot checks of what this release adds that is still untested in game.** For 0.1.0 that is
   the trainer parity rows (`/seat`, `/door`, `/cruise`, `/wanted 2 hold`, `/ammo`, `/lastcar`,
   `/speedo`, `/bind`, `/spawnopt`), part 4 (`/runspeed`, `/time`, `/pos`, `/fav`, `/macro`,
   `/panic`), `/plate`, `/attach`, freeroam and robberies. Anything not checked stays marked
   untested in CHANGELOG.md and docs/FEATURES.md; that is allowed, a wrong status is not.

Known open items that do not block a release but must stay written down: the mission check only
logs (it never refuses), height leaves feet floating or sinking, handling writes are switched off,
the chat box itself is untested by eye.

## 2. Checks on the source

```powershell
git switch release-prep            # or the branch you release from
cargo test --release --locked      # also rewrites translations/en.toml: commit it if it changed
cargo build --release --locked
cargo clippy --release --locked
python $env:RELEASE_WORK\tools\licences-report.py . THIRD-PARTY.md wstrainer-expanded
git status                         # THIRD-PARTY.md must be unchanged, or commit the new list
```

Then:

- The version in the workspace `Cargo.toml` (`[workspace.package] version`) is the one you
  release. CI refuses a tag that does not match it.
- `CHANGELOG.md`: move the entries from `## [Unreleased]` into `## [0.1.0] - YYYY-MM-DD` with
  today's date, and update the two links at the bottom.
- README.md and INSTALL.md name the same version where they quote the Plugins row.
- `tools/package.py` writes a `README.txt` into the zip that points to
  `Altify-Developing/wstrainer-expanded` for help and issues and keeps the upstream credit.

## 3. Build the player zip

The player release is one `worldsmith.dll`: the loader with the core built in. The data lists are
made from the game, so they are never committed and never published: the public zip is built
without them (the core then reads them from the data folder if a player has them, and the menus
that need them stay empty).

```powershell
python tools\package.py ..\dist                                   # public zip, no data lists
python tools\package.py --data <folder with the data lists> ..\dist   # private build with them
```

This writes `..\dist\worldsmith-<date>-<commit>.zip`. Use it for live check 1.

## 4. Merge, tag and push

The local `main` branch of this clone is the maintainer's source, not the fork's public history:
do not merge into it. The public history (`upload-next`, then `release-prep`) goes straight to
`fork/main`, which it already contains, so the push is a fast forward:

```powershell
git fetch fork
git merge-base --is-ancestor fork/main release-prep; if ($?) { "fast forward ok" }
git tag -a v0.1.0 -m "wstrainer-expanded 0.1.0" release-prep
git -c credential.helper=manager push fork release-prep:main
git -c credential.helper=manager push fork v0.1.0
```

Pushes that change `.github/workflows/` need the Git Credential Manager
(`-c credential.helper=manager`): the `gh` token has no `workflow` scope and GitHub refuses them.

## 5. Let CI make the draft, then publish

The tag starts `.github/workflows/ci.yml`. Its `release` job checks that the tag matches
`Cargo.toml`, takes the `## [0.1.0]` section of CHANGELOG.md as the text, and makes a **draft**
release with the development build (`worldsmith.dll` loader, `worldsmith_core.dll`,
`SHA-256SUMS.txt`) attached.

```powershell
gh run list -R Altify-Developing/wstrainer-expanded --workflow ci.yml --limit 3
gh run watch -R Altify-Developing/wstrainer-expanded <run id>
gh release view v0.1.0 -R Altify-Developing/wstrainer-expanded
gh release upload v0.1.0 ..\dist\worldsmith-<date>-<commit>.zip -R Altify-Developing/wstrainer-expanded
gh release edit v0.1.0 -R Altify-Developing/wstrainer-expanded --draft=false --latest
```

Before `--draft=false`, read the draft on GitHub: the text, the player zip attached, and the
development build files either removed (`gh release delete-asset v0.1.0 <file> -R ...`) or
clearly marked as such.

## 6. After the release

- Add an empty `## [Unreleased]` section to CHANGELOG.md if it is gone.
- Tell plugin users which plugin versions go with this trainer (each plugin's INSTALL.md names the
  plugin API it needs).
