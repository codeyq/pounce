//! Macroblocks: what is read (CAVLC 9.2, CABAC 9.3), and the picture that comes of it.
use crate::bits::{Bits, Cabac};
use crate::codes::{Vlc, books};
use crate::head::{Head, Pps, Scale, Type};
use crate::inter::Mv;
use crate::recon::{self, Around, LIMIT};
use crate::refs::{Now, Ref};
use crate::tables::*;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Not decoded.
    #[default]
    None,
    Four,
    Eight,
    Sixteen,
    Pcm,
    /// Predicted from other pictures.
    Inter,
}
#[derive(Copy, Clone, Debug, Default)]
pub struct Mb {
    pub kind: Kind,
    /// Of the picture, from 1 on.
    pub slice: u32,
    /// Lines of one field, in a frame that mixes both.
    pub field: bool,
    pub t8: bool,
    /// It says nothing.
    skip: bool,
    /// Quarters that are told by others, and a whole that is.
    direct: u8,
    whole: bool,
    pub qp: i8,
    /// Luma in the low four bits, chroma above.
    cbp: u8,
    /// Coefficients of DC are there: luma, Cb, Cr.
    dc: u8,
    chroma_mode: u8,
    /// Numbers of coefficients by block, four or two in a line.
    pub nz: [u8; 16],
    nzc: [[u8; 8]; 2],
    modes: [u8; 16],
    /// How far vectors were from what was expected.
    mvd: [[[u8; 2]; 16]; 2],
}
/// What moves in a macroblock, by list: vectors of blocks, entries and pictures of quarters.
#[derive(Copy, Clone, Debug, Default)]
pub struct Motion {
    pub mv: [[Mv; 16]; 2],
    pub refs: [[i8; 4]; 2],
    pub keys: [[i32; 4]; 2],
    pub intra: bool,
    pub field: bool,
}
/// The shape of a coded picture: a frame, or one field.
#[derive(Copy, Clone, Debug)]
pub struct Shape {
    /// Macroblocks in a line, lines of macroblocks.
    pub w: usize,
    pub h: usize,
    /// Pairs of macroblocks choose between lines of the frame and of the fields.
    pub mixed: bool,
    pub field: bool,
    /// Lines of chroma in a macroblock: 8 or 16.
    pub ch: usize,
    pub bits: u32,
}
/// Lines of macroblocks that nothing else writes to.
pub struct Band<'a> {
    pub y: &'a mut [u16],
    pub c: [&'a mut [u16]; 2],
    pub mbs: &'a mut [Mb],
    /// Empty where every picture stands alone.
    pub motion: &'a mut [Motion],
    /// The first macroblock of the band in the picture.
    pub first: usize,
}
/// What cannot be: the slice ends here.
pub struct Wrong;
type Res<T> = Result<T, Wrong>;

enum Read<'a> {
    Vlc(Bits<'a>),
    Cabac(Box<Cabac<'a>>),
}
pub const NONE: u32 = u32::MAX;
/// Who lies around a macroblock, as far as it may be asked.
#[derive(Default)]
struct Near {
    /// Macroblock and line of blocks on the left, by line of blocks.
    left: [(u32, u8); 4],
    left_c: [(u32, u8); 4],
    above: u32,
    around: Around,
    /// Lines of luma, and fours of lines of colour, that have something on the left to be predicted from.
    rows: [bool; 16],
    groups: [bool; 4],
}
pub struct Decoder<'a, 'b> {
    pub shape: Shape,
    pub pps: &'a Pps,
    pub scale: &'a Scale,
    pub head: &'a Head,
    pub lists: &'a [Vec<Option<Ref>>; 2],
    pub now: &'a Now,
    pub slice: u32,
    pub band: &'a mut Band<'b>,
    pub cur: Mb,
    pub motion: Motion,
    near: Near,
    pub mx: usize,
    /// In the band.
    pub my: usize,
    qp: i32,
    delta: i32,
    coef: [i32; 256],
    coef_c: [[i32; 128]; 2],
    dc: [i32; 16],
    dc_c: [[i32; 8]; 2],
    i16: u8,
}
/// Places of the blocks of luma in the order of the stream (6.4.3, figure 6-10).
const ORDER: [(usize, usize); 16] =
    [(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (3, 0), (2, 1), (3, 1), (0, 2), (1, 2), (0, 3), (1, 3), (2, 2), (3, 2), (2, 3), (3, 3)];
/// Where the contexts of a kind of block (ctxBlockCat 0 to 4, table 9-42) begin, behind ctxIdxOffset (table 9-40): of coded_block_flag, of
/// significant_coeff_flag and last_significant_coeff_flag, of coeff_abs_level_minus1.
const THERE: [usize; 5] = [0, 4, 8, 12, 16];
const CAT: [usize; 5] = [0, 15, 29, 44, 47];
const SIZE: [usize; 5] = [0, 10, 20, 30, 39];

/// The row of a table whose code comes next.
fn vlc(b: &mut Bits, v: &Vlc) -> Res<usize> {
    let (row, n) = v.find(b.peek16());
    b.pos += n as usize;
    if n == 0 { Err(Wrong) } else { Ok(row as usize) }
}
/// Which column of table 9-5 says how many coefficients there are: by nC, or of the DC of chroma (0: 4:2:0, 1: 4:2:2).
enum Book {
    Near(u32),
    Dc(usize),
}
/// level_prefix is 11 + bitDepth at most (9.2.2.1, note), bitDepth 14.
const PREFIX: u32 = 11 + 14;
/// A block of at most `max` coefficients (9.2); `sink` gets their numbers and values. Gives how many there are.
fn block_vlc(b: &mut Bits, book: Book, max: usize, mut sink: impl FnMut(usize, i32)) -> Res<u8> {
    let books = books();
    // 9.2.1
    let column = match book {
        Book::Near(0 | 1) => 0,
        Book::Near(2 | 3) => 1,
        Book::Near(4..=7) => 2,
        Book::Near(_) => 3,
        Book::Dc(i) => 4 + i,
    };
    let (ones, total, _) = COEFF_TOKEN[vlc(b, &books.tokens[column])?];
    let (ones, total) = (ones as usize, total as usize);
    if total == 0 {
        return Ok(0);
    }
    if total > max {
        return Err(Wrong);
    }
    // 9.2.2
    let mut levels = [0i32; 16];
    let mut suffix_length = u32::from(total > 10 && ones < 3);
    for (i, l) in levels[..total].iter_mut().enumerate() {
        if i < ones {
            *l = 1 - 2 * b.u(1) as i32;
            continue;
        }
        let prefix = b.zeros();
        if prefix > PREFIX {
            return Err(Wrong);
        }
        let size = if prefix == 14 && suffix_length == 0 {
            4
        } else if prefix >= 15 {
            prefix - 3
        } else {
            suffix_length
        };
        let mut code = (prefix.min(15) << suffix_length) as i32 + b.u(size) as i32;
        if prefix >= 15 && suffix_length == 0 {
            code += 15;
        }
        if prefix >= 16 {
            code += (1 << (prefix - 3)) - 4096;
        }
        if i == ones && ones < 3 {
            code += 2;
        }
        *l = if code % 2 == 0 { (code + 2) >> 1 } else { (-code - 1) >> 1 };
        if suffix_length == 0 {
            suffix_length = 1;
        }
        if l.abs() > 3 << (suffix_length - 1) && suffix_length < 6 {
            suffix_length += 1;
        }
    }
    // 9.2.3
    let mut zeros_left = 0;
    if total < max {
        let v = match book {
            Book::Dc(i) => &books.zeros_dc[i][total - 1],
            _ => &books.zeros[total - 1],
        };
        zeros_left = vlc(b, v)?;
    }
    if total + zeros_left > max {
        return Err(Wrong);
    }
    // 9.2.4, from the last coefficient to the first
    let mut at = total + zeros_left;
    for (i, l) in levels[..total].iter().enumerate() {
        at -= 1;
        sink(at, *l);
        if zeros_left > 0 && i + 1 < total {
            let run = vlc(b, &books.runs[zeros_left.min(7) - 1])?;
            if run > zeros_left {
                return Err(Wrong);
            }
            zeros_left -= run;
            at -= run;
        }
    }
    Ok(total as u8)
}
/// A unary code of at most `most` (9.3.2.1, 9.3.2.2); `ctx` gives the context of a bin by its number.
#[inline(always)]
fn unary(c: &mut Cabac, most: u32, ctx: impl Fn(u32) -> usize) -> u32 {
    (0..most).find(|n| !c.bin(ctx(*n))).unwrap_or(most)
}
/// UEGk (9.3.2.3) without its sign: unary up to `most`, then the suffix of (9-6).
#[inline(always)]
fn ueg(c: &mut Cabac, k: u32, most: u32, ctx: impl Fn(u32) -> usize) -> Res<i32> {
    let v = unary(c, most, ctx);
    if v < most {
        return Ok(v as i32);
    }
    let (mut v, mut k) = (v as i32, k);
    while c.bypass() {
        v += 1 << k;
        k += 1;
        // (more than any vector or level needs)
        if k > 20 {
            return Err(Wrong);
        }
    }
    for bit in (0..k).rev() {
        v += i32::from(c.bypass()) << bit;
    }
    Ok(v)
}
/// The signed value of a mapped one (table 9-3).
fn signed(k: u32) -> i32 {
    let half = k.div_ceil(2) as i32;
    if k % 2 == 1 { half } else { -half }
}
/// The bins of a macroblock's kind in I slices (table 9-36), whose ctxIdxOffset is `offset`: 3 in I slices, where `first` is what the neighbours say; 17 in
/// P and 32 in B slices, behind a prefix (tables 9-39 and 9-41). The second bin is the one that may end the slice.
fn intra_kind(c: &mut Cabac, offset: usize, first: usize) -> u32 {
    books().i.read(|n, before| {
        let b3 = before >> 3 & 1 == 1;
        let inc = match (offset, n) {
            (_, 0) => first,
            (_, 1) => return c.ends(),
            (3, 2) => 3,
            (3, 3) => 4,
            (3, 4) => 6 - usize::from(b3),
            (3, 5) => 7 - usize::from(b3),
            (3, _) => 7,
            (_, 2) => 1,
            (_, 3) => 2,
            (_, 4) => 3 - usize::from(b3),
            _ => 3,
        };
        c.bin(offset + inc)
    })
}
/// The same as a block of CAVLC of one of CABAC that is there (7.3.5.3.3, 9.3.3.1.3; `cat` 5: of 8x8).
fn block_cabac(c: &mut Cabac, cat: usize, max: usize, field: bool, sink: &mut impl FnMut(usize, i32)) -> Res<u8> {
    let mut at = [0u8; 64];
    let mut n = 0;
    let f = usize::from(field);
    let eight = cat == 5;
    // ctxIdxOffset (table 9-34) of frame and of field coded blocks
    let (sig, last) = if eight { ([402, 436][f], [417, 451][f]) } else { ([105, 277][f] + CAT[cat], [166, 338][f] + CAT[cat]) };
    let mut k = 0;
    while k < max - 1 {
        let (s, l) = match cat {
            5 => (SIG8[k][f] as usize, SIG8[k][2] as usize),
            // (9-22)
            3 => {
                let i = (k / (max / 4)).min(2);
                (i, i)
            }
            _ => (k, k),
        };
        if c.bin(sig + s) {
            at[n] = k as u8;
            n += 1;
            if c.bin(last + l) {
                break;
            }
        }
        k += 1;
    }
    if k == max - 1 {
        at[n] = k as u8;
        n += 1;
    }
    let base = if eight { 426 } else { 227 + SIZE[cat] };
    // numDecodAbsLevelEq1, numDecodAbsLevelGt1
    let (mut ones, mut more) = (0usize, 0usize);
    for &p in at[..n].iter().rev() {
        // (9-23), (9-24)
        let first = if more > 0 { 0 } else { (1 + ones).min(4) };
        let others = 5 + more.min(4 - usize::from(cat == 3));
        let v = 1 + ueg(c, 0, 14, |bin| base + if bin == 0 { first } else { others })?;
        if v == 1 {
            ones += 1;
        } else {
            more += 1;
        }
        sink(p as usize, if c.bypass() { -v } else { v });
    }
    Ok(n as u8)
}
/// Level times scale: blocks of 4 with shift 4 (8-336, 8-337), those of 8 with shift 6 (8-356, 8-357).
#[inline(always)]
fn scaled(level: i32, ls: i32, qp: i32, shift: i32) -> i32 {
    let (v, s) = (level as i64 * ls as i64, qp / 6);
    let v = if s >= shift { v << (s - shift) } else { (v + (1 << (shift - 1 - s))) >> (shift - s) };
    v.clamp(-LIMIT as i64, LIMIT as i64) as i32
}
impl<'a, 'b> Decoder<'a, 'b> {
    #[expect(clippy::too_many_arguments)]
    pub fn new(shape: Shape, pps: &'a Pps, scale: &'a Scale, head: &'a Head, lists: &'a [Vec<Option<Ref>>; 2], now: &'a Now, slice: u32, band: &'a mut Band<'b>) -> Self {
        Decoder {
            shape,
            pps,
            scale,
            head,
            lists,
            now,
            slice,
            band,
            cur: Mb::default(),
            motion: Motion::none(),
            near: Near::default(),
            mx: 0,
            my: 0,
            qp: head.qp,
            delta: 0,
            coef: [0; 256],
            coef_c: [[0; 128]; 2],
            dc: [0; 16],
            dc_c: [[0; 8]; 2],
            i16: 0,
        }
    }
    /// Decodes the slice as far as it goes; true: to its end, and nothing is left over (7.3.4).
    pub fn run(&mut self, raw: &[u8]) -> bool {
        let mut r = if self.pps.cabac {
            Read::Cabac(Box::new(Cabac::new(raw, self.head.at.div_ceil(8), self.head.qp, self.head.cabac_init)))
        } else {
            let mut b = Bits::closed(raw);
            b.pos = self.head.at;
            Read::Vlc(b)
        };
        let (mixed, inter) = (self.shape.mixed, self.head.kind != Type::I);
        let first = self.head.first * if mixed { 2 } else { 1 };
        let Some(mut addr) = first.checked_sub(self.band.first) else { return false };
        let w = self.shape.w;
        // what the pair is; how many macroblocks of mb_skip_run are to come; the upper one of the pair is skipped and waits for the lower one
        let (mut field, mut run, mut waits): (bool, Option<u32>, bool) = (false, None, false);
        loop {
            if addr >= self.band.mbs.len() {
                // (what some encoders fill a picture of fixed size with is not zeros: the slice ends where it says so behind its last macroblock)
                return matches!(&r, Read::Vlc(b) if run.is_none_or(|n| n == 0) && b.stops());
            }
            (self.mx, self.my) = if mixed { (addr / 2 % w, addr / 2 / w * 2 + addr % 2) } else { (addr % w, addr / w) };
            let idx = self.my * w + self.mx;
            if self.band.mbs[idx].kind != Kind::None {
                return false;
            }
            let (upper, lower) = (mixed && addr % 2 == 0, mixed && addr % 2 == 1);
            if upper {
                // until it is told
                field = self.like_its_neighbours();
            }
            let mut skip = false;
            if inter {
                if waits {
                    // (what the lower one is asks for the upper one)
                    self.band.mbs[idx - w] = Mb { kind: Kind::Inter, skip: true, slice: self.slice, field, ..Mb::default() };
                }
                self.begin(idx, field);
                skip = match &mut r {
                    Read::Vlc(b) => {
                        let n = match run {
                            Some(n) => n,
                            None => b.ue(),
                        };
                        run = n.checked_sub(1);
                        n > 0
                    }
                    Read::Cabac(c) => self.is_skipped(c),
                };
            }
            if !skip && (upper || waits) {
                field = self.pair_is_field(&mut r);
            }
            if upper && skip {
                // of which kind the pair is the lower one tells, if it is there (7.4.4)
                if matches!(&r, Read::Vlc(b) if run == Some(0) && !b.more()) {
                    return false;
                }
                (waits, addr) = (true, addr + 1);
                continue;
            }
            if lower && std::mem::take(&mut waits) {
                self.my -= 1;
                self.begin(idx - w, field);
                if self.skipped_one().is_err() {
                    self.band.mbs[idx - w].kind = Kind::None;
                    return false;
                }
                self.keep(idx - w);
                self.my += 1;
            }
            self.begin(idx, field);
            if upper {
                // the lower one is of the same kind, and asked for it
                self.band.mbs[idx + w].field = field;
            }
            let done = if skip { self.skipped_one() } else { self.macroblock(&mut r) };
            if done.is_err() || self.over(&r) {
                return false;
            }
            self.keep(idx);
            addr += 1;
            let more = match &mut r {
                // (after the last of a run, and after one that is not skipped)
                Read::Vlc(b) => run.is_some_and(|n| n > 0) || b.more(),
                Read::Cabac(c) => upper || !c.ends(),
            };
            if !more {
                return !upper;
            }
        }
    }
    /// The macroblock is decoded: what those after it may ask.
    fn keep(&mut self, idx: usize) {
        self.band.mbs[idx] = self.cur;
        if let Some(m) = self.band.motion.get_mut(idx) {
            *m = Motion { intra: self.cur.kind != Kind::Inter, field: self.cur.field, ..self.motion };
        }
    }
    fn begin(&mut self, idx: usize, field: bool) {
        self.cur = Mb { slice: self.slice, field, modes: [2; 16], ..Mb::default() };
        self.motion = Motion::none();
        self.band.mbs[idx].field = field;
        self.look_around();
    }
    /// What a pair of macroblocks is of which neither says it (7.4.4).
    fn like_its_neighbours(&self) -> bool {
        let (left, above) = self.pairs_around();
        left.or(above).unwrap_or(false)
    }
    /// Whether the pairs on the left and above, as far as they are of this slice, are of fields (6.4.10).
    fn pairs_around(&self) -> (Option<bool>, Option<bool>) {
        let w = self.shape.w;
        let idx = (self.my & !1) * w + self.mx;
        let of = |there: bool, back: usize| (there && self.mine(idx - back)).then(|| self.band.mbs[idx - back].field);
        (of(self.mx > 0, 1), of(self.my >= 2, 2 * w))
    }
    /// mb_skip_flag (9.3.3.1.1.1).
    fn is_skipped(&self, c: &mut Cabac) -> bool {
        let not = |m: Option<&Mb>| m.is_some_and(|m| !m.skip) as usize;
        let offset = if self.head.kind == Type::P { 11 } else { 24 };
        c.bin(offset + not(self.nb(self.near.left[0].0)) + not(self.nb(self.near.above)))
    }
    /// P_Skip, B_Skip.
    fn skipped_one(&mut self) -> Res<()> {
        self.cur.kind = Kind::Inter;
        self.cur.skip = true;
        self.cur.qp = self.qp as i8;
        self.delta = 0;
        if self.head.kind == Type::P {
            self.skipped();
        } else {
            self.direct(15);
            (self.cur.direct, self.cur.whole) = (15, true);
        }
        self.name_pictures();
        self.predict()
    }
    fn over(&self, r: &Read) -> bool {
        match r {
            Read::Vlc(b) => b.over(),
            Read::Cabac(c) => c.over(),
        }
    }
    pub fn mine(&self, idx: usize) -> bool {
        self.band.mbs.get(idx).is_some_and(|m| m.slice == self.slice && m.kind != Kind::None)
    }
    /// mb_field_decoding_flag (9.3.3.1.1.2).
    fn pair_is_field(&self, r: &mut Read) -> bool {
        match r {
            Read::Vlc(b) => b.bit(),
            Read::Cabac(c) => {
                let (left, above) = self.pairs_around();
                c.bin(70 + usize::from(left == Some(true)) + usize::from(above == Some(true)))
            }
        }
    }
    /// Who lies on the left of line `y` of `h`, and where in it (6.4.12, table 6-4).
    pub fn left_of(&self, y: usize, h: usize) -> (u32, usize) {
        let w = self.shape.w;
        let idx = self.my * w + self.mx;
        if self.mx == 0 {
            return (NONE, 0);
        }
        let (at, line) = if !self.shape.mixed {
            (idx - 1, y)
        } else {
            let low = self.my & 1;
            let pair = idx - 1 - low * w;
            match (self.cur.field, self.band.mbs[pair].field) {
                (false, true) => (pair + (y & 1) * w, (y + low * h) >> 1),
                (true, false) if y < h / 2 => (pair, 2 * y + low),
                (true, false) => (pair + w, 2 * y + low - h),
                _ => (pair + low * w, y),
            }
        };
        if self.mine(at) { (at as u32, line) } else { (NONE, 0) }
    }
    fn look_around(&mut self) {
        let (w, mx, my) = (self.shape.w, self.mx, self.my);
        let idx = my * w + mx;
        let low = my & 1;
        let top = my - low;
        let ch = self.shape.ch;
        let blocks = |f: &dyn Fn(usize) -> (u32, usize)| -> [(u32, u8); 4] {
            std::array::from_fn(|i| {
                let (m, y) = f(i);
                (m, (y / 4) as u8)
            })
        };
        let left = blocks(&|i| self.left_of(i * 4, 16));
        let left_c = blocks(&|i| if i * 4 < ch { self.left_of(i * 4, ch) } else { (NONE, 0) });
        let mixed = self.shape.mixed;
        let frame_low = mixed && low == 1 && !self.cur.field;
        let above = if !mixed {
            (my > 0).then(|| idx - w)
        } else if frame_low {
            Some(idx - w)
        } else if top < 2 {
            None
        } else if self.cur.field && low == 0 && self.band.mbs[(top - 2) * w + mx].field {
            Some((top - 2) * w + mx)
        } else {
            Some((top - 1) * w + mx)
        };
        let above = above.filter(|a| self.mine(*a));
        let line = if mixed { top } else { my };
        let corner = if frame_low { mx > 0 && self.mine(top * w + mx - 1) } else { line > 0 && mx > 0 && self.mine((line - 1) * w + mx - 1) };
        let right = !frame_low && line > 0 && mx + 1 < w && self.mine((line - 1) * w + mx + 1);
        let mut around = Around { left: left[0].0 != NONE, top: above.is_some(), corner, right };
        let (mut rows, mut groups) = ([around.left; 16], [around.left; 4]);
        if self.pps.constrained && self.head.kind != Type::I {
            // intra blocks look at intra ones only: beside pairs of the other kind these may be some lines, and others not
            let intra = |m: usize| self.band.mbs[m].kind != Kind::Inter;
            let of = |m: u32| m != NONE && intra(m as usize);
            rows = std::array::from_fn(|y| of(self.left_of(y, 16).0));
            groups = std::array::from_fn(|g| g * 4 >= ch || (0..4).all(|y| of(self.left_of(g * 4 + y, ch).0)));
            around.left = rows.iter().all(|r| *r);
            around.top &= above.is_some_and(intra);
            around.corner = corner && self.at(-1, -1).is_some_and(|m| intra(m.0));
            around.right = right && self.at(16, -1).is_some_and(|m| intra(m.0));
        }
        self.near = Near { left, left_c, above: above.map_or(NONE, |a| a as u32), around, rows, groups };
    }
    fn nb(&self, idx: u32) -> Option<&Mb> {
        (idx != NONE).then(|| &self.band.mbs[idx as usize])
    }
    fn macroblock(&mut self, r: &mut Read) -> Res<()> {
        self.coef.fill(0);
        self.coef_c.iter_mut().for_each(|c| c.fill(0));
        self.dc.fill(0);
        self.dc_c.iter_mut().for_each(|c| c.fill(0));
        let kind = match r {
            _ if self.head.kind != Type::I => {
                let t = self.inter_kind(r)?;
                let own = if self.head.kind == Type::P { 5 } else { 23 };
                if t < own {
                    return self.inter(r, t);
                }
                t - own
            }
            Read::Vlc(b) => b.ue(),
            Read::Cabac(c) => {
                // 9.3.3.1.1.3
                let other = |m: Option<&Mb>| m.is_some_and(|m| !matches!(m.kind, Kind::Four | Kind::Eight)) as usize;
                intra_kind(c, 3, other(self.nb(self.near.left[0].0)) + other(self.nb(self.near.above)))
            }
        };
        match kind {
            0 => {
                self.cur.kind = Kind::Four;
                if self.pps.transform8 && self.eight_by_eight(r) {
                    self.cur.kind = Kind::Eight;
                    self.cur.t8 = true;
                }
                self.modes(r);
            }
            1..=24 => {
                let (mode, chroma, luma) = I_TYPES[kind as usize - 1];
                self.cur.kind = Kind::Sixteen;
                self.i16 = mode;
                self.cur.cbp = luma | chroma << 4;
            }
            25 => return self.pcm(r),
            _ => return Err(Wrong),
        }
        self.cur.chroma_mode = match r {
            Read::Vlc(b) => b.ue().min(4) as u8,
            Read::Cabac(c) => {
                // 9.3.3.1.1.8
                let m = |m: Option<&Mb>| m.is_some_and(|m| m.chroma_mode != 0) as usize;
                let first = m(self.nb(self.near.left[0].0)) + m(self.nb(self.near.above));
                unary(c, 3, |bin| 64 + if bin == 0 { first } else { 3 }) as u8
            }
        };
        if self.cur.kind != Kind::Sixteen {
            self.cur.cbp = self.pattern(r)?;
        }
        self.rest(r)
    }
    /// What follows the kind of a macroblock and its prediction.
    fn rest(&mut self, r: &mut Read) -> Res<()> {
        if self.cur.cbp > 0 || self.cur.kind == Kind::Sixteen {
            let d = match r {
                Read::Vlc(b) => b.se(),
                Read::Cabac(c) => {
                    // 9.3.2.7, 9.3.3.1.1.5; longer than any value there is, it is none
                    let first = usize::from(self.delta != 0);
                    signed(unary(c, 200, |bin| 60 + [first, 2, 3][bin.min(2) as usize]))
                }
            };
            let off = 6 * (self.shape.bits as i32 - 8);
            if !(-(26 + off / 2)..=25 + off / 2).contains(&d) {
                return Err(Wrong);
            }
            self.delta = d;
            // (7-39)
            self.qp = (self.qp + d + 52 + 2 * off).rem_euclid(52 + off) - off;
            self.residual(r)?;
        } else {
            self.delta = 0;
        }
        self.cur.qp = self.qp as i8;
        self.draw()
    }
    /// The modes of the blocks of luma (8.3.1.1, 8.3.2.1).
    fn modes(&mut self, r: &mut Read) {
        let eight = self.cur.kind == Kind::Eight;
        for &(bx, by) in ORDER.iter().step_by(if eight { 4 } else { 1 }) {
            let seen = |m: &&Mb| !(self.pps.constrained && m.kind == Kind::Inter);
            let a = if bx > 0 { Some(self.cur.modes[by * 4 + bx - 1]) } else { self.nb(self.near.left[by].0).filter(seen).map(|m| m.modes[self.near.left[by].1 as usize * 4 + 3]) };
            let b = if by > 0 { Some(self.cur.modes[by * 4 + bx - 4]) } else { self.nb(self.near.above).filter(seen).map(|m| m.modes[12 + bx]) };
            let guess = match (a, b) {
                (Some(a), Some(b)) => a.min(b),
                _ => 2,
            };
            let rem = match r {
                Read::Vlc(b) => (!b.bit()).then(|| b.u(3) as u8),
                Read::Cabac(c) => (!c.bin(68)).then(|| (0..3).fold(0, |v, i| v | u8::from(c.bin(69)) << i)),
            };
            let mode = match rem {
                None => guess,
                Some(m) => m + u8::from(m >= guess),
            };
            let n = if eight { 2 } else { 1 };
            for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
                self.cur.modes[(by + y) * 4 + bx + x] = mode;
            }
        }
    }
    fn pattern(&mut self, r: &mut Read) -> Res<u8> {
        let c = match r {
            Read::Vlc(b) => {
                let (intra, inter) = CODED_BLOCK_PATTERN.get(b.ue() as usize).ok_or(Wrong)?;
                return Ok(if self.cur.kind == Kind::Inter { *inter } else { *intra });
            }
            Read::Cabac(c) => c,
        };
        // 9.3.2.6, 9.3.3.1.1.4
        let mut luma = 0u8;
        for i in 0..4 {
            let (bx, by) = (i % 2, i / 2);
            let off = |m: Option<&Mb>, b: usize| m.is_some_and(|m| m.cbp >> b & 1 == 0) as usize;
            let here = |b: usize| (luma >> b & 1 == 0) as usize;
            let (m, line) = self.near.left[by * 2];
            let left = if bx > 0 { here(i - 1) } else { off(self.nb(m), (line / 2) as usize * 2 + 1) };
            let above = if by > 0 { here(i - 2) } else { off(self.nb(self.near.above), 2 + bx) };
            luma |= u8::from(c.bin(73 + left + 2 * above)) << i;
        }
        let at = |m: Option<&Mb>, least: u8| m.is_some_and(|m| m.cbp >> 4 >= least) as usize;
        let (left, above) = (self.nb(self.near.left[0].0), self.nb(self.near.above));
        let mut chroma = 0;
        if c.bin(77 + at(left, 1) + 2 * at(above, 1)) {
            chroma = 1 + u8::from(c.bin(81 + at(left, 2) + 2 * at(above, 2)));
        }
        Ok(luma | chroma << 4)
    }
    fn pcm(&mut self, r: &mut Read) -> Res<()> {
        let data = match r {
            Read::Vlc(b) => {
                b.align();
                b.pos
            }
            Read::Cabac(c) => c.plain() * 8,
        };
        let (n, ch, bits) = (16 * 16 + 16 * self.shape.ch, self.shape.ch, self.shape.bits);
        let mut read = |d: &[u8]| -> Res<usize> {
            let mut b = Bits::new(d);
            b.pos = data;
            if data + n * bits as usize > d.len() * 8 {
                return Err(Wrong);
            }
            let (at, s) = self.place(16, 16);
            for y in 0..16 {
                self.band.y[at + y * s..][..16].iter_mut().for_each(|p| *p = b.u(bits) as u16);
            }
            let (at, s) = self.place(8, ch);
            for p in &mut self.band.c {
                for y in 0..ch {
                    p[at + y * s..][..8].iter_mut().for_each(|p| *p = b.u(bits) as u16);
                }
            }
            Ok(b.pos)
        };
        match r {
            Read::Vlc(b) => {
                let d = b.data();
                b.pos = read(d)?;
            }
            Read::Cabac(c) => {
                let end = read(c.data())?;
                c.begin(end.div_ceil(8));
            }
        }
        // the filter takes a qp of 0 (8.7.2); what follows goes on from the one before. Neighbours count it as coded: all coefficients (9.2.1), the whole
        // pattern (9.3.3.1.1.4), every block (9.3.3.1.1.9)
        self.cur = Mb { kind: Kind::Pcm, qp: 0, cbp: 0x2f, dc: 7, nz: [16; 16], nzc: [[16; 8]; 2], ..self.cur };
        self.delta = 0;
        Ok(())
    }
    /// Where the macroblock lies in a plane whose macroblocks have so many samples and lines, and how far apart its lines are.
    pub fn place(&self, mw: usize, h: usize) -> (usize, usize) {
        let s = self.shape.w * mw;
        if self.cur.field {
            let low = self.my & 1;
            (((self.my - low) * h + low) * s + self.mx * mw, 2 * s)
        } else {
            (self.my * h * s + self.mx * mw, s)
        }
    }
    /// How many coefficients the blocks on the left and above have.
    fn luma_pair(&self, bx: usize, by: usize) -> (Option<u8>, Option<u8>) {
        let a = if bx > 0 { Some(self.cur.nz[by * 4 + bx - 1]) } else { self.nb(self.near.left[by].0).map(|m| m.nz[self.near.left[by].1 as usize * 4 + 3]) };
        let b = if by > 0 { Some(self.cur.nz[by * 4 + bx - 4]) } else { self.nb(self.near.above).map(|m| m.nz[12 + bx]) };
        (a, b)
    }
    fn chroma_pair(&self, k: usize, bx: usize, by: usize) -> (Option<u8>, Option<u8>) {
        let last = self.shape.ch / 4 - 1;
        let a = if bx > 0 { Some(self.cur.nzc[k][by * 2]) } else { self.nb(self.near.left_c[by].0).map(|m| m.nzc[k][self.near.left_c[by].1 as usize * 2 + 1]) };
        let b = if by > 0 { Some(self.cur.nzc[k][by * 2 + bx - 2]) } else { self.nb(self.near.above).map(|m| m.nzc[k][last * 2 + bx]) };
        (a, b)
    }
    /// Is a block coded at all? Neighbours that are not there count as if they were, for intra blocks (9.3.3.1.1.9).
    fn there(c: &mut Cabac, intra: bool, cat: usize, a: Option<bool>, b: Option<bool>) -> bool {
        c.bin(85 + THERE[cat] + usize::from(a.unwrap_or(intra)) + 2 * usize::from(b.unwrap_or(intra)))
    }
    fn residual(&mut self, r: &mut Read) -> Res<()> {
        let off = 6 * (self.shape.bits as i32 - 8);
        let qp = self.qp + off;
        let field = self.cur.field || self.shape.field;
        let (scan4, scan8) = if field { (&FIELD4, &FIELD8) } else { (&ZIGZAG4, &ZIGZAG8) };
        let sixteen = self.cur.kind == Kind::Sixteen;
        let intra = self.cur.kind != Kind::Inter;
        let of = if intra { 0 } else { 3 };
        let scale = self.scale;
        let ls = &scale.four[of][(qp % 6) as usize];
        if sixteen {
            let mut dc = [0; 16];
            let mut sink = |i: usize, l: i32| dc[scan4[i] as usize] = l;
            match r {
                Read::Vlc(b) => {
                    let (a, above) = self.luma_pair(0, 0);
                    block_vlc(b, Book::Near(mean(a, above)), 16, &mut sink)?;
                }
                Read::Cabac(c) => {
                    let bit = |m: Option<&Mb>| m.map(|m| m.dc & 1 == 1);
                    if Self::there(c, true, 0, bit(self.nb(self.near.left[0].0)), bit(self.nb(self.near.above))) {
                        block_cabac(c, 0, 16, field, &mut sink)?;
                        self.cur.dc |= 1;
                    }
                }
            }
            recon::dc16(&mut dc, ls[0], qp);
            self.dc = dc;
        }
        for (i, &(bx, by)) in ORDER.iter().enumerate() {
            if self.cur.cbp >> (i / 4) & 1 == 0 {
                continue;
            }
            let at = by * 4 + bx;
            let (a, above) = self.luma_pair(bx, by);
            if self.cur.t8 {
                let l8 = &scale.eight[usize::from(!intra)][(qp % 6) as usize];
                let worth = |p: usize, l: i32| scaled(l, l8[p], qp, 6);
                let block = i / 4 * 64;
                match r {
                    Read::Vlc(b) => {
                        let coef = &mut self.coef[block..block + 64];
                        self.cur.nz[at] = block_vlc(b, Book::Near(mean(a, above)), 16, |k, l| {
                            let p = scan8[k * 4 + i % 4] as usize;
                            coef[p] = worth(p, l);
                        })?;
                    }
                    Read::Cabac(c) if i % 4 == 0 => {
                        let coef = &mut self.coef[block..block + 64];
                        let mut sink = |k: usize, l: i32| {
                            let p = scan8[k] as usize;
                            coef[p] = worth(p, l);
                        };
                        let n = block_cabac(c, 5, 64, field, &mut sink)?;
                        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            self.cur.nz[at + y * 4 + x] = n;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let from = usize::from(sixteen);
            let coef = &mut self.coef[at * 16..at * 16 + 16];
            let mut sink = |k: usize, l: i32| {
                let p = scan4[k + from] as usize;
                coef[p] = scaled(l, ls[p], qp, 4);
            };
            let n = match r {
                Read::Vlc(b) => block_vlc(b, Book::Near(mean(a, above)), 16 - from, sink)?,
                Read::Cabac(c) => {
                    if Self::there(c, intra, 2 - from, a.map(|n| n > 0), above.map(|n| n > 0)) { block_cabac(c, 2 - from, 16 - from, field, &mut sink)? } else { 0 }
                }
            };
            self.cur.nz[at] = n;
        }
        self.chroma_residual(r, field)
    }
    fn chroma_qp(&self, k: usize, qp: i32) -> i32 {
        let off = 6 * (self.shape.bits as i32 - 8);
        qpc(qp, self.pps.qp_offset[k], off) + off
    }
    fn chroma_residual(&mut self, r: &mut Read, field: bool) -> Res<()> {
        let intra = self.cur.kind != Kind::Inter;
        let of = if intra { 1 } else { 4 };
        let coded = self.cur.cbp >> 4;
        if coded == 0 {
            return Ok(());
        }
        let (scale, tall) = (self.scale, self.shape.ch == 16);
        let n = if tall { 8 } else { 4 };
        for k in 0..2 {
            let qp = self.chroma_qp(k, self.qp);
            // (8-327)
            let qp_dc = if tall { qp + 3 } else { qp };
            let ls = scale.four[of + k][(qp_dc % 6) as usize][0];
            // ChromaDCLevel
            let mut levels = [0; 8];
            let mut sink = |i: usize, l: i32| levels[i] = l;
            match r {
                Read::Vlc(b) => {
                    block_vlc(b, Book::Dc(usize::from(tall)), n, sink)?;
                }
                Read::Cabac(c) => {
                    let bit = |m: Option<&Mb>| m.map(|m| m.dc >> (1 + k) & 1 == 1);
                    if Self::there(c, intra, 3, bit(self.nb(self.near.left[0].0)), bit(self.nb(self.near.above))) {
                        block_cabac(c, 3, n, field, &mut sink)?;
                        self.cur.dc |= 2 << k;
                    }
                }
            }
            self.dc_c[k] = if tall { recon::dc422(&levels, ls, qp_dc) } else { recon::dc420(&levels, ls, qp) };
        }
        if coded < 2 {
            return Ok(());
        }
        let scan = if field { &FIELD4 } else { &ZIGZAG4 };
        for k in 0..2 {
            let qp = self.chroma_qp(k, self.qp);
            let ls = &scale.four[of + k][(qp % 6) as usize];
            for i in 0..n {
                let (bx, by) = (i % 2, i / 2);
                let (a, b) = self.chroma_pair(k, bx, by);
                let coef = &mut self.coef_c[k][i * 16..i * 16 + 16];
                let mut sink = |j: usize, l: i32| {
                    let p = scan[j + 1] as usize;
                    coef[p] = scaled(l, ls[p], qp, 4);
                };
                self.cur.nzc[k][i] = match r {
                    Read::Vlc(v) => block_vlc(v, Book::Near(mean(a, b)), 15, sink)?,
                    Read::Cabac(c) => {
                        if Self::there(c, intra, 4, a.map(|n| n > 0), b.map(|n| n > 0)) { block_cabac(c, 4, 15, field, &mut sink)? } else { 0 }
                    }
                };
            }
        }
        Ok(())
    }
    /// transform_size_8x8_flag (9.3.3.1.1.10).
    fn eight_by_eight(&self, r: &mut Read) -> bool {
        match r {
            Read::Vlc(b) => b.bit(),
            Read::Cabac(c) => {
                let t = |m: Option<&Mb>| m.is_some_and(|m| m.t8) as usize;
                c.bin(399 + t(self.nb(self.near.left[0].0)) + t(self.nb(self.near.above)))
            }
        }
    }
    /// mb_type in P and B slices (table 9-37, its contexts 9-39 and 9-41).
    fn inter_kind(&mut self, r: &mut Read) -> Res<u32> {
        let c = match r {
            Read::Vlc(b) => return Ok(b.ue()),
            Read::Cabac(c) => c,
        };
        let books = books();
        let (kind, own, suffix) = if self.head.kind == Type::P {
            let inc = |n: u32, before: u32| match n {
                0 | 1 => n as usize,
                _ => 2 + (before >> 1 & 1) as usize,
            };
            let t = books.p.read(|n, before| c.bin(14 + inc(n, before)));
            (if t < 4 { t } else { 5 }, 5, 17)
        } else {
            // 9.3.3.1.1.3
            let other = |m: Option<&Mb>| m.is_some_and(|m| !m.whole) as usize;
            let first = other(self.nb(self.near.left[0].0)) + other(self.nb(self.near.above));
            let inc = |n: u32, before: u32| match n {
                0 => first,
                1 => 3,
                2 => 5 - (before >> 1 & 1) as usize,
                _ => 5,
            };
            (books.b.read(|n, before| c.bin(27 + inc(n, before))), 23, 32)
        };
        // (the last string is what stands before those of intra kinds)
        Ok(if kind < own { kind } else { own + intra_kind(c, suffix, 0) })
    }
    /// ref_idx of a quarter; `n` are to choose from.
    fn entry_of(&mut self, r: &mut Read, list: usize, n: u32, q: usize) -> Res<i8> {
        if n <= 1 {
            return Ok(0);
        }
        let v = match r {
            // te(v): 9.1
            Read::Vlc(b) if n == 2 => u32::from(!b.bit()),
            Read::Vlc(b) => b.ue(),
            // 9.3.3.1.1.6
            Read::Cabac(c) => {
                let (x, y) = (q % 2, q / 2);
                let more = |m: &Mb, mo: &Motion, q: usize| -> bool {
                    let v = mo.refs[list][q];
                    let v = if self.shape.mixed && !self.cur.field && m.field { v >> 1 } else { v };
                    v > 0 && m.direct >> q & 1 == 0
                };
                let of = |p: Option<(usize, usize, usize)>| p.is_some_and(|(m, x4, y4)| more(&self.band.mbs[m], &self.band.motion[m], y4 / 2 * 2 + x4 / 2));
                let a = if x > 0 { more(&self.cur, &self.motion, q - 1) } else { of(self.at(-1, y as i32 * 8)) };
                let b = if y > 0 { more(&self.cur, &self.motion, q - 2) } else { of(self.at(x as i32 * 8, -1)) };
                // (9-14)
                let first = usize::from(a) + 2 * usize::from(b);
                unary(c, 32, |bin| 54 + [first, 4, 5][bin.min(2) as usize])
            }
        };
        if v < n { Ok(v as i8) } else { Err(Wrong) }
    }
    /// mvd: the difference of a vector, noted for those that follow (9.3.3.1.1.7).
    fn difference(&mut self, r: &mut Read, list: usize, (x, y, w, h): (usize, usize, usize, usize)) -> Res<[i32; 2]> {
        let mut d = [0; 2];
        match r {
            Read::Vlc(b) => d = [b.se(), b.se()],
            Read::Cabac(c) => {
                let (x4, y4) = (x / 4, y / 4);
                let of = |p: Option<(usize, usize, usize)>| -> [u32; 2] {
                    let Some((m, x4, y4)) = p else { return [0; 2] };
                    let m = &self.band.mbs[m];
                    let [h, v] = m.mvd[list][y4 * 4 + x4].map(u32::from);
                    [h, if self.cur.field && !m.field { v / 2 } else if !self.cur.field && m.field { v * 2 } else { v }]
                };
                let own = |i: usize| self.cur.mvd[list][i].map(u32::from);
                let a = if x4 > 0 { own(y4 * 4 + x4 - 1) } else { of(self.at(-1, y as i32)) };
                let b = if y4 > 0 { own(y4 * 4 + x4 - 4) } else { of(self.at(x as i32, -1)) };
                for k in 0..2 {
                    // ctxIdxOffset 40 and 47 (table 9-34), ctxIdxInc of table 9-39
                    let offset = [40, 47][k];
                    let first = match a[k] + b[k] {
                        0..=2 => 0,
                        3..=32 => 1,
                        _ => 2,
                    };
                    let v = ueg(c, 3, 9, |bin| offset + [first, 3, 4, 5, 6][bin.min(4) as usize])?;
                    d[k] = if v != 0 && c.bypass() { -v } else { v };
                }
                let noted = d.map(|v| v.unsigned_abs().min(255) as u8);
                for r in y4..y4 + h / 4 {
                    self.cur.mvd[list][r * 4 + x4..][..w / 4].fill(noted);
                }
            }
        }
        Ok(d)
    }
    /// A macroblock that is predicted from other pictures.
    fn inter(&mut self, r: &mut Read, t: u32) -> Res<()> {
        self.cur.kind = Kind::Inter;
        let p = self.head.kind == Type::P;
        let entries: [u32; 2] = self.head.active.map(|n| n << u32::from(self.cur.field));
        let mut eight = true;
        if t == 0 && !p {
            self.direct(15);
            (self.cur.direct, self.cur.whole) = (15, true);
        } else if (p && t >= 3) || t == 22 {
            let mut sub = [(8, 8, [false; 2]); 4];
            for s in &mut sub {
                *s = self.sub_kind(r)?;
            }
            let direct = (0..4).fold(0u8, |d, q| d | u8::from(sub[q].2 == [false; 2]) << q);
            if direct > 0 {
                self.direct(direct);
                self.cur.direct = direct;
            }
            // noSubMbPartSizeLessThan8x8Flag (7.3.5; quarters that are direct count as whole: direct_8x8_inference_flag is 1 wherever it is asked for)
            eight = sub.iter().all(|s| s.2 == [false; 2] || (s.0, s.1) == (8, 8));
            let place = |q: usize| (q % 2 * 8, q / 2 * 8, 8, 8);
            for list in 0..2 {
                for q in (0..4).filter(|q| sub[*q].2[list]) {
                    let i = if p && t == 4 { 0 } else { self.entry_of(r, list, entries[list], q)? };
                    self.entry(list, place(q), i);
                }
            }
            for list in 0..2 {
                for q in (0..4).filter(|q| sub[*q].2[list]) {
                    let (x, y, ..) = place(q);
                    let (w, h, _) = sub[q];
                    let i = self.motion.refs[list][q] as i32;
                    for (dx, dy) in [(0, 0), (4, 0), (0, 4), (4, 4)].into_iter().filter(|(dx, dy)| dx % w == 0 && dy % h == 0) {
                        let part = (x + dx, y + dy, w, h);
                        let d = self.difference(r, list, part)?;
                        self.vector(list, part, i, d);
                    }
                }
            }
        } else {
            let (w, h, first, second) = match t {
                0..=2 if p => P_TYPES[t as usize],
                1..=21 if !p => B_TYPES[t as usize - 1],
                _ => return Err(Wrong),
            };
            let uses = [first, second];
            let parts: &[(usize, usize, usize, usize)] = match (w, h) {
                (16, 16) => &[(0, 0, 16, 16)],
                (16, _) => &[(0, 0, 16, 8), (0, 8, 16, 8)],
                _ => &[(0, 0, 8, 16), (8, 0, 8, 16)],
            };
            for list in 0..2 {
                for (_, part) in parts.iter().enumerate().filter(|(k, _)| uses[*k][list]) {
                    let i = self.entry_of(r, list, entries[list], part.1 / 8 * 2 + part.0 / 8)?;
                    self.entry(list, *part, i);
                }
            }
            for list in 0..2 {
                for (_, part) in parts.iter().enumerate().filter(|(k, _)| uses[*k][list]) {
                    let i = self.motion.refs[list][part.1 / 8 * 2 + part.0 / 8] as i32;
                    let d = self.difference(r, list, *part)?;
                    self.vector(list, *part, i, d);
                }
            }
        }
        self.name_pictures();
        self.cur.cbp = self.pattern(r)?;
        if self.cur.cbp & 15 > 0 && self.pps.transform8 && eight {
            self.cur.t8 = self.eight_by_eight(r);
        }
        self.predict()?;
        self.rest(r)
    }
    /// sub_mb_type: width and height of the parts of a quarter, and the lists that it uses (none: it is direct).
    fn sub_kind(&mut self, r: &mut Read) -> Res<(usize, usize, Uses)> {
        let books = books();
        let t = match (r, self.head.kind) {
            (Read::Vlc(b), _) => b.ue(),
            // table 9-39, ctxIdxOffset 21
            (Read::Cabac(c), Type::P) => books.p_sub.read(|n, _| c.bin(21 + n as usize)),
            // ctxIdxOffset 36, and table 9-41
            (Read::Cabac(c), _) => books.b_sub.read(|n, before| {
                let inc = match n {
                    0 | 1 => n as usize,
                    2 => 3 - (before >> 1 & 1) as usize,
                    _ => 3,
                };
                c.bin(36 + inc)
            }),
        };
        let table: &[_] = if self.head.kind == Type::P { &P_SUB_TYPES } else { &B_SUB_TYPES };
        table.get(t as usize).copied().ok_or(Wrong)
    }
    /// Prediction and what is added to it.
    fn draw(&mut self) -> Res<()> {
        let bits = self.shape.bits;
        let max = (1 << bits) - 1;
        let around = self.near.around;
        let (at, s) = self.place(16, 16);
        let p = &mut *self.band.y;
        match self.cur.kind {
            Kind::Inter => {
                if self.cur.t8 {
                    for (i, c) in self.coef.as_chunks_mut::<64>().0.iter_mut().enumerate().filter(|(i, _)| self.cur.cbp >> i & 1 == 1) {
                        recon::add8(p, at + i / 2 * 8 * s + i % 2 * 8, s, c, max);
                    }
                } else {
                    for (b, c) in self.coef.as_chunks_mut::<16>().0.iter_mut().enumerate().filter(|(b, _)| self.cur.nz[*b] > 0) {
                        recon::add4(p, at + b / 4 * 4 * s + b % 4 * 4, s, c, max);
                    }
                }
            }
            Kind::Sixteen => {
                recon::sixteen(p, at, s, self.i16, around, bits).map_err(|_| Wrong)?;
                for (b, c) in self.coef.as_chunks_mut::<16>().0.iter_mut().enumerate() {
                    c[0] = self.dc[b];
                    let to = at + b / 4 * 4 * s + b % 4 * 4;
                    if self.cur.nz[b] > 0 {
                        recon::add4(p, to, s, c, max);
                    } else if c[0] != 0 {
                        recon::add_dc(p, to, s, 4, c[0], max);
                    }
                }
            }
            Kind::Eight => {
                for i in 0..4 {
                    let (x, y) = (i % 2, i / 2);
                    let rows = &self.near.rows[y * 8..][..8];
                    let a = Around {
                        left: x > 0 || rows.iter().all(|r| *r),
                        top: y > 0 || around.top,
                        corner: match (x, y) {
                            (0, 0) => around.corner,
                            (_, 0) => around.top,
                            (0, _) => self.near.rows[7],
                            _ => true,
                        },
                        right: match i {
                            0 => around.top,
                            1 => around.right,
                            2 => true,
                            _ => false,
                        },
                    };
                    let to = at + y * 8 * s + x * 8;
                    recon::eight(p, to, s, self.cur.modes[y * 8 + x * 2], a, bits).map_err(|_| Wrong)?;
                    if self.cur.cbp >> i & 1 == 1
                        && let Some(c) = self.coef.as_chunks_mut::<64>().0.get_mut(i)
                    {
                        recon::add8(p, to, s, c, max);
                    }
                }
            }
            _ => {
                for &(x, y) in &ORDER {
                    let rows = &self.near.rows[y * 4..][..4];
                    let a = Around {
                        left: x > 0 || rows.iter().all(|r| *r),
                        top: y > 0 || around.top,
                        corner: match (x, y) {
                            (0, 0) => around.corner,
                            (_, 0) => around.top,
                            (0, _) => self.near.rows[y * 4 - 1],
                            _ => true,
                        },
                        right: match (x, y) {
                            (3, 0) => around.right,
                            (_, 0) => around.top,
                            (3, _) => false,
                            (1, 1 | 3) => false,
                            _ => true,
                        },
                    };
                    let (b, to) = (y * 4 + x, at + y * 4 * s + x * 4);
                    recon::four(p, to, s, self.cur.modes[b], a, bits).map_err(|_| Wrong)?;
                    if self.cur.nz[b] > 0
                        && let Some(c) = self.coef.as_chunks_mut::<16>().0.get_mut(b)
                    {
                        recon::add4(p, to, s, c, max);
                    }
                }
            }
        }
        let ch = self.shape.ch;
        let (at, s) = self.place(8, ch);
        for k in 0..2 {
            let p = &mut *self.band.c[k];
            if self.cur.kind != Kind::Inter {
                recon::chroma(p, at, s, ch, self.cur.chroma_mode, around, &self.near.groups, bits).map_err(|_| Wrong)?;
            }
            if self.cur.cbp >> 4 == 0 {
                continue;
            }
            for (b, c) in self.coef_c[k].as_chunks_mut::<16>().0.iter_mut().enumerate().take(ch / 2) {
                c[0] = self.dc_c[k][b];
                let to = at + b / 2 * 4 * s + b % 2 * 4;
                if self.cur.nzc[k][b] > 0 {
                    recon::add4(p, to, s, c, max);
                } else if c[0] != 0 {
                    recon::add_dc(p, to, s, 4, c[0], max);
                }
            }
        }
        Ok(())
    }
}
/// nC of the blocks on the left and above (9.2.1).
fn mean(a: Option<u8>, b: Option<u8>) -> u32 {
    match (a, b) {
        (Some(a), Some(b)) => (a as u32 + b as u32 + 1) >> 1,
        (a, b) => a.or(b).unwrap_or(0) as u32,
    }
}
/// QPc of a QPy, without the offset of the depth (8.5.8).
pub fn qpc(qp: i32, offset: i32, depth: i32) -> i32 {
    // (8-311)
    let i = (qp + offset).clamp(-depth, 51);
    if i < 30 { i } else { QPC[(i - 30) as usize] as i32 }
}
