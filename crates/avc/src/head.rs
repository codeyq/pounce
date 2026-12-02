//! Parameter sets (7.3.2.1, 7.3.2.2) and the headers of slices (7.3.3).
use crate::Error;
use crate::bits::{Bits, unescape};
use crate::tables::*;

/// Rec. ITU-T H.264 (08/2024), A.3.1 and A.3.2, table A-1: level_idc, MaxFS (macroblocks of a frame) and MaxDpbMbs (macroblocks of the frames that are kept).
/// (Level 1b, 9 or 11 with constraint_set3_flag, has those of 1.)
const LEVELS: [(u32, u32, u32); 20] = [
    (9, 99, 396),
    (10, 99, 396),
    (11, 396, 900),
    (12, 396, 2376),
    (13, 396, 2376),
    (20, 396, 2376),
    (21, 792, 4752),
    (22, 1620, 8100),
    (30, 1620, 8100),
    (31, 3600, 18000),
    (32, 5120, 20480),
    (40, 8192, 32768),
    (41, 8192, 32768),
    (42, 8704, 34816),
    (50, 22080, 110_400),
    (51, 36864, 184_320),
    (52, 36864, 184_320),
    (60, 139_264, 696_320),
    (61, 139_264, 696_320),
    (62, 139_264, 696_320),
];
/// Frames of `w` by `h` macroblocks that a decoder keeps: MaxDpbFrames of A.3.1, Min(MaxDpbMbs / (PicWidthInMbs * FrameHeightInMbs), 16), of the level that the
/// stream names. One that names a level which its pictures or its references do not fit into gets the next one that they do (encoders write what they were told
/// to), and the highest one is the end. None: no level has pictures that large (MaxFS; no side is longer than Sqrt(MaxFS * 8)).
fn room(level: u32, w: u32, h: u32, refs: u32) -> Option<u32> {
    let mbs = w.saturating_mul(h);
    let fits = |max: u32| mbs <= max && [w, h].iter().all(|n| n.saturating_mul(*n) <= max * 8);
    let frames = |dpb: u32| (dpb / mbs.max(1)).min(16);
    let known = LEVELS.iter().filter(|l| l.0 >= level.min(62) && fits(l.1));
    known.clone().find(|l| frames(l.2) >= refs).or(known.last()).map(|l| frames(l.2).max(1))
}

/// Scaling lists in zigzag order: of 4 (Y, Cb, Cr of intra blocks and of others) and of 8 (Y of both).
type Lists = ([[u8; 16]; 6], [[u8; 64]; 2]);
/// Table 7-2.
const DEFAULTS: Lists = ([DEFAULT4_INTRA, DEFAULT4_INTRA, DEFAULT4_INTRA, DEFAULT4_INTER, DEFAULT4_INTER, DEFAULT4_INTER], [DEFAULT8_INTRA, DEFAULT8_INTER]);
#[derive(Clone, Debug)]
pub struct Sps {
    pub id: u32,
    pub width: u32,
    /// Coded, of the whole frame.
    pub height: u32,
    /// Left, right, top, bottom, in samples of luma.
    pub crop: [u32; 4],
    /// 1 or 2.
    pub chroma: u32,
    pub bits: u32,
    pub frames_only: bool,
    pub adaptive: bool,
    pub frame_num_bits: u32,
    pub poc_type: u32,
    pub poc_bits: u32,
    delta_always_zero: bool,
    pub offset_non_ref: i32,
    pub offset_bottom: i32,
    pub ref_offsets: Vec<i32>,
    /// Reference frames that are kept, and how many its level keeps at all.
    pub refs: u32,
    pub room: u32,
    /// Numbers may be left out.
    pub gaps: bool,
    /// Vectors of direct blocks are of 8 by 8.
    pub direct8: bool,
    lists: Option<Lists>,
}
/// scaling_list (7.3.2.1.1.1); none: the default one is meant.
fn list(b: &mut Bits, n: usize) -> Option<Vec<u8>> {
    let (mut last, mut next) = (8i32, 8i32);
    let mut o = Vec::with_capacity(n);
    for j in 0..n {
        if next != 0 {
            next = (last + b.se().clamp(-512, 512)).rem_euclid(256);
            if j == 0 && next == 0 {
                return None;
            }
        }
        last = if next == 0 { last } else { next };
        o.push(last as u8);
    }
    Some(o)
}
/// The lists of a parameter set; `fall` is what stands in where none is there (rules A and B of table 7-2).
fn lists(b: &mut Bits, eight: usize, fall: &Lists) -> Lists {
    let mut o = (fall.0, fall.1);
    for i in 0..6 + eight {
        let there = b.bit();
        if i < 6 {
            o.0[i] = if there {
                list(b, 16).map_or(DEFAULTS.0[i], |l| std::array::from_fn(|k| l[k]))
            } else if i % 3 > 0 {
                o.0[i - 1]
            } else {
                fall.0[i]
            };
        } else if there {
            let v = list(b, 64).map_or(DEFAULTS.1[i % 2], |l| std::array::from_fn(|k| l[k]));
            if i < 8 {
                o.1[i - 6] = v;
            }
        }
    }
    o
}
impl Sps {
    /// `nal` with its first byte.
    pub fn parse(nal: &[u8]) -> Result<Sps, Error> {
        let raw = unescape(nal.get(1..nal.len().min(4096)).unwrap_or(&[]));
        let mut b = Bits::new(&raw);
        let profile = b.u(8);
        // (flags, the level)
        b.u(8);
        let level = b.u(8);
        let id = b.ue();
        let (mut chroma, mut bits, mut scaling) = (1, 8, None);
        if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
            chroma = b.ue();
            if chroma == 3 {
                return Err(Error::Unsupported("4:4:4"));
            }
            bits = b.ue().min(8) + 8;
            let of_chroma = b.ue().min(8) + 8;
            if of_chroma != bits {
                return Err(Error::Unsupported("chroma of another depth than luma"));
            }
            if b.bit() {
                return Err(Error::Unsupported("lossless macroblocks"));
            }
            if b.bit() {
                scaling = Some(lists(&mut b, 2, &DEFAULTS));
            }
        }
        if !matches!(chroma, 1 | 2) {
            return Err(Error::Unsupported("pictures without colour"));
        }
        if bits > 10 {
            return Err(Error::Unsupported("more than 10 bits"));
        }
        let frame_num_bits = b.ue() + 4;
        let poc_type = b.ue();
        let (mut poc_bits, mut zero, mut offset_non_ref, mut offset_bottom, mut ref_offsets) = (0, false, 0, 0, vec![]);
        match poc_type {
            0 => poc_bits = b.ue() + 4,
            1 => {
                zero = b.bit();
                (offset_non_ref, offset_bottom) = (b.se(), b.se());
                for _ in 0..b.ue().min(255) {
                    ref_offsets.push(b.se());
                }
            }
            _ => {}
        }
        let refs = b.ue();
        let gaps = b.bit();
        let (w, h) = (b.ue().saturating_add(1).saturating_mul(16), b.ue().saturating_add(1).saturating_mul(16));
        let frames_only = b.bit();
        let height = h.saturating_mul(if frames_only { 1 } else { 2 });
        let adaptive = !frames_only && b.bit();
        let direct8 = b.bit();
        let mut crop = [0; 4];
        if b.bit() {
            let x = 2;
            let y = if chroma == 1 { 2 } else { 1 } * if frames_only { 1 } else { 2 };
            crop = [x, x, y, y].map(|unit| b.ue().saturating_mul(unit));
        }
        if b.over() || id > 31 || frame_num_bits > 16 || poc_bits > 16 || poc_type > 2 || refs > 16 {
            return Err(Error::Damaged("the sequence parameters"));
        }
        let room = room(level, w / 16, height / 16, refs).ok_or(Error::Damaged("a picture larger than any level has"))?;
        if crop[0].saturating_add(crop[1]) >= w || crop[2].saturating_add(crop[3]) >= height {
            return Err(Error::Damaged("the size of the picture"));
        }
        Ok(Sps { id, width: w, height, crop, chroma, bits, frames_only, adaptive, frame_num_bits, poc_type, poc_bits, delta_always_zero: zero, offset_non_ref, offset_bottom, ref_offsets, refs, room, gaps, direct8, lists: scaling })
    }
}
#[derive(Clone, Debug)]
pub struct Pps {
    pub id: u32,
    pub sps: u32,
    pub cabac: bool,
    poc_present: bool,
    qp: i32,
    /// Of Cb and Cr.
    pub qp_offset: [i32; 2],
    deblock_present: bool,
    redundant_present: bool,
    active: [u32; 2],
    pub weighted: bool,
    /// How two predictions are weighted: 0 the mean, 1 as the slice says, 2 by their distance.
    pub weighted_bi: u32,
    /// Intra blocks look at intra ones only.
    pub constrained: bool,
    pub transform8: bool,
    /// What lies behind it, read when its SPS is known: the matrices.
    lists: Option<Vec<u8>>,
}
impl Pps {
    pub fn parse(nal: &[u8]) -> Result<Pps, Error> {
        let raw = unescape(nal.get(1..nal.len().min(4096)).unwrap_or(&[]));
        let mut b = Bits::closed(&raw);
        let (id, sps) = (b.ue(), b.ue());
        let cabac = b.bit();
        let poc_present = b.bit();
        if b.ue() > 0 {
            return Err(Error::Unsupported("groups of slices"));
        }
        let active = [b.ue(), b.ue()].map(|n| n.min(31) + 1);
        let weighted = b.bit();
        let weighted_bi = b.u(2);
        let qp = 26 + b.se();
        b.se();
        let first = b.se();
        let deblock_present = b.bit();
        let constrained = b.bit();
        let redundant_present = b.bit();
        let mut p = Pps { id, sps, cabac, poc_present, qp, qp_offset: [first; 2], deblock_present, redundant_present, active, weighted, weighted_bi, constrained, transform8: false, lists: None };
        if b.over() || id > 255 || sps > 31 || weighted_bi > 2 || !(-40..=77).contains(&qp) {
            return Err(Error::Damaged("the picture parameters"));
        }
        if b.more() {
            p.transform8 = b.bit();
            if b.bit() {
                // the bits of the matrices, from the first one on
                let rest = (b.pos..raw.len() * 8).map(|i| raw[i / 8] >> (7 - i % 8) & 1).collect::<Vec<_>>();
                p.lists = Some(rest.chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (i, b)| v | b << (7 - i))).collect());
                lists(&mut b, if p.transform8 { 2 } else { 0 }, &DEFAULTS);
            }
            p.qp_offset[1] = b.se();
        }
        if b.over() || p.qp_offset.iter().any(|o| !(-12..=12).contains(o)) {
            return Err(Error::Damaged("the picture parameters"));
        }
        Ok(p)
    }
}
/// What a coefficient is worth (LevelScale, 8.5.9), by the remainder of qp / 6 and its place: of blocks of 4 (Y, Cb, Cr, intra and others) and of 8 (intra and others).
pub struct Scale {
    pub four: [[[i32; 16]; 6]; 6],
    pub eight: Box<[[[i32; 64]; 6]; 2]>,
}
impl Scale {
    pub fn new(s: &Sps, p: &Pps) -> Scale {
        let flat: Lists = ([[16; 16]; 6], [[16; 64]; 2]);
        let of_sps = s.lists.unwrap_or(flat);
        let l = match &p.lists {
            Some(d) => lists(&mut Bits::new(d), if p.transform8 { 2 } else { 0 }, &if s.lists.is_some() { of_sps } else { DEFAULTS }),
            None => of_sps,
        };
        let mut o = Scale { four: [[[0; 16]; 6]; 6], eight: Box::new([[[0; 64]; 6]; 2]) };
        for m in 0..6 {
            for (k, &at) in ZIGZAG4.iter().enumerate() {
                // (8-314)
                let (i, j) = (at / 4, at % 4);
                let n = NORM4[m][match (i % 2, j % 2) {
                    (0, 0) => 0,
                    (1, 1) => 1,
                    _ => 2,
                }];
                for c in 0..6 {
                    o.four[c][m][at as usize] = n as i32 * l.0[c][k] as i32;
                }
            }
            for (k, &at) in ZIGZAG8.iter().enumerate() {
                // (8-317)
                let (i, j) = (at / 8, at % 8);
                let n = NORM8[m][match (i % 4, j % 4) {
                    (0, 0) => 0,
                    (1 | 3, 1 | 3) => 1,
                    (2, 2) => 2,
                    (0, 1 | 3) | (1 | 3, 0) => 3,
                    (0, 2) | (2, 0) => 4,
                    _ => 5,
                }];
                for c in 0..2 {
                    o.eight[c][m][at as usize] = n as i32 * l.1[c][k] as i32;
                }
            }
        }
        o
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Type {
    P,
    B,
    I,
}
/// Weight and offset of luma, Cb and Cr.
pub type Weight = [(i32, i32); 3];
#[derive(Clone, Debug)]
pub struct Head {
    pub first: usize,
    pub kind: Type,
    pub pps: u32,
    pub idr: bool,
    pub ref_idc: u8,
    pub num: u32,
    /// A picture of one field, and whether it is the lower one.
    pub field: Option<bool>,
    pub poc_lsb: u32,
    pub delta_bottom: i32,
    pub delta_poc: [i32; 2],
    /// Direct blocks take after their neighbours, else after the picture that is first in the second list.
    pub spatial: bool,
    /// Entries of the lists.
    pub active: [u32; 2],
    /// How the lists are changed: what is done, and a number.
    pub modify: [Vec<(u32, u32)>; 2],
    /// Denominators of luma and chroma (as powers of two), and the weights of each entry.
    pub denominators: [u32; 2],
    pub weights: [Vec<Weight>; 2],
    pub long_idr: bool,
    /// What becomes of kept pictures: what is done, and its numbers.
    pub manage: Vec<(u32, u32, u32)>,
    pub cabac_init: usize,
    pub qp: i32,
    /// 0 on, 1 off, 2 not over the borders of slices.
    pub deblock: u32,
    pub alpha: i32,
    pub beta: i32,
    /// Where the macroblocks begin, in bits.
    pub at: usize,
}
impl Head {
    /// `raw` without its escapes and without the byte of the unit.
    pub fn parse(raw: &[u8], byte: u8, find: impl Fn(u32) -> Option<(Sps, Pps)>) -> Result<Head, Error> {
        let mut b = Bits::closed(raw);
        let first = b.ue() as usize;
        let kind = match b.ue() % 5 {
            0 => Type::P,
            1 => Type::B,
            2 => Type::I,
            _ => return Err(Error::Unsupported("switching slices")),
        };
        let pps = b.ue();
        let (s, p) = find(pps).ok_or(Error::Damaged("a slice names parameters that are not there"))?;
        let num = b.u(s.frame_num_bits);
        let field = if !s.frames_only && b.bit() { Some(b.bit()) } else { None };
        let idr = byte & 31 == 5;
        let ref_idc = byte >> 5 & 3;
        if idr {
            b.ue();
        }
        let (mut poc_lsb, mut delta_bottom, mut delta_poc) = (0, 0, [0; 2]);
        if s.poc_type == 0 {
            poc_lsb = b.u(s.poc_bits);
            if p.poc_present && field.is_none() {
                delta_bottom = b.se();
            }
        } else if s.poc_type == 1 && !s.delta_always_zero {
            delta_poc[0] = b.se();
            if p.poc_present && field.is_none() {
                delta_poc[1] = b.se();
            }
        }
        if p.redundant_present && b.ue() > 0 {
            return Err(Error::Unsupported("slices that stand in for others"));
        }
        let spatial = kind == Type::B && b.bit();
        let mut active = p.active;
        let (mut modify, mut weights, mut denominators) = ([vec![], vec![]], [vec![], vec![]], [0, 0]);
        let lists = match kind {
            Type::I => 0,
            Type::P => 1,
            Type::B => 2,
        };
        if lists > 0 {
            if b.bit() {
                for a in active.iter_mut().take(lists) {
                    *a = b.ue().saturating_add(1);
                }
            }
            // (num_ref_idx_l0_active_minus1: 15 at most of frames, 31 of fields)
            if active.iter().take(lists).any(|a| *a > if field.is_some() { 32 } else { 16 }) {
                return Err(Error::Damaged("the header of a slice"));
            }
            for (m, n) in modify.iter_mut().zip(active).take(lists) {
                if b.bit() {
                    loop {
                        match b.ue() {
                            3 => break,
                            // (7.4.3.1: no more of them than entries)
                            op @ 0..=2 if m.len() < n as usize => m.push((op, b.ue())),
                            _ => return Err(Error::Damaged("the header of a slice")),
                        }
                    }
                }
            }
            if (p.weighted && kind == Type::P) || (p.weighted_bi == 1 && kind == Type::B) {
                denominators = [b.ue(), b.ue()];
                if denominators.iter().any(|d| *d > 7) {
                    return Err(Error::Damaged("the header of a slice"));
                }
                let up = s.bits - 8;
                for x in 0..lists {
                    for _ in 0..active[x] {
                        let mut w: Weight = [(1 << denominators[0], 0), (1 << denominators[1], 0), (1 << denominators[1], 0)];
                        if b.bit() {
                            w[0] = (b.se().clamp(-128, 127), b.se().clamp(-128, 127) << up);
                        }
                        if b.bit() {
                            for c in &mut w[1..] {
                                *c = (b.se().clamp(-128, 127), b.se().clamp(-128, 127) << up);
                            }
                        }
                        weights[x].push(w);
                    }
                }
            }
        }
        let (mut long_idr, mut manage) = (false, vec![]);
        if ref_idc != 0 {
            if idr {
                b.bit();
                long_idr = b.bit();
            } else if b.bit() {
                loop {
                    match b.ue() {
                        0 => break,
                        _ if b.over() => return Err(Error::Damaged("the header of a slice")),
                        3 => manage.push((3, b.ue(), b.ue())),
                        // (table 7-9)
                        op @ (1 | 2 | 4 | 6) => manage.push((op, b.ue(), 0)),
                        5 => manage.push((5, 0, 0)),
                        _ => return Err(Error::Damaged("the header of a slice")),
                    }
                }
            }
        }
        let cabac_init = if p.cabac && kind != Type::I { b.ue() as usize + 1 } else { 0 };
        let qp = p.qp + b.se();
        let (mut deblock, mut alpha, mut beta) = (0, 0, 0);
        if p.deblock_present {
            deblock = b.ue();
            if deblock != 1 {
                (alpha, beta) = (b.se() * 2, b.se() * 2);
            }
        }
        let low = -6 * (s.bits as i32 - 8);
        if !b.more() || cabac_init > 3 || deblock > 2 || !(low..=51).contains(&qp) || !(-12..=12).contains(&alpha) || !(-12..=12).contains(&beta) {
            return Err(Error::Damaged("the header of a slice"));
        }
        Ok(Head { first, kind, pps, idr, ref_idc, num, field, poc_lsb, delta_bottom, delta_poc, spatial, active, modify, denominators, weights, long_idr, manage, cabac_init, qp, deblock, alpha, beta, at: b.pos })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Table A-1 as it is used: what cameras write, the largest picture, what is larger, and streams that name a level which is too low for them.
    #[test]
    fn what_levels_keep() {
        for (level, w, h, refs, want) in [
            // 1080 at 4.1 and 4.2: 4 frames; 720p: 9; 2160p at 5.1: 5
            (41, 120, 68, 4, Some(4)),
            (42, 120, 68, 2, Some(4)),
            (41, 80, 45, 4, Some(9)),
            (51, 240, 135, 5, Some(5)),
            (10, 11, 9, 4, Some(4)),
            // the largest one, as wide as it can be, and what is larger in one way or the other
            (62, 512, 272, 5, Some(5)),
            (62, 1055, 132, 1, Some(5)),
            (62, 1056, 8, 1, None),
            (62, 8, 1056, 1, None),
            (62, 1024, 1024, 1, None),
            // a level that is too low for the picture, or for the references
            (30, 120, 68, 4, Some(4)),
            (41, 120, 68, 16, Some(16)),
            (62, 512, 272, 16, Some(5)),
            // one that is not known
            (255, 120, 68, 4, Some(16)),
            (0, 120, 68, 1, Some(4)),
        ] {
            assert_eq!(room(level, w, h, refs), want, "level {level}, {w} by {h}, {refs} references");
        }
        assert!(LEVELS.windows(2).all(|l| l[0].0 < l[1].0 && l[0].1 <= l[1].1 && l[0].2 <= l[1].2));
    }
}
