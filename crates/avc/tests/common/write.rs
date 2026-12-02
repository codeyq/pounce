//! Streams that no encoder of this Mac writes: pictures of which the two fields are coded apart.
#![allow(dead_code)]

#[derive(Default)]
pub struct Bits(Vec<bool>);
impl Bits {
    pub fn u(&mut self, n: u32, v: u32) -> &mut Self {
        (0..n).rev().for_each(|i| self.0.push(v >> i & 1 == 1));
        self
    }
    pub fn ue(&mut self, v: u32) -> &mut Self {
        let n = 32 - (v + 1).leading_zeros();
        self.u(n - 1, 0).u(n, v + 1)
    }
    pub fn se(&mut self, v: i32) -> &mut Self {
        self.ue(if v > 0 { 2 * v - 1 } else { -2 * v } as u32)
    }
    pub fn align(&mut self, with: bool) {
        while self.0.len() % 8 != 0 {
            self.0.push(with);
        }
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// With the bit that closes a unit.
    pub fn close(mut self) -> Vec<u8> {
        self.0.push(true);
        self.align(false);
        self.0.chunks(8).map(|c| c.iter().fold(0, |v, b| v << 1 | u8::from(*b))).collect()
    }
}
/// A unit with its start code and its escapes.
pub fn unit(head: u8, raw: &[u8]) -> Vec<u8> {
    let mut o = vec![0, 0, 0, 1, head];
    let mut zeros = 0;
    for &b in raw {
        if zeros >= 2 && b <= 3 {
            o.push(3);
            zeros = 0;
        }
        o.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    o
}
/// What a stream is like.
#[derive(Copy, Clone, Debug)]
pub struct Kind {
    pub w: usize,
    pub h: usize,
    pub bits: u32,
    pub chroma: usize,
    pub cabac: bool,
    /// Fields coded apart; else frames whose pairs of macroblocks choose.
    pub apart: bool,
    /// Which field comes first.
    pub top_first: bool,
}
impl Kind {
    pub fn pix(&self) -> &'static str {
        match (self.chroma, self.bits) {
            (420, 8) => "yuv420p",
            (422, 8) => "yuv422p",
            (420, _) => "yuv420p10le",
            _ => "yuv422p10le",
        }
    }
    fn sps(&self) -> Vec<u8> {
        let mut s = Bits::default();
        s.u(8, if self.chroma == 422 { 122 } else { 110 }).u(8, 0x10).u(8, 40).ue(0);
        s.ue(if self.chroma == 420 { 1 } else { 2 }).ue(self.bits - 8).ue(self.bits - 8).u(2, 0);
        // numbers of 4 bits, order of type 0 with 4 bits, one reference
        s.ue(0).ue(0).ue(0).ue(1).u(1, 0);
        let pairs = self.h.div_ceil(32);
        s.ue(self.w as u32 / 16 - 1).ue(pairs as u32 - 1).u(1, 0).u(1, u32::from(!self.apart)).u(1, 1);
        let crop = pairs * 32 - self.h;
        s.u(1, u32::from(crop > 0));
        if crop > 0 {
            s.ue(0).ue(0).ue(0).ue((crop / if self.chroma == 420 { 4 } else { 2 }) as u32);
        }
        s.u(1, 0);
        s.close()
    }
    fn pps(&self) -> Vec<u8> {
        let mut s = Bits::default();
        s.ue(0).ue(0).u(1, u32::from(self.cabac)).u(1, 0).ue(0).ue(0).ue(0).u(3, 0).se(0).se(0).se(0).u(3, 0b100);
        s.close()
    }
    /// A picture whose samples are written as they are; `f` gives those of the frame by plane and place.
    pub fn picture(&self, n: u32, pairs: impl Fn(usize) -> bool, f: impl Fn(usize, usize, usize) -> u32) -> Vec<u8> {
        let mut o = [unit(9, &[0x10]), unit(0x67, &self.sps()), unit(0x68, &self.pps())].concat();
        if self.apart {
            for second in [false, true] {
                let low = second == self.top_first;
                o.extend(self.coded(n, Some((second, low)), &pairs, &f));
            }
        } else {
            o.extend(self.coded(n, None, &pairs, &f));
        }
        o
    }
    fn coded(&self, n: u32, field: Option<(bool, bool)>, pairs: &dyn Fn(usize) -> bool, f: &dyn Fn(usize, usize, usize) -> u32) -> Vec<u8> {
        // the second field of an IDR picture is none itself
        let idr = field.is_none_or(|x| !x.0);
        let mut s = Bits::default();
        s.ue(0).ue(7).ue(0).u(4, 0);
        let low = field.is_some_and(|x| x.1);
        s.u(1, u32::from(field.is_some()));
        if field.is_some() {
            s.u(1, u32::from(low));
        }
        if idr {
            s.ue(n % 2);
        }
        s.u(4, u32::from(low));
        if idr { s.u(2, 0) } else { s.u(1, 0) };
        s.se(0).ue(1);
        let (mw, frame) = (self.w / 16, self.h.div_ceil(32) * 2);
        let rows = if field.is_some() { frame / 2 } else { frame };
        let ch = if self.chroma == 420 { 8 } else { 16 };
        let mut cabac = self.cabac.then(|| {
            s.align(true);
            Encoder::new()
        });
        for a in 0..mw * rows {
            let (mx, my, of_field) = match field {
                Some(_) => (a % mw, a / mw, false),
                None => (a / 2 % mw, a / 2 / mw * 2 + a % 2, pairs(a / 2)),
            };
            let line = |y: usize, mh: usize| match field {
                Some((_, low)) => (my * mh + y) * 2 + usize::from(low),
                None if of_field => my / 2 * 2 * mh + y * 2 + a % 2,
                None => my * mh + y,
            };
            if field.is_none() && a % 2 == 0 {
                let near = |p: Option<usize>| p.is_some_and(pairs) as usize;
                let (px, pa) = (a / 2 % mw, a / 2);
                match &mut cabac {
                    None => {
                        s.u(1, u32::from(of_field));
                    }
                    Some(c) => c.bin(&mut s, 70 + near((px > 0).then(|| pa - 1)) + near(pa.checked_sub(mw)), of_field),
                }
            }
            match &mut cabac {
                None => {
                    s.ue(25);
                    s.align(false);
                }
                Some(c) => {
                    // (all are of this kind, so that both neighbours count, where there are any)
                    let left = mx > 0;
                    let above = match field {
                        Some(_) => my > 0,
                        None => my >= 2 || (my == 1 && !of_field),
                    };
                    c.bin(&mut s, 3 + usize::from(left) + usize::from(above), true);
                    c.end(&mut s, true);
                    s.align(false);
                }
            }
            for y in 0..16 {
                for x in 0..16 {
                    s.u(self.bits, f(0, mx * 16 + x, line(y, 16)));
                }
            }
            for p in 1..3 {
                for y in 0..ch {
                    for x in 0..8 {
                        s.u(self.bits, f(p, mx * 8 + x, line(y, ch)));
                    }
                }
            }
            if let Some(c) = &mut cabac {
                *c = Encoder { state: c.state, ..Encoder::new() };
                if field.is_some() || a % 2 == 1 {
                    c.end(&mut s, a + 1 == mw * rows);
                }
            }
        }
        // (an arithmetic code ends with the bit that closes the unit)
        if self.cabac {
            s.0.pop();
        }
        unit(if idr { 0x65 } else { 0x61 }, &s.close())
    }
}
/// The arithmetic encoder (9.3.4.1 to 9.3.4.5), of the few contexts that these pictures need.
struct Encoder {
    low: u32,
    range: u32,
    open: u32,
    first: bool,
    /// (state, more probable symbol) from context 0 on, as they begin at qp 26: those of mb_type (table 9-12) and mb_field_decoding_flag (table 9-18).
    state: [(u8, bool); 73],
}
impl Encoder {
    fn new() -> Self {
        let mut state = [(0, false); 73];
        let begins = [(3, 20, -15), (4, 2, 54), (5, 3, 74), (70, 0, 11), (71, 1, 55), (72, 0, 69)];
        for (c, m, n) in begins {
            let pre: i32 = (((m * 26) >> 4) + n as i32).clamp(1, 126);
            state[c] = if pre <= 63 { (63 - pre as u8, false) } else { (pre as u8 - 64, true) };
        }
        Encoder { low: 0, range: 510, open: 0, first: true, state }
    }
    fn put(&mut self, s: &mut Bits, b: bool) {
        if !std::mem::take(&mut self.first) {
            s.u(1, u32::from(b));
        }
        for _ in 0..std::mem::take(&mut self.open) {
            s.u(1, u32::from(!b));
        }
    }
    fn renorm(&mut self, s: &mut Bits) {
        while self.range < 256 {
            if self.low < 256 {
                self.put(s, false);
            } else if self.low >= 512 {
                self.low -= 512;
                self.put(s, true);
            } else {
                self.low -= 256;
                self.open += 1;
            }
            self.range <<= 1;
            self.low <<= 1;
        }
    }
    fn bin(&mut self, s: &mut Bits, ctx: usize, b: bool) {
        let (p, mps) = self.state[ctx];
        let lps = super::tables::LPS[p as usize][(self.range >> 6 & 3) as usize] as u32;
        self.range -= lps;
        if b == mps {
            self.state[ctx].0 = (p + 1).min(62);
        } else {
            self.low += self.range;
            self.range = lps;
            self.state[ctx] = if p == 0 { (0, !mps) } else { (super::tables::AFTER_LPS[p as usize], mps) };
        }
        self.renorm(s);
    }
    fn end(&mut self, s: &mut Bits, b: bool) {
        self.range -= 2;
        if b {
            self.low += self.range;
            self.range = 2;
            self.renorm(s);
            let l = self.low;
            self.put(s, l >> 9 & 1 == 1);
            s.u(2, l >> 7 & 3 | 1);
        } else {
            self.renorm(s);
        }
    }
}
