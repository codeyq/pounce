//! Which pictures a picture of HEVC refers to, from the headers of slices: whoever wants one picture need not decode all that lie in front of it.
//!
//! The reference picture set of a slice names everything that this picture and those behind it may refer to (and says which of them this picture
//! itself does); whatever is not in it is given up by the decoder for good. So the pictures that a picture needs are known exactly. What is not
//! understood here (long-term references, layers, fields) is None: then everything is decoded.
use crate::bytes::*;
use crate::codec;

/// Reference pictures by their distance in the order of showing, and whether the picture itself refers to them.
pub type Set = Vec<(i32, bool)>;
/// Most pictures a set may name.
const MOST: u32 = 16;
/// What a sequence parameter set says about references.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub(crate) sets: Vec<Set>,
    pub(crate) long: bool,
    pub(crate) fields: bool,
}
/// One set, as parameter sets and slices write it. `known`: those before it.
pub(crate) fn set(b: &mut Bits, known: &[Set], of_slice: bool) -> Option<Set> {
    let mut neg: Set = vec![];
    let mut pos: Set = vec![];
    if !known.is_empty() && b.u1() {
        let back = if of_slice { b.ue() as usize + 1 } else { 1 };
        let from = known.get(known.len().checked_sub(back)?)?;
        let sign = b.u1();
        let by = b.ue().min(1 << 15) as i32 + 1;
        let by = if sign { -by } else { by };
        // for each picture of that set, and for the one it belongs to: whether it is referred to, or at least kept
        let told: Vec<(bool, bool)> = (0..=from.len())
            .map(|_| {
                let used = b.u1();
                (used, used || b.u1())
            })
            .collect();
        let n = from.iter().take_while(|d| d.0 < 0).count();
        let of = |j: usize| (from[j].0 + by, told[j]);
        let itself = (by, told[from.len()]);
        let shifted = |order: &mut dyn Iterator<Item = (i32, (bool, bool))>, keep: fn(i32) -> bool| -> Set {
            order.filter(|(d, (_, kept))| keep(*d) && *kept).map(|(d, (used, _))| (d, used)).collect()
        };
        neg = shifted(&mut (n..from.len()).rev().map(of).chain([itself]).chain((0..n).map(of)), |d| d < 0);
        pos = shifted(&mut (0..n).rev().map(of).chain([itself]).chain((n..from.len()).map(of)), |d| d > 0);
    } else {
        let (n, p) = (b.ue(), b.ue());
        if n > MOST || p > MOST {
            return None;
        }
        for (k, out, sign) in [(n, &mut neg, -1), (p, &mut pos, 1)] {
            let mut d = 0;
            for _ in 0..k {
                d += (b.ue().min(1 << 15) as i32 + 1) * sign;
                out.push((d, b.u1()))
            }
        }
    }
    (b.ok && neg.len() + pos.len() <= MOST as usize).then(|| neg.into_iter().chain(pos).collect())
}
struct Pps {
    id: u32,
    extra: u32,
    output: bool,
}
fn pps(n: &[u8]) -> Option<Pps> {
    let raw = rbsp(&n[..n.len().min(64)]);
    let mut b = Bits::new(&raw);
    b.u(16);
    let id = b.ue();
    b.ue();
    b.u1();
    let output = b.u1();
    let extra = b.u(3);
    b.ok.then_some(Pps { id, extra, output })
}
/// What a picture says of itself in its first slice.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// Nothing behind it refers to anything before it.
    pub fresh: bool,
    /// The low bits of its place in the order of showing.
    lsb: i64,
    /// The places of those behind it are counted from it.
    kept: bool,
    /// It refers to nothing itself: what it names is for those behind it.
    alone: bool,
    pub refs: Set,
}
/// The parameter sets of a stream, as far as they are needed to read the heads of its pictures.
pub struct Sets {
    bits: u32,
    planes: bool,
    rules: Rules,
    pps: Vec<Pps>,
}
impl Sets {
    /// None when the stream has something that is not understood.
    pub fn new(nals: &[Vec<u8>]) -> Option<Sets> {
        let of = |t: u8| nals.iter().filter(move |n| n.len() > 4 && n[0] >> 1 & 63 == t && layer(n) == 0);
        // (a video parameter set that knows of more than one layer: alpha, other eyes)
        if of(32).any(|v| u16::from_be_bytes([v[2], v[3]]) >> 4 & 63 != 0) {
            return None;
        }
        let mut sps = of(33);
        let s = codec::hevc_sps(sps.next()?)?;
        if sps.next().is_some() {
            return None;
        }
        let rules = s.refs.clone().filter(|r| !r.long && !r.fields && !s.interlaced)?;
        let pps = of(34).map(|n| pps(n)).collect::<Option<Vec<_>>>()?;
        Some(Sets { bits: s.log2_max_poc, planes: s.separate_planes, rules, pps })
    }
    /// Of the first slice of a picture (the first bytes of it will do).
    pub fn head(&self, n: &[u8]) -> Option<Head> {
        let (ty, sub) = (n.first()? >> 1 & 63, n.get(1)? & 7);
        if n.len() < 4 || n[2] & 0x80 == 0 || layer(n) != 0 || ty > 21 || (10..16).contains(&ty) {
            return None;
        }
        let raw = rbsp(&n[..n.len().min(HEAD)]);
        let mut b = Bits::new(&raw);
        b.u(17);
        if ty >= 16 {
            b.u1();
        }
        let id = b.ue();
        let p = self.pps.iter().find(|p| p.id == id)?;
        b.u(p.extra);
        b.ue();
        if p.output {
            b.u1();
        }
        if self.planes {
            b.u(2);
        }
        if matches!(ty, 19 | 20) {
            return b.ok.then_some(Head { fresh: true, lsb: 0, kept: true, alone: true, refs: vec![] });
        }
        let lsb = b.u(self.bits) as i64;
        let sets = &self.rules.sets;
        let refs = if !b.u1() {
            set(&mut b, sets, true)?
        } else {
            let k = if sets.len() > 1 { b.u(usize::BITS - (sets.len() - 1).leading_zeros()) } else { 0 };
            sets.get(k as usize)?.clone()
        };
        // leading pictures and those of no reference do not count on
        let kept = sub == 1 && (ty >= 16 || (ty & 1 == 1 && ty != 7 && ty != 9));
        b.ok.then_some(Head { fresh: matches!(ty, 16..=18), lsb, kept, alone: ty >= 16, refs })
    }
}
/// So many bytes of a slice are enough to read its head.
pub const HEAD: usize = 160;
fn layer(n: &[u8]) -> u8 {
    (n[0] & 1) << 5 | n[1] >> 3
}
/// For each of some pictures that follow each other in the order of decoding, the first one a sync picture: which of them it refers to (first) and
/// which of them anything behind it may (both). None: one that it refers to is not among them.
pub fn resolve(sets: &Sets, heads: &[Head]) -> Vec<Option<(Vec<u32>, Vec<u32>)>> {
    let max = 1i64 << sets.bits;
    let (mut msb, mut last) = (0i64, 0i64);
    // places of pictures since the last fresh one
    let mut at: std::collections::HashMap<i64, u32> = Default::default();
    heads
        .iter()
        .enumerate()
        .map(|(i, h)| {
            if h.fresh || i == 0 {
                at.clear();
                (msb, last) = (0, 0);
            }
            let m = match h.lsb - last {
                _ if h.fresh || i == 0 => 0,
                d if d <= -max / 2 => msb + max,
                d if d > max / 2 => msb - max,
                _ => msb,
            };
            if h.kept {
                (msb, last) = (m, h.lsb);
            }
            let poc = m + h.lsb;
            let mut lost = false;
            let (mut own, mut all) = (vec![], vec![]);
            for (d, used) in &h.refs {
                match at.get(&(poc + *d as i64)) {
                    Some(k) => {
                        all.push(*k);
                        if *used && !h.alone {
                            own.push(*k)
                        }
                    }
                    None => lost |= *used && !h.alone,
                }
            }
            at.insert(poc, i as u32);
            (!lost).then_some((own, all))
        })
        .collect()
}
/// Which of some pictures (`resolve`) have to be decoded for the last of them, for `also`, and for everything behind the last one: what that may refer to
/// stands in the set of the last one, all of it. The first one is the sync picture. None: it cannot be told.
pub fn needed(of: &[Option<(Vec<u32>, Vec<u32>)>], also: impl IntoIterator<Item = u32>) -> Option<Vec<bool>> {
    let last = of.len().checked_sub(1)?;
    let mut need = vec![false; last + 1];
    let mut open = vec![0, last as u32];
    open.extend(&of[last].as_ref()?.1);
    open.extend(also.into_iter().filter(|k| *k as usize <= last));
    while let Some(k) = open.pop() {
        if !std::mem::replace(&mut need[k as usize], true) {
            open.extend(&of[k as usize].as_ref()?.0)
        }
    }
    Some(need)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_has_to_be_decoded() {
        let p = |own: &[u32], all: &[u32]| Some((own.to_vec(), all.to_vec()));
        // I, P, two pictures of their own between them, P; the last one keeps the third for those behind it, which refers to the second
        let v = [p(&[], &[]), p(&[0], &[0]), p(&[0, 1], &[0, 1]), p(&[2], &[1, 2]), p(&[1], &[1, 3]), p(&[1], &[1, 3])];
        assert_eq!(needed(&v, []), Some(vec![true, true, true, true, false, true]));
        assert_eq!(needed(&v[..5], []), Some(vec![true, true, true, true, true]));
        assert_eq!(needed(&v[..2], []), Some(vec![true, true]));
        let w = [p(&[], &[]), p(&[0], &[0]), p(&[0, 1], &[0, 1]), p(&[2], &[1, 2]), p(&[1], &[1])];
        assert_eq!(needed(&w, []), Some(vec![true, true, false, false, true]));
        assert_eq!(needed(&w, [2, 9]), Some(vec![true, true, true, false, true]));
        assert_eq!(needed(&w, [3]), Some(vec![true; 5]));
        // what cannot be told says nothing about those that need it, and nothing against the others
        let u = [p(&[], &[]), None, p(&[0], &[0])];
        assert_eq!((needed(&u, []), needed(&u, [1])), (Some(vec![true, false, true]), None));
    }
    struct W(Vec<u8>, u32);
    impl W {
        fn u(&mut self, v: u32, n: u32) {
            for k in (0..n).rev() {
                if self.1 % 8 == 0 {
                    self.0.push(0)
                }
                *self.0.last_mut().unwrap() |= ((v >> k & 1) as u8) << (7 - self.1 % 8);
                self.1 += 1;
            }
        }
        fn ue(&mut self, v: u32) {
            let n = 32 - (v + 1).leading_zeros();
            self.u(0, n - 1);
            self.u(v + 1, n)
        }
    }
    fn sets(known: Vec<Set>) -> Sets {
        Sets { bits: 4, planes: false, rules: Rules { sets: known, ..Default::default() }, pps: vec![Pps { id: 0, extra: 0, output: false }] }
    }
    /// A slice of a picture: its place and what it names.
    fn slice(ty: u8, poc: u32, refs: &[(i32, bool)]) -> Vec<u8> {
        let mut w = W(vec![], 0);
        w.u((ty as u32) << 1, 8);
        w.u(1, 8);
        w.u(1, 1);
        if ty >= 16 {
            w.u(0, 1)
        }
        w.ue(0);
        w.ue(1);
        if !matches!(ty, 19 | 20) {
            w.u(poc & 15, 4);
            w.u(0, 1);
            let (n, p): (Vec<_>, Vec<_>) = refs.iter().partition(|r| r.0 < 0);
            w.ue(n.len() as u32);
            w.ue(p.len() as u32);
            for side in [n, p] {
                let mut d = 0;
                for (x, used) in side {
                    w.ue(((x - d).abs() - 1) as u32);
                    w.u(used as u32, 1);
                    d = x
                }
            }
        }
        w.u(0x7fff_ffff, 31);
        w.0
    }
    #[test]
    fn what_a_picture_refers_to() {
        // I0 P4 B2 b1 b3 P8 B6 ... as hardware encoders write it, past the end of the low bits
        let s = sets(vec![]);
        let mut pics = vec![slice(20, 0, &[])];
        for p in (4..40).step_by(4) {
            let back = if p > 4 { vec![(-4, true), (-8, false)] } else { vec![(-4, true)] };
            pics.push(slice(1, p, &back));
            pics.push(slice(1, p - 2, &[(-2, true), (2, true)]));
            pics.push(slice(1, p - 3, &[(-1, true), (1, true), (3, false)]));
            pics.push(slice(1, p - 1, &[(-1, true), (-3, false), (1, true)]));
        }
        let heads: Vec<Head> = pics.iter().map(|p| s.head(p).unwrap()).collect();
        let r = resolve(&s, &heads);
        assert_eq!(r[0], Some((vec![], vec![])));
        for g in 0..9u32 {
            let p = 1 + 4 * g;
            let before = if g == 0 { 0 } else { p - 4 };
            let older = if g < 2 { 0 } else { p - 8 };
            let all = if g == 0 { vec![0] } else { vec![before, older] };
            assert_eq!(r[p as usize], Some((vec![before], all)), "P {g}");
            assert_eq!(r[p as usize + 1], Some((vec![before, p], vec![before, p])), "B {g}");
            assert_eq!(r[p as usize + 2], Some((vec![before, p + 1], vec![before, p + 1, p])), "b {g}");
            assert_eq!(r[p as usize + 3], Some((vec![p + 1, p], vec![p + 1, before, p])), "b {g}");
        }
    }
    #[test]
    fn sets_that_are_told_by_others() {
        // (-1, -2, 1): one that is the same one picture further on
        let known = vec![vec![(-1, true), (-2, true), (1, false)]];
        let mut w = W(vec![], 0);
        w.u(1, 1);
        w.u(1, 1);
        w.ue(0);
        for _ in 0..4 {
            w.u(1, 1)
        }
        w.u(0xff, 8);
        let mut b = Bits::new(&w.0);
        assert_eq!(set(&mut b, &known, false), Some(vec![(-1, true), (-2, true), (-3, true)]));
        // one picture further back: the one before it is kept but not referred to, the one after it is given up, the one it is told by is referred to
        let mut w = W(vec![], 0);
        w.u(1, 1);
        w.u(0, 1);
        w.ue(0);
        for (bits, n) in [(0b00, 2), (0b01, 2), (0b00, 2), (0b1, 1)] {
            w.u(bits, n)
        }
        w.u(0xff, 8);
        let mut b = Bits::new(&w.0);
        assert_eq!(set(&mut b, &known, false), Some(vec![(-1, false), (1, true)]));
        // by the index of a slice
        let s = sets(vec![vec![(-1, true)], vec![(-2, true), (2, false)], vec![(-4, true)]]);
        let mut w = W(vec![], 0);
        w.u(2, 8);
        w.u(1, 8);
        w.u(1, 1);
        w.ue(0);
        w.ue(1);
        w.u(6, 4);
        w.u(1, 1);
        w.u(1, 2);
        w.u(0x7fff_ffff, 31);
        assert_eq!(s.head(&w.0).unwrap().refs, vec![(-2, true), (2, false)]);
        // what is not understood says nothing
        assert!(s.head(&[0x2a, 1]).is_none() && s.head(&[]).is_none() && s.head(&[60, 9, 0xff, 0xff]).is_none());
    }
    #[test]
    fn a_reference_that_is_not_there() {
        let s = sets(vec![]);
        let heads: Vec<Head> = [slice(21, 8, &[(-8, true)]), slice(1, 10, &[(-2, true), (-4, false)]), slice(1, 9, &[(-9, true)])].iter().map(|p| s.head(p).unwrap()).collect();
        let r = resolve(&s, &heads);
        assert_eq!(r[0], Some((vec![], vec![])));
        assert_eq!(r[1], Some((vec![0], vec![0])));
        assert_eq!(r[2], None);
    }
}
