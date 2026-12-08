//! H.264 / HEVC bitstream inspection: NAL iteration, random-access and disposability classification, parameter sets. Safe code.

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    #[default]
    Other,
}

/// NAL units of a length-prefixed (avcC/hvcC) access unit; stops at the first inconsistency.
#[derive(Clone)]
pub struct Prefixed<'a> {
    d: &'a [u8],
    n: usize,
}
impl<'a> Prefixed<'a> {
    pub fn new(d: &'a [u8], len_size: usize) -> Self {
        Prefixed { d, n: len_size.clamp(1, 4) }
    }
}
impl<'a> Iterator for Prefixed<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        loop {
            let head = self.d.get(..self.n)?;
            let len = head.iter().fold(0usize, |a, b| a << 8 | *b as usize);
            let body = self.d.get(self.n..self.n + len)?;
            self.d = &self.d[self.n + len..];
            if !body.is_empty() {
                return Some(body);
            }
        }
    }
}
/// Position of the next 00 00 01 at or after `from`.
pub(super) fn start_code(d: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while i + 2 < d.len() {
        match d[i + 2] {
            0 => i += 1,
            1 if d[i] == 0 && d[i + 1] == 0 => return Some(i),
            _ => i += 3,
        }
    }
    None
}
/// NAL units of an Annex B byte stream.
#[derive(Clone)]
pub struct AnnexB<'a> {
    d: &'a [u8],
    at: Option<usize>,
}
impl<'a> AnnexB<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        AnnexB { d, at: start_code(d, 0) }
    }
}
impl<'a> Iterator for AnnexB<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        loop {
            let s = self.at? + 3;
            self.at = start_code(self.d, s);
            let mut e = self.at.unwrap_or(self.d.len());
            while e > s && self.d[e - 1] == 0 {
                e -= 1
            }
            if e > s {
                return Some(&self.d[s..e]);
            }
        }
    }
}
pub fn nal_type(c: Codec, nal: &[u8]) -> u8 {
    match c {
        Codec::H264 => nal[0] & 0x1f,
        Codec::Hevc => nal[0] >> 1 & 0x3f,
        Codec::Other => 0,
    }
}
pub fn is_parameter_set(c: Codec, nal: &[u8]) -> bool {
    let t = nal_type(c, nal);
    match c {
        Codec::H264 => matches!(t, 7 | 8 | 13),
        Codec::Hevc => matches!(t, 32..=34),
        Codec::Other => false,
    }
}
/// Parameter sets, access unit delimiters, end-of-sequence, filler: not wanted inside samples handed to the decoder. Picture parameters of H.264 stay: those of
/// Panasonic's AVCHD change from picture to picture and from field to field under the same number, and the system's decoder takes them where they are.
fn strip(c: Codec, nal: &[u8]) -> bool {
    let t = nal_type(c, nal);
    match c {
        Codec::H264 => matches!(t, 7 | 9..=13),
        Codec::Hevc => matches!(t, 32..=38),
        Codec::Other => false,
    }
}
/// Annex B -> 4-byte length prefixes, dropping NAL units that belong in the format description.
pub fn annexb_to_prefixed(c: Codec, src: &[u8], dst: &mut Vec<u8>) {
    dst.clear();
    dst.reserve(src.len() + 64);
    for n in AnnexB::new(src) {
        if strip(c, n) {
            continue;
        }
        dst.extend_from_slice(&(n.len() as u32).to_be_bytes());
        dst.extend_from_slice(n);
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AuInfo {
    /// H.264 IDR / HEVC IDR_W_RADL or IDR_N_LP: nothing after it references anything before it.
    pub idr: bool,
    pub irap: bool,
    /// No other picture can reference it, so it may be skipped while seeking.
    pub disposable: bool,
    /// Random-access-skipped leading picture (needs the previous GOP).
    pub rasl: bool,
    pub parameter_sets: bool,
    pub vcl: bool,
}
/// `max_tid`: highest temporal id of the stream (HEVC sps_max_sub_layers_minus1).
pub fn au_info<'a>(c: Codec, nals: impl Iterator<Item = &'a [u8]>, max_tid: u8) -> AuInfo {
    let mut i = AuInfo { idr: false, irap: false, disposable: true, rasl: false, parameter_sets: false, vcl: false };
    for n in nals {
        let t = nal_type(c, n);
        match c {
            Codec::H264 => {
                i.parameter_sets |= matches!(t, 7 | 8);
                if (1..=5).contains(&t) {
                    i.vcl = true;
                    i.idr |= t == 5;
                    i.disposable &= n[0] & 0x60 == 0;
                }
            }
            Codec::Hevc => {
                i.parameter_sets |= matches!(t, 32..=34);
                // layers > 0 (alpha, multiview) follow their base layer
                if t < 32 && n.len() > 1 && (n[0] & 1) == 0 && n[1] >> 3 == 0 {
                    i.vcl = true;
                    let tid = (n[1] & 7).saturating_sub(1);
                    i.idr |= t == 19 || t == 20;
                    i.irap |= (16..=23).contains(&t);
                    i.rasl |= t == 8 || t == 9;
                    i.disposable &= t <= 14 && t & 1 == 0 && tid >= max_tid;
                }
            }
            Codec::Other => return AuInfo { disposable: false, ..i },
        }
    }
    i.irap |= i.idr;
    i.disposable &= i.vcl;
    i
}
/// (NAL length size, parameter sets) of an AVCDecoderConfigurationRecord.
pub fn parse_avcc(b: &[u8]) -> Option<(usize, Vec<Vec<u8>>)> {
    if b.len() < 7 || b[0] != 1 {
        return None;
    }
    let mut out = vec![];
    let mut p = 5;
    for pass in 0..2 {
        let n = if pass == 0 { b.get(p)? & 31 } else { *b.get(p)? };
        p += 1;
        for _ in 0..n {
            let l = u16::from_be_bytes([*b.get(p)?, *b.get(p + 1)?]) as usize;
            out.push(b.get(p + 2..p + 2 + l)?.to_vec());
            p += 2 + l;
        }
    }
    out.retain(|n| !n.is_empty());
    Some(((b[4] & 3) as usize + 1, out))
}
/// H.264 slice that may reference later pictures.
pub fn is_b_slice(nal: &[u8]) -> bool {
    slice_type(nal).is_some_and(|t| t % 5 == 1)
}
/// H.264 slice of intra prediction alone (I or SI: Rec. ITU-T H.264, table 7-6).
pub fn is_i_slice(nal: &[u8]) -> bool {
    slice_type(nal).is_some_and(|t| matches!(t % 5, 2 | 4))
}
fn slice_type(nal: &[u8]) -> Option<u32> {
    if !nal.first().is_some_and(|b| matches!(b & 31, 1 | 5)) {
        return None;
    }
    // first_mb_in_slice, slice_type
    let mut p = 8;
    let mut ue = || -> Option<u32> {
        let bit = |p: usize| nal.get(p / 8).map(|b| (b >> (7 - p % 8) & 1) as u32);
        let mut zeros = 0;
        while bit(p)? == 0 && zeros < 31 {
            zeros += 1;
            p += 1
        }
        let mut v = 0;
        for _ in 0..=zeros {
            v = v << 1 | bit(p)?;
            p += 1
        }
        Some(v - 1)
    };
    ue()?;
    ue()
}
/// NAL units of an HEVCDecoderConfigurationRecord.
fn hvcc_nals(b: &[u8]) -> Option<Vec<&[u8]>> {
    if b.len() < 23 {
        return None;
    }
    let mut out = vec![];
    let mut p = 23;
    for _ in 0..b[22] {
        let n = u16::from_be_bytes([*b.get(p + 1)?, *b.get(p + 2)?]);
        p += 3;
        for _ in 0..n {
            let l = u16::from_be_bytes([*b.get(p)?, *b.get(p + 1)?]) as usize;
            let nal = b.get(p + 2..p + 2 + l)?;
            if !nal.is_empty() {
                out.push(nal)
            }
            p += 2 + l;
        }
    }
    Some(out)
}
/// (NAL length size, parameter sets, temporal layers) of an HEVCDecoderConfigurationRecord.
pub fn parse_hvcc(b: &[u8]) -> Option<(usize, Vec<Vec<u8>>, u8)> {
    let sets = hvcc_nals(b)?.into_iter().filter(|n| is_parameter_set(Codec::Hevc, n)).map(<[u8]>::to_vec).collect();
    Some(((b[21] & 3) as usize + 1, sets, b[21] >> 3 & 7))
}
/// The configuration record carries an alpha channel information SEI (payload 165).
pub fn announces_alpha(b: &[u8]) -> bool {
    hvcc_nals(b).is_some_and(|v| v.iter().any(|n| nal_type(Codec::Hevc, n) == 39 && n.get(2) == Some(&165)))
}
/// Highest temporal id declared by an HEVC SPS.
pub fn hevc_max_tid(sps: &[u8]) -> Option<u8> {
    (sps.len() > 2 && nal_type(Codec::Hevc, sps) == 33).then(|| sps[2] >> 1 & 7)
}
/// All parameter sets of an access unit, in a canonical order (VPS, SPS, PPS).
pub fn parameter_sets<'a>(c: Codec, nals: impl Iterator<Item = &'a [u8]>) -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = vec![];
    for n in nals {
        if is_parameter_set(c, n) && !v.iter().any(|x| x == n) {
            v.push(n.to_vec())
        }
    }
    v.sort_by_key(|n| nal_type(c, n));
    v
}
/// True when the list can configure a decoder.
pub fn complete(c: Codec, ps: &[Vec<u8>]) -> bool {
    let has = |t: u8| ps.iter().any(|n| nal_type(c, n) == t);
    match c {
        Codec::H264 => has(7) && has(8),
        Codec::Hevc => has(32) && has(33) && has(34),
        Codec::Other => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iterators_agree() {
        let nals: [&[u8]; 4] = [&[0x67, 1, 2, 3], &[0x68, 9], &[0x65, 0, 0, 3, 1, 7], &[0x41, 5]];
        let mut b = vec![0u8, 0];
        let mut p = vec![];
        for (i, n) in nals.iter().enumerate() {
            if i % 2 == 0 {
                b.push(0)
            }
            b.extend_from_slice(&[0, 0, 1]);
            b.extend_from_slice(n);
            p.extend_from_slice(&(n.len() as u16).to_be_bytes());
            p.extend_from_slice(n);
        }
        assert_eq!(AnnexB::new(&b).collect::<Vec<_>>(), nals);
        assert_eq!(Prefixed::new(&p, 2).collect::<Vec<_>>(), nals);
        let mut o = vec![];
        annexb_to_prefixed(Codec::H264, &b, &mut o);
        // (picture parameters stay)
        assert_eq!(Prefixed::new(&o, 4).collect::<Vec<_>>(), &nals[1..]);
        assert_eq!(Prefixed::new(&p[..p.len() - 1], 2).count(), 3);
        assert_eq!(AnnexB::new(&[]).count() + AnnexB::new(&[0, 0, 1]).count() + AnnexB::new(&[0; 64]).count(), 0);
        assert!(complete(Codec::H264, &parameter_sets(Codec::H264, AnnexB::new(&b))));
    }
    #[test]
    fn classify() {
        let h = |n: &[&[u8]]| au_info(Codec::H264, n.iter().copied(), 0);
        assert!(h(&[&[0x65, 0]]).idr && !h(&[&[0x65, 0]]).disposable);
        assert!(h(&[&[0x06, 0], &[0x01, 0], &[0x01, 1]]).disposable);
        assert!(!h(&[&[0x01, 0], &[0x21, 1]]).disposable && !h(&[&[0x06, 0]]).disposable);
        let v = |t: u8, tid: u8, max: u8| au_info(Codec::Hevc, [&[t << 1, tid + 1, 0][..]].into_iter(), max);
        assert!(v(21, 0, 0).irap && !v(21, 0, 0).idr && v(19, 0, 0).idr);
        assert!(v(8, 0, 0).rasl && v(8, 0, 0).disposable && !v(9, 0, 0).disposable);
        assert!(!v(0, 0, 1).disposable && v(0, 1, 1).disposable && !v(1, 1, 1).disposable);
    }
}
