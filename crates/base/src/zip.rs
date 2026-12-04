//! Zip archives: a writer that stores, a reader of one entry that also inflates.
mod inflate;
use crate::*;
use inflate::inflate;

const LOCAL: u32 = 0x0403_4B50;
const CENTRAL: u32 = 0x0201_4B50;
const END: u32 = 0x0605_4B50;
/// 1980-01-01, the first day there is: the same input gives the same bytes.
const DATE: u16 = 0x0021;
/// Names are UTF-8.
const UTF8: u16 = 1 << 11;
const ENCRYPTED: u16 = 1;

/// A deflate stream (RFC 1951), at most `limit` bytes of it; more is an error.
pub fn unpacked(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    inflate::inflate(data, limit)
}
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |mut c, b| {
        c ^= *b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
        c
    })
}
pub fn write(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let (mut out, mut dir) = (vec![], vec![]);
    let put = |v: &mut Vec<u8>, fields: &[(u32, usize)]| fields.iter().for_each(|(x, n)| v.extend(&x.to_le_bytes()[..*n]));
    for (name, data) in files {
        let offset = u32::try_from(out.len()).context("the bundle is larger than 4 GiB")?;
        let size = u32::try_from(data.len()).ok().filter(|s| *s < u32::MAX).context("a file in the bundle is larger than 4 GiB")?;
        let crc = crc32(data);
        // version, flags, method, time, date, crc, sizes, name and extra length
        let common =
            [(20, 2), (UTF8 as u32, 2), (0, 2), (0, 2), (DATE as u32, 2), (crc, 4), (size, 4), (size, 4), (name.len() as u32, 2), (0, 2)];
        put(&mut out, &[(LOCAL, 4)]);
        put(&mut out, &common);
        out.extend(name.as_bytes());
        out.extend(data);
        put(&mut dir, &[(CENTRAL, 4), (20, 2)]);
        put(&mut dir, &common);
        // comment, disk, internal and external attributes, offset
        put(&mut dir, &[(0, 2), (0, 2), (0, 2), (0, 4), (offset, 4)]);
        dir.extend(name.as_bytes());
    }
    let start = u32::try_from(out.len()).context("the bundle is larger than 4 GiB")?;
    let (n, size) = (files.len() as u32, dir.len() as u32);
    put(&mut dir, &[(END, 4), (0, 2), (0, 2), (n, 2), (n, 2), (size, 4), (start, 4), (0, 2)]);
    out.extend(dir);
    Ok(out)
}
fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?) as usize)
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?))
}
/// The entry with this name, in the top folder or below exactly one.
pub fn read(b: &[u8], name: &str, limit: usize) -> Result<Vec<u8>> {
    // the end record is followed by a comment of at most 64 KiB
    let from = b.len().saturating_sub(22 + 0xFFFF);
    let end =
        (from..b.len().saturating_sub(21)).rev().find(|i| u32_at(b, *i) == Some(END)).context("not a zip archive or a truncated one")?;
    let (count, start) = (u16_at(b, end + 10).unwrap_or(0), u32_at(b, end + 16).unwrap_or(0));
    ensure!(start != u32::MAX && count != 0xFFFF, "zip64 archives are not read: unpack the bundle and import {name}");
    let mut at = start as usize;
    let mut found: Vec<(usize, &[u8])> = vec![];
    for _ in 0..count {
        ensure!(u32_at(b, at) == Some(CENTRAL), "damaged zip directory");
        let sizes = [28, 30, 32].map(|o| u16_at(b, at + o).unwrap_or(0));
        let entry = b.get(at + 46..at + 46 + sizes[0]).context("damaged zip directory")?;
        let tail = entry.strip_suffix(name.as_bytes());
        if tail.is_some_and(|t| t.is_empty() || (t.ends_with(b"/") && t.iter().filter(|c| **c == b'/').count() == 1)) {
            found.push((at, entry));
        }
        at += 46 + sizes.iter().sum::<usize>();
    }
    found.sort_by_key(|f| f.1.len());
    let dir = found.first().with_context(|| format!("no {name} in the archive"))?.0;
    entry(b, dir, limit).with_context(|| format!("cannot read {name}"))
}
/// Every entry that is a file: its name as the archive writes it, and where its record lies (for `take`).
pub fn names(b: &[u8]) -> Result<Vec<(String, usize)>> {
    let from = b.len().saturating_sub(22 + 0xFFFF);
    let end =
        (from..b.len().saturating_sub(21)).rev().find(|i| u32_at(b, *i) == Some(END)).context("not a zip archive or a truncated one")?;
    let (count, start) = (u16_at(b, end + 10).unwrap_or(0), u32_at(b, end + 16).unwrap_or(0));
    ensure!(start != u32::MAX && count != 0xFFFF, "zip64 archives are not read");
    let mut at = start as usize;
    let mut out = vec![];
    for _ in 0..count {
        ensure!(u32_at(b, at) == Some(CENTRAL), "damaged zip directory");
        let sizes = [28, 30, 32].map(|o| u16_at(b, at + o).unwrap_or(0));
        let name = b.get(at + 46..at + 46 + sizes[0]).context("damaged zip directory")?;
        if !name.ends_with(b"/") {
            out.push((String::from_utf8_lossy(name).into_owned(), at));
        }
        at += 46 + sizes.iter().sum::<usize>();
    }
    Ok(out)
}
/// The entry whose record lies there (of `names`), at most so many bytes.
pub fn take(b: &[u8], record: usize, limit: usize) -> Result<Vec<u8>> {
    entry(b, record, limit)
}
fn entry(b: &[u8], dir: usize, limit: usize) -> Result<Vec<u8>> {
    let field = |o: usize| u32_at(b, dir + o).context("damaged zip directory");
    let (flags, method) = (u16_at(b, dir + 8).unwrap_or(0) as u16, u16_at(b, dir + 10).unwrap_or(0));
    let (crc, packed, size, local) = (field(16)?, field(20)? as usize, field(24)? as usize, field(42)? as usize);
    ensure!(flags & ENCRYPTED == 0, "the archive is encrypted");
    ensure!(size <= limit, "the file is larger than {limit} bytes");
    ensure!(u32_at(b, local) == Some(LOCAL), "damaged zip entry");
    let skip = u16_at(b, local + 26).zip(u16_at(b, local + 28)).map(|(n, e)| 30 + n + e).context("damaged zip entry")?;
    let data = b.get(local + skip..(local + skip).saturating_add(packed)).context("truncated zip entry")?;
    let out = match method {
        0 => data.to_vec(),
        8 => inflate(data, size)?,
        m => bail!("compression method {m} is not supported"),
    };
    ensure!(out.len() == size && crc32(&out) == crc, "checksum does not match: the archive is damaged");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archives() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let files = vec![
            ("version.txt".to_string(), b"1.0.0".to_vec()),
            ("content.otio".into(), b"{}".to_vec()),
            ("media/content.otio".into(), b"no".to_vec()),
        ];
        let z = write(&files).unwrap();
        assert_eq!(read(&z, "content.otio", 100).unwrap(), b"{}");
        assert_eq!(read(&z, "version.txt", 100).unwrap(), b"1.0.0");
        assert!(read(&z, "other", 100).is_err() && read(&z, "version.txt", 3).is_err());
        for n in 0..z.len() {
            assert!(read(&z[..n], "content.otio", 100).is_err(), "truncated at {n}");
        }
        for i in 0..z.len() {
            let mut bad = z.clone();
            bad[i] ^= 0x55;
            let _ = read(&bad, "content.otio", 100);
        }
    }
}
