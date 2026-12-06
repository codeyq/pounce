//! Directories of TIFF-like files (TIFF, DNG, NEF, ARW, CR2, ...): do they reach beyond the end of the file?
use std::collections::HashSet;

const SUB: u16 = 330;
const STRIP_AT: u16 = 273;
const STRIP_LEN: u16 = 279;
const TILE_AT: u16 = 324;
const TILE_LEN: u16 = 325;
/// Entries of one directory and directories of one file that are looked at; real files have far fewer.
const MOST_ENTRIES: u64 = 4096;
const MOST_DIRS: usize = 64;
/// Pieces of one picture.
const MOST_PIECES: u64 = 1 << 20;

/// Reads file bytes; false when they are not there.
pub type Read<'a> = dyn FnMut(u64, &mut [u8]) -> bool + 'a;

pub(crate) struct File<'a> {
    pub len: u64,
    pub read: &'a mut Read<'a>,
    pub big: bool,
    /// Where its places are counted from.
    pub base: u64,
}
impl File<'_> {
    pub fn bytes<const N: usize>(&mut self, at: u64) -> Option<[u8; N]> {
        let mut b = [0; N];
        (at.checked_add(N as u64)? <= self.len && (self.read)(at, &mut b)).then_some(b)
    }
    pub fn u16(&mut self, at: u64) -> Option<u16> {
        let b = self.bytes::<2>(at)?;
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }
    pub fn u32(&mut self, at: u64) -> Option<u32> {
        let b = self.bytes::<4>(at)?;
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }
    /// Eight bytes, the highest first.
    pub fn long(&mut self, at: u64) -> Option<u64> {
        self.bytes::<8>(at).map(u64::from_be_bytes)
    }
    /// The i-th number of an entry.
    pub fn number(&mut self, e: &Entry, i: u64) -> Option<u64> {
        let size = match e.kind {
            3 => 2,
            4 | 13 => 4,
            _ => return None,
        };
        let at = if e.count.checked_mul(size)? <= 4 { e.at } else { self.base.checked_add(self.u32(e.at)? as u64)? };
        let at = at.checked_add(i.checked_mul(size)?)?;
        if size == 2 { self.u16(at).map(u64::from) } else { self.u32(at).map(u64::from) }
    }
}
/// `at`: where the value, or the place of the values, is.
pub(crate) struct Entry {
    pub tag: u16,
    pub kind: u16,
    pub count: u64,
    pub at: u64,
}
/// An error in words when the file is not whole, or no such file at all. Formats that keep their picture outside of strips and tiles pass.
pub fn intact(len: u64, read: &mut Read) -> Result<(), String> {
    let mut f = File { len, read, big: false, base: 0 };
    let head = f.bytes::<4>(0).ok_or("the file ends in its header")?;
    f.big = match &head {
        b"II\x2a\0" | b"IIU\0" | b"IIRO" | b"IIRS" => false,
        b"MM\0\x2a" => true,
        // not laid out as TIFF after all (or BigTIFF): for the system to judge
        _ => return Ok(()),
    };
    let mut todo = vec![f.u32(4).ok_or("the file ends in its header")? as u64];
    let mut seen = HashSet::new();
    while let Some(at) = todo.pop() {
        if at == 0 || seen.len() >= MOST_DIRS || !seen.insert(at) {
            continue;
        }
        let n = f.u16(at).ok_or("the file ends before its directory")? as u64;
        if n == 0 || n > MOST_ENTRIES {
            return Err("its directory makes no sense".into());
        }
        let (mut place, mut sizes) = (None, None);
        for i in 0..n {
            let e = at + 2 + i * 12;
            let (tag, kind) = (f.u16(e), f.u16(e + 2));
            let (Some(tag), Some(kind), Some(count)) = (tag, kind, f.u32(e + 4)) else { return Err("the file ends in its directory".into()) };
            let e = Entry { tag, kind, count: count as u64, at: e + 8 };
            match e.tag {
                SUB => {
                    for k in 0..e.count.min(MOST_DIRS as u64) {
                        todo.push(f.number(&e, k).ok_or("the file ends before its directories")?)
                    }
                }
                STRIP_AT | TILE_AT => place = Some(e),
                STRIP_LEN | TILE_LEN => sizes = Some(e),
                _ => {}
            }
        }
        if let (Some(p), Some(s)) = (place, sizes) {
            for k in 0..p.count.min(s.count).min(MOST_PIECES) {
                let (Some(p), Some(s)) = (f.number(&p, k), f.number(&s, k)) else { return Err("the file ends before its table of contents".into()) };
                if p.checked_add(s).is_none_or(|end| end > len) {
                    return Err("the file ends before its picture data".into());
                }
            }
        }
        // a chain that leads out of the file is only a lost preview
        if let Some(next) = f.u32(at + 2 + n * 12).map(u64::from).filter(|x| *x < len) {
            todo.push(next)
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn check(d: &[u8]) -> Result<(), String> {
        intact(d.len() as u64, &mut |at, b| d.get(at as usize..at as usize + b.len()).map(|s| b.copy_from_slice(s)).is_some())
    }
    /// One directory with one strip of `n` bytes.
    fn file(n: u32, big: bool) -> Vec<u8> {
        let s = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
        let l = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
        let mut d = if big { b"MM\0\x2a".to_vec() } else { b"II\x2a\0".to_vec() };
        d.extend(l(8));
        d.extend(s(2));
        for (tag, v) in [(STRIP_AT, 38), (STRIP_LEN, n)] {
            d.extend([&s(tag)[..], &s(4), &l(1), &l(v)].concat());
        }
        d.extend(l(0));
        d.resize(38 + n as usize, 7);
        d
    }
    #[test]
    fn whole_and_cut_short() {
        for big in [false, true] {
            let d = file(100, big);
            assert_eq!(check(&d), Ok(()));
            for n in 0..d.len() {
                assert!(check(&d[..n]).is_err(), "{n} of {}", d.len());
            }
        }
        assert_eq!(check(b"FUJIFILMCCD-RAW "), Ok(()));
    }
    #[test]
    fn hostile_directories_end() {
        // a directory that leads to itself, counts and places without measure
        let mut d = file(100, false);
        d[34..38].copy_from_slice(&8u32.to_le_bytes());
        assert_eq!(check(&d), Ok(()));
        let mut x = 0x9e3779b97f4a7c15u64;
        let base = file(64, true);
        for _ in 0..20_000 {
            let mut d = base.clone();
            for _ in 0..1 + x % 6 {
                x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(0x14057b7ef767814f);
                let i = (x >> 33) as usize % d.len();
                d[i] = (x >> 17) as u8;
            }
            let _ = check(&d);
        }
    }
}
