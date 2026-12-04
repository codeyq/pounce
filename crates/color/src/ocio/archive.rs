//! A configuration as an archive (.ocioz, OpenColorIO 2.2 and later: src/OpenColorIO/OCIOZArchive.cpp of OpenColorIO 2.5.0, BSD-3-Clause, Copyright
//! Contributors to the OpenColorIO Project): a zip file with `config.ocio` at its top and the files of its transforms where its search path names them. Names
//! inside are compared as OpenColorIO does: any case, either slash, after `.` and `..` are taken out. Nothing of it is written anywhere.
//!
//! Its directory is read here, of 32 bits or of zip64 (PKWARE's APPNOTE.TXT 6.3.10: 4.3.12 the central directory, 4.3.14 the zip64 end of central directory
//! record, 4.3.15 its locator, 4.3.16 the end of central directory record, 4.5.3 the zip64 extended information extra field), what is stored or deflated
//! (4.4.5: methods 0 and 8) with `pn_base::zip`'s inflate and CRC.
use pn_base::*;
use std::path::Path;
use std::sync::Arc;

/// How large an archive may be: it is read whole.
pub const BYTES: u64 = 256 << 20;
/// Signatures (APPNOTE 4.3.7, 4.3.12, 4.3.14 to 4.3.16).
const LOCAL: u32 = 0x0403_4B50;
const CENTRAL: u32 = 0x0201_4B50;
const END: u32 = 0x0605_4B50;
const END64: u32 = 0x0606_4B50;
const LOCATOR64: u32 = 0x0706_4B50;
/// The extra field of zip64 (4.5.3) and a field of 32 bits that says it is there (4.4.8, 4.4.9, 4.4.16).
const ZIP64: u16 = 0x0001;
const FULL: u32 = u32::MAX;
const ENCRYPTED: u16 = 1;
#[derive(Clone, Debug)]
struct Entry {
    /// Normal, in small letters.
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    packed: u64,
    size: u64,
    local: u64,
}
#[derive(Clone, Debug)]
pub struct Archive {
    bytes: Arc<Vec<u8>>,
    entries: Arc<Vec<Entry>>,
}
/// `a/./b/../c` is `a/c`; backslashes are slashes. None: it leads out of the archive, or is no relative name.
pub fn normal(name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    if name.starts_with('/') || name.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = vec![];
    for p in name.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}
fn u16_at(b: &[u8], i: u64) -> Option<u16> {
    let i = usize::try_from(i).ok()?;
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: u64) -> Option<u32> {
    let i = usize::try_from(i).ok()?;
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?))
}
fn u64_at(b: &[u8], i: u64) -> Option<u64> {
    let i = usize::try_from(i).ok()?;
    Some(u64::from_le_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?))
}
/// Every entry that is a file, with where its data lie.
fn directory(b: &[u8]) -> Result<Vec<Entry>> {
    let bad = || anyhow!("damaged zip directory");
    // the end record (22 bytes) is followed by a comment of at most 64 KiB
    let len = b.len() as u64;
    let end = (len.saturating_sub(22 + 0xFFFF)..len.saturating_sub(21)).rev().find(|i| u32_at(b, *i) == Some(END)).context("not a zip archive or a truncated one")?;
    let (mut count, mut start) = (u16_at(b, end + 10).ok_or_else(bad)? as u64, u32_at(b, end + 16).ok_or_else(bad)? as u64);
    // where its locator lies right before it, the record of zip64 says how many there are and where they begin
    if end >= 20 && u32_at(b, end - 20) == Some(LOCATOR64) {
        let at = u64_at(b, end - 12).ok_or_else(bad)?;
        ensure!(u32_at(b, at) == Some(END64), "damaged zip directory");
        (count, start) = (u64_at(b, at + 32).ok_or_else(bad)?, u64_at(b, at + 48).ok_or_else(bad)?);
    }
    // (each entry takes 46 bytes at least)
    ensure!(count <= len / 46, "damaged zip directory");
    let mut at = start;
    let mut out = vec![];
    for _ in 0..count {
        ensure!(u32_at(b, at) == Some(CENTRAL), "damaged zip directory");
        let field = |o: u64| u32_at(b, at + o).ok_or_else(bad);
        let short = |o: u64| u16_at(b, at + o).ok_or_else(bad);
        let (n, e, c) = (short(28)? as u64, short(30)? as u64, short(32)? as u64);
        let raw = b.get(at as usize + 46..(at + 46 + n) as usize).ok_or_else(bad)?;
        let (mut size, mut packed, mut local) = (field(24)? as u64, field(20)? as u64, field(42)? as u64);
        // the fields that are full stand in the extra field of zip64, in this order
        let mut x = at + 46 + n;
        let extra_end = x + e;
        while x + 4 <= extra_end {
            let (id, l) = (u16_at(b, x).ok_or_else(bad)?, u16_at(b, x + 2).ok_or_else(bad)? as u64);
            ensure!(x + 4 + l <= extra_end, "damaged zip directory");
            if id == ZIP64 {
                let mut p = x + 4;
                for v in [&mut size, &mut packed, &mut local] {
                    if *v == FULL as u64 {
                        ensure!(p + 8 <= x + 4 + l, "damaged zip directory");
                        *v = u64_at(b, p).ok_or_else(bad)?;
                        p += 8
                    }
                }
            }
            x += 4 + l
        }
        if !raw.ends_with(b"/")
            && let Some(name) = normal(&String::from_utf8_lossy(raw))
        {
            out.push(Entry { name: name.to_lowercase(), flags: short(8)?, method: short(10)?, crc: field(16)?, packed, size, local })
        }
        at += 46 + n + e + c
    }
    Ok(out)
}
impl Archive {
    pub fn open(path: &Path) -> Result<(Archive, String)> {
        ensure!(path.is_file(), "there is no file {}", path.display());
        let len = std::fs::metadata(path)?.len();
        ensure!(len <= BYTES, "{} has {len} bytes, at most {BYTES} are read", path.display());
        let bytes = pn_base::bounded::read(path, BYTES)?;
        let entries = directory(&bytes).with_context(|| format!("{} is no archive of OpenColorIO (.ocioz)", path.display()))?;
        let a = Archive { bytes: Arc::new(bytes), entries: Arc::new(entries) };
        let text = a.read("config.ocio", super::yaml::BYTES).with_context(|| format!("{}: an archive of OpenColorIO has config.ocio at its top", path.display()))?;
        let text = String::from_utf8(text).map_err(|_| anyhow!("{}: config.ocio is no text in UTF-8", path.display()))?;
        Ok((a, text))
    }
    pub fn has(&self, name: &str) -> bool {
        normal(name).is_some_and(|n| self.entries.iter().any(|e| e.name == n.to_lowercase()))
    }
    /// A file of it, at most so many bytes.
    pub fn read(&self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let n = normal(name).with_context(|| format!("'{name}' is no name inside of an archive"))?.to_lowercase();
        let e = self.entries.iter().find(|e| e.name == n).with_context(|| format!("the archive has no {name}"))?;
        let b = &self.bytes;
        ensure!(e.flags & ENCRYPTED == 0, "the archive is encrypted");
        ensure!(e.size <= limit as u64, "the file is larger than {limit} bytes");
        ensure!(u32_at(b, e.local) == Some(LOCAL), "damaged zip entry");
        // (the local header says again how long its name and extra field are)
        let skip = u16_at(b, e.local + 26).zip(u16_at(b, e.local + 28)).map(|(n, x)| 30 + n as u64 + x as u64).context("damaged zip entry")?;
        let from = e.local + skip;
        let data = b.get(from as usize..from.saturating_add(e.packed).min(usize::MAX as u64) as usize).context("truncated zip entry")?;
        let out = match e.method {
            0 => data.to_vec(),
            8 => zip::unpacked(data, e.size as usize)?,
            m => bail!("compression method {m} is not supported"),
        };
        ensure!(out.len() as u64 == e.size && zip::crc32(&out) == e.crc, "checksum does not match: the archive is damaged");
        Ok(out)
    }
}
