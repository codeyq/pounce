//! HEVC written by hand, so that a picture refers to exactly what a test wants it to: no encoder here refers to what others may leave out.
//!
//! 8 bits, 4:2:0, shown in the order of decoding. A picture is one block of 16 x 16 of its own after another (raw samples), or a copy of the picture it
//! refers to (its own number in its first block only), so that a picture that is made of the wrong one looks like the wrong one.
pub const W: usize = 192;
pub const H: usize = 128;
/// One picture: everything that it and those behind it may refer to, by the number of pictures back, and whether it refers to that itself. The first one
/// that it refers to is the one it copies; none: all of it is its own. A picture that names nothing starts afresh.
pub struct Picture {
    pub refs: Vec<(u32, bool)>,
    pub own: bool,
}
struct Bits(Vec<u8>, u32);
impl Bits {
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
    /// A one, and zeros up to the byte.
    fn end(&mut self) {
        self.u(1, 1);
        while self.1 % 8 != 0 {
            self.u(0, 1)
        }
    }
}
const LPS: [[u16; 4]; 64] = [
    [128, 176, 208, 240], [128, 167, 197, 227], [128, 158, 187, 216], [123, 150, 178, 205], [116, 142, 169, 195], [111, 135, 160, 185],
    [105, 128, 152, 175], [100, 122, 144, 166], [95, 116, 137, 158], [90, 110, 130, 150], [85, 104, 123, 142], [81, 99, 117, 135],
    [77, 94, 111, 128], [73, 89, 105, 122], [69, 85, 100, 116], [66, 80, 95, 110], [62, 76, 90, 104], [59, 72, 86, 99],
    [56, 69, 81, 94], [53, 65, 77, 89], [51, 62, 73, 85], [48, 59, 69, 80], [46, 56, 66, 76], [43, 53, 63, 72],
    [41, 50, 59, 69], [39, 48, 56, 65], [37, 45, 54, 62], [35, 43, 51, 59], [33, 41, 48, 56], [32, 39, 46, 53],
    [30, 37, 43, 50], [29, 35, 41, 48], [27, 33, 39, 45], [26, 31, 37, 43], [24, 30, 35, 41], [23, 28, 33, 39],
    [22, 27, 32, 37], [21, 26, 30, 35], [20, 24, 29, 33], [19, 23, 27, 31], [18, 22, 26, 30], [17, 21, 25, 28],
    [16, 20, 23, 27], [15, 19, 22, 25], [14, 18, 21, 24], [14, 17, 20, 23], [13, 16, 19, 22], [12, 15, 18, 21],
    [12, 14, 17, 20], [11, 14, 16, 19], [11, 13, 15, 18], [10, 12, 15, 17], [10, 12, 14, 16], [9, 11, 13, 15],
    [9, 11, 12, 14], [8, 10, 12, 14], [8, 9, 11, 13], [7, 9, 11, 12], [7, 9, 10, 12], [7, 8, 10, 11],
    [6, 8, 9, 11], [6, 7, 9, 10], [6, 7, 8, 9], [2, 2, 2, 2],
];
const DOWN: [u8; 64] = [
    0, 0, 1, 2, 2, 4, 4, 5, 6, 7, 8, 9, 9, 11, 11, 12, 13, 13, 15, 15, 16, 16, 18, 18, 19, 19, 21, 21, 22, 22, 23, 24, 24, 25, 26, 26, 27, 27, 28, 29, 29, 30, 30, 30,
    31, 32, 32, 33, 33, 33, 34, 34, 35, 35, 35, 36, 36, 36, 37, 37, 37, 38, 38, 63,
];
/// A context of the arithmetic coder: its state and the likelier value.
#[derive(Copy, Clone)]
struct Context(u8, bool);
fn context(init: i32, qp: i32) -> Context {
    let (m, n) = ((init >> 4) * 5 - 45, ((init & 15) << 3) - 16);
    let s = (((m * qp) >> 4) + n).clamp(1, 126);
    if s <= 63 { Context((63 - s) as u8, false) } else { Context((s - 64) as u8, true) }
}
/// The arithmetic coder, with raw samples in between.
struct Coder {
    out: Bits,
    low: u32,
    range: u32,
    first: bool,
    open: u32,
}
impl Coder {
    fn new(out: Bits) -> Coder {
        Coder { out, low: 0, range: 510, first: true, open: 0 }
    }
    fn put(&mut self, b: u32) {
        if !std::mem::replace(&mut self.first, false) {
            self.out.u(b, 1)
        }
        for _ in 0..std::mem::take(&mut self.open) {
            self.out.u(1 - b, 1)
        }
    }
    fn renorm(&mut self) {
        while self.range < 256 {
            if self.low < 256 {
                self.put(0)
            } else if self.low >= 512 {
                self.low -= 512;
                self.put(1)
            } else {
                self.low -= 256;
                self.open += 1
            }
            self.range <<= 1;
            self.low <<= 1;
        }
    }
    fn bin(&mut self, c: &mut Context, v: bool) {
        let lps = LPS[c.0 as usize][(self.range >> 6 & 3) as usize] as u32;
        self.range -= lps;
        if v != c.1 {
            self.low += self.range;
            self.range = lps;
            if c.0 == 0 {
                c.1 = !c.1
            }
            c.0 = DOWN[c.0 as usize];
        } else if c.0 < 62 {
            c.0 += 1
        }
        self.renorm()
    }
    fn terminate(&mut self, v: bool) {
        self.range -= 2;
        if !v {
            return self.renorm();
        }
        self.low += self.range;
        self.range = 2;
        self.renorm();
        self.put(self.low >> 9 & 1);
        self.out.u(self.low >> 7 & 3 | 1, 2);
    }
    /// Raw samples after `terminate(true)`, whose last bit is the one before the zeros up to the byte.
    fn raw(&mut self, v: &[u8]) {
        while self.out.1 % 8 != 0 {
            self.out.u(0, 1)
        }
        self.out.0.extend_from_slice(v);
        self.out.1 += 8 * v.len() as u32;
        (self.low, self.range, self.first, self.open) = (0, 510, true, 0)
    }
}
fn nal(ty: u8, body: Bits) -> Vec<u8> {
    let mut v = vec![0, 0, 0, 1, ty << 1, 1];
    let mut zeros = 0;
    for b in body.0 {
        if zeros >= 2 && b <= 3 {
            v.push(3);
            zeros = 0
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        v.push(b)
    }
    v
}
fn profile(b: &mut Bits) {
    // Main, level 4
    b.u(1, 8);
    b.u(0x6000_0000, 32);
    b.u(0x9000_0000, 32);
    b.u(0, 16);
    b.u(120, 8)
}
fn parameter_sets() -> Vec<u8> {
    let mut v = Bits(vec![], 0);
    v.u(0, 4);
    v.u(3, 2);
    v.u(0, 6);
    v.u(0, 3);
    v.u(1, 1);
    v.u(0xffff, 16);
    profile(&mut v);
    v.u(1, 1);
    for x in [5, 0, 0] {
        v.ue(x)
    }
    v.u(0, 6);
    v.ue(0);
    v.u(0, 2);
    v.end();
    let mut s = Bits(vec![], 0);
    s.u(0, 4);
    s.u(0, 3);
    s.u(1, 1);
    profile(&mut s);
    for x in [0, 1, W as u32, H as u32] {
        s.ue(x)
    }
    s.u(0, 1);
    for x in [0, 0, 4] {
        s.ue(x)
    }
    s.u(1, 1);
    // pictures that are kept: 6; blocks of 16, transforms of 4 to 16
    for x in [5, 0, 0, 1, 0, 0, 2, 0, 0] {
        s.ue(x)
    }
    s.u(0, 3);
    // raw samples in blocks of 16
    s.u(1, 1);
    s.u(0x77, 8);
    s.ue(1);
    s.ue(0);
    s.u(1, 1);
    s.ue(0);
    s.u(0, 5);
    s.end();
    let mut p = Bits(vec![], 0);
    p.ue(0);
    p.ue(0);
    p.u(0, 7);
    p.ue(0);
    p.ue(0);
    p.ue(0);
    p.u(0, 3);
    p.ue(0);
    p.ue(0);
    p.u(0, 6);
    p.u(0, 1);
    // no filter between blocks
    p.u(1, 1);
    p.u(0, 1);
    p.u(1, 1);
    p.u(0, 2);
    p.ue(0);
    p.u(0, 2);
    p.end();
    [nal(32, v), nal(33, s), nal(34, p)].concat()
}
/// The stream, as a file of NAL units with start codes. Every picture is a grey of its own (`own`), or a copy.
pub fn stream(pictures: &[Picture]) -> Vec<u8> {
    let sets = parameter_sets();
    let mut out = vec![];
    let mut since = 0u32;
    for (i, p) in pictures.iter().enumerate() {
        let fresh = p.refs.is_empty();
        since = if fresh { 0 } else { since + 1 };
        if fresh {
            out.extend_from_slice(&sets)
        }
        let copies = !p.own && p.refs.iter().any(|r| r.1);
        let mut b = Bits(vec![], 0);
        b.u(1, 1);
        if fresh {
            b.u(0, 1)
        }
        b.ue(0);
        let predicted = p.refs.iter().any(|r| r.1);
        b.ue(if predicted { 1 } else { 2 });
        if !fresh {
            b.u(since & 255, 8);
            b.u(0, 1);
            b.ue(p.refs.len() as u32);
            b.ue(0);
            let mut d = 0;
            for (back, used) in &p.refs {
                b.ue(back - d - 1);
                b.u(*used as u32, 1);
                d = *back
            }
        }
        if predicted {
            // one picture is referred to; one candidate of motion (none)
            b.u(0, 1);
            b.ue(4);
        }
        b.ue(0);
        b.end();
        let (mut skip, mut mode, mut part) = ([197, 185, 201].map(|v| context(v, 26)), context(149, 26), context(if predicted { 154 } else { 184 }, 26));
        let mut c = Coder::new(b);
        let (w, h) = (W / 16, H / 16);
        let grey = |y: u8| [&[y; 256][..], &[128; 128][..]].concat();
        for k in 0..w * h {
            let own = k == 0 || !copies;
            if predicted {
                // whether those on the left and above are copies
                let of = |k: usize| k != 0 && copies;
                let n = (k % w > 0 && of(k - 1)) as usize + (k >= w && of(k - w)) as usize;
                c.bin(&mut skip[n], !own);
            }
            if own {
                if predicted {
                    c.bin(&mut mode, true)
                }
                c.bin(&mut part, true);
                c.terminate(true);
                c.raw(&grey(if k == 0 { 20 + (i % 200) as u8 } else { 30 + (i * 37 % 190) as u8 }));
            }
            c.terminate(k + 1 == w * h);
        }
        // (the last bit of the coder is the one before the zeros)
        let mut b = c.out;
        while b.1 % 8 != 0 {
            b.u(0, 1)
        }
        out.extend(nal(if fresh { 19 } else { 1 }, b))
    }
    out
}
