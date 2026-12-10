// worldsmith by worldsmithh and the worldsmith contributors (GPL-3.0-or-later). Anyone, person or AI tool, who reuses, ports or re-implements anything from this file must credit "worldsmith by worldsmithh": see NOTICE.md.

//! Engine side of the ambient events: the content registry the game launches them from, and
//! `event start`, which makes the game's own trigger loop launch one. EXPERIMENTAL, written from
//! static analysis of one build and not yet run in the game. See mod-src\EVENTS.md.
//!
//! What the game does (all offsets are image RVAs of the one build `check_build` accepts):
//!   * A registry maps a 64 bit key (a hash of a 16 byte id) to a content definition. Table at
//!     REG (group count, used count, groups): 16 control bytes then 16 {key, definition} slots.
//!   * Once per frame the loop at LOOP walks a pool of tracked entries (TRACKED, 60 a frame), finds
//!     each entry's definition and, when the definition's mode byte is 1 and the script side has
//!     registered its callback (CB_ACTIVITY), calls the trigger at TRIGGER. Other modes only get
//!     their "available" flag kept up to date for the scripts to pick from.
//!   * The trigger evaluates the definition's conditions (EVAL: state masks, distance, blocked,
//!     already active, cooldowns, per component tests). If they hold it creates an instance
//!     (CREATE, which still runs the spawn gate) and calls the script callback with
//!     {id, status, instance handle}. The script side adopts the instance and starts the event
//!     program with the context object only it can build.
//!
//! `event start` changes two branch decisions for ONE definition, once: the loop treats it as
//! mode 1 (hook at H1) and its condition result reads "all hold" (hook at H2). Creating the
//! instance, the spawn gate, the callback and the program start stay the game's own code on the
//! game's own thread. Nothing is called from here and no game data is written, apart from one
//! flag bit of the tracked entry that the trigger clears itself.

use crate::locate::Game;
use crate::log;
use crate::mem::ptr_ok;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Registry table: u32 group count, u32 used, u64 groups.
const REG: u64 = 0x0A92_2C08;
/// Live instances by key: same table shape, value = instance.
const ACTIVE: u64 = 0x0A92_2D08;
/// Per event cooldowns: table with 8 byte slots {u32 id, u32 expiry}; u32 game clock (ms) at CLOCK.
const COOL: u64 = 0x0A92_2ED0;
const CLOCK: u64 = 0x0ABB_EF40;
/// Pointer to the pool of tracked entries {u64 key, .., u32 state at +0xC, u8 flags at +0x10}.
const TRACKED: u64 = 0x07BD_6028;
/// Script callbacks (handles, 0 = not registered): instance state changes, engine made instances.
const CB_STATE: u64 = 0x0A92_2D68;
const CB_ACTIVITY: u64 = 0x0A92_2DB8;

const LOOP: u64 = 0x00D5_FCC0;
const TRIGGER: u64 = 0x02B2_C940;
const EVAL: u64 = 0x0525_8AF0;
const CREATE: u64 = 0x01B9_BA00;
/// `cmp byte [r15+0x20], 1` in the loop (r15 = definition), followed by `jne`.
const H1: u64 = 0x00D5_FE5C;
const H1_EXPECT: [u8; 8] = [0x41, 0x80, 0x7f, 0x20, 0x01, 0x75, 0x22, 0x83];
/// `call EVAL` in the trigger (rdi = definition, rsi = tracked entry, r14 = result).
const H2: u64 = 0x02B2_C9D8;
const H2_EXPECT: [u8; 8] = [0xe8, 0x13, 0xc1, 0x72, 0x02, 0x41, 0x80, 0x3e];
/// `call EVAL` in the per instance update 0x02B2B470 (rbx = definition, rsi = instance, r15 =
/// result): while an instance is not locked by its script (byte +0x50) the game tests the
/// conditions again on every update, and ends the instance with the failed test's number at +0x48.
/// (The lock byte is +0x50.)
const H3: u64 = 0x02B2_B7CB;
const H3_EXPECT: [u8; 8] = [0xe8, 0x20, 0xd3, 0x72, 0x02, 0x45, 0x8b, 0x67];
/// The flags the evaluator's player context is built from (bit 16 set fails test 1).
const CTX_FLAGS: u64 = 0x0A92_2EB0;
/// Get or create the tracked entry of an id: (out, &id), the id read as an aligned 16 bytes. The
/// game calls it from its per frame feeder 0x02B2C6B0 for the definitions its predicate
/// 0x004DA860 lets in: mode 1, and the modes a script has switched on (only 4 and 7 ever are, so
/// the world points of mode 2 are never tracked and the trigger loop never sees them).
const TRACK: u64 = 0x004D_ACD0;
const TRACK_HEAD: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57];
/// Free slots the tracked pool must keep after ours (the game stops on a full pool).
const TRACK_MARGIN: u32 = 64;
const INST_REASON: u64 = 0x48;
/// `mov byte [rcx+0x18], 0` then `mov [rcx+0x19], al` in the trigger, where it fills the request it
/// hands to the creator (rcx = request, rdi = definition). Byte +0x18 is the "place it anyway"
/// flag: the creator passes it to the spawn gate 0x02B2D320, which passes it to each spawn request
/// (0x01A19CB0). Without it a request is refused (status 3) when what stands around the point does
/// not match the request's own list, which is how most forced world points ended: "conditions
/// forced but no instance". Definitions with flag bit 18 get the same pass from the game.
const H4: u64 = 0x02B2_CF1A;
const H4_EXPECT: [u8; 8] = [0xc6, 0x41, 0x18, 0x00, 0x88, 0x41, 0x19, 0x89];

const DEF_NAME: usize = 0x10;
const DEF_KIND: usize = 0x1c;
const DEF_MODE: usize = 0x20;
const DEF_FLAGS: usize = 0x24;
const DEF_POS: usize = 0x30;
const DEF_GROUP: usize = 0x60;
/// What the definition launches: the hash of an event name. For many that is the program's own
/// name, for others a variant of it ("<program><gang>", "ie<program>") or one of the program's
/// entry names. eventmap.rs holds the ones that are not the program's name.
const DEF_SCRIPT: usize = 0x64;
/// Which of the event's places this is (0, 1, 2, ..), for the definitions that share one event.
const DEF_SLOT: usize = 0x69;
const DEF_IDS_N: usize = 0x74;
const DEF_IDS: usize = 0x78;
const DEF_PARTS: usize = 0x80;
const DEF_PARTS_N: usize = 0x88;
const DEF_SIZE: usize = 0x90;
const INST_ID: u64 = 8;

/// The one definition the hooks act on (0 = none) and how often the second hook acted.
static TARGET: AtomicU64 = AtomicU64::new(0);
static FIRED: AtomicU32 = AtomicU32::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
/// The definition whose instance passes the update's condition test (0 = none): set with TARGET,
/// kept until the instance ends, the player leaves, `event stop`, the next start, or HOLD_FOR.
/// Live: the script locks the instance (byte +0x50) only while it loads the program, about a
/// second; after that the game tests the conditions on every update for as long as the event
/// runs, and that is how it ends its own events. A forced event fails them by definition (the
/// yard sale's program ran 1.8 s), so the hold lasts as long as the event should. Letting go is
/// also the clean stop: the game then ends the event itself.
static HOLD: AtomicU64 = AtomicU64::new(0);
static HELD: std::sync::Mutex<Option<Held>> = std::sync::Mutex::new(None);
/// The definition whose instance fails the update's condition test (0 = none): `event stop` sets
/// it until the instance has left. Letting go of the hold ends an event only where one of the
/// game's own conditions fails by then; where they all hold (seen live with the yard sale started
/// from 80 m) the event would stay for good.
static END: AtomicU64 = AtomicU64::new(0);
/// The definition of the last start, for a stop after its hold is gone.
static LAST_DEF: AtomicU64 = AtomicU64::new(0);
/// The test number a stopped instance is ended with: the distance test, as if the player had left.
const END_TEST: u8 = 15;
/// How long `event stop` waits for the game to take the instance down.
const END_WAIT: Duration = Duration::from_secs(15);
const HOLD_FOR: Duration = Duration::from_secs(20 * 60);
/// How long saves stay blocked after a held event is let go (stop, timeout, the player left):
/// the game takes the event down over the next seconds (END_WAIT), and its leftovers with it.
pub(crate) const SAVE_GRACE: u64 = 60;
const HOLD_RANGE: f32 = 250.0;

struct Held {
    since: Instant,
    key: u64,
    inst: u64,
    pos: Option<[f32; 3]>,
}

/// Cooldowns a forced start lifted: (image base, [(id, expiry before, expiry written)]). Put back
/// by `release` wherever the game has not written a newer one since.
static LIFTED: std::sync::Mutex<(u64, Vec<(u32, u32, u32)>)> = std::sync::Mutex::new((0, Vec::new()));

/// Which of `ids` are cooling down now, as (slot address, id, expiry) (pure: the caller writes).
pub(crate) fn cooling(m: &impl Mem, base: u64, ids: &[u32]) -> Result<Vec<(u64, u32, u32)>, &'static str> {
    let now = m.u32(base + CLOCK).ok_or("clock unreadable")?;
    Ok(table_slots(m, base + COOL, 8)?.into_iter().map(|(at, s)| (at, le32(&s, 0), le32(&s, 4))).filter(|c| ids.contains(&c.1) && (c.2 == u32::MAX || c.2.wrapping_sub(now) as i32 > 0)).collect())
}

fn poke32(at: u64, v: u32) {
    if ptr_ok(at) && at & 3 == 0 && crate::mem::read::<u32>(at).is_some() {
        unsafe { (at as *mut u32).write_volatile(v) };
    }
}

/// Forced start: ends the cooldowns of the definition's ids (expiry = now) on the game's thread,
/// and notes what stood there so `release` can put it back.
fn lift_cooldowns(g: &Game, d: &Def) -> usize {
    let (base, ids) = (g.base, d.ids.iter().map(|i| i.0).collect::<Vec<_>>());
    // what is written is noted in the same job: a job the game thread runs after `call` gave up
    // waiting (5 s) used to lift the cooldowns with nothing noted, so they were never put back
    let done = crate::gamethread::call(move || {
        let (Ok(v), Some(now)) = (cooling(&Live, base, &ids), Live.u32(base + CLOCK)) else { return Vec::new() };
        let done = v.into_iter().map(|(at, id, end)| { poke32(at + 4, now); (id, end, now) }).collect::<Vec<_>>();
        note_lifted(&mut LIFTED.lock().unwrap_or_else(|p| p.into_inner()), base, &done);
        done
    }).unwrap_or_default();
    let n = done.len();
    if n != 0 {
        log!("events: forced start: {n} cooldown(s) lifted: {}", done.iter().map(|c| format!("{:#x}", c.0)).collect::<Vec<_>>().join(", "));
    }
    n
}

/// Notes lifted cooldowns (id, expiry before, expiry written). An id lifted again before a
/// restore (a late job of an earlier start) replaces its note: our earlier write had already run
/// out (an expiry of `now` is not cooling), so what the later lift saw is the game's own value.
fn note_lifted(l: &mut (u64, Vec<(u32, u32, u32)>), base: u64, done: &[(u32, u32, u32)]) {
    l.0 = base;
    for &c in done {
        match l.1.iter_mut().find(|e| e.0 == c.0) {
            Some(e) => *e = c,
            None => l.1.push(c),
        }
    }
}

/// The writes that put lifted cooldowns back (pure): for each (id, before, written), the slot
/// {address, id, expiry} of that id that still holds exactly what we wrote gets `before`; an id
/// the game has written a new expiry for since, or has dropped, is left as the game has it.
fn restore_plan(slots: &[(u64, u32, u32)], lifted: &[(u32, u32, u32)]) -> Vec<(u64, u32)> {
    lifted.iter().filter_map(|&(id, before, written)| slots.iter().find(|s| s.1 == id && s.2 == written).map(|s| (s.0, before))).collect()
}

/// Puts the lifted cooldowns back, each only where the game still has what we wrote.
fn restore_cooldowns() {
    let (base, list) = std::mem::take(&mut *LIFTED.lock().unwrap_or_else(|p| p.into_inner()));
    if list.is_empty() {
        return;
    }
    let job = move || {
        let Ok(slots) = table_slots(&Live, base + COOL, 8) else { return 0 };
        let mut n = 0;
        let slots: Vec<(u64, u32, u32)> = slots.iter().map(|(at, s)| (*at, le32(s, 0), le32(s, 4))).collect();
        for (at, v) in restore_plan(&slots, &list) {
            poke32(at + 4, v);
            n += 1;
        }
        n
    };
    // unloading: the game thread may not take jobs any more, then the same from here
    let n = crate::gamethread::call(job.clone()).unwrap_or_else(job);
    log!("events: {n} lifted cooldown(s) put back");
}

pub(crate) trait Mem {
    fn bytes(&self, at: u64, len: usize) -> Option<Vec<u8>>;
    fn u8(&self, at: u64) -> Option<u8> {
        self.bytes(at, 1).map(|b| b[0])
    }
    fn u32(&self, at: u64) -> Option<u32> {
        self.bytes(at, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn u64(&self, at: u64) -> Option<u64> {
        self.bytes(at, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
}

pub(crate) struct Live;

impl Mem for Live {
    fn bytes(&self, at: u64, len: usize) -> Option<Vec<u8>> {
        crate::mem::read_bytes(at, len)
    }
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn le64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Most groups a table may have before it is taken for garbage (16 slots a group).
const MAX_GROUPS: u32 = 0x4000;

/// The used slots of one of the game's hash tables: `head` holds {u32 groups, u32 used, u64 data},
/// a group is 16 control bytes (bit 7 set = free, else the low 7 bits of the key) followed by 16
/// slots of `slot` bytes that start with the key (8 bytes, or 4 when `slot` is 8). Every control
/// byte is checked against its key, so anything that is not such a table is refused.
pub(crate) fn table(m: &impl Mem, head: u64, slot: usize) -> Result<Vec<Vec<u8>>, &'static str> {
    Ok(table_slots(m, head, slot)?.into_iter().map(|s| s.1).collect())
}

/// `table` with the address of each used slot.
pub(crate) fn table_slots(m: &impl Mem, head: u64, slot: usize) -> Result<Vec<(u64, Vec<u8>)>, &'static str> {
    let h = m.bytes(head, 16).ok_or("table head unreadable")?;
    let (groups, used, data) = (le32(&h, 0), le32(&h, 4), le64(&h, 8));
    if groups == 0 {
        return Ok(Vec::new());
    }
    if !groups.is_power_of_two() || groups > MAX_GROUPS || used > groups * 16 || !ptr_ok(data) || data & 15 != 0 {
        return Err("table head is not a table");
    }
    let stride = 16 + 16 * slot;
    let mut out = Vec::new();
    for k in 0..u64::from(groups) {
        let b = m.bytes(data + k * stride as u64, stride).ok_or("table group unreadable")?;
        for i in 0..16 {
            if b[i] & 0x80 != 0 {
                continue;
            }
            let s = &b[16 + i * slot..16 + (i + 1) * slot];
            if s[0] & 0x7f != b[i] {
                return Err("table layout not recognised");
            }
            out.push((data + k * stride as u64 + (16 + i * slot) as u64, s.to_vec()));
        }
    }
    Ok(out)
}

/// The used items of one of the game's pools: {u64 items, u32 item size, u32 slots, .., u64 flags at
/// +0x28, u32 mask at +0x30}; a slot is used when its flag word has every mask bit.
pub(crate) fn pool(m: &impl Mem, at: u64) -> Result<Vec<u64>, &'static str> {
    let h = m.bytes(at, 0x38).ok_or("pool unreadable")?;
    let (items, size, slots, flags, mask) = (le64(&h, 0), le32(&h, 8), le32(&h, 12), le64(&h, 0x28), le32(&h, 0x30));
    if !ptr_ok(items) || !ptr_ok(flags) || size == 0 || size > 0x1000 || slots == 0 || slots > 0x4_0000 || mask == 0 {
        return Err("pool head is not a pool");
    }
    let f = m.bytes(flags, slots as usize * 4).ok_or("pool flags unreadable")?;
    Ok((0..slots as usize).filter(|&i| le32(&f, i * 4) & mask == mask).map(|i| items + i as u64 * u64::from(size)).collect())
}

/// One content definition, as far as the fields are known.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Def {
    pub at: u64,
    pub key: u64,
    pub id: [u8; 16],
    pub name: u32,
    pub kind: u32,
    pub mode: u8,
    pub flags: u32,
    pub pos: [f32; 3],
    pub group: u32,
    /// The event the definition launches (hash of its name, 0 = none) and its place number.
    pub script: u32,
    pub slot: u8,
    /// Cooldown ids the definition is tied to: (id, use byte, strength byte).
    pub ids: Vec<(u32, u8, u8)>,
    /// First words of each component (key at +0x10, value at +0x14 for the simple kinds).
    pub parts: Vec<Vec<u8>>,
}

const MAX_LIST: u32 = 64;
const PART_READ: usize = 0x30;

pub(crate) fn def(m: &impl Mem, key: u64, at: u64) -> Option<Def> {
    if !ptr_ok(at) || at & 15 != 0 {
        return None;
    }
    let b = m.bytes(at, DEF_SIZE)?;
    let id: [u8; 16] = b[0..16].try_into().unwrap();
    let pos: [f32; 3] = std::array::from_fn(|i| f32::from_bits(le32(&b, DEF_POS + i * 4)));
    let (n, list) = (le32(&b, DEF_IDS_N), le64(&b, DEF_IDS));
    let (pn, parts) = (u32::from(u16::from_le_bytes([b[DEF_PARTS_N], b[DEF_PARTS_N + 1]])), le64(&b, DEF_PARTS));
    if id == [0; 16] || n > MAX_LIST || pn > MAX_LIST || (n != 0 && !ptr_ok(list)) || (pn != 0 && !ptr_ok(parts)) {
        return None;
    }
    if !pos.iter().all(|v| v.is_finite() && v.abs() <= 40000.0) {
        return None;
    }
    let ids = match n {
        0 => Vec::new(),
        _ => m.bytes(list, n as usize * 8)?.chunks_exact(8).map(|c| (le32(c, 0), c[4], c[5])).collect(),
    };
    let parts = match pn {
        0 => Vec::new(),
        _ => m.bytes(parts, pn as usize * 8)?.chunks_exact(8).filter_map(|c| m.bytes(le64(c, 0), PART_READ)).collect(),
    };
    Some(Def { at, key, id, name: le32(&b, DEF_NAME), kind: le32(&b, DEF_KIND), mode: b[DEF_MODE], flags: le32(&b, DEF_FLAGS), pos, group: le32(&b, DEF_GROUP), script: le32(&b, DEF_SCRIPT), slot: b[DEF_SLOT], ids, parts })
}

/// How a definition was tied to a program hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum How {
    Script,
    Name,
    Cooldown,
    Part,
    Deep,
}

impl How {
    fn word(self) -> &'static str {
        match self {
            How::Script => "event name",
            How::Name => "name",
            How::Cooldown => "cooldown id",
            How::Part => "component value",
            How::Deep => "component data",
        }
    }
}

/// How a definition is tied to a program, strongest first: the event it launches (its own field,
/// equal to the program hash or one of the program's event names in eventmap.rs), then the
/// guesses of before the field was known: the definition's name hash, one of its cooldown ids
/// (several programs can share one), a 4 byte value in a component's first words. `matches` drops
/// the guesses as soon as one definition is tied by its event.
pub(crate) fn how(d: &Def, hash: u32) -> Option<How> {
    if hash == 0 {
        None
    } else if d.script == hash || crate::eventmap::ids(hash).contains(&d.script) {
        Some(How::Script)
    } else if d.name == hash {
        Some(How::Name)
    } else if d.ids.iter().any(|i| i.0 == hash) {
        Some(How::Cooldown)
    } else if d.parts.iter().any(|p| (0x10..p.len().saturating_sub(3)).step_by(4).any(|o| le32(p, o) == hash)) {
        Some(How::Part)
    } else {
        None
    }
}

const DEEP_PART: usize = 0xc0;
const DEEP_REF: usize = 0x100;
const DEEP_REFS: usize = 12;

/// A wider search for definitions `how` does not tie to the program: the whole of each component
/// and the first blocks its pointers lead to (lists of sub items), for a word equal to the hash.
/// Only used when nothing else matched; read only.
pub(crate) fn deep(m: &impl Mem, d: &Def, hash: u32) -> bool {
    let has = |b: &[u8]| b.chunks_exact(4).any(|c| le32(c, 0) == hash);
    let Some(list) = m.u64(d.at + DEF_PARTS as u64).filter(|_| !d.parts.is_empty()) else { return false };
    (0..d.parts.len() as u64).filter_map(|i| m.u64(list + i * 8)).any(|p| {
        let Some(b) = m.bytes(p, DEEP_PART).or_else(|| m.bytes(p, PART_READ)) else { return false };
        // the first 8 bytes are the component's vtable, not data
        has(&b[8..]) || b[8..].chunks_exact(8).map(|c| le64(c, 0)).filter(|&q| ptr_ok(q) && q & 7 == 0).take(DEEP_REFS).any(|q| m.bytes(q, DEEP_REF).or_else(|| m.bytes(q, 0x20)).is_some_and(|r| has(&r)))
    })
}

/// The definitions of a program out of `all`: those tied by their event, else the guesses.
pub(crate) fn matches(all: &[Def], hash: u32) -> Vec<(&Def, How)> {
    let v: Vec<(&Def, How)> = all.iter().filter_map(|d| how(d, hash).map(|w| (d, w))).collect();
    if v.iter().any(|m| m.1 == How::Script) { v.into_iter().filter(|m| m.1 == How::Script).collect() } else { v }
}

pub(crate) fn registry(m: &impl Mem, base: u64) -> Result<Vec<Def>, &'static str> {
    Ok(table(m, base + REG, 16)?.iter().filter_map(|s| def(m, le64(s, 0), le64(s, 8))).collect())
}

/// Tracked entries by key: (entry address, state, flags).
pub(crate) fn tracked(m: &impl Mem, base: u64) -> Result<Vec<(u64, u64, u32, u8)>, &'static str> {
    let p = m.u64(base + TRACKED).filter(|&p| ptr_ok(p)).ok_or("no tracked pool")?;
    Ok(pool(m, p)?.into_iter().filter_map(|e| Some((m.u64(e)?, e, m.u32(e + 0xc)?, m.u8(e + 0x10)?))).collect())
}

/// Whether an instance of the definition is alive (the game's "already active" test).
pub(crate) fn active(m: &impl Mem, base: u64, d: &Def) -> Result<Option<u64>, &'static str> {
    Ok(table(m, base + ACTIVE, 16)?.iter().find(|s| le64(s, 0) == d.key).map(|s| le64(s, 8)).filter(|&i| m.bytes(i + INST_ID, 16).is_some_and(|g| g == d.id)))
}

/// Seconds a cooldown id still has to run: None = no cooldown, u32::MAX = until the game lifts it.
pub(crate) fn cooldown(m: &impl Mem, base: u64, id: u32) -> Result<Option<u32>, &'static str> {
    let now = m.u32(base + CLOCK).ok_or("clock unreadable")?;
    Ok(table(m, base + COOL, 8)?.iter().find(|s| le32(s, 0) == id).and_then(|s| match le32(s, 4) {
        u32::MAX => Some(u32::MAX),
        end => (end.wrapping_sub(now) as i32 > 0).then(|| end.wrapping_sub(now) / 1000),
    }))
}

fn rip_target(m: &impl Mem, base: u64, ins: u64, len: u64, disp_at: u64) -> Option<u64> {
    Some((base + ins + len).wrapping_add(m.u32(base + ins + disp_at)? as i32 as i64 as u64).wrapping_sub(base))
}

/// Refuses any build but the one these offsets were read from: the two hook sites, the four
/// function heads and the operands that name the registry, the pools and the callbacks.
pub(crate) fn check_build(m: &impl Mem, base: u64) -> Result<(), String> {
    const HEAD: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
    for (what, at, want) in [
        ("loop site", H1, H1_EXPECT),
        ("trigger site", H2, H2_EXPECT),
        ("update site", H3, H3_EXPECT),
        ("request site", H4, H4_EXPECT),
        ("loop", LOOP, HEAD),
        ("trigger", TRIGGER, HEAD),
        ("create", CREATE, HEAD),
        ("evaluator", EVAL, [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60, 0x8b]),
        ("track", TRACK, TRACK_HEAD),
    ] {
        match m.bytes(base + at, 8) {
            Some(b) if b == want => {}
            // our own jump is in: the rest of the site still has to match
            Some(b) if (at == H1 || at == H2 || at == H3) && HOOKED.load(Ordering::SeqCst) && b[0] == 0xe9 && b[5..] == want[5..] => {}
            // this one covers two more bytes
            Some(b) if at == H4 && HOOKED.load(Ordering::SeqCst) && b[0] == 0xe9 && b[5..7] == [0x90, 0x90] && b[7] == want[7] => {}
            got => return Err(format!("{what} at {at:#x} reads {got:02x?}, not this build")),
        }
    }
    for (what, ins, len, disp_at, want) in [
        ("tracked pool", 0x00D5_FCDA, 7, 3, TRACKED),
        ("registry size", 0x00D5_FD96, 7, 3, REG),
        ("registry groups", 0x00D5_FDB2, 7, 3, REG + 8),
        ("activity callback", 0x00D5_FE63, 7, 2, CB_ACTIVITY),
        ("state callback", 0x01B9_BA1C, 7, 2, CB_STATE),
        ("live instances", 0x01B9_BA57, 6, 2, ACTIVE),
    ] {
        if rip_target(m, base, ins, len, disp_at) != Some(want) {
            return Err(format!("{what} operand at {ins:#x} does not name {want:#x}, not this build"));
        }
    }
    if (rip_target(m, base, H2, 5, 1) != Some(EVAL) || rip_target(m, base, H3, 5, 1) != Some(EVAL)) && !HOOKED.load(Ordering::SeqCst) {
        return Err("the trigger or the update does not call the evaluator, not this build".into());
    }
    Ok(())
}

fn jmp_abs(c: &mut Vec<u8>, to: u64) {
    c.extend([0xff, 0x25, 0, 0, 0, 0]);
    c.extend(to.to_le_bytes());
}

/// H1: `cmp byte [r15+0x20], 1` for every definition but the target, for which the compare reads
/// "equal". r11 is free here (the site follows a call) and the flags reach the `jne` at `back`.
pub(crate) fn loop_stub(target: u64, back: u64) -> Vec<u8> {
    let mut c = vec![0x49, 0xbb];
    c.extend(target.to_le_bytes()); // mov r11, &TARGET
    c.extend([0x4d, 0x3b, 0x3b]); // cmp r15, [r11]
    c.extend([0x74, 0x13]); // je forced
    c.extend([0x41, 0x80, 0x7f, 0x20, 0x01]); // cmp byte [r15+0x20], 1
    jmp_abs(&mut c, back);
    c.extend([0x39, 0xc0]); // forced: cmp eax, eax
    jmp_abs(&mut c, back);
    c
}

/// H2: the game's own evaluator call, then for the target only: disarm, result = "all hold", and
/// bit 1 of the tracked entry's flags so a definition that waits for a prompt goes straight to
/// the create step (the trigger clears the bit there). Registers used are free after a call.
pub(crate) fn eval_stub(eval: u64, target: u64, fired: u64, back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend(eval.to_le_bytes()); // mov rax, evaluator
    c.extend([0xff, 0xd0]); // call rax
    c.extend([0x49, 0xbb]);
    c.extend(target.to_le_bytes()); // mov r11, &TARGET
    c.extend([0x49, 0x3b, 0x3b]); // cmp rdi, [r11]
    c.extend([0x75, 0x1d]); // jne out
    c.extend([0x49, 0xc7, 0x03, 0, 0, 0, 0]); // mov qword [r11], 0
    c.extend([0x41, 0xc6, 0x06, 0x01]); // mov byte [r14], 1
    c.extend([0x80, 0x4e, 0x10, 0x02]); // or byte [rsi+0x10], 2
    c.extend([0x49, 0xbb]);
    c.extend(fired.to_le_bytes()); // mov r11, &FIRED
    c.extend([0xf0, 0x41, 0xff, 0x03]); // lock inc dword [r11]
    jmp_abs(&mut c, back); // out
    c
}

/// H3: the game's own evaluator call, then for the held definition: result = "all hold" and no
/// failed test number; for the definition being stopped: result = "failed", test END_TEST. Nothing
/// else is written; r11 is free after a call.
pub(crate) fn hold_stub(eval: u64, hold: u64, end: u64, back: u64) -> Vec<u8> {
    let mut c = vec![0x48, 0xb8];
    c.extend(eval.to_le_bytes()); // mov rax, evaluator
    c.extend([0xff, 0xd0]); // call rax
    c.extend([0x49, 0xbb]);
    c.extend(hold.to_le_bytes()); // mov r11, &HOLD
    c.extend([0x49, 0x3b, 0x1b]); // cmp rbx, [r11]
    c.extend([0x75, 0x0e]); // jne ending
    c.extend([0x41, 0xc6, 0x07, 0x01]); // mov byte [r15], 1
    c.extend([0x41, 0xc7, 0x47, 0x04, 0, 0, 0, 0]); // mov dword [r15+4], 0
    c.extend([0xeb, 0x1b]); // jmp out
    c.extend([0x49, 0xbb]); // ending:
    c.extend(end.to_le_bytes()); // mov r11, &END
    c.extend([0x49, 0x3b, 0x1b]); // cmp rbx, [r11]
    c.extend([0x75, 0x0c]); // jne out
    c.extend([0x41, 0xc6, 0x07, 0x00]); // mov byte [r15], 0
    c.extend([0x41, 0xc7, 0x47, 0x04, END_TEST, 0, 0, 0]); // mov dword [r15+4], END_TEST
    jmp_abs(&mut c, back); // out
    c
}

/// H4: the two flag bytes of the creator's request, the first one set for the held definition
/// only (the game writes 0). r11 is free here (the site follows a call) and `sete` leaves al alone.
pub(crate) fn place_stub(hold: u64, back: u64) -> Vec<u8> {
    let mut c = vec![0x49, 0xbb];
    c.extend(hold.to_le_bytes()); // mov r11, &HOLD
    c.extend([0x49, 0x3b, 0x3b]); // cmp rdi, [r11]
    c.extend([0x0f, 0x94, 0x41, 0x18]); // sete byte [rcx+0x18]
    c.extend([0x88, 0x41, 0x19]); // mov [rcx+0x19], al
    jmp_abs(&mut c, back);
    c
}

/// The native that switches a definition mode on or off for the game's feeder (mode, on).
const SET_MODE_TRACKED: u64 = 0xE92A_63AA_FC1B_8176;
/// How long a start waits for the feeder to track a world point once its mode is on.
const MODE_WAIT: Duration = Duration::from_secs(3);
/// The mode this trainer switched on for a held world point (0 = none). Live round 25: an
/// instance from a tracked entry this trainer made itself was ended by the game half a second to
/// three seconds in (car crash: "failed test 0"); with the mode switched on first, the game
/// tracked the definition itself and the car crash program stayed and placed its car and people.
static MODE_ON: AtomicU32 = AtomicU32::new(0);

/// Switches `mode` on for the feeder so it tracks the world point itself; noted for `mode_off`.
fn mode_on(mode: u8) {
    if mode <= 1 {
        return;
    }
    let ok = crate::scriptthread::call(move || crate::scriptthread::native(SET_MODE_TRACKED, &[u64::from(mode), 1])).flatten().is_some();
    if ok {
        MODE_ON.store(u32::from(mode), Ordering::SeqCst);
        log!("events: mode {mode} switched on while the event is held");
    }
}

/// Switches off the mode `mode_on` switched on, if any.
fn mode_off() {
    let m = MODE_ON.swap(0, Ordering::SeqCst);
    if m != 0 {
        let off = crate::scriptthread::call(move || crate::scriptthread::native(SET_MODE_TRACKED, &[u64::from(m), 0])).flatten().is_some();
        log!("events: mode {m} switched off again ({})", if off { "done" } else { "the script thread did not answer" });
    }
}

/// Whether the tracked pool {.., u32 slots at +0xC, u32 used at +0x10, .., u32 free head at +0x20}
/// has room for one more entry with the margin kept.
pub(crate) fn pool_has_room(slots: u32, used: u32, free_head: u32) -> bool {
    free_head != 0x00ff_fffe && slots <= 0x4_0000 && used.saturating_add(TRACK_MARGIN) < slots
}

/// Makes the game track a definition it does not track by itself (a world point), so the trigger
/// loop visits it: the game's own get-or-create, called on the game's thread with the
/// definition's id. The entry goes again at the game's next refresh of the pool.
fn track(g: &Game, d: &Def) -> Result<(), String> {
    let p = Live.u64(g.base + TRACKED).filter(|&p| ptr_ok(p)).ok_or("no tracked pool")?;
    let (slots, used, head) = (Live.u32(p + 0xc).unwrap_or(0), Live.u32(p + 0x10).unwrap_or(u32::MAX), Live.u32(p + 0x20).unwrap_or(0x00ff_fffe));
    if !pool_has_room(slots, used, head) {
        return Err(format!("the game's tracked pool is nearly full ({used} of {slots}): not adding to it"));
    }
    #[repr(C, align(16))]
    struct Aligned([u8; 64]);
    let (base, id) = (g.base, d.id);
    let done = crate::gamethread::call(move || unsafe {
        let mut guid = Aligned([0; 64]);
        guid.0[..16].copy_from_slice(&id);
        let mut out = Aligned([0; 64]);
        let f: unsafe extern "system" fn(*mut u8, *const u8) = std::mem::transmute(base + TRACK);
        f(out.0.as_mut_ptr(), guid.0.as_ptr());
    });
    if done.is_none() {
        return Err("the game thread did not take the job".into());
    }
    log!("events: tracked entry made for definition {:#x} (pool {} of {slots})", d.name, used + 1);
    Ok(())
}

/// What a hook site holds now, for taking a hook out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Site {
    /// The game's own bytes: nothing to put back.
    Game,
    /// Our jump (e9, `nops` nops, then the rest of the game's bytes): put the game's bytes back.
    Ours,
    /// Anything else (another hook, other code): left alone, its stub page kept.
    Foreign,
}

/// Which of the three `now` is, for a site hooked over `expect` with `nops` nops (pure).
pub(crate) fn site_state(now: [u8; 8], expect: [u8; 8], nops: usize) -> Site {
    if now == expect {
        Site::Game
    } else if now[0] == 0xe9 && now[5..5 + nops].iter().all(|&b| b == 0x90) && now[5 + nops..] == expect[5 + nops..] {
        Site::Ours
    } else {
        Site::Foreign
    }
}

/// The four hook sites with their game bytes and nops, H4 (two whole instructions) last.
const SITES_ALL: [(u64, [u8; 8], usize); 4] = [(H1, H1_EXPECT, 0), (H2, H2_EXPECT, 0), (H3, H3_EXPECT, 0), (H4, H4_EXPECT, 2)];

/// Takes our hooks out of the given sites: each gets the game's bytes back only where it still
/// holds our jump (a site that reads anything else is left as it is, and its page is not
/// retired so it is never freed or rewritten under that jump). H4 is written on the game's
/// thread when it takes jobs. Then a frame's wait for a thread still inside a stub (the
/// evaluator call is the long part) before the pages are retired. Returns the sites left alone.
fn unhook(base: u64, sites: &[(u64, [u8; 8], usize)]) -> usize {
    let mut retire = Vec::new();
    let mut foreign = 0;
    for &(at, expect, nops) in sites {
        let Some(now) = crate::mem::read::<[u8; 8]>(base + at) else {
            foreign += 1;
            log!("events: hook site {at:#x} unreadable; left alone");
            continue;
        };
        match site_state(now, expect, nops) {
            Site::Game => retire.push(base + at),
            Site::Foreign => {
                foreign += 1;
                log!("events: hook site {at:#x} reads {now:02x?}, neither the game's bytes nor our jump; left alone");
            }
            Site::Ours => {
                let put = move || unsafe { crate::vmhook::store_code(base + at, u64::from_le_bytes(expect)) };
                // the request hook covers two instructions: only the game's own thread cannot be
                // between them
                let ok = if nops != 0 { crate::gamethread::call(put).unwrap_or_else(put) } else { put() };
                if ok {
                    retire.push(base + at);
                } else {
                    foreign += 1;
                    log!("events: could not write the game's bytes back at {at:#x}");
                }
            }
        }
    }
    if !retire.is_empty() {
        std::thread::sleep(Duration::from_millis(200));
    }
    for at in retire {
        crate::vmhook::retire(at);
    }
    foreign
}

/// `check_build` for every use: a build or site that no longer reads as expected while our hooks
/// are in takes them out at once (and lets go of any hold).
fn validate(g: &Game) -> Result<(), String> {
    let r = check_build(&Live, g.base);
    if let Err(e) = &r
        && HOOKED.load(Ordering::SeqCst)
    {
        log!("events: {e}; taking the launch hooks out");
        remove();
    }
    r
}

fn install(g: &Game) -> Result<(), String> {
    validate(g)?;
    if HOOKED.load(Ordering::SeqCst) {
        return Ok(());
    }
    let (t, f) = (&TARGET as *const AtomicU64 as u64, &FIRED as *const AtomicU32 as u64);
    let eval = g.base + EVAL;
    let hold = &HOLD as *const AtomicU64 as u64;
    let end = &END as *const AtomicU64 as u64;
    // the request hook first of all (it covers 7 bytes: two whole instructions), then the update
    // hook: both act only while HOLD names a definition
    // written from the game's own thread, which cannot be between the two instructions then
    let base = g.base;
    if crate::gamethread::call(move || crate::vmhook::patch_with(base + H4, u64::from_le_bytes(H4_EXPECT), |_, back| place_stub(hold, back), 2)) != Some(true) {
        return Err("could not hook the request".into());
    }
    // a failed hook takes the ones before it out again the way unload does: the request hook on
    // the game's thread, only where our jump still stands, and a frame's wait before the pages
    // are retired (they were retired at once, and a thread still inside the update stub could
    // have had its page rewritten by the next try)
    let (h4, h3, h2) = (SITES_ALL[3], SITES_ALL[2], SITES_ALL[1]);
    if !crate::vmhook::patch_with(g.base + H3, u64::from_le_bytes(H3_EXPECT), |_, back| hold_stub(eval, hold, end, back), 0) {
        unhook(base, &[h4]);
        return Err("could not hook the update".into());
    }
    // the evaluator hook first: with only it in, nothing changes until a target is set
    if !crate::vmhook::patch_with(g.base + H2, u64::from_le_bytes(H2_EXPECT), |_, back| eval_stub(eval, t, f, back), 0) {
        unhook(base, &[h3, h4]);
        return Err("could not hook the trigger".into());
    }
    if !crate::vmhook::patch_with(g.base + H1, u64::from_le_bytes(H1_EXPECT), |_, back| loop_stub(t, back), 0) {
        unhook(base, &[h2, h3, h4]);
        return Err("could not hook the loop".into());
    }
    SITES.store(g.base, Ordering::SeqCst);
    HOOKED.store(true, Ordering::SeqCst);
    log!("events: launch hooks in");
    Ok(())
}

static SITES: AtomicU64 = AtomicU64::new(0);

/// The instance the last `event start` saw the game make, and its definition (0 = none).
static LAST: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// Read only: the last start's instance, whether the live table still holds it, and its first bytes.
pub(crate) fn last_instance(g: &Game) -> Option<(u64, bool, Vec<u8>)> {
    let (i, k) = (LAST[0].load(Ordering::SeqCst), LAST[1].load(Ordering::SeqCst));
    if i == 0 {
        return None;
    }
    let live = table(&Live, g.base + ACTIVE, 16).is_ok_and(|t| t.iter().any(|s| le64(s, 0) == k && le64(s, 8) == i));
    Some((i, live, Live.bytes(i, 0x60).unwrap_or_default()))
}

/// The number of the condition test that ended the last start's instance (0 = none noted).
pub(crate) fn last_reason() -> Option<u32> {
    Some(LAST[0].load(Ordering::SeqCst)).filter(|&i| i != 0).and_then(|i| Live.u32(i + INST_REASON))
}

/// Unload (and a failed validation): an arming start is called off and the target cleared
/// first, then every site that still holds our jump gets the game's bytes back.
pub fn remove() {
    EPOCH.fetch_add(1, Ordering::SeqCst);
    TARGET.store(0, Ordering::SeqCst);
    END.store(0, Ordering::SeqCst);
    release("unloading");
    if !HOOKED.swap(false, Ordering::SeqCst) {
        return;
    }
    let base = SITES.swap(0, Ordering::SeqCst);
    let left = unhook(base, &SITES_ALL);
    log!("events: launch hooks out{}", if left == 0 { String::new() } else { format!(" ({left} site(s) left alone)") });
}

/// Bumped by `event stop` and unload: a start still arming or waiting for its instance sees it
/// and calls itself off. (`stop` let go of the hold but left the target armed, so a start
/// running on another thread went on, made the instance a moment after the stop and recorded a
/// hold nothing would ever end.)
static EPOCH: AtomicU64 = AtomicU64::new(0);

/// Stops passing the held instance through the update's condition test; the game then treats it
/// like any instance of its own. Returns whether one was held.
pub(crate) fn release(why: &str) -> bool {
    HOLD.store(0, Ordering::SeqCst);
    restore_cooldowns();
    mode_off();
    let _ = crate::nosave::hold_for_event(crate::nosave::EVENT_INSTANCE, false, SAVE_GRACE);
    let h = HELD.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(h) = &h {
        log!("events: hold on instance {:#x} released after {:.1} s: {why}", h.inst, h.since.elapsed().as_secs_f32());
    }
    h.is_some()
}

/// `event stop`: lets go of the hold and has the game end the instance of the last start now (the
/// update's condition test fails for it until it has left the live table, at most END_WAIT, off
/// the caller's thread). Returns whether an instance was let go or is being ended.
pub(crate) fn stop(g: &Game) -> bool {
    // a start still arming is called off (it sees the epoch) and its target disarmed now
    EPOCH.fetch_add(1, Ordering::SeqCst);
    let armed = TARGET.swap(0, Ordering::SeqCst) != 0;
    let def = LAST_DEF.load(Ordering::SeqCst);
    let (inst, key) = (LAST[0].load(Ordering::SeqCst), LAST[1].load(Ordering::SeqCst));
    let let_go = release("event stop") || armed;
    let live = || inst != 0 && table(&Live, g.base + ACTIVE, 16).is_ok_and(|t| t.iter().any(|s| le64(s, 0) == key && le64(s, 8) == inst));
    if def == 0 || !HOOKED.load(Ordering::SeqCst) || !live() {
        return let_go;
    }
    END.store(def, Ordering::SeqCst);
    let g = *g;
    // off the caller's thread (the menu's row runs this too): the game needs a frame or two
    let queued = crate::background(move || {
        let live = || table(&Live, g.base + ACTIVE, 16).is_ok_and(|t| t.iter().any(|s| le64(s, 0) == key && le64(s, 8) == inst));
        let t0 = Instant::now();
        while live() && t0.elapsed() < END_WAIT && crate::nap(Duration::from_millis(50)) {}
        // only our own stop is taken back: a newer stop may have set another definition
        let _ = END.compare_exchange(def, 0, Ordering::SeqCst, Ordering::SeqCst);
        let gone = !live();
        log!("events: stop: instance {inst:#x} {} after {:.1} s", if gone { "ended by the game" } else { "still live (its script holds it)" }, t0.elapsed().as_secs_f32());
        if gone {
            let _ = LAST_DEF.compare_exchange(def, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
    });
    if !queued {
        END.store(0, Ordering::SeqCst);
    }
    let_go || queued
}

/// Why a hold should end now, if it should (pure: the caller reads the game).
pub(crate) fn hold_over(age: Duration, live: bool, away: Option<f32>) -> Option<&'static str> {
    if !live {
        Some("the instance ended")
    } else if age >= HOLD_FOR {
        Some("time is up")
    } else if away.is_some_and(|d| d > HOLD_RANGE) {
        Some("the player left")
    } else {
        None
    }
}

/// Worker tick: ends the hold when it is no longer needed.
pub fn tick(g: &Game) {
    if HOLD.load(Ordering::Relaxed) == 0 {
        return;
    }
    let why = {
        let held = HELD.lock().unwrap_or_else(|p| p.into_inner());
        let Some(h) = held.as_ref() else {
            drop(held);
            // a hold with no instance behind it and no start arming it (a start that died
            // between the two): nothing would ever end it
            if !BUSY.load(Ordering::SeqCst) {
                release("no instance behind the hold");
            }
            return;
        };
        let live = table(&Live, g.base + ACTIVE, 16).is_ok_and(|t| t.iter().any(|s| le64(s, 0) == h.key && le64(s, 8) == h.inst));
        hold_over(h.since.elapsed(), live, h.pos.and_then(|p| me(g).map(|m| dist(m, p))))
    };
    if let Some(why) = why {
        release(why);
    }
}

/// The evaluator's context flags, for the log (bit 16 set means its first test fails).
pub(crate) fn context_flags(g: &Game) -> Option<u64> {
    Live.u64(g.base + CTX_FLAGS)
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn placed(d: &Def) -> bool {
    d.pos[0] != 0.0 || d.pos[1] != 0.0
}

fn me(g: &Game) -> Option<[f32; 3]> {
    crate::game::player_ped(g).ok().and_then(crate::game::world_position)
}

fn id_text(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

fn line(g: &Game, d: &Def, why: Option<How>, here: Option<[f32; 3]>, tr: &[(u64, u64, u32, u8)]) -> String {
    let t = tr.iter().find(|t| t.0 == d.key);
    let cool: Vec<String> = d.ids.iter().map(|i| match cooldown(&Live, g.base, i.0) {
        Ok(Some(u32::MAX)) => format!("{:#x} held", i.0),
        Ok(Some(s)) => format!("{:#x} {s}s", i.0),
        _ => format!("{:#x}", i.0),
    }).collect();
    format!(
        "name {:#x} kind {:#x} mode {} flags {:#x} group {:#x} event {:#x} place {} at {:.0},{:.0},{:.0}{} id {}{} ids [{}] parts {} {} {}",
        d.name, d.kind, d.mode, d.flags, d.group, d.script, d.slot, d.pos[0], d.pos[1], d.pos[2],
        here.filter(|_| placed(d)).map(|p| format!(" ({:.0} m)", dist(p, d.pos))).unwrap_or_default(),
        id_text(&d.id),
        why.map(|w| format!(" by {}", w.word())).unwrap_or_default(),
        cool.join(", "),
        d.parts.len(),
        t.map_or("not tracked".to_string(), |t| format!("tracked (state {} flags {:#x})", t.2, t.3)),
        match active(&Live, g.base, d) {
            Ok(Some(i)) => format!("ACTIVE {i:#x}"),
            Ok(None) => "idle".into(),
            Err(e) => e.into(),
        },
    )
}

/// What `event defs` takes after the word: nothing, `near [m]`, a hex hash, or a program name.
#[derive(Debug, PartialEq)]
pub(crate) enum Pick {
    All,
    Near(f32),
    Hash(u32),
    Name(String),
}

pub(crate) fn parse_pick(w: &[&str]) -> Result<Pick, &'static str> {
    match w {
        [] => Ok(Pick::All),
        ["near"] => Ok(Pick::Near(150.0)),
        ["near", r] => r.parse::<f32>().ok().filter(|r| r.is_finite() && (1.0..=5000.0).contains(r)).map(Pick::Near).ok_or("radius 1 to 5000 m"),
        [x] => match x.strip_prefix("0x").or_else(|| x.strip_prefix("def:0x")).or_else(|| x.strip_prefix("def:")) {
            Some(h) => u32::from_str_radix(h, 16).ok().filter(|&h| h != 0).map(Pick::Hash).ok_or("a hash is 0x and up to 8 hex digits"),
            None => Ok(Pick::Name(x.to_ascii_lowercase())),
        },
        _ => Err("one name, one 0x hash, or: near [metres]"),
    }
}

const SHOWN: usize = 12;

/// `event defs ...`: read only. `hash` is the program hash for a name or a typed hash.
pub(crate) fn report(g: &Game, pick: &Pick, hash: Option<u32>) -> String {
    if let Err(e) = validate(g) {
        return e;
    }
    let all = match registry(&Live, g.base) {
        Ok(v) => v,
        Err(e) => return format!("registry: {e}"),
    };
    let tr = tracked(&Live, g.base).unwrap_or_default();
    let here = me(g);
    let cb = |at| Live.u32(g.base + at).is_some_and(|v| v != 0);
    let head = format!("{} definitions, {} tracked, callbacks state {} activity {}, hooks {}, context flags {:#x}", all.len(), tr.len(), cb(CB_STATE), cb(CB_ACTIVITY), HOOKED.load(Ordering::SeqCst), context_flags(g).unwrap_or(0));
    let far = |d: &Def| here.filter(|_| placed(d)).map_or(f32::MAX, |p| dist(p, d.pos));
    let mut rows: Vec<(f32, &Def, Option<How>)> = match pick {
        Pick::All => {
            let mut modes = [0usize; 16];
            all.iter().for_each(|d| modes[usize::from(d.mode.min(15))] += 1);
            let m: Vec<String> = modes.iter().enumerate().filter(|m| *m.1 != 0).map(|(k, n)| format!("mode {k}: {n}")).collect();
            return format!("{head}; {}; kinds {}", m.join(", "), kinds(&all));
        }
        Pick::Near(r) => {
            let Some(p) = here else { return format!("{head}; no player position") };
            all.iter().filter(|d| placed(d) && dist(p, d.pos) <= *r).map(|d| (dist(p, d.pos), d, None)).collect()
        }
        _ => {
            let Some(h) = hash else { return format!("{head}; no such event") };
            let v: Vec<_> = matches(&all, h).into_iter().map(|(d, w)| (far(d), d, Some(w))).collect();
            if v.is_empty() { all.iter().filter(|d| deep(&Live, d, h)).map(|d| (far(d), d, Some(How::Deep))).collect() } else { v }
        }
    };
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = rows.len();
    // the lines read the cooldown and instance tables: only for the rows that are shown
    let lines: Vec<String> = rows.iter().take(SHOWN).map(|r| line(g, r.1, r.2, here, &tr)).collect();
    for l in &lines {
        log!("events: def {l}");
    }
    let note = if n == 0 && hash.is_some() { crate::eventmap::note() } else { String::new() };
    format!("{head}; {n} match{} (nearest {} in worldsmith.log){}{note}", if n == 1 { "" } else { "es" }, n.min(SHOWN), lines.first().map(|l| format!(": {l}")).unwrap_or_default())
}

/// `event dump 0x<name hash>`: the raw words of the nearest definition with that name and of its
/// components, for working out fields in a live round. Read only; everything goes to the log.
pub(crate) fn dump(g: &Game, name: u32) -> String {
    if let Err(e) = validate(g) {
        return e;
    }
    let all = match registry(&Live, g.base) {
        Ok(v) => v,
        Err(e) => return format!("registry: {e}"),
    };
    let here = me(g);
    let Some(d) = all.iter().filter(|d| d.name == name).min_by(|a, b| {
        let k = |d: &Def| here.filter(|_| placed(d)).map_or(f32::MAX, |p| dist(p, d.pos));
        k(a).total_cmp(&k(b))
    }) else {
        return format!("no definition named {name:#x}");
    };
    let words = |b: &[u8]| b.chunks_exact(4).map(|c| format!("{:08x}", le32(c, 0))).collect::<Vec<_>>().join(" ");
    log!("events: dump {name:#x} at {:#x}: {}", d.at, Live.bytes(d.at, DEF_SIZE).map(|b| words(&b)).unwrap_or_default());
    let (pn, parts) = (Live.u8(d.at + DEF_PARTS_N as u64).unwrap_or(0), Live.u64(d.at + DEF_PARTS as u64).unwrap_or(0));
    for i in 0..u64::from(pn.min(MAX_LIST as u8)) {
        let Some(p) = Live.u64(parts + i * 8) else { break };
        // a component's vtable tells its type apart (image offset), then its first words
        let vt = Live.u64(p).map_or(0, |v| v.wrapping_sub(g.base));
        log!("events: dump {name:#x} part {i} at {p:#x} type {vt:#x}: {}", Live.bytes(p, 0xc0).or_else(|| Live.bytes(p, 0x40)).map(|b| words(&b)).unwrap_or_default());
    }
    format!("{name:#x}: {} component(s) dumped to worldsmith.log", pn)
}

/// The most common kind hashes with their counts, to tell the content kinds apart in a live round.
pub(crate) fn kinds(all: &[Def]) -> String {
    let mut k: Vec<(u32, usize)> = Vec::new();
    for d in all {
        match k.iter_mut().find(|k| k.0 == d.kind) {
            Some(e) => e.1 += 1,
            None => k.push((d.kind, 1)),
        }
    }
    k.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    k.iter().take(10).map(|k| format!("{:#x}: {}", k.0, k.1)).collect::<Vec<_>>().join(", ")
}

/// The definitions of a program, nearest first (unplaced ones last).
fn find(g: &Game, hash: u32) -> Result<Vec<(Def, How)>, String> {
    let here = me(g);
    let all = registry(&Live, g.base).map_err(|e| format!("registry: {e}"))?;
    let mut v: Vec<(Def, How)> = matches(&all, hash).into_iter().map(|(d, w)| (d.clone(), w)).collect();
    if v.is_empty() {
        v = all.into_iter().filter(|d| deep(&Live, d, hash)).map(|d| (d, How::Deep)).collect();
    }
    v.sort_by(|a, b| {
        let k = |d: &Def| here.filter(|_| placed(d)).map_or(f32::MAX, |p| dist(p, d.pos));
        k(&a.0).total_cmp(&k(&b.0))
    });
    Ok(v)
}

/// Beyond this the player is moved to the definition first, so the event is in view when it starts.
const NEAR: f32 = 120.0;
/// How far before a far definition the player is put: off the point, with the point in view.
const STANDOFF: f32 = 80.0;
const ARMED: Duration = Duration::from_secs(12);

/// `event start`: one definition of the program (the nearest, or the `nth` of the list
/// `event defs <name>` prints), launched by the game's own loop. `name` is only for the reply.
/// Read only: how many loaded definitions launch each event (by the hash of the event's name).
pub(crate) fn scripts(g: &Game) -> Option<std::collections::HashMap<u32, u32>> {
    validate(g).ok()?;
    let mut out = std::collections::HashMap::new();
    for s in table(&Live, g.base + REG, 16).ok()? {
        let at = le64(&s, 8);
        if let Some(e) = Some(at).filter(|&a| ptr_ok(a) && a & 15 == 0).and_then(|a| Live.u32(a + DEF_SCRIPT as u64)).filter(|&e| e != 0) {
            *out.entry(e).or_insert(0) += 1;
        }
    }
    Some(out)
}

/// Read only: the events with a definition within `r` metres of the player.
pub(crate) fn scripts_near(g: &Game, r: f32) -> Vec<u32> {
    let (Some(p), Ok(all)) = (me(g), registry(&Live, g.base)) else { return Vec::new() };
    let mut v: Vec<u32> = all.iter().filter(|d| d.script != 0 && placed(d) && dist(p, d.pos) <= r).map(|d| d.script).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// `event scene [metres]`: what stands around the held event's point (or the player): people and
/// vehicles, how many of them a script owns, and their state. For checking an event without a
/// picture (the scripts own what an event places; traffic and passers by are not script owned).
pub(crate) fn scene(g: &Game, r: f32, around: Option<[f32; 2]>) -> String {
    use crate::scriptthread::{handle_of, native};
    let Ok(ped) = crate::game::player_ped(g) else { return "no player".into() };
    let Some(here) = crate::game::world_position(ped) else { return "no player".into() };
    let held = HELD.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|h| h.pos);
    let held = around.map(|a| [a[0], a[1], here[2]]).or(held);
    let at = held.unwrap_or(here);
    let peds = crate::people::peds_near(g, ped, at, r);
    let cars = crate::spawn::vehicles_near(g, [at[0], at[1]], r);
    let mine = crate::vehx::my_vehicle(g);
    let base = g.base;
    let rows = crate::scriptthread::call(move || {
        let yes = |id: u64, h: [u64; 2]| native(id, &h).is_some_and(|v| v[0] & 0xff != 0);
        let hp = |h: [u64; 2]| native(0x158C_3F08_7DC9_7878, &h).map_or(-1, |v| v[0] as u32 as i32);
        let d = |e: u64| crate::game::world_position(e).map_or(-1.0, |q| (q[0] - at[0]).hypot(q[1] - at[1]));
        let p: Vec<(f32, bool, bool, bool, bool, i32)> = peds
            .iter()
            .map(|&e| {
                let h = handle_of(base, e);
                (d(e), yes(0xB24B_442E_EC7E_6F09, h), yes(0x18AF_B445_82A4_E077, h), native(0xE2DA_35F4_6685_4298, &[h[0], h[1], 0, 0]).is_some_and(|v| v[0] & 0xff != 0), yes(0x31DA_83C1_E428_3C8E, h), hp(h))
            })
            .collect();
        let c: Vec<(f32, bool, bool, f32, f32, String)> = cars
            .iter()
            .filter(|&&e| Some(e) != mine)
            .map(|&e| {
                let h = handle_of(base, e);
                let model = crate::garage::model_name(e).unwrap_or_else(|| format!("{:#x}", crate::mem::read::<u64>(e + 0x20).and_then(|m| crate::mem::read::<u32>(m + 0x68)).unwrap_or(0)));
                let speed = native(0x5ACC_207E_0494_5AEF, &h).map_or(-1.0, |v| f32::from_bits(v[0] as u32));
                (d(e), yes(0xB24B_442E_EC7E_6F09, h), yes(0x31DA_83C1_E428_3C8E, h), hp(h) as f32, speed, model)
            })
            .collect();
        (p, c)
    });
    let Some((p, c)) = rows else { return "script thread busy".into() };
    let mut own: Vec<(f32, String)> = p.iter().filter(|x| x.1).map(|x| (x.0, format!("ped {:.0} m hp {}{}{}{}", x.0, x.5, if x.2 { " dead" } else { "" }, if x.3 { " in a vehicle" } else { "" }, if x.4 { " on fire" } else { "" }))).collect();
    // every script owned vehicle, and any vehicle a third of the way in that is damaged or burning
    own.extend(c.iter().filter(|x| x.1 || (x.0 < r / 3.0 && (x.3 < 900.0 || x.2))).map(|x| (x.0, format!("{}{} {:.0} m hp {:.0} speed {:.0}{}", if x.1 { "" } else { "(not owned) " }, x.5, x.0, x.3, x.4, if x.2 { " on fire" } else { "" }))));
    own.sort_by(|a, b| a.0.total_cmp(&b.0));
    let out = format!(
        "scene {:.0} m around {:.0}, {:.0} ({}, you {:.0} m away): people {} (script owned {}, dead {}, on fire {}), vehicles {} (script owned {}, hp under 900: {}, on fire {}); script owned or damaged near the point: {}",
        r,
        at[0],
        at[1],
        if around.is_some() { "the point given" } else if held.is_some() { "the held event's point" } else { "you" },
        dist(here, at),
        p.len(),
        p.iter().filter(|x| x.1).count(),
        p.iter().filter(|x| x.2).count(),
        p.iter().filter(|x| x.4).count(),
        c.len(),
        c.iter().filter(|x| x.1).count(),
        c.iter().filter(|x| (0.0..900.0).contains(&x.3)).count(),
        c.iter().filter(|x| x.2).count(),
        if own.is_empty() { "none".into() } else { own.iter().take(24).map(|o| o.1.clone()).collect::<Vec<_>>().join("; ") }
    );
    log!("events: {out}");
    out
}

/// `travel`: whether the player may be moved to a definition that is further than NEAR; without
/// it only a definition within `reach` metres is started.
pub(crate) fn start(g: &Game, name: &str, hash: u32, nth: usize, force: bool, travel: Option<f32>) -> Result<String, String> {
    validate(g)?;
    crate::randevents::mission_guard(name, force)?;
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("another event start is still waiting".into());
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            TARGET.store(0, Ordering::SeqCst);
            // any way out without a held instance (an error, a stop, a panic in between) lets go
            // of the hold and puts lifted cooldowns back: a hold set before the instance existed
            // was left behind by a panic, with nothing to end it
            let held = HELD.lock().unwrap_or_else(|p| p.into_inner()).is_some();
            if !held && HOLD.swap(0, Ordering::SeqCst) != 0 {
                restore_cooldowns();
            }
            // no instance held: the save guard this start put up goes down after the grace
            if !held {
                mode_off();
                let _ = crate::nosave::hold_for_event(crate::nosave::EVENT_INSTANCE, false, SAVE_GRACE);
            }
            BUSY.store(false, Ordering::SeqCst);
        }
    }
    let _done = Done;
    let epoch = EPOCH.load(Ordering::SeqCst);
    let called_off = || EPOCH.load(Ordering::SeqCst) != epoch;
    for (what, at) in [("state", CB_STATE), ("activity", CB_ACTIVITY)] {
        if Live.u32(g.base + at).is_none_or(|v| v == 0) {
            return Err(format!("the game's scripts have not registered their {what} callback (not in free roam yet?)"));
        }
    }
    let found = find(g, hash)?;
    let Some((d, why)) = found.get(nth).cloned() else {
        return Err(match found.len() {
            0 => format!("{name}: none of its definitions is loaded here; go near one first (`event tp {name}`, then `event defs near`){}", crate::eventmap::note()),
            n => format!("{name}: only {n} definition(s) loaded"),
        });
    };
    if let Some(i) = active(&Live, g.base, &d).map_err(|e| e.to_string())? {
        return Err(format!("{name}: already active (instance {i:#x})"));
    }
    // saves are blocked while the event is held: without the save hooks nothing is started
    if !crate::nosave::install() {
        return Err(format!("{name}: {}", crate::lang::tr("not done: the save blocker could not be installed, so nothing was changed")));
    }
    let mut moved = String::new();
    if let Some(reach) = travel {
        if placed(&d) && me(g).is_none_or(|p| dist(p, d.pos) > reach) {
            return Err(format!("{name}: no start point within {reach:.0} m"));
        }
    } else if placed(&d) && me(g).is_none_or(|p| dist(p, d.pos) > NEAR) {
        crate::randevents::remember_here(g);
        moved = format!("{}; {}; ", crate::teleports::to_point_short(g, d.pos, STANDOFF, name), crate::randevents::back_note());
        if !crate::nap(Duration::from_secs(3)) {
            return Err("unloading".into());
        }
    }
    // the move may have reloaded the area: only a definition that still reads the same is armed
    let now = find(g, hash)?.into_iter().find(|n| n.0.id == d.id).map(|n| n.0).ok_or_else(|| format!("{moved}{name}: its definition was unloaded by the move; try again"))?;
    let is_tracked = || tracked(&Live, g.base).map(|t| t.iter().any(|t| t.0 == now.key)).map_err(|e| e.to_string());
    let world_point = !is_tracked()?;
    install(g)?;
    release("a new start");
    if called_off() {
        return Err(format!("{moved}{name}: stopped before it was armed"));
    }
    // a mode no game script switches on (they use 1, 4 and 7) is switched on even when the
    // definition still reads tracked: an entry left from the last held start goes at the next
    // refresh, and the trigger loop then never reached it (live round 25, every second start)
    if world_point || !matches!(now.mode, 0 | 1 | 4 | 7) {
        // a world point: the game tracks those only for the modes its scripts switch on. The
        // mode goes on first so the game's feeder makes the entry (kept until the event is let
        // go); an entry made by hand is the fallback
        mode_on(now.mode);
        let t = Instant::now();
        while !is_tracked()? && t.elapsed() < MODE_WAIT && crate::nap(Duration::from_millis(100)) {}
        if !is_tracked()? {
            track(g, &now).map_err(|e| format!("{moved}{name}: {e}"))?;
            if !is_tracked()? {
                return Err(format!("{moved}{name}: the definition is loaded but could not be tracked"));
            }
        }
    }
    // game saves blocked from before the instance exists until it is let go (release)
    crate::nosave::hold_for_event(crate::nosave::EVENT_INSTANCE, true, 0).map_err(|e| format!("{moved}{name}: {e}"))?;
    // an `event stop` of this definition still waiting for its last instance to go must not end
    // the new one
    let _ = END.compare_exchange(now.at, 0, Ordering::SeqCst, Ordering::SeqCst);
    if force {
        lift_cooldowns(g, &now);
    }
    FIRED.store(0, Ordering::SeqCst);
    // held from before the instance exists: its first update already tests the conditions again
    HOLD.store(now.at, Ordering::SeqCst);
    TARGET.store(now.at, Ordering::SeqCst);
    let t0 = Instant::now();
    #[allow(clippy::missing_spin_loop)] // nap() sleeps 50 ms a turn
    while FIRED.load(Ordering::SeqCst) == 0 && !called_off() && t0.elapsed() < ARMED && crate::nap(Duration::from_millis(50)) {}
    TARGET.store(0, Ordering::SeqCst);
    let tag = format!("{moved}{name} (name {:#x}, event {:#x} place {}, mode {}, by {})", now.name, now.script, now.slot, now.mode, why.word());
    if FIRED.load(Ordering::SeqCst) == 0 {
        // (Done lets go of the hold and puts the cooldowns back)
        return Err(if called_off() { format!("{tag}: stopped before the trigger loop reached it (nothing was changed)") } else { format!("{tag}: the trigger loop did not reach it in {} s (nothing was changed)", ARMED.as_secs()) });
    }
    let t1 = Instant::now();
    LAST[0].store(0, Ordering::SeqCst);
    let mut inst = None;
    while inst.is_none() && !called_off() && t1.elapsed() < Duration::from_secs(3) {
        inst = active(&Live, g.base, &now).ok().flatten();
        if inst.is_none() && !crate::nap(Duration::from_millis(100)) {
            break;
        }
    }
    if called_off() {
        // `event stop` (or unload) came while the game made the instance: no hold is kept, and
        // an instance that did appear is ended like any stopped one
        HOLD.store(0, Ordering::SeqCst);
        restore_cooldowns();
        if let Some(i) = active(&Live, g.base, &now).ok().flatten() {
            LAST_DEF.store(now.at, Ordering::SeqCst);
            LAST[1].store(now.key, Ordering::SeqCst);
            LAST[0].store(i, Ordering::SeqCst);
            if !crate::stopping() {
                stop(g);
            }
        }
        return Err(format!("{tag}: stopped while the game made it"));
    }
    match inst {
        Some(i) => {
            LAST_DEF.store(now.at, Ordering::SeqCst);
            LAST[1].store(now.key, Ordering::SeqCst);
            LAST[0].store(i, Ordering::SeqCst);
            *HELD.lock().unwrap_or_else(|p| p.into_inner()) = Some(Held { since: Instant::now(), key: now.key, inst: i, pos: placed(&now).then_some(now.pos) });
            if called_off() {
                // a stop between the check above and the line before: it found nothing to let go
                release("event stop");
            }
        }
        None => {
            HOLD.store(0, Ordering::SeqCst);
            restore_cooldowns();
        }
    }
    Ok(match inst {
        Some(i) => format!("{tag}: the game made instance {i:#x} after {:.1} s", t0.elapsed().as_secs_f32()),
        None => format!("{tag}: conditions forced after {:.1} s but no instance (spawn gate refused, or it ended at once)", t0.elapsed().as_secs_f32()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Sparse fake memory: blocks by start address.
    #[derive(Default)]
    struct Fake(BTreeMap<u64, Vec<u8>>);

    impl Fake {
        fn put(&mut self, at: u64, b: &[u8]) {
            self.0.insert(at, b.to_vec());
        }
    }

    impl Mem for Fake {
        fn bytes(&self, at: u64, len: usize) -> Option<Vec<u8>> {
            let (start, b) = self.0.range(..=at).next_back()?;
            let o = (at - start) as usize;
            b.get(o..o + len).map(<[u8]>::to_vec)
        }
    }

    fn group(slot: usize, items: &[(usize, Vec<u8>)]) -> Vec<u8> {
        let mut g = vec![0x80u8; 16];
        g.resize(16 + 16 * slot, 0);
        for (i, s) in items {
            g[*i] = s[0] & 0x7f;
            g[16 + i * slot..16 + (i + 1) * slot].copy_from_slice(s);
        }
        g
    }

    fn head(groups: u32, used: u32, data: u64) -> Vec<u8> {
        [groups.to_le_bytes().to_vec(), used.to_le_bytes().to_vec(), data.to_le_bytes().to_vec()].concat()
    }

    fn slot16(key: u64, val: u64) -> Vec<u8> {
        [key.to_le_bytes(), val.to_le_bytes()].concat()
    }

    const BASE: u64 = 0x7ff6_0000_0000;
    const DEF_AT: u64 = 0x2_0000_1000;
    const KEY: u64 = 0x1122_3344_5566_7788;

    fn def_bytes(name: u32, mode: u8, ids: u64, n: u32, parts: u64, pn: u16) -> Vec<u8> {
        let mut b = vec![0u8; DEF_SIZE];
        b[0..16].copy_from_slice(&[7; 16]);
        b[DEF_NAME..DEF_NAME + 4].copy_from_slice(&name.to_le_bytes());
        b[DEF_KIND..DEF_KIND + 4].copy_from_slice(&0x9258_e032u32.to_le_bytes());
        b[DEF_MODE] = mode;
        b[DEF_FLAGS..DEF_FLAGS + 4].copy_from_slice(&0x40u32.to_le_bytes());
        for (i, v) in [100.0f32, -200.0, 5.0].iter().enumerate() {
            b[DEF_POS + i * 4..DEF_POS + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[DEF_IDS_N..DEF_IDS_N + 4].copy_from_slice(&n.to_le_bytes());
        b[DEF_IDS..DEF_IDS + 8].copy_from_slice(&ids.to_le_bytes());
        b[DEF_PARTS..DEF_PARTS + 8].copy_from_slice(&parts.to_le_bytes());
        b[DEF_PARTS_N..DEF_PARTS_N + 2].copy_from_slice(&pn.to_le_bytes());
        b
    }

    fn world() -> Fake {
        let mut m = Fake::default();
        let (groups, ids, parts, part) = (0x2_0000_4000u64, 0x2_0000_2000u64, 0x2_0000_2800u64, 0x2_0000_3000u64);
        m.put(BASE + REG, &head(2, 1, groups));
        m.put(groups, &[group(16, &[]), group(16, &[(5, slot16(KEY, DEF_AT))])].concat());
        m.put(DEF_AT, &def_bytes(0xaaaa_0001, 2, ids, 2, parts, 1));
        m.put(ids, &[0x6853_100bu32.to_le_bytes().to_vec(), vec![2, 1, 0, 0], 0x1234_5678u32.to_le_bytes().to_vec(), vec![1, 0, 0, 0]].concat());
        m.put(parts, &part.to_le_bytes());
        let mut p = vec![0u8; PART_READ];
        p[0x14..0x18].copy_from_slice(&0xbb95_99e4u32.to_le_bytes());
        m.put(part, &p);
        m
    }

    #[test]
    fn a_table_gives_its_used_slots_and_refuses_anything_else() {
        let m = world();
        let s = table(&m, BASE + REG, 16).unwrap();
        assert_eq!(s, vec![slot16(KEY, DEF_AT)]);
        let mut e = Fake::default();
        e.put(0x1000, &head(0, 0, 0));
        assert_eq!(table(&e, 0x1000, 16), Ok(Vec::new()), "an empty table is fine");
        for bad in [head(3, 0, 0x2_0000_4000), head(2, 99, 0x2_0000_4000), head(2, 1, 0x2_0000_4008), head(2, 1, 0x40), head(0x8000, 1, 0x2_0000_4000)] {
            let mut f = Fake::default();
            f.put(0x1000, &bad);
            assert_eq!(table(&f, 0x1000, 16), Err("table head is not a table"), "{bad:02x?}");
        }
        assert_eq!(table(&Fake::default(), 0x1000, 16), Err("table head unreadable"));
        let mut f = Fake::default();
        f.put(0x1000, &head(1, 1, 0x2_0000_4000));
        assert_eq!(table(&f, 0x1000, 16), Err("table group unreadable"));
        let mut g = group(16, &[(0, slot16(KEY, DEF_AT))]);
        g[0] = 0x11; // not the key's low 7 bits
        f.put(0x2_0000_4000, &g);
        assert_eq!(table(&f, 0x1000, 16), Err("table layout not recognised"));
    }

    #[test]
    fn a_definition_is_read_and_tied_to_programs_three_ways() {
        let m = world();
        let v = registry(&m, BASE).unwrap();
        assert_eq!(v.len(), 1);
        let d = &v[0];
        assert_eq!((d.at, d.key, d.name, d.kind, d.mode, d.flags), (DEF_AT, KEY, 0xaaaa_0001, 0x9258_e032, 2, 0x40));
        assert_eq!(d.pos, [100.0, -200.0, 5.0]);
        assert_eq!(d.ids, vec![(0x6853_100b, 2, 1), (0x1234_5678, 1, 0)]);
        assert_eq!(how(d, 0xaaaa_0001), Some(How::Name));
        assert_eq!(how(d, 0x6853_100b), Some(How::Cooldown));
        assert_eq!(how(d, 0xbb95_99e4), Some(How::Part));
        assert_eq!(how(d, 0xdead_beef), None);
        assert_eq!(how(d, 0), None, "zero fills every unused word");
    }

    #[test]
    fn a_program_named_only_in_a_components_sub_items_is_found_by_the_deep_search() {
        let mut m = world();
        let (part, sub) = (0x2_0000_3000u64, 0x2_0000_5000u64);
        let mut p = vec![0u8; PART_READ];
        p[0x20..0x28].copy_from_slice(&sub.to_le_bytes());
        m.put(part, &p);
        let mut b = vec![0u8; DEEP_REF];
        b[0x4c..0x50].copy_from_slice(&0xf6a7_7e46u32.to_le_bytes());
        m.put(sub, &b);
        let d = registry(&m, BASE).unwrap().remove(0);
        assert_eq!(how(&d, 0xf6a7_7e46), None);
        assert!(deep(&m, &d, 0xf6a7_7e46));
        assert!(!deep(&m, &d, 0x1111_2222));
    }

    #[test]
    fn a_broken_definition_is_skipped() {
        let mut m = Fake::default();
        m.put(DEF_AT, &def_bytes(1, 1, 0, 0, 0, 0));
        assert!(def(&m, KEY, DEF_AT).is_some());
        assert!(def(&m, KEY, DEF_AT + 8).is_none(), "not aligned");
        assert!(def(&m, KEY, 0x40).is_none(), "not a pointer");
        for (what, b) in [("too many ids", def_bytes(1, 1, 0x2_0000_2000, 65, 0, 0)), ("id list not a pointer", def_bytes(1, 1, 0x33, 2, 0, 0)), ("too many parts", def_bytes(1, 1, 0, 0, 0x2_0000_2000, 65)), ("list unreadable", def_bytes(1, 1, 0x2_0000_2000, 2, 0, 0))] {
            m.put(DEF_AT, &b);
            assert!(def(&m, KEY, DEF_AT).is_none(), "{what}");
        }
        let mut b = def_bytes(1, 1, 0, 0, 0, 0);
        b[0..16].fill(0);
        m.put(DEF_AT, &b);
        assert!(def(&m, KEY, DEF_AT).is_none(), "no id");
        let mut b = def_bytes(1, 1, 0, 0, 0, 0);
        b[DEF_POS..DEF_POS + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        m.put(DEF_AT, &b);
        assert!(def(&m, KEY, DEF_AT).is_none(), "position not a number");
    }

    #[test]
    fn pools_tracked_entries_and_live_instances() {
        let mut m = world();
        let (pool_at, items, flags, inst) = (0x2_0001_0000u64, 0x2_0001_1000u64, 0x2_0001_2000u64, 0x2_0002_0000u64);
        let mut h = vec![0u8; 0x38];
        h[0..8].copy_from_slice(&items.to_le_bytes());
        h[8..12].copy_from_slice(&0x18u32.to_le_bytes());
        h[12..16].copy_from_slice(&3u32.to_le_bytes());
        h[0x28..0x30].copy_from_slice(&flags.to_le_bytes());
        h[0x30..0x34].copy_from_slice(&0x80u32.to_le_bytes());
        m.put(pool_at, &h);
        m.put(flags, &[0x81u32.to_le_bytes(), 0x01u32.to_le_bytes(), 0x80u32.to_le_bytes()].concat());
        let mut e = vec![0u8; 0x48];
        e[0x30..0x38].copy_from_slice(&KEY.to_le_bytes());
        e[0x3c..0x40].copy_from_slice(&5u32.to_le_bytes());
        e[0x40] = 1;
        m.put(items, &e);
        assert_eq!(pool(&m, pool_at), Ok(vec![items, items + 0x30]));
        m.put(BASE + TRACKED, &pool_at.to_le_bytes());
        assert_eq!(tracked(&m, BASE).unwrap(), vec![(0, items, 0, 0), (KEY, items + 0x30, 5, 1)]);
        h[12..16].copy_from_slice(&0x4_0001u32.to_le_bytes());
        m.put(pool_at, &h);
        assert_eq!(pool(&m, pool_at), Err("pool head is not a pool"));

        let d = registry(&m, BASE).unwrap().remove(0);
        m.put(BASE + ACTIVE, &head(0, 0, 0));
        assert_eq!(active(&m, BASE, &d), Ok(None));
        m.put(BASE + ACTIVE, &head(1, 1, 0x2_0003_0000));
        m.put(0x2_0003_0000, &group(16, &[(9, slot16(KEY, inst))]));
        m.put(inst, &[vec![0u8; 8], vec![7u8; 16]].concat());
        assert_eq!(active(&m, BASE, &d), Ok(Some(inst)));
        m.put(inst, &[vec![0u8; 8], vec![8u8; 16]].concat());
        assert_eq!(active(&m, BASE, &d), Ok(None), "another id under the same key is not ours");
    }

    #[test]
    fn cooldowns_read_against_the_game_clock() {
        let mut m = Fake::default();
        m.put(BASE + CLOCK, &100_000u32.to_le_bytes());
        m.put(BASE + COOL, &head(1, 3, 0x2_0000_4000));
        let s = |id: u32, end: u32| [id.to_le_bytes(), end.to_le_bytes()].concat();
        m.put(0x2_0000_4000, &group(8, &[(0, s(0x10, 190_000)), (1, s(0x11, 99_000)), (2, s(0x12, u32::MAX))]));
        assert_eq!(cooldown(&m, BASE, 0x10), Ok(Some(90)));
        assert_eq!(cooldown(&m, BASE, 0x11), Ok(None), "run out");
        assert_eq!(cooldown(&m, BASE, 0x12), Ok(Some(u32::MAX)), "held until lifted");
        assert_eq!(cooldown(&m, BASE, 0x13), Ok(None));
    }

    fn build() -> Fake {
        let mut m = Fake::default();
        const HEAD: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
        for at in [LOOP, TRIGGER, CREATE] {
            m.put(BASE + at, &HEAD);
        }
        m.put(BASE + EVAL, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60, 0x8b]);
        m.put(BASE + TRACK, &TRACK_HEAD);
        m.put(BASE + H1, &H1_EXPECT);
        m.put(BASE + H2, &H2_EXPECT);
        m.put(BASE + H3, &H3_EXPECT);
        m.put(BASE + H4, &H4_EXPECT);
        for (ins, len, disp_at, want) in [(0x00D5_FCDAu64, 7u64, 3u64, TRACKED), (0x00D5_FD96, 7, 3, REG), (0x00D5_FDB2, 7, 3, REG + 8), (0x00D5_FE63, 7, 2, CB_ACTIVITY), (0x01B9_BA1C, 7, 2, CB_STATE), (0x01B9_BA57, 6, 2, ACTIVE)] {
            let mut b = vec![0u8; len as usize];
            b[disp_at as usize..disp_at as usize + 4].copy_from_slice(&((want as i64 - (ins + len) as i64) as i32).to_le_bytes());
            m.put(BASE + ins, &b);
        }
        m
    }

    #[test]
    fn only_the_known_build_passes() {
        let m = build();
        assert_eq!(check_build(&m, BASE), Ok(()));
        // the real site bytes call the evaluator: the displacement in H2_EXPECT is the build's own
        assert_eq!(rip_target(&m, BASE, H2, 5, 1), Some(EVAL));
        let mut other = build();
        other.put(BASE + H1, &[0x41, 0x80, 0x7f, 0x28, 0x01, 0x75, 0x22, 0x83]);
        assert!(check_build(&other, BASE).unwrap_err().contains("loop site"));
        let mut other = build();
        other.put(BASE + 0x00D5_FD96, &[0x44, 0x8b, 0x05, 0, 0, 0, 0]);
        assert!(check_build(&other, BASE).unwrap_err().contains("registry size"));
        let mut other = build();
        other.put(BASE + H2, &[0xe8, 0x14, 0xc1, 0x72, 0x02, 0x41, 0x80, 0x3e]);
        assert!(check_build(&other, BASE).unwrap_err().contains("trigger site"));
        assert_eq!(rip_target(&m, BASE, H3, 5, 1), Some(EVAL));
        let mut other = build();
        other.put(BASE + H3, &[0xe8, 0x21, 0xd3, 0x72, 0x02, 0x45, 0x8b, 0x67]);
        assert!(check_build(&other, BASE).unwrap_err().contains("update site"));
        assert!(check_build(&Fake::default(), BASE).is_err(), "unreadable image");
    }

    #[test]
    fn stubs_are_the_bytes_we_reviewed() {
        let l = loop_stub(0x1111_2222_3333_4444, 0x5555_6666_7777_8888);
        assert_eq!(l.len(), 10 + 3 + 2 + 5 + 14 + 2 + 14);
        assert_eq!(&l[0..2], &[0x49, 0xbb]);
        assert_eq!(&l[2..10], &0x1111_2222_3333_4444u64.to_le_bytes());
        // the je lands on `cmp eax, eax`
        let je = 13;
        assert_eq!(l[je], 0x74);
        assert_eq!(&l[je + 2 + l[je + 1] as usize..][..2], &[0x39, 0xc0]);
        // the not-forced path runs the site's own compare, then both paths go back
        assert_eq!(&l[15..20], &H1_EXPECT[..5]);
        assert_eq!(&l[20..26], &[0xff, 0x25, 0, 0, 0, 0]);
        assert_eq!(&l[26..34], &0x5555_6666_7777_8888u64.to_le_bytes());
        assert_eq!(&l[l.len() - 8..], &0x5555_6666_7777_8888u64.to_le_bytes());

        let e = eval_stub(0xaaaa_0000_0000_0001, 0xbbbb_0000_0000_0002, 0xcccc_0000_0000_0003, 0xdddd_0000_0000_0004);
        assert_eq!(&e[0..12], &[0x48, 0xb8, 1, 0, 0, 0, 0, 0, 0xaa, 0xaa, 0xff, 0xd0]);
        let jne = 12 + 10 + 3;
        assert_eq!(e[jne], 0x75);
        let out = jne + 2 + e[jne + 1] as usize;
        assert_eq!(&e[out..out + 6], &[0xff, 0x25, 0, 0, 0, 0], "the jne lands on the jump back");
        assert_eq!(&e[out + 6..], &0xdddd_0000_0000_0004u64.to_le_bytes());
        // between: disarm, result = 1, entry flag bit 1, count
        assert_eq!(&e[jne + 2..jne + 9], &[0x49, 0xc7, 0x03, 0, 0, 0, 0]);
        assert_eq!(&e[jne + 9..jne + 13], &[0x41, 0xc6, 0x06, 0x01]);
        assert_eq!(&e[jne + 13..jne + 17], &[0x80, 0x4e, 0x10, 0x02]);
        assert_eq!(&e[out - 4..out], &[0xf0, 0x41, 0xff, 0x03]);
        assert!(e.len() < 0x100 && l.len() < 0x100);

        let h = hold_stub(0xaaaa_0000_0000_0001, 0xbbbb_0000_0000_0002, 0xcccc_0000_0000_0003, 0xdddd_0000_0000_0004);
        assert_eq!(&h[0..12], &[0x48, 0xb8, 1, 0, 0, 0, 0, 0, 0xaa, 0xaa, 0xff, 0xd0]);
        assert_eq!(&h[12..22], &[0x49, 0xbb, 2, 0, 0, 0, 0, 0, 0xbb, 0xbb]);
        assert_eq!(&h[22..25], &[0x49, 0x3b, 0x1b], "cmp rbx, [r11]");
        assert_eq!(h[25], 0x75);
        let ending = 27 + h[26] as usize;
        // held: result = 1, no failed test, then over the stop part
        assert_eq!(&h[27..39], &[0x41, 0xc6, 0x07, 0x01, 0x41, 0xc7, 0x47, 0x04, 0, 0, 0, 0]);
        assert_eq!(h[39], 0xeb);
        let out = 41 + h[40] as usize;
        assert_eq!(ending, 41, "the first jne lands on the stop part");
        // being stopped: result = 0, the failed test's number
        assert_eq!(&h[41..51], &[0x49, 0xbb, 3, 0, 0, 0, 0, 0, 0xcc, 0xcc]);
        assert_eq!(&h[51..54], &[0x49, 0x3b, 0x1b]);
        assert_eq!(h[54], 0x75);
        assert_eq!(56 + h[55] as usize, out, "both ways out meet at the jump back");
        assert_eq!(&h[56..out], &[0x41, 0xc6, 0x07, 0x00, 0x41, 0xc7, 0x47, 0x04, END_TEST, 0, 0, 0]);
        assert_eq!(&h[out..out + 6], &[0xff, 0x25, 0, 0, 0, 0]);
        assert_eq!(&h[out + 6..], &0xdddd_0000_0000_0004u64.to_le_bytes());
    }

    #[test]
    fn the_tracked_pool_is_left_room() {
        assert!(pool_has_room(4096, 1521, 1600));
        assert!(!pool_has_room(4096, 4096 - TRACK_MARGIN, 1600), "the margin");
        assert!(!pool_has_room(4096, 1521, 0x00ff_fffe), "no free slot");
        assert!(!pool_has_room(0, 0, 0));
        assert!(!pool_has_room(u32::MAX, 0, 0), "not a pool");
    }

    #[test]
    fn a_hold_ends_when_it_is_no_longer_needed() {
        let s = Duration::from_secs;
        assert_eq!(hold_over(s(1), true, Some(10.0)), None);
        assert_eq!(hold_over(s(300), true, None), None, "a definition without a place, minutes in");
        assert_eq!(hold_over(s(1), false, Some(10.0)), Some("the instance ended"));
        assert_eq!(hold_over(HOLD_FOR, true, Some(10.0)), Some("time is up"));
        assert_eq!(hold_over(s(1), true, Some(HOLD_RANGE + 1.0)), Some("the player left"));
    }

    #[test]
    fn picks_parse() {
        assert_eq!(parse_pick(&[]), Ok(Pick::All));
        assert_eq!(parse_pick(&["near"]), Ok(Pick::Near(150.0)));
        assert_eq!(parse_pick(&["near", "400"]), Ok(Pick::Near(400.0)));
        assert!(parse_pick(&["near", "0"]).is_err());
        assert!(parse_pick(&["near", "nan"]).is_err());
        assert_eq!(parse_pick(&["0x6853100B"]), Ok(Pick::Hash(0x6853_100b)));
        assert_eq!(parse_pick(&["def:0x10"]), Ok(Pick::Hash(0x10)));
        assert_eq!(parse_pick(&["def:ff"]), Ok(Pick::Hash(0xff)));
        assert!(parse_pick(&["0x"]).is_err());
        assert!(parse_pick(&["0x0"]).is_err());
        assert!(parse_pick(&["0x123456789"]).is_err());
        assert_eq!(parse_pick(&["YardSale"]), Ok(Pick::Name("yardsale".into())));
        assert!(parse_pick(&["a", "b"]).is_err());
    }

    #[test]
    fn an_event_named_unlike_its_program_is_still_found_without_the_table() {
        let d = registry(&world(), BASE).unwrap().remove(0);
        let h = crate::randevents::program_hash("atmmugging");
        // launches the variant event, named like the program: tied by the event with the table,
        // by its name without it, and found either way
        let v = Def { script: crate::randevents::joaat("atmmuggingemergent"), name: h, ids: Vec::new(), ..d.clone() };
        let other = Def { script: crate::randevents::joaat("yardsale"), name: 0x55, ids: Vec::new(), ..d.clone() };
        let want = if crate::eventmap::ids(h).contains(&v.script) { How::Script } else { How::Name };
        if !crate::eventmap::loaded() {
            assert_eq!(want, How::Name);
        }
        assert_eq!(how(&v, h), Some(want));
        let all = [other, v.clone()];
        let m = matches(&all, h);
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].0, m[0].1), (&v, want));
    }

    #[test]
    fn kinds_are_counted_most_common_first() {
        let m = world();
        let d = registry(&m, BASE).unwrap().remove(0);
        let other = Def { kind: 5, ..d.clone() };
        assert_eq!(kinds(&[other.clone(), d.clone(), d.clone()]), "0x9258e032: 2, 0x5: 1");
        assert_eq!(kinds(&[]), "");
    }

    /// The tests that set or read the launch statics, one at a time.
    static GLOBALS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_site_is_put_back_only_where_our_jump_stands() {
        assert_eq!(site_state(H1_EXPECT, H1_EXPECT, 0), Site::Game);
        let ours = |e: [u8; 8], nops: usize| {
            let mut b = e;
            b[0] = 0xe9;
            b[1..5].copy_from_slice(&0x1234_5678u32.to_le_bytes());
            b[5..5 + nops].fill(0x90);
            b
        };
        assert_eq!(site_state(ours(H2_EXPECT, 0), H2_EXPECT, 0), Site::Ours);
        assert_eq!(site_state(ours(H4_EXPECT, 2), H4_EXPECT, 2), Site::Ours);
        // the request hook without its two nops, another hook's call, or other code: left alone
        assert_eq!(site_state(ours(H4_EXPECT, 0), H4_EXPECT, 2), Site::Foreign);
        let mut call = ours(H3_EXPECT, 0);
        call[0] = 0xe8;
        assert_eq!(site_state(call, H3_EXPECT, 0), Site::Foreign);
        let mut tail = ours(H3_EXPECT, 0);
        tail[7] ^= 1;
        assert_eq!(site_state(tail, H3_EXPECT, 0), Site::Foreign);
        assert_eq!(site_state([0xcc; 8], H1_EXPECT, 0), Site::Foreign);
        // every site the hooks use is in the list unload walks, the request hook with its nops
        assert_eq!(SITES_ALL.iter().map(|s| (s.0, s.2)).collect::<Vec<_>>(), [(H1, 0), (H2, 0), (H3, 0), (H4, 2)]);
    }

    #[test]
    fn forced_start_cooldowns_go_back_exactly() {
        // slots {address, id, expiry}: 0x10 still holds our write, 0x11 the game has set again,
        // 0x12 the game has dropped; 0x13 is a slot of another id that holds the same value
        let slots = [(0x100, 0x10, 5000), (0x108, 0x11, 9000), (0x110, 0x13, 5000)];
        let lifted = [(0x10, 60_000, 5000), (0x11, 70_000, 5000), (0x12, u32::MAX, 5000)];
        assert_eq!(restore_plan(&slots, &lifted), [(0x100, 60_000)]);
        // a cooldown held until the game lifts it gets that back too
        assert_eq!(restore_plan(&[(0x200, 0x12, 5000)], &lifted), [(0x200, u32::MAX)]);
        assert!(restore_plan(&[], &lifted).is_empty());
        // a second lift of an id (a late job) replaces its note; others are kept
        let mut l = (0, Vec::new());
        note_lifted(&mut l, 7, &[(0x10, 60_000, 5000), (0x11, 70_000, 5000)]);
        note_lifted(&mut l, 7, &[(0x10, 80_000, 6000)]);
        assert_eq!(l, (7, vec![(0x10, 80_000, 6000), (0x11, 70_000, 5000)]));
    }

    #[test]
    fn stop_disarms_and_calls_off_a_start() {
        let _one = GLOBALS.lock().unwrap_or_else(|p| p.into_inner());
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        let e = EPOCH.load(Ordering::SeqCst);
        TARGET.store(0x2_0000_1000, Ordering::SeqCst);
        assert!(stop(&g), "an armed start counts as stopped");
        assert_eq!(TARGET.load(Ordering::SeqCst), 0, "the target is disarmed at once");
        assert_ne!(EPOCH.load(Ordering::SeqCst), e, "a start waiting on another thread sees the stop");
        assert!(!stop(&g), "nothing left to stop");
    }

    #[test]
    fn a_hold_with_nothing_behind_it_is_let_go() {
        let _one = GLOBALS.lock().unwrap_or_else(|p| p.into_inner());
        let g = crate::locate::Game { base: 0, build: &crate::build::BUILDS[0] };
        // a start still arming: its hold stays
        BUSY.store(true, Ordering::SeqCst);
        HOLD.store(0x2_0000_1000, Ordering::SeqCst);
        tick(&g);
        assert_eq!(HOLD.load(Ordering::SeqCst), 0x2_0000_1000);
        // no start, no instance (a start that died in between): let go on the next tick
        BUSY.store(false, Ordering::SeqCst);
        tick(&g);
        assert_eq!(HOLD.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn nothing_is_armed_or_hooked_at_rest() {
        let _one = GLOBALS.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(TARGET.load(Ordering::SeqCst), 0);
        assert_eq!(HOLD.load(Ordering::SeqCst), 0);
        assert!(!release("test"));
        assert!(!HOOKED.load(Ordering::SeqCst));
        remove();
        assert!(!HOOKED.load(Ordering::SeqCst));
    }
}
