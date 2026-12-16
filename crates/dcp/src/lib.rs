//! Packages for cinemas, written from the published standards: the D-Cinema Package (SMPTE ST 429-2:2023 and its parts: ST 429-3, -4, -5
//! track files, ST 429-7 composition playlist, ST 429-8 packing list, ST 429-9 asset map, ST 429-16 composition metadata, ST 428-7
//! subtitles, ST 428-12 channels; and the Interop package that came before it). Track files are MXF of `pn_mxf`; pictures come coded
//! (JPEG 2000 of `pn_j2k`), sound as PCM. Nothing is encrypted. Beside them, with the same tools, the Interoperable Master Package of masters
//! (`imf`: SMPTE ST 2067).
#![forbid(unsafe_code)]
pub mod check;
pub mod crypt;
pub mod dcp;
pub mod font;
pub mod imf;
pub mod imf_check;
pub mod kdm;
mod lists;
mod place;
pub mod regxml;
pub mod sha1;
pub mod sign;
pub mod store;
pub mod subtitle;
pub mod track;
pub mod xml;

use std::fmt;

/// A UUID (RFC 4122, version 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Id(pub [u8; 16]);
impl Id {
    pub fn urn(&self) -> String {
        format!("urn:uuid:{self}")
    }
    /// Of "urn:uuid:…" or of the bare form.
    pub fn parse(s: &str) -> Option<Id> {
        let h: String = s.trim().trim_start_matches("urn:uuid:").chars().filter(|c| *c != '-').collect();
        if h.len() != 32 {
            return None;
        }
        let mut o = [0u8; 16];
        for (i, b) in o.iter_mut().enumerate() {
            *b = u8::from_str_radix(h.get(2 * i..2 * i + 2)?, 16).ok()?;
        }
        Some(Id(o))
    }
}
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                write!(f, "-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}
/// Ids of a package: version 4 UUIDs (ST 429-2 6.2) from a seed that the caller makes of the moment and the place (a pseudo-random source),
/// so that a test can give its own and get the same bytes.
#[derive(Clone, Debug)]
pub struct Ids {
    seed: [u8; 16],
    n: u64,
}
impl Ids {
    pub fn new(seed: [u8; 16]) -> Ids {
        Ids { seed, n: 0 }
    }
    /// The next id.
    pub fn fresh(&mut self) -> Id {
        self.n += 1;
        let mut s = u64::from_le_bytes(self.seed[..8].try_into().unwrap_or_default()) ^ self.n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut t = u64::from_le_bytes(self.seed[8..].try_into().unwrap_or_default()) ^ self.n.rotate_left(31);
        let mix = |x: &mut u64| {
            *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = *x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let (a, b) = (mix(&mut s), mix(&mut t));
        let mut o = [0u8; 16];
        o[..8].copy_from_slice(&a.to_be_bytes());
        o[8..].copy_from_slice(&b.to_be_bytes());
        o[6] = o[6] & 0x0f | 0x40;
        o[8] = o[8] & 0x3f | 0x80;
        Id(o)
    }
    /// A seed of this moment, this process and a name.
    pub fn seed_of(name: &str) -> [u8; 16] {
        use std::hash::{Hash, Hasher};
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let mut o = [0u8; 16];
        for (k, part) in o.chunks_mut(8).enumerate() {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (name, now.as_nanos(), std::process::id(), k).hash(&mut h);
            part.copy_from_slice(&h.finish().to_le_bytes());
        }
        o
    }
}
/// Base64 (RFC 4648 4, with padding): the Hash of packing lists and playlists.
pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                o.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
    o
}
/// Base64 read back; None where it is not.
pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let v = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let s: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if !s.len().is_multiple_of(4) {
        return None;
    }
    let mut o = vec![];
    // (the last group may end with one or two)
    let end = s.len() - s.iter().rev().take(2).take_while(|c| **c == b'=').count();
    if s[..end].contains(&b'=') {
        return None;
    }
    for c in s.chunks(4) {
        let pad = c.iter().filter(|x| **x == b'=').count();
        let mut n = 0u32;
        for (k, x) in c.iter().enumerate() {
            n |= if *x == b'=' { 0 } else { v(*x)? } << (18 - 6 * k);
        }
        o.extend(&n.to_be_bytes()[1..4 - pad]);
    }
    Some(o)
}
/// A date of ISO 8601 with its zone (UTC), as the documents of a package have it.
pub fn date(t: (u16, u8, u8, u8, u8, u8)) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00", t.0, t.1, t.2, t.3, t.4, t.5)
}
/// Year, month, day, hour, minute, second (UTC) of seconds since 1970 (the civil calendar from days: H. Hinnant's algorithm, public domain).
pub fn utc(t: i64) -> (u16, u8, u8, u8, u8, u8) {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y as u16, m as u8, d as u8, (secs / 3600) as u8, (secs / 60 % 60) as u8, (secs % 60) as u8)
}
/// Now, in UTC.
pub fn now() -> (u16, u8, u8, u8, u8, u8) {
    utc(unix_now())
}
/// Now, in seconds since 1970.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
#[cfg(test)]
mod tests;
