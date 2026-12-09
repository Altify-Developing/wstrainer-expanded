// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::locate::Game;
use crate::scriptthread::{call, native};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

const SET_CLOCK_TIME: u64 = 0x04D2_1127_C5AD_3A60;
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const GET_CLOCK_MINUTES: u64 = 0x47DC_2440_B1E9_DDCE;
const GET_CLOCK_DAY_OF_MONTH: u64 = 0x3ABB_7F5A_20D0_2869;
const GET_CLOCK_MONTH: u64 = 0x8615_4E53_D2BB_1703;
const GET_CLOCK_YEAR: u64 = 0x73B5_B745_1EC9_235D;
const SET_CLOCK_DATE: u64 = 0xA9D6_BE1D_FD52_CF6D;
const GET_MS_PER_GAME_MINUTE: u64 = 0x9AFE_13AD_1B34_72ED;
const SET_MS_PER_GAME_MINUTE: u64 = 0xB725_3097_FB11_24C7;
const RESET_MS_PER_GAME_MINUTE: u64 = 0xD20E_6BAF_34F4_CF18;
const SET_RAIN: u64 = 0xD97C_F029_E6C2_03FA;
const SET_WIND_SPEED: u64 = 0x23FB_5660_2FF3_D27D;
const FORCE_LIGHTNING_FLASH: u64 = 0xAEF0_5F7F_C962_4A4D;
const RAIN_NONE: f32 = -0.01;
pub const GAME_HOUR_S: f32 = 300.0;

static CLOCK: AtomicU32 = AtomicU32::new(12 << 8);
static DATE: AtomicU32 = AtomicU32::new(0);
static WANT: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];
static OLD: Mutex<Option<(u32, u32, u32)>> = Mutex::new(None);
static HELD: [AtomicU32; 3] = [AtomicU32::new(0x7fc0_0000), AtomicU32::new(0x7fc0_0000), AtomicU32::new(0x7fc0_0000)];

fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}

fn held(k: usize) -> Option<f32> {
    Some(f32::from_bits(HELD[k].load(Ordering::Relaxed))).filter(|v| !v.is_nan())
}

fn hold(k: usize, v: Option<f32>) {
    HELD[k].store(v.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
}

pub fn refresh() {
    let r = call(|| {
        let v = |id| native(id, &[]).map(|r| r[0] as u32);
        Some((v(GET_CLOCK_HOURS)?, v(GET_CLOCK_MINUTES)?, v(GET_CLOCK_DAY_OF_MONTH)?, v(GET_CLOCK_MONTH)?, v(GET_CLOCK_YEAR)?, v(GET_MS_PER_GAME_MINUTE)?))
    })
    .flatten();
    let Some((h, m, d, mo, y, ms)) = r else { return };
    CLOCK.store((h % 24) << 8 | m % 60, Ordering::Relaxed);
    DATE.store(d << 24 | (mo + 1) << 16 | y.min(0xffff), Ordering::Relaxed);
    hold(0, (ms != 5000).then(|| ms as f32 * 60.0 / 1000.0));
}

fn game_date() -> Option<(u32, u32, u32)> {
    let d = DATE.load(Ordering::Relaxed);
    (d != 0).then_some((d >> 24, d >> 16 & 0xff, d & 0xffff))
}

pub fn get(k: usize) -> Option<f32> {
    let c = CLOCK.load(Ordering::Relaxed);
    match k {
        0 => Some((c >> 8) as f32),
        1 => Some((c & 0xff) as f32),
        2 => held(0),
        3..=5 => {
            let w = WANT[k - 3].load(Ordering::Relaxed);
            let g = game_date().map(|d| [d.0, d.1, d.2][k - 3]);
            (if w != 0 { Some(w) } else { g }).map(|v| v as f32)
        }
        6 => held(1),
        7 => held(2),
        _ => None,
    }
}

pub fn set(_: &Game, k: usize, v: Option<f32>) -> Result<(), String> {
    let done = |r: Option<Option<[u64; 4]>>| r.flatten().map(|_| ()).ok_or_else(|| tr("the game is not ready").to_string());
    match k {
        0 | 1 => {
            let c = CLOCK.load(Ordering::Relaxed);
            let (mut h, mut m) = (c >> 8, c & 0xff);
            let x = v.unwrap_or(if k == 0 { 12.0 } else { 0.0 }) as u32;
            if k == 0 { h = x.min(23) } else { m = x.min(59) }
            done(call(move || native(SET_CLOCK_TIME, &[u64::from(h), u64::from(m), 0, 0])))?;
            CLOCK.store(h << 8 | m, Ordering::Relaxed);
        }
        2 => {
            let ms = v.map(|s| (s * 1000.0 / 60.0).round().max(1.0) as u64);
            done(call(move || match ms {
                Some(ms) => native(SET_MS_PER_GAME_MINUTE, &[ms]),
                None => native(RESET_MS_PER_GAME_MINUTE, &[]),
            }))?;
            hold(0, v);
        }
        3..=5 => WANT[k - 3].store(v.map_or(0, |v| v as u32), Ordering::Relaxed),
        6 => {
            let l = v.unwrap_or(RAIN_NONE);
            done(call(move || native(SET_RAIN, &[f(l)])))?;
            hold(1, v);
        }
        7 => {
            let s = v.unwrap_or(-1.0);
            done(call(move || native(SET_WIND_SPEED, &[f(s)])))?;
            hold(2, v);
        }
        _ => {}
    }
    Ok(())
}

fn days_in(month: u32, year: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

fn wanted() -> Result<(u32, u32, u32), &'static str> {
    let g = game_date().ok_or_else(|| tr("the game's date is not read yet: open the page again"))?;
    let pick = |k: usize, d: u32| match WANT[k].load(Ordering::Relaxed) {
        0 => d,
        v => v,
    };
    let (d, m, y) = (pick(0, g.0), pick(1, g.1), pick(2, g.2));
    if !(1970..=2499).contains(&y) {
        return Err(tr("the game takes the years 1970 to 2499"));
    }
    if !(1..=12).contains(&m) {
        return Err(tr("the month is 1 to 12"));
    }
    if !(1..=days_in(m, y)).contains(&d) {
        return Err(tr("that month has no such day"));
    }
    Ok((d, m, y))
}

fn put_date(d: (u32, u32, u32)) -> bool {
    call(move || native(SET_CLOCK_DATE, &[u64::from(d.0), u64::from(d.1 - 1), u64::from(d.2)])).flatten().is_some()
}

fn show(d: (u32, u32, u32)) -> String {
    format!("{}.{}.{}", d.0, d.1, d.2)
}

pub fn set_date() -> String {
    refresh();
    let to = match wanted() {
        Ok(d) => d,
        Err(why) => return format!("{}: {why}", tr("Date not set")),
    };
    let Some(was) = game_date() else { return tr("the game is not ready").into() };
    if !put_date(to) {
        return tr("the game is not ready").into();
    }
    OLD.lock().unwrap().get_or_insert(was);
    for w in &WANT {
        w.store(0, Ordering::Relaxed);
    }
    refresh();
    crate::log!("sky: date {} (was {})", show(to), show(was));
    tr("Date set to {to} (was {was})").replacen("{to}", &show(to), 1).replacen("{was}", &show(was), 1)
}

pub fn old_date() -> String {
    let Some(old) = *OLD.lock().unwrap() else { return tr("No old date kept: the date was not changed here").into() };
    if !put_date(old) {
        return tr("the game is not ready").into();
    }
    *OLD.lock().unwrap() = None;
    refresh();
    crate::log!("sky: date back to {}", show(old));
    tr("Date back to {d}").replacen("{d}", &show(old), 1)
}

pub fn date_label(old: bool) -> String {
    if old {
        let kept = *OLD.lock().unwrap();
        kept.map_or_else(|| tr("Put the old date back").to_string(), |d| format!("{}: {}", tr("Put the old date back"), show(d)))
    } else {
        game_date().map_or_else(|| tr("Set the date").to_string(), |d| format!("{}: {}", tr("Set the date"), show(d)))
    }
}

pub fn lightning() -> String {
    match call(|| native(FORCE_LIGHTNING_FLASH, &[])).flatten() {
        Some(_) => tr("Lightning").into(),
        None => tr("the game is not ready").into(),
    }
}

pub fn reset(g: &Game) {
    for k in [2, 6, 7] {
        if get(k).is_some() {
            let _ = set(g, k, None);
        }
    }
}

pub fn to_settings() -> String {
    OLD.lock().unwrap().map_or(String::new(), |d| format!("date_old={}\n", show(d)))
}

pub fn from_settings(text: &str) {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    *OLD.lock().unwrap() = get("date_old").and_then(|t| {
        let mut p = t.split('.').map(|x| x.parse::<u32>().ok());
        let d = (p.next()??, p.next()??, p.next()??);
        (days_in(d.1, d.2) >= d.0 && d.0 > 0).then_some(d)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(days_in(2, 2024), 29);
        assert_eq!(days_in(2, 2100), 28);
        assert_eq!(days_in(13, 2024), 0);
        from_settings("x=1\ndate_old=31.12.2026\n");
        assert_eq!(*OLD.lock().unwrap(), Some((31, 12, 2026)));
        assert_eq!(to_settings(), "date_old=31.12.2026\n");
        from_settings("date_old=31.2.2026\n");
        assert_eq!(*OLD.lock().unwrap(), None);
        DATE.store(20 << 24 | 8 << 16 | 2019, Ordering::Relaxed);
        WANT[1].store(2, Ordering::Relaxed);
        WANT[0].store(30, Ordering::Relaxed);
        assert_eq!(wanted(), Err(tr("that month has no such day")));
        WANT[0].store(29, Ordering::Relaxed);
        assert_eq!(wanted(), Err(tr("that month has no such day")));
        WANT[2].store(2020, Ordering::Relaxed);
        assert_eq!(wanted(), Ok((29, 2, 2020)));
        assert_eq!(get(4), Some(2.0));
        for w in &WANT {
            w.store(0, Ordering::Relaxed);
        }
        assert_eq!(get(3), Some(20.0));
    }
}
