//! Names as they are spoken: "分割" is found by "fenge". The system takes long to get ready for a text and little for what is in it, so a text is asked
//! for once in a process, and many that are wanted together are asked for as one.
use super::ct;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

static KNOWN: LazyLock<Mutex<HashMap<Box<str>, Arc<str>>>> = LazyLock::new(Mutex::default);
const MANY: usize = 50_000;
thread_local! {
    /// What was asked for and is not known, while somebody asks for many (`together`).
    static ASKED: RefCell<Option<HashSet<Box<str>>>> = const { RefCell::new(None) };
}
/// Latin transcription without diacritics ("分割" → "fen ge").
pub fn to_latin(text: &str) -> Arc<str> {
    if text.is_ascii() {
        return text.into();
    }
    if let Some(l) = KNOWN.lock().get(text) {
        return l.clone();
    }
    let noted = ASKED.with_borrow_mut(|a| {
        let many = a.is_some();
        if let Some(a) = a {
            a.insert(text.into());
        }
        many
    });
    if noted {
        return "".into();
    }
    let l: Arc<str> = ct::to_latin(text).into();
    keep([(text.into(), l.clone())]);
    l
}
fn keep(v: impl IntoIterator<Item = (Box<str>, Arc<str>)>) {
    let mut g = KNOWN.lock();
    if g.len() > MANY {
        g.clear()
    }
    g.extend(v)
}
/// These are going to be wanted.
pub fn ahead<'a>(texts: impl IntoIterator<Item = &'a str>) {
    let mut missing: Vec<&str> = {
        let g = KNOWN.lock();
        texts.into_iter().filter(|t| !t.is_ascii() && !g.contains_key(*t)).collect()
    };
    missing.sort_unstable();
    missing.dedup();
    // nothing in a line depends on what stands in others, so each is one of the whole
    let (whole, odd): (Vec<&str>, Vec<&str>) = missing.into_iter().partition(|t| !t.chars().any(|c| c.is_control() && c != '\n'));
    let mut lines: Vec<&str> = whole.iter().flat_map(|t| t.split('\n')).filter(|l| !l.is_ascii()).collect();
    lines.sort_unstable();
    lines.dedup();
    let mut of: HashMap<&str, String> = HashMap::with_capacity(lines.len());
    for part in lines.chunks(512) {
        let all = ct::to_latin(&part.join("\n"));
        let v: Vec<&str> = all.split('\n').collect();
        if v.len() == part.len() {
            of.extend(part.iter().zip(v).map(|(l, x)| (*l, x.to_string())))
        } else {
            of.extend(part.iter().map(|l| (*l, ct::to_latin(l))))
        }
    }
    let line = |l: &str| of.get(l).map_or_else(|| l.to_string(), String::clone);
    keep(whole.iter().map(|t| (Box::from(*t), Arc::from(t.split('\n').map(line).collect::<Vec<_>>().join("\n")))));
    keep(odd.iter().map(|t| (Box::from(*t), Arc::from(ct::to_latin(t)))));
}
/// What `f` makes; the names that it asks for are asked for as one. (It is called a second time when there were new ones.)
pub fn together<T>(f: impl Fn() -> T) -> T {
    if ASKED.with_borrow(Option::is_some) {
        return f();
    }
    // (also when it does not return: nobody is answered with nothing after it)
    struct Asking;
    impl Drop for Asking {
        fn drop(&mut self) {
            ASKED.take();
        }
    }
    let asking = Asking;
    ASKED.set(Some(HashSet::new()));
    let v = f();
    let new = ASKED.take().unwrap_or_default();
    drop(asking);
    if new.is_empty() {
        return v;
    }
    ahead(new.iter().map(|t| &**t));
    f()
}
#[cfg(test)]
mod tests {
    use super::*;
    const NAMES: [&str; 12] =
        ["分割片段", "曝光", "Make compound clip", "V1 轨道", "输出色彩空间 (HDR)", "重复", "乐器，人声", "字幕 “双语”", "日本語テキスト", "Größe", "한국어", "　全角　空格"];
    /// What many are asked for together is what each is asked for alone, whatever stands beside it.
    #[test]
    fn together_is_one_by_one() {
        let alone: Vec<String> = NAMES.iter().map(|n| ct::to_latin(n)).collect();
        ahead(NAMES);
        assert!(NAMES.iter().zip(&alone).all(|(n, l)| *to_latin(n) == **l), "{alone:?}");
        assert_eq!(&*to_latin("分割片段"), "fen ge pian duan");
        for t in ["第一行\n第二行", "字幕\n\nsubtitle\n“双语”\n", "一\t二\r\n三"] {
            ahead([t]);
            assert_eq!(*to_latin(t), *ct::to_latin(t), "{t:?}");
        }
    }
    #[test]
    fn asked_for_as_one() {
        let calls = std::cell::Cell::new(0);
        let f = || {
            calls.set(calls.get() + 1);
            ["只在这里一", "只在这里二"].map(|n| to_latin(n).to_string())
        };
        assert_eq!((together(f), calls.get()), (["zhi zai zhe li yi", "zhi zai zhe li er"].map(String::from), 2));
        // known by then, also to those who ask for one
        assert_eq!((together(f)[0].as_str(), calls.get()), ("zhi zai zhe li yi", 3));
        assert_eq!(&*to_latin("只在这里二"), "zhi zai zhe li er");
        let failed = std::panic::catch_unwind(|| together(|| -> () { panic!("test") }));
        assert!(failed.is_err() && &*to_latin("只在这里三") == "zhi zai zhe li san");
    }
}
