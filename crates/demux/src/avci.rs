//! AVC-Intra (SMPTE RP 2027) is also recorded without its parameter sets: what they say is laid down for each class and size.
use crate::codec;
use crate::VideoDesc;

struct Class {
    w: u32,
    h: u32,
    fields: bool,
    /// Beside 1: the shape of a sample (table E-1).
    sar: u8,
    profile: u8,
    level: u8,
    /// Weights of 4x4 chroma and 8x8 luma, in the order in which they are sent; the others are the standard's own.
    m4: &'static [u8; 16],
    m8: &'static [u8; 64],
    cabac: bool,
    /// How far the quantiser of chroma is from that of luma.
    chroma: i32,
}
// The numbers are measured: what libx264 writes into the headers of `avcintra-class` 50 and 100 (its output, looked at; not its program). What they mean, and how
// they are written, is Rec. ITU-T H.264, 7.3.2.1 and 7.3.2.2.
const M4_50: [u8; 16] = [16, 22, 22, 28, 28, 28, 40, 40, 40, 40, 44, 44, 44, 48, 48, 60];
const M4_100: [u8; 16] = [16, 20, 20, 26, 26, 26, 32, 32, 32, 32, 38, 38, 38, 44, 44, 50];
const M4_720: [u8; 16] = [16, 21, 21, 27, 27, 27, 34, 34, 34, 34, 41, 41, 41, 46, 46, 54];
#[rustfmt::skip]
const M8_50: [u8; 64] = [
    16, 18, 18, 19, 19, 19, 21, 21, 21, 21, 24, 24, 24, 24, 24, 27, 27, 27, 27, 27, 27, 30, 30, 30, 30, 30, 30, 30, 33, 33, 33, 33,
    33, 33, 33, 33, 78, 78, 78, 78, 78, 78, 78, 81, 81, 81, 81, 81, 81, 84, 84, 84, 84, 84, 87, 87, 87, 87, 90, 90, 90, 93, 93, 96];
#[rustfmt::skip]
const M8_50_FIELDS: [u8; 64] = [
    16, 18, 18, 19, 19, 19, 21, 21, 21, 21, 24, 24, 24, 24, 27, 33, 30, 27, 27, 27, 24, 27, 27, 30, 30, 30, 33, 81, 87, 81, 78, 33,
    33, 30, 30, 30, 33, 33, 33, 78, 78, 84, 87, 90, 84, 81, 78, 78, 33, 78, 78, 81, 84, 90, 90, 84, 81, 81, 84, 87, 93, 93, 87, 96];
#[rustfmt::skip]
const M8_100: [u8; 64] = [
    16, 18, 18, 19, 19, 19, 20, 20, 20, 20, 22, 22, 22, 22, 22, 23, 23, 23, 23, 23, 23, 24, 24, 24, 24, 24, 24, 24, 26, 26, 26, 26,
    26, 26, 26, 26, 32, 32, 32, 32, 32, 32, 32, 36, 36, 36, 36, 36, 36, 42, 42, 42, 42, 42, 59, 59, 59, 59, 63, 63, 63, 68, 68, 72];
#[rustfmt::skip]
const M8_100_FIELDS: [u8; 64] = [
    16, 19, 18, 18, 19, 20, 23, 22, 20, 19, 20, 20, 23, 24, 24, 26, 26, 24, 23, 22, 22, 22, 23, 24, 26, 26, 32, 32, 42, 36, 32, 32,
    26, 24, 23, 22, 23, 24, 26, 32, 36, 36, 42, 63, 42, 36, 32, 26, 24, 26, 32, 36, 59, 63, 63, 59, 42, 36, 42, 59, 68, 68, 59, 72];
#[rustfmt::skip]
const M8_720: [u8; 64] = [
    16, 18, 18, 19, 19, 19, 21, 19, 19, 21, 22, 21, 21, 21, 22, 24, 22, 22, 22, 22, 24, 26, 24, 22, 22, 22, 24, 26, 32, 26, 24, 23,
    23, 24, 26, 32, 32, 26, 24, 24, 24, 26, 32, 32, 26, 25, 25, 26, 32, 34, 26, 26, 26, 34, 34, 34, 34, 34, 36, 36, 36, 38, 38, 42];
/// Class 50 and 100; class 200 has the weights of 100 and only another level.
const CLASSES: [Class; 6] = [
    Class { w: 1440, h: 1080, fields: false, sar: 14, profile: 110, level: 40, m4: &M4_50, m8: &M8_50, cabac: true, chroma: 4 },
    Class { w: 1440, h: 1080, fields: true, sar: 14, profile: 110, level: 40, m4: &M4_50, m8: &M8_50_FIELDS, cabac: true, chroma: 4 },
    Class { w: 960, h: 720, fields: false, sar: 14, profile: 110, level: 31, m4: &M4_50, m8: &M8_50, cabac: true, chroma: 4 },
    Class { w: 1920, h: 1080, fields: false, sar: 1, profile: 122, level: 41, m4: &M4_100, m8: &M8_100, cabac: false, chroma: 3 },
    Class { w: 1920, h: 1080, fields: true, sar: 1, profile: 122, level: 41, m4: &M4_100, m8: &M8_100_FIELDS, cabac: false, chroma: 3 },
    Class { w: 1280, h: 720, fields: false, sar: 1, profile: 122, level: 31, m4: &M4_720, m8: &M8_720, cabac: false, chroma: 4 },
];
/// Bits from the highest of a byte on.
#[derive(Default)]
struct Bits {
    v: Vec<u8>,
    n: usize,
}
impl Bits {
    fn u(&mut self, x: u32, bits: u32) {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.v.push(0)
            }
            *self.v.last_mut().unwrap() |= ((x >> i & 1) as u8) << (7 - self.n % 8);
            self.n += 1;
        }
    }
    /// ue(v) and se(v) of 9.1.
    fn ue(&mut self, x: u32) {
        let bits = (x + 1).ilog2();
        self.u(0, bits);
        self.u(x + 1, bits + 1)
    }
    fn se(&mut self, x: i32) {
        self.ue(if x > 0 { 2 * x as u32 - 1 } else { 2 * x.unsigned_abs() })
    }
    /// scaling_list (7.3.2.1.1.1): what a weight is more than the one before; a rest of one weight is one code.
    fn weights(&mut self, l: &[u8]) {
        let rest = l.iter().rposition(|x| x != &l[l.len() - 1]).map_or(0, |i| i + 1);
        let mut last = 8;
        for (i, x) in l.iter().enumerate() {
            if i == rest + 1 {
                // (next of 0: the last one goes on)
                let d = -last;
                return self.se(if d < -128 { d + 256 } else { d });
            }
            let d = *x as i32 - last;
            self.se(d);
            last = *x as i32;
        }
    }
    /// The unit: its header, the bits, the stop bit, and bytes that keep it from looking like a start (7.4.1.1).
    fn unit(mut self, header: u8) -> Vec<u8> {
        self.u(1, 1);
        let mut out = vec![header];
        for x in self.v {
            if x <= 3 && out.ends_with(&[0, 0]) {
                out.push(3)
            }
            out.push(x)
        }
        out
    }
}
impl Class {
    fn sps(&self, level: u8) -> Vec<u8> {
        let mut b = Bits::default();
        b.u(self.profile as u32, 8);
        b.u(0x10, 8); // constraint_set3: intra pictures alone
        b.u(level as u32, 8);
        b.ue(0);
        b.ue(if self.profile == 122 { 2 } else { 1 });
        (b.ue(2), b.ue(2), b.u(0, 1)); // 10 bits of both
        b.u(1, 1);
        // (Y, Cb, Cr of intra; of inter; 8x8 of intra and of inter)
        for i in 0..8 {
            b.u([1, 2, 6].contains(&i) as u32, 1);
            match i {
                1 | 2 => b.weights(self.m4),
                6 => b.weights(self.m8),
                _ => {}
            }
        }
        (b.ue(0), b.ue(0), b.ue(0)); // frame_num and order of 4 bits each, type 0
        (b.ue(0), b.u(0, 1)); // nothing is referred to
        let rows = self.h.div_ceil(16);
        b.ue(self.w / 16 - 1);
        b.ue(if self.fields { rows.div_ceil(2) } else { rows } - 1);
        b.u(!self.fields as u32, 1);
        if self.fields {
            b.u(1, 1)
        }
        b.u(1, 1);
        let over = rows * 16 - self.h;
        b.u((over > 0) as u32, 1);
        if over > 0 {
            // in lines of chroma, and of a field
            let unit = if self.profile == 122 { 1 } else { 2 } * if self.fields { 2 } else { 1 };
            (b.ue(0), b.ue(0), b.ue(0), b.ue(over / unit));
        }
        // what is shown: the shape of a sample, BT.709 in video levels; the rest is the container's
        (b.u(1, 1), b.u(1, 1), b.u(self.sar as u32, 8), b.u(0, 1));
        (b.u(1, 1), b.u(5, 3), b.u(0, 1), b.u(1, 1), b.u(0x010101, 24));
        b.u(0, 6);
        b.unit(0x67)
    }
    fn pps(&self) -> Vec<u8> {
        let mut b = Bits::default();
        (b.ue(0), b.ue(0), b.u(self.cabac as u32, 1), b.u(0, 1), b.ue(0));
        (b.ue(0), b.ue(0), b.u(0, 3), b.se(0), b.se(0), b.se(self.chroma));
        b.u(0b100, 3); // the filter is told in the slices
        (b.u(1, 1), b.u(0, 1), b.se(self.chroma)); // 8x8 transforms
        b.unit(0x68)
    }
}
/// The configuration of pictures that have slices and no sets: only where the container says a size that a class has, and every picture stands alone.
pub fn config(v: &VideoDesc, nals: &[&[u8]], size: u32) -> Vec<u8> {
    let kinds = || nals.iter().filter_map(|n| n.first()).map(|b| b & 31);
    // (an intra picture of these classes has some hundred thousand bytes)
    if !kinds().any(|k| matches!(k, 1 | 5)) || kinds().any(|k| matches!(k, 7 | 8)) || size < 50_000 {
        return vec![];
    }
    // a picture has as many bytes as its class and its rate say (232,448 and 472,064 of class 50 and 100 at 29.97): some files say 1920 of both
    let w = match v.coded_w {
        1920 if size < 350_000 => 1440,
        1280 if size < 160_000 => 960,
        w => w,
    };
    let Some(c) = CLASSES.iter().find(|c| (c.w, c.h) == (w, if v.coded_h == 1088 { 1080 } else { v.coded_h }) && c.fields == (v.interlaced && c.h == 1080)) else { return vec![] };
    // class 200 has twice the bytes of 100 (417,083 for a picture at 29.97) and a higher level
    let most = c.w >= 1280 && size as f64 / (c.w * c.h) as f64 > 0.4 && c.h == 1080;
    codec::make_avcc(&[&c.sps(if most { 50 } else { c.level })], &[&c.pps()])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sets_are_of_their_size() {
        for c in &CLASSES {
            let s = codec::avc_sps(&c.sps(c.level)).unwrap();
            assert_eq!((s.w, s.h, s.frame_mbs_only, s.bits, s.chroma_idc), (c.w, c.h, !c.fields, 10, if c.w == 1440 || c.w == 960 { 1 } else { 2 }));
        }
        // (bytes that look like a start are kept from it, and the time is the container's)
        assert!(CLASSES.iter().all(|c| !c.sps(c.level)[1..].windows(3).any(|w| w[..2] == [0, 0] && w[2] < 3)));
        assert!(CLASSES.iter().all(|c| codec::avc_sps(&c.sps(c.level)).is_some_and(|s| s.ticks.is_none() && (s.prim, s.trc, s.mtx) == (1, 1, 1))));
        let v = VideoDesc { coded_w: 1920, coded_h: 1080, ..Default::default() };
        let slice: &[u8] = &[0x65, 0x88, 0x80];
        assert!(config(&v, &[&[9, 16], slice], 560_000).len() > 60);
        // half the bytes: class 50, whatever the file says of its width
        assert_eq!(codec::avcc_nals(&config(&VideoDesc { interlaced: true, ..v.clone() }, &[slice], 232_448)).iter().find_map(|n| codec::avc_sps(n)).map(|s| (s.w, s.frame_mbs_only)), Some((1440, false)));
        // class 200 has another level, and is known by its size
        let level = |size: u32| config(&v, &[slice], size)[3];
        assert_eq!((level(400_000), level(560_000), level(1_100_000)), (41, 41, 50));
        // pictures that bring their sets, small ones, other sizes: nothing is assumed
        assert!(config(&v, &[&[0x67, 1], slice], 560_000).is_empty() && config(&v, &[slice], 9_000).is_empty());
        assert!(config(&VideoDesc { coded_w: 1440, coded_h: 720, ..Default::default() }, &[slice], 560_000).is_empty());
    }
}
