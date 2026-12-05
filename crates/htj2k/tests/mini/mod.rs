//! What the tests need of JPEG 2000 around one HT code-block: a reader and a writer of the smallest codestreams (one tile, one
//! component, no decomposition, one precinct, one layer: one packet), PGM files, and the OpenJPH programs run with a time limit.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The directory the tests may write in (made if missing).
pub fn scratch() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/htj2k");
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A file name of its own in the scratch directory.
pub fn temp(tag: &str, ext: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    scratch().join(format!("{tag}-{}-{}.{ext}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

pub const COMPRESS: &str = "/opt/homebrew/bin/ojph_compress";
pub const EXPAND: &str = "/opt/homebrew/bin/ojph_expand";

pub fn have_openjph() -> bool {
    let ok = Path::new(COMPRESS).exists() && Path::new(EXPAND).exists();
    if !ok {
        eprintln!("OpenJPH (ojph_compress, ojph_expand) not at /opt/homebrew/bin: the comparisons with it are not run");
    }
    ok
}

/// Runs a program, at most 60 s; true when it ended with 0.
pub fn run(prog: &str, args: &[&str]) -> bool {
    let mut child = Command::new(prog)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{prog}: {e}"));
    let t = Instant::now();
    loop {
        if let Some(st) = child.try_wait().unwrap() {
            if !st.success() {
                let mut s = String::new();
                use std::io::Read;
                child.stderr.take().unwrap().read_to_string(&mut s).ok();
                eprintln!("{prog} {args:?}: {st}: {s}");
            }
            return st.success();
        }
        if t.elapsed() > Duration::from_secs(60) {
            child.kill().ok();
            child.wait().ok();
            panic!("{prog} took more than 60 s");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A grey picture: samples unsigned, `bits` deep.
pub struct Pgm {
    pub w: usize,
    pub h: usize,
    pub bits: u8,
    pub px: Vec<u32>,
}

impl Pgm {
    pub fn write(&self, path: &Path) {
        let max = (1u32 << self.bits) - 1;
        let mut d = format!("P5\n{} {}\n{}\n", self.w, self.h, max).into_bytes();
        for &v in &self.px {
            if max > 255 {
                d.extend_from_slice(&(v as u16).to_be_bytes());
            } else {
                d.push(v as u8);
            }
        }
        std::fs::write(path, d).unwrap();
    }

    pub fn read(path: &Path) -> Pgm {
        let d = std::fs::read(path).unwrap();
        let mut fields = vec![];
        let mut i = 0;
        while fields.len() < 4 {
            while d[i].is_ascii_whitespace() {
                i += 1;
            }
            let s = i;
            while !d[i].is_ascii_whitespace() {
                i += 1;
            }
            fields.push(String::from_utf8(d[s..i].to_vec()).unwrap());
        }
        i += 1;
        assert_eq!(fields[0], "P5");
        let (w, h, max): (usize, usize, u32) = (fields[1].parse().unwrap(), fields[2].parse().unwrap(), fields[3].parse().unwrap());
        let px = if max > 255 {
            d[i..i + 2 * w * h].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as u32).collect()
        } else {
            d[i..i + w * h].iter().map(|&b| b as u32).collect()
        };
        Pgm { w, h, bits: 32 - max.leading_zeros() as u8, px }
    }
}

/// Bits of a packet header (T.800 B.10.1): from each byte's MSB; after 0xFF only 7.
struct HdrReader<'a> {
    d: &'a [u8],
    pos: usize,
    cur: u8,
    left: u8,
    last_ff: bool,
}
impl HdrReader<'_> {
    fn bit(&mut self) -> u32 {
        if self.left == 0 {
            self.cur = self.d[self.pos];
            self.pos += 1;
            self.left = if self.last_ff { 7 } else { 8 };
            self.last_ff = self.cur == 0xFF;
        }
        self.left -= 1;
        ((self.cur >> self.left) & 1) as u32
    }
    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| (v << 1) | self.bit())
    }
    /// Bytes of the header, with the byte after a final 0xFF.
    fn end(&self) -> usize {
        self.pos + self.last_ff as usize
    }
}

struct HdrWriter {
    out: Vec<u8>,
    cur: u32,
    n: u32,
}
impl HdrWriter {
    fn bit(&mut self, b: u32) {
        let max = if self.out.last() == Some(&0xFF) { 7 } else { 8 };
        self.cur = (self.cur << 1) | b;
        self.n += 1;
        if self.n == max {
            self.out.push(self.cur as u8);
            self.cur = 0;
            self.n = 0;
        }
    }
    fn bits(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.bit((v >> i) & 1);
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            let max = if self.out.last() == Some(&0xFF) { 7 } else { 8 };
            self.out.push((self.cur << (max - self.n)) as u8);
        }
        if self.out.last() == Some(&0xFF) {
            self.out.push(0);
        }
        self.out
    }
}

/// Tag tree (T.800 B.10.2).
struct TagTree {
    levels: Vec<(usize, usize)>,
    value: Vec<Vec<u32>>,
    low: Vec<Vec<u32>>,
    known: Vec<Vec<bool>>,
}
impl TagTree {
    fn new(w: usize, h: usize) -> Self {
        let mut levels = vec![(w, h)];
        while levels.last().unwrap() != &(1, 1) {
            let (a, b) = *levels.last().unwrap();
            levels.push((a.div_ceil(2), b.div_ceil(2)));
        }
        let value = levels.iter().map(|&(a, b)| vec![u32::MAX; a * b]).collect();
        let low = levels.iter().map(|&(a, b)| vec![0; a * b]).collect();
        let known = levels.iter().map(|&(a, b)| vec![false; a * b]).collect();
        TagTree { levels, value, low, known }
    }
    /// Sets the leaves (encoder) and the minima above them.
    fn set(&mut self, leaves: &[u32]) {
        self.value[0] = leaves.to_vec();
        for l in 1..self.levels.len() {
            let (pw, _) = self.levels[l - 1];
            let (w, h) = self.levels[l];
            for y in 0..h {
                for x in 0..w {
                    let mut m = u32::MAX;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (cx, cy) = (2 * x + dx, 2 * y + dy);
                        if cx < pw && cy < self.levels[l - 1].1 {
                            m = m.min(self.value[l - 1][cy * pw + cx]);
                        }
                    }
                    self.value[l][y * w + x] = m;
                }
            }
        }
    }
    fn path(&self, x: usize, y: usize) -> Vec<(usize, usize)> {
        (0..self.levels.len()).rev().map(|l| (l, (y >> l) * self.levels[l].0 + (x >> l))).collect()
    }
    fn encode(&mut self, wr: &mut HdrWriter, x: usize, y: usize, threshold: u32) {
        let mut low = 0;
        for (l, i) in self.path(x, y) {
            low = low.max(self.low[l][i]);
            while low < threshold {
                if low >= self.value[l][i] {
                    if !self.known[l][i] {
                        wr.bit(1);
                        self.known[l][i] = true;
                    }
                    break;
                }
                wr.bit(0);
                low += 1;
            }
            self.low[l][i] = low;
        }
    }
    /// Decodes the leaf at (x, y) up to `threshold`; its value if it is below.
    fn decode(&mut self, rd: &mut HdrReader, x: usize, y: usize, threshold: u32) -> Option<u32> {
        let mut low = 0;
        let mut last = u32::MAX;
        for (l, i) in self.path(x, y) {
            low = low.max(self.low[l][i]);
            while low < threshold && low < self.value[l][i] {
                if rd.bit() == 1 {
                    self.value[l][i] = low;
                } else {
                    low += 1;
                }
            }
            self.low[l][i] = low;
            last = self.value[l][i];
        }
        (last < threshold).then_some(last)
    }
}

/// One code-block of the packet.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub x0: usize,
    pub y0: usize,
    pub w: usize,
    pub h: usize,
    pub passes: u8,
    pub zero: u8,
    pub data: Vec<u8>,
    pub cleanup: usize,
}

/// A codestream as the tests see it.
pub struct Stream {
    pub w: usize,
    pub h: usize,
    pub bits: u8,
    pub cbw: usize,
    pub cbh: usize,
    pub style: u8,
    pub reversible: bool,
    pub guard: u8,
    pub eps: u8,
    pub mant: u16,
    /// From SOC up to the first SOT.
    pub main: Vec<u8>,
    pub blocks: Vec<Block>,
}

impl Stream {
    /// Mb of the one sub-band (T.800 E.1.1).
    pub fn mb(&self) -> u8 {
        self.guard + self.eps - 1
    }
    pub fn causal(&self) -> bool {
        self.style & 8 != 0
    }
}

fn be16(d: &[u8], i: usize) -> usize {
    u16::from_be_bytes([d[i], d[i + 1]]) as usize
}
fn be32(d: &[u8], i: usize) -> usize {
    u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]) as usize
}

/// Code-blocks of the band, raster order: (x0, y0, w, h).
fn grid(w: usize, h: usize, cbw: usize, cbh: usize) -> (usize, usize, Vec<(usize, usize, usize, usize)>) {
    let (nx, ny) = (w.div_ceil(cbw), h.div_ceil(cbh));
    let mut v = vec![];
    for by in 0..ny {
        for bx in 0..nx {
            let (x0, y0) = (bx * cbw, by * cbh);
            v.push((x0, y0, cbw.min(w - x0), cbh.min(h - y0)));
        }
    }
    (nx, ny, v)
}

pub fn parse(d: &[u8]) -> Stream {
    assert_eq!(&d[..2], &[0xFF, 0x4F], "SOC");
    let mut s =
        Stream { w: 0, h: 0, bits: 0, cbw: 0, cbh: 0, style: 0, reversible: true, guard: 0, eps: 0, mant: 0, main: vec![], blocks: vec![] };
    let mut i = 2;
    loop {
        let m = be16(d, i);
        if m == 0xFF90 {
            break;
        }
        let l = be16(d, i + 2);
        let seg = &d[i + 4..i + 2 + l];
        match m {
            0xFF51 => {
                s.w = be32(seg, 2);
                s.h = be32(seg, 6);
                assert_eq!((be32(seg, 10), be32(seg, 14)), (0, 0), "image offset");
                assert_eq!((be32(seg, 18), be32(seg, 22)), (s.w, s.h), "one tile");
                assert_eq!(be16(seg, 34), 1, "one component");
                s.bits = (seg[36] & 0x7F) + 1;
            }
            0xFF52 => {
                assert_eq!(seg[0] & 7, 0, "no precincts, SOP or EPH");
                assert_eq!(be16(seg, 2), 1, "one layer");
                assert_eq!(seg[5], 0, "no decomposition");
                s.cbw = 1 << (seg[6] + 2);
                s.cbh = 1 << (seg[7] + 2);
                s.style = seg[8];
                assert_eq!(s.style & 0xC0, 0x40, "HT code-blocks only");
                s.reversible = seg[9] == 1;
            }
            0xFF5C => {
                s.guard = seg[0] >> 5;
                match seg[0] & 0x1F {
                    0 => s.eps = seg[1] >> 3,
                    2 => {
                        let v = be16(seg, 1) as u16;
                        s.eps = (v >> 11) as u8;
                        s.mant = v & 0x7FF;
                    }
                    q => panic!("quantization style {q}"),
                }
            }
            _ => {}
        }
        i += 2 + l;
    }
    s.main = d[..i].to_vec();
    // one tile-part
    let psot = be32(d, i + 6);
    assert_eq!(be16(d, i + 12), 0xFF93, "SOD");
    let body = &d[i + 14..i + psot];
    assert_eq!(be16(d, i + psot), 0xFFD9, "one tile-part, then EOC");
    s.blocks = read_packet(body, s.w, s.h, s.cbw, s.cbh);
    s
}

fn read_packet(body: &[u8], w: usize, h: usize, cbw: usize, cbh: usize) -> Vec<Block> {
    let (nx, ny, cells) = grid(w, h, cbw, cbh);
    let mut blocks: Vec<Block> = cells.iter().map(|&(x0, y0, w, h)| Block { x0, y0, w, h, ..Default::default() }).collect();
    let mut rd = HdrReader { d: body, pos: 0, cur: 0, left: 0, last_ff: false };
    if rd.bit() == 0 {
        return blocks;
    }
    let mut inc = TagTree::new(nx, ny);
    let mut zero = TagTree::new(nx, ny);
    let mut lens = vec![];
    for (n, b) in blocks.iter_mut().enumerate() {
        let (bx, by) = (n % nx, n / nx);
        if inc.decode(&mut rd, bx, by, 1).is_none() {
            lens.push((0, 0));
            continue;
        }
        b.zero = zero.decode(&mut rd, bx, by, u32::MAX).unwrap() as u8;
        let passes = if rd.bit() == 0 {
            1
        } else if rd.bit() == 0 {
            2
        } else {
            match rd.bits(2) {
                3 => match rd.bits(5) {
                    31 => 37 + rd.bits(7),
                    x => 6 + x,
                },
                x => 3 + x,
            }
        };
        b.passes = passes as u8;
        let mut lblock = 3;
        while rd.bit() == 1 {
            lblock += 1;
        }
        let ph = 3 * ((passes - 1) / 3);
        let z = passes - ph;
        let l1 = rd.bits(lblock + (32 - (ph + 1).leading_zeros() - 1)) as usize;
        let l2 = if z > 1 { rd.bits(lblock + (z > 2) as u32) as usize } else { 0 };
        lens.push((l1, l2));
    }
    let mut pos = rd.end();
    for (b, &(l1, l2)) in blocks.iter_mut().zip(&lens) {
        b.data = body[pos..pos + l1 + l2].to_vec();
        b.cleanup = l1;
        pos += l1 + l2;
    }
    assert_eq!(pos, body.len(), "packet body");
    blocks
}

fn write_packet(blocks: &[Block], nx: usize, ny: usize) -> Vec<u8> {
    let mut wr = HdrWriter { out: vec![], cur: 0, n: 0 };
    if blocks.iter().all(|b| b.passes == 0) {
        wr.bit(0);
        return wr.finish();
    }
    wr.bit(1);
    let mut inc = TagTree::new(nx, ny);
    inc.set(&blocks.iter().map(|b| (b.passes == 0) as u32).collect::<Vec<_>>());
    let mut zero = TagTree::new(nx, ny);
    zero.set(&blocks.iter().map(|b| if b.passes == 0 { 255 } else { b.zero as u32 }).collect::<Vec<_>>());
    for (n, b) in blocks.iter().enumerate() {
        let (bx, by) = (n % nx, n / nx);
        inc.encode(&mut wr, bx, by, 1);
        if b.passes == 0 {
            continue;
        }
        zero.encode(&mut wr, bx, by, u32::MAX);
        let p = b.passes as u32;
        match p {
            1 => wr.bit(0),
            2 => wr.bits(2, 2),
            3..=5 => wr.bits(0b1100 | (p - 3), 4),
            6..=36 => wr.bits((0b1111 << 5) | (p - 6), 9),
            _ => wr.bits((0b1_1111_1111 << 7) | (p - 37), 16),
        }
        let ph = 3 * ((p - 1) / 3);
        let z = p - ph;
        let l1 = b.cleanup as u32;
        let l2 = (b.data.len() - b.cleanup) as u32;
        let extra1 = 32 - (ph + 1).leading_zeros() - 1;
        let extra2 = (z > 2) as u32;
        let need = |len: u32, extra: u32| (32 - len.leading_zeros()).saturating_sub(extra + 3);
        let mut inc_l = need(l1, extra1);
        if z > 1 {
            inc_l = inc_l.max(need(l2, extra2));
        }
        for _ in 0..inc_l {
            wr.bit(1);
        }
        wr.bit(0);
        let lblock = 3 + inc_l;
        wr.bits(l1, lblock + extra1);
        if z > 1 {
            wr.bits(l2, lblock + extra2);
        }
    }
    let mut out = wr.finish();
    for b in blocks {
        out.extend_from_slice(&b.data);
    }
    out
}

/// A main header of our own: SIZ, CAP, COD (HT, no decomposition, one layer), QCD with guard bits and exponent (and mantissa when
/// not reversible).
pub fn main_header(
    w: usize,
    h: usize,
    bits: u8,
    cbw: usize,
    cbh: usize,
    causal: bool,
    reversible: bool,
    guard: u8,
    eps: u8,
    mant: u16,
) -> Vec<u8> {
    let mut d = vec![0xFF, 0x4F];
    let mut siz = vec![0x40, 0x00];
    for v in [w, h, 0, 0, w, h, 0, 0] {
        siz.extend_from_slice(&(v as u32).to_be_bytes());
    }
    siz.extend_from_slice(&[0, 1, bits - 1, 1, 1]);
    let mut seg = |m: u16, body: &[u8]| {
        d.extend_from_slice(&m.to_be_bytes());
        d.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        d.extend_from_slice(body);
    };
    seg(0xFF51, &siz);
    seg(0xFF50, &[0, 2, 0, 0, 0, 0]);
    let xcb = cbw.trailing_zeros() as u8 - 2;
    let ycb = cbh.trailing_zeros() as u8 - 2;
    seg(0xFF52, &[0, 2, 0, 1, 0, 0, xcb, ycb, 0x40 | if causal { 8 } else { 0 }, reversible as u8]);
    if reversible {
        seg(0xFF5C, &[guard << 5, eps << 3]);
    } else {
        let v = ((eps as u16) << 11) | mant;
        seg(0xFF5C, &[(guard << 5) | 2, (v >> 8) as u8, v as u8]);
    }
    d
}

/// The codestream of a main header and the code-blocks of the picture's one band.
pub fn write(main: &[u8], w: usize, h: usize, cbw: usize, cbh: usize, blocks: &[Block]) -> Vec<u8> {
    let (nx, ny, _) = grid(w, h, cbw, cbh);
    let packet = write_packet(blocks, nx, ny);
    let mut d = main.to_vec();
    d.extend_from_slice(&[0xFF, 0x90, 0, 10, 0, 0]);
    d.extend_from_slice(&((12 + 2 + packet.len()) as u32).to_be_bytes());
    d.extend_from_slice(&[0, 1, 0xFF, 0x93]);
    d.extend_from_slice(&packet);
    d.extend_from_slice(&[0xFF, 0xD9]);
    d
}

/// The cells of the code-block grid, raster order.
pub fn cells(w: usize, h: usize, cbw: usize, cbh: usize) -> Vec<(usize, usize, usize, usize)> {
    grid(w, h, cbw, cbh).2
}

/// What a cleanup pass of bit-plane p + 1 and refinement passes of bit-plane p give of the block `v` (w × h), by T.814 7.4 and 7.5
/// read plainly: sample by sample in the stripe scan, eight neighbours each (not the row below a stripe when `causal`). Significant
/// above p: as it is down to p (`magref`) or p + 1. Otherwise bit-plane p if a neighbour is significant or became so earlier in
/// the scan, else 0.
pub fn expect_refined(v: &[i32], w: usize, h: usize, p: u8, causal: bool, magref: bool) -> Vec<i32> {
    let cut = |x: i32, p: u8| ((x.unsigned_abs() >> p << p) as i32) * x.signum();
    let sig: Vec<bool> = v.iter().map(|&x| x.unsigned_abs() >> (p + 1) != 0).collect();
    let mut new = vec![false; w * h];
    let mut out: Vec<i32> = v.iter().zip(&sig).map(|(&x, &s)| if s { cut(x, if magref { p } else { p + 1 }) } else { 0 }).collect();
    for y0 in (0..h).step_by(4) {
        for x in 0..w {
            for y in y0..(y0 + 4).min(h) {
                if sig[y * w + x] {
                    continue;
                }
                let mut any = false;
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if (dx, dy) == (0, 0) || nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                            continue;
                        }
                        if causal && ny as usize >= y0 + 4 {
                            continue;
                        }
                        let j = ny as usize * w + nx as usize;
                        // a refinement value counts only if the neighbour came earlier in the scan; later ones are still false
                        any |= sig[j] || new[j];
                    }
                }
                if any && v[y * w + x].unsigned_abs() >> p & 1 != 0 {
                    new[y * w + x] = true;
                    out[y * w + x] = cut(v[y * w + x], p);
                }
            }
        }
    }
    out
}
