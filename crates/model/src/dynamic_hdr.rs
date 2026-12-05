//! Dynamic HDR metadata of every picture: that of SMPTE ST 2094-40 (the format known as HDR10+) and that of CUVA HDR Vivid (T/UWA 005.1-2022), each in a
//! user_data_registered_itu_t_t35 SEI message (payloadType 4) of a picture of HEVC (ITU-T H.265 7.3.5, D.2.6, D.3.6).
//!
//! The payload of such a message begins with the country code of ITU-T T.35, then the provider and what the provider says it is:
//! - ST 2094-40: 0xB5, 0x003C, 0x0001, application_identifier 4 (AOM "HDR10+ AV1 Metadata Handling Specification" v1.0.1, 2023, 2.1, which gives the
//!   same header as ATSC A/341 and CTA-861 for HEVC).
//! - HDR Vivid: 0x26 (China), 0x0004, 0x0005 for its version 1.0, 0x0006 to 0x0008 for versions 2 to 4 (T/UWA 005.2-1-2022, 6.2 and Table 5).
//!
//! Pounce carries what a file or a source has: it reads, writes and compares these payloads, and does not make them from pictures (`making`).
pub mod st2094_40;
pub mod vivid;

use pn_base::{Result, bail, ensure};

/// Of which format a payload of T.35 is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// SMPTE ST 2094-40, application 4.
    St2094_40,
    /// CUVA HDR Vivid.
    Vivid,
}
impl Kind {
    pub const ALL: [Kind; 2] = [Kind::St2094_40, Kind::Vivid];
    /// The name of its standard, as Pounce shows it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::St2094_40 => "SMPTE ST 2094-40",
            Kind::Vivid => "CUVA HDR Vivid",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Kind::St2094_40 => "st2094_40",
            Kind::Vivid => "vivid",
        }
    }
    /// The file in which it is exchanged.
    pub fn extension(self) -> &'static str {
        match self {
            Kind::St2094_40 => "json",
            Kind::Vivid => "xml",
        }
    }
    /// Of a payload of T.35, beginning with its country code.
    pub fn of(p: &[u8]) -> Option<Kind> {
        match p {
            [0xB5, 0x00, 0x3C, 0x00, 0x01, 4, ..] => Some(Kind::St2094_40),
            [0x26, 0x00, 0x04, 0x00, 5..=8, ..] => Some(Kind::Vivid),
            _ => None,
        }
    }
}

/// Who may make such metadata from pictures. Analysis of pictures for ST 2094-40 is licensed to adopters of HDR10+ Technologies, LLC (a tool vendor pays
/// no fee, but signs: essential patent claims and the specification come with the adopter agreement, hdr10plus.org); HDR Vivid declares patents of its
/// own (T/UWA 005.1-2022, Introduction) and certifies through CUVA. Neither agreement is signed for Pounce: what is carried is what a file says.
pub const fn making(k: Kind) -> Option<&'static str> {
    match k {
        Kind::St2094_40 => None,
        Kind::Vivid => None,
    }
}
/// Why making it from pictures is not there.
pub fn not_made(k: Kind) -> String {
    match k {
        Kind::St2094_40 => "metadata of ST 2094-40 is made from pictures only by tools of adopters of HDR10+ Technologies, LLC, and the adopter agreement is not signed for Pounce: \
             it carries what a file has (the metadata of a source, or a JSON file of it) into HEVC, reads it back and writes it out"
            .into(),
        Kind::Vivid => "metadata of HDR Vivid is made from pictures under the patents that T/UWA 005.1-2022 declares and the certification of CUVA, which Pounce does not have: \
             it carries what a file has (the metadata of a source, or an XML file of it) into HEVC, reads it back and writes it out"
            .into(),
    }
}

/// Frames that have the same payloads: `from` on so many. The payloads are those of T.35, each beginning with its country code.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub from: i64,
    pub count: i64,
    pub payloads: Vec<Vec<u8>>,
}
/// Frames one by one into runs of what is the same.
pub fn runs(frames: impl IntoIterator<Item = Vec<Vec<u8>>>) -> Vec<Run> {
    let mut out: Vec<Run> = vec![];
    for (n, p) in frames.into_iter().enumerate() {
        match out.last_mut() {
            Some(r) if r.payloads == p && r.from + r.count == n as i64 => r.count += 1,
            _ => out.push(Run { from: n as i64, count: 1, payloads: p }),
        }
    }
    out.retain(|r| !r.payloads.is_empty());
    out
}
/// The payloads of one frame.
pub fn at(runs: &[Run], frame: i64) -> &[Vec<u8>] {
    let i = runs.partition_point(|r| r.from + r.count <= frame);
    runs.get(i).filter(|r| r.from <= frame).map_or(&[], |r| &r.payloads)
}

// ---------------------------------------------------------------- bits
/// Bits from the first one of a byte on (H.265 7.2, u(n) and f(n)).
pub struct Bits<'a> {
    b: &'a [u8],
    pos: usize,
}
impl<'a> Bits<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Bits { b, pos: 0 }
    }
    pub fn u(&mut self, n: u32) -> Result<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let Some(x) = self.b.get(self.pos >> 3) else { bail!("the metadata ends before its last field") };
            v = v << 1 | ((x >> (7 - (self.pos & 7))) & 1) as u32;
            self.pos += 1;
        }
        Ok(v)
    }
    pub fn flag(&mut self) -> Result<bool> {
        Ok(self.u(1)? == 1)
    }
    /// Whole bytes that were read.
    pub fn bytes_read(&self) -> usize {
        self.pos.div_ceil(8)
    }
}
#[derive(Default)]
pub struct Put {
    v: Vec<u8>,
    n: usize,
}
impl Put {
    pub fn u(&mut self, x: u32, bits: u32) {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.v.push(0)
            }
            *self.v.last_mut().unwrap() |= ((x >> i & 1) as u8) << (7 - self.n % 8);
            self.n += 1;
        }
    }
    pub fn flag(&mut self, on: bool) {
        self.u(on as u32, 1)
    }
    /// Zeros up to the end of the byte.
    pub fn bytes(self) -> Vec<u8> {
        self.v
    }
}
/// A field of so many bits that holds a value, or what is wrong.
pub(crate) fn fits(name: &str, v: u32, bits: u32) -> Result<()> {
    ensure!(v < (1u64 << bits) as u32 || bits == 32, "{name} is {v}: it has {bits} bits, at most {}", (1u64 << bits) - 1);
    Ok(())
}

// ---------------------------------------------------------------- HEVC
/// One prefix SEI NAL unit of HEVC (nal_unit_type 39, layer 0, temporal id 0) with a user_data_registered_itu_t_t35 message of every payload: H.265
/// 7.3.1.1, 7.3.2.4, 7.3.5, with emulation prevention (7.4.2).
pub fn sei_nal(payloads: &[Vec<u8>]) -> Vec<u8> {
    let mut rbsp = vec![];
    for p in payloads {
        rbsp.push(4);
        let mut n = p.len();
        while n >= 255 {
            rbsp.push(255);
            n -= 255;
        }
        rbsp.push(n as u8);
        rbsp.extend(p);
    }
    rbsp.push(0x80);
    let mut out = vec![39 << 1, 1];
    let mut zeros = 0;
    for b in rbsp {
        if zeros >= 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        out.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    out
}
/// Without emulation prevention.
fn unescaped(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        out.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    out
}
/// The payloads of T.35 of the user data messages of a prefix SEI NAL unit of HEVC (with its header of two bytes).
pub fn t35_of_nal(nal: &[u8]) -> Vec<Vec<u8>> {
    if nal.len() < 3 || nal[0] >> 1 & 63 != 39 {
        return vec![];
    }
    let raw = unescaped(&nal[2..]);
    let (mut at, mut out) = (0usize, vec![]);
    while at + 2 <= raw.len() && raw[at] != 0x80 {
        let mut v = [0usize; 2];
        for x in v.iter_mut() {
            while let Some(&b) = raw.get(at) {
                at += 1;
                *x += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        let Some(d) = raw.get(at..at + v[1]) else { break };
        if v[0] == 4 {
            out.push(d.to_vec());
        }
        at += v[1];
    }
    out
}
/// NAL units of an access unit whose lengths stand before them in so many bytes.
pub fn units(au: &[u8], len_size: usize) -> Option<Vec<(usize, usize)>> {
    let (mut at, mut out) = (0usize, vec![]);
    while at < au.len() {
        let n = au.get(at..at + len_size)?.iter().fold(0usize, |a, b| a << 8 | *b as usize);
        let end = (at + len_size).checked_add(n).filter(|e| *e <= au.len())?;
        out.push((at + len_size, end));
        at = end;
    }
    Some(out)
}
/// The dynamic metadata of one access unit (length-prefixed): payloads of T.35 of the formats that are known, in order.
pub fn of_access_unit(au: &[u8], len_size: usize) -> Vec<Vec<u8>> {
    let Some(u) = units(au, len_size) else { return vec![] };
    u.iter().flat_map(|&(a, b)| t35_of_nal(&au[a..b])).filter(|p| Kind::of(p).is_some()).collect()
}
/// The access unit with the payloads in a prefix SEI NAL unit in front of its first picture (H.265 7.4.2.4.4: SEI before the first VCL NAL unit, after
/// parameter sets). A format that it carries already is not added again: what was copied keeps what it had.
pub fn into_access_unit(au: &[u8], len_size: usize, payloads: &[Vec<u8>]) -> Result<Vec<u8>> {
    let Some(u) = units(au, len_size) else { bail!("an access unit whose lengths do not add up") };
    let had: Vec<Kind> = u.iter().flat_map(|&(a, b)| t35_of_nal(&au[a..b])).filter_map(|p| Kind::of(&p)).collect();
    let new: Vec<Vec<u8>> = payloads.iter().filter(|p| Kind::of(p).is_none_or(|k| !had.contains(&k))).cloned().collect();
    if new.is_empty() {
        return Ok(au.to_vec());
    }
    let nal = sei_nal(&new);
    ensure!(len_size == 4 || nal.len() < 1 << (8 * len_size), "a SEI of {} bytes does not fit in lengths of {len_size} bytes", nal.len());
    let first_picture = u.iter().find(|&&(a, _)| au[a] >> 1 & 63 < 32).map_or(au.len(), |&(a, _)| a - len_size);
    let mut out = Vec::with_capacity(au.len() + nal.len() + len_size);
    out.extend(&au[..first_picture]);
    out.extend(&(nal.len() as u32).to_be_bytes()[4 - len_size..]);
    out.extend(&nal);
    out.extend(&au[first_picture..]);
    Ok(out)
}

/// What a frame's payloads say, in words of their fields.
pub fn describe(p: &[u8]) -> serde_json::Value {
    match Kind::of(p) {
        Some(Kind::St2094_40) => st2094_40::Metadata::parse(p).map_or_else(|e| serde_json::json!({"error": e.to_string()}), |m| m.summary()),
        Some(Kind::Vivid) => vivid::Metadata::parse(p).map_or_else(|e| serde_json::json!({"error": e.to_string()}), |m| m.summary()),
        None => serde_json::Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sei_is_escaped_and_read_back() {
        // zeros that would look like a start code, and a payload longer than 255
        let a = [vec![0xB5, 0, 0x3C, 0, 1, 4, 1], vec![0; 6], vec![1, 2, 3]].concat();
        let b = [vec![0x26, 0, 4, 0, 5, 1], vec![0; 300]].concat();
        let nal = sei_nal(&[a.clone(), b.clone()]);
        assert!(nal.windows(3).all(|w| !(w[0] == 0 && w[1] == 0 && w[2] <= 2)), "a start code in {nal:?}");
        assert_eq!(t35_of_nal(&nal), vec![a, b]);
    }

    #[test]
    fn it_stands_in_front_of_the_first_picture() {
        let unit = |kind: u8, len: usize| [vec![0, 0, 0, (len + 2) as u8, kind << 1, 1], vec![7; len]].concat();
        // parameter sets, a SEI of light levels, two slices
        let au = [unit(32, 3), unit(33, 4), unit(34, 2), unit(39, 5), unit(1, 9), unit(1, 8)].concat();
        let p = vec![0xB5, 0, 0x3C, 0, 1, 4, 1, 0x40];
        let out = into_access_unit(&au, 4, std::slice::from_ref(&p)).unwrap();
        let kinds: Vec<u8> = units(&out, 4).unwrap().iter().map(|&(a, _)| out[a] >> 1 & 63).collect();
        assert_eq!(kinds, [32, 33, 34, 39, 39, 1, 1]);
        assert_eq!(of_access_unit(&out, 4), vec![p.clone()]);
        // what is there is not there twice
        assert_eq!(into_access_unit(&out, 4, &[p]).unwrap(), out);
        // lengths of two bytes
        let au2: Vec<u8> = units(&au, 4).unwrap().iter().flat_map(|&(a, b)| [((b - a) as u16).to_be_bytes().to_vec(), au[a..b].to_vec()].concat()).collect();
        let out2 = into_access_unit(&au2, 2, &[vec![0x26, 0, 4, 0, 5, 1, 2]]).unwrap();
        assert_eq!(of_access_unit(&out2, 2), vec![vec![0x26, 0, 4, 0, 5, 1, 2]]);
    }

    #[test]
    fn runs_hold_every_frame() {
        let f = |x: u8| if x == 0 { vec![] } else { vec![vec![x]] };
        let frames: Vec<Vec<Vec<u8>>> = [1, 1, 2, 2, 2, 0, 3].iter().map(|x| f(*x)).collect();
        let r = runs(frames.clone());
        assert_eq!(r.len(), 3);
        for (n, p) in frames.iter().enumerate() {
            assert_eq!(at(&r, n as i64), p.as_slice(), "frame {n}");
        }
        assert!(at(&r, 7).is_empty() && at(&r, -1).is_empty());
    }
}
