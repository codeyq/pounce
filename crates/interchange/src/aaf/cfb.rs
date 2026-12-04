//! Compound files, as Microsoft's [MS-CFB] "Compound File Binary File Format" describes them (version 3, sectors of 512 bytes, and version 4, of 4096):
//! what an AAF file is kept in. The numbers of clauses are of that document (revision 11.0). Read from strangers: every chain ends, whatever it says, and
//! nothing is as long as it claims before it is there.
use pn_base::*;
use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;

const MAGIC: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
// 2.1: special values of a sector number
const DIFSECT: u32 = 0xffff_fffc;
const FATSECT: u32 = 0xffff_fffd;
const ENDOFCHAIN: u32 = 0xffff_fffe;
const FREESECT: u32 = 0xffff_ffff;
const NOSTREAM: u32 = 0xffff_ffff;
/// 2.2: streams shorter than this lie in the mini stream, in sectors of 64 bytes.
const CUTOFF: u64 = 4096;
const MINI: usize = 64;
/// Entries of the directory that are read.
const ENTRIES: usize = 2_000_000;

pub(crate) type Guid = [u8; 16];
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub name: String,
    /// 1 a storage, 2 a stream, 5 the root.
    pub kind: u8,
    pub clsid: Guid,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    pub size: u64,
}
pub(crate) struct Cfb<'a> {
    data: &'a [u8],
    shift: u32,
    fat: Vec<u32>,
    minifat: Vec<u32>,
    /// The sectors of the mini stream.
    mini: Vec<u32>,
    pub entries: Vec<Entry>,
}
fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}
pub(crate) fn is(b: &[u8]) -> bool {
    b.starts_with(&MAGIC)
}
impl<'a> Cfb<'a> {
    pub fn open(data: &'a [u8]) -> Result<Cfb<'a>> {
        ensure!(is(data) && data.len() >= 512, "it is no compound file");
        // 2.2
        ensure!(u16_at(data, 28) == 0xfffe, "a compound file of this byte order is not read");
        let shift = u16_at(data, 30) as u32;
        ensure!(matches!((u16_at(data, 26), shift), (3, 9) | (4, 12)), "a compound file of version {} with sectors of 2^{shift} bytes is not read", u16_at(data, 26));
        ensure!(u16_at(data, 32) == 6 && u32_at(data, 56) as u64 == CUTOFF, "its mini sectors are not those of the format");
        let mut c = Cfb { data, shift, fat: vec![], minifat: vec![], mini: vec![], entries: vec![] };
        let sectors = (data.len() >> shift) as u32;
        // 2.5: where the FAT is: 109 places in the header, then the sectors of the DIFAT
        let mut places: Vec<u32> = (0..109).map(|i| u32_at(data, 76 + 4 * i)).collect();
        let (mut at, mut left) = (u32_at(data, 68), sectors);
        while at < DIFSECT {
            ensure!(left > 0, "its list of FAT sectors leads back to itself");
            left -= 1;
            let s = c.sector(at)?;
            let n = s.len() / 4 - 1;
            places.extend((0..n).map(|i| u32_at(s, 4 * i)));
            at = u32_at(s, 4 * n)
        }
        for p in places.into_iter().filter(|p| *p < DIFSECT) {
            ensure!(c.fat.len() as u64 <= (sectors as u64 + 1) * 4, "its FAT is larger than the file");
            let s = c.sector(p)?;
            let add: Vec<u32> = s.chunks_exact(4).map(|x| u32_at(x, 0)).collect();
            c.fat.extend(add)
        }
        // 2.6
        let dir = c.chain(u32_at(data, 48))?;
        ensure!(dir.len() << shift <= ENTRIES * 128, "it holds more than {ENTRIES} things");
        for s in &dir {
            let s = c.sector(*s)?;
            let add: Vec<Entry> = s.chunks_exact(128).map(|e| entry(e, shift)).collect();
            c.entries.extend(add)
        }
        ensure!(c.entries.first().is_some_and(|e| e.kind == 5), "it has no root");
        if c.entries[0].start < DIFSECT {
            c.mini = c.chain(c.entries[0].start)?
        }
        let first = u32_at(data, 60);
        if first < DIFSECT {
            for s in c.chain(first)? {
                let s = c.sector(s)?;
                let add: Vec<u32> = s.chunks_exact(4).map(|x| u32_at(x, 0)).collect();
                c.minifat.extend(add)
            }
        }
        Ok(c)
    }
    fn size(&self) -> usize {
        1 << self.shift
    }
    /// 2.2: the header has the place of a whole sector.
    fn sector(&self, n: u32) -> Result<&'a [u8]> {
        let at = (n as usize + 1) << self.shift;
        // (the last one of a file may have been cut where its stream ends)
        self.data.get(at..at + self.size()).with_context(|| format!("sector {n} lies behind the end of the file"))
    }
    fn chain(&self, first: u32) -> Result<Vec<u32>> {
        let (mut v, mut at) = (vec![], first);
        while at < DIFSECT {
            ensure!(v.len() <= self.fat.len(), "a chain of sectors leads back to itself");
            v.push(at);
            at = *self.fat.get(at as usize).with_context(|| format!("sector {at} is in no FAT"))?
        }
        ensure!(at == ENDOFCHAIN, "a chain of sectors does not end");
        Ok(v)
    }
    /// What lies in a storage, by name.
    pub fn children(&self, i: usize) -> Result<Vec<usize>> {
        let (mut out, mut todo) = (vec![], vec![self.entries[i].child]);
        while let Some(n) = todo.pop().filter(|_| true) {
            if n == NOSTREAM {
                continue;
            }
            let e = self.entries.get(n as usize).filter(|e| matches!(e.kind, 1 | 2)).context("a storage names an entry that does not exist")?;
            ensure!(out.len() <= self.entries.len(), "a storage holds itself");
            out.push(n as usize);
            todo.extend([e.left, e.right]);
        }
        Ok(out)
    }
    /// The bytes of a stream, `most` of them at most (an error where it has more).
    pub fn stream(&self, i: usize, most: u64) -> Result<Vec<u8>> {
        let mut out = vec![];
        self.each(i, most, &mut |b| {
            out.extend_from_slice(b);
            Ok(())
        })?;
        Ok(out)
    }
    /// The same piece by piece.
    pub fn each(&self, i: usize, most: u64, f: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        let e = self.entries.get(i).filter(|e| e.kind == 2).context("it is no stream")?;
        ensure!(e.size <= most, "a stream has {} bytes, at most {most} are read", e.size);
        ensure!(e.size <= self.data.len() as u64, "a stream claims {} bytes of a file of {}", e.size, self.data.len());
        let mut left = e.size as usize;
        if e.size >= CUTOFF {
            let mut at = e.start;
            let mut n = 0;
            while left > 0 {
                ensure!(at < DIFSECT && n <= self.fat.len(), "a stream ends before its length");
                n += 1;
                let k = left.min(self.size());
                let from = (at as usize + 1) << self.shift;
                f(self.data.get(from..from + k).context("a stream lies behind the end of the file")?)?;
                left -= k;
                at = *self.fat.get(at as usize).context("a stream ends before its length")?
            }
            return Ok(());
        }
        let per = self.size() / MINI;
        let (mut at, mut n) = (e.start, 0);
        while left > 0 {
            ensure!(at < DIFSECT && n <= self.minifat.len(), "a stream ends before its length");
            n += 1;
            let k = left.min(MINI);
            let s = *self.mini.get(at as usize / per).context("a stream lies behind the end of the mini stream")?;
            let s = self.sector(s)?;
            f(&s[at as usize % per * MINI..][..k])?;
            left -= k;
            at = *self.minifat.get(at as usize).context("a stream ends before its length")?
        }
        Ok(())
    }
}
fn entry(e: &[u8], shift: u32) -> Entry {
    // 2.6.1: the name is UTF-16 with a nought behind it
    let n = (u16_at(e, 64) as usize / 2).saturating_sub(1).min(31);
    let name: Vec<u16> = (0..n).map(|i| u16_at(e, 2 * i)).collect();
    let mut clsid = [0; 16];
    clsid.copy_from_slice(&e[80..96]);
    let size = u32_at(e, 120) as u64 | (u32_at(e, 124) as u64) << 32;
    // (in version 3 the upper half may be anything)
    let size = if shift == 9 { size & 0xffff_ffff } else { size };
    Entry { name: String::from_utf16_lossy(&name), kind: e[66], clsid, left: u32_at(e, 68), right: u32_at(e, 72), child: u32_at(e, 76), start: u32_at(e, 116), size }
}

// ------------------------------------------------------------------ writing
/// What a stream holds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    Bytes(Vec<u8>),
    /// So many bytes of a file from here.
    File { path: PathBuf, from: u64, len: u64 },
}
impl Content {
    fn len(&self) -> u64 {
        match self {
            Content::Bytes(b) => b.len() as u64,
            Content::File { len, .. } => *len,
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) enum Item {
    Storage(Storage),
    Stream(Content),
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Storage {
    pub clsid: Guid,
    pub items: Vec<(String, Item)>,
}
struct Out<'s> {
    name: Vec<u16>,
    kind: u8,
    clsid: Guid,
    color: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    size: u64,
    content: Option<&'s Content>,
}
/// 2.6.4: shorter names first, then by the codes of their capitals.
fn order(a: &[u16], b: &[u16]) -> std::cmp::Ordering {
    let up = |c: &u16| char::from_u32(*c as u32).map_or(*c, |x| { let mut u = x.to_uppercase(); match (u.next(), u.next()) { (Some(v), None) if (v as u32) < 0x1_0000 => v as u16, _ => *c } });
    a.len().cmp(&b.len()).then_with(|| a.iter().map(up).cmp(b.iter().map(up)))
}
const SHIFT: u32 = 12;
const SIZE: usize = 1 << SHIFT;
/// Writes a compound file of version 4. `root` is the root storage, `header` the class of the header (AAF says there which kind of file it is).
pub(crate) fn write<W: Write + Seek>(w: &mut W, root: &Storage, header: Guid) -> Result<()> {
    let mut dir: Vec<Out> = vec![];
    let utf = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    fn made(name: Vec<u16>, kind: u8, clsid: Guid, content: Option<&Content>) -> Out<'_> {
        Out { name, kind, clsid, color: 1, left: NOSTREAM, right: NOSTREAM, child: NOSTREAM, start: if kind == 1 { 0 } else { ENDOFCHAIN }, size: content.map_or(0, Content::len), content }
    }
    dir.push(made(utf("Root Entry"), 5, root.clsid, None));
    let mut todo: Vec<(usize, &Storage)> = vec![(0, root)];
    while let Some((at, s)) = todo.pop() {
        let mut ids: Vec<usize> = vec![];
        for (name, item) in &s.items {
            let n = utf(name);
            ensure!(!n.is_empty() && n.len() <= 31 && !name.contains(['/', '\\', ':', '!']), "'{name}' is no name in a compound file");
            ids.push(dir.len());
            match item {
                Item::Storage(x) => {
                    todo.push((dir.len(), x));
                    dir.push(made(n, 1, x.clsid, None))
                }
                Item::Stream(c) => dir.push(made(n, 2, [0; 16], Some(c))),
            }
        }
        ids.sort_by(|a, b| order(&dir[*a].name, &dir[*b].name));
        ensure!(ids.windows(2).all(|w| order(&dir[w[0]].name, &dir[w[1]].name).is_lt()), "two things of a storage have one name");
        dir[at].child = tree(&mut dir, &ids)
    }
    // 2.6: the entries fill whole sectors
    let per = SIZE / 128;
    let mut fat: Vec<u32> = vec![];
    let mut take = |n: usize, fat: &mut Vec<u32>| -> u32 {
        if n == 0 {
            return ENDOFCHAIN;
        }
        let first = fat.len() as u32;
        (0..n).for_each(|i| fat.push(if i + 1 == n { ENDOFCHAIN } else { first + i as u32 + 1 }));
        first
    };
    let dir_at = take(dir.len().div_ceil(per), &mut fat);
    // streams that are small lie in the mini stream, one behind the other
    let (mut mini, mut minifat): (Vec<u8>, Vec<u32>) = (vec![], vec![]);
    for e in dir.iter_mut().filter(|e| e.kind == 2 && e.size > 0 && e.size < CUTOFF) {
        let n = (e.size as usize).div_ceil(MINI);
        let first = minifat.len() as u32;
        (0..n).for_each(|i| minifat.push(if i + 1 == n { ENDOFCHAIN } else { first + i as u32 + 1 }));
        e.start = first;
        let bytes = match e.content {
            Some(Content::Bytes(b)) => b.clone(),
            Some(Content::File { path, from, len }) => read_part(path, *from, *len)?,
            None => vec![],
        };
        mini.extend_from_slice(&bytes);
        mini.resize(minifat.len() * MINI, 0)
    }
    let mini_at = take(mini.len().div_ceil(SIZE), &mut fat);
    let minifat_sectors = (minifat.len() * 4).div_ceil(SIZE);
    let minifat_at = take(minifat_sectors, &mut fat);
    (dir[0].start, dir[0].size) = (mini_at, mini.len() as u64);
    for e in dir.iter_mut().filter(|e| e.kind == 2 && e.size >= CUTOFF) {
        e.start = take((e.size as usize).div_ceil(SIZE), &mut fat)
    }
    // the FAT holds itself and the sectors that say where it is
    let (mut fats, mut difats) = (0usize, 0usize);
    loop {
        let need = (fat.len() + fats + difats).div_ceil(SIZE / 4);
        let more = need.saturating_sub(109).div_ceil(SIZE / 4 - 1);
        if (need, more) == (fats, difats) {
            break;
        }
        (fats, difats) = (need, more)
    }
    let fat_at = fat.len() as u32;
    fat.extend(std::iter::repeat_n(FATSECT, fats));
    let difat_at = fat.len() as u32;
    fat.extend(std::iter::repeat_n(DIFSECT, difats));
    fat.resize(fats * (SIZE / 4), FREESECT);
    // 2.2: the header, in the place of a sector
    let mut h = vec![0u8; SIZE];
    h[..8].copy_from_slice(&MAGIC);
    h[8..24].copy_from_slice(&header);
    let mut p16 = |i: usize, v: u16| h[i..i + 2].copy_from_slice(&v.to_le_bytes());
    p16(24, 0x3e);
    p16(26, 4);
    p16(28, 0xfffe);
    p16(30, SHIFT as u16);
    p16(32, 6);
    let mut p32 = |i: usize, v: u32| h[i..i + 4].copy_from_slice(&v.to_le_bytes());
    p32(40, dir.len().div_ceil(per) as u32);
    p32(44, fats as u32);
    p32(48, dir_at);
    p32(56, CUTOFF as u32);
    p32(60, minifat_at);
    p32(64, minifat_sectors as u32);
    p32(68, if difats > 0 { difat_at } else { ENDOFCHAIN });
    p32(72, difats as u32);
    (0..109).for_each(|i| p32(76 + 4 * i, if i < fats { fat_at + i as u32 } else { FREESECT }));
    w.write_all(&h)?;
    let seek = |w: &mut W, s: u32| w.seek(SeekFrom::Start((s as u64 + 1) << SHIFT));
    // the directory
    let mut b: Vec<u8> = Vec::with_capacity(dir.len() * 128);
    for e in &dir {
        let at = b.len();
        e.name.iter().for_each(|c| b.extend(c.to_le_bytes()));
        b.resize(at + 64, 0);
        b.extend(((e.name.len() as u16 + 1) * 2).to_le_bytes());
        b.extend([e.kind, e.color]);
        [e.left, e.right, e.child].iter().for_each(|x| b.extend(x.to_le_bytes()));
        b.extend(e.clsid);
        // state, times
        b.extend([0; 20]);
        b.extend(e.start.to_le_bytes());
        b.extend(e.size.to_le_bytes())
    }
    while b.len() % SIZE != 0 {
        // (an entry that nobody uses)
        let at = b.len();
        b.resize(at + 128, 0);
        (68..80).for_each(|i| b[at + i] = 0xff)
    }
    w.write_all(&b)?;
    let padded = |mut v: Vec<u8>| {
        v.resize(v.len().next_multiple_of(SIZE), 0);
        v
    };
    w.write_all(&padded(mini))?;
    let words = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut m = minifat;
    m.resize(minifat_sectors * (SIZE / 4), FREESECT);
    w.write_all(&words(&m))?;
    for e in dir.iter().filter(|e| e.kind == 2 && e.size >= CUTOFF) {
        seek(w, e.start)?;
        match e.content {
            Some(Content::Bytes(b)) => w.write_all(b)?,
            Some(Content::File { path, from, len }) => copy_part(w, path, *from, *len)?,
            None => {}
        }
        let rest = (e.size as usize).next_multiple_of(SIZE) - e.size as usize;
        w.write_all(&vec![0; rest])?
    }
    seek(w, fat_at)?;
    w.write_all(&words(&fat))?;
    // 2.5: the sectors behind the 109 places of the header
    let mut places: Vec<u32> = (109..fats.max(109)).map(|i| fat_at + i as u32).collect();
    places.resize(difats * (SIZE / 4 - 1), FREESECT);
    for (i, c) in places.chunks(SIZE / 4 - 1).enumerate() {
        let next = if i + 1 < difats { difat_at + i as u32 + 1 } else { ENDOFCHAIN };
        w.write_all(&words(c))?;
        w.write_all(&next.to_le_bytes())?
    }
    Ok(())
}
fn copy_part<W: Write>(w: &mut W, path: &std::path::Path, from: u64, len: u64) -> Result<()> {
    use std::io::Read;
    let (mut f, _) = pn_base::bounded::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    f.seek(SeekFrom::Start(from))?;
    let n = std::io::copy(&mut f.take(len), w)?;
    ensure!(n == len, "{} ended before all of it was copied", path.display());
    Ok(())
}
fn read_part(path: &std::path::Path, from: u64, len: u64) -> Result<Vec<u8>> {
    let mut v = vec![];
    copy_part(&mut v, path, from, len)?;
    Ok(v)
}
/// 2.6.4: what a storage holds as a red-black tree: as even as it can be, the lowest row red where it is not full.
fn tree(dir: &mut [Out], ids: &[usize]) -> u32 {
    if ids.is_empty() {
        return NOSTREAM;
    }
    let deepest = ids.len().ilog2();
    let full = (ids.len() + 1).is_power_of_two();
    let mut root = NOSTREAM;
    // (what, the parent and the side, how deep)
    let mut todo: Vec<(std::ops::Range<usize>, Option<(usize, bool)>, u32)> = vec![(0..ids.len(), None, 0)];
    while let Some((r, up, deep)) = todo.pop() {
        if r.is_empty() {
            continue;
        }
        let mid = r.start + r.len() / 2;
        let me = ids[mid];
        dir[me].color = if !full && deep == deepest { 0 } else { 1 };
        match up {
            None => root = me as u32,
            Some((p, true)) => dir[p].left = me as u32,
            Some((p, false)) => dir[p].right = me as u32,
        }
        todo.push((r.start..mid, Some((me, true)), deep + 1));
        todo.push((mid + 1..r.end, Some((me, false)), deep + 1));
    }
    root
}
/// What lies in a storage by name, made once for the storages that are looked into.
pub(crate) fn by_name(c: &Cfb, i: usize) -> Result<HashMap<String, usize>> {
    Ok(c.children(i)?.into_iter().map(|k| (c.entries[k].name.clone(), k)).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn file(root: &Storage) -> Vec<u8> {
        let mut w = std::io::Cursor::new(vec![]);
        write(&mut w, root, [7; 16]).unwrap();
        w.into_inner()
    }
    fn sample(n: usize) -> Storage {
        let mut s = Storage { clsid: [3; 16], items: vec![] };
        for i in 0..n {
            let bytes: Vec<u8> = (0..i * 37 % 9000).map(|k| (k * 7 + i) as u8).collect();
            s.items.push((format!("stream {i}"), Item::Stream(Content::Bytes(bytes))));
        }
        let mut t = Storage { clsid: [4; 16], items: vec![("in it".into(), Item::Stream(Content::Bytes(b"abc".to_vec())))] };
        t.items.push(("empty".into(), Item::Stream(Content::Bytes(vec![]))));
        s.items.push(("Ünter".into(), Item::Storage(t)));
        s
    }
    #[test]
    fn what_is_written_is_read() {
        for n in [0, 1, 2, 7, 8, 60, 600] {
            let s = sample(n);
            let b = file(&s);
            assert_eq!(b.len() % SIZE, 0);
            let c = Cfb::open(&b).unwrap();
            assert_eq!((c.entries[0].clsid, &b[8..24]), ([3; 16], &[7u8; 16][..]));
            let m = by_name(&c, 0).unwrap();
            assert_eq!(m.len(), n + 1);
            for (name, item) in &s.items {
                match item {
                    Item::Stream(Content::Bytes(x)) => assert_eq!(&c.stream(m[name], 1 << 30).unwrap(), x, "{name}"),
                    _ => {
                        let u = by_name(&c, m[name]).unwrap();
                        assert_eq!((c.entries[m[name]].clsid, c.stream(u["in it"], 99).unwrap(), c.stream(u["empty"], 99).unwrap()), ([4; 16], b"abc".to_vec(), vec![]));
                    }
                }
            }
        }
    }
    #[test]
    fn large_streams_and_parts_of_files() {
        let d = std::env::temp_dir().join(format!("pounce-cfb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("big");
        // more than the header has places for: 109 sectors of the FAT are 446 MB, so the FAT is asked for a file that has more of them
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&f, &big).unwrap();
        let s = Storage { items: vec![("a".into(), Item::Stream(Content::File { path: f.clone(), from: 1000, len: 2_500_000 })), ("b".into(), Item::Stream(Content::File { path: f.clone(), from: 5, len: 100 }))], ..Default::default() };
        let b = file(&s);
        let c = Cfb::open(&b).unwrap();
        let m = by_name(&c, 0).unwrap();
        assert!(c.stream(m["a"], 1 << 30).unwrap() == big[1000..2_501_000] && c.stream(m["b"], 100).unwrap() == big[5..105]);
        assert!(c.stream(m["a"], 1000).is_err(), "more than it may have");
        let gone = Storage { items: vec![("a".into(), Item::Stream(Content::File { path: f, from: 2_999_000, len: 5000 }))], ..Default::default() };
        assert!(write(&mut std::io::Cursor::new(vec![]), &gone, [0; 16]).unwrap_err().to_string().contains("ended before"));
        std::fs::remove_file(d.join("big")).unwrap();
    }
    /// Damaged anywhere, it is read or refused: no panic, no loop, no more memory than the file is large.
    #[test]
    fn damaged_files_end() {
        let b = file(&sample(40));
        let mut r = 0x2545_f491u32;
        let mut next = move || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            r
        };
        let began = std::time::Instant::now();
        let mut opened = 0;
        for k in 0..6000 {
            let mut x = b.clone();
            for _ in 0..1 + next() % 8 {
                // the header, the directory and the tables are small parts of it: they are hit most
                let i = match k % 3 {
                    0 => next() as usize % 512,
                    1 => SIZE + next() as usize % (2 * SIZE),
                    _ => next() as usize % x.len(),
                };
                x[i] = [0, 0xff, 0xfe, 1, (next() % 256) as u8][next() as usize % 5]
            }
            if next() % 10 == 0 {
                x.truncate(next() as usize % x.len())
            }
            let Ok(c) = Cfb::open(&x) else { continue };
            opened += 1;
            for i in 0..c.entries.len() {
                let _ = c.children(i);
                let _ = c.stream(i, 1 << 24);
            }
        }
        assert!(opened > 500 && began.elapsed().as_secs() < 60, "{opened} {:?}", began.elapsed());
    }
    #[test]
    fn names_are_those_of_the_format() {
        let s = |n: &str| Storage { items: vec![(n.into(), Item::Stream(Content::Bytes(vec![])))], ..Default::default() };
        for n in ["", "a/b", "this name is longer than thirty-one"] {
            assert!(write(&mut std::io::Cursor::new(vec![]), &s(n), [0; 16]).is_err(), "{n}");
        }
        let twice = Storage { items: vec![("A".into(), Item::Stream(Content::Bytes(vec![]))), ("a".into(), Item::Stream(Content::Bytes(vec![])))], ..Default::default() };
        assert!(write(&mut std::io::Cursor::new(vec![]), &twice, [0; 16]).unwrap_err().to_string().contains("one name"));
    }
}
