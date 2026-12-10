# Changelog

What changed in this fork, by date, grouped by feature. Built from `git log`; the commit messages hold the details. Status of each feature is in [FEATURES.md](FEATURES.md).

## 2026-12-10

**Events and robberies.** Every way an event is started or reached (menu rows, random and auto starts, `event start`, `go`, `tp`, `tpstart`, a bare `event <name>` and spot visits) now goes through one mission check, and only `force` gets past it. An event name must be exact, the start of a single event's name, or a `0x` hash; a typo or a command word starts nothing and the answer names the three closest events. Game saves stay blocked while an event the trainer forced or holds is alive and for a minute after it is let go. Event teleports remember where you stood and `event back` takes you there with your vehicle. Robbery starts, the robbery scheduler, keep running and `rob tp` got the same mission check. Event stop calls off a start that is still arming.

**Chat and dev commands.** `/tp <landmark>` must name one landmark; a typo answers with the closest ones instead of teleporting. `/passmission` and `/skipobj` ask for the word `confirm` first. `/dv` refuses during a mission unless forced. The `hour` and `heading` dev commands refuse a mistyped number. Chat commands take quoted names, any case and extra spaces, and every command has its own help line.

**Partner swap and performance.** A partner swap whose record was lost is adopted once and rebuilt. Its model searches run off the worker, so loading a save no longer stalls the trainer.

**Docs and quality.** User docs for the added features, chat commands, events and plugins, with tests that keep them in step with the code; this changelog. The map, Lua console and trainer extras rows are translated in all languages. Clippy is nearly quiet.

## 2026-12-09

**Events.** `event start` asks the game's own trigger loop to launch an event, keeps it alive past the game's condition test, has the game end it on stop, and puts the player on a road about 80 m before a far start point. Event start finds a definition by the event it launches; the table that ties thirty three more events to their start points is not part of this build. `event scene` counts the people and vehicles around an event.

**Plugins.** Plugin API up to 1.9: plugin peds can be dressed, walk, hold weapons, aim, fire, emote, use car doors and have their own body sizes; plugins can read and set car paint.

**Fixes.** Height lift goes on the root bone. Teleporting a car holds it until the floor loads and sets it upright. Block game saves can no longer drop between two ticks. Street racers are removed on unload. Pass mission can be started again after a failed skip. Several body size fixes for more than one ped at a time, and a test that no two modules share a menu row.

## 2026-12-08

The biggest day: every side branch was merged into main.

**New menus and features.** People > Actions (the game's own scenarios and animations), anim scenes and paired scenes, workouts, custom poses and group activities; the Director (place, move, attach, group, undo, Menyoo XML import and export); height; skin states; Story > Robberies; World > Random events with 218 event programs; street racers; player, vehicle and weapon extras; weapon attachments; licence plate text; walk styles and facial moods; a large handling editor (reading only; writes stay switched off until checked live); trainer extras (force field, loadouts, time scale, airstrike gun and more); Story actions (pass mission, reveal map, max skills) behind the save guard.

**Ported from upstream.** Upstream worldsmith's game event hooks, weapons module, vehicle customise, flying car, My music, weather, time, speed and camera tools, body shape, number values and people pages were ported into the fork, and every language was filled in again.

**Chat and plugins.** The chat box with slash commands. A plugin API for loadable DLLs; the map and the Lua console moved out of the core into the Altify M.A.P and Altify Lua Executor plugins. Spawned cars count as your own and can be called back. Freeroam mode and the `perf` counters.

**Save guard.** Block game saves is saved in settings and on by default, and blocked saves are reported as done so no error dialog shows.

**Quality.** Many review rounds: bounded script thread waits, unload stops started events and robberies, leak fixes found by a stress test, a crash fix for freed pool slots, a model sweep test. Status texts go through translation, and Brazilian Portuguese was added.

## 2026-12-07

**Partner swap.** Set the nearest person as the partner who plays in Lucia's place.

**Body sizes.** Per part sliders for you and your partner, refined many times the same day (shape, soft motion, per character natural size).

**Handling.** Vehicles > Handling steppers with reset to stock.

**Other.** A dev command file for scripted tests; a Russian translation; the loader keeps the player's files in one folder for every launcher; the body type slider offers only the played lead's types; weather has every type the game has.

## 2026-12-06

Vehicle groups by the game's own vehicle class, one data folder, a Turkish translation, the attribution notice, a controller menu and the release as one zip.

## 2026-12-05

A Simplified Chinese translation, a configurable first person hotkey, and the menu language picked from Windows on first run.

## 2026-12-04

The upstream source of worldsmith by worldsmithh, with its README, images and English translation file.
