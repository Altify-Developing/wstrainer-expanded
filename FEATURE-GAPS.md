# worldsmith vs GTA V single-player trainers: feature gaps

Reference trainers: Menyoo PC, Native Trainer (Alexander Blade), Simple Trainer for GTA V, Enhanced Native Trainer.
Their feature lists come from their release pages and READMEs as remembered, not checked line by line.
worldsmith was checked against `worldsmith/core/src/menu.rs` SECTIONS and the modules, as of 2026-12-08.

Legend: **present** / **partial** / **missing**

| Category | Common trainer features | worldsmith | Notes |
|---|---|---|---|
| Player | god mode, never wanted, heal/armor, stamina, fast run/swim, super jump, noclip, ragdoll off, model change, invisibility, alpha | **partial** | God mode, proofs, stamina, fast run, strength, no ragdoll, noclip, fly, heal, armor and model swap are present. Missing: super jump, fast swim, invisibility toggle, player alpha, explosive melee. |
| Vehicle | spawn by list or name, spawn inside, god mode, repair/flip, boost, mods/LSC, colours, neon, plates, doors, seat belt, drive on water, handling editor, persistent vehicles | **partial** | Spawn, bring, repair, flip, max out, boost, invincible, paint, dirt, doors, engine, lights, handling sliders and own-car garage are present. Missing: neon, plate text, wheel and tyre types, drift and seat-belt toggles, drive on water, horn boost, rainbow paint, vehicle weapons, saved vehicle presets. |
| Weapons | give all, infinite ammo, no reload, explosive/fire ammo, one-hit kill, attachments and tints, gravity gun, weapon in vehicle | **partial** | Give all, infinite ammo, no reload, fire and explosive bullets, weapons anywhere are present. Missing: attachments and tints, one-hit kill, damage multiplier, gravity or delete gun, rapid fire. |
| World / time / weather | time set or freeze, time scale, weather, wind, snow, blackout, gravity, clear area, peds and traffic density, riot | **partial** | Time, weather, slow motion, traffic and people density, riot, clear area are present. Missing: water height. Low gravity (playerx) and Calm water (wave scale) added in gaps7, untested in game. |
| Teleports | waypoint, objective, saved locations, preset location list, interiors and IPLs, coordinates entry | **partial** | Waypoint, objective, forward, up and 10 saved positions are present. Missing: a preset list of landmarks, interiors and IPL loading, typing coordinates. |
| Peds / bodyguards | spawn ped by model, bodyguards with weapons and formation, ped tasks, clone, enemies, ped god mode | **present** | People section: spawn, enemies, copy, saved people, bodyguards, nearby actions. Missing: bodyguard formation and per-bodyguard weapon choice. |
| Object spooner (Menyoo) | place, move, rotate, freeze, attach objects, save and load maps (XML), entity database | **partial** | Director places people, props, buildings and vehicles, moves, rotates, freezes, saves and loads. Missing: attach entity to entity or bone, Menyoo XML import, multi-select group move. |
| Animations | anim dictionary browser, scenarios, walk styles, facial moods | **partial** | Actions, Workout and Poses cover game animations and scenarios. Missing: walk or movement clipsets and facial mood. |
| Scenes | synchronized scenes, scene presets | **present** | scene.rs plus Director scenes. |
| Misc | phone disable, radio anywhere, mobile radio, hide or show map blips, achievement unlock | **partial** | Money tools and story skips are present. Missing: mobile radio, phone off, blip tools. |
| Cheats | built-in cheat codes as menu items | **missing** | The game's `unlock_cheat_*` texts exist (names-text.tsv), but no cheat rows. |
| HUD | hide HUD, hide radar, speedometer, coordinates display, FPS | **partial** | Hide HUD, speedometer gauge, vignette and black bars are present. Missing: coordinates and FPS overlay, radar-only toggle. |
| Camera | free camera, first person, FOV, cinematic camera, camera shake off | **partial** | Free camera, first person, see-through-me are present. Missing: FOV slider, shake off. |
| Recording | Rockstar Editor start or stop, clip markers | **missing** | Nothing like the Rockstar Editor is known in GTA VI yet. `shot.rs` takes screenshots only. |
| Activities (new) | start robberies and heists, reset cooldowns, schedulers | **partial** | Story > Robberies (robbery.rs) is experimental: it starts already-loaded robbery programs, keeps N free-roam ones running, and stops them. Missing: teleport to targets, cooldown reset, bank-job unlock (none found in the scripts). |

## Added 2026-12-08 (worldx, hud, camerafov, walk, teleports, vehlooks, weaponmods, cheats; all experimental, not tested in game)

- World: wind speed and direction sliders; blackout of distant city and car lights only (no full blackout command found). Freeze time was already present (World > Freeze time of day).
- HUD: coordinates and FPS box (Camera & GUI), top left, hidden while the menu or speedometer shows.
- Camera: FOV slider (a script camera copies the gameplay camera, since there is no gameplay-FOV setter) and camera shake off.
- Animations: Player > Walk style for you and the Director-selected or nearest person (pace overrides, drunk, injured loco type). Real movement clip sets are still unnamed.
- Teleports: Teleport > Landmarks with 16 places (city areas, beaches, airport, Gellhorn Raceway, strip club, safehouses). There are no verified coordinates, so the list starts empty. Left saves where you stand to landmarks.txt.
- Vehicles: Vehicle looks > neon, plate style, wheels, window tint cycle the model's catalog items in those slots. Plate text is still missing because no command is known.
- Weapons: tint 0-7 and weapon flashlight. Scopes, suppressors and grips are still missing.
- Cheats: Player > Cheats lists the game's `unlock_cheat_*` set (41 rows), each done by worldsmith's own action, plus drunk, a parachute skyfall and 20 vehicle spawns.

## Added (gaps1) 2026-12-08 (branch gaps1, commit be364d7; experimental, not tested in game)

Correction to the table above: **one-shot kill was already present** (Weapons > Combat > One-shot kill, combat.rs, damage modifier 100x plus health 0 on the aimed target). gaps1 also lists it directly under Weapons.

Where the natives come from: every hash below is in `openrage/assets/gta6_script_names/natives-gta6-merged.json` (the game's native table, build 1.0.2.1) under the name given, with the cell count shown (entity = 2 cells, vector = 2 cells). "listing" is that file's confidence (name from the official listing, handler found in the exe). "already used" means worldsmith calls it elsewhere with the same layout. The game's table has **no** super-jump, swim-multiplier or explosive-melee native (searched for JUMP, SWIM, MELEE, EXPLOSI; the V hashes 0x57FFF03E423A4C0B, 0xA91C6F0FF7D16A13 and 0xFF1BED81BFDC0FE0 are absent), so those three are rebuilt from natives that do exist.

| Row | Where | How | Natives (hash, cells, confidence) |
|---|---|---|---|
| Super jump (toggle) | Player, id 4240 | On the frame `IS_PED_JUMPING` turns true (on foot, not noclip or jetpack), sets the upward speed to 10 m/s (about 5 m) for 4 frames, keeping 1.3x the sideways speed | IS_PED_JUMPING 0xFF5F4068312543A6 (2, listing); GET_ENTITY_VELOCITY 0x27306B56B7FA2D4E (3, ret 2, listing); SET_ENTITY_VELOCITY 0x91692E90E3664484 (4, listing, already used); IS_PED_ON_FOOT 0x4C80A64DFE011982 (2, listing) |
| Fast swim (toggle) | Player, 4241 | While swimming or under water, move rate override 1.8 every frame; cleared on leaving the water, off, reset, unload | IS_PED_SWIMMING 0xED6A4B3D621CD89C (2, listing); IS_PED_SWIMMING_UNDER_WATER 0xAC66D0CB3FDB7965 (2, listing); SET_PED_MOVE_RATE_OVERRIDE 0x5AF5C62EF7A407F0 (3, listing, already used by walk.rs); CLEAR_PED_MOVE_RATE_OVERRIDE 0xA61F8F084BE6748A (2, exe-behaviour, already used) |
| Invisible (toggle) | Player, 4242 | Hides the player ped while on (re-hidden if the game shows it); off, reset, unload or a character switch show that ped again (visible is the game's default, as See-through me resets alpha rather than restoring a read value) | SET_ENTITY_VISIBLE 0x37B27ED0E86B4B03 (3, listing, 3225 script calls); IS_ENTITY_VISIBLE 0x805BFB3500369134 (2, listing, already used by esp.rs) |
| Player opacity (slider: game, 80, 60, 40, 20%) | Player, 4243 | Sets alpha 204/153/102/51 and keeps it; back to game resets it. One owner: moving the slider turns See-through me off, and while See-through me is on the slider does nothing | SET_ENTITY_ALPHA 0xE2618458F20896D4 (4, listing, already used); GET_ENTITY_ALPHA 0xB050D415E44AFE9D (2, listing); RESET_ENTITY_ALPHA 0xB88626548BB4610B (2, listing, already used) |
| Explosive melee (toggle) | Player, 4244 | A landed punch or kick (melee target loses health to you, the Super strength test) sets off an explosion at the target owned by you, at most every 0.7 s, never on a dead target; you are explosion-proof for 1.5 s (the damage-proof toggles' own bits are put back after) | GET_MELEE_TARGET_FOR_PED 0xED6802C6E75C1611, GET_ENTITY_HEALTH 0x158C3F087DC97878, HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY 0xEEBC537984918413 (all already used by Super strength); ADD_OWNED_EXPLOSION 0x9B2B2FE927B56E85 (9, listing); SET_ENTITY_PROOFS 0x9076F4470511F663 (4, listing, already used); IS_PED_DEAD_OR_DYING 0x7736AFC7CCE82124 (already used) |
| Weapon damage (slider: game, 1.5, 2, 3, 5, 10x) | Weapons, combat id 3614 | Player weapon damage modifier, re-sent every 60 frames; One-shot kill (100x) overrides it; saved with the combat settings; back to 1.0 on game, Reset everything and unload | SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER 0xEE484EF528851B79 (3, listing, already used by one-shot kill) |

Ids: playerx is 4240..4245 inside the extras range (4000..4400, worldx dispatch), between weaponmods (4220..4222) and cheats (4300..); `worldx::tests::ranges_do_not_overlap` covers it. They are below no section id: `item_row` only treats 900..900+SECTIONS.len() as sections, so they are actions. Combat END moved to 3615.

Restore paths: each toggle's off is handled by the next script frame (playerx::frame, combat::frame); Reset everything calls worldx::reset_all -> playerx::reset and combat::reset_all; unload calls worldx::shutdown -> playerx::shutdown and combat::shutdown, which undo at once on the script thread.

Translations: the 12 new strings and the two changed section descriptions (Player, Weapons) are in ru, tr and zh-CN as **machine translations** (by the AI, not checked by a native speaker).

Needs live testing:
- Super jump: does `IS_PED_JUMPING` go true at take-off, and does the velocity take (the jump animation may override it)? Landing from 5 m may hurt or ragdoll without No fall damage.
- Fast swim: whether the move rate override speeds swimming in this game, and whether 1.8 is too fast.
- Invisible: that the ped hides with the 3-cell layout (entity, toggle), that weapons in hand hide too, and that cutscenes still look right.
- Player opacity: hand-off with See-through me; a character switch resets alpha (swap.rs) and the slider should re-apply it.
- Explosive melee: explosion type 55 is only the type Nuke the waypoint uses (world.rs); its size is not known (scale 0.5 here). Check that the shield stops self-damage and ragdoll, and that blasts do not chain.
- Weapon damage: whether the modifier also scales melee, and that game returns it to 1.0.

## Added (gaps2) 2026-12-08 (branch gaps2 from integrate3, commit a84e053; experimental, not tested in game)

Same method as gaps1: every hash below is in `openrage/assets/gta6_script_names/natives-gta6-merged.json` under the name given (cells, confidence). The game's table has **no** plate-text, seat-belt, drive-on-water or horn-boost command (searched PLATE, SEATBELT, WINDSCREEN, HORN, BOOST, WATER; GTA V's SET_VEHICLE_NUMBER_PLATE_TEXT 0x95A88F0B409CDA47 is absent, and there is no ped config flag table to confirm V's "fly through windscreen" flag 32), so seat belt, water and horn boost are rebuilt from commands that exist. Control ids are the joaat of the input names, matching the hash-slot values in names-text.tsv (INPUT_VEH_HORN 0x63A0D258, INPUT_VEH_ACCELERATE 0x5B9FD4E2, INPUT_VEH_BRAKE 0x6E1F639B, INPUT_VEH_MOVE_LR 0xF1E2852C).

| Row | Where | How | Natives (hash, cells, confidence) |
|---|---|---|---|
| Drift mode (toggle) | Vehicle tuning, id 4260 | Low grip on the car you drive; put back when you leave it, turn it off, reset or unload | SET_VEHICLE_REDUCE_GRIP 0x119635536CC86D8E (3, model-verified-medium); GET_VEHICLE_PED_IS_USING 0xE5D157829F6B52FE (3, listing, already used); GET_PED_IN_VEHICLE_SEAT 0x8F49AC9944BF22DD (3, listing) |
| Seat belt (toggle) | Vehicle tuning, 4261 | "Never knocked off" on you; and if you leave the driver's seat at 8 m/s or more and are ragdolling within 1.5 s, you are put back in the driver's seat | SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE 0xE4B883B7859ACA96 (3, listing; 1 never, 0 default); IS_PED_RAGDOLL 0xA7E3A4AAB81B1688 (2, listing); SET_PED_INTO_VEHICLE 0x61E3F9C208A4F29D (5, listing); GET_ENTITY_SPEED 0x5ACC207E04945AEF (2, listing, already used) |
| Drive on water (toggle) | Vehicle tuning, 4262 | Non-boat you drive, within 4 m below to 0.4 m above the calm water level: held at water height + wheel depth (model dimensions) by velocity; speed from accelerate/brake along the heading (max 35 m/s), steering turns the heading | GET_WATER_HEIGHT_NO_WAVES 0x5D9D3FC0230C96F5 (3, listing); GET_ENTITY_MODEL 0x6DEF2C9A2589560C, GET_MODEL_DIMENSIONS 0x2FAB58182347222A (already used); IS_THIS_MODEL_A_BOAT 0xA48BC4EA86630383 (1, listing); GET_ENTITY_COORDS, GET/SET_ENTITY_VELOCITY (already used); GET_ENTITY_FORWARD_VECTOR 0xA44F6468DBED263F (2, listing); GET_ENTITY_HEADING 0x91D0AAF83DCF226A (2, listing); SET_ENTITY_HEADING 0xBA3B9AE430D463F9 (3, listing, already used); GET_CONTROL_NORMAL 0xACD84A9C13C36472 (2, listing) |
| Horn boost (toggle) | Vehicle tuning, 4263 | While you drive and hold the horn, forward speed +0.6 m/s per frame up to 70 m/s | _IS_PED_PRESSING_HORN 0x379EC409C764E2E7 (2, exe-ghidra-consensus-3) or IS_CONTROL_PRESSED 0x6A8DA5B50C5DE432 (2, listing, already used) with INPUT_VEH_HORN; SET_VEHICLE_FORWARD_SPEED 0x60ED09180606D50B (4, listing, already used by Boost) |
| Rainbow paint (toggle) | Vehicle looks, 4264 | Worker tick: every 0.5 s the car you are in steps to the next paint (the Paint row's respray); the paint it had is read first and put back on off, car change, reset or unload | No native: spawn.rs respray / new `paint_now` (same memory path as Paint) |
| Vehicle preset slot (slider 1..5), Save this car to the slot, Spawn the car in the slot | Vehicles, 4265..4267 | Save: model hash, paint, finish, name and the installed catalog items of the car you are in or next to, one line per slot in `saved-vehicles.txt` beside the log. Spawn: the Spawn-vehicle path (`spawn_entry`), then the items (`install_items`, as copy_look does), paint and finish | No native: spawn.rs / garage.rs item code |

Skipped: **plate text**: no native in the game's table and no known memory layout for the plate string; vehlooks' Plate style (catalog plate items) remains the only plate row.

Ids: vehx is 4260..4268 in the extras range, between playerx (4240..4245) and cheats (4300..); `worldx::tests::ranges_do_not_overlap` covers it. Restore paths: vehx::frame (script thread) undoes grip and knock-off on the next frame; Reset everything -> worldx::reset_all -> vehx::reset; unload -> worldx::shutdown -> vehx::shutdown (native undo on the script thread, paint put back through the stored Game).

Translations: the 19 new strings and the three changed section descriptions (Vehicles, Vehicle tuning, Vehicle looks) are in ru, tr and zh-CN, **translated by Claude** (AI, not checked by a native speaker).

Tests: 72 passed, 1 ignored (3 new in vehx: switches/slider/reset, preset line round trip, control ids).

Needs live testing:
- Drift: whether SET_VEHICLE_REDUCE_GRIP takes a bool in VI (its confidence is medium; 9 script calls).
- Seat belt: whether the game ejects through the windscreen at all, whether the knock-off setting covers it, and whether the re-seat fires; it also puts you back if you bail out of a car moving 8 m/s or more.
- Drive on water: the biggest guess. Velocity control may fight the car's water physics (sinking, engine dying, wheels spinning); watch for the car being yanked when it reaches a shore, and for GET_WATER_HEIGHT_NO_WAVES failing far from the coast.
- Horn boost: _IS_PED_PRESSING_HORN is an exe-ghidra name; the INPUT_VEH_HORN fallback should cover it.
- Rainbow paint: respray + look rebuild twice a second; check for hitches and that the old paint comes back.
- Saved vehicles: whether reinstalling the whole item list (including the base spec and paint items) on a fresh car gives the same look or doubles parts.

## Added (gaps3) 2026-12-08 (branch gaps3 from integrate4, commit 3c6da14; experimental, not tested in game)

Correction to the table above: most of the Weapons, Camera and HUD "missing" items were **already present** before gaps3. Every hash they use was checked against `openrage/assets/gta6_script_names/natives-gta6-merged.json` (name, cells and confidence match):
- One-shot kill, rapid fire, delete gun, no recoil, gravity / force / teleport guns: Weapons > Combat (combat.rs, ids 3607, 3608, 3611, 3609 ...). Rapid fire = an extra SHOOT_SINGLE_BULLET_BETWEEN_COORDS 0x389F90D37989AB34 (12 cells, listing) of your selected weapon along the camera ray every other frame while aiming and holding fire. Delete gun = on the first frame of a shot, the entity you free-aim at (GET_ENTITY_PLAYER_IS_FREE_AIMING_AT 0xF47CF152597E83EE) gets SET_ENTITY_AS_MISSION_ENTITY 0xF7D1A79123E63D77 then DELETE_PED 0x066C9A3A33F10EBF / DELETE_ENTITY 0x42E65B68B32C7387 (1 cell, pointer); never you, other players, mission entities or your own vehicle.
- FOV slider (game, 30..110 degrees) and camera shake off: Camera & GUI (camerafov.rs, 4030, 4031). The game has no gameplay-FOV setter (only GET_GAMEPLAY_CAM_FOV 0x311391AF095691A5), so a script camera copies the gameplay camera each frame with SET_CAM_FOV 0x77262BD6D89991A6.
- Coordinates and FPS box: Camera & GUI (hud.rs, 4020), GET_FRAME_COUNT 0x030EFF3E882056A7.

What gaps3 changed (no new module; ids 4280..4299 left unused):

| Row | Where | Change | Natives (hash, cells, confidence) |
|---|---|---|---|
| Coordinates & FPS (now a slider: off, both, coordinates only, FPS only) | Camera & GUI, id 4020 | Coordinates and FPS can be shown apart; the FPS line also shows the frame time (ms); only the asked-for value is sampled | GET_FRAME_COUNT 0x030EFF3E882056A7 (0, ret 1, listing, already used) |
| No camera shake | Camera & GUI, 4031 | Besides zeroing the gameplay and cinematic shake amplitude each frame, a gameplay shake already running is stopped | IS_GAMEPLAY_CAM_SHAKING 0x5F5B241015B3A0B5 (0, ret 1, listing); STOP_GAMEPLAY_CAM_SHAKING 0x6F049A061F21BC2D (1, listing); both already used by combat.rs No recoil |
| Rapid fire, Delete gun, No recoil | Weapons | Listed directly in Weapons (still in Combat too), as gaps1 did for one-shot kill; section description updated | (combat.rs, unchanged) |

Skipped:
- **Weapon attachments (scopes, suppressors, grips)**: the table has only weapon-object component natives of medium confidence that take a script array of part hashes (_ADD_WEAPON_OBJECT_COMPONENTS 0x7EB4D8252084C7E1, _REMOVE_WEAPON_OBJECT_COMPONENTS 0x6F96CA1470CDD36D, 1 script call each; the part list reader 0xA090BB4E508ADB54 is unnamed). The VI script-array layout these expect is not known (a wrong guess writes past the buffer), and there is no list of part hashes (VI uses weaponpreset_/weaponkit_ items, not GTA V COMPONENT_ names). Tint and flashlight (weaponmods.rs) remain the only weapon-look rows.
- **Radar-only hide**: no minimap show / hide native in the table (no DISPLAY_RADAR or equivalent; HUD and MAP namespaces searched). The only candidates are unnamed with low-confidence guesses (0xA1EA197B49682366 "_SET_SHOW_MINIMAP_OVERRIDE", 0xC153EA3E71DE8BD8 "_SET_MINIMAP_SCRIPT_OVERRIDE"), so they were not used. Hide HUD (PHOTO_MODE_THIS_FRAME) still hides everything.

Translations: 4 new strings and 2 changed ones (Weapons description, HUD box help) in ru, tr and zh-CN, **translated by Claude** (AI, not checked by a native speaker).

Tests: 80 passed, 1 ignored (new: hud::tests::modes_and_lines).

Needs live testing:
- HUD box: each slider step shows the right lines; FPS only leaves no stale coordinates; Left from off goes to FPS only.
- No camera shake: STOP_GAMEPLAY_CAM_SHAKING every frame while a shake runs (explosions, drunk, vehicle speed) should not hitch the camera.
- Weapons rows: Rapid fire, Delete gun and No recoil toggle the same switches as Combat (labels match in both places).

## Added (gaps4) 2026-12-08 (branch gaps4 from integrate4; experimental, not tested in game)

Same method as gaps1/gaps2: every hash below is in `openrage/assets/gta6_script_names/natives-gta6-merged.json` under the name given (cells, confidence). Hash arguments (loco types, moods) are the constants the game's decompiled story scripts pass to that native, named in names-text.tsv and checked as joaat in `walk::tests`.

Correction to the table above: **time freeze** was already present (World > Freeze time of day, PAUSE_CLOCK once); **landmarks** were already present as a list mechanism (ships empty); **cheats** already had 41 rows run by worldsmith's own actions.

| Row | Where | How | Natives (hash, cells, confidence) |
|---|---|---|---|
| Type coordinates | Teleport, id 4116 (`teleports::TYPE`) | Opens the menu search box with `tp `; while the text parses as `tp x y z` / `x y z` / `x, y, z` (|x|,|y| <= 20000, -500 <= z <= 5000) the list shows one "Teleport to x, y, z" line and Enter goes there with your car (landmarks' path, +0.5 m, car set on its wheels). Typing now also takes `-` `.` `,` (main row and numpad). devcmd `tp x y z` (dev builds) uses the same parser, taken in director::devcmd_file | none new (spawn::teleport, SET_VEHICLE_ON_GROUND_PROPERLY already used) |
| Lock time at (slider: off, 00:00..23:00) | World, id 4003 (`worldx::TIME_LOCK`, after Freeze time) | Every 2 s (worldx tick): pause the clock and, if not at h:00, set it; off / Reset everything / unload unpause it unless Freeze time of day is on | PAUSE_CLOCK 0x6D40C881B2E5A6F3 (2, listing, already used); SET_CLOCK_TIME 0x04D21127C5AD3A60 (4, listing, already used); GET_CLOCK_HOURS 0x3D4E6E6637D30DF7 (0, ret 1, listing); GET_CLOCK_MINUTES 0x47DC2440B1E9DDCE (0, ret 1, listing) |
| Walk style (you / selected person): 11 more styles | Walk style, ids 4040/4041 (existing rows, 7 -> 17 values) | The game's loco motion types injured 0xE04AF11C, scared 0x7A531C31, drugged 0xA397EF86, anxious 0x0570424A, nervous 0x2A0904B8, sad 0x204992D5, dazed 0x40F89D7F, slow 0xC4EE147F, relaxed 0xAFD53E15, low_stamina 0x23D4A430, angry 0x1081EE65 (all passed to this native by the scripts, e.g. drugged on PLAYER_PED_ID in 0x05DFEEA1). Fixes the old Injured style, which passed a C string | _SET_PED_DESIRED_LOCO_MOTION_TYPE 0x13334B63760A1852 (3, listing-guess, 106 calls, already used); _CLEAR_PED_DESIRED_LOCO_MOTION_TYPE 0x2705DD77A70824A4 (2, already used) |
| Facial mood (you) (slider: game + 14) | Walk style, id 4042 (`walk::MOOD`) | Sets the mood on the player ped (again after a character switch); game / Reset / unload clear it. Moods: moodnormal, moodhappy, moodangry, moodagitated, moodscared, moodpanic, MoodNervous, MoodTired, moodsleeping, MoodConcentration, MoodStalking, moodexertionextreme, MoodExcited, MoodAngryInjured (each passed to this native by the scripts); third cell 4 (100 of 160 decompiled script calls) | _SET_PLAYER_FACIAL_MOOD 0x59791CA11BEAE9E6 (4, exe-behaviour-medium, 163 calls; cell 2 is a hash slot in names-native-hash-slots.tsv); _CLEAR_PLAYER_FACIAL_MOOD 0xCFD4D778F92C407C (2, exe-behaviour-medium) |

Ids: menu ids 4300..4329 asked for are taken by cheats.rs (4300..4340), so gaps4 extends existing ranges: worldx 4000..4003 (+4003), walk 4040..4042 (+4042), teleports 4100..4116 (+4116); `worldx::tests::ranges_do_not_overlap` still passes. toggles::FREEZE is now pub(crate).

Skipped:
- **Landmark coordinates**: no verified GTA VI position exists in the repo or mod-src (no worldsmith.log copy, positions.txt or landmarks.txt; SCENES.md and the other notes hold none). The list mechanism ships unchanged (Left saves where you stand to landmarks.txt).
- **Movement clip sets**: the native table has no SET_PED_MOVEMENT_CLIPSET (or any movement clip-set setter); REQUEST_CLIP_SET exists but nothing applies a set to a ped, so walk styles use the game's loco motion types instead.
- **Game's own cheats**: they are run inside the story script shared.story000 (0xC3607FD5): a button-sequence buffer maps to a cheat id, gated by UNLOCK_IS_UNLOCKED on the `unlock_cheat_*` item, then a script function pointer (func_09B601) runs it. No native starts a cheat; the only cheat-named natives are STAT_SET_CHEAT_IS_ACTIVE (a stat), _0x080FFE81EDA3499E and _0xFC2FB742A0E6A6F3 (unnamed, low-confidence guesses). Unlocking the items would change saved progress, so Cheats keeps worldsmith's own actions.

Translations: the 31 new strings and the changed Teleport / Walk style descriptions and walk help are in ru, tr and zh-CN, **translated by Claude** (AI, not checked by a native speaker).

Tests: 82 passed, 1 ignored (new: teleports typed-coordinate parser, walk styles/moods with joaat checks, worldx time-lock slider).

Needs live testing:
- Type coordinates: that `-` `.` `,` reach the search box on the user's keyboard layout (VK_OEM_MINUS/PERIOD/COMMA) and the numpad; teleport height (+0.5 m) when typing ground z.
- Lock time: the 2 s re-set should not flicker the sky; check missions that set the time themselves.
- Loco types: whether each type sticks while walking (scripts set them once), how slow / relaxed / low_stamina look, and that Game clears them.
- Facial mood: the effect of the third cell (4 here; scripts also pass 0 and 6), and whether cutscenes or scripts replace the mood.

## Added (gaps5) 2026-12-08 (branch gaps5 from integrate6, commit c15122d; experimental, not tested in game)

Same method as gaps1-gaps4: every hash below is in `openrage/assets/gta6_script_names/natives-gta6-merged.json` under the name given, with the cell count shown (entity = 2 cells; a group is an entity). The control id is the joaat of the input name, a hash-slot in names-text.tsv (INPUT_PHONE 0x4CF871D0, checked in `phone::tests`).

| Row | Where | How | Natives (hash, cells, confidence) |
|---|---|---|---|
| Bodyguard formation (slider: game, loose, circle, line, tight) | People, id 4280 (`guardx::FORMATION`, after Guards count) | About once a second (script frame) sets the formation type and spacing on your group (the bodyguards are its members). Game puts it back (type 0, spacing -1). Types are GTA V's (0 follow, 1 circle around the leader, 3 line abreast) with spacing 5 / 3 / 2 / 1.2 m; VI's type numbers are not checked. New bodyguards spawn in that shape around you and face your way (pure offsets, `guardx::offset`); game keeps the old spiral. If your group changes (Play as), the old group is put back first | GET_PED_GROUP_INDEX 0x4B18598A0E9D1ECC (2, ret 2, listing, already used); SET_GROUP_FORMATION 0x508173E131D0A03C (3, listing, 42 script calls); SET_GROUP_FORMATION_SPACING 0xB3D736E9E262BAFF (5, listing, 5 script calls) |
| Bodyguard weapon 1..5 (slider each: mixed, assault rifle, SMG, pump shotgun, sniper rifle, heavy weapon) | People, ids 4281..4285 (`guardx::WEAPON`..) | Picks one of the crate's 5 bodyguard loadouts (people.rs GUARD_LOADOUTS: lo_mission_default_assault, lo_mission_default_smg_tactical, lo_mission_default_shotgun_pump, lo_coa_ship_sniper, lo_air_final_kordell_heavy) for that guard; mixed = the old one-of-each order. Used by the next Bodyguards; a guard already out gets the loadout at once and draws his best weapon (`people::rearm_guard`) | No new native: the existing loadout script task (GIVE_LOADOUT_TO_PED 0xCAC8B3FE410DB19E, 6, already used) and draw (GET_BEST_PED_WEAPON 0x7477751D7B7C1671, SET_CURRENT_PED_WEAPON 0xAB6883F352096D4D, already used) |
| Phone off (toggle; label shows "on while you play as someone else" when it is on by itself) | Character & body and Playable characters, id 4290 (`phone::PHONE_OFF`) | Every script frame the phone button is disabled, as padmenu.rs does while the pad menu is open. It is **also on by itself while you play as someone else** (swap.rs Play as / Vicki / Mandy / nearest), because the phone must not be used in a borrowed body; this only blocks an input for one frame at a time, so there is nothing to put back. A phone that comes up anyway (a story call) is logged once ("phone: the phone is up although Phone off is on") | DISABLE_CONTROL_ACTION 0xF863094301664992 (3, listing, already used by padmenu.rs); IS_PED_RUNNING_MOBILE_PHONE_TASK 0x7D0DA88AD501AD08 (3, ret 1, listing, 526 script calls) |

Ids: guardx is 4280..4285 and phone is 4290 in the extras range (worldx dispatch), the gap gaps3 left between vehx (4260..4267) and cheats (4300..4340); `worldx::tests::ranges_do_not_overlap` covers both. No devcmds were added.

Restore paths: Reset everything -> worldx::reset_all -> guardx::reset (game formation, mixed weapons; the next frames put the group back) and phone::reset; unload -> worldx::shutdown -> guardx::shutdown (puts the group's formation back at once on the script thread).

Skipped:
- **Map blip tools (hide / show blips)**: the table has no way to list all blips (no GET_FIRST_BLIP_INFO_ID or equivalent) and no display or alpha setter (no SET_BLIP_DISPLAY / SET_BLIP_ALPHA). The only hide candidate is BLIP_ADD_MODIFIER 0x40E921D099D2C9B5 (2, listing) with the text hash blip_modifier_hidden 0xB946AEF0, whose name is a value-only guess, and it needs a blip handle per blip; GET_BLIP_FROM_ENTITY 0x4292902F92D3BE57 takes an unknown hash as its third cell. _SET_BLIP_TYPE_ENABLED 0xF2E464A4CC623307 (exe-ghidra-medium, low estimate) takes type hashes nobody has named. Not used.
- **Mobile radio (radio on foot)**: no mobile or phone radio command (GTA V's SET_MOBILE_RADIO_ENABLED_DURING_GAMEPLAY and SET_MOBILE_PHONE_RADIO_STATE are absent). The candidates act on the player's vehicle radio or on an entity's radio emitter: _TURN_PLAYER_RADIO_ON 0x5F757FE3CEA9DC72 (1, exe-ghidra-consensus-3, 2 script calls) and _TURN_ENTITY_RADIO_ON 0x31B01D2DA84EFE7B (3, exe-ghidra-consensus-3); nothing shows a ped has an emitter. VI does have portable radio props (VI-Patch ri.c), which could be a later route.

Translations: 20 new strings and the three changed section descriptions (Character & body, People, Playable characters) are in ru, tr and zh-CN, **translated by Claude** (AI, not checked by a native speaker).

Tests: 101 passed, 1 ignored (new: guardx formation offsets, your-frame to world and heading, slider cycling and weapon picks; phone state with auto while playing as someone else and the INPUT_PHONE hash).

Needs live testing:
- Formation: whether VI uses V's type numbers (0 / 1 / 3) and spacing values, whether guards keep the shape while you walk, run and fight, and that Game puts the default back. Check also after Play as and back (the group changes).
- Spawn placement: new guards stand in the chosen shape, on the ground, facing your way.
- Weapons: a fresh guard holds the chosen weapon; a guard already out gets the new loadout added, but may keep holding an older weapon if the game rates it better (spawn again to be sure). "Heavy weapon" (lo_air_final_kordell_heavy) and "Sniper rifle" (lo_coa_ship_sniper) are named from the loadout names only.
- Phone off: the phone button does nothing with it on, and during Play as with it off (label shows the auto state); the menu and its pad keys still work; a story call still rings (expected; look for the log line).

## Added (gaps6) 2026-12-08 (branch gaps6 from main 18e340b; experimental, not tested in game)

Every hash below is in `openrage/assets/gta6_script_names/natives-gta6-merged.json` (object = 2 cells, hash or array pointer = 1 cell).

| Row | Where | How | Natives (hash, cells, confidence) |
|---|---|---|---|
| Weapon part (slider) | Weapons, id 4222 (`weaponmods::PART`) | Reads the parts on the weapon in your hand, adds the ones taken off here, Left / Right picks one (shown as `k / n 0xHASH (on/off)`) | GET_CURRENT_PED_WEAPON_ENTITY_INDEX (already used); 0xA090BB4E508ADB54 (3, ret 1, unnamed, estimate "_GET_MODIFIER_KEYS_OF_OBJECT" low, fills a script array) |
| Take the picked part off / put it back | Weapons, id 4223 (`weaponmods::PART_TOGGLE`) | Enter: part on -> removed with the one-hash native; part taken off here -> added back as a one-element array; result re-checked and logged | _IS_WEAPON_MOD_ON_WEAPON_OBJECT 0x0BBE7D0D80981DB3 (3, ret 1, exe-behaviour-medium); _REMOVE_WEAPON_OBJECT_COMPONENT 0x097C22FBD51D88D4 (3, ret 1, exe-behaviour-medium); _ADD_WEAPON_OBJECT_COMPONENTS 0x7EB4D8252084C7E1 (3, ret 1, exe-ghidra-medium) |
| Tyres (catalog cycle) | Vehicle looks, id 4204 (`vehlooks`, 5th kind) | Like Wheels, but only the catalog slots tyres 0x85BE39BE, tyre 0x6D3A1CE5, tire 0xE8A4BB1E (joaat checked in `vehlooks::tests`) | No new native (spawn::install_item, as the other vehlooks rows) |

Safety for the part natives: the VI script-array layout is still unverified. Arrays are passed GTA V style (cell 0 = count, one 8-byte cell per hash) inside a 512-cell zeroed buffer; a read that writes past 32 parts, gives a count over 32, a zero hash or a value over 32 bits switches the parts rows off for the session (label "off (see log)", raw head of the buffer logged). `PARTS_ENABLED` in weaponmods.rs turns them off at build time. No devcmds were added (weaponmods has none).

Still missing:
- **Adding new attachments** (scope on a bare gun): no list of VI part hashes exists (no item names for scopes / suppressors / grips in names-text.tsv; VI uses weaponpreset_ / weaponkit_ items). Only parts the weapon already has can be taken off and put back. Once the part read works in game, its logged hashes are the start of such a list.
- **Wheel type, custom tyres, tyre smoke**: the table has no wheel-type, custom-tyre or tyre-smoke native (searched WHEEL, TYRE, TIRE, RIM, SMOKE, MOD_KIT). Tyre-related natives that exist are damage / burst ones (SET_VEHICLE_TYRES_CAN_BURST is already Bulletproof in toggles.rs) and the unnamed low-confidence _SET_TYRE_TRACTION_MODE 0x26C8AB6462ED073B (only three model hashes; not used). Tyre and rim looks are catalog items: Wheels (all wheel slots) and the new Tyres row.

Translations: 9 new strings in ru, tr and zh-CN, **translated by Claude** (AI, not checked by a native speaker).

Tests: 241 passed, 1 ignored (new: weaponmods array parsing, merge and cycling, ids; vehlooks tyre slot hashes).

Needs live testing:
- Weapon part with a gun that has a visible part (scope or suppressor, e.g. a mission weapon): the list is not empty, the row is not switched off, and the log line "weaponmods: weapon ... parts on [...]" shows plausible 32-bit hashes. With a bare pistol: "this weapon has none", no crash.
- Take off: the part vanishes from the model (and a suppressor stops suppressing); Enter again puts it back. "no change" means the call did nothing.
- Switch weapons between picks: the list resets for the new weapon; a stale pick does not touch the new weapon.
- If the game crashes on the first pick, set `PARTS_ENABLED = false` and note it here (array layout wrong).
- Tyres on a few cars: some models have none ("this model has none"); the ones with items change the tyre look.

## Added (gaps7) 2026-12-08 (branch gaps7 from integrate15 758dd1f; experimental, not tested in game)

Hashes are in `openrage/assets/gta6_script_names/natives-gta6-merged.json` under the name given (cells, confidence).

| Row | Where | How | Natives (hash, cells, confidence) |
|---|---|---|---|
| Low gravity (slider: game, half, Mars, Moon) | Player, id 4245 (`playerx::MOON`) | No gravity-scale native exists (SET_PED_GRAVITY and SET_VEHICLE_GRAVITY only take on/off), so it is rebuilt: each script frame while you are on foot and in the air (not noclip / jetpack), (1 - k) of that frame's fall speed (9.81 * dt, dt clamped to 0.1 s) is given back as upward velocity. Switches itself off for the session (label "off (see log)", log line "playerx: low gravity switched off: ...") on a non-finite or over-150 m/s velocity read, or after 20 s in the air; moving the slider clears that | IS_ENTITY_IN_AIR 0xB68DFF497791C813 (2, ret 1, listing, 343 calls); GET/SET_ENTITY_VELOCITY (already used by Super jump) |
| Calm water (slider: game, flat, low waves) | World, id 4004 (`worldx::WAVES`) | Every 2 s (worldx tick, like Wind) sets the wave scale 0.0 / 0.4; game / Reset everything / unload set 1.0 (GTA V's default) back. If the call does not run the row switches off ("off (see log)") | SET_CALMED_WAVE_HEIGHT_SCALER 0x72311B09CC69CACF (1 float, context+layout, 2 script calls) |

Skipped (no credible native):
- **Vehicle weapons**: GET/SET_CURRENT_PED_VEHICLE_WEAPON (listing) only pick a weapon the vehicle already has; there is no native to add one. Shooting from the car could reuse SHOOT_SINGLE_BULLET_BETWEEN_COORDS (listing, combat.rs), but no VI rocket / heavy weapon hash is known in the repo or mod-src, and no vehicle horn / fire input hash is checked.
- **IPLs / interiors**: REQUEST_IPL_HASH 0x85651925A68983A5, REMOVE_IPL_HASH 0x4BFEB469A5C1A308, IS_IPL_ACTIVE_HASH 0xEF42C48328864646 are all listing, but no IPL hash or name list exists in the repo or mod-src (only the native entries; no decompiled call sites were found), so a menu would have nothing to load.
- **Robbery cooldown reset**: _SET_COOLDOWN_EXPIRY_TIME 0x558F3B7015323155 / _TRY_START_COOLDOWN (exe-behaviour-medium) take cooldown ids nobody has named; _FORCE_RESET_ROBBERY_SITE 0xEF59D745E01C1081 is unnamed with a low-confidence estimate. Writing guessed cooldowns could corrupt saved progress.
- **Map blips, mobile radio, radar-only toggle**: unchanged since gaps3 / gaps5 (see those Skipped lists); the native search found nothing new.

Translations: 9 new strings and the Player / World section descriptions in ru, tr and zh-CN, **translated by Claude** (AI, not checked by a native speaker).

Tests: 250 passed, 1 ignored (new: playerx low-gravity math, odd-read check and slider/auto-off; worldx calm-water slider and auto-off; apply keeps the calm-water undo bit).

In-game check list:
- [ ] Low gravity Moon: a normal jump goes much higher and lands slowly; a fall from a roof is slow. Half / Mars feel in between.
- [ ] Low gravity does nothing in a car, in noclip or with the jetpack; game puts normal falling back at once.
- [ ] Low gravity: ragdoll / parachute / falling off a cliff do not fling you or stick you in the air; no "low gravity switched off" line in worldsmith.log unless something was odd.
- [ ] Calm water flat: open-sea waves go flat within 2 s (check from a boat and the shore); low waves are visibly smaller; game brings normal waves back.
- [ ] Calm water: if nothing changes, the scaler may only apply in "calmed" areas or need a different value range; note it here. If the row shows "off (see log)", the native did not run.
- [ ] Reset everything and unload put normal gravity and waves back.

## Walk style: more named loco types and presets (2026-12-08, experimental, not tested in game)

Hashes from the walk-style call sites (F:\gta6-work\walk\h_*.txt) cracked offline by joaat of script string literals, game text tokens and emotion/gait prefix-suffix combinations (F:\gta6-work\walk\crack2.py..crack4.py). Walk style now has 39 values (was 22).

- New loco motion types (_SET_PED_DESIRED_LOCO_MOTION_TYPE): injured_left_leg 0x314A826D, injured_right_leg 0xAF5E53F3.
- New emotional loco presets (_PED_EMOTIONAL_PRESET_LOCO_MOTION): default_sad, default_angry 0x502D5CE1, default_scared 0x8ABF53AE (the most used), default_nervous, default_anxious, default_furious, default_excited, default_shocked, default_agitated, default_curious, default_panic, drunk_tipsy, drunk_medium, drunk_extreme 0xE1F7C699, angry_injured.
- Also named, not in the menu: default_none 0x6FC7F387, default_wtf 0xDF53FB4D (preset list).
- Still unnamed: the most common loco type 0x46390A9D and most of the 144 preset hashes. No female styles (sexy, confident, sassy, posh, MP_Style_*) matched any hash.
- Translations: the 14 new strings and the changed walk help are English placeholders in ru, tr and zh-CN.

## Weapon attachments (2026-12-08, branch attach; experimental, not tested in game)

The add command exists: the shared script library (0x08D17348, func_08C21D / func_08C46B) puts mods on a weapon object with WEAPON::_ADD_WEAPON_OBJECT_COMPONENTS 0x7EB4D8252084C7E1 (object, int[] of mod item hashes) and takes one off with _REMOVE_WEAPON_OBJECT_COMPONENT 0x097C22FBD51D88D4; _IS_WEAPON_MOD_ON_WEAPON_OBJECT 0x0BBE7D0D80981DB3 is the HAS_..._COMPONENT check. The list a weapon item can take is WEAPON::_GET_MOD_ITEMS_FOR_WEAPON_ITEM 0xEA6BBD45D8A1E164 (weapon item hash, out int[]), used by the inventory / shop UI (0x17CA1D94). Script array layout read from the handlers (0x4ABDAB0, 0x4AAF690): +0x08 count, +0x0C capacity, +0x10 stride, elements from +0x28. The gun-shop tutorial (0xFD01A51A) only buys and equips weapons and ammo; it gives no attachment.

- Weapons > Attachments: one row per mod of the weapon in hand (up to 18), toggled on / off; the list re-reads every second while that page is open. Rows show the mod item hash: no item names are known yet.
- devcmd (devcmd.txt beside the log): `weapon attach list`, `weapon attach <n|hash|name>`, `weapon detach <n|hash|name>` (n from the list, an 8-digit hex hash, or a name hashed with joaat).
- Only the weapon object in hand changes; the inventory item does not, so the stock look may come back after holstering or swapping. Persisting would need the inventory path (_INVENTORY_EQUIP_ITEM_WITH_GUID / _ADD_INVENTORY_ITEM_TO_PED, async), not done.
- Translations: the 5 new strings are English placeholders in ru, tr and zh-CN.

Test in game:
1. Take out a pistol, open Weapons > Attachments: rows appear (none with no weapon or fists). Log `weapon attach list` too and compare counts.
2. Toggle each row: watch the model (scope, suppressor, grip, mag, light) and the label going on / off. "the weapon did not take it" means the add ran but the mod check stays off.
3. Fire with a suppressor on (sound), aim with a scope on (zoom), reload with an extended mag on (clip size).
4. Holster and draw again, then swap weapons and back: note whether attachments stay.
5. Try a rifle and a shotgun; try `weapon attach <hash>` with a hash of another weapon's list (should not take or should be harmless).
6. If no rows ever appear, the item hash guess is wrong: log line from `weapon attach list` shows the weapon item hash used (object item hash first, then GET_CURRENT_PED_WEAPON).

## Added 2026-12-08: street racers (racers.rs; experimental, not tested in game)

World > Spawn street racers, Racer mode (cruise ahead / race me / chase me), Racer count (1-4), Racer distance (100-800 m, default 300), Remove street racers. devcmd `racers <n> [cruise|race|chase] [dist]` and `racers clear`; chat `/racers` and `/streetrace`.
Cars are random Sports or Super models from the vehicle list, placed on the road node nearest the point ahead (GET_CLOSEST_VEHICLE_NODE_WITH_HEADING; if it fails or answers more than 150 m off, the heading offset snapped to the ground). Drivers are a nearby local's model with driver ability and aggressiveness 1.0. Racers are deleted past 1.5 km or after 5 minutes.
No Freeway or Highway landmark was added: F:\gta6-work\map\locations.json has no freeway or highway coordinates.

Test steps:
1. On a straight city road, World > Spawn street racers with the defaults (2, cruise ahead, 300 m). Look ahead: two fast cars should appear on the road, facing your way, and drive off fast. Check the log for `racers: road node ... rejected` (the node command's output layout guess was wrong) and `tasked true`.
2. If cars appear off-road or inside buildings, the node lookup failed and the ground fallback was used: note the log lines.
3. `/racers 4 race 500` with a waypoint set: four cars should head to the waypoint at top speed. Without a waypoint they go 2 km ahead.
4. `/streetrace 1 chase 100`: one car should come after you and follow; drive away and check it keeps up.
5. Drive more than 1.5 km away (or wait 5 minutes): the racers and their cars should vanish (log `racers: N despawned`).
6. Remove street racers / `/racers clear` deletes them at once. Unload worldsmith with racers alive: no crash.
7. If drivers stand next to their cars instead of driving, SET_PED_INTO_VEHICLE did not take: note the log.

Street racers live test 2026-12-08: cruise, race and chase all spawn on the road with drivers and drive (17-36 m/s). Fixes: devcmd.txt routes through chat::dev (racers works from the file), TASK_VEHICLE_FOLLOW min distance is an int, chase uses the race style. `racers status` added. Not tested with the player in a car (seating crashed the game, larp-image+0xc5169d).
