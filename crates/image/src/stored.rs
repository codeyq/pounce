//! The pictures that cameras store beside their RAW data: JPEGs of several sizes. The directories of TIFF-like files lead to them (NEF, ARW, DNG, CR2, PEF), the boxes of a CR3
//! (ISO/IEC 14496-12) and the header of a RAF; some lie in the note of the maker. Where they are in CR3, RAF and ORF was read off files of those cameras.
use crate::tiff::{Entry, File, Read};
use std::collections::{HashSet, VecDeque};

/// A JPEG in a file.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub at: u64,
    pub len: u64,
    pub w: u32,
    pub h: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pictures {
    /// The smallest first; all of the shape of the photo.
    pub jpegs: Vec<Stored>,
    /// How they are to be turned (EXIF); 0: as they say themselves.
    pub orientation: u16,
    /// When the photo was taken, as EXIF says it ("2026:09:03 06:45:12").
    pub taken: Option<String>,
}
impl Pictures {
    /// The smallest that has so many pixels on its longer side; else the largest.
    pub fn for_side(&self, side: u32) -> Option<&Stored> {
        self.jpegs.iter().find(|j| j.w.max(j.h) >= side).or(self.jpegs.last())
    }
}
const MOST_DIRS: usize = 64;
const MOST_ENTRIES: u64 = 4096;
/// Parts of a JPEG before its size is known, and boxes of one level.
const MOST_PARTS: usize = 256;
/// The note of a maker that is searched.
const MOST_NOTE: u64 = 16 << 20;

/// None: there are none, or this is no such file.
pub fn pictures(len: u64, read: &mut Read) -> Option<Pictures> {
    let mut f = File { len, read, big: false, base: 0 };
    let head = f.bytes::<16>(0)?;
    let mut found = Found::default();
    match &head {
        b"FUJIFILMCCD-RAW " => {
            f.big = true;
            let (at, n) = (f.u32(84)?, f.u32(88)?);
            found.add(&mut f, at as u64, n as u64);
            // (what is said of the photo is in its picture: behind the marks of a JPEG and of EXIF)
            directories(&mut f, at as u64 + 12, &mut found);
            found.orientation = Some(0)
        }
        h if &h[4..12] == b"ftypcrx " => canon(&mut f, &mut found)?,
        _ => {
            let note = directories(&mut f, 0, &mut found)?;
            // (Olympus: nothing but the note has them)
            if let Some((at, n)) = note.filter(|_| found.jpegs.is_empty()) {
                search(&mut f, at, n, &mut found)
            }
        }
    }
    // a small one may have black borders around it, or another format: the largest one is of the photo
    let mut v = found.jpegs;
    v.sort_by_key(|j| (j.w * j.h, j.at));
    v.dedup_by_key(|j| (j.w, j.h));
    let shape = v.last().map(|j| j.w as f64 / j.h as f64)?;
    v.retain(|j| ((j.w as f64 / j.h as f64) / shape - 1.0).abs() < 0.01);
    Some(Pictures { jpegs: v, orientation: found.orientation.unwrap_or(1), taken: found.taken })
}
#[derive(Default)]
struct Found {
    jpegs: Vec<Stored>,
    orientation: Option<u16>,
    taken: Option<String>,
}
impl Found {
    fn add(&mut self, f: &mut File, at: u64, len: u64) -> Option<()> {
        let end = at.checked_add(len).filter(|e| len > 0 && *e <= f.len)?;
        let (w, h) = jpeg(f, at, end)?;
        self.jpegs.push(Stored { at, len, w, h });
        Some(())
    }
}
/// Size of a JPEG of three colours, which a decoder of photos can read.
fn jpeg(f: &mut File, at: u64, end: u64) -> Option<(u32, u32)> {
    if f.bytes::<3>(at)? != [0xff, 0xd8, 0xff] {
        return None;
    }
    let big = std::mem::replace(&mut f.big, true);
    let mut p = at + 2;
    let mut out = None;
    for _ in 0..MOST_PARTS {
        let Some([0xff, m]) = f.bytes::<2>(p).filter(|_| p < end) else { break };
        match m {
            0xff => {
                p += 1;
                continue;
            }
            0xc0..=0xc2 => {
                if let (Some([8, ..]), Some(h), Some(w), Some([3])) = (f.bytes::<1>(p + 4), f.u16(p + 5), f.u16(p + 7), f.bytes::<1>(p + 9)) {
                    out = (w > 0 && h > 0).then_some((w as u32, h as u32))
                }
                break;
            }
            0xd9 | 0xda | 0xc3..=0xcf if m != 0xc4 && m != 0xc8 && m != 0xcc => break,
            _ => {}
        }
        match f.u16(p + 2) {
            Some(n) if n >= 2 => p += 2 + n as u64,
            _ => break,
        }
    }
    f.big = big;
    out
}
/// The JPEGs of the directories of a TIFF that begins at `base`; where the note of the maker is, and how long.
fn directories(f: &mut File, base: u64, found: &mut Found) -> Option<Option<(u64, u64)>> {
    f.big = match &f.bytes::<2>(base)? {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    f.base = base;
    let mut note = None;
    let mut todo = vec![(f.u32(base + 4)? as u64, true)];
    let mut seen = HashSet::new();
    while let Some((at, first)) = todo.pop() {
        if at == 0 || seen.len() >= MOST_DIRS || !seen.insert(at) {
            continue;
        }
        let Some((entries, next)) = directory(f, base + at) else { continue };
        let one = |f: &mut File, tag: u16| entries.iter().find(|e| e.tag == tag && e.count == 1).and_then(|e| f.number(e, 0));
        for e in &entries {
            match e.tag {
                330 => (0..e.count.min(MOST_DIRS as u64)).for_each(|k| todo.extend(f.number(e, k).map(|x| (x, false)))),
                34665 => todo.extend(f.number(e, 0).map(|x| (x, false))),
                274 if first => found.orientation = f.number(e, 0).and_then(|o| u16::try_from(o).ok()).filter(|o| (1..=8).contains(o)),
                36867 if e.count == 20 && found.taken.is_none() => {
                    let at = f.u32(e.at).and_then(|at| base.checked_add(at as u64));
                    found.taken = at.and_then(|at| f.bytes::<19>(at)).and_then(|b| String::from_utf8(b.to_vec()).ok())
                }
                37500 if e.count > 4 => note = f.u32(e.at).map(|at| (base + at as u64, e.count)),
                _ => {}
            }
        }
        // one that says where it is; or a picture in one strip that is one
        let pair = [(513, 514), (273, 279)].into_iter().find_map(|(a, n)| Some((one(f, a)?, one(f, n)?)));
        if let Some((at, n)) = pair {
            found.add(f, base + at, n);
        }
        todo.extend(next.map(|x| (x, false)))
    }
    f.base = 0;
    Some(note)
}
/// The entries of one directory, and where the next one is.
fn directory(f: &mut File, at: u64) -> Option<(Vec<Entry>, Option<u64>)> {
    let n = f.u16(at)? as u64;
    if n > MOST_ENTRIES {
        return None;
    }
    let mut v = Vec::with_capacity(n as usize);
    for i in 0..n {
        let e = at + 2 + i * 12;
        v.push(Entry { tag: f.u16(e)?, kind: f.u16(e + 2)?, count: f.u32(e + 4)? as u64, at: e + 8 })
    }
    Some((v, f.u32(at + 2 + n * 12).map(u64::from)))
}
/// JPEGs in the note of a maker: nothing but their own marks is known of it.
fn search(f: &mut File, at: u64, n: u64, found: &mut Found) {
    let n = n.min(MOST_NOTE).min(f.len.saturating_sub(at)) as usize;
    let mut b = vec![0; n];
    if !(f.read)(at, &mut b) {
        return;
    }
    let mut i = 0;
    while let Some(k) = b[i..].windows(3).position(|w| w == [0xff, 0xd8, 0xff]) {
        found.add(f, at + (i + k) as u64, (n - i - k) as u64);
        i += k + 3
    }
}
/// Boxes of a CR3: one of Canon's own has the directory of the photo, another one its preview; the first track is its picture as JPEG.
fn canon(f: &mut File, found: &mut Found) -> Option<()> {
    f.big = true;
    // (the first track comes before the others)
    let mut todo = VecDeque::from([(0, f.len, false)]);
    let mut place = None;
    let (mut size, mut n) = (None, 0);
    while let Some((mut at, end, own)) = todo.pop_front() {
        while at + 8 <= end && n < MOST_PARTS {
            n += 1;
            f.big = true;
            let (len, kind) = (f.u32(at)? as u64, f.bytes::<4>(at + 4)?);
            let (len, head) = match len {
                0 => (end - at, 8),
                1 => (f.long(at + 8)?, 16),
                n => (n, 8),
            };
            let (from, to) = (at + head, at.checked_add(len).filter(|e| len >= head && *e <= end)?);
            match &kind {
                b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => todo.push_back((from, to, own)),
                b"uuid" if at > 0 && to - from > 16 => {
                    // (in the first one of them lie boxes; the preview begins a few numbers into the other)
                    if f.bytes::<4>(from + 20)? == *b"CNCV" {
                        todo.push_back((from + 16, to, true))
                    } else if to - from < MOST_NOTE
                        && let Some(b) = f.bytes::<64>(from + 16)
                        && let Some(k) = b.windows(3).position(|w| w == [0xff, 0xd8, 0xff])
                    {
                        found.add(f, from + 16 + k as u64, to - from - 16 - k as u64);
                    }
                }
                b"CMT1" if own => _ = directories(f, from, found),
                // (EXIF; it says nothing of how the photo is turned)
                b"CMT2" if own => {
                    let was = found.orientation;
                    directories(f, from, found);
                    found.orientation = was
                }
                b"stsz" if size.is_none() => size = Some(f.u32(from + 12)? as u64),
                b"co64" if place.is_none() => place = Some(f.long(from + 8)?),
                _ => {}
            }
            at = to
        }
    }
    if let (Some(at), Some(n)) = (place, size) {
        found.add(f, at, n);
    }
    Some(())
}
