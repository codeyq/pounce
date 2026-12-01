//! Pictures with numbers in their names: which of the files that are imported are stills, and which are the pictures of a sequence.
use pn_base::numbered::{self, Numbered};
use pn_model::{Numbered as Asked, Pictures};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Missing numbers that do not end a sequence: what is missing is said of it.
pub const HOLE: i64 = 10;

/// One item to be.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    /// Of a sequence its first picture.
    pub path: PathBuf,
    pub pictures: Pictures,
}
#[derive(Debug, Default)]
pub struct Taken {
    pub take: Vec<Take>,
    /// Files that were to be a sequence, and why they are none.
    pub failed: Vec<(String, String)>,
    /// Stills that look like the pictures of one: their first, their last, how many.
    pub alike: Vec<(String, String, usize, String)>,
    /// Stills that were to be a sequence, and why they are none: the name ends in no number (true), or stands alone.
    pub single: Vec<(String, bool)>,
    /// Names of files that have another name, under which they are taken: this one, that one.
    pub same: Vec<(String, String)>,
}
/// What a file is, whatever its name.
type FileId = (u64, u64);
fn id(p: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
}
/// So many numbers in a row may be meant as a sequence.
const ROW: usize = 8;
fn image(p: &Path) -> bool {
    pn_media::is_image(p)
}
/// The numbers that lie in the folder of a file, as a group that it is part of.
fn neighbours(f: &Path) -> Option<(Numbered, Vec<i64>)> {
    let (n, _) = Numbered::of(f)?;
    let dir = if n.dir.as_os_str().is_empty() { Path::new(".") } else { &n.dir };
    let names = std::fs::read_dir(dir).ok()?.flatten().filter(|e| {
        let name = e.file_name();
        name.to_str().and_then(|x| x.strip_prefix(&n.prefix)?.strip_suffix(&n.ext)).is_some_and(|m| !m.is_empty() && m.bytes().all(|c| c.is_ascii_digit()))
    });
    // (under the folder as it was named)
    let files: Vec<PathBuf> = names.map(|e| n.dir.join(e.file_name())).collect();
    let (n, v) = numbered::groups(&files).into_iter().find(|g| g.1.values().any(|p| p == f))?;
    Some((n, v.into_keys().collect()))
}
/// `files`: what was found in folders and what was named, in order; `named`: the latter. One of them that is named by itself stands for the pictures
/// that lie beside it, several are what they are. Two names of one file are two pictures of a sequence, and one still.
pub fn gather(files: Vec<PathBuf>, named: &HashSet<PathBuf>, how: Asked) -> Taken {
    let mut out = Taken::default();
    // the run that each file is part of
    let mut runs: Vec<(Take, Vec<PathBuf>)> = vec![];
    let mut of: HashMap<PathBuf, usize> = HashMap::new();
    let may = |f: &Path| image(f) && (how == Asked::Run || how == Asked::Auto && pn_media::is_film(f));
    let pictures: Vec<PathBuf> = files.iter().filter(|f| may(f)).cloned().collect();
    let mut groups: Vec<(Numbered, BTreeMap<i64, PathBuf>)> = vec![];
    for (n, v) in numbered::groups(&pictures) {
        let alone = v.len() == 1 && v.values().all(|f| named.contains(f));
        let around = if alone { v.iter().next().and_then(|(k, f)| Some((*k, neighbours(f)?))) } else { None };
        groups.push(match around {
            Some((k, (m, all))) => {
                let near = numbered::around(&all, k, HOLE);
                let v = near.iter().map(|k| (*k, m.path(*k))).collect();
                (m, v)
            }
            None => (n, v),
        });
    }
    for (n, v) in groups {
        let all: Vec<i64> = v.keys().copied().collect();
        for run in numbered::stretches(&all, HOLE) {
            let parts = if how == Asked::Run { vec![run.to_vec()] } else { same_size(&n, run) };
            for run in parts.into_iter().filter(|r| r.len() > 1) {
                let (first, last) = (run[0], run[run.len() - 1]);
                let files: Vec<PathBuf> = run.iter().map(|k| n.path(*k)).collect();
                of.extend(files.iter().map(|f| (f.clone(), runs.len())));
                runs.push((Take { path: n.path(first), pictures: Pictures::run(first, (last - first + 1).min(u32::MAX as i64) as u32) }, files));
            }
        }
    }
    // the files that are taken, and under which name (the pictures of sequences before everything else)
    let mut names: HashMap<FileId, PathBuf> = HashMap::new();
    let mut again: HashSet<usize> = HashSet::new();
    let mut known: HashSet<usize> = HashSet::new();
    for i in files.iter().filter_map(|f| of.get(f)) {
        if known.insert(*i) {
            let ids: Vec<Option<FileId>> = runs[*i].1.iter().map(|f| id(f)).collect();
            if ids.iter().all(|x| x.is_some_and(|x| names.contains_key(&x))) {
                // reached in another way, or a copy that is made of links
                again.insert(*i);
                let first = ids.first().copied().flatten().and_then(|x| names.get(&x)).map(|p| p.to_string_lossy().into_owned());
                out.same.push((runs[*i].0.path.to_string_lossy().into_owned(), first.unwrap_or_default()));
            }
            ids.into_iter().zip(&runs[*i].1).for_each(|(x, f)| drop(x.map(|x| names.entry(x).or_insert_with(|| f.clone()))));
        }
    }
    let short = |p: &Path| p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    if how == Asked::Auto {
        let stills: Vec<PathBuf> = files.iter().filter(|f| image(f) && !of.contains_key(*f)).cloned().collect();
        for (n, v) in numbered::groups(&stills) {
            let all: Vec<i64> = v.into_keys().collect();
            let rows = numbered::stretches(&all, 0).into_iter().filter(|r| r.len() >= ROW);
            out.alike.extend(rows.map(|r| (n.name(r[0]), n.name(r[r.len() - 1]), r.len(), n.dir.to_string_lossy().into_owned())));
        }
    }
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for f in files {
        let pattern = Numbered::pattern(&f).filter(|_| image(&f) && !f.exists());
        match (of.get(&f).map(|i| (*i, &runs[*i].0)), pattern) {
            (Some((i, t)), _) => {
                if !again.contains(&i) && seen.insert(t.path.clone()) {
                    out.take.push(t.clone())
                }
            }
            (None, Some(n)) => {
                let path = f.to_string_lossy().into_owned();
                let m = n.members();
                match (m.first().copied(), m.last().copied()) {
                    _ if how == Asked::Single => out.failed.push((path, "a pattern names a sequence; name its files, or leave as_sequence out".into())),
                    (Some(a), Some(b)) if b - a >= 10_000_000 => out.failed.push((path, format!("a sequence from {a} to {b} is too sparse"))),
                    (Some(first), Some(last)) => {
                        let path = n.path(first);
                        if seen.insert(path.clone()) {
                            out.take.push(Take { path, pictures: Pictures::run(first, (last - first + 1) as u32) })
                        }
                    }
                    _ => out.failed.push((path, "no files match".into())),
                }
            }
            (None, None) => {
                if let Some(x) = id(&f) {
                    match names.get(&x) {
                        Some(other) if *other == f => continue,
                        Some(other) => {
                            out.same.push((f.to_string_lossy().into_owned(), other.to_string_lossy().into_owned()));
                            continue;
                        }
                        None => drop(names.insert(x, f.clone())),
                    }
                }
                let single = how == Asked::Run && image(&f) && f.is_file();
                let numbered = Numbered::of(&f).is_some();
                if single && named.contains(&f) {
                    let why = if numbered { "no other picture is numbered beside it" } else { "its name does not end in a number" };
                    out.failed.push((f.to_string_lossy().into_owned(), format!("is no part of a sequence: {why}; leave as_sequence out to import it as a still")));
                    continue;
                }
                if single {
                    out.single.push((short(&f), !numbered))
                }
                out.take.push(Take { pictures: if image(&f) { Pictures::One } else { Pictures::Auto }, path: f })
            }
        }
    }
    out
}
/// Parts of a run whose pictures have one size. What cannot be read has the size of those around it.
fn same_size(n: &Numbered, run: &[i64]) -> Vec<Vec<i64>> {
    let sizes = side_by_side(run, |k| pn_media::picture_size(&n.path(*k)));
    let mut out: Vec<Vec<i64>> = vec![];
    let mut now = None;
    for (k, s) in run.iter().zip(sizes) {
        let joins = now.is_none() || s.is_none() || now == s;
        match out.last_mut().filter(|_| joins) {
            Some(v) => v.push(*k),
            None => out.push(vec![*k]),
        }
        now = if joins { now.or(s) } else { s };
    }
    out
}
fn side_by_side<T: Sync, R: Send>(v: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let side = (v.len() / 32).clamp(1, 8);
    std::thread::scope(|s| {
        let parts: Vec<_> = v.chunks(v.len().div_ceil(side).max(1)).map(|p| s.spawn(|| p.iter().map(&f).collect::<Vec<R>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
    })
}
/// How a sequence is called by itself.
pub fn own_name(m: &pn_model::MediaItem) -> Option<String> {
    let Pictures::Run { first, frames, .. } = m.pictures() else { return None };
    name(Path::new(&m.path), first, frames)
}
/// "q_0001-0012.png"
pub fn name(path: &Path, first: i64, frames: u32) -> Option<String> {
    let (n, _) = Numbered::of(path)?;
    let w = n.digits;
    Some(format!("{}{first:0w$}-{:0w$}{}", n.prefix, first + frames as i64 - 1, n.ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::tmp;
    fn put(p: &Path, w: u32) {
        let f = if pn_media::is_film(p) { pn_media::ImageFormat::Exr } else { pn_media::ImageFormat::Png8 };
        let i = pn_media::Image { w, h: 8, px: vec![[0.5; 4]; (w * 8) as usize], color_space: "srgb".into() };
        pn_media::save_image(p, &i, f, 1.0).unwrap();
    }
    fn of(take: &[Take]) -> Vec<(String, u32)> {
        let frames = |t: &Take| if let Pictures::Run { frames, .. } = t.pictures { frames } else { 0 };
        take.iter().map(|t| (t.path.file_name().unwrap().to_string_lossy().into_owned(), frames(t))).collect()
    }
    fn want(v: &[(&str, u32)]) -> Vec<(String, u32)> {
        v.iter().map(|(n, k)| (n.to_string(), *k)).collect()
    }
    #[test]
    fn what_becomes_an_item() {
        let d = tmp("numbers");
        let f = |n: &str| d.join(n);
        // 3 is missing, of the film 4 has another size and 6 is none that can be read
        for n in ["a1.png", "a2.png", "a4.png", "a30.png", "b.png"] {
            put(&f(n), 8)
        }
        for n in ["x.1.exr", "x.2.exr", "x.3.exr", "x.5.exr", "x.7.exr", "x.8.exr", "x.10.exr", "x.30.exr", "x.31.exr"] {
            put(&f(n), 8)
        }
        put(&f("x.4.exr"), 16);
        std::fs::write(f("x.6.exr"), b"nothing").unwrap();
        let mut all: Vec<PathBuf> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect();
        all.sort();
        let none = HashSet::new();
        let t = gather(all.clone(), &none, Asked::Auto);
        assert_eq!(of(&t.take), want(&[("a1.png", 0), ("a2.png", 0), ("a30.png", 0), ("a4.png", 0), ("b.png", 0), ("x.1.exr", 3), ("x.5.exr", 6), ("x.30.exr", 2), ("x.4.exr", 0)]));
        let t = gather(all.clone(), &none, Asked::Single);
        assert!(t.take.len() == all.len() && t.take.iter().all(|t| t.pictures == Pictures::One));
        let t = gather(all.clone(), &none, Asked::Run);
        assert_eq!(of(&t.take), want(&[("a1.png", 4), ("a30.png", 0), ("b.png", 0), ("x.1.exr", 10), ("x.30.exr", 2)]));
        // named by itself, with what lies beside it
        let one = |n: &str, how| gather(vec![f(n)], &HashSet::from([f(n)]), how);
        assert_eq!(of(&one("a2.png", Asked::Run).take), want(&[("a1.png", 4)]));
        assert_eq!(of(&one("x.2.exr", Asked::Auto).take), want(&[("x.1.exr", 3)]));
        assert_eq!(of(&one("a2.png", Asked::Auto).take), want(&[("a2.png", 0)]));
        for (n, why) in [("a30.png", "no other picture"), ("b.png", "end in a number")] {
            let t = one(n, Asked::Run);
            assert!(t.take.is_empty() && t.failed[0].1.contains(why), "{t:?}");
        }
        let t = gather(all.clone(), &none, Asked::Run);
        assert_eq!(t.single, [("a30.png".to_string(), false), ("b.png".to_string(), true)]);
        assert!(gather(all.clone(), &none, Asked::Auto).single.is_empty());
        // several that were named are what they are
        let v = vec![f("a2.png"), f("a4.png")];
        assert_eq!(of(&gather(v.clone(), &v.iter().cloned().collect(), Asked::Run).take), want(&[("a2.png", 3)]));
        assert_eq!(of(&gather(vec![f("a%d.png")], &none, Asked::Auto).take), want(&[("a1.png", 30)]));
        assert!(gather(vec![f("a%d.png")], &none, Asked::Single).failed[0].1.contains("pattern"));
        assert_eq!(name(&f("a1.png"), 1, 4).unwrap(), "a1-4.png");
        assert_eq!(name(&f("q_0098.png"), 98, 5).unwrap(), "q_0098-0102.png");
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Two names of one file are two pictures of a sequence, and one of everything else; a folder that is the same files again is nothing new.
    #[test]
    fn names_of_one_file() {
        use std::os::unix::fs::symlink;
        let d = tmp("numbers-links");
        let (a, b, c) = (d.join("a"), d.join("b"), d.join("c"));
        [&a, &b, &c].iter().for_each(|x| std::fs::create_dir_all(x).unwrap());
        let f = |k: i64| a.join(format!("q{k}.png"));
        [1, 2, 3].into_iter().for_each(|k| put(&f(k), 8));
        std::fs::hard_link(f(3), f(4)).unwrap();
        symlink(f(3), f(5)).unwrap();
        std::fs::hard_link(f(2), a.join("hold.png")).unwrap();
        // all of it again, and with one more
        (1..=5).for_each(|k| std::fs::hard_link(f(k).canonicalize().unwrap(), b.join(format!("q{k}.png"))).unwrap());
        (1..=3).for_each(|k| std::fs::hard_link(f(k), c.join(format!("q{k}.png"))).unwrap());
        put(&c.join("q4.png"), 8);
        symlink(&a, d.join("again")).unwrap();
        let list = |dirs: &[&Path]| {
            let one = |x: &&Path| {
                let mut v: Vec<PathBuf> = std::fs::read_dir(x).unwrap().flatten().map(|e| e.path()).collect();
                v.sort();
                v
            };
            dirs.iter().flat_map(one).collect::<Vec<_>>()
        };
        let none = HashSet::new();
        let again = d.join("again");
        let t = gather(list(&[&a, &b, &c, &again]), &none, Asked::Run);
        assert_eq!(of(&t.take), want(&[("q1.png", 5), ("q1.png", 4)]), "{t:?}");
        assert_eq!(t.take.iter().map(|x| x.path.parent().unwrap().to_path_buf()).collect::<Vec<_>>(), [a.clone(), c.clone()]);
        // (the still is the second picture)
        assert!(t.same.iter().any(|x| x.0.ends_with("hold.png") && x.1.ends_with("a/q2.png")), "{t:?}");
        assert!(t.single.is_empty() && t.failed.is_empty(), "{t:?}");
        let t = gather(list(&[&a, &b, &again]), &none, Asked::Auto);
        assert_eq!(of(&t.take), want(&[("hold.png", 0), ("q1.png", 0), ("q3.png", 0)]), "{t:?}");
        assert!(t.same.iter().any(|x| x.0.ends_with("a/q5.png") && x.1.ends_with("a/q3.png")), "{t:?}");
        // the same path twice is no second name
        let t = gather(vec![f(1), f(1)], &HashSet::from([f(1)]), Asked::Single);
        assert!(t.take.len() == 1 && t.same.is_empty(), "{t:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn rows_that_look_like_one() {
        let d = tmp("numbers-rows");
        (1..=9).for_each(|k| put(&d.join(format!("s{k:02}.png")), 8));
        (20..=26).for_each(|k| put(&d.join(format!("s{k:02}.png")), 8));
        let all: Vec<PathBuf> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect();
        let t = gather(all, &HashSet::new(), Asked::Auto);
        assert_eq!(t.alike.iter().map(|a| (&a.0[..], &a.1[..], a.2)).collect::<Vec<_>>(), [("s01.png", "s09.png", 9)]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
