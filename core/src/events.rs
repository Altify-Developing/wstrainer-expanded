// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

use crate::locate::Game;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    InventoryChanged,
    VehicleCreated,
    VehicleChanged,
    PlayerShot,
    BodyParam,
}

const SOURCES: &[(Event, u64, u64, usize, Option<u32>)] = &[
    (Event::InventoryChanged, 0x00da_aba0, 0x4820_ec83_4853_5756, 7, None),
    (Event::VehicleCreated, 0x00f3_e640, 0xd689_28ec_8348_5756, 8, None),
    (Event::VehicleChanged, 0x014a_b3c0, 0x4c8b_4405_e8c1_d089, 5, Some(5)),
    (Event::PlayerShot, 0x0252_a536, 0x41cf_28f8_c5e9_894c, 7, None),
    (Event::BodyParam, 0x04f9_5310, 0x5441_5541_5641_5741, 8, None),
];

type Listener = fn(&Game);

struct Hook {
    event: Event,
    site: u64,
    expect: u64,
    flag: u64,
}

static LISTENERS: Mutex<Vec<(Event, Listener)>> = Mutex::new(Vec::new());
static HOOKS: Mutex<Vec<Hook>> = Mutex::new(Vec::new());

pub fn on(g: &Game, event: Event, f: Listener) {
    LISTENERS.lock().unwrap().push((event, f));
    let mut hooks = HOOKS.lock().unwrap();
    if !hooks.iter().any(|h| h.event == event) {
        if let Some(h) = install(g, event) {
            crate::log!("events: {event:?} hooked at {:#x}", h.site - g.base);
            hooks.push(h);
        }
    }
    drop(hooks);
    f(g);
}

fn install(g: &Game, event: Event) -> Option<Hook> {
    let &(_, rva, expect, cover, only) = SOURCES.iter().find(|s| s.0 == event)?;
    let site = g.base + rva;
    let mut flag = 0;
    let ok = crate::vmhook::patch_with(site, expect, |t, back| {
        flag = t + 0x80;
        let mut c = Vec::new();
        if let Some(v) = only {
            c.extend([0x81, 0xfa]);
            c.extend(v.to_le_bytes());
            c.extend([0x75, 0x07]);
        }
        let at = t + c.len() as u64;
        c.extend([0xc6, 0x05]);
        c.extend(((flag as i64 - (at as i64 + 7)) as i32).to_le_bytes());
        c.push(1);
        c.extend(&expect.to_le_bytes()[..cover]);
        c.extend([0xff, 0x25, 0, 0, 0, 0]);
        c.extend(back.to_le_bytes());
        c
    }, cover - 5);
    ok.then_some(Hook { event, site, expect, flag })
}

pub fn dispatch(g: &Game) {
    let fired: Vec<Event> = HOOKS.lock().unwrap().iter().filter(|h| unsafe { std::ptr::replace(h.flag as *mut u8, 0) } != 0).map(|h| h.event).collect();
    if fired.is_empty() {
        return;
    }
    let listeners: Vec<(Event, Listener)> = LISTENERS.lock().unwrap().clone();
    for (e, f) in listeners {
        if fired.contains(&e) {
            f(g);
        }
    }
}

pub fn remove() {
    for h in HOOKS.lock().unwrap().drain(..) {
        unsafe { crate::vmhook::store_code(h.site, h.expect) };
    }
    LISTENERS.lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    #[test]
    fn sources_cover_whole_instructions() {
        for &(e, _, expect, cover, _) in super::SOURCES {
            assert!((5..=8).contains(&cover), "{e:?}");
            assert_ne!(expect, 0, "{e:?}");
        }
    }
}
