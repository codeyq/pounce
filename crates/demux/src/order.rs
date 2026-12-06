//! The order in which pictures are shown, from the pictures themselves (picture order counts of AVC and HEVC), for files that store them in the order
//! of decoding and say nothing more.
use crate::bytes::*;
use crate::codec;

/// Pictures that are looked at before it is believed that the order of decoding is that of showing.
const TRIAL: usize = 64;

/// How counts are counted: from the picture before, as far as it is one that others refer to.
#[derive(Default)]
struct Count { msb: i64, lsb: i64 }
impl Count {
    fn next(&mut self, lsb: i64, bits: u32, start: bool, kept: bool) -> i64 {
        let max = 1i64 << bits;
        if start {
            *self = Count::default();
        }
        let msb = if start {
            0
        } else if lsb < self.lsb && self.lsb - lsb >= max / 2 {
            self.msb + max
        } else if lsb > self.lsb && lsb - self.lsb > max / 2 {
            self.msb - max
        } else {
            self.msb
        };
        if kept {
            (self.msb, self.lsb) = (msb, lsb);
        }
        msb + lsb
    }
}
/// (a sequence begins here, lsb, others refer to it)
struct Head { start: bool, lsb: i64, kept: bool }
fn avc(nals: &[&[u8]], s: &codec::Sps) -> Option<Head> {
    let n = nals.iter().find(|n| n.first().is_some_and(|b| matches!(b & 31, 1 | 5)))?;
    let raw = rbsp(&n[..n.len().min(64)]);
    let mut b = Bits::new(&raw);
    let h = b.u(8);
    let idr = h & 31 == 5;
    for _ in 0..3 {
        b.ue();
    }
    if s.separate_planes {
        b.u(2);
    }
    b.u(s.log2_max_frame_num);
    if !s.frame_mbs_only && b.u1() {
        b.u1();
    }
    if idr {
        b.ue();
    }
    let lsb = b.u(s.log2_max_poc) as i64;
    b.ok.then_some(Head { start: idr, lsb, kept: h >> 5 & 3 != 0 })
}
/// What a picture parameter set adds to slice headers: bits that mean nothing yet, and whether there is a flag about output.
struct Pps { extra: u32, output: bool }
fn pps(n: &[u8]) -> Option<Pps> {
    let raw = rbsp(&n[..n.len().min(64)]);
    let mut b = Bits::new(&raw);
    b.u(16);
    b.ue();
    b.ue();
    b.u1();
    let output = b.u1();
    let extra = b.u(3);
    b.ok.then_some(Pps { extra, output })
}
fn hevc(nals: &[&[u8]], s: &codec::Sps, p: &Pps) -> Option<Head> {
    let n = nals.iter().find(|n| n.len() > 2 && n[0] >> 1 & 63 < 32 && n[2] & 0x80 != 0)?;
    let (ty, layer) = (n[0] >> 1 & 63, n[1] & 7);
    // IDR and BLA begin anew; their counts are not written (IDR) or start from zero
    if matches!(ty, 19 | 20) {
        return Some(Head { start: true, lsb: 0, kept: true });
    }
    let raw = rbsp(&n[..n.len().min(64)]);
    let mut b = Bits::new(&raw);
    b.u(16);
    b.u1();
    if (16..=23).contains(&ty) {
        b.u1();
    }
    b.ue();
    b.u(p.extra);
    b.ue();
    if p.output {
        b.u1();
    }
    if s.separate_planes {
        b.u(2);
    }
    let lsb = b.u(s.log2_max_poc) as i64;
    // leading pictures and those of no reference do not count on
    let kept = layer == 1 && !matches!(ty, 0 | 2 | 4 | 6..=9 | 10 | 12 | 14);
    b.ok.then_some(Head { start: matches!(ty, 16..=18), lsb, kept })
}
/// For every picture in the order of decoding its place in the order of showing. None: they are the same, or cannot be told.
/// `read` gives the first bytes of a picture (Annex B).
pub fn shown(codec_id: &str, atoms: &[(String, Vec<u8>)], n: usize, read: impl Fn(usize, usize) -> Vec<u8>) -> Option<Vec<i64>> {
    let set = |k: &str| atoms.iter().find(|a| a.0 == k).map(|a| a.1.as_slice());
    let is_hevc = match codec_id {
        "h264" => false,
        "hevc" => true,
        _ => return None,
    };
    let (sps, pps) = if is_hevc {
        let l = codec::hvcc_nals(set("hvcC")?);
        (l.iter().find_map(|n| codec::hevc_sps(n))?, l.iter().find(|n| n.len() > 2 && n[0] >> 1 & 63 == 34).and_then(|n| pps(n))?)
    } else {
        let s = codec::avcc_nals(set("avcC")?).iter().find_map(|n| codec::avc_sps(n))?;
        (s, Pps { extra: 0, output: false })
    };
    // with the other kinds of counts pictures are stored as they are shown, or almost never there
    if !is_hevc && sps.poc_type != 0 {
        return None;
    }
    let head = |i: usize| {
        // (parameter sets and messages may lie before the first slice)
        [256usize, 1 << 14].into_iter().find_map(|k| {
            let d = read(i, k);
            let nals = codec::annexb(&d);
            if is_hevc { hevc(&nals, &sps, &pps) } else { avc(&nals, &sps) }
        })
    };
    let mut count = Count::default();
    let mut poc: Vec<(usize, i64)> = Vec::with_capacity(n.min(1 << 22));
    let mut part = 0;
    for i in 0..n {
        let h = head(i)?;
        part += (h.start && i > 0) as usize;
        poc.push((part, count.next(h.lsb, sps.log2_max_poc, h.start, h.kept)));
        if i + 1 == TRIAL.min(n) && poc.windows(2).all(|w| w[0] < w[1]) {
            return None;
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| poc[*i]);
    let mut out = vec![0i64; n];
    order.iter().enumerate().for_each(|(k, i)| out[*i] = k as i64);
    Some(out)
}
/// The same of MPEG-2, of which every picture says its place among those of its group (temporal_reference of ten bits, from 0 after a group's header; Rec. ITU-T H.262,
/// 6.3.9) and what it is made of: the order, and where decoding may begin (pictures of their own behind a sequence header).
pub fn mpeg2(n: usize, read: impl Fn(usize, usize) -> Vec<u8>) -> Option<(Vec<i64>, Vec<bool>)> {
    let head = |d: &[u8]| {
        let at = d.windows(6).position(|w| w[..4] == [0, 0, 1, 0])?;
        let group = find(&d[..at], &[0, 0, 1, 0xb8]).is_some();
        let sequence = find(&d[..at], &[0, 0, 1, 0xb3]).is_some();
        Some((group, sequence, (d[at + 4] as i64) << 2 | d[at + 5] as i64 >> 6, d[at + 5] >> 3 & 7))
    };
    let (mut group, mut last, mut turns) = (0usize, 0i64, 0i64);
    let mut at: Vec<(usize, i64)> = Vec::with_capacity(n.min(1 << 22));
    let mut alone = vec![];
    for i in 0..n {
        let (begins, sequence, t, kind) = [512usize, 1 << 14].into_iter().find_map(|k| head(&read(i, k)))?;
        if begins && i > 0 {
            group += 1;
            (last, turns) = (0, 0);
        }
        turns += if t < last - 512 { 1024 } else if t > last + 512 { -1024 } else { 0 };
        last = t;
        at.push((group, turns + t));
        alone.push(sequence && kind == 1);
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|i| at[*i]);
    let mut out = vec![0i64; n];
    order.iter().enumerate().for_each(|(k, i)| out[*i] = k as i64);
    alone.contains(&true).then_some((out, alone))
}
/// H.264 whose pictures may be made of two fields, with more than 8 bits or more colour than 4:2:0, in words ("10 bit 4:2:2"); few decoders take it.
pub fn rare_fields(codec_id: &str, atoms: &[(String, Vec<u8>)]) -> Option<String> {
    let c = atoms.iter().find(|a| a.0 == "avcC").filter(|_| codec_id == "h264")?;
    let s = codec::avcc_nals(&c.1).iter().find_map(|n| codec::avc_sps(n))?;
    (!s.frame_mbs_only && (s.bits > 8 || s.chroma_idc > 1)).then(|| format!("{} bit {}", s.bits, ["4:0:0", "4:2:0", "4:2:2", "4:4:4"][s.chroma_idc.min(3) as usize]))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_go_on_over_their_end() {
        // four bits: 14, 16 -> 0, 18 -> 2, a picture before them, and back at a new sequence
        let mut c = Count::default();
        let got: Vec<i64> = [(0, true, true), (14, false, true), (10, false, false), (2, false, true), (0, false, false), (12, false, true), (8, false, false), (0, true, true), (4, false, true), (15, false, false)].map(|(l, s, k)| c.next(l, 4, s, k)).to_vec();
        // 14 is nearer from below (-2) than from above: a decoder takes it as a picture before
        assert_eq!(got, [0, -2, -6, 2, 0, -4, -8, 0, 4, -1]);
        let mut c = Count::default();
        let got: Vec<i64> = [(0, true, true), (6, false, true), (12, false, true), (2, false, true), (14, false, false), (8, false, true)].map(|(l, s, k)| c.next(l, 4, s, k)).to_vec();
        assert_eq!(got, [0, 6, 12, 18, 14, 24]);
    }
}
