// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static LOADED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<String> = Mutex::new(String::new());

pub(crate) fn current() -> String {
    let b = |f: &AtomicBool| u8::from(f.load(Ordering::Relaxed));
    format!(
        "toggles={:x}\npeople={}\ntraffic={}\ngod={}\nammo={}\nstamina={}\nnever_wanted={}\nmenu_corner={}\nguards={}\nbody_physics={}\nbody_physics2={}\nkey_open={:x}\nkey_act={:x}\nvignette={}\ngraphics={}\nlang={}\nlang_chosen=1\nkey_fp={:x}\npad_fp_combo={:x}\npad_act_combo={:x}\n",
        crate::toggles::bits(),
        crate::toggles::LEVEL[0].load(Ordering::Relaxed),
        crate::toggles::LEVEL[1].load(Ordering::Relaxed),
        b(&crate::player::GOD),
        b(&crate::player::AMMO),
        b(&crate::player::STAMINA),
        b(&crate::wanted::NEVER),
        crate::menu::CORNER.load(Ordering::Relaxed),
        crate::people::GUARD_COUNT.load(Ordering::Relaxed),
        crate::jiggle::LEVEL[0].load(Ordering::Relaxed),
        crate::jiggle::LEVEL[1].load(Ordering::Relaxed),
        crate::menu::KEY_OPEN.load(Ordering::Relaxed),
        crate::menu::KEY_ACT.load(Ordering::Relaxed),
        crate::toggles::VIGNETTE.load(Ordering::Relaxed),
        (0..crate::toggles::GRAPHICS.len()).map(|k| crate::toggles::graphics_pct(k).to_string()).collect::<Vec<_>>().join(","),
        crate::lang::code(),
        crate::hotkey::KEY_FP.load(Ordering::Relaxed),
        crate::hotkey::PAD_FP.load(Ordering::Relaxed),
        crate::hotkey::PAD_ACT.load(Ordering::Relaxed),
    ) +&format!("weather={}\nfov={}\n", crate::toggles::weather_key(), crate::fov::percent())
        + &reputation()
        + &crate::positions::to_settings()
        + &crate::people::saved_to_settings()
        + &crate::values::to_settings()
        + &crate::shape::to_settings()
        + &crate::menu::page_to_settings()
        + &crate::menu::names_to_settings()
        + &crate::weapons::to_settings()
        + &crate::custom::to_settings()
        + &crate::vehicle::to_settings()
        + &crate::music::to_settings()
        + &crate::flycar::to_settings()
        + &crate::sky::to_settings()
        + &crate::swap::partner_to_settings()
        + &crate::bodyscale::to_settings()
        + &crate::height::to_settings()
        + &crate::combat::to_settings()
        + &crate::robbery::to_settings()
        + &crate::randevents::to_settings()
        + &crate::chat::to_settings()
        + &format!("nosave={}
", u8::from(crate::nosave::held()))
        + &crate::freeroam::to_settings()
        + &crate::trainerz::to_settings()
        + &crate::trainerq::to_settings()
        + &crate::trainerp::to_settings()
}

fn reputation() -> String {
    use crate::character::{BOND, ORIG, TEMPER};
    let orig = ORIG.lock().unwrap().map(|o| o.map_or("-".to_string(), |(v, c)| format!("{v},{c}")));
    format!(
        "bond={}
bond_orig={}
temper={},{}
temper_orig={};{}
",
        BOND.load(Ordering::Relaxed),
        crate::character::BOND_ORIG.lock().unwrap().map_or("-".to_string(), |v| v.to_string()),
        TEMPER[0].load(Ordering::Relaxed),
        TEMPER[1].load(Ordering::Relaxed),
        orig[0],
        orig[1]
    )
}

/// Worker tick: `save` at most once a second. Building the settings text formats and locks a
/// dozen modules' state; at the worker's 20 ticks a second that was most of a tick's allocations.
pub fn save_tick() {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 1000, Ordering::Relaxed);
    save();
}

/// settings.txt has been read (what is saved from now on is what was loaded plus changes).
pub fn loaded() -> bool {
    LOADED.load(Ordering::Relaxed)
}

pub fn save() {
    if !LOADED.load(Ordering::Relaxed) {
        return;
    }
    let now = current();
    let mut last = LAST.lock().unwrap();
    if *last != now && let Some(p) = crate::log::beside("settings.txt") {
        if std::fs::write(&p, &now).is_err() {
            crate::log!("settings: could not write {}", p.display());
        }
        *last = now;
    }
}

pub fn load(g: &Game) {
    let text = crate::log::beside("settings.txt").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    let on = |k: &str| get(k) == Some("1");
    let bits = get("toggles").and_then(|v| u64::from_str_radix(v, 16).ok()).unwrap_or(0);
    let old_bond = bits >> crate::toggles::BOND & 1 == 1;
    crate::toggles::set_bits(bits & !(1 << crate::toggles::BOND));
    crate::toggles::set_vignette(get("vignette").and_then(|v| v.parse().ok()).unwrap_or(usize::from(bits >> crate::toggles::VIGNETTE_BIT & 1 == 1)));
    for (k, p) in get("graphics").unwrap_or("").split(',').enumerate().take(crate::toggles::GRAPHICS.len()) {
        crate::toggles::set_graphics(k, p.trim().parse().unwrap_or(100));
    }
    if let Some(k) = get("guards").and_then(|v| v.parse::<usize>().ok()) {
        crate::people::GUARD_COUNT.store(k % crate::people::GUARD_SIZES.len(), Ordering::Relaxed);
    }
    {
        use crate::character::{BOND, ORIG, TEMPER};
        let n = |v: &str| v.parse::<usize>().ok().filter(|&k| k <= 4).unwrap_or(0);
        BOND.store(if old_bond { 4 } else { get("bond").map_or(0, n) }, Ordering::Relaxed);
        *crate::character::BOND_ORIG.lock().unwrap() = get("bond_orig").and_then(|v| v.parse().ok());
        for (c, v) in get("temper").unwrap_or("").split(',').take(2).enumerate() {
            TEMPER[c].store(n(v), Ordering::Relaxed);
        }
        for (c, v) in get("temper_orig").unwrap_or("").split(';').take(2).enumerate() {
            ORIG.lock().unwrap()[c] = v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        }
    }
    for (k, key) in ["people", "traffic"].iter().enumerate() {
        crate::toggles::set_level(k, get(key).and_then(|v| v.parse().ok()).unwrap_or(0));
    }
    crate::toggles::weather_from_key(get("weather").unwrap_or(""));
    crate::fov::set(g.base, crate::fov::pick_of(get("fov").and_then(|v| v.parse().ok()).unwrap_or(100)));
    crate::values::from_settings(g, &text);
    if get("value.fly").is_none()
        && let Some(k) = get("fly_speed").and_then(|v| v.parse::<usize>().ok())
    {
        crate::toggles::FLY_MPS.put([4.0, 12.0, 35.0, 90.0][k % 4]);
    }
    crate::menu::page_from_settings(get("menu_page"));
    crate::menu::names_from_settings(&text);
    crate::weapons::from_settings(&text);
    crate::custom::from_settings(&text);
    crate::vehicle::from_settings(&text);
    crate::music::from_settings(&text);
    crate::flycar::from_settings(&text);
    crate::sky::from_settings(&text);
    crate::shape::from_settings(g, &text);
    for (p, key) in ["body_physics", "body_physics2"].into_iter().enumerate().filter(|_| get("value.jiggle_chest").is_none()) {
        crate::jiggle::set(g, p, get(key).and_then(|v| v.parse::<usize>().ok()).filter(|&k| k < crate::jiggle::NAMES.len()).unwrap_or(2));
    }
    crate::positions::from_settings(&|k| get(k).map(str::to_string));
    crate::people::saved_from_settings(&|k| get(k).map(str::to_string));
    crate::swap::partner_from_settings(get("partner"));
    crate::bodyscale::from_settings(g, &|k| get(k).map(str::to_string));
    crate::height::from_settings(&|k| get(k).map(str::to_string));
    crate::combat::from_settings(get("combat"));
    crate::robbery::from_settings(&|k| get(k).map(str::to_string));
    crate::randevents::from_settings(get("events"));
    crate::chat::from_settings(get("chat_key"));
    // Block game saves: on unless settings.txt says nosave=0 (testing must never write the user's save slots).
    crate::nosave::set_hold(get("nosave") != Some("0"));
    crate::freeroam::from_settings(g, get("freeroam"));
    crate::trainerz::from_settings(&|k| get(k).map(str::to_string));
    crate::trainerq::from_settings(&|k| get(k).map(str::to_string));
    crate::trainerp::from_settings(&|k| get(k).map(str::to_string));
    let fkey = |k: &str| get(k).and_then(|v| u16::from_str_radix(v, 16).ok()).filter(|v| (0x70..=0x7b).contains(v));
    if let (Some(o), Some(a)) = (fkey("key_open"), fkey("key_act"))
        && o != a
    {
        crate::menu::KEY_OPEN.store(o, Ordering::Relaxed);
        crate::menu::KEY_ACT.store(a, Ordering::Relaxed);
    }
    let saved = get("lang").filter(|c| get("lang_chosen") == Some("1") || !c.eq_ignore_ascii_case("en"));
    let detected = saved.is_none();
    crate::lang::set_code(saved.unwrap_or_else(|| crate::lang::detect()));
    if let Some(k) = get("key_fp").and_then(|v| u16::from_str_radix(v, 16).ok()).filter(|&v| v < 0xff) {
        crate::hotkey::KEY_FP.store(k, Ordering::Relaxed);
    }
    if let Some(p) = get("pad_act_combo").and_then(|v| u32::from_str_radix(v, 16).ok()).filter(|p| crate::hotkey::PAD_CHOICES.iter().any(|c| c.0 == *p)) {
        crate::hotkey::PAD_ACT.store(p, Ordering::Relaxed);
    }
    if let Some(p) = get("pad_fp_combo").and_then(|v| u32::from_str_radix(v, 16).ok()).filter(|p| crate::hotkey::PAD_CHOICES.iter().any(|c| c.0 == *p)) {
        crate::hotkey::PAD_FP.store(p, Ordering::Relaxed);
    }
    crate::menu::CORNER.store(get("menu_corner").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) % 4, Ordering::Relaxed);
    if let Ok(ped) = crate::game::player_ped(g) {
        for (k, f, set) in [("god", &crate::player::GOD, crate::player::set_god as fn(&Game, u64, bool)), ("ammo", &crate::player::AMMO, crate::player::set_ammo), ("stamina", &crate::player::STAMINA, crate::player::set_stamina)] {
            if on(k) {
                f.store(true, Ordering::Relaxed);
                set(g, ped, true);
            }
        }
        if on("never_wanted") {
            crate::wanted::set_never(g, ped, true);
        }
    }
    *LAST.lock().unwrap() = if detected { String::new() } else { current() };
    LOADED.store(true, Ordering::Relaxed);
    crate::log!("settings: restored ({} toggles on)", crate::toggles::bits().count_ones());
}

pub fn reset_all(g: &Game) -> String {
    use crate::{car, character, esp, outfit, people, player, toggles, wanted};
    // Most reset paths (people::dismiss, camerafov, cheats, playerx, ...) queue script-thread
    // jobs with `call` and wait for them. On the script thread itself each would wait its full
    // timeout for a frame that cannot come while this one runs: refuse instead of stalling the
    // game for many seconds. Today Reset everything only runs on the worker.
    if crate::scriptthread::on_script_thread() {
        crate::log!("settings: Reset everything asked for on the script thread: refused");
        return "Reset everything must run from the menu (worker), not a script frame".into();
    }
    toggles::set_bits(0);
    crate::weapons::reset();
    crate::vehicle::reset(g);
    crate::sky::reset(g);
    crate::music::reset();
    crate::flycar::reset();
    for k in 0..2 {
        toggles::set_level(k, 0);
    }
    toggles::set_vignette(0);
    (0..toggles::GRAPHICS.len()).for_each(|k| toggles::set_graphics(k, 100));
    toggles::FLY_MPS.put(crate::values::BUILTIN[crate::values::FLY].default);
    if toggles::WEATHER.swap(0, Ordering::Relaxed) != 0 {
        toggles::set_weather(0);
    }
    if let Ok(ped) = crate::game::player_ped(g) {
        for (f, set) in [(&player::GOD, player::set_god as fn(&Game, u64, bool)), (&player::AMMO, player::set_ammo), (&player::STAMINA, player::set_stamina)] {
            if f.swap(false, Ordering::Relaxed) {
                set(g, ped, false);
            }
        }
        if wanted::NEVER.load(Ordering::Relaxed) {
            wanted::set_never(g, ped, false);
        }
    }
    character::pick_bond(0);
    character::pick_temper_for(0, 0);
    character::pick_temper_for(1, 0);
    if people::has_guards() {
        people::dismiss(g);
    }
    if outfit::guards_bare() {
        outfit::toggle_guards(g);
    }
    if outfit::active() {
        outfit::toggle(g);
    }
    if car::AUTOPILOT.load(Ordering::Relaxed) {
        car::autopilot(g);
    }
    if car::HAZARDS.load(Ordering::Relaxed) {
        car::hazards();
    }
    people::reset_picks();
    crate::jiggle::set(g, 0, 2);
    crate::jiggle::set(g, 1, 2);
    crate::body::reset();
    crate::shape::reset(g);
    crate::bodyscale::reset_all();
    crate::height::reset_all();
    crate::combat::reset_all();
    crate::worldx::reset_all();
    crate::director::reset(g);
    crate::actions::reset(g);
    crate::moves::stop_all(g);
    crate::handling::restore_all();
    crate::handling_lab::restore_all();
    crate::vehmods::restore_all();
    crate::weaponmods::reset();
    crate::robbery::set_keep(0);
    crate::robbery::reset_sched();
    crate::randevents::reset_auto();
    crate::log!("settings: reset: {}; {}", crate::robbery::stop_all(), crate::randevents::stop_all(None));
    esp::MODE.store(0, Ordering::Relaxed);
    esp::RANGE.put(crate::values::BUILTIN[crate::values::ESP_RANGE].default);
    save();
    crate::log!("settings: everything reset");
    tr("Everything reset to the game's defaults").into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reset_everything_refused_on_the_script_thread() {
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        crate::scriptthread::pretend_script_thread(true);
        let r = super::reset_all(&g);
        crate::scriptthread::pretend_script_thread(false);
        assert!(r.contains("must run from the menu"), "{r}");
    }
}
