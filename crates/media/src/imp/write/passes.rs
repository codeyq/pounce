//! Two passes of an encoder: what it gave in the first one waits in a file beside the movie, what it makes again in the second one takes its place there,
//! and then the movie is written. A part that does not fit in its place (it would refer to pictures that are gone) stays as the first pass made it.
use pn_base::*;
use std::fs::File;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;

pub type Atoms = Vec<(String, Vec<u8>)>;
/// What an encoder gave for one frame, in the order in which it gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct One {
    pub frame: i64,
    pub sync: bool,
    from: u64,
    len: u32,
    /// Of `Kept::atoms`.
    atoms: u32,
}
pub struct Kept {
    f: File,
    end: u64,
    atoms: Vec<Atoms>,
    first: Vec<One>,
    again: Vec<One>,
    ranges: Vec<(i64, i64)>,
    second: bool,
    /// All that the movie is made of, when the passes are over.
    all: Option<std::vec::IntoIter<One>>,
    /// Parts of the second pass that did not fit.
    pub left: usize,
}
impl Kept {
    /// The file goes with whoever holds it open: it has no name any more.
    pub fn new(movie: &Path) -> Result<Kept> {
        let name = movie.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        static NO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let no = NO.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = movie.with_file_name(format!(".{}.{}.{no}.pass", name.chars().take(60).collect::<String>(), std::process::id()));
        let f = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&p).with_context(|| format!("cannot write beside {}", movie.display()))?;
        let _ = std::fs::remove_file(&p);
        Ok(Kept { f, end: 0, atoms: vec![], first: vec![], again: vec![], ranges: vec![], second: false, all: None, left: 0 })
    }
    pub fn add(&mut self, frame: i64, sync: bool, atoms: impl FnOnce() -> Atoms, d: &[u8]) -> Result<()> {
        self.f.write_all_at(d, self.end).context("cannot keep what the first pass gave (disk full?)")?;
        // (what a stream says of itself comes with its key frames)
        let before = if self.second { &self.again } else { &self.first };
        let mut is = before.last().map_or(0, |u| u.atoms);
        if sync || self.atoms.is_empty() {
            let a = atoms();
            is = self.atoms.iter().position(|x| *x == a).unwrap_or_else(|| {
                self.atoms.push(a);
                self.atoms.len() - 1
            }) as u32;
        }
        let one = One { frame, sync, from: self.end, len: d.len() as u32, atoms: is };
        self.end += d.len() as u64;
        let to = if self.second { &mut self.again } else { &mut self.first };
        to.push(one);
        Ok(())
    }
    /// The first pass is over; frames from .. until these come again.
    pub fn next_pass(&mut self, ranges: Vec<(i64, i64)>) {
        (self.ranges, self.second) = (ranges, true);
    }
    /// The last pass is over.
    pub fn close(&mut self) {
        let (all, left) = merged(std::mem::take(&mut self.first), std::mem::take(&mut self.again), &self.ranges);
        self.left = left;
        self.all = Some(all.into_iter());
    }
    pub fn closed(&self) -> bool {
        self.all.is_some()
    }
    /// What comes next in the movie.
    pub fn peek(&self) -> Option<&One> {
        self.all.as_ref()?.as_slice().first()
    }
    /// The same, with its bytes; and what its stream says of itself.
    pub fn take(&mut self) -> Result<Option<(One, Vec<u8>, &Atoms)>> {
        let Some(u) = self.all.as_mut().and_then(|a| a.next()) else { return Ok(None) };
        let mut d = vec![0; u.len as usize];
        self.f.read_exact_at(&mut d, u.from).context("cannot read what was encoded")?;
        let a = self.atoms.get(u.atoms as usize).context("no configuration")?;
        Ok(Some((u, d, a)))
    }
}
/// The first pass with what the second one made in its place; and how many parts did not fit.
fn merged(first: Vec<One>, again: Vec<One>, ranges: &[(i64, i64)]) -> (Vec<One>, usize) {
    let of = |frame: i64| ranges.iter().position(|r| (r.0..r.1).contains(&frame));
    let mut new: Vec<Vec<One>> = vec![vec![]; ranges.len()];
    let mut left = 0;
    for u in again {
        match of(u.frame) {
            Some(r) => new[r].push(u),
            None => left += 1,
        }
    }
    // a part fits when it has the same frames, lies in one piece, and neither it nor what follows refers to anything before it
    let frames = |v: &[One]| {
        let mut f: Vec<i64> = v.iter().map(|u| u.frame).collect();
        f.sort_unstable();
        f
    };
    let mut fits = vec![false; ranges.len()];
    for (r, n) in new.iter().enumerate() {
        let a = first.iter().position(|u| of(u.frame) == Some(r));
        let b = first.iter().rposition(|u| of(u.frame) == Some(r));
        let (Some(a), Some(b)) = (a, b) else {
            left += usize::from(!n.is_empty());
            continue;
        };
        let was = &first[a..=b];
        fits[r] = frames(was) == frames(n)
            && was.iter().all(|u| of(u.frame) == Some(r))
            && n.first().is_some_and(|u| u.sync)
            && first.get(b + 1).is_none_or(|u| u.sync);
        left += usize::from(!fits[r]);
    }
    let mut out = Vec::with_capacity(first.len());
    for u in first {
        match of(u.frame).filter(|r| fits[*r]) {
            None => out.push(u),
            Some(r) => out.append(&mut new[r]),
        }
    }
    (out, left)
}
/// The first frame that is not before a time: `value` in `timescale`, frames of `unit` in `scale`.
pub fn frame_from(value: i64, timescale: i32, unit: i64, scale: i64) -> i64 {
    if timescale <= 0 {
        // (no number: for ever)
        return i64::MAX;
    }
    let (a, b) = (value as i128 * scale as i128, timescale as i128 * unit.max(1) as i128);
    (a.div_euclid(b) + i128::from(a.rem_euclid(b) > 0)).clamp(0, i64::MAX as i128) as i64
}
#[cfg(test)]
mod tests {
    use super::*;
    fn units(s: &[(i64, bool)], mark: u32) -> Vec<One> {
        s.iter().map(|(frame, sync)| One { frame: *frame, sync: *sync, from: 0, len: mark, atoms: 0 }).collect()
    }
    /// Three groups of pictures with B-frames, in the order of an encoder.
    fn three(mark: u32) -> Vec<One> {
        units(&[(0, true), (2, false), (1, false), (3, true), (5, false), (4, false), (6, true), (8, false), (7, false)], mark)
    }
    fn marks(v: &[One]) -> Vec<(i64, u32)> {
        v.iter().map(|u| (u.frame, u.len)).collect()
    }
    #[test]
    fn what_comes_again_takes_its_place() {
        // all of it, a part in the middle, the last part, two parts
        assert_eq!(merged(three(1), three(2), &[(0, 9)]), (three(2), 0));
        let mid = three(2)[3..6].to_vec();
        let (v, left) = merged(three(1), mid.clone(), &[(3, 6)]);
        assert_eq!((marks(&v), left), (vec![(0, 1), (2, 1), (1, 1), (3, 2), (5, 2), (4, 2), (6, 1), (8, 1), (7, 1)], 0));
        let (v, left) = merged(three(1), [&three(2)[..3], &three(2)[6..]].concat(), &[(0, 3), (6, 9)]);
        assert_eq!((v.iter().map(|u| u.len).collect::<Vec<_>>(), left), (vec![2, 2, 2, 1, 1, 1, 2, 2, 2], 0));
        // nothing comes again
        assert_eq!(merged(three(1), vec![], &[]), (three(1), 0));
        // a frame is missing, one is too much, one was not asked for: that part stays
        for (again, left) in [(mid[..2].to_vec(), 1), ([&mid[..], &mid[2..]].concat(), 1), (three(2)[3..7].to_vec(), 1)] {
            let whole = again.len() == 4 && again[3].frame == 6;
            let (v, n) = merged(three(1), again, &[(3, 6)]);
            assert_eq!(n, left);
            assert_eq!(v == three(1), !whole, "{v:?}");
        }
        // it begins with no key frame; what follows refers to what was there before
        let mut bad = mid.clone();
        bad[0].sync = false;
        assert_eq!(merged(three(1), bad, &[(3, 6)]), (three(1), 1));
        let mut open = three(1);
        open[6].sync = false;
        assert_eq!(merged(open.clone(), mid, &[(3, 6)]), (open, 1));
        // a part that does not lie in one piece
        let woven = units(&[(0, true), (3, false), (1, false), (2, false), (4, true)], 1);
        assert_eq!(merged(woven.clone(), units(&[(0, true), (3, false), (2, false)], 2), &[(0, 1), (2, 4)]).0, woven);
        // a part of frames that never were
        assert_eq!(merged(three(1), units(&[(40, true)], 2), &[(40, 50)]), (three(1), 1));
    }
    #[test]
    fn times_are_frames() {
        // 23.976 in the clock of the file
        let (scale, unit) = (24_000, 1001);
        for n in [0i64, 1, 2, 99, 86_400, 1_000_000] {
            assert_eq!(frame_from(n * unit, scale as i32, unit, scale), n);
            assert_eq!(frame_from(n * unit + 1, scale as i32, unit, scale), n + 1);
            // in another clock, as exactly as it can be said there
            assert_eq!(frame_from(n * unit * 10, scale as i32 * 10, unit, scale), n);
            assert_eq!(frame_from(n * unit * 10 - 1, scale as i32 * 10, unit, scale), n);
        }
        assert_eq!((frame_from(-5, 600, 20, 600), frame_from(1, 0, 20, 600)), (0, i64::MAX));
        assert_eq!(frame_from(i64::MAX, 1, 1, i64::MAX), i64::MAX);
    }
    #[test]
    fn kept_bytes_come_back() {
        let dir = std::env::temp_dir().join(format!("pn-passes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut k = Kept::new(&dir.join("a.mov")).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "it has no name");
        let conf = |n: u8| vec![("hvcC".to_string(), vec![n; 4])];
        let data = |n: i64, pass: u8| vec![n as u8 ^ pass; 100 + n as usize * 7 + pass as usize];
        for u in three(0) {
            k.add(u.frame, u.sync, || conf(1), &data(u.frame, 1)).unwrap();
        }
        assert!(!k.closed() && k.peek().is_none());
        k.next_pass(vec![(3, 6)]);
        for u in &three(0)[3..6] {
            k.add(u.frame, u.sync, || conf(2), &data(u.frame, 2)).unwrap();
        }
        k.close();
        assert!(k.closed() && k.left == 0);
        for u in three(0) {
            assert_eq!(k.peek().unwrap().frame, u.frame);
            let pass = if (3..6).contains(&u.frame) { 2 } else { 1 };
            let (one, d, a) = k.take().unwrap().unwrap();
            assert_eq!((one.frame, one.sync, d, a.clone()), (u.frame, u.sync, data(u.frame, pass), conf(pass)));
        }
        assert!(k.take().unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
