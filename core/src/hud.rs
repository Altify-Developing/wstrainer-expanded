// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! HUD: a small coordinates and FPS box drawn by the menu's overlay window (top left) while the
//! menu is closed. FPS comes from the game's own frame counter, sampled 4 times a second.

use crate::lang::tr;
use crate::locate::Game;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

const GET_FRAME_COUNT: u64 = 0x030E_FF3E_8820_56A7;

pub const BASE: usize = 4020;
pub const COORDS: usize = BASE;
pub const END: usize = BASE + 1;
pub const IDS: [usize; 1] = [COORDS];

static ON: AtomicBool = AtomicBool::new(false);

struct Sample {
    at: Option<std::time::Instant>,
    frames: u64,
    fps: f32,
    pos: Option<[f32; 3]>,
}

static LAST: Mutex<Sample> = Mutex::new(Sample { at: None, frames: 0, fps: f32::NAN, pos: None });

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn label(_i: usize) -> String {
    format!("{}: {}", tr("Coordinates & FPS"), crate::worldx::on_off(on()))
}

pub fn help(_i: usize) -> &'static str {
    tr("A small box at the top left with where you stand (x, y, z) and frames per second; hidden while the menu or speedometer shows")
}

pub fn activate(i: usize) -> String {
    ON.fetch_xor(true, Ordering::Relaxed);
    *LAST.lock().unwrap() = Sample { at: None, frames: 0, fps: f32::NAN, pos: None };
    label(i)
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
    let pos = crate::game::player_ped(g).ok().and_then(crate::game::world_position);
    let frames = crate::scriptthread::cmd(GET_FRAME_COUNT, &[]).map(|r| r[0] & 0xffff_ffff);
    let mut s = LAST.lock().unwrap();
    if let (Some(n), Some(t)) = (frames, s.at) {
        let dt = (now - t).as_secs_f32();
        if dt > 0.0 && n >= s.frames {
            s.fps = (n - s.frames) as f32 / dt;
        }
    }
    s.frames = frames.unwrap_or(s.frames);
    s.at = Some(now);
    s.pos = pos;
}

fn text() -> Vec<String> {
    let s = LAST.lock().unwrap();
    let pos = s.pos.map_or_else(|| "x -  y -  z -".to_string(), |p| format!("x {:.1}  y {:.1}  z {:.1}", p[0], p[1], p[2]));
    let fps = if s.fps.is_finite() { format!("{:.0} FPS", s.fps) } else { "- FPS".into() };
    vec![pos, fps]
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The box as premultiplied BGRA pixels: (width, height, pixels).
pub fn render(client_h: i32) -> Option<(i32, i32, Vec<u32>)> {
    if !on() {
        return None;
    }
    let lines = text();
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
