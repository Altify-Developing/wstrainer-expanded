// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::lang::tr;
use crate::values::F32;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

#[link(name = "winmm")]
unsafe extern "system" {
    fn mciSendStringW(command: *const u16, ret: *mut u16, len: u32, callback: *mut core::ffi::c_void) -> u32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: *mut core::ffi::c_void) -> i32;
    fn GetClipboardData(format: u32) -> *mut core::ffi::c_void;
    fn CloseClipboard() -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalLock(h: *mut core::ffi::c_void) -> *mut u16;
    fn GlobalUnlock(h: *mut core::ffi::c_void) -> i32;
}

const PLAYER_RADIO_STATION_NAME: u64 = 0x0329_D4DB_2FC4_C2D5;
const IS_CUTSCENE_PLAYING: u64 = 0x5729_0336_25ED_A6F2;
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE;
const ALIAS: &str = "worldsmith_music";
const TYPES: [&str; 10] = ["mp3", "wav", "wma", "mp2", "mpa", "aif", "aiff", "aifc", "au", "snd"];
const DEPTH: usize = 8;
const MOST: usize = 5000;

pub static ON: AtomicBool = AtomicBool::new(false);
pub static MODE: AtomicUsize = AtomicUsize::new(0);
pub static SHUFFLE: AtomicBool = AtomicBool::new(true);
pub static ON_FOOT: AtomicBool = AtomicBool::new(false);
pub static VOLUME: F32 = F32::new(100.0);

#[derive(Default)]
struct State {
    folder: Option<PathBuf>,
    tracks: Vec<PathBuf>,
    order: Vec<usize>,
    pos: usize,
    scanned: bool,
    open: bool,
    playing: bool,
}

static S: Mutex<Option<State>> = Mutex::new(None);
static NEXT_CHECK: AtomicU64 = AtomicU64::new(0);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(S.lock().unwrap().get_or_insert_with(State::default))
}

fn mci(cmd: &str) -> Result<String, u32> {
    let w: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
    let mut buf = [0u16; 128];
    let e = unsafe { mciSendStringW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32, std::ptr::null_mut()) };
    if e != 0 {
        return Err(e);
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(String::from_utf16_lossy(&buf[..n]))
}

fn default_folder() -> Option<PathBuf> {
    crate::log::beside("music")
}

fn folder(s: &State) -> Option<PathBuf> {
    s.folder.clone().or_else(default_folder)
}

fn scan_dir(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < DEPTH {
                    todo.push((p, depth + 1));
                }
            } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| TYPES.contains(&x.to_ascii_lowercase().as_str())) && out.len() < MOST {
                out.push(p);
            }
        }
    }
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

fn order(n: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    if SHUFFLE.load(Ordering::Relaxed) {
        for i in (1..n).rev() {
            v.swap(i, (crate::spawn::random() % (i as u64 + 1)) as usize);
        }
    }
    v
}

fn scan(s: &mut State) {
    let Some(dir) = folder(s) else { return };
    if s.folder.is_none() && !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("readme.txt"), "worldsmith My music: put music files here (mp3, wav, wma; subfolders too), then Rescan folder in the menu.\r\n");
    }
    s.tracks = scan_dir(&dir);
    s.order = order(s.tracks.len());
    s.pos = 0;
    s.scanned = true;
}

fn close(s: &mut State) {
    if s.open {
        let _ = mci(&format!("close {ALIAS}"));
    }
    s.open = false;
    s.playing = false;
}

fn play_here(s: &mut State) -> bool {
    close(s);
    for _ in 0..s.order.len() {
        let Some(p) = s.order.get(s.pos).and_then(|&i| s.tracks.get(i)).cloned() else { return false };
        let opened = mci(&format!("open \"{}\" type mpegvideo alias {ALIAS}", p.display())).is_ok();
        if opened && mci(&format!("play {ALIAS}")).is_ok() {
            s.open = true;
            s.playing = true;
            set_volume();
            return true;
        }
        crate::log!("music: could not play {}", p.display());
        if opened {
            let _ = mci(&format!("close {ALIAS}"));
        }
        s.pos = (s.pos + 1) % s.order.len().max(1);
    }
    false
}

fn set_volume() {
    let v = (VOLUME.get().clamp(0.0, 100.0) * 10.0) as u32;
    let _ = mci(&format!("setaudio {ALIAS} volume to {v}"));
}

fn now_name(s: &State) -> String {
    if !s.open {
        return "-".into();
    }
    s.order.get(s.pos).and_then(|&i| s.tracks.get(i)).and_then(|p| p.file_name()).map_or("-".into(), |n| n.to_string_lossy().into_owned())
}

fn wanted() -> bool {
    let over = MODE.load(Ordering::Relaxed) == 1;
    let foot = ON_FOOT.load(Ordering::Relaxed);
    crate::scriptthread::call_in(
        0,
        || true,
        std::time::Duration::from_millis(250),
        move || {
            use crate::scriptthread::{PLAYER_PED_ID, native};
            if native(IS_CUTSCENE_PLAYING, &[]).is_some_and(|r| r[0] & 0xff != 0) {
                return false;
            }
            let p = native(PLAYER_PED_ID, &[]).unwrap_or_default();
            let in_car = native(GET_VEHICLE_PED_IS_USING, &[p[0], p[1], 0]).is_some_and(|r| r[0] != 0);
            if !in_car {
                return foot;
            }
            over || native(PLAYER_RADIO_STATION_NAME, &[]).is_none_or(|r| r[0] as u32 == 0)
        },
    )
    .is_some_and(|r| r.0)
}

pub fn tick() {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now < NEXT_CHECK.load(Ordering::Relaxed) {
        return;
    }
    NEXT_CHECK.store(now + 1000, Ordering::Relaxed);
    let want = wanted();
    with(|s| {
        if !s.scanned {
            scan(s);
        }
        if s.tracks.is_empty() {
            return;
        }
        match (want, s.open, s.playing) {
            (true, false, _) => {
                play_here(s);
            }
            (true, true, false) => {
                s.playing = mci(&format!("resume {ALIAS}")).is_ok() || play_here(s);
            }
            (true, true, true) => {
                if mci(&format!("status {ALIAS} mode")).is_ok_and(|m| m == "stopped") {
                    s.pos = (s.pos + 1) % s.order.len();
                    play_here(s);
                }
            }
            (false, true, true) => {
                let _ = mci(&format!("pause {ALIAS}"));
                s.playing = false;
            }
            _ => {}
        }
    });
}

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

pub fn label(k: usize) -> String {
    match k {
        0 => format!("{}: {}", tr("My music"), onoff(ON.load(Ordering::Relaxed))),
        1 => format!("{}: {}", tr("Plays"), if MODE.load(Ordering::Relaxed) == 1 { tr("over stations") } else { tr("when the radio is off") }),
        2 => tr("Next track").into(),
        3 => tr("Previous track").into(),
        4 => format!("{}: {}", tr("Shuffle"), onoff(SHUFFLE.load(Ordering::Relaxed))),
        5 => format!("{}: {}", tr("Also on foot"), onoff(ON_FOOT.load(Ordering::Relaxed))),
        6 => format!("{} ({})", tr("Rescan folder"), tr("{n} tracks").replacen("{n}", &with(|s| s.tracks.len()).to_string(), 1)),
        7 => format!("{}: {}", tr("Folder"), with(|s| s.folder.as_ref().and_then(|f| f.file_name()).map_or_else(|| tr("default").to_string(), |n| n.to_string_lossy().into_owned()))),
        _ => format!("{}: {}", tr("Now playing"), with(|s| now_name(s))),
    }
}

pub fn run(k: usize) -> String {
    match k {
        0 => {
            let on = !ON.fetch_xor(true, Ordering::Relaxed);
            if !on {
                stop();
                return format!("{} {}", tr("My music:"), tr("off"));
            }
            NEXT_CHECK.store(0, Ordering::Relaxed);
            let n = with(|s| {
                scan(s);
                s.tracks.len()
            });
            if mci("sysinfo all quantity").is_err() {
                return tr("My music: this PC's player (Windows MCI) is not available").into();
            }
            if n == 0 { tr("My music: on, but the folder has no music files yet (see readme.txt there)").into() } else { tr("My music: on ({n} tracks)").replacen("{n}", &n.to_string(), 1) }
        }
        1 => {
            let m = (MODE.load(Ordering::Relaxed) + 1) % 2;
            MODE.store(m, Ordering::Relaxed);
            NEXT_CHECK.store(0, Ordering::Relaxed);
            label(1)
        }
        2 | 3 => {
            if !ON.load(Ordering::Relaxed) {
                return tr("My music is off").into();
            }
            with(|s| {
                if s.tracks.is_empty() {
                    return tr("My music: no tracks in the folder").into();
                }
                let n = s.order.len();
                s.pos = if k == 2 { (s.pos + 1) % n } else { (s.pos + n - 1) % n };
                play_here(s);
                format!("{} {}", tr("My music:"), now_name(s))
            })
        }
        4 => {
            let on = !SHUFFLE.fetch_xor(true, Ordering::Relaxed);
            with(|s| {
                let cur = s.order.get(s.pos).copied();
                s.order = order(s.tracks.len());
                s.pos = cur.and_then(|c| s.order.iter().position(|&i| i == c)).unwrap_or(0);
            });
            format!("{} {}", tr("Shuffle:"), if on { tr("on") } else { tr("off") })
        }
        5 => {
            let on = !ON_FOOT.fetch_xor(true, Ordering::Relaxed);
            NEXT_CHECK.store(0, Ordering::Relaxed);
            format!("{} {}", tr("Also on foot:"), if on { tr("on") } else { tr("off") })
        }
        6 => {
            let n = with(|s| {
                close(s);
                scan(s);
                s.tracks.len()
            });
            NEXT_CHECK.store(0, Ordering::Relaxed);
            tr("My music: {n} tracks").replacen("{n}", &n.to_string(), 1)
        }
        7 => {
            let picked = clipboard().map(|t| PathBuf::from(t.trim().trim_matches('"'))).filter(|p| p.is_dir());
            let mine = picked.is_some();
            let n = with(|s| {
                close(s);
                s.folder = picked;
                scan(s);
                s.tracks.len()
            });
            NEXT_CHECK.store(0, Ordering::Relaxed);
            if mine { tr("My music: your folder, {n} tracks") } else { tr("My music: default folder, {n} tracks") }.replacen("{n}", &n.to_string(), 1)
        }
        _ => with(|s| if s.open { format!("{} {}", tr("My music:"), now_name(s)) } else { tr("My music: nothing playing").into() }),
    }
}

fn clipboard() -> Option<String> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(13);
        let text = if h.is_null() {
            None
        } else {
            let p = GlobalLock(h);
            let t = (!p.is_null()).then(|| {
                let n = (0..32768).position(|i| *p.add(i) == 0).unwrap_or(0);
                String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
            });
            GlobalUnlock(h);
            t
        };
        CloseClipboard();
        text
    }
}

pub fn volume_changed() {
    if with(|s| s.open) {
        set_volume();
    }
}

pub fn stop() {
    if let Ok(mut g) = S.lock()
        && let Some(s) = g.as_mut()
    {
        close(s);
    }
}

pub fn reset() {
    ON.store(false, Ordering::Relaxed);
    stop();
}

pub fn to_settings() -> String {
    let b = |x: &AtomicBool| u8::from(x.load(Ordering::Relaxed));
    let folder = with(|s| s.folder.as_ref().map_or(String::new(), |f| f.display().to_string()));
    format!("music.on={}\nmusic.mode={}\nmusic.shuffle={}\nmusic.on_foot={}\nmusic.folder={folder}\n", b(&ON), MODE.load(Ordering::Relaxed), b(&SHUFFLE), b(&ON_FOOT))
}

pub fn from_settings(text: &str) {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    ON.store(get("music.on") == Some("1"), Ordering::Relaxed);
    MODE.store(usize::from(get("music.mode") == Some("1")), Ordering::Relaxed);
    SHUFFLE.store(get("music.shuffle") != Some("0"), Ordering::Relaxed);
    ON_FOOT.store(get("music.on_foot") == Some("1"), Ordering::Relaxed);
    let folder = get("music.folder").filter(|f| !f.is_empty()).map(PathBuf::from);
    with(|s| {
        s.folder = folder;
        s.scanned = false;
    });
}

#[cfg(test)]
pub fn english() -> Vec<&'static str> {
    vec![
        "My music", "Plays", "over stations", "when the radio is off", "Next track", "Previous track", "Shuffle", "Also on foot", "Rescan folder", "{n} tracks", "Folder", "default",
        "Now playing", "My music:", "My music: this PC's player (Windows MCI) is not available", "My music: on, but the folder has no music files yet (see readme.txt there)",
        "My music: on ({n} tracks)", "My music is off", "My music: no tracks in the folder", "Shuffle:", "Also on foot:", "My music: {n} tracks", "My music: your folder, {n} tracks",
        "My music: default folder, {n} tracks", "My music: nothing playing",
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn scan_and_order() {
        let d = std::env::temp_dir().join(format!("ws-music-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(d.join("sub"));
        for f in ["b.mp3", "a.WAV", "c.txt", "sub/d.wma"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let names: Vec<String> = super::scan_dir(&d).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.WAV", "b.mp3", "d.wma"]);
        super::SHUFFLE.store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(super::order(3), [0, 1, 2]);
        super::SHUFFLE.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut o = super::order(5);
        o.sort();
        assert_eq!(o, [0, 1, 2, 3, 4]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
