// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Walk styles for you and a selected person (the Director's selection, else the nearest person
//! within 15 m). the game has no V-style movement clip set command: its scripts pick a walk with a
//! loco motion type (a joaat name such as "injured" or "scared") or an emotional loco preset
//! ("default_tired"), both found by matching the hashes its scripts pass. Plus pace and drunk.
//! Experimental.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{PLAYER_PED_ID, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const DOES_ENTITY_EXIST: u64 = 0xD1F0_E988_2BD4_2914;
const SET_PED_MOVE_RATE_OVERRIDE: u64 = 0x5AF5_C62E_F7A4_07F0;
const CLEAR_PED_MOVE_RATE_OVERRIDE: u64 = 0xA61F_8F08_4BE6_748A;
const SET_PED_MAX_MOVE_BLEND_RATIO: u64 = 0xBD88_2D14_6BFE_0D2D;
const CLEAR_PED_MAX_MOVE_BLEND_RATIO: u64 = 0x213B_0A1D_34B2_79B2;
const SET_PED_DESIRED_LOCO_MOTION_TYPE: u64 = 0x1333_4B63_760A_1852;
const CLEAR_PED_DESIRED_LOCO_MOTION_TYPE: u64 = 0x2705_DD77_A708_24A4;
const CLEAR_PED_WALK_STYLE: u64 = 0xBA5F_D42B_D017_8906;
const SET_PED_DRUNKNESS: u64 = 0xA4FB_052C_BF93_30AA;
const RESET_PED_DRUNKNESS: u64 = 0x11F9_F41C_1A1C_8E20;
/// The scripts call it as (hash, ped) before setting a loco type; 3 cells.
const REQUEST_PED_VIA_MOTION_TYPE_ASSET: u64 = 0x656E_61FC_0815_DAF4;
/// (ped, preset hash, other ped or 0, duration -1, 4): 7 cells, the scripts' only form.
const PED_EMOTIONAL_PRESET_LOCO_MOTION: u64 = 0xB74A_8687_554F_AF25;
const PED_CLEAR_LOCO_MOTION: u64 = 0xD450_80B2_6CA3_091B;
const SET_PLAYER_FACIAL_MOOD: u64 = 0x5979_1CA1_1BEA_E9E6;
const CLEAR_PLAYER_FACIAL_MOOD: u64 = 0xCFD4_D778_F92C_407C;

pub const BASE: usize = 4040;
pub const YOU: usize = BASE;
pub const THEM: usize = BASE + 1;
/// Facial mood (you), gaps4.
pub const MOOD: usize = BASE + 2;
pub const END: usize = BASE + 3;
pub const IDS: [usize; 3] = [YOU, THEM, MOOD];

const N: usize = 39;
const GAME: usize = 0;
const STROLL: usize = 1;
const BRISK: usize = 2;
const HURRIED: usize = 3;
const WALK_ONLY: usize = 4;
const DRUNK: usize = 5;
const INJURED: usize = 6;
/// Loco motion types the game's scripts set (hashes matched at the call sites).
const LOCO: [(usize, &str); 12] = [(7, "normal"), (8, "relaxed"), (9, "slow"), (10, "sad"), (11, "nervous"), (12, "scared"), (13, "angry"), (19, "drugged"), (20, "anxious"), (21, "low_stamina"), (22, "injured_left_leg"), (23, "injured_right_leg")];
const DAZED: usize = 14;
/// Emotional loco presets the scripts play (`default_*`, `drunk_*`, angry_injured).
const PRESET: [(usize, &str); 19] = [
    (15, "default_tired"),
    (16, "default_exhausted"),
    (17, "default_brave"),
    (18, "default_cautious"),
    (24, "default_sad"),
    (25, "default_angry"),
    (26, "default_scared"),
    (27, "default_nervous"),
    (28, "default_anxious"),
    (29, "default_furious"),
    (30, "default_excited"),
    (31, "default_shocked"),
    (32, "default_agitated"),
    (33, "default_curious"),
    (34, "default_panic"),
    (35, "drunk_tipsy"),
    (36, "drunk_medium"),
    (37, "drunk_extreme"),
    (38, "angry_injured"),
];

fn loco_hash(k: usize) -> Option<u32> {
    match k {
        INJURED => Some(crate::actions::joaat("injured")),
        DAZED => Some(crate::actions::joaat("dazed")),
        _ => LOCO.iter().find(|e| e.0 == k).map(|e| crate::actions::joaat(e.1)),
    }
}

fn preset_hash(k: usize) -> Option<u32> {
    PRESET.iter().find(|e| e.0 == k).map(|e| crate::actions::joaat(e.1))
}
/// Facial moods: joaat of the game's names moodnormal, moodhappy, moodangry, moodagitated,
/// moodscared, moodpanic, MoodNervous, MoodTired, moodsleeping, MoodConcentration, MoodStalking,
/// moodexertionextreme, MoodExcited, MoodAngryInjured (labels in mood_name). Slider value 0 is
/// the game's own mood (cleared), k is MOODS[k - 1].
const MOODS: [u32; 14] = [
    0xD4C4_0235, 0x2C82_3F84, 0x0832_2EB1, 0xC516_10D7, 0xDD86_AA56, 0xDE53_3BC6, 0xD9AF_07F8, 0x8F43_E955, 0x0B41_6790, 0x9C97_4C06, 0x360E_F9F9, 0x1316_8640, 0xB64F_4133, 0xAB85_D7C4,
];
/// The third cell of _SET_PLAYER_FACIAL_MOOD: the value most decompiled script calls pass (100 of 160).
const MOOD_FLAG: u64 = 4;

static MINE: AtomicUsize = AtomicUsize::new(GAME);
static THEIRS: AtomicUsize = AtomicUsize::new(GAME);
/// Facial mood: 0 = game, k = MOODS[k - 1].
static FACE: AtomicUsize = AtomicUsize::new(0);
/// The player ped the mood was last set on (set again after a character switch).
static FACE_ON: Mutex<Option<[u64; 2]>> = Mutex::new(None);
/// The other person: (handle, style).
static OTHER: Mutex<Option<([u64; 2], usize)>> = Mutex::new(None);
/// director6: Director people with their own walk: (entity, handle, style). Kept per person, so
/// picking a style for one Director person no longer resets the one before.
static DIRECTED: Mutex<Vec<(u64, [u64; 2], usize)>> = Mutex::new(Vec::new());

/// Stable words for each style (Director scene files store these, not the index).
const KEYS: [&str; N] = [
    "game", "stroll", "brisk", "hurried", "walk_only", "drunk", "injured", "normal", "relaxed", "slow", "sad", "nervous", "scared", "angry", "dazed", "tired", "exhausted", "brave", "cautious", "drugged", "anxious", "low_stamina",
    "injured_left_leg", "injured_right_leg", "default_sad", "default_angry", "default_scared", "default_nervous", "default_anxious", "default_furious", "default_excited", "default_shocked",
    "default_agitated", "default_curious", "default_panic", "drunk_tipsy", "drunk_medium", "drunk_extreme", "angry_injured",
];

/// Number of styles (0 = the game's own walk).
pub const COUNT: usize = N;

pub fn key(k: usize) -> &'static str {
    KEYS.get(k).copied().unwrap_or("game")
}

/// Style index of a saved / typed word (also the menu label, any case; `-` and spaces as `_`).
pub fn parse_key(w: &str) -> Option<usize> {
    let w = w.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    KEYS.iter().position(|k| *k == w).or_else(|| (0..N).find(|&k| name_en(k).to_ascii_lowercase().replace(' ', "_") == w))
}

/// Untranslated label (for parse_key).
fn name_en(k: usize) -> &'static str {
    match k {
        STROLL => "Slow stroll",
        WALK_ONLY => "Walk only",
        21 => "Low stamina",
        _ => key(k),
    }
}

/// Style label in the menu language.
pub fn label_of(k: usize) -> &'static str {
    name(k)
}

/// Director: gives entity `ent` walk style `k` (GAME clears it) and keeps it applied every
/// frame while the person exists. Queues the natives on the script thread.
pub fn set_directed(base: u64, ent: u64, k: usize) {
    let k = if k < N { k } else { GAME };
    let h = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, ent);
        apply_once(h, k);
        h
    });
    let mut v = DIRECTED.lock().unwrap();
    v.retain(|e| e.0 != ent);
    if let Some(h) = h.filter(|_| k != GAME) {
        v.push((ent, h, k));
    }
}

/// Director: the person is deleted / released; stop driving it (no natives).
pub fn forget_directed(ent: u64) {
    DIRECTED.lock().unwrap().retain(|e| e.0 != ent);
}

fn f(x: f32) -> u64 {
    u64::from(x.to_bits())
}

fn name(k: usize) -> &'static str {
    match k {
        STROLL => tr("Slow stroll"),
        BRISK => tr("Brisk"),
        HURRIED => tr("Hurried"),
        WALK_ONLY => tr("Walk only"),
        DRUNK => tr("Drunk"),
        INJURED => tr("Injured"),
        7 => tr("Normal"),
        8 => tr("Relaxed"),
        9 => tr("Slow"),
        10 => tr("Sad"),
        11 => tr("Nervous"),
        12 => tr("Scared"),
        13 => tr("Angry"),
        DAZED => tr("Dazed"),
        15 => tr("Tired"),
        16 => tr("Exhausted"),
        17 => tr("Brave"),
        18 => tr("Cautious"),
        19 => tr("Drugged"),
        20 => tr("Anxious"),
        21 => tr("Low stamina"),
        22 => tr("Left leg injured"),
        23 => tr("Right leg injured"),
        24 => tr("Mood: sad"),
        25 => tr("Mood: angry"),
        26 => tr("Mood: scared"),
        27 => tr("Mood: nervous"),
        28 => tr("Mood: anxious"),
        29 => tr("Furious"),
        30 => tr("Excited"),
        31 => tr("Shocked"),
        32 => tr("Agitated"),
        33 => tr("Curious"),
        34 => tr("Panicked"),
        35 => tr("Tipsy"),
        36 => tr("Drunk (medium)"),
        37 => tr("Very drunk"),
        38 => tr("Angry and hurt"),
        _ => tr("game"),
    }
}

fn mood_name(k: usize) -> &'static str {
    match k {
        1 => tr("Normal"),
        2 => tr("Happy"),
        3 => tr("Angry"),
        4 => tr("Agitated"),
        5 => tr("Scared"),
        6 => tr("Panic"),
        7 => tr("Nervous"),
        8 => tr("Tired"),
        9 => tr("Sleeping"),
        10 => tr("Concentrating"),
        11 => tr("Stalking"),
        12 => tr("Exhausted"),
        13 => tr("Excited"),
        14 => tr("Angry and hurt"),
        _ => tr("game"),
    }
}

pub fn label(i: usize) -> String {
    if i == MOOD {
        return format!("{}: {}", tr("Facial mood (you)"), mood_name(FACE.load(Ordering::Relaxed)));
    }
    if i == YOU {
        format!("{}: {}", tr("Walk style (you)"), name(MINE.load(Ordering::Relaxed)))
    } else {
        format!("{}: {}", tr("Walk style (selected person)"), name(THEIRS.load(Ordering::Relaxed)))
    }
}

pub fn help(i: usize) -> &'static str {
    if i == MOOD {
        return tr("Left / Right: the game's facial moods (happy, angry, scared, tired, sleeping...) or game (experimental)");
    }
    if i == YOU {
        tr("Left / Right: game, pace styles, drunk, then the game's own walks: injured, normal, relaxed, slow, sad, nervous, scared, angry, dazed, tired, exhausted, brave, cautious, drugged, anxious, low stamina, injured leg, moods (sad, angry, scared, nervous, anxious, furious, excited, shocked, agitated, curious, panicked), tipsy to very drunk, angry and hurt (experimental)")
    } else {
        tr("Same styles for the Director's selected person, else the nearest person within 15 m")
    }
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    if i == MOOD {
        return Some((Some(FACE.load(Ordering::Relaxed)), MOODS.len() + 1));
    }
    Some((Some(if i == YOU { MINE.load(Ordering::Relaxed) } else { THEIRS.load(Ordering::Relaxed) }), N))
}

/// Once, on the script thread: clear everything, then the commands that stick.
fn apply_once(h: [u64; 2], k: usize) {
    for id in [CLEAR_PED_MOVE_RATE_OVERRIDE, CLEAR_PED_MAX_MOVE_BLEND_RATIO, CLEAR_PED_DESIRED_LOCO_MOTION_TYPE, PED_CLEAR_LOCO_MOTION, CLEAR_PED_WALK_STYLE, RESET_PED_DRUNKNESS] {
        native(id, &h);
    }
    match k {
        DRUNK => {
            native(SET_PED_DRUNKNESS, &[h[0], h[1], 1, f(0.8)]);
        }
        _ => {
            if let Some(m) = loco_hash(k) {
                native(REQUEST_PED_VIA_MOTION_TYPE_ASSET, &[u64::from(m), h[0], h[1]]);
                native(SET_PED_DESIRED_LOCO_MOTION_TYPE, &[h[0], h[1], u64::from(m)]);
            } else if let Some(m) = preset_hash(k) {
                native(PED_EMOTIONAL_PRESET_LOCO_MOTION, &[h[0], h[1], u64::from(m), 0, 0, u64::MAX, 4]);
            }
        }
    }
}

/// Every frame, on the script thread: the pace overrides the game only honours per frame.
fn apply_frame(h: [u64; 2], k: usize) {
    match k {
        STROLL => {
            native(SET_PED_MAX_MOVE_BLEND_RATIO, &[h[0], h[1], f(1.0)]);
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], f(0.75)]);
        }
        BRISK => {
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], f(1.2)]);
        }
        HURRIED => {
            native(SET_PED_MOVE_RATE_OVERRIDE, &[h[0], h[1], f(1.45)]);
        }
        WALK_ONLY => {
            native(SET_PED_MAX_MOVE_BLEND_RATIO, &[h[0], h[1], f(1.0)]);
        }
        _ => {}
    }
}

fn exists(h: [u64; 2]) -> bool {
    native(DOES_ENTITY_EXIST, &h).is_some_and(|r| r[0] & 0xff != 0)
}

fn target(g: &Game) -> Option<u64> {
    if let Some(p) = crate::director::selected_ped() {
        return Some(p);
    }
    let me = crate::game::player_ped(g).ok()?;
    let at = crate::game::world_position(me)?;
    let d = |e: &u64| crate::game::world_position(*e).map_or(f32::MAX, |q| (q[0] - at[0]).hypot(q[1] - at[1]));
    crate::people::peds_near(g, me, at, 15.0).into_iter().filter(|e| d(e) < 15.0).min_by(|a, b| d(a).total_cmp(&d(b)))
}

/// Script thread: set mood k (0 = clear) on ped h.
fn face(h: [u64; 2], k: usize) {
    match k.checked_sub(1).and_then(|j| MOODS.get(j)) {
        Some(&m) => native(SET_PLAYER_FACIAL_MOOD, &[h[0], h[1], u64::from(m), MOOD_FLAG]),
        None => native(CLEAR_PLAYER_FACIAL_MOOD, &h),
    };
}

fn step_mood(fwd: bool) -> String {
    let n = MOODS.len() + 1;
    // frame() sets a mood on the player; going back to game clears it here. FACE changes under
    // FACE_ON, which frame() holds while it reads FACE and sets the mood, so a frame cannot put
    // the old mood back after this cleared it.
    let (k, on) = {
        let mut on = FACE_ON.lock().unwrap_or_else(|p| p.into_inner());
        let k = (FACE.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
        FACE.store(k, Ordering::Relaxed);
        (k, on.take())
    };
    if k == 0 {
        crate::scriptthread::call(move || {
            if let Some(h) = on.filter(|h| exists(*h)) {
                face(h, 0);
            }
        });
    }
    label(MOOD)
}

/// Chat `/walk <name>`: every walk style's name, index = the slider step.
pub(crate) fn walk_names() -> Vec<&'static str> {
    (0..N).map(name).collect()
}

/// Chat `/walk`: style k on you, as Right onto it would.
pub(crate) fn set_walk(g: &Game, k: usize) -> String {
    MINE.store((k % N + N - 1) % N, Ordering::Relaxed);
    step(g, YOU, true)
}

/// Chat `/mood <name>`: every facial mood's name (0 = game), index = the slider step.
pub(crate) fn mood_names() -> Vec<&'static str> {
    (0..=MOODS.len()).map(mood_name).collect()
}

/// Chat `/mood`: facial mood k on you, as Right onto it would.
pub(crate) fn set_mood(k: usize) -> String {
    let n = MOODS.len() + 1;
    FACE.store((k % n + n - 1) % n, Ordering::Relaxed);
    step_mood(true)
}

pub fn step(g: &Game, i: usize, fwd: bool) -> String {
    if i == MOOD {
        return step_mood(fwd);
    }
    let cell = if i == YOU { &MINE } else { &THEIRS };
    let k = (cell.load(Ordering::Relaxed) + if fwd { 1 } else { N - 1 }) % N;
    if i == YOU {
        cell.store(k, Ordering::Relaxed);
        crate::scriptthread::call(move || {
            if let Some(r) = native(PLAYER_PED_ID, &[]) {
                apply_once([r[0], r[1]], k);
            }
        });
        return label(i);
    }
    let Some(e) = target(g) else { return tr("no person selected or within 15 m").into() };
    cell.store(k, Ordering::Relaxed);
    // director6: a Director person keeps its own style (saved with the scene)
    if crate::director::selected_ped() == Some(e) {
        set_directed(g.base, e, k);
        crate::director::note_walk(e, k);
        return label(i);
    }
    let (base, old) = (g.base, OTHER.lock().unwrap().take());
    let h = crate::scriptthread::call(move || {
        let h = crate::scriptthread::handle_of(base, e);
        if let Some((o, _)) = old.filter(|o| o.0 != h && exists(o.0)) {
            apply_once(o, GAME);
        }
        apply_once(h, k);
        h
    });
    if let Some(h) = h.filter(|_| k != GAME) {
        *OTHER.lock().unwrap() = Some((h, k));
    }
    label(i)
}

/// Reset everything / unload: you and the selected person walk the game's way again. Runs the
/// natives at once when called on the script thread (no 5 s wait for a queued job).
pub fn reset() {
    FACE.store(0, Ordering::Relaxed);
    if let Some(h) = FACE_ON.lock().unwrap().take() {
        crate::scriptthread::run(move || {
            if exists(h) {
                face(h, 0);
            }
        });
    }
    let mine = MINE.swap(GAME, Ordering::Relaxed);
    THEIRS.store(GAME, Ordering::Relaxed);
    let other = OTHER.lock().unwrap().take();
    let directed = std::mem::take(&mut *DIRECTED.lock().unwrap());
    if mine == GAME && other.is_none() && directed.is_empty() {
        return;
    }
    crate::scriptthread::run(move || {
        if mine != GAME
            && let Some(r) = native(PLAYER_PED_ID, &[])
        {
            apply_once([r[0], r[1]], GAME);
        }
        if let Some((h, _)) = other.filter(|o| exists(o.0)) {
            apply_once(h, GAME);
        }
        for (_, h, _) in directed {
            if exists(h) {
                apply_once(h, GAME);
            }
        }
    });
}

/// Script-thread frame.
pub fn frame() {
    if FACE.load(Ordering::Relaxed) != 0
        && let Some(r) = native(PLAYER_PED_ID, &[])
    {
        let h = [r[0], r[1]];
        let mut on = FACE_ON.lock().unwrap_or_else(|p| p.into_inner());
        let mood = FACE.load(Ordering::Relaxed);
        if mood != 0 && *on != Some(h) {
            face(h, mood);
            *on = Some(h);
        }
    }
    let mine = MINE.load(Ordering::Relaxed);
    if mine != GAME
        && let Some(r) = native(PLAYER_PED_ID, &[])
    {
        apply_frame([r[0], r[1]], mine);
    }
    let other = *OTHER.lock().unwrap();
    if let Some((h, k)) = other {
        if exists(h) {
            apply_frame(h, k);
        } else {
            *OTHER.lock().unwrap() = None;
            THEIRS.store(GAME, Ordering::Relaxed);
        }
    }
    let directed = DIRECTED.lock().unwrap().clone();
    if directed.is_empty() {
        return;
    }
    let mut gone = Vec::new();
    for (e, h, k) in directed {
        if exists(h) {
            apply_frame(h, k);
        } else {
            gone.push(e);
        }
    }
    if !gone.is_empty() {
        DIRECTED.lock().unwrap().retain(|e| !gone.contains(&e.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_the_game_scripts() {
        assert_eq!(loco_hash(INJURED), Some(0xE04A_F11C));
        assert_eq!(loco_hash(12), Some(0x7A53_1C31));
        assert_eq!(loco_hash(7), Some(0x4F48_5502));
        assert_eq!(loco_hash(DAZED), Some(0x40F8_9D7F));
        assert_eq!(preset_hash(15), Some(0xAEFD_1EE5));
        assert_eq!(preset_hash(18), Some(0xAC96_F5CC));
        assert_eq!(loco_hash(22), Some(0x314A_826D));
        assert_eq!(loco_hash(23), Some(0xAF5E_53F3));
        assert_eq!(preset_hash(26), Some(0x8ABF_53AE));
        assert_eq!(preset_hash(37), Some(0xE1F7_C699));
        assert!((1..N).all(|k| name(k) != "game"));
    }

    #[test]
    fn chat_names_are_complete_and_unique() {
        // /walk and /mood pick by name: a repeated name would hide a style
        // English: another test may switch the menu language for a moment
        let (w, m) = crate::lang::english(|| (walk_names(), mood_names()));
        assert_eq!(w.len(), N);
        assert_eq!(m.len(), MOODS.len() + 1);
        for list in [&w, &m] {
            for (i, a) in list.iter().enumerate() {
                assert!(list[..i].iter().all(|b| !b.eq_ignore_ascii_case(a)), "{a} twice");
            }
        }
        // every style has exactly one way to be applied, and slider ends agree with the tables
        for k in 0..N {
            let ways = usize::from(loco_hash(k).is_some()) + usize::from(preset_hash(k).is_some()) + usize::from((STROLL..=DRUNK).contains(&k));
            assert_eq!(ways, usize::from(k != GAME), "style {k}");
        }
        // the same in every menu language (the chat matches the shown names)
        for l in crate::lang::LANGS {
            let shown = |k: &&'static str| -> &'static str { l.strings.binary_search_by_key(k, |e| e.0).map_or(*k, |i| l.strings[i].1) };
            for list in [&w, &m] {
                let t: Vec<&str> = list.iter().map(shown).collect();
                for (i, a) in t.iter().enumerate() {
                    assert!(t[..i].iter().all(|b| !b.eq_ignore_ascii_case(a)), "{}: {a} twice", l.code);
                }
            }
        }
        assert_eq!(slider(MOOD), Some((Some(FACE.load(Ordering::Relaxed)), MOODS.len() + 1)));
        assert_eq!(slider(YOU).map(|x| x.1), Some(N));
        assert!(IDS.iter().all(|&i| (BASE..END).contains(&i) && !help(i).is_empty()));
    }

    #[test]
    fn director6_keys_round_trip() {
        for k in 0..N {
            assert_eq!(parse_key(key(k)), Some(k), "{}", key(k));
            assert!(KEYS[..k].iter().all(|o| *o != key(k)), "duplicate key {}", key(k));
            assert!(!key(k).contains(char::is_whitespace));
        }
        assert_eq!(parse_key("Slow stroll"), Some(STROLL));
        assert_eq!(parse_key("LOW-STAMINA"), Some(21));
        assert_eq!(parse_key("tired"), Some(15));
        assert_eq!(parse_key("moonwalk"), None);
        assert_eq!(key(99), "game");
        // KEYS agree with the hash tables' names
        for (k, n) in LOCO {
            assert_eq!(key(k), n);
        }
        for (k, n) in PRESET {
            // director6 keys (15..=18) drop the default_ prefix; later presets keep the full name
            assert!(n == key(k) || n == format!("default_{}", key(k)), "{k}: {n}");
        }
    }
}
