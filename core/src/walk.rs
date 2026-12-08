// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Walk styles for you and a selected person (the Director's selection, else the nearest person
//! within 15 m). GTA VI has no movement-clip-set command in its native table, so a style is the
//! game's own pace controls (move rate, walk-only), its drunk command, or (gaps4) one of the game's
//! loco motion types: the hashes the story scripts pass to _SET_PED_DESIRED_LOCO_MOTION_TYPE
//! (scared, drugged, injured, anxious, nervous, sad, dazed, slow, relaxed, low_stamina, angry;
//! all named in names-text.tsv and checked as joaat). Also (gaps4) Facial mood for you: the mood
//! hashes the scripts pass to _SET_PLAYER_FACIAL_MOOD. Experimental.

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
const SET_PLAYER_FACIAL_MOOD: u64 = 0x5979_1CA1_1BEA_E9E6;
const CLEAR_PLAYER_FACIAL_MOOD: u64 = 0xCFD4_D778_F92C_407C;

pub const BASE: usize = 4040;
pub const YOU: usize = BASE;
pub const THEM: usize = BASE + 1;
/// Facial mood (you), gaps4.
pub const MOOD: usize = BASE + 2;
pub const END: usize = BASE + 3;
pub const IDS: [usize; 3] = [YOU, THEM, MOOD];

const GAME: usize = 0;
const STROLL: usize = 1;
const BRISK: usize = 2;
const HURRIED: usize = 3;
const WALK_ONLY: usize = 4;
const DRUNK: usize = 5;
/// Styles from LOCO start here.
const LOCO0: usize = 6;
/// Loco motion types: joaat of the game's names injured, scared, drugged, anxious, nervous, sad,
/// dazed, slow, relaxed, low_stamina, angry (labels in loco_name).
const LOCO: [u32; 11] = [0xE04A_F11C, 0x7A53_1C31, 0xA397_EF86, 0x0570_424A, 0x2A09_04B8, 0x2049_92D5, 0x40F8_9D7F, 0xC4EE_147F, 0xAFD5_3E15, 0x23D4_A430, 0x1081_EE65];
const N: usize = LOCO0 + LOCO.len();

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
        k if (LOCO0..N).contains(&k) => loco_name(k - LOCO0),
        _ => tr("game"),
    }
}

fn loco_name(j: usize) -> &'static str {
    match j {
        0 => tr("Injured"),
        1 => tr("Scared"),
        2 => tr("Drugged"),
        3 => tr("Anxious"),
        4 => tr("Nervous"),
        5 => tr("Sad"),
        6 => tr("Dazed"),
        7 => tr("Slow"),
        8 => tr("Relaxed"),
        9 => tr("Low stamina"),
        _ => tr("Angry"),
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
        tr("Left / Right: game, stroll, brisk, hurried, walk only, drunk, then the game's moods: injured, scared, drugged, anxious, sad... (experimental)")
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
    for id in [CLEAR_PED_MOVE_RATE_OVERRIDE, CLEAR_PED_MAX_MOVE_BLEND_RATIO, CLEAR_PED_DESIRED_LOCO_MOTION_TYPE, CLEAR_PED_WALK_STYLE, RESET_PED_DRUNKNESS] {
        native(id, &h);
    }
    match k {
        DRUNK => {
            native(SET_PED_DRUNKNESS, &[h[0], h[1], 1, f(0.8)]);
        }
        k if (LOCO0..N).contains(&k) => {
            native(SET_PED_DESIRED_LOCO_MOTION_TYPE, &[h[0], h[1], u64::from(LOCO[k - LOCO0])]);
        }
        _ => {}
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
    let k = (FACE.load(Ordering::Relaxed) + if fwd { 1 } else { n - 1 }) % n;
    FACE.store(k, Ordering::Relaxed);
    // frame() sets a mood on the player; going back to game clears it here
    let on = FACE_ON.lock().unwrap().take();
    if k == 0 {
        crate::scriptthread::call(move || {
            if let Some(h) = on.filter(|h| exists(*h)) {
                face(h, 0);
            }
        });
    }
    label(MOOD)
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
    if mine == GAME && other.is_none() {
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
    });
}

/// Script-thread frame.
pub fn frame() {
    let mood = FACE.load(Ordering::Relaxed);
    if mood != 0
        && let Some(r) = native(PLAYER_PED_ID, &[])
    {
        let h = [r[0], r[1]];
        let mut on = FACE_ON.lock().unwrap();
        if *on != Some(h) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_and_moods() {
        assert_eq!(N, 17);
        assert_eq!(slider(YOU), Some((Some(GAME), N)));
        assert_eq!(slider(MOOD), Some((Some(0), MOODS.len() + 1)));
        assert_eq!(name(LOCO0), tr("Injured"));
        assert_eq!(name(N - 1), tr("Angry"));
        assert_eq!(name(N), tr("game"));
        assert_eq!(mood_name(0), tr("game"));
        assert_eq!(mood_name(2), tr("Happy"));
        assert_eq!(mood_name(MOODS.len() + 1), tr("game"));
        // the game's names hash to the constants used
        let joaat = |s: &str| {
            let mut h: u32 = 0;
            for c in s.to_ascii_lowercase().bytes() {
                h = h.wrapping_add(u32::from(c));
                h = h.wrapping_add(h << 10);
                h ^= h >> 6;
            }
            h = h.wrapping_add(h << 3);
            h ^= h >> 11;
            h.wrapping_add(h << 15)
        };
        let loco = ["injured", "scared", "drugged", "anxious", "nervous", "sad", "dazed", "slow", "relaxed", "low_stamina", "angry"];
        assert!(loco.len() == LOCO.len() && loco.iter().zip(LOCO).all(|(n, l)| joaat(n) == l));
        let moods = ["moodnormal", "moodhappy", "moodangry", "moodagitated", "moodscared", "moodpanic", "MoodNervous", "MoodTired", "moodsleeping", "MoodConcentration", "MoodStalking", "moodexertionextreme", "MoodExcited", "MoodAngryInjured"];
        assert!(moods.len() == MOODS.len() && moods.iter().zip(MOODS).all(|(n, m)| joaat(n) == m));
        assert_eq!(mood_name(MOODS.len()), tr("Angry and hurt"));
    }
}
