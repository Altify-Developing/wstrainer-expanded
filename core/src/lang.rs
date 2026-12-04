
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Lang {
    pub code: &'static str,
    pub name: &'static str,
    pub font: &'static str,
    pub strings: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/lang_data.rs"));

static CUR: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ENGLISH: Cell<bool> = const { Cell::new(false) };
}

fn cur() -> Option<&'static Lang> {
    if ENGLISH.with(Cell::get) { None } else { CUR.load(Ordering::Relaxed).checked_sub(1).and_then(|k| LANGS.get(k)) }
}

pub fn tr(s: &'static str) -> &'static str {
    cur().and_then(|l| l.strings.binary_search_by_key(&s, |e| e.0).ok().map(|i| l.strings[i].1)).unwrap_or(s)
}

pub fn english<R>(f: impl FnOnce() -> R) -> R {
    ENGLISH.with(|e| {
        let was = e.replace(true);
        let r = f();
        e.set(was);
        r
    })
}

pub fn active() -> bool {
    cur().is_some()
}

pub fn font(default: &'static str) -> &'static str {
    cur().map(|l| l.font).filter(|f| !f.is_empty()).unwrap_or(default)
}

pub fn name() -> &'static str {
    cur().map_or("English", |l| l.name)
}

pub fn code() -> &'static str {
    cur().map_or("en", |l| l.code)
}

pub fn set_code(code: &str) {
    CUR.store(LANGS.iter().position(|l| l.code.eq_ignore_ascii_case(code)).map_or(0, |k| k + 1), Ordering::Relaxed);
}

pub fn slider() -> (usize, usize) {
    (CUR.load(Ordering::Relaxed), LANGS.len() + 1)
}

pub fn step(fwd: bool) -> String {
    let n = LANGS.len() + 1;
    let k = CUR.load(Ordering::Relaxed);
    CUR.store(if fwd { (k + 1) % n } else { (k + n - 1) % n }, Ordering::Relaxed);
    format!("{}: {}", tr("Language"), name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baked_languages_are_searchable() {
        for l in LANGS {
            assert!(!l.name.is_empty() && !l.code.is_empty());
            assert!(l.strings.windows(2).all(|w| w[0].0 < w[1].0), "{}: keys not sorted", l.code);
        }
        assert_eq!(tr("Language"), "Language");
        if !LANGS.is_empty() {
            set_code(LANGS[0].code);
            let (k, v) = LANGS[0].strings.first().copied().unwrap_or(("Language", "Language"));
            assert_eq!(tr(k), v);
            assert_eq!(english(|| tr(k)), k);
            set_code("en");
        }
    }
}
