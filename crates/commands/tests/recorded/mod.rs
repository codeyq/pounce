//! Movies as cameras write them, made here: uncompressed pictures (2vuy), a track of timed metadata, boxes of one's own.
#![allow(dead_code)]
use std::path::Path;

pub fn boxed(t: &[u8; 4], d: &[u8]) -> Vec<u8> {
    [&(d.len() as u32 + 8).to_be_bytes()[..], t, d].concat()
}
pub fn full(t: &[u8; 4], d: &[&[u8]]) -> Vec<u8> {
    boxed(t, &[&[0u8; 4][..], &d.concat()].concat())
}
/// A track of metadata: sample entry, samples (duration in ticks, bytes).
pub struct Meta {
    pub entry: [u8; 4],
    pub handler: [u8; 4],
    pub scale: u32,
    pub samples: Vec<(u32, Vec<u8>)>,
}
/// Recorded depth: what its samples are called (`dish`: disparity, more is nearer; `deph`), frames of brightness.
pub struct Depth {
    pub entry: [u8; 4],
    pub size: (usize, usize),
    pub frames: Vec<Vec<u8>>,
}
pub struct Movie {
    pub size: (usize, usize),
    /// Ticks a second, ticks a frame.
    pub rate: (u32, u32),
    /// Clockwise degrees in the matrix of the track.
    pub turned: u16,
    /// Frames that last longer than one: (index, frames).
    pub held: Vec<(usize, u32)>,
    pub meta: Option<Meta>,
    /// How near everything is, recorded beside the pictures.
    pub depth: Option<Depth>,
    /// Further boxes of the sample entry of the picture.
    pub entry: Vec<u8>,
    /// Further boxes of the track of the picture.
    pub track: Vec<u8>,
    /// Further boxes of the movie.
    pub more: Vec<u8>,
    /// Bytes behind everything.
    pub tail: Vec<u8>,
}
impl Default for Movie {
    fn default() -> Movie {
        Movie { size: (640, 360), rate: (25, 1), turned: 0, held: vec![], meta: None, depth: None, entry: vec![], track: vec![], more: vec![], tail: vec![] }
    }
}
fn stsz(n: &[u32]) -> Vec<u8> {
    full(b"stsz", &[&0u32.to_be_bytes(), &(n.len() as u32).to_be_bytes(), &n.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>()])
}
fn stts(d: &[u32]) -> Vec<u8> {
    full(b"stts", &[&(d.len() as u32).to_be_bytes(), &d.iter().flat_map(|x| [1u32.to_be_bytes(), x.to_be_bytes()].concat()).collect::<Vec<u8>>()])
}
fn track(id: u32, handler: &[u8; 4], head: Vec<u8>, entry: Vec<u8>, scale: u32, durs: &[u32], sizes: &[u32], at: u32, matrix: [i32; 9], size: (usize, usize), movie_scale: u32, more: &[u8]) -> Vec<u8> {
    let d: u32 = durs.iter().sum();
    let whole = (d as u64 * movie_scale as u64 / scale as u64) as u32;
    let m: Vec<u8> = matrix.iter().flat_map(|v| v.to_be_bytes()).collect();
    let tkhd = boxed(b"tkhd", &[&[0, 0, 0, 3][..], &[0; 8], &id.to_be_bytes(), &[0; 4], &whole.to_be_bytes(), &[0; 8], &[0; 8], &m, &((size.0 as u32) << 16).to_be_bytes(), &((size.1 as u32) << 16).to_be_bytes()].concat());
    let mdhd = full(b"mdhd", &[&[0; 8], &scale.to_be_bytes(), &d.to_be_bytes(), &[0x55, 0xc4, 0, 0]]);
    let hdlr = full(b"hdlr", &[b"mhlr", handler, &[0; 12], b"\0"]);
    let dinf = boxed(b"dinf", &full(b"dref", &[&1u32.to_be_bytes(), &boxed(b"url ", &[0, 0, 0, 1])]));
    let stsd = full(b"stsd", &[&1u32.to_be_bytes(), &entry]);
    let stsc = full(b"stsc", &[&1u32.to_be_bytes(), &1u32.to_be_bytes(), &(sizes.len() as u32).to_be_bytes(), &1u32.to_be_bytes()]);
    let stco = full(b"stco", &[&1u32.to_be_bytes(), &at.to_be_bytes()]);
    let stbl = boxed(b"stbl", &[stsd, stts(durs), stsc, stsz(sizes), stco].concat());
    let minf = boxed(b"minf", &[head, dinf, stbl].concat());
    let mdia = boxed(b"mdia", &[mdhd, hdlr, minf].concat());
    boxed(b"trak", &[&tkhd[..], more, &mdia].concat())
}
/// The beginning of a sample entry of pictures.
fn e_of((w, h): (usize, usize)) -> Vec<u8> {
    let mut e = vec![0u8; 6];
    e.extend(1u16.to_be_bytes());
    e.extend([0u8; 16]);
    e.extend((w as u16).to_be_bytes());
    e.extend((h as u16).to_be_bytes());
    e.extend([0, 0x48, 0, 0, 0, 0x48, 0, 0, 0, 0, 0, 0, 0, 1]);
    e.extend([0u8; 32]);
    e.extend([0, 24, 0xff, 0xff]);
    e
}
/// H.264 whose samples stand in the stream as they are (ITU-T H.264, 7.3: parameter sets and slices; mb_type I_PCM of table 7-11).
mod pcm {
    #[derive(Default)]
    struct Bits(Vec<u8>, u32);
    impl Bits {
        fn put(&mut self, v: u32, n: u32) {
            for k in (0..n).rev() {
                if self.1 % 8 == 0 {
                    self.0.push(0)
                }
                *self.0.last_mut().unwrap() |= ((v >> k & 1) as u8) << (7 - self.1 % 8);
                self.1 += 1
            }
        }
        fn ue(&mut self, v: u32) {
            let n = 32 - (v + 1).leading_zeros();
            self.put(0, n - 1);
            self.put(v + 1, n)
        }
        fn align(&mut self) {
            while self.1 % 8 != 0 {
                self.put(0, 1)
            }
        }
        /// With the byte that begins the unit, and three in place of what could be a start code.
        fn unit(mut self, head: u8) -> Vec<u8> {
            self.put(1, 1);
            self.align();
            let (mut o, mut zeros) = (vec![head], 0);
            for b in self.0 {
                if zeros == 2 && b <= 3 {
                    o.push(3);
                    zeros = 0
                }
                zeros = if b == 0 { zeros + 1 } else { 0 };
                o.push(b)
            }
            o
        }
    }
    fn sets((w, h): (usize, usize)) -> (Vec<u8>, Vec<u8>) {
        let mut s = Bits::default();
        [66, 0xc0, 30].iter().for_each(|b| s.put(*b, 8));
        [0, 0, 2, 0].iter().for_each(|v| s.ue(*v));
        s.put(0, 1);
        s.ue((w / 16) as u32 - 1);
        s.ue((h / 16) as u32 - 1);
        s.put(0b1100, 4);
        let mut p = Bits::default();
        p.ue(0);
        p.ue(0);
        p.put(0, 2);
        [0, 0, 0].iter().for_each(|v| p.ue(*v));
        p.put(0, 3);
        [0, 0, 0].iter().for_each(|v| p.ue(*v));
        p.put(0b100, 3);
        (s.unit(0x67), p.unit(0x68))
    }
    pub fn config(size: (usize, usize)) -> Vec<u8> {
        let (s, p) = sets(size);
        [&[1, 66, 0xc0, 30, 0xff, 0xe1][..], &(s.len() as u16).to_be_bytes(), &s, &[1], &(p.len() as u16).to_be_bytes(), &p].concat()
    }
    /// A picture of brightness (16..235), with its length before it.
    pub fn slice((w, h): (usize, usize), n: usize, y: &[u8]) -> Vec<u8> {
        assert!(w % 16 == 0 && h % 16 == 0 && y.len() == w * h);
        let mut b = Bits::default();
        [0, 7, 0].iter().for_each(|v| b.ue(*v));
        b.put(0, 4);
        b.ue((n % 2) as u32);
        b.put(0, 2);
        b.ue(0);
        b.ue(1);
        for my in 0..h / 16 {
            for mx in 0..w / 16 {
                b.ue(25);
                b.align();
                for j in 0..16 {
                    for i in 0..16 {
                        b.put(y[(my * 16 + j) * w + mx * 16 + i] as u32, 8)
                    }
                }
                (0..128).for_each(|_| b.put(128, 8));
            }
        }
        let u = b.unit(0x65);
        [&(u.len() as u32).to_be_bytes()[..], &u].concat()
    }
}
impl Movie {
    /// Writes frames of 2vuy (Cb Y Cr Y, two bytes a pixel).
    pub fn write(&self, path: &Path, frames: &[Vec<u8>]) {
        let (w, h) = self.size;
        let mut mdat = vec![];
        let ftyp = boxed(b"ftyp", b"qt  \0\0\0\0qt  ");
        let base = ftyp.len() + 8;
        let vat = base as u32;
        frames.iter().for_each(|f| mdat.extend_from_slice(f));
        let mat = (base + mdat.len()) as u32;
        if let Some(m) = &self.meta {
            m.samples.iter().for_each(|s| mdat.extend_from_slice(&s.1))
        }
        let dat = (base + mdat.len()) as u32;
        let depth: Vec<Vec<u8>> = self.depth.iter().flat_map(|d| d.frames.iter().enumerate().map(|(n, f)| pcm::slice(d.size, n, f))).collect();
        depth.iter().for_each(|f| mdat.extend_from_slice(f));
        let colr = boxed(b"colr", &[b"nclc", &[0, 1, 0, 1, 0, 1][..]].concat());
        let mut e = e_of((w, h));
        e.extend(&colr);
        e.extend(&self.entry);
        let entry = boxed(b"2vuy", &e);
        let o = 0x10000;
        let (ww, hh) = ((w as i32) << 16, (h as i32) << 16);
        let matrix = match self.turned {
            90 => [0, o, 0, -o, 0, 0, hh, 0, 0x40000000],
            180 => [-o, 0, 0, 0, -o, 0, ww, hh, 0x40000000],
            270 => [0, -o, 0, o, 0, 0, 0, ww, 0x40000000],
            _ => [o, 0, 0, 0, o, 0, 0, 0, 0x40000000],
        };
        let durs: Vec<u32> = (0..frames.len()).map(|i| self.rate.1 * self.held.iter().find(|x| x.0 == i).map_or(1, |x| x.1)).collect();
        let sizes: Vec<u32> = frames.iter().map(|f| f.len() as u32).collect();
        let vmhd = boxed(b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut traks = track(1, b"vide", vmhd, entry, self.rate.0, &durs, &sizes, vat, matrix, self.size, self.rate.0, &self.track);
        if let Some(m) = &self.meta {
            let entry = boxed(&m.entry, &[0, 0, 0, 0, 0, 0, 0, 1]);
            let durs: Vec<u32> = m.samples.iter().map(|s| s.0).collect();
            let sizes: Vec<u32> = m.samples.iter().map(|s| s.1.len() as u32).collect();
            let id = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000];
            traks.extend(track(2, &m.handler, boxed(b"nmhd", &[0; 4]), entry, m.scale, &durs, &sizes, mat, id, (0, 0), self.rate.0, &[]));
        }
        if let Some(x) = &self.depth {
            let mut e = e_of(x.size);
            e.extend(boxed(b"avcC", &pcm::config(x.size)));
            let sizes: Vec<u32> = depth.iter().map(|f| f.len() as u32).collect();
            let durs = vec![self.rate.1; depth.len()];
            traks.extend(track(3, b"auxv", boxed(b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]), boxed(&x.entry, &e), self.rate.0, &durs, &sizes, dat, matrix, x.size, self.rate.0, &[]));
        }
        let d: u32 = durs.iter().sum();
        let mvhd = full(b"mvhd", &[&[0; 8], &self.rate.0.to_be_bytes(), &d.to_be_bytes(), &0x10000u32.to_be_bytes(), &0x0100u16.to_be_bytes(), &[0; 10], &[0x10000i32, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000].iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>(), &[0; 24], &3u32.to_be_bytes()]);
        let moov = boxed(b"moov", &[&mvhd[..], &traks, &self.more].concat());
        std::fs::write(path, [&ftyp[..], &boxed(b"mdat", &mdat), &moov, &self.tail].concat()).unwrap();
    }
}
/// A frame of 2vuy from code values 0..1 of R'G'B' that are grey.
pub fn grey((w, h): (usize, usize), y: impl Fn(usize, usize) -> f32 + Sync) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(|i| [128u8, (16.0 + 219.0 * y(i, j).clamp(0.0, 1.0)).round() as u8]).collect::<Vec<u8>>()).collect()
}
/// The same in colour: BT.709, two pixels share their colour.
pub fn coloured((w, h): (usize, usize), px: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
    let mut o = Vec::with_capacity(w * h * 2);
    for j in 0..h {
        for i in (0..w).step_by(2) {
            let yuv = |c: [f32; 3]| {
                let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                [y, (c[2] - y) / 1.8556, (c[0] - y) / 1.5748]
            };
            let (a, b) = (yuv(px(i, j)), yuv(px((i + 1).min(w - 1), j)));
            let luma = |y: f32| (16.0 + 219.0 * y).round().clamp(0.0, 255.0) as u8;
            let chroma = |k: usize| (128.0 + 224.0 * (a[k] + b[k]) * 0.5).round().clamp(0.0, 255.0) as u8;
            o.extend([chroma(1), luma(a[0]), chroma(2), luma(b[0])])
        }
    }
    o
}
