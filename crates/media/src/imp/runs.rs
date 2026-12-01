//! Runs of numbered pictures: time-lapses and image sequences.
use super::stills::is_image;
use pn_base::numbered::Numbered;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Numbers that may be missing inside a run (a picture that was not written, or was taken out); more and it is another run.
const HOLE: i64 = 10;

fn members(n: &Numbered) -> Vec<(i64, PathBuf)> {
    n.members().into_iter().map(|k| (k, n.path(k))).collect()
}
/// All members of the run around a file, or of a name with a pattern ("DSC_%04d.NEF"), by number; None when it is no run.
pub fn around(p: &Path) -> Option<Vec<(i64, PathBuf)>> {
    if !p.exists() {
        return Numbered::pattern(p).map(|n| members(&n)).filter(|m| !m.is_empty());
    }
    let (n, k) = Numbered::of(p)?;
    let m = members(&n);
    let at = m.binary_search_by_key(&k, |x| x.0).ok()?;
    let (mut a, mut b) = (at, at);
    while a > 0 && m[a].0 - m[a - 1].0 <= HOLE + 1 {
        a -= 1
    }
    while b + 1 < m.len() && m[b + 1].0 - m[b].0 <= HOLE + 1 {
        b += 1
    }
    (b > a).then(|| m[a..=b].to_vec())
}
/// The first picture of the run that a file, or a name with a pattern, belongs to.
pub fn run_of(p: &Path) -> Option<PathBuf> {
    if !is_image(p) {
        return None;
    }
    around(p)?.into_iter().next().map(|x| x.1)
}
/// Pictures among `files` that belong together by their names: for every run its members in order, at least two. A run is what `around` finds
/// for its first member, but only of the files that are given.
pub fn runs(files: &[PathBuf]) -> Vec<Vec<PathBuf>> {
    let mut sets: HashMap<(PathBuf, String, String, usize), BTreeMap<i64, PathBuf>> = HashMap::new();
    for f in files.iter().filter(|f| is_image(f)) {
        let Some((Numbered { dir, prefix, digits, ext }, k)) = Numbered::of(f) else { continue };
        // zero-padded names of one width belong together, others by their numbers alone
        let padded = f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n[prefix.len()..].starts_with('0'));
        let width = if padded { digits } else { 0 };
        sets.entry((dir, prefix, ext, width)).or_default().insert(k, f.clone());
    }
    // 0998, 0999, 1000: the same width, whether padded or not
    let keys: Vec<_> = sets.keys().filter(|k| k.3 > 0).cloned().collect();
    for k in keys {
        let plain = (k.0.clone(), k.1.clone(), k.2.clone(), 0);
        let Some(top) = sets.get(&k).and_then(|s| s.keys().next_back().copied()) else { continue };
        let Some(more) = sets.get_mut(&plain) else { continue };
        let next: Vec<i64> = more.keys().copied().filter(|n| *n > top && n.to_string().len() >= k.3).collect();
        let moved: Vec<(i64, PathBuf)> = next.into_iter().filter_map(|n| more.remove(&n).map(|p| (n, p))).collect();
        if let Some(s) = sets.get_mut(&k) {
            s.extend(moved)
        }
    }
    let mut out: Vec<Vec<PathBuf>> = vec![];
    for (_, s) in sets {
        let mut run: Vec<(i64, PathBuf)> = vec![];
        for (k, p) in s {
            if run.last().is_some_and(|l| k - l.0 > HOLE + 1) {
                out.push(std::mem::take(&mut run).into_iter().map(|x| x.1).collect());
            }
            run.push((k, p));
        }
        out.push(run.into_iter().map(|x| x.1).collect());
    }
    out.retain(|r| r.len() > 1);
    out.sort();
    out
}
/// "12, 40–43": places in a run as the numbers of its files.
pub fn spans(gaps: &[i64], first: i64) -> String {
    let mut v: Vec<(i64, i64)> = vec![];
    for g in gaps {
        match v.last_mut() {
            Some(l) if l.1 + 1 == *g => l.1 = *g,
            _ => v.push((*g, *g)),
        }
    }
    let one = |(a, b): &(i64, i64)| if a == b { format!("{}", a + first) } else { format!("{}–{}", a + first, b + first) };
    v.iter().map(one).collect::<Vec<_>>().join(", ")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_that_belong_together() {
        let f = |n: &str| PathBuf::from(format!("/a/{n}"));
        let mut v: Vec<PathBuf> = (95..=105).map(|i| f(&format!("DSC_{i:04}.NEF"))).collect();
        v.extend((95..=105).map(|i| f(&format!("DSC_{i:04}.JPG"))));
        v.extend([f("DSC_0200.NEF"), f("DSC_0203.NEF"), f("alone_0001.NEF"), f("notes.txt"), f("plain.jpg")]);
        v.extend((8..=11).map(|i| f(&format!("f{i}.tif"))));
        v.extend([998, 999, 1000, 1001].map(|i| f(&format!("g{i:03}.png"))));
        v.remove(3);
        let r = runs(&v);
        let shape: Vec<(String, usize)> = r.iter().map(|r| (r[0].file_name().unwrap().to_string_lossy().into_owned(), r.len())).collect();
        let want = [("DSC_0095.JPG", 11), ("DSC_0095.NEF", 10), ("DSC_0200.NEF", 2), ("f8.tif", 4), ("g998.png", 4)];
        assert_eq!(shape, want.map(|(a, n)| (a.to_string(), n)));
        assert_eq!(spans(&[3, 7, 8, 9], 95), "98, 102–104");
    }
}
