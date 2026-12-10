// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Reads the state of the game's settings screen: whether it is open, which page (tab) is shown,
//! which row has the focus and how many rows the page has. Reading only: nothing here writes to
//! the game. Every address is checked against the game's code first (the instruction that uses
//! it must be where it is expected, with the expected offset), so another build is refused
//! cleanly instead of read wrongly.
//!
//! What the code shows (build 1.0.2.1):
//! - the screen's OnEnter stores the screen object in a global (`SCREEN`) and its OnExit clears it;
//! - the tab list is built by AddPage calls; the Audio tab has page id `AUDIO_PAGE`;
//! - the rows of the shown page live in a list view at screen + `LIST`: the focused row (a flat
//!   index that counts the section headings too), the row count, the first visible row, the rows
//!   per screen, the page id it was filled for, and its sections (heading text hash, item count).

use crate::locate::Game;
use crate::mem::{ptr_ok, read, read_bytes};
use std::sync::Mutex;

/// The global holding the settings screen object while it is open, else 0.
const SCREEN: u64 = 0x078a_ef40;
/// The page id the tab builder gives the Audio tab.
pub const AUDIO_PAGE: u32 = 0xb866_13ff;

// Offsets in the settings screen object.
const TAB_INDEX: u64 = 0x1b6c;
const TAB_ITEMS: u64 = 0xef8;
const TAB_PAGE: u64 = 0x30;
const LIST: u64 = 0x1008;

// Offsets in the list view at screen + LIST.
const FIRST_VISIBLE: u64 = 0x118;
const FOCUS: u64 = 0x124;
const ROW_COUNT: u64 = 0x128;
const PER_SCREEN: u64 = 0x12c;
const SECTION_COUNT: u64 = 0x21c;
const SECTIONS: u64 = 0x220;
const ITEM_COUNT: u64 = 0x228;
const LIST_PAGE: u64 = 0x22c;

// A section of the list view: 0x20 bytes, item count at +4, heading text hash at +0x10.
const SECTION_SIZE: u64 = 0x20;
const SECTION_ITEMS: u64 = 0x4;
const SECTION_HEADING: u64 = 0x10;

/// The most sections and tabs believed; more means the memory is not what this expects.
const MOST_SECTIONS: u32 = 32;
const MOST_TABS: i32 = 16;

/// Code the addresses above are read from: (rva, bytes expected there, what it shows).
const SITES: &[(u64, &[u8], &str)] = &[
    // OnEnter: mov rcx, rsi; mov [rip+SCREEN], rsi; call (the tab builder)
    (0x023a_5512, &[0x48, 0x89, 0xf1, 0x48, 0x89, 0x35, 0x24, 0x9a, 0x50, 0x05, 0xe8], "screen global set on enter"),
    // OnExit: lea rcx, [rsi+0xed8]; mov [rip+SCREEN], rdi
    (0x023a_59f2, &[0x48, 0x8d, 0x8e, 0xd8, 0x0e, 0x00, 0x00, 0x48, 0x89, 0x3d, 0x40, 0x95, 0x50, 0x05], "screen global cleared on exit"),
    // OnExit: mov dword [rsi+TAB_INDEX], -1
    (0x023a_5a14, &[0xc7, 0x86, 0x6c, 0x1b, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff], "tab index reset on exit"),
    // tab builder: mov r8d, section "audio"; mov r9d, label "Audio"; mov [rsp+20], edi; mov dword [rdx], AUDIO_PAGE
    (
        0x023a_56b8,
        &[0x41, 0xb8, 0xe8, 0x6a, 0x0c, 0xb8, 0x41, 0xb9, 0x0d, 0xa5, 0x40, 0x4f, 0x89, 0x7c, 0x24, 0x20, 0xc7, 0x02, 0xff, 0x13, 0x66, 0xb8],
        "audio tab page id",
    ),
    // tab change: mov rax, [rsi+TAB_ITEMS]; mov r13, [rax+r12*8]
    (0x0239_d2f3, &[0x48, 0x8b, 0x86, 0xf8, 0x0e, 0x00, 0x00, 0x4e, 0x8b, 0x2c, 0xe0], "tab item array"),
    // tab change: mov r15d, [rsi+TAB_INDEX]; cmp r12, r15; jne; mov eax, [r13+TAB_PAGE]
    (0x0239_d307, &[0x44, 0x8b, 0xbe, 0x6c, 0x1b, 0x00, 0x00, 0x4d, 0x39, 0xfc, 0x75, 0x10, 0x41, 0x8b, 0x45, 0x30], "tab index and tab page id"),
    // tab change: lea rcx, [rsi+LIST]; mov [rdx], edi; call (fill the list for a page)
    (0x0239_d3d5, &[0x48, 0x8d, 0x8e, 0x08, 0x10, 0x00, 0x00, 0x89, 0x3a, 0xe8], "row list inside the screen"),
    // list fill: mov eax, [rbx]; mov [rsi+LIST_PAGE], eax
    (0x0239_d546, &[0x8b, 0x03, 0x89, 0x86, 0x2c, 0x02, 0x00, 0x00], "page id the list was filled for"),
    // list fill: mov r12d, [rcx+SECTION_COUNT] ... mov rdi, [rsi+SECTIONS]
    (0x0239_d483, &[0x44, 0x8b, 0xa1, 0x1c, 0x02, 0x00, 0x00], "section count"),
    (0x0239_d495, &[0x48, 0x8b, 0xbe, 0x20, 0x02, 0x00, 0x00], "section array"),
    // list refresh: mov r12d, [rcx+ROW_COUNT]
    (0x0239_b2a3, &[0x44, 0x8b, 0xa1, 0x28, 0x01, 0x00, 0x00], "row count"),
    // list refresh: cmp [rsi+FOCUS], edx; je; mov [rsi+FOCUS], edx
    (0x0239_b35d, &[0x39, 0x96, 0x24, 0x01, 0x00, 0x00, 0x74, 0x15, 0x89, 0x96, 0x24, 0x01, 0x00, 0x00], "focused row"),
    // list refresh: mov ecx, [rsi+FIRST_VISIBLE]
    (0x0239_b397, &[0x8b, 0x8e, 0x18, 0x01, 0x00, 0x00], "first visible row"),
    // list refresh: mov r8d, [rsi+PER_SCREEN]
    (0x0239_b3a9, &[0x44, 0x8b, 0x86, 0x2c, 0x01, 0x00, 0x00], "rows per screen"),
    // section lookup: cmp [rsi+SECTION_HEADING], edx
    (0x0239_e159, &[0x39, 0x56, 0x10], "section heading"),
    // section item count: mov ebx, [rcx+SECTION_ITEMS]
    (0x0239_c71b, &[0x8b, 0x59, 0x04], "section item count"),
];

/// The instructions that store SCREEN, as (rva of the instruction, its length): each is
/// `mov [rip+disp32], reg` and must point at SCREEN.
const SCREEN_STORES: &[(u64, u64)] = &[(0x023a_5515, 7), (0x023a_59f9, 7)];

/// The address a `mov [rip+disp32], reg` (REX.W 89 /r with ModRM mod 00 rm 101) at `at` of
/// length `len` stores to, from its bytes; None for any other instruction.
pub(crate) fn rip_store_target(at: u64, bytes: &[u8], len: u64) -> Option<u64> {
    if bytes.len() < 7 || len != 7 || bytes[0] != 0x48 || bytes[1] != 0x89 || bytes[2] & 0xc7 != 0x05 {
        return None;
    }
    let disp = i32::from_le_bytes(bytes[3..7].try_into().ok()?);
    Some((at + len).wrapping_add(disp as i64 as u64))
}

/// Checks every site against `read(rva, len)` (the image as the game has it). Err names the
/// first site that differs.
pub(crate) fn check_with(read: impl Fn(u64, usize) -> Option<Vec<u8>>) -> Result<(), String> {
    for (rva, want, what) in SITES {
        match read(*rva, want.len()) {
            Some(got) if got == *want => {}
            Some(got) => return Err(format!("{what}: code at {rva:#x} is {} where {} was expected", hex(&got), hex(want))),
            None => return Err(format!("{what}: code at {rva:#x} could not be read")),
        }
    }
    for (rva, len) in SCREEN_STORES {
        let got = read(*rva, *len as usize).ok_or_else(|| format!("code at {rva:#x} could not be read"))?;
        match rip_store_target(*rva, &got, *len) {
            Some(t) if t == SCREEN => {}
            t => return Err(format!("the store at {rva:#x} goes to {t:x?}, not the screen global {SCREEN:#x}")),
        }
    }
    Ok(())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The result of checking the code, per game base (checked once per base).
static CHECKED: Mutex<Option<(u64, Result<(), String>)>> = Mutex::new(None);

/// Ok when the game's code is the code these addresses were read from.
pub fn check(g: &Game) -> Result<(), String> {
    let mut c = CHECKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((base, r)) = c.as_ref() {
        if *base == g.base {
            return r.clone();
        }
    }
    let r = check_with(|rva, len| read_bytes(g.base + rva, len));
    if let Err(e) = &r {
        crate::log!("frontend: not reading the settings screen: {e}");
    }
    *c = Some((g.base, r.clone()));
    r
}

/// One section of the shown page: its heading text hash and how many rows it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: u32,
    pub items: u32,
}

/// The settings screen as read at one moment. The game changes it on its own thread, so a read
/// can mix two frames; it is for showing and logging, and is read again each time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// the settings screen object, 0 when the screen is not open
    pub screen: u64,
    /// index of the shown tab, -1 when none
    pub tab: i32,
    /// page id of the shown tab (from the tab item), 0 when unknown
    pub tab_page: u32,
    /// page id the row list was last filled for
    pub page: u32,
    /// focused row as a flat index that counts section headings, -1 when none
    pub focus: i32,
    /// rows in the list, section headings included
    pub rows: i32,
    /// rows without the headings
    pub items: i32,
    pub first_visible: i32,
    pub per_screen: i32,
    pub sections: Vec<Section>,
}

impl State {
    pub fn open(&self) -> bool {
        self.screen != 0
    }

    pub fn on_audio(&self) -> bool {
        self.open() && self.page == AUDIO_PAGE
    }

    /// The focus is on the page's last row.
    pub fn on_last_row(&self) -> bool {
        self.rows > 0 && self.focus == self.rows - 1
    }
}

/// Reads the state; None when the code check failed or the memory is not what it should be.
pub fn state(g: &Game) -> Option<State> {
    check(g).ok()?;
    read_state(g.base)
}

fn read_state(base: u64) -> Option<State> {
    let screen: u64 = read(base + SCREEN)?;
    if screen == 0 {
        return Some(State { tab: -1, focus: -1, ..State::default() });
    }
    if !ptr_ok(screen) {
        return None;
    }
    let list = screen + LIST;
    let tab: i32 = read(screen + TAB_INDEX)?;
    let tab_page = if (0..MOST_TABS).contains(&tab) {
        read::<u64>(screen + TAB_ITEMS)
            .filter(|&a| ptr_ok(a))
            .and_then(|a| read::<u64>(a + tab as u64 * 8))
            .filter(|&t| ptr_ok(t))
            .and_then(|t| read::<u32>(t + TAB_PAGE))
            .unwrap_or(0)
    } else {
        0
    };
    let count: u32 = read(list + SECTION_COUNT)?;
    let mut sections = Vec::new();
    if count > 0 && count <= MOST_SECTIONS {
        let at: u64 = read(list + SECTIONS)?;
        if ptr_ok(at) {
            for k in 0..u64::from(count) {
                let s = at + k * SECTION_SIZE;
                sections.push(Section { heading: read(s + SECTION_HEADING)?, items: read(s + SECTION_ITEMS)? });
            }
        }
    }
    Some(State {
        screen,
        tab,
        tab_page,
        page: read(list + LIST_PAGE)?,
        focus: read(list + FOCUS)?,
        rows: read(list + ROW_COUNT)?,
        items: read(list + ITEM_COUNT)?,
        first_visible: read(list + FIRST_VISIBLE)?,
        per_screen: read(list + PER_SCREEN)?,
        sections,
    })
}

/// A page id's tab, where the tab builder names it.
pub fn page_name(id: u32) -> &'static str {
    match id {
        0x1b24_3adf => "control scheme",
        0x8555_6c49 => "controller",
        0xbd09_c566 => "gameplay",
        0x8cb1_18f1 => "display",
        0xe1fa_e40b => "ui",
        0xb2a8_1841 => "camera",
        AUDIO_PAGE => "audio",
        0x5926_d505 => "account",
        _ => "?",
    }
}

/// One line for the log and the dev channel.
pub fn describe(s: &State) -> String {
    if !s.open() {
        return "settings screen closed".into();
    }
    let sections: Vec<String> = s.sections.iter().map(|x| format!("{:08x}:{}", x.heading, x.items)).collect();
    format!(
        "settings screen open at {:#x}: tab {} (page {:08x} {}), list page {:08x} {}, focus {} of {} rows ({} items), top {}, {} per screen, last row {}, sections [{}]",
        s.screen,
        s.tab,
        s.tab_page,
        page_name(s.tab_page),
        s.page,
        page_name(s.page),
        s.focus,
        s.rows,
        s.items,
        s.first_visible,
        s.per_screen,
        if s.on_last_row() { "yes" } else { "no" },
        sections.join(" ")
    )
}

/// devcmd: `frontend state` (the settings screen as read now), `frontend check` (the code check).
pub fn devcmd(g: &Game, w: &[&str]) -> String {
    match w {
        ["state"] | [] => match check(g) {
            Err(e) => format!("frontend: refused: {e}"),
            Ok(()) => match read_state(g.base) {
                Some(s) => format!("frontend: {}", describe(&s)),
                None => "frontend: the settings screen could not be read".into(),
            },
        },
        ["check"] => match check(g) {
            Ok(()) => format!("frontend: code check passed ({} sites)", SITES.len() + SCREEN_STORES.len()),
            Err(e) => format!("frontend: refused: {e}"),
        },
        _ => "usage: frontend state | frontend check".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A fake image holding exactly the expected bytes at every site.
    fn image() -> HashMap<u64, u8> {
        let mut m = HashMap::new();
        for (rva, b, _) in SITES {
            for (i, x) in b.iter().enumerate() {
                m.insert(rva + i as u64, *x);
            }
        }
        m
    }

    fn reader(m: &HashMap<u64, u8>) -> impl Fn(u64, usize) -> Option<Vec<u8>> + '_ {
        |rva, len| (0..len as u64).map(|i| m.get(&(rva + i)).copied()).collect()
    }

    #[test]
    fn stores_point_at_the_screen_global() {
        // mov [rip+0x5509a24], rsi at 0x23a5515 and mov [rip+0x5509540], rdi at 0x23a59f9
        let enter = [0x48, 0x89, 0x35, 0x24, 0x9a, 0x50, 0x05];
        let exit = [0x48, 0x89, 0x3d, 0x40, 0x95, 0x50, 0x05];
        assert_eq!(rip_store_target(0x023a_5515, &enter, 7), Some(SCREEN));
        assert_eq!(rip_store_target(0x023a_59f9, &exit, 7), Some(SCREEN));
        // a load (8b) or a register operand is not a store to memory
        assert_eq!(rip_store_target(0x023a_5515, &[0x48, 0x8b, 0x35, 0x24, 0x9a, 0x50, 0x05], 7), None);
        assert_eq!(rip_store_target(0x023a_5515, &[0x48, 0x89, 0xf1, 0x24, 0x9a, 0x50, 0x05], 7), None);
    }

    #[test]
    fn the_sites_hold_the_stores() {
        // the store sites lie inside the checked byte runs, so the check reads them there
        for (rva, len) in SCREEN_STORES {
            let inside = SITES.iter().any(|(s, b, _)| *s <= *rva && rva + len <= s + b.len() as u64);
            assert!(inside, "store at {rva:#x} is not inside a checked site");
        }
    }

    #[test]
    fn check_passes_on_the_expected_code() {
        let m = image();
        assert_eq!(check_with(reader(&m)), Ok(()));
    }

    #[test]
    fn check_refuses_any_changed_byte() {
        let base = image();
        for (rva, b, what) in SITES {
            for i in 0..b.len() as u64 {
                let mut m = base.clone();
                *m.get_mut(&(rva + i)).unwrap() ^= 0x01;
                let e = check_with(reader(&m)).expect_err("a changed byte must be refused");
                assert!(e.contains(what) || e.contains("screen global"), "{e}");
            }
        }
    }

    #[test]
    fn check_refuses_unreadable_code() {
        let mut m = image();
        m.remove(&0x0239_b35d);
        assert!(check_with(reader(&m)).unwrap_err().contains("could not be read"));
    }

    /// With WORLDSMITH_GAME_EXE set, the check runs on the game's own image mapped from disk.
    #[test]
    fn check_passes_on_the_mapped_game_image() {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW};
        let Some(exe) = std::env::var_os("WORLDSMITH_GAME_EXE") else { return };
        let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str()).chain([0]).collect();
        let h = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_IMAGE_RESOURCE) };
        assert!(!h.is_null(), "could not map the exe");
        let base = h as u64 & !3;
        assert_eq!(check_with(|rva, len| read_bytes(base + rva, len)), Ok(()));
        // the screen global is in the image's data, 0 before the game runs
        assert_eq!(read::<u64>(base + SCREEN), Some(0));
    }

    #[test]
    fn state_flags() {
        let mut s = State { screen: 0x1000, page: AUDIO_PAGE, rows: 17, focus: 16, ..State::default() };
        assert!(s.open() && s.on_audio() && s.on_last_row());
        s.focus = 3;
        assert!(!s.on_last_row());
        s.screen = 0;
        assert!(!s.on_audio());
        assert_eq!(describe(&s), "settings screen closed");
        assert_eq!(page_name(AUDIO_PAGE), "audio");
    }
}
