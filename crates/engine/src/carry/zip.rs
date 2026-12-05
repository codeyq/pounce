//! Zip archives of any size, stored without compression: media do not get smaller, and every byte lies where a checksum can find it. The
//! writer streams into a file that appears under its name only when it is whole; the reader trusts nothing that an archive says about itself.
use crate::hash::{Sum, Verify};
use pn_base::*;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOCAL: u32 = 0x0403_4B50;
const CENTRAL: u32 = 0x0201_4B50;
const END: u32 = 0x0605_4B50;
const END64: u32 = 0x0606_4B50;
const LOCATOR64: u32 = 0x0706_4B50;
/// 1980-01-01, the first day there is: the same input gives the same bytes.
const DATE: u16 = 0x0021;
const UTF8: u16 = 1 << 11;
const MAX_ENTRIES: u64 = 4_000_000;
const MAX_DIRECTORY: u64 = 1 << 30;

static CRC: std::sync::LazyLock<[[u32; 256]; 8]> = std::sync::LazyLock::new(|| {
    let mut t = [[0u32; 256]; 8];
    for i in 0..256 {
        let mut c = i as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
        t[0][i] = c;
    }
    for i in 0..256 {
        for k in 1..8 {
            t[k][i] = (t[k - 1][i] >> 8) ^ t[0][(t[k - 1][i] & 255) as usize];
        }
    }
    t
});
/// Incremental CRC-32, eight bytes at a time.
#[derive(Copy, Clone)]
pub struct Crc(u32);
impl Default for Crc {
    fn default() -> Crc {
        Crc(!0)
    }
}
impl Crc {
    pub fn update(&mut self, d: &[u8]) {
        let t = &*CRC;
        let mut c = self.0;
        let mut it = d.chunks_exact(8);
        for b in &mut it {
            let x = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) ^ c;
            c = t[7][(x & 255) as usize]
                ^ t[6][(x >> 8 & 255) as usize]
                ^ t[5][(x >> 16 & 255) as usize]
                ^ t[4][(x >> 24) as usize]
                ^ t[3][b[4] as usize]
                ^ t[2][b[5] as usize]
                ^ t[1][b[6] as usize]
                ^ t[0][b[7] as usize];
        }
        for b in it.remainder() {
            c = (c >> 8) ^ t[0][((c ^ *b as u32) & 255) as usize];
        }
        self.0 = c;
    }
    pub fn finish(self) -> u32 {
        !self.0
    }
}
fn put(v: &mut Vec<u8>, fields: &[(u64, usize)]) {
    for (x, n) in fields {
        v.extend(&x.to_le_bytes()[..*n]);
    }
}
struct Done {
    name: String,
    crc: u32,
    size: u64,
    at: u64,
}
pub struct Writer {
    out: Output,
    done: Vec<Done>,
    at: u64,
    buf: Vec<u8>,
}
impl Writer {
    pub fn create(path: &Path) -> Result<Writer> {
        ensure!(std::fs::symlink_metadata(path).is_err(), "{} is there already; choose another name, nothing is written over", path.display());
        Ok(Writer { out: Output::create(path, Taken::Fail)?, done: vec![], at: 0, buf: vec![0; 1 << 20] })
    }
    /// In place of the file that is there now, when it is complete (what comes to its place meanwhile stays, and this one gets a number).
    pub fn over(path: &Path) -> Result<Writer> {
        Ok(Writer { out: Output::create(path, Taken::Only(Seen::of(path)))?, done: vec![], at: 0, buf: vec![0; 1 << 20] })
    }
    /// Adds a file of a known size; `step` is told about the bytes that were written and may stop it. Returns its xxHash64.
    pub fn add(&mut self, name: &str, size: u64, src: &mut dyn Read, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<String> {
        ensure!(name.len() <= 4096 && !self.done.iter().any(|d| d.name == name), "'{name}' cannot be a name in a package");
        let start = self.at;
        let large = size >= u32::MAX as u64;
        let extra = if large { 20 } else { 0 };
        let head = |crc: u32| {
            let mut h = vec![];
            let s32 = if large { u32::MAX as u64 } else { size };
            put(&mut h, &[(LOCAL as u64, 4), (if large { 45 } else { 20 }, 2), (UTF8 as u64, 2), (0, 2), (0, 2), (DATE as u64, 2), (crc as u64, 4), (s32, 4), (s32, 4)]);
            put(&mut h, &[(name.len() as u64, 2), (extra, 2)]);
            h.extend(name.as_bytes());
            if large {
                put(&mut h, &[(1, 2), (16, 2), (size, 8), (size, 8)]);
            }
            h
        };
        let mut at = start + head(0).len() as u64;
        let (mut crc, mut sum, mut left) = (Crc::default(), Sum::new(Verify::Xxh64), size);
        while left > 0 {
            let want = self.buf.len().min(left.min(1 << 20) as usize);
            let n = src.read(&mut self.buf[..want]).with_context(|| format!("cannot read {name}"))?;
            ensure!(n > 0, "{name} has fewer bytes than it had: it changed meanwhile");
            crc.update(&self.buf[..n]);
            sum.update(&self.buf[..n]);
            self.out.write_all_at(&self.buf[..n], at).with_context(|| format!("cannot write {}", self.out.path().display()))?;
            at += n as u64;
            left -= n as u64;
            step(n as u64)?;
        }
        ensure!(src.read(&mut self.buf[..1])? == 0, "{name} has more bytes than it had: it changed meanwhile");
        let crc = crc.finish();
        self.out.write_all_at(&head(crc), start).with_context(|| format!("cannot write {}", self.out.path().display()))?;
        self.at = at;
        self.done.push(Done { name: name.into(), crc, size, at: start });
        Ok(sum.hex())
    }
    pub fn add_bytes(&mut self, name: &str, b: &[u8]) -> Result<String> {
        self.add(name, b.len() as u64, &mut &b[..], &mut |_| Ok(()))
    }
    /// Writes the directory; `check` reads what is there before it gets its name.
    pub fn finish(self, check: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
        let mut d = vec![];
        for e in &self.done {
            let (big, far) = (e.size >= u32::MAX as u64, e.at >= u32::MAX as u64);
            let mut extra = vec![];
            if big || far {
                let n = 16 * big as u64 + 8 * far as u64;
                put(&mut extra, &[(1, 2), (n, 2)]);
                if big {
                    put(&mut extra, &[(e.size, 8), (e.size, 8)]);
                }
                if far {
                    put(&mut extra, &[(e.at, 8)]);
                }
            }
            let v = if extra.is_empty() { 20 } else { 45 };
            let s32 = if big { u32::MAX as u64 } else { e.size };
            put(&mut d, &[(CENTRAL as u64, 4), (v, 2), (v, 2), (UTF8 as u64, 2), (0, 2), (0, 2), (DATE as u64, 2), (e.crc as u64, 4), (s32, 4), (s32, 4)]);
            put(&mut d, &[(e.name.len() as u64, 2), (extra.len() as u64, 2), (0, 2), (0, 2), (0, 2), (0, 4), (if far { u32::MAX as u64 } else { e.at }, 4)]);
            d.extend(e.name.as_bytes());
            d.extend(extra);
        }
        let (n, size, start) = (self.done.len() as u64, d.len() as u64, self.at);
        if n >= 0xFFFF || size >= u32::MAX as u64 || start >= u32::MAX as u64 {
            let here = start + size;
            put(&mut d, &[(END64 as u64, 4), (44, 8), (45, 2), (45, 2), (0, 4), (0, 4), (n, 8), (n, 8), (size, 8), (start, 8)]);
            put(&mut d, &[(LOCATOR64 as u64, 4), (0, 4), (here, 8), (1, 4)]);
        }
        let (n16, s32, a32) = (n.min(0xFFFF), size.min(u32::MAX as u64), start.min(u32::MAX as u64));
        put(&mut d, &[(END as u64, 4), (0, 2), (0, 2), (n16, 2), (n16, 2), (s32, 4), (a32, 4), (0, 2)]);
        self.out.write_all_at(&d, self.at).with_context(|| format!("cannot write {}", self.out.path().display()))?;
        check(self.out.temporary())?;
        self.out.commit()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    crc: u32,
    at: u64,
}
pub struct Reader {
    f: File,
    len: u64,
    pub entries: Vec<Entry>,
}
fn le(b: &[u8], at: usize, n: usize) -> Result<u64> {
    let s = b.get(at..at + n).context("the archive is damaged: its directory ends early")?;
    Ok(s.iter().rev().fold(0, |v, b| v << 8 | *b as u64))
}
impl Reader {
    pub fn open(path: &Path) -> Result<Reader> {
        let (mut f, len) = pn_base::bounded::open(path).map_err(|e| anyhow!("{}: {}", path.display(), crate::walk::why(&e)))?;
        let entries = directory(&mut f, len).with_context(|| format!("{} is not a package that can be read", path.display()))?;
        Ok(Reader { f, len, entries })
    }
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }
    fn data_at(&mut self, e: &Entry) -> Result<u64> {
        let mut h = [0u8; 30];
        self.f.seek(SeekFrom::Start(e.at))?;
        self.f.read_exact(&mut h)?;
        ensure!(le(&h, 0, 4)? == LOCAL as u64 && le(&h, 8, 2)? == 0, "'{}': the archive is damaged", e.name);
        let at = e.at + 30 + le(&h, 26, 2)? + le(&h, 28, 2)?;
        ensure!(at.checked_add(e.size).is_some_and(|x| x <= self.len), "'{}' reaches behind the end of the archive", e.name);
        Ok(at)
    }
    /// Reads an entry through `to`; both of its checksums are known afterwards: the archive's is compared, xxHash64 is returned.
    pub fn read(&mut self, name: &str, to: &mut dyn Write, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<String> {
        let e = self.entry(name).cloned().with_context(|| format!("there is no '{name}' in the package"))?;
        let at = self.data_at(&e)?;
        self.f.seek(SeekFrom::Start(at))?;
        let (mut crc, mut sum, mut left) = (Crc::default(), Sum::new(Verify::Xxh64), e.size);
        let mut buf = vec![0u8; 1 << 20];
        while left > 0 {
            let want = buf.len().min(left.min(1 << 20) as usize);
            let n = self.f.read(&mut buf[..want])?;
            ensure!(n > 0, "'{name}' ends early");
            crc.update(&buf[..n]);
            sum.update(&buf[..n]);
            to.write_all(&buf[..n]).with_context(|| format!("cannot write what '{name}' holds"))?;
            left -= n as u64;
            step(n as u64)?;
        }
        ensure!(crc.finish() == e.crc, "'{name}' is damaged: its checksum is another one");
        Ok(sum.hex())
    }
    pub fn bytes(&mut self, name: &str, limit: u64) -> Result<Vec<u8>> {
        let e = self.entry(name).with_context(|| format!("there is no '{name}' in the package"))?;
        ensure!(e.size <= limit, "'{name}' has {} bytes; up to {limit} are read", e.size);
        let mut v = Vec::with_capacity(e.size as usize);
        self.read(name, &mut v, &mut |_| Ok(()))?;
        Ok(v)
    }
}
fn directory(f: &mut File, len: u64) -> Result<Vec<Entry>> {
    ensure!(len >= 22, "it is too short");
    // the end record is followed by a comment of at most 64 KiB
    let from = len.saturating_sub(22 + 0xFFFF + 20);
    let mut tail = vec![0; (len - from) as usize];
    f.seek(SeekFrom::Start(from))?;
    f.read_exact(&mut tail)?;
    let end = (0..=tail.len() - 22).rev().find(|i| le(&tail, *i, 4).is_ok_and(|x| x == END as u64)).context("it is not an archive, or a part of it is missing")?;
    let (mut n, mut size, mut start) = (le(&tail, end + 10, 2)?, le(&tail, end + 12, 4)?, le(&tail, end + 16, 4)?);
    if end >= 20 && le(&tail, end - 20, 4)? == LOCATOR64 as u64 {
        let at = le(&tail, end - 12, 8)?;
        ensure!(at.checked_add(56).is_some_and(|x| x <= len), "its directory is damaged");
        let mut b = [0u8; 56];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut b)?;
        ensure!(le(&b, 0, 4)? == END64 as u64, "its directory is damaged");
        (n, size, start) = (le(&b, 32, 8)?, le(&b, 40, 8)?, le(&b, 48, 8)?);
    }
    ensure!(n <= MAX_ENTRIES && size <= MAX_DIRECTORY && start.checked_add(size).is_some_and(|x| x <= len), "its directory is damaged");
    let mut d = vec![0; size as usize];
    f.seek(SeekFrom::Start(start))?;
    f.read_exact(&mut d)?;
    let (mut out, mut names, mut i) = (vec![], HashSet::new(), 0usize);
    for _ in 0..n {
        ensure!(le(&d, i, 4)? == CENTRAL as u64, "its directory is damaged");
        let (flags, method) = (le(&d, i + 8, 2)?, le(&d, i + 10, 2)?);
        let (crc, packed, mut size) = (le(&d, i + 16, 4)? as u32, le(&d, i + 20, 4)?, le(&d, i + 24, 4)?);
        let (nl, xl, cl) = (le(&d, i + 28, 2)? as usize, le(&d, i + 30, 2)? as usize, le(&d, i + 32, 2)? as usize);
        let mut at = le(&d, i + 42, 4)?;
        let name = d.get(i + 46..i + 46 + nl).context("its directory is damaged")?;
        let name = std::str::from_utf8(name).ok().context("a name in it is not text")?.to_string();
        let mut packed = packed;
        let extra = d.get(i + 46 + nl..i + 46 + nl + xl).context("its directory is damaged")?;
        let mut k = 0;
        while k + 4 <= extra.len() {
            let (id, l) = (le(extra, k, 2)?, le(extra, k + 2, 2)? as usize);
            if id == 1 {
                let mut q = k + 4;
                for v in [&mut size, &mut packed, &mut at] {
                    if *v == u32::MAX as u64 && q + 8 <= k + 4 + l {
                        *v = le(extra, q, 8)?;
                        q += 8;
                    }
                }
            }
            k += 4 + l;
        }
        i += 46 + nl + xl + cl;
        // folders are made as they are needed
        if name.ends_with('/') && size == 0 {
            continue;
        }
        ensure!(flags & 1 == 0, "'{name}' is encrypted");
        ensure!(method == 0 && packed == size, "'{name}' was packed again by another program; unpack the file there and open the folder instead");
        ensure!(at.checked_add(size).is_some_and(|x| x <= start), "'{name}' reaches into the directory");
        ensure!(names.insert(name.to_lowercase()), "'{name}' is there twice");
        out.push(Entry { name, size, crc, at });
    }
    let mut spans: Vec<(u64, u64)> = out.iter().map(|e| (e.at, e.size)).collect();
    spans.sort_unstable();
    ensure!(spans.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0 && w[0].0 < w[1].0), "entries of it lie over each other");
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-zip-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn checksums() {
        let mut c = Crc::default();
        c.update(b"1234");
        c.update(b"56789");
        assert_eq!(c.finish(), 0xCBF4_3926);
        let long: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        let mut plain = !0u32;
        for b in &long {
            plain ^= *b as u32;
            for _ in 0..8 {
                plain = (plain >> 1) ^ (0xEDB8_8320 & (plain & 1).wrapping_neg());
            }
        }
        let mut c = Crc::default();
        c.update(&long[..13]);
        c.update(&long[13..]);
        assert_eq!(c.finish(), !plain);
    }
    #[test]
    fn round_trip_and_system_tools_agree() {
        let d = tmp("rt");
        let p = d.join("a.zip");
        let mut w = Writer::create(&p).unwrap();
        let a = w.add_bytes("project.json", b"{}").unwrap();
        w.add_bytes("Media/\u{957f}.mov", &[7u8; 3_000_001]).unwrap();
        assert!(w.add_bytes("project.json", b"again").is_err());
        assert_eq!(w.finish(|_| Ok(())).unwrap(), p);
        let mut r = Reader::open(&p).unwrap();
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.bytes("project.json", 10).unwrap(), b"{}");
        let mut sink = vec![];
        assert_eq!(r.read("project.json", &mut sink, &mut |_| Ok(())).unwrap(), a);
        assert!(r.bytes("Media/\u{957f}.mov", 100).is_err());
        assert_eq!(r.bytes("Media/\u{957f}.mov", 1 << 30).unwrap().len(), 3_000_001);
        // what is written is an archive for everybody
        if let Ok(o) = std::process::Command::new("/usr/bin/unzip").arg("-t").arg(&p).output() {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        }
        // never over something
        assert!(Writer::create(&p).err().unwrap().to_string().contains("written over"));
        // the same bytes every time
        let q = d.join("b.zip");
        let mut w = Writer::create(&q).unwrap();
        w.add_bytes("project.json", b"{}").unwrap();
        w.add_bytes("Media/\u{957f}.mov", &[7u8; 3_000_001]).unwrap();
        w.finish(|_| Ok(())).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), std::fs::read(&q).unwrap());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn stopped_and_failed_writers_leave_nothing() {
        let d = tmp("stop");
        let p = d.join("a.zip");
        let mut w = Writer::create(&p).unwrap();
        assert!(w.add("x", 5_000_000, &mut std::io::repeat(1).take(5_000_000), &mut |_| bail!("cancelled")).is_err());
        drop(w);
        let mut w = Writer::create(&p).unwrap();
        assert!(w.add("short", 10, &mut &b"123"[..], &mut |_| Ok(())).unwrap_err().to_string().contains("changed"));
        drop(w);
        let mut w = Writer::create(&p).unwrap();
        w.add_bytes("x", b"1").unwrap();
        assert!(w.finish(|_| bail!("not what it should be")).is_err());
        output::simulate_full(&d, Some(1000));
        let mut w = Writer::create(&p).unwrap();
        assert!(w.add("x", 100_000, &mut std::io::repeat(1).take(100_000), &mut |_| Ok(())).is_err());
        drop(w);
        output::simulate_full(&d, None);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        std::fs::remove_dir_all(d).unwrap();
    }
    /// Cut, flipped and lying archives are refused with words.
    #[test]
    fn damage_is_noticed() {
        let d = tmp("bad");
        let p = d.join("a.zip");
        let mut w = Writer::create(&p).unwrap();
        w.add_bytes("a", &[1; 500]).unwrap();
        w.add_bytes("b", &[2; 500]).unwrap();
        w.finish(|_| Ok(())).unwrap();
        let good = std::fs::read(&p).unwrap();
        let q = d.join("q.zip");
        for cut in (0..good.len()).step_by(37) {
            std::fs::write(&q, &good[..cut]).unwrap();
            assert!(Reader::open(&q).is_err(), "cut at {cut}");
        }
        for at in 0..good.len() {
            let mut b = good.clone();
            b[at] ^= 0x41;
            std::fs::write(&q, &b).unwrap();
            // every flip is either noticed or in a field that nobody reads; the contents never change unnoticed
            if let Ok(mut r) = Reader::open(&q) {
                for (n, v) in [("a", [1u8; 500]), ("b", [2; 500])] {
                    if let Ok(x) = r.bytes(n, 1 << 20) {
                        assert_eq!(x, v, "flip at {at}");
                    }
                }
            }
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
