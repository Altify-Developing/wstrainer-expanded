// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! HUD: a small coordinates and / or FPS box drawn by the menu's overlay window (top left) while
//! the menu is closed. FPS comes from the game's own frame counter, sampled 4 times a second.
//! The row is a slider (gaps3): off, both, coordinates only, FPS only.

use crate::lang::tr;
use crate::locate::Game;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

const GET_FRAME_COUNT: u64 = 0x030E_FF3E_8820_56A7;

pub const BASE: usize = 4020;
pub const COORDS: usize = BASE;
pub const END: usize = BASE + 1;
pub const IDS: [usize; 1] = [COORDS];

/// What the box shows: index into MODES (0 = off).
static MODE: AtomicUsize = AtomicUsize::new(0);
/// (coordinates line, FPS line) per mode.
const MODES: [(bool, bool); 4] = [(false, false), (true, true), (true, false), (false, true)];

struct Sample {
    at: Option<std::time::Instant>,
    frames: Option<u64>,
    fps: f32,
    pos: Option<[f32; 3]>,
}

static LAST: Mutex<Sample> = Mutex::new(Sample { at: None, frames: None, fps: f32::NAN, pos: None });

fn mode() -> usize {
    MODE.load(Ordering::Relaxed) % MODES.len()
}

pub fn on() -> bool {
    mode() != 0
}

fn mode_name(k: usize) -> &'static str {
    match k {
        1 => tr("coordinates and FPS"),
        2 => tr("coordinates only"),
        3 => tr("FPS only"),
        _ => crate::worldx::on_off(false),
    }
}

pub fn label(_i: usize) -> String {
    format!("{}: {}", tr("Coordinates & FPS"), mode_name(mode()))
}

pub fn help(_i: usize) -> &'static str {
    tr("Left / Right: off, coordinates and FPS, coordinates only or FPS only (top left; hidden while the menu or speedometer shows)")
}

pub fn slider(i: usize) -> Option<(Option<usize>, usize)> {
    (i == COORDS).then(|| (Some(mode()), MODES.len()))
}

/// Enter / Right steps forward, Left back.
pub fn activate(i: usize, fwd: bool) -> String {
    let n = MODES.len();
    MODE.store((mode() + if fwd { 1 } else { n - 1 }) % n, Ordering::Relaxed);
    *LAST.lock().unwrap() = Sample { at: None, frames: None, fps: f32::NAN, pos: None };
    label(i)
}

pub fn off() {
    MODE.store(0, Ordering::Relaxed);
}

/// Worker tick: sample position and the frame counter.
pub fn tick(g: &Game) {
    if !on() {
        return;
    }
    let now = std::time::Instant::now();
    if LAST.lock().unwrap().at.is_some_and(|t| now - t < std::time::Duration::from_millis(250)) {
        return;
    }
    let (want_pos, want_fps) = MODES[mode()];
    let pos = if want_pos { crate::game::player_ped(g).ok().and_then(crate::game::world_position) } else { None };
    let frames = if want_fps { crate::scriptthread::call_for(crate::scriptthread::POLL, || crate::scriptthread::native(GET_FRAME_COUNT, &[])).flatten().map(|r| r[0] & 0xffff_ffff) } else { None };
    let mut s = LAST.lock().unwrap();
    let dt = s.at.map_or(0.0, |t| (now - t).as_secs_f32());
    s.fps = next_fps(s.frames, frames, dt, s.fps);
    s.frames = frames;
    s.at = Some(now);
    s.pos = pos;
}

/// FPS from two frame counter samples `dt` seconds apart; `old` when either sample is missing.
/// A sample the script thread did not answer is not a count of 0: the next good one starts over
/// instead of dividing the whole counter since the game started by a quarter second.
fn next_fps(before: Option<u64>, now: Option<u64>, dt: f32, old: f32) -> f32 {
    match (before, now) {
        (Some(a), Some(b)) if dt > 0.0 && b >= a => (b - a) as f32 / dt,
        _ => old,
    }
}

fn text() -> Vec<String> {
    let s = LAST.lock().unwrap();
    lines(mode(), s.pos, s.fps)
}

/// The box's lines for a mode: coordinates, then FPS with the frame time.
fn lines(mode: usize, pos: Option<[f32; 3]>, fps: f32) -> Vec<String> {
    let (want_pos, want_fps) = MODES[mode % MODES.len()];
    let mut v = Vec::new();
    if want_pos {
        v.push(pos.map_or_else(|| "x -  y -  z -".to_string(), |p| format!("x {:.1}  y {:.1}  z {:.1}", p[0], p[1], p[2])));
    }
    if want_fps {
        v.push(if fps.is_finite() && fps > 0.0 { format!("{:.0} FPS  {:.1} ms", fps, 1000.0 / fps) } else { "- FPS".into() });
    }
    v
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The box as premultiplied BGRA pixels: (width, height, pixels).
/// The overlay asks every 50 ms; the text changes far less often: the last picture is kept and
/// returned while the text and the height are the same.
pub fn render(client_h: i32) -> Option<(i32, i32, Vec<u32>)> {
    static FRAME: std::sync::Mutex<Option<(String, (i32, i32, Vec<u32>))>> = std::sync::Mutex::new(None);
    let key = render_key(client_h)?;
    if let Some((k, f)) = FRAME.lock().unwrap().as_ref()
        && *k == key
    {
        return Some(f.clone());
    }
    let out = paint(client_h);
    *FRAME.lock().unwrap() = out.clone().map(|f| (key, f));
    out
}

fn render_key(client_h: i32) -> Option<String> {
    if !on() {
        return None;
    }
    let lines = text();
    (!lines.is_empty()).then(|| format!("{lines:?}{client_h}"))
}

fn paint(client_h: i32) -> Option<(i32, i32, Vec<u32>)> {
    if !on() {
        return None;
    }
    let lines = text();
    if lines.is_empty() {
        return None;
    }
    let k = (client_h as f32 / 1080.0).clamp(0.7, 2.5);
    let (w, line_h, pad) = ((300.0 * k) as i32, (24.0 * k) as i32, (8.0 * k) as i32);
    let h = pad * 2 + line_h * lines.len() as i32;
    let mut cover = vec![0u32; (w * h) as usize];
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            return None;
        }
        let old = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ff_ffff);
        let font = CreateFontW(-((17.0 * k) as i32), 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY as u32, 0, wide("Consolas").as_ptr());
        let old_font = SelectObject(dc, font);
        for (n, l) in lines.iter().enumerate() {
            let t = wide(l);
            let mut r = RECT { left: pad, top: pad + line_h * n as i32, right: w - pad, bottom: pad + line_h * (n as i32 + 1) };
            DrawTextW(dc, t.as_ptr(), (t.len() - 1) as i32, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        }
        GdiFlush();
        let n = cover.len();
        cover.copy_from_slice(std::slice::from_raw_parts(bits as *const u32, n));
        // deselect the font before deleting it: DeleteObject fails on an object still selected
        // into a DC, which leaked one GDI font per overlay frame (GDI handle exhaustion in minutes)
        SelectObject(dc, old_font);
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    let px = cover
        .iter()
        .map(|&c| {
            let t = (c >> 8 & 0xff) as f32 / 255.0;
            let a = 0.55 + 0.45 * t;
            let v = (255.0 * t) as u32;
            let a8 = (a * 255.0) as u32;
            a8 << 24 | v << 16 | v << 8 | v
        })
        .collect();
    Some((w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_lines() {
        assert!(!on());
        assert_eq!(slider(COORDS), Some((Some(0), MODES.len())));
        assert_eq!(slider(COORDS + 1), None);
        activate(COORDS, false);
        assert_eq!(mode(), 3, "Left from off goes to FPS only");
        activate(COORDS, true);
        assert_eq!(mode(), 0);
        activate(COORDS, true);
        assert!(on() && !label(COORDS).is_empty() && !help(COORDS).is_empty());
        off();
        assert!(!on());
        let p = Some([1.0, -2.0, 3.0]);
        assert_eq!(lines(0, p, 60.0), Vec::<String>::new());
        assert_eq!(lines(1, p, 50.0), vec!["x 1.0  y -2.0  z 3.0".to_string(), "50 FPS  20.0 ms".to_string()]);
        assert_eq!(lines(2, None, 50.0), vec!["x -  y -  z -".to_string()]);
        assert_eq!(lines(3, p, f32::NAN), vec!["- FPS".to_string()]);
    }

    #[test]
    fn a_missed_frame_count_is_not_zero() {
        assert_eq!(next_fps(Some(1000), Some(1015), 0.25, f32::NAN), 60.0);
        // turned on while the game is paused: the first sample has no count, the next one has the
        // whole counter since start; that is no FPS yet, not millions
        assert!(next_fps(None, Some(9_000_000), 0.25, f32::NAN).is_nan());
        assert_eq!(next_fps(Some(1000), None, 0.25, 60.0), 60.0, "a miss keeps the last value");
        assert_eq!(next_fps(Some(1000), Some(900), 0.25, 60.0), 60.0, "counter went back (reload)");
        assert_eq!(next_fps(Some(1000), Some(1010), 0.0, 60.0), 60.0, "no time passed");
    }
}
