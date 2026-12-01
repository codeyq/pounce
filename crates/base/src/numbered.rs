//! Files of a folder that a camera or a program numbered one after the other.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// A file name split around its number.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Numbered {
    pub dir: PathBuf,
    pub prefix: String,
    /// The number has at least so many digits.
    pub digits: usize,
    pub ext: String,
}
impl Numbered {
    /// "shot.%04d.exr" / "shot.####.exr".
    pub fn pattern(p: &Path) -> Option<Numbered> {
        let name = p.file_name()?.to_str()?;
        let dir = p.parent()?.to_path_buf();
        if let Some(i) = name.find('%') {
            let rest = &name[i + 1..];
            let d = rest.find('d')?;
            let n = if d == 0 { 1 } else { rest[..d].trim_start_matches('0').parse::<usize>().ok().or_else(|| (d == 1).then_some(1))? };
            return Some(Numbered { dir, prefix: name[..i].into(), digits: n, ext: rest[d + 1..].into() });
        }
        let i = name.find('#')?;
        let n = name[i..].bytes().take_while(|c| *c == b'#').count();
        Some(Numbered { dir, prefix: name[..i].into(), digits: n, ext: name[i + n..].into() })
    }
    /// Of a concrete file, with its number.
    pub fn of(p: &Path) -> Option<(Numbered, i64)> {
        let name = p.file_name()?.to_str()?;
        let dot = name.rfind('.')?;
        let stem = &name[..dot];
        let n = stem.bytes().rev().take_while(u8::is_ascii_digit).count();
        if n == 0 || n > 10 {
            return None;
        }
        let k = stem[stem.len() - n..].parse().ok()?;
        Some((Numbered { dir: p.parent()?.to_path_buf(), prefix: stem[..stem.len() - n].into(), digits: n, ext: name[dot..].into() }, k))
    }
    /// Of a file, or of a pattern that is the name of no file.
    pub fn any(p: &Path) -> Option<Numbered> {
        match Numbered::pattern(p).filter(|_| !p.exists()) {
            Some(n) => Some(n),
            None => Numbered::of(p).map(|x| x.0),
        }
    }
    pub fn name(&self, k: i64) -> String {
        format!("{}{k:0w$}{}", self.prefix, self.ext, w = self.digits)
    }
    pub fn path(&self, k: i64) -> PathBuf {
        self.dir.join(self.name(k))
    }
    /// Whether a file of this number lies there.
    pub fn has(&self, k: i64) -> bool {
        self.path(k).is_file()
    }
    /// All numbers that lie there, in order.
    pub fn members(&self) -> Vec<i64> {
        let dir = if self.dir.as_os_str().is_empty() { Path::new(".") } else { &self.dir };
        let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
        let mut v: Vec<i64> = rd
            .flatten()
            .filter_map(|e| {
                let f = e.file_name();
                let mid = f.to_str()?.strip_prefix(&self.prefix)?.strip_suffix(&self.ext)?;
                // zero-padded to the width, or longer once the number outgrows it
                let ok = !mid.is_empty() && mid.bytes().all(|c| c.is_ascii_digit()) && (mid.len() == self.digits || (mid.len() > self.digits && !mid.starts_with('0')));
                ok.then(|| mid.parse().ok())?
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}
/// The stretch of `v` (in order) around `k` that has no hole of more than `hole` numbers.
pub fn around(v: &[i64], k: i64, hole: i64) -> &[i64] {
    let Ok(at) = v.binary_search(&k) else { return &[] };
    let (mut a, mut b) = (at, at);
    while a > 0 && v[a] - v[a - 1] <= hole + 1 {
        a -= 1
    }
    while b + 1 < v.len() && v[b + 1] - v[b] <= hole + 1 {
        b += 1
    }
    &v[a..=b]
}
/// The stretches of `v` (in order) that have no hole of more than `hole` numbers.
pub fn stretches(v: &[i64], hole: i64) -> Vec<&[i64]> {
    v.chunk_by(|a, b| b - a <= hole + 1).collect()
}
/// Files that are numbered together, with their numbers in order. 0998, 0999 and 1000 are; 8, 9 and 10 are; 08 and 9 are not.
pub fn groups(files: &[PathBuf]) -> Vec<(Numbered, BTreeMap<i64, PathBuf>)> {
    type Key = (PathBuf, String, String);
    let mut sets: HashMap<Key, Vec<(usize, i64, PathBuf, bool)>> = HashMap::new();
    for f in files {
        let Some((n, k)) = Numbered::of(f) else { continue };
        let led = n.digits > 1 && k < 10i64.pow(n.digits as u32 - 1);
        sets.entry((n.dir, n.prefix, n.ext)).or_default().push((n.digits, k, f.clone(), led));
    }
    let mut out: BTreeMap<Numbered, BTreeMap<i64, PathBuf>> = BTreeMap::new();
    for ((dir, prefix, ext), v) in sets {
        // widths to which somebody padded
        let mut widths: Vec<usize> = v.iter().filter(|x| x.3).map(|x| x.0).collect();
        widths.sort_unstable();
        for (len, k, f, _) in v {
            let digits = widths.iter().rev().find(|w| **w <= len).copied().unwrap_or(1);
            out.entry(Numbered { dir: dir.clone(), prefix: prefix.clone(), digits, ext: ext.clone() }).or_default().insert(k, f);
        }
    }
    out.into_iter().collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        let n = Numbered::pattern(Path::new("/a/shot.%04d.exr")).unwrap();
        assert_eq!((n.prefix.as_str(), n.digits, n.ext.as_str()), ("shot.", 4, ".exr"));
        assert_eq!(n.path(12), Path::new("/a/shot.0012.exr"));
        let n = Numbered::pattern(Path::new("/a/x_####.png")).unwrap();
        assert_eq!((n.prefix.as_str(), n.digits, n.ext.as_str()), ("x_", 4, ".png"));
        assert_eq!(Numbered::pattern(Path::new("/a/f%d.tif")).unwrap().digits, 1);
        assert!(Numbered::pattern(Path::new("/a/100%.png")).is_none() && Numbered::pattern(Path::new("/a/plain.png")).is_none());
        let (n, k) = Numbered::of(Path::new("/a/shot.0042.exr")).unwrap();
        assert_eq!((n.prefix.as_str(), n.digits, k), ("shot.", 4, 42));
        assert!(Numbered::of(Path::new("/a/plain.exr")).is_none());
        assert_eq!(n.name(12345), "shot.12345.exr");
    }
    #[test]
    fn what_is_numbered_together() {
        let f = |n: &str| PathBuf::from(format!("/a/{n}"));
        let mut v: Vec<PathBuf> = (95..=105).map(|i| f(&format!("DSC_{i:04}.NEF"))).collect();
        v.extend((95..=105).map(|i| f(&format!("DSC_{i:04}.JPG"))));
        v.extend([f("DSC_0200.NEF"), f("notes.txt"), f("plain.jpg")]);
        v.extend((8..=11).map(|i| f(&format!("f{i}.tif"))));
        v.extend([998, 999, 1000, 1001].map(|i| f(&format!("g{i:03}.png"))));
        v.extend(["h08.png", "h09.png", "h10.png", "h100.png"].map(f));
        let g = groups(&v);
        let shape: Vec<(String, usize, usize)> = g.iter().map(|(n, v)| (n.name(*v.keys().next().unwrap()), n.digits, v.len())).collect();
        let want = [("DSC_0095.JPG", 4, 11), ("DSC_0095.NEF", 4, 12), ("f8.tif", 1, 4), ("g998.png", 1, 4), ("h08.png", 2, 4)];
        assert_eq!(shape, want.map(|(a, w, n)| (a.to_string(), w, n)));
        for (n, v) in &g {
            assert!(v.iter().all(|(k, p)| n.path(*k) == *p), "{n:?} {v:?}");
        }
    }
    #[test]
    fn holes() {
        let v = [1, 2, 3, 5, 6, 20, 21];
        assert_eq!(around(&v, 2, 0), [1, 2, 3]);
        assert_eq!(around(&v, 6, 1), [1, 2, 3, 5, 6]);
        assert!(around(&v, 4, 5).is_empty());
        assert_eq!(stretches(&v, 0), [&v[..3], &v[3..5], &v[5..]]);
        assert_eq!(stretches(&v, 13).len(), 1);
    }
}
