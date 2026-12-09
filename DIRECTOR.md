# Director mode (worldsmith)

Commit 030c32c on main. Code: `worldsmith/core/src/director.rs`; hooks in menu.rs (section "Director", ids 720..739),
lib.rs (`director::tick` in the worker loop, `director::devcmd_file` before `bodyscale::devcmd`, release on unload),
actions.rs (`run_on`, `stop_on`, `names`), people.rs (`spawn_at`, `key_of`).

## Menu (F8 > Director)
- Catalog rows (props, buildings, vehicles, people) + "Place catalog picks in the scene" toggle: when on, a catalog pick is placed in the scene.
- Spawn person (People pick; Left/Right = outfit variant), Spawn prop (props.txt; Left/Right), Spawn the last spawned vehicle model.
- Selected (Left/Right = prev/next), Select nearest to the camera.
- Move mode: menu closed, arrows / D-pad = X/Y, PgUp/PgDn or RT/LT = height, Q/E or LB/RB = yaw; hold repeats. Step: 1 cm/1°, 10 cm/15°, 1 m/15°.
- Snap to ground, Frozen, Collision, Delete selected.
- Action / Scene / Pose (Left/Right picks, Enter plays on the selected person), Stop.
- Free camera (toggles' free camera), Save / Load (director-quick.txt), Clear.

## devcmd (dev builds; lines in devcmd.txt)
```
dir spawn ped <name|hexkey> [variant]   dir spawn prop <name|hash>   dir spawn veh <name|hash>
dir list   dir select <n>|next|prev|near
dir move dx dy dz   dir to x y z   dir rot deg [pitch|roll]   dir step 0|1|2
dir ground   dir freeze [on|off]   dir collision on|off   dir delete
dir act <name>   dir scene <name>   dir pose <name>   dir stop
dir cam   dir moving on|off   dir save <name>   dir load <name>   dir clear
```
Results go to the log as `devcmd: dir ... -> ...`. Non-`dir` lines in the same file still run in order through bodyscale::devcmd.

Suggested test: `dir spawn ped <a ped-models.tsv name>`, `dir spawn prop prop_chair_01a` (any names.txt name),
`dir list`, `dir select 1`, `dir move 0.5 0 0`, `dir rot 45`, `dir ground`, `dir freeze on`, `dir act <act list name>`,
`dir pose <moves POSES name>`, `dir save t1`, `dir clear`, `dir load t1`, `dir clear`.

## Attach and group (branch director2, commit cf2d854, worktree worldsmith-director2; not run in game)
Menu rows (after Delete selected; ids 740..745): Attach selected to (Left/Right: previous selection / nearest placed / you; Enter attaches),
Attach bone (Left/Right: root, SKEL_Head, SKEL_R_Hand, SKEL_L_Hand, SKEL_Spine3, SKEL_Pelvis, SKEL_R_Foot, SKEL_L_Foot; Enter attaches),
Detach selected, Mark selected for the group, Move mode moves the marked group (toggle), Unmark all.
- Attached item: move mode / `dir move` / `dir rot` change the attach offset and rotation (parent or bone axes) and re-attach;
  `dir to` and Snap to ground refuse until detached. Attaching unfreezes the item. Deleting a parent detaches its children first.
  Chains are allowed, loops are refused.
- Group: marked, not attached items. Group move shifts each; group rot turns each about the centre (mean position) of the group
  and adds the angle to each yaw. Attached items ride along with their parent.
- Natives (the native table, all "listing"): ATTACH_ENTITY_TO_ENTITY 0x54F86920946442C7 (14 cells: child 2, parent 2, bone index,
  offset 2, rotation 2, p9=0, soft pinning=0, collision=0, isPed, vertex=2; VI has no rotation-order / fixed-rot cells),
  DETACH_ENTITY 0x4071352C9B321629 (4: entity 2, dynamic=1, collision), GET_PED_BONE_INDEX 0x41A551CEC0BD72F7 (3: ped 2, bone id),
  IS_ENTITY_ATTACHED 0x40A63F48119529C5 (2, as esp.rs).
- Bones: a name is sent to GET_PED_BONE_INDEX as joaat(name) (VI skeletons key bones by joaat, see jiggle/bodyscale). `0x...` sends that
  id, plain digits send a raw id (try V tags such as 57005 if names fail), `=N` skips the lookup and uses bone index N. Bones by
  name/id only on people (you or a placed person); props and vehicles attach at the root (or `=N`).

devcmd:
```
dir attach <n|prev|near|me> [bone]   dir detach   dir offset x y z [pitch roll yaw]
dir mark [<n>|all|none]   dir unmark all   dir group   dir group move dx dy dz   dir group rot deg   dir group on|off
```
`prev` = item selected before the current one (select the target, then the item, then attach). `dir list` shows `marked` and `attached to #n bone X`.

Check live (in this order):
1. `dir spawn prop prop_chair_01a`, `dir spawn ped <name>`, `dir select 1`, `dir attach 2 SKEL_R_Hand`: does the chair stick to the hand,
   and does the log say "IS_ENTITY_ATTACHED says no"? If the bone is not found try `dir attach 2 57005`, then `dir attach 2 =20`.
2. `dir move 0 0 0.1`, `dir rot 90`: does the offset move in bone space? `dir offset 0 0 0 0 0 0`.
3. `dir attach me SKEL_Head`, walk around; `dir detach`: does it drop where it was (dynamic) without crashing?
4. Vehicle on vehicle: `dir attach <veh#>` with a prop; delete the parent (`dir select <veh#>`, `dir delete`): children must detach first.
5. Group: `dir mark 1`, `dir mark 2`, `dir group rot 90`, `dir group move 1 0 0`; `dir group on`, `dir moving on`, Q/E.
6. `dir save a1`, `dir clear`, `dir load a1`: attachments come back (log "N attachments"); an old director-*.txt still loads.
Risks: the 14-cell attach layout is from the table, not yet seen working; GET_PED_BONE_INDEX's id form in VI (joaat vs 16-bit tag)
is a guess; props from the engine spawner may ignore attach like they ignore rotation; detaching a ped attached to you.

## File format
`mods\worldsmith\director-<name>.txt`, one item per line:
`kind hash variant x y z pitch roll yaw frozen collision task name` (task = `act:x`, `scene:x`, `pose:x` or `-`).
director2 adds lines after the items: `attach <item#> <parent item#|me> <bone|-> ox oy oz pitch roll yaw` (item numbers count the
item lines from 1). Files without attach lines load as before; older builds count attach lines as failed and load the items.

## Limits / untested
- Not run in game yet. Rotation uses SET_ENTITY_ROTATION; props from the engine spawner may ignore natives (move falls back to spawn::teleport's direct placement, rotation has no fallback).
- Prop delete: spawn::release, then SET_ENTITY_AS_MISSION_ENTITY + DELETE_ENTITY. Watch for crashes here first.
- Scenes cast the people nearest to you (scene.rs has no "this ped" cast): stand by the selected person.
- Story characters respect people.rs' cap of 5; a scene holds at most 64 items.
- The translation test fails on the moves.rs section strings (Workout, Poses (custom), Group (custom) and descriptions) in ru/tr/zh-CN; Director's strings are translated.

## Menyoo XML (branch director3, worktree worldsmith-director3; not run in game)
Code: `core/src/director_xml.rs` (XML reader / writer, schema, model resolution; no dependency, no game calls) and
`director.rs` (`export_xml`, `import_xml`, `import_recs`, `catalog`; spawning shares `place_all` with `dir load`).
Menu rows after Load scene (ids 746 Export, 747 Import; Director ids are now 720..747): "Export as Menyoo XML (director-quick.xml)",
"Import Menyoo XML (director-quick.xml)". devcmd: `dir export <name>`, `dir import <name>`.

Files: `mods\worldsmith\director-<name>.xml`. Import also takes a Menyoo file dropped in as `mods\worldsmith\<name>.xml`
(name: letters, digits, `-`, `_`, up to 40; a trailing `.xml` in the command is ignored).

Format written (Menyoo SpoonerPlacements, ISO-8859-1 header, non-ASCII as `&#N;`): `<ClearDatabase>false`, `<ReferenceCoords>` (centre of
the items), then per item `<Placement>`: `ModelHash` (`0x` + the Director's model hash: the game 64-bit, not a V joaat), `Type`
(1 ped, 2 vehicle, 3 object), `Dynamic` / `FrozenPos`, `HashName` (the item name), `InitialHandle` (1..n), `PositionRotation`
(world X Y Z, Pitch Roll Yaw degrees), `Attachment isAttached="true|false"` with `AttachedTo` (parent's InitialHandle or `PLAYER`),
`BoneIndex` (bone index from GET_PED_BONE_INDEX at export, `=N` as is, 0 root/unknown), offset X Y Z / Pitch Roll Yaw, and the
worldsmith extension `<BoneName>` (the Director's bone text, e.g. SKEL_R_Hand; Menyoo ignores it). Not written: collision, actions /
scenes / poses, outfit variant (use `dir save` for those).

Import mapping:
- Type 1/2/3 -> person / vehicle / prop; other types, placements without model and without PositionRotation count as bad.
- Model: HashName looked up (any case) in the kind's catalog (people: ped-models.tsv; props: names.txt, names2.txt, props.txt;
  vehicles: vehicles.txt); else ModelHash (`0x` hex, decimal, signed decimal, or 8+ bare hex digits) as a game hash in the catalog;
  else ModelHash as joaat (actions::joaat, lower-cased) of a catalog name, which is how the previous game Menyoo files name models; else a 64-bit
  ModelHash is tried as is (the spawn says if the build has it); anything else is skipped and logged
  (`director: import #n ... unknown model, skipped`). Unloadable models fail in the spawn path and are logged like `dir load`.
- Position / rotation absolute (like dir load: spawn, then teleport + SET_ENTITY_ROTATION); FrozenPos -> freeze; Dynamic ignored.
- Attachment: by InitialHandle (or PLAYER); bone = BoneName if present, else `=BoneIndex` (Menyoo's index), 0 = root. An attachment
  to a skipped or missing parent is logged and the item stays free. Attaching unfreezes (as before).
- `<ClearDatabase>true` clears the scene first; otherwise the import adds to the scene.
Limits: files up to 16 MB, 200k elements, depth 64; first 500 placements read (rest counted, logged); the scene still holds at most
64 items, so placements past that are counted as failed. Ignored: IPLs, interiors, weather, markers, task sequences, ped / vehicle
properties, opacity, health, proofs.

Tests (cargo test, static): hand-written Menyoo sample (ped, prop attached to the ped's bone index, vehicle by decimal joaat, a bad
placement, comment, CDATA), tolerant parser (entities, stray / unclosed tags, depth cap, Latin-1), hash forms, catalog resolution by
name / game hash / joaat, write -> read round trip, 500 cap, import mapping (handles, PLAYER, skipped parent, BoneName vs index).

Check live:
1. Build a scene with a prop, a person, a vehicle, one prop attached to the person (`dir attach 2 SKEL_R_Hand`), one frozen;
   `dir export x1`; open `mods\worldsmith\director-x1.xml`: 3+ Placements, BoneIndex non-zero for the hand (0 = the bone lookup failed).
2. `dir clear`, `dir import x1`: log `imported N items, 1 attachments`; positions, yaw / pitch / roll and frozen as before; the prop on the hand.
3. Menu: Export / Import rows (director-quick.xml) do the same.
4. A the previous game Menyoo map (copy to `mods\worldsmith\<name>.xml`, `dir import <name>`): expect most models skipped (V names / joaats rarely
   exist in VI); check the log lists them and nothing crashes; models with VI names should place.
5. A file with ClearDatabase true clears first; a broken / non-Menyoo XML gives an error and places nothing.
Risks: a V Menyoo file's BoneIndex is a V skeleton index (likely wrong on VI people); export's BoneIndex lookup uses the same
GET_PED_BONE_INDEX guess as attach; Menyoo itself (the previous game) cannot spawn VI 64-bit hashes, so exported files are for worldsmith / sharing.

## director4 (branch director4 off integrate12, worktree worldsmith-director4; not run in game)
Picked from the open gaps: no way to take back a wrong nudge, no quick way to make several of the same thing, and no way to line
people up or turn them towards something without nudging each one by hand. Four small additions, all in `core/src/director.rs`.
No new natives (only teleport, SET_ENTITY_ROTATION, GET_GAMEPLAY_CAM_COORD and the existing spawn / attach paths). No new
animations: copies reuse the original's existing action or pose. The scene file format is unchanged.

Menu rows (Director ids now 720..751): "Undo the last move (N)" after Step; "Duplicate selected" after Delete selected;
"Arrange the marked group: line / circle facing in / circle facing out" (Left/Right picks, Enter applies) and
"Turn to face: camera / you / previous selection" (Left/Right picks, Enter turns the selected item, or the marked group when
"Move mode moves the marked group" is on) after Unmark all.

- Undo: before every move, turn, `dir to`, snap to ground, group move / turn, arrange and face, the Director remembers where the
  items were (attached items: their attach offset). Undo puts the last step back. 32 steps. One held move mode key (or quick
  taps less than a second apart on the same item) is one step; separate devcmd lines are separate steps. Deleted items drop
  out of the history; Clear, Load and unload empty it. Items attached or detached since the step are skipped. Spawning,
  deleting, freezing, attaching and duplicating are not undone.
- Duplicate: copies of the selected item to its right (1 m apart; vehicles 3.5 m), same model, outfit, rotation, frozen,
  collision and action / pose (a scene is not replayed, since it casts by distance). An attached item is copied free where it
  hangs. Uses the same placing path as `dir load`. Up to 16 at once, and never past the 64-item cap. The last copy ends up selected.
- Arrange: the marked free items (2 or more) about their centre. Line: side by side across the facing of the selected item (if
  marked, else the first marked), 1 m apart, all facing that way. Circle: evenly round a ring (radius from the count, at least
  1.5 m), facing in or out. Each item goes to the slot nearest where it stood, so they do not cross. Heights are kept;
  `ground` puts each on the ground afterwards.
- Face: turns (yaw only) toward the camera, you, the item selected before, the group centre or item n.

devcmd:
```
dir undo   dir dup [count] [gap]   dir arrange line|circle|out [size] [ground]
dir face cam|me|prev|centre|<n>   dir group face cam|me|prev|centre|<n>
```
(`size` = line gap or ring radius in metres, 0.2..50.)

Tests (static, cargo test): face heading maths, copy offsets, line layout (order, gap, centre, heading), ring layout (radius,
even spacing, facing in / out, heights), ring order kept, undo history (merging a held key, devcmd steps kept apart, delete
dropping items, the 32 cap). worldsmith-core: 183 passed, 1 ignored. New strings are in en / ru / tr / zh-CN.

Check live:
1. `dir spawn ped <name>`, `dir move 1 0 0`, `dir rot 90`, `dir undo`, `dir undo`: back where it spawned, facing as before.
   Menu: Move mode on, hold an arrow for 2 s, then Undo once: the whole slide goes back.
2. `dir dup 3`: three copies to the person's right, same outfit; with a pose or action playing, the copies play it too.
   A frozen prop copies frozen. A vehicle: `dir dup 1` places it 3.5 m away without overlapping.
3. Four people: `dir mark all`, `dir arrange circle`, then `dir arrange out 3`, `dir arrange line 1.5`; `dir undo` brings back the
   previous layout. On a slope try `dir arrange line 1 ground`.
4. `dir face me` and `dir face cam` with the free camera on: does the person turn to you / the camera? (If not with the free
   camera, GET_GAMEPLAY_CAM_COORD gives the gameplay camera, not the free one; Select nearest uses the same.) Check that a person
   playing an action keeps the new heading rather than turning back.
5. Attached item: `dir move 0 0 0.1`, `dir undo`: offset goes back. Delete an item, then `dir undo`: no crash, it is skipped.
Risks: SET_ENTITY_ROTATION on a person running a task may be overridden by the task; props from the engine spawner may ignore
rotation (as before), so undo / face / arrange can put them in place but leave their old facing.

## director5 (branch director5 off integrate13, worktree worldsmith-director5; not run in game)
Two open items that static work can finish: picking items of one type out of a busy scene, and tuning the procedural pose angles
(all first guesses) without a rebuild. No new natives, no new animations, scene file format unchanged.

### Select / mark by type (core/src/director.rs)
Menu rows (Director ids now 720..753; 752 and 753 are new, nothing else in the menu uses 752..799):
- 752 "Select next of type: People / Props / Vehicles" after "Select nearest to the camera". Left / Right picks the type, Enter
  selects the next placed item of that type after the current selection (wraps round; a lone match stays selected).
- 753 "Mark every item of type: People (m/n marked)" after "Mark selected for the group". Same type pick (shared with 752);
  Enter marks every placed item of that type, or unmarks them all when every one is already marked. Then Arrange / Face /
  group move work on them as before. Buildings count as props (as in the scene file).

devcmd:
```
dir select ped|prop|veh          dir select next|prev ped|prop|veh
dir mark ped|prop|veh [on|off]   dir list ped|prop|veh
```
(`person`, `building`, `obj`, `vehicle`, `car` are accepted as in `dir spawn`. `dir select <n>`, `dir mark <n>|all|none` unchanged.)

### poses.toml: live pose tuning (core/src/posetune.rs, moves.rs)
`mods\worldsmith\poses.toml` (beside the log). One table per pose: any `pose list` name, or a group role spec name
(huddle_lean, shoulder_both, shoulder_l, shoulder_r, cheer_one, kneel_team). Example:
```toml
[salute]
SKEL_R_UpperArm = [30, 75, 0]   # [flex, out, swing] degrees; replaces that bone
SKEL_R_Forearm = [0, 110]       # missing values are 0
spine = -5                      # total spine bend over the four spine bones (- forward)
lift = -0.45                    # root height in m; lift = [x, y, z] sets all three
```
- Bones: the 21 names in moves.rs NAMES (SKEL_ROOT = whole body turn, SKEL_Pelvis, SKEL_Spine_Root, SKEL_Spine0..3,
  SKEL_Neck_1, SKEL_Head, SKEL_L/R_Thigh, _Calf, _Foot, _Clavicle, _UpperArm, _Forearm). Same convention as SPECS: on _L_ / _R_
  bones out and swing are outward-positive (mirrored per side). Works for the 20 hand-written poses too (listed bones are replaced,
  the rest keep the built-in values), and for the poses4 group roles. The hand-written groups (circle_dance etc.) are not tunable.
- Order: spine first, then bones (a listed SKEL_Spine bone wins), then lift. Values are at intensity 1; intensity and sway scale them.
- Limits: bones +-180 deg, spine +-180, lift +-1.3 m (so 1.5x stays inside the hook's 270 deg / 2 m). Unknown tables, bones or bad
  values are skipped and logged (`moves: poses.toml: N pose(s) tuned; skipped ...`), never fatal. A table given twice is merged.
- Read when a pose / group starts and the file's time or size changed, or on `pose reload`. A reload also changes poses that are
  already running (the hook reads the tunes every frame; during the reload itself one frame may show the built-in pose).
- No file: built-in angles, as before.

devcmd (lines in devcmd.txt, through bodyscale as the other `pose` commands):
```
pose reload          re-read poses.toml now, report count and skipped lines
pose tune            last report and the names currently tuned
pose dump <name>     the pose's current values (tuning included) as a poses.toml table, in the log: copy it into the file
```
`pose dump` lists spine bones one by one (SKEL_Spine0..3) rather than `spine =`; it reads back to the same pose.

Tests (static, cargo test): posetune parse (tables, `pose.` prefix, quoted names, short arrays, comments), bad lines reported with
line numbers, clamping, merged tables, format / parse round trip; moves: tune replaces and mirrors bones, spine split with a
listed spine bone winning, lift z only, every pose / role tunable; worst-case file at 1.5x stays inside the hook limits; `pose dump`
of every pose parses back to the same frame. director: next of type (forward, back, wrap, lone match, none, stale selection),
mark-by-type toggle, ITEMS unique and inside BASE..END. New strings in en / ru / tr / zh-CN (ru / tr / zh-CN marked
"machine translations, unchecked").

Check live:
1. Place 2 people, 2 props, a vehicle. Menu: Select next of type: People, Enter twice: the two people in turn. Right to Props, Enter.
   `dir select prev veh`, `dir list ped`.
2. Mark every item of type: People, Enter: both people marked (label 2/2); `dir arrange circle` lays out only them. Enter again unmarks.
3. `pose salute`, then write poses.toml with `[salute]` and `SKEL_R_Forearm = [0, 90, 0]`, `pose reload`: the forearm changes
   while the pose holds. `pose tune` shows salute. Delete the file, `pose reload`: back to built-in.
4. `pose dump sit_cross` in the log; paste into poses.toml, change `lift`, start `pose sit_cross` again (auto re-read).
5. A broken line (`SKEL_Tail = 5`) is logged as skipped and the rest of the file still applies.
6. Group roles: `[kneel_team]` with `lift = -0.5`, `group team_photo`.
Risks: none new on the game side (only the existing pose path). A file with big angles can still look wrong (limits only keep it
inside what the hook already accepts).

## director6 (branch director6 off integrate16, worktree worldsmith-director6, commit b2047f1; not run in game)
Picked from the open items: a walk style per Director person that is saved with the scene, two more group arrangements
(pairs facing each other, half circle), and everyday sitting / crouching poses that cannot sink a limb into the ground.
Nothing sexual; no new natives (walk.rs's existing loco / pace natives only); no new animations; existing poses and their
poses.toml tuning are unchanged.

Walk style per person (core/src/walk.rs, director.rs):
- New Director row "Walk style" (id 761, after Pose): Left/Right picks any of walk.rs's 22 styles, Enter gives it to the
  selected person, or to every marked person when "Move mode moves the marked group" is on. The label shows the selected
  person's current style. The old People > Walk style (selected person) row now keeps a separate style per Director
  person instead of resetting the previous one; it still works as before for non-Director people.
- Saved in `director-<name>.txt` as extra lines after the attach lines: `walk <item#> <style word>` (words: game stroll
  brisk hurried walk_only drunk injured normal relaxed slow sad nervous scared angry dazed tired exhausted brave cautious
  drugged anxious low_stamina). `dir load` re-applies them; `dir dup` copies them. Older builds count walk lines as
  failed and load everything else. Menyoo export / import and presets do not carry walk styles.
- Deleting a person, Clear and Reset everything stop driving its walk (Reset clears every Director walk).
- devcmd: `dir walk` (lists styles), `dir walk <style>`, `dir group walk <style>`.

Arrange (Director > Arrange the marked group, `dir arrange pairs|arc [size] [ground]`):
- pairs: two rows face to face across the selected item's facing, 1 m apart along a row, rows 1.2 m apart (size =
  row distance); each person faces the partner opposite. Odd count: the extra one ends row one.
- arc (half circle): everyone on a 120 degree arc behind a focus point ahead of the group, facing it (audience, photo
  crowd, someone giving a talk at the focus). Radius from the count (at least 2 m); size = radius. Undo works as before.

Poses (core/src/moves.rs, `pose <name>`, Director Pose row): sit_ledge (seat about 0.45 m), sit_hug_knees,
sit_lean_back (on the hands), crouch, lean_rail (rail about 1.1 m), phone_ear, hands_back, beckon. Data in SPECS like
poses4, tunable in poses.toml. New floor model (`lowest`, `floor_clamp`): an upright stick figure (hip 0.97 m, thigh /
shin 0.45, sole, kneecap, buttocks, hands); every tick these director6 poses are raised so no modelled point is below the
ground (never lowered; lying / pitched poses are not modelled). Only director6 poses are clamped.

Tests: moves director6_floor_model_basics, director6_no_limb_through_the_ground (every new pose at intensities
-1..9 and NaN stays above ground; ground poses rest within 6 cm of it; the ledge seat is 0.38..0.52 m; standing poses
keep the root), director6_clamp_leaves_older_poses_alone; director director6_pairs_face_each_other,
director6_arc_faces_the_focus, director6_walk_lines_round_trip; walk director6_keys_round_trip.
cargo test --release --workspace: 265 + 2 passed, 0 failed, 1 ignored. New strings in en / ru / tr / zh-CN.

Check live:
1. Spawn two people, select one, Director > Walk style: Injured, Enter; select the other, Drunk, Enter. Send both
   walking (an action that moves, or push them): each keeps its own walk. `dir save w1`, `dir clear`, `dir load w1`:
   log "N walk styles", both walk the same again. Open director-w1.txt: two `walk` lines.
2. Mark both, Move mode moves the marked group on, Walk style: Brisk, Enter: both change.
3. Four people marked: `dir arrange pairs`, `dir arrange pairs 2`, `dir arrange arc`, `dir arrange arc 4 ground`,
   then `dir undo`. Partners should look at each other; the arc should all look at one point.
4. `pose sit_ledge` by a bench (buttocks on the seat, feet on the ground), `pose sit_hug_knees`, `pose sit_lean_back`,
   `pose crouch` on open ground (nothing under the ground, not floating more than a few cm), `pose lean_rail` at a
   railing, `pose phone_ear`, `pose hands_back`, `pose beckon`. Try `pose crouch 0.5` and `1.5`: still on the ground.
Risks: the floor model's lengths are guesses (if poses float or sink by a constant, tune HIP_Z); SET_PED_* pace
overrides on a ped running an action may be ignored by the task; forearm signs for hands_back / phone_ear are first
guesses as in poses4.
