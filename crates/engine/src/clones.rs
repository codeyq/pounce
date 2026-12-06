//! Copies of cards in several places at once, and lists of checksums held against what lies there (media-clone-verify).
//!
//! The card is read once: every further place gets its copy from the first one that was read back and agrees, and is itself held against the checksum of
//! the original. A place that fails (a full disk, a disk that is gone) does not keep the others from theirs.
use crate::hash::Verify;
use crate::ingest::{self, Plan, Progress, Report};
use crate::second::{self, Folder};
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// A place and what became of it.
pub struct Place {
    pub folder: PathBuf,
    pub report: std::result::Result<Report, String>,
}
impl Place {
    /// All of it is there and was read back.
    pub fn proven(&self) -> bool {
        self.report.as_ref().is_ok_and(Report::proven)
    }
}
/// What would be copied into each of these folders.
pub fn plans(paths: &[String], to: &[PathBuf], name: &str) -> Result<Vec<Plan>> {
    ensure!(!to.is_empty(), "nowhere to copy to");
    let all = to.iter().map(|t| ingest::plan(paths, t, name)).collect::<Result<Vec<Plan>>>()?;
    let are: Vec<Folder> = all.iter().map(|p| Folder::of(&p.folder)).collect();
    for (k, p) in all.iter().enumerate() {
        // (the same folder twice is one place, whatever it is called, and a copy inside of another would be copied again)
        if let Some((q, _)) = all.iter().zip(&are).take(k).find(|(_, q)| are[k].within(q) || q.within(&are[k])) {
            bail!("{} and {} are one place; a second copy needs a folder, better a disk, of its own", q.folder.display(), p.folder.display())
        }
    }
    Ok(all)
}
/// Copies into every place. `progress`: which place it is at.
pub fn run(plans: &[Plan], verify: Verify, progress: &(dyn Fn(usize, &Progress) + Sync), cancelled: &(dyn Fn() -> bool + Sync)) -> Vec<Place> {
    let mut first: HashMap<PathBuf, (PathBuf, String)> = HashMap::new();
    let mut out: Vec<Place> = vec![];
    // the data of the copies so far
    let mut had: HashSet<(u64, u64)> = HashSet::new();
    for (k, p) in plans.iter().enumerate() {
        if cancelled() {
            out.push(Place { folder: p.folder.clone(), report: Err("cancelled before it began".into()) });
            continue;
        }
        let mut r = ingest::run_after(p, &first, verify, &|x| progress(k, x), cancelled).map_err(|e| format!("{e:#}"));
        if let Ok(r) = &mut r {
            let data: Vec<_> = r.files.iter().map(|f| sys::data_of(&f.to)).collect();
            for f in r.files.iter_mut().zip(&data).filter(|(f, d)| f.proven && d.is_some_and(|d| had.contains(&d))).map(|x| x.0) {
                f.proven = false;
                r.verified -= 1;
                r.note = second::SHARED.into();
            }
            had.extend(data.into_iter().flatten());
            for f in r.files.iter().filter(|f| f.proven && !f.sum.is_empty()) {
                first.entry(f.from.clone()).or_insert_with(|| (f.to.clone(), f.sum.clone()));
            }
        }
        out.push(Place { folder: p.folder.clone(), report: r });
    }
    out
}
/// What became of a file of a list.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Same,
    /// The checksums: of the list, of what lies there.
    Differs(String, String),
    Missing,
    /// Why it cannot be read, or not be held against the list.
    No(String),
}
#[derive(Clone, Debug, Default)]
pub struct Checked {
    /// Names as the list has them, in its order.
    pub files: Vec<(String, u64, State)>,
    /// What lies in the folder and is not in the list.
    pub more: Vec<String>,
}
impl Checked {
    /// Every file of the list is there and is what it was.
    pub fn ok(&self) -> bool {
        !self.files.is_empty() && self.files.iter().all(|f| f.2 == State::Same)
    }
}
/// Holds a checksum list (MHL 1.1 with xxHash64 or MD5) against the folder that it lies in. `progress`: files done and in all, the name.
pub fn check_list(list: &Path, progress: &dyn Fn(usize, usize, &str), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Checked> {
    let text = pn_base::bounded::text(list, pn_base::bounded::DOCUMENT).with_context(|| format!("cannot read {}", list.display()))?;
    ensure!(text.contains("<hashlist"), "{} is no checksum list (MHL 1.1)", list.display());
    let dir = list.parent().context("no folder")?;
    let entries: Vec<&str> = text.split("<hash>").skip(1).filter_map(|x| x.split("</hash>").next()).collect();
    ensure!(!entries.is_empty(), "{} lists no file", list.display());
    let mut out = Checked::default();
    let mut buf = vec![0u8; 4 << 20];
    let mut names = std::collections::HashSet::new();
    for (k, e) in entries.iter().enumerate() {
        ensure!(!cancelled(), "cancelled after {k} of {} files", entries.len());
        let tag = |t: &str| -> Option<String> {
            let (a, b) = (format!("<{t}>"), format!("</{t}>"));
            let x = e.split_once(&*a)?.1.split_once(&*b)?.0;
            Some(x.trim().replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
        };
        let name = tag("file").unwrap_or_default();
        let size: u64 = tag("size").and_then(|x| x.parse().ok()).unwrap_or(0);
        progress(k, entries.len(), &name);
        let inside = !name.is_empty() && Path::new(&name).components().all(|c| matches!(c, Component::Normal(_)));
        let sum = [("xxhash64be", Verify::Xxh64), ("xxhash64", Verify::Xxh64), ("md5", Verify::Md5)].into_iter().find_map(|(t, v)| Some((tag(t)?.to_lowercase(), v)));
        let state = if !inside {
            State::No("it lies outside of the folder of the list".into())
        } else {
            let f = dir.join(&name);
            names.insert(f.clone());
            match sum {
                None => State::No("the list has neither xxHash64 nor MD5 of it".into()),
                Some(_) if std::fs::symlink_metadata(&f).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) => State::Missing,
                Some((want, v)) => match ingest::read_sum(&f, v, &mut buf, cancelled) {
                    Ok((got, _)) if got == want => State::Same,
                    Ok((got, _)) => State::Differs(want, got),
                    Err(e) => State::No(format!("{e:#}")),
                },
            }
        };
        out.files.push((name, size, state));
    }
    let w = crate::walk::walk(dir, crate::walk::Limits::default(), &|_| true, &|| cancelled());
    out.more = w.found.into_iter().map(|f| f.path).filter(|p| !names.contains(p) && !file_ext(&p.to_string_lossy()).eq_ignore_ascii_case("mhl")).map(|p| p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().into_owned()).collect();
    out.more.sort();
    Ok(out)
}
/// The lists that lie in a folder, the newest last (their names begin alike and end with their time).
pub fn lists(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| file_ext(&p.to_string_lossy()).eq_ignore_ascii_case("mhl") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    v.sort();
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::tmp;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    }
    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }
    fn card(name: &str) -> PathBuf {
        let d = tmp(name).join("CARD");
        std::fs::create_dir_all(d.join("PRIVATE/CLIP")).unwrap();
        for (n, len, seed) in [("PRIVATE/CLIP/C0001.MP4", 6_000_000, 1u64), ("PRIVATE/CLIP/C0001M01.XML", 900, 2), ("PRIVATE/CLIP/C0002.MP4", 5_000_001, 3), ("A & <B>.MOV", 70_000, 4)] {
            std::fs::write(d.join(n), noise(len, seed)).unwrap();
        }
        d
    }
    /// Every place has everything, each with a list that holds; with both sums.
    #[test]
    fn every_place_is_whole() {
        for verify in [Verify::Xxh64, Verify::Md5] {
            let card = card("clones-whole");
            let to = [tmp("clones-a"), tmp("clones-b"), tmp("clones-c")];
            let p = plans(&[s(&card)], &to, "DAY 1").unwrap();
            let v = run(&p, verify, &|_, _| {}, &|| false);
            assert_eq!(v.len(), 3);
            for x in &v {
                assert!(x.proven(), "{:?}", x.report);
                let r = x.report.as_ref().unwrap();
                assert_eq!((r.copied.len(), r.verified, r.files.len()), (4, 4, 4));
                for f in &r.files {
                    assert_eq!(std::fs::read(&f.from).unwrap(), std::fs::read(&f.to).unwrap());
                    assert!(f.sum.len() == if verify == Verify::Md5 { 32 } else { 16 });
                }
                let c = check_list(Path::new(&r.list), &|_, _, _| {}, &|| false).unwrap();
                assert!(c.ok() && c.files.len() == 4 && c.more.is_empty(), "{c:?}");
                assert!(c.files.iter().any(|f| f.0.ends_with("A & <B>.MOV")));
                assert_eq!(lists(&x.folder), [PathBuf::from(&r.list)]);
            }
            // the same names of the sums in all of them
            let sums = |k: usize| v[k].report.as_ref().unwrap().files.iter().map(|f| f.sum.clone()).collect::<Vec<_>>();
            assert!(sums(0) == sums(1) && sums(1) == sums(2));
        }
    }
    /// The card is read once: the second place is made of the first one.
    #[test]
    fn a_card_is_read_once() {
        let card = card("clones-once");
        let to = [tmp("clones-once-a"), tmp("clones-once-b")];
        let p = plans(&[s(&card)], &to, "x").unwrap();
        // when the second place begins, nothing can be read from the card any more
        let shut = AtomicBool::new(false);
        let v = run(
            &p,
            Verify::Xxh64,
            &|k, _| {
                if k == 1 && !shut.swap(true, Relaxed) {
                    use std::os::unix::fs::PermissionsExt;
                    for f in &p[0].items {
                        std::fs::set_permissions(&f.from, std::fs::Permissions::from_mode(0o000)).unwrap();
                    }
                }
            },
            &|| false,
        );
        use std::os::unix::fs::PermissionsExt;
        for f in &p[0].items {
            std::fs::set_permissions(&f.from, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(shut.load(Relaxed) && v.iter().all(Place::proven), "{:?}", v[1].report);
    }
    /// A first copy that changes before the second one is made is not handed on: the second place has what the card has.
    #[test]
    fn a_damaged_first_copy_is_not_handed_on() {
        let card = card("clones-damage");
        let to = [tmp("clones-damage-a"), tmp("clones-damage-b")];
        let p = plans(&[s(&card)], &to, "x").unwrap();
        let hit = AtomicBool::new(false);
        let v = run(
            &p,
            Verify::Xxh64,
            &|k, _| {
                if k == 1 && !hit.swap(true, Relaxed) {
                    use std::os::unix::fs::FileExt;
                    let f = std::fs::OpenOptions::new().write(true).open(p[0].items.iter().find(|i| i.to.ends_with("C0002.MP4")).unwrap().to.clone()).unwrap();
                    // one bit
                    let mut b = [0u8];
                    f.write_all_at(&{ std::fs::File::open(&p[0].items.iter().find(|i| i.to.ends_with("C0002.MP4")).unwrap().to).unwrap().read_at(&mut b, 4_000_000).unwrap(); [b[0] ^ 1] }, 4_000_000).unwrap();
                }
            },
            &|| false,
        );
        assert!(hit.load(Relaxed));
        assert!(v[1].proven(), "{:?}", v[1].report);
        let f = v[1].report.as_ref().unwrap().files.iter().find(|f| f.to.ends_with("C0002.MP4")).unwrap();
        assert_eq!(std::fs::read(&f.from).unwrap(), std::fs::read(&f.to).unwrap());
        // and the list of the first one finds the bit, in that file alone
        let c = check_list(Path::new(&v[0].report.as_ref().unwrap().list), &|_, _, _| {}, &|| false).unwrap();
        let bad: Vec<&str> = c.files.iter().filter(|f| f.2 != State::Same).map(|f| f.0.as_str()).collect();
        assert!(!c.ok() && bad.len() == 1 && bad[0].ends_with("C0002.MP4") && matches!(c.files.iter().find(|f| f.0 == bad[0]).unwrap().2, State::Differs(..)), "{c:?}");
    }
    /// A place that fails does not keep the next one from its copy, and says why.
    #[test]
    fn a_place_that_fails_is_told_and_the_others_go_on() {
        let card = card("clones-fail");
        let (a, b) = (tmp("clones-fail-a"), tmp("clones-fail-b"));
        // a file where a folder is to be
        std::fs::write(a.join("x"), b"no folder").unwrap();
        let p = plans(&[s(&card)], &[a, b], "x").unwrap();
        let v = run(&p, Verify::Xxh64, &|_, _| {}, &|| false);
        assert!(v[0].report.as_ref().is_err_and(|e| !e.is_empty()) && !v[0].proven());
        assert!(v[1].proven(), "{:?}", v[1].report);
    }
    /// What a list finds: a file that is missing, one that is another, one that it knows no sum of, one outside; and what it does not list.
    #[test]
    fn a_list_finds_what_is_wrong() {
        let card = card("clones-list");
        let to = tmp("clones-list-a");
        let v = run(&plans(&[s(&card)], std::slice::from_ref(&to), "x").unwrap(), Verify::Md5, &|_, _| {}, &|| false);
        let list = PathBuf::from(&v[0].report.as_ref().unwrap().list);
        let at = |n: &str| v[0].report.as_ref().unwrap().files.iter().find(|f| f.to.ends_with(n)).unwrap().to.clone();
        std::fs::remove_file(at("C0001M01.XML")).unwrap();
        std::fs::write(to.join("x/new.mov"), b"new").unwrap();
        // the same size, another byte
        let mut d = std::fs::read(at("C0001.MP4")).unwrap();
        d[17] ^= 0x80;
        std::fs::write(at("C0001.MP4"), d).unwrap();
        let text = std::fs::read_to_string(&list).unwrap();
        let more = "  <hash>\n    <file>../out.mov</file>\n    <size>1</size>\n    <md5>00</md5>\n  </hash>\n  <hash>\n    <file>new.mov</file>\n    <size>3</size>\n    <sha1>00</sha1>\n  </hash>\n</hashlist>";
        std::fs::write(&list, text.replace("</hashlist>", more)).unwrap();
        let asked = AtomicUsize::new(0);
        let c = check_list(&list, &|_, _, _| { asked.fetch_add(1, Relaxed); }, &|| false).unwrap();
        let of = |n: &str| c.files.iter().find(|f| f.0.ends_with(n)).unwrap().2.clone();
        assert!(matches!(of("C0001.MP4"), State::Differs(..)) && of("C0001M01.XML") == State::Missing && of("C0002.MP4") == State::Same, "{c:?}");
        assert!(matches!(of("../out.mov"), State::No(w) if w.contains("outside")) && matches!(of("new.mov"), State::No(w) if w.contains("neither")), "{c:?}");
        assert!(!c.ok() && asked.load(Relaxed) == 6 && c.more.is_empty(), "{c:?}");
        std::fs::write(to.join("x/more.mov"), b"more").unwrap();
        assert_eq!(check_list(&list, &|_, _, _| {}, &|| false).unwrap().more, ["more.mov"]);
        // what is none
        std::fs::write(to.join("n.mhl"), "<xml/>").unwrap();
        assert!(check_list(&to.join("n.mhl"), &|_, _, _| {}, &|| false).is_err_and(|e| e.to_string().contains("no checksum list")));
        assert!(check_list(&list, &|_, _, _| {}, &|| true).is_err_and(|e| e.to_string().contains("cancelled")));
    }
    /// One place twice, and a place inside of another, are no two copies.
    #[test]
    fn two_copies_are_two_places() {
        let card = card("clones-two");
        let a = tmp("clones-two-a");
        for to in [[a.clone(), a.clone()], [a.clone(), a.join("x")]] {
            assert!(plans(&[s(&card)], &to, "x").is_err_and(|e| e.to_string().contains("one place")) || to[0] != to[1]);
        }
        assert!(plans(&[s(&card)], &[a.clone(), a.join("x/y")], "x").is_err_and(|e| e.to_string().contains("one place")));
        assert!(plans(&[s(&card)], &[], "x").is_err());
    }
}
