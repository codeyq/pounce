//! What belongs to a recording by its name: what cameras write beside it, and its further pieces. A name is that of one recording: whoever copies gives all of it
//! one name, and never one under which something of another recording lies, which would be read as its own (another colour space, another camera).
use crate::files::{BESIDE, EntryKind, kind_of};
use crate::ingest::Item;
use pn_base::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What follows a recording under a longer name: Sony's C0001M01.XML, C0001T01.JPG, C0001S03.MP4, and proxies.
pub(crate) fn base(stem: &str) -> Option<&str> {
    if let Some(b) = stem.strip_suffix("_Proxy") {
        return Some(b);
    }
    let k = stem.len().checked_sub(3).filter(|k| stem.is_char_boundary(*k))?;
    let (b, r) = stem.split_at(k);
    (!b.is_empty() && r.starts_with(['M', 'T', 'S']) && r[1..].bytes().all(|c| c.is_ascii_digit())).then_some(b)
}
pub(crate) fn medium(p: &Path) -> bool {
    matches!(kind_of(&p.to_string_lossy()), EntryKind::Video | EntryKind::Audio | EntryKind::Image)
}
/// A file of this name in the folder of a recording is taken for a part of it, or for it.
pub fn belongs(stem: &str, name: &str) -> bool {
    let (stem, its) = (stem.to_lowercase(), file_stem(name));
    let known = kind_of(name) != EntryKind::Other || BESIDE.contains(&&*file_ext(name));
    // (file systems do not tell "m01" from "M01")
    let upper = its.to_uppercase();
    known && (its.to_lowercase() == stem || base(its).is_some_and(|b| b.to_lowercase() == stem) || base(&upper).is_some_and(|b| b.to_lowercase() == stem))
}
/// The name of a file of a recording when the recording is called something else.
pub fn under(stem: &str, name: &str, new: &str) -> String {
    let its = file_stem(name);
    let more = its.get(..stem.len()).filter(|h| h.to_lowercase() == stem.to_lowercase()).map_or("", |h| &its[h.len()..]);
    format!("{new}{more}{}", Path::new(name).extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy())))
}
/// Names that are in a folder.
#[derive(Clone, Debug, Default)]
pub struct Taken(BTreeSet<String>);
/// What every way of writing a name has in common: file systems do not tell "A" from "a", nor a letter with its accent in one sign from the same in two.
pub(crate) fn alike(name: &str) -> String {
    sys::nfc(&sys::nfc(name).to_lowercase()).into_owned()
}
impl Taken {
    pub fn insert(&mut self, name: &str) -> bool {
        self.0.insert(alike(name))
    }
    pub fn has(&self, name: &str) -> bool {
        self.0.contains(&alike(name))
    }
    /// Those that would be taken for something of a recording.
    pub fn of(&self, stem: &str) -> impl Iterator<Item = &str> {
        let s = alike(stem);
        let stem = s.clone();
        self.0.range(s.clone()..).take_while(move |n| n.starts_with(&s)).map(|n| &**n).filter(move |n| belongs(&stem, n))
    }
    /// The first name that nothing has, and all of `names` (the first is the recording, the others lie beside it) under it.
    pub fn together(&mut self, names: &[String]) -> Vec<String> {
        let Some(first) = names.first() else { return vec![] };
        let stem = file_stem(first).to_string();
        let mut n = 1;
        loop {
            let s = if n == 1 { stem.clone() } else { format!("{stem} {n}") };
            let v: Vec<String> = names.iter().map(|x| under(&stem, x, &s)).collect();
            if !v.iter().any(|x| self.has(x)) && self.of(&s).next().is_none() {
                v.iter().for_each(|x| drop(self.insert(x)));
                return v;
            }
            n += 1;
        }
    }
}
pub(crate) type Key = (PathBuf, String);
/// Files of a plan that are one recording.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Recording {
    /// Its folder and its name there (of the first piece).
    pub key: Key,
    /// What has that name and can be played or looked at; of several pieces those of all of them, the first piece first.
    pub own: Vec<usize>,
    /// With what lies beside it.
    pub all: Vec<usize>,
    /// It consists of several files, which belong together by their names.
    pub several: bool,
}
pub(crate) fn key(f: &Path) -> Key {
    (f.parent().map(Path::to_path_buf).unwrap_or_default(), file_stem(&f.to_string_lossy()).to_string())
}
/// The recordings among files, in the order of their first files. `others`: further pieces of the recording that a file begins.
pub(crate) fn recordings(items: &[Item], others: &dyn Fn(&Path) -> Vec<PathBuf>) -> Vec<Recording> {
    let stems: HashSet<Key> = items.iter().filter(|i| medium(&i.from)).map(|i| key(&i.from)).collect();
    // the recording that a file belongs to
    let of = |f: &Path| -> Option<Key> {
        let k = key(f);
        if let Some(b) = base(&k.1) {
            let near = |d: &Path| stems.contains(&(d.to_path_buf(), b.to_string())).then(|| (d.to_path_buf(), b.to_string()));
            let above = k.0.parent().map(Path::to_path_buf).unwrap_or_default();
            let beside = || stems.iter().filter(|s| s.1 == b && s.0.parent() == Some(&above) && s.0 != k.0).min().cloned();
            if let Some(x) = near(&k.0).or_else(beside) {
                return Some(x);
            }
        }
        if stems.contains(&k) {
            return Some(k);
        }
        // GoPro: GX010034.MP4 and GL010034.LRV
        let gx = (k.0.clone(), format!("GX{}", k.1.strip_prefix("GL")?));
        stems.contains(&gx).then_some(gx)
    };
    let mut out: Vec<Recording> = vec![];
    let mut at: HashMap<Key, usize> = HashMap::new();
    for (n, i) in items.iter().enumerate() {
        let Some(k) = of(&i.from) else { continue };
        let r = *at.entry(k.clone()).or_insert_with(|| {
            out.push(Recording { key: k.clone(), own: vec![], all: vec![], several: false });
            out.len() - 1
        });
        out[r].all.push(n);
        if key(&i.from) == k && medium(&i.from) {
            out[r].own.push(n)
        }
    }
    // the pieces of one recording are one
    let place: HashMap<&Path, usize> = items.iter().enumerate().map(|(n, i)| (&*i.from, n)).collect();
    let mut gone = vec![false; out.len()];
    for r in 0..out.len() {
        if gone[r] {
            continue;
        }
        let more: Vec<PathBuf> = out[r].own.iter().flat_map(|n| others(&items[*n].from)).collect();
        out[r].several |= !more.is_empty();
        for f in more {
            let Some(n) = place.get(&*f) else { continue };
            let Some(q) = (0..out.len()).find(|q| *q != r && !gone[*q] && out[*q].all.contains(n)) else { continue };
            let (own, all) = (std::mem::take(&mut out[q].own), std::mem::take(&mut out[q].all));
            out[r].own.extend(own);
            out[r].all.extend(all);
            gone[q] = true;
        }
        out[r].all.sort();
    }
    let mut n = 0;
    out.retain(|r| {
        n += 1;
        !gone[n - 1] && !r.own.is_empty()
    });
    out.sort_by_key(|r| r.all[0]);
    out
}
impl Recording {
    /// Where its files come to lie under its n-th name. One of several files keeps the names by which they belong together, in a folder of its own.
    pub fn places(&self, items: &[Item], folder: &Path, n: usize) -> Vec<(usize, PathBuf)> {
        if n < 2 {
            return self.all.iter().map(|i| (*i, items[*i].to.clone())).collect();
        }
        if self.several {
            let inside = |to: &Path| to.strip_prefix(folder).map(Path::to_path_buf).unwrap_or_else(|_| to.file_name().unwrap_or_default().into());
            return self.all.iter().map(|i| (*i, folder.join(n.to_string()).join(inside(&items[*i].to)))).collect();
        }
        let stem = self.stem(items);
        let name = |to: &Path| under(&stem, &to.file_name().unwrap_or_default().to_string_lossy(), &format!("{stem} {n}"));
        self.all.iter().map(|i| (*i, items[*i].to.with_file_name(name(&items[*i].to)))).collect()
    }
    /// What its copy is called.
    pub fn stem(&self, items: &[Item]) -> String {
        file_stem(&items[self.own[0]].to.to_string_lossy()).to_string()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_taken_for_something_of_a_recording() {
        for (n, is) in [
            ("C0001.MP4", true), ("c0001.mov", true), ("C0001M01.XML", true), ("C0001m01.xml", true), ("C0001.SRT", true), ("C0001_Proxy.MOV", true), ("C0001T01.JPG", true),
            ("C00012.MP4", false), ("C0001 2.MP4", false), ("C0001 2M01.XML", false), ("C0001.txt", false), ("C0001M01 2.XML", false), ("XC0001.MP4", false),
        ] {
            assert_eq!(belongs("C0001", n), is, "{n}");
        }
        assert_eq!(under("C0001", "C0001M01.XML", "S_001 2"), "S_001 2M01.XML");
        assert_eq!(under("GX010034", "GL010034.LRV", "take"), "take.LRV");
        // letters of several bytes
        assert_eq!((under("片段", "片段M01.XML", "新"), under("片段一", "片.XML", "新")), ("新M01.XML".to_string(), "新.XML".to_string()));
        assert!(belongs("片段", "片段M01.XML") && !belongs("片", "片段.MP4"));
    }
    #[test]
    fn names_are_given_together() {
        let mut t = Taken::default();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        t.insert("a001.MOV");
        assert_eq!(t.together(&s(&["A001.mov", "A001.xml"])), s(&["A001 2.mov", "A001 2.xml"]));
        // something of another recording lies under the name, and no recording
        t.insert("B001M01.XML");
        assert_eq!(t.together(&s(&["B001.MP4"])), s(&["B001 2.MP4"]));
        assert_eq!(t.together(&s(&["B001.MP4", "B001M01.XML"])), s(&["B001 3.MP4", "B001 3M01.XML"]));
        assert_eq!(t.together(&s(&["C.MP4", "CM01.XML"])), s(&["C.MP4", "CM01.XML"]));
    }
}
