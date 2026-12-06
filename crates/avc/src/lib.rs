//! H.264, written after Rec. ITU-T H.264 (V15, 08/2024) in 100 % safe Rust; its clauses, tables and equations are named beside what they say, as (8-317) or
//! 9.3.3.2. The tests compare every sample with the output of ffmpeg. 4:2:0 and 4:2:2, 8 to 10 bits, frames, fields, and frames whose pairs of
//! macroblocks choose between both (MBAFF); I, P and B. It is there for what the system's decoder refuses: interlaced pictures of 10 bits or 4:2:2, as
//! AVC-Intra, XAVC Intra and XAVC Long of 1080i. `Sets::decode` decodes pictures that stand alone, in any order; `Stream` one after the other.
//!
//! Damaged streams cannot panic, hang or allocate: the picture that the caller gives memory for decides how large it is, every size is checked against the
//! data, no more pictures are kept than the level of the stream keeps (A.3.1), and whatever could not be decoded is in the report (tests/fuzz.rs).
#![forbid(unsafe_code)]
mod bits;
mod codes;
mod deblock;
mod head;
mod inter;
mod mb;
mod recon;
mod refs;
mod tables;

use head::{Head, Pps, Scale, Sps, Type};
use mb::{Band, Decoder, Kind, Mb, Motion, Shape};
use refs::{Dpb, Frame, Now, Ref};
use std::sync::{Arc, Mutex};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A picture that needs others, which are not there.
    NotIntra,
    /// No slice, or no parameters.
    NoPicture,
    Unsupported(&'static str),
    Damaged(&'static str),
    /// The caller's memory does not fit the picture.
    Planes(&'static str),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotIntra => write!(f, "the picture needs others"),
            Error::NoPicture => write!(f, "there is no picture"),
            Error::Unsupported(s) => write!(f, "H.264: {s} not supported"),
            Error::Damaged(s) => write!(f, "damaged H.264: {s}"),
            Error::Planes(s) => write!(f, "H.264 output memory: {s}"),
        }
    }
}
impl std::error::Error for Error {}

/// What the parameter sets say.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub bits: u8,
    /// 420 or 422.
    pub chroma: u16,
    /// The pictures may have fields.
    pub fields: bool,
}
/// Where the picture goes: 8 bit samples as bytes, deeper ones as little-endian 16 bit, left-aligned (`value << (16 - bits)`).
pub struct Planes<'a> {
    pub width: u32,
    pub height: u32,
    pub luma: &'a mut [u8],
    /// Bytes from line to line; what lies between the picture and the stride is not touched.
    pub luma_stride: usize,
    /// Cb Cr pairs.
    pub chroma: &'a mut [u8],
    pub chroma_stride: usize,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Macroblocks that could not be decoded: they are grey.
    pub missing: usize,
    /// Slices that do not end as they should.
    pub damaged: usize,
    /// Only one field is there: the other one repeats its lines.
    pub one_field: bool,
    /// Pictures that it may need were not decoded.
    pub lacking: bool,
}
impl Report {
    pub fn exact(&self) -> bool {
        *self == Report::default()
    }
}
/// The parameter sets that were seen; a picture may bring its own.
#[derive(Clone, Debug, Default)]
pub struct Sets {
    sps: Vec<Sps>,
    pps: Vec<Pps>,
}
impl Sets {
    /// Takes the parameter sets among the units (without start codes or lengths).
    pub fn take(&mut self, nals: &[&[u8]]) -> Result<(), Error> {
        for n in nals {
            match n.first().map(|b| b & 31) {
                Some(7) => {
                    let s = Sps::parse(n)?;
                    self.sps.retain(|x| x.id != s.id);
                    self.sps.push(s);
                }
                Some(8) => {
                    let p = Pps::parse(n)?;
                    self.pps.retain(|x| x.id != p.id);
                    self.pps.push(p);
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn find(&self, pps: u32) -> Option<(Sps, Pps)> {
        let p = self.pps.iter().find(|p| p.id == pps)?;
        Some((self.sps.iter().find(|s| s.id == p.sps)?.clone(), p.clone()))
    }
    fn first(&self, nals: &[&[u8]]) -> Result<(Sps, Pps), Error> {
        let n = nals.iter().find(|n| is_slice(n)).ok_or(Error::NoPicture)?;
        let raw = bits::unescape(&n[1..n.len().min(64)]);
        let mut b = bits::Bits::new(&raw);
        b.ue();
        b.ue();
        self.find(b.ue()).ok_or(Error::NoPicture)
    }
    /// What a picture is, or why it is not decoded here. Its parameter sets were taken.
    pub fn info(&self, nals: &[&[u8]]) -> Result<Info, Error> {
        let (s, _) = self.first(nals)?;
        if !s.direct8 && !s.frames_only {
            return Err(Error::Damaged("the sequence parameters"));
        }
        Ok(said(&s))
    }
    /// The coded pictures of an access unit: a frame, or one or two fields; and the parameters that their slices name, once each.
    fn pictures(&self, sps: &Sps, nals: &[&[u8]]) -> Result<(Vec<Coded>, Vec<Used>), Error> {
        let mut pictures: Vec<Coded> = vec![];
        let mut used: Vec<Used> = vec![];
        for n in nals.iter().filter(|n| is_slice(n)) {
            let raw = bits::unescape(&n[1..]);
            let h = Head::parse(&raw, n[0], |id| self.find(id))?;
            if !used.iter().any(|u| u.id == h.pps) {
                let (s, p) = self.find(h.pps).ok_or(Error::NoPicture)?;
                if (s.width, s.height, s.bits, s.chroma, s.frames_only, s.adaptive) != (sps.width, sps.height, sps.bits, sps.chroma, sps.frames_only, sps.adaptive) {
                    return Err(Error::Damaged("the size changes inside of a picture"));
                }
                used.push(Used { id: h.pps, scale: Scale::new(&s, &p), pps: p });
            }
            match pictures.iter_mut().position(|c| c.field == h.field) {
                // (no picture has more slices than macroblocks)
                Some(i) if pictures[i].slices.len() >= (sps.width * sps.height / 256) as usize => return Err(Error::Damaged("too many slices")),
                Some(i) => pictures[i].slices.push((raw, h)),
                None if pictures.len() < 2 && pictures.iter().all(|c| c.field.is_some() && h.field.is_some()) => pictures.push(Coded { field: h.field, slices: vec![(raw, h)] }),
                None => return Err(Error::Damaged("a frame and a field in one picture")),
            }
        }
        Ok((pictures, used))
    }
    /// Decodes a picture that stands alone, of which both fields may be coded apart, on up to `threads` threads.
    pub fn decode(&self, nals: &[&[u8]], out: &mut Planes<'_>, threads: usize) -> Result<Report, Error> {
        let (sps, _) = self.first(nals)?;
        check(&sps, out)?;
        let (pictures, used) = self.pictures(&sps, nals)?;
        if pictures.iter().flat_map(|p| &p.slices).any(|s| s.1.kind != Type::I) {
            return Err(Error::NotIntra);
        }
        let mut report = Report { one_field: pictures.len() == 1 && pictures[0].field.is_some(), ..Report::default() };
        let each = (threads / pictures.len().max(1)).max(1);
        let decoded: Vec<Decoded> = std::thread::scope(|s| {
            let run = |c: &Coded| c.decode(&sps, &used, &[], &ALONE, false, each);
            let other = pictures.get(1).map(|c| std::thread::Builder::new().name("avc".into()).spawn_scoped(s, move || run(c)));
            let mut o = vec![run(&pictures[0])];
            match (other, pictures.get(1)) {
                (Some(Ok(t)), _) => match t.join() {
                    Ok(p) => o.push(p),
                    Err(e) => std::panic::resume_unwind(e),
                },
                (Some(Err(_)), Some(c)) => o.push(run(c)),
                _ => {}
            }
            o
        });
        for (k, d) in decoded.iter().enumerate() {
            report.missing += d.report.missing;
            report.damaged += d.report.damaged;
            let step = match pictures[k].field {
                None => Lines { first: 0, step: 1, every: true },
                Some(low) => Lines { first: usize::from(low), step: 2, every: report.one_field },
            };
            write(&sps, d.planes.each_ref().map(|p| &p[..]), step, out);
        }
        Ok(report)
    }
}
const ALONE: Now = Now { num: 0, poc: [0; 2], parity: 3, is_ref: false, idr: false };
/// Pictures one after the other, as they come in the stream.
pub struct Stream {
    sets: Sets,
    dpb: Dpb,
    /// Frames are missing that the next ones may need: they are marked until a picture stands alone.
    lacking: bool,
}
/// A picture that was decoded.
pub struct Picture {
    sps: Sps,
    frame: Arc<Frame>,
    /// Which field is there, if not both.
    only: Option<bool>,
    /// Nothing before it is needed, and its order counts from here.
    pub begins: bool,
    /// When it is shown, among those since one that began (behind a picture that says so, by command 5 of 8.2.5.4, the order counts anew).
    pub order: i32,
    pub report: Report,
}
impl Picture {
    pub fn info(&self) -> Info {
        said(&self.sps)
    }
    /// What it takes in memory.
    pub fn bytes(&self) -> usize {
        self.frame.bytes()
    }
    pub fn write(&self, out: &mut Planes<'_>) -> Result<(), Error> {
        check(&self.sps, out)?;
        let p = self.frame.planes.each_ref().map(|p| &p[..]);
        match self.only {
            None => write(&self.sps, p, Lines { first: 0, step: 1, every: true }, out),
            // the lines of the field stand in for those of the other one
            Some(low) => write_one(&self.sps, p, usize::from(low), out),
        }
        Ok(())
    }
}
impl Stream {
    pub fn new(sets: Sets) -> Stream {
        Stream { sets, dpb: Dpb::default(), lacking: true }
    }
    /// What follows begins with a picture that stands alone.
    pub fn reset(&mut self) {
        self.dpb.clear();
        self.lacking = true;
    }
    /// What the pictures that it keeps take in memory (some may be those that were given out).
    pub fn bytes(&self) -> usize {
        self.dpb.bytes()
    }
    /// The next picture. `size`: what the caller expects, about which nothing is taken from the stream.
    pub fn decode(&mut self, nals: &[&[u8]], size: (u32, u32), threads: usize) -> Result<Picture, Error> {
        self.sets.take(nals)?;
        let (sps, _) = self.sets.first(nals)?;
        fits(&sps, size)?;
        if !sps.direct8 && !sps.frames_only {
            return Err(Error::Damaged("the sequence parameters"));
        }
        let (pictures, used) = self.sets.pictures(&sps, nals)?;
        if !sps.direct8 && pictures.iter().flat_map(|p| &p.slices).any(|s| s.1.kind == Type::B) {
            return Err(Error::Unsupported("direct blocks of 4 by 4"));
        }
        let (w, h) = (sps.width as usize, sps.height as usize);
        let sizes = [w * h, w * h / if sps.chroma == 1 { 4 } else { 2 }];
        let grey = 1u16 << (sps.bits - 1);
        // (frames that nobody has are one in memory)
        let (nobody, still) = (std::cell::OnceCell::new(), std::cell::OnceCell::new());
        let blank = |id: u32| Frame {
            planes: nobody.get_or_init(|| Arc::new([vec![grey; sizes[0]], vec![grey; sizes[1]], vec![grey; sizes[1]]])).clone(),
            motion: still.get_or_init(|| Arc::new(vec![Motion { intra: true, ..Motion::none() }; w * h / 256])).clone(),
            apart: false,
            mixed: false,
            poc: [i32::MIN / 2; 2],
            id,
        };
        let mut report = Report { one_field: pictures.len() == 1 && pictures[0].field.is_some(), ..Report::default() };
        let only = pictures[0].field.filter(|_| report.one_field);
        let mut frame: Option<Arc<Frame>> = None;
        // a frame stands alone, too, where its second field needs nothing but the first one (so begin the groups of XAVC Long and AVC-LongG)
        let mut alone = true;
        for (k, c) in pictures.iter().enumerate() {
            let head = &c.slices[0].1;
            let second = k == 1;
            let now = self.dpb.order(&sps, head);
            self.dpb.gaps(&sps, &now, second, blank);
            if now.idr && !second {
                self.dpb.begin();
            }
            let lists: Vec<[Vec<Option<Ref>>; 2]> = c.slices.iter().map(|s| self.dpb.lists(&sps, &s.1, &now)).collect();
            let d = c.decode(&sps, &used, &lists, &now, true, threads);
            report.missing += d.report.missing;
            report.damaged += d.report.damaged;
            let own = frame.as_ref().filter(|_| second).map(|f: &Arc<Frame>| f.id as i32);
            let others = || d.motion.iter().any(|m| !m.intra && m.keys.iter().flatten().any(|k| *k >= 0 && Some(*k >> 2) != own));
            if c.slices.iter().any(|s| s.1.kind != Type::I) && (own.is_none() || others()) {
                alone = false;
                report.lacking |= self.lacking || self.dpb.short;
            }
            let next = match (c.field, &frame) {
                (None, _) => Frame { planes: Arc::new(d.planes), motion: Arc::new(d.motion), apart: false, mixed: sps.adaptive, poc: now.poc, id: self.dpb.next_id() },
                (Some(low), was) => {
                    let mut f = match was {
                        Some(f) => Frame { planes: f.planes.clone(), motion: f.motion.clone(), poc: f.poc, ..**f },
                        None => Frame { apart: true, mixed: false, poc: now.poc, ..blank(self.dpb.next_id()) },
                    };
                    let low = usize::from(low);
                    for (p, own) in Arc::make_mut(&mut f.planes).iter_mut().zip(&d.planes) {
                        let line = if p.len() == sizes[0] { w } else { w / 2 };
                        for (to, from) in p.chunks_mut(line).skip(low).step_by(2).zip(own.chunks(line)) {
                            to.copy_from_slice(from);
                        }
                    }
                    let mut motion = (*f.motion).clone();
                    let half = motion.len() / 2;
                    motion[low * half..][..half].copy_from_slice(&d.motion);
                    f.motion = Arc::new(motion);
                    f.poc[low] = now.poc[low];
                    f
                }
            };
            let next = Arc::new(next);
            self.dpb.keep(&sps, head, &now, next.clone(), second);
            frame = Some(next);
        }
        self.lacking &= !alone;
        let frame = frame.ok_or(Error::NoPicture)?;
        let order = match only {
            Some(low) => frame.poc[usize::from(low)],
            None => frame.poc[0].min(frame.poc[1]),
        };
        Ok(Picture { sps, frame, only, begins: pictures[0].slices[0].1.idr, order, report })
    }
}
fn said(s: &Sps) -> Info {
    Info {
        width: s.width - s.crop[0] - s.crop[1],
        height: s.height - s.crop[2] - s.crop[3],
        bits: s.bits as u8,
        chroma: if s.chroma == 1 { 420 } else { 422 },
        fields: !s.frames_only,
    }
}
fn is_slice(n: &[u8]) -> bool {
    n.len() > 1 && matches!(n[0] & 31, 1 | 5)
}
fn fits(s: &Sps, size: (u32, u32)) -> Result<(), Error> {
    // (a container may mean what is coded, what is shown, or a few lines less)
    let (x, y) = origin(s, size);
    if x + size.0 > s.width || y + size.1 > s.height || size.0.saturating_add(48) < s.width || size.1.saturating_add(64) < s.height || size.0 == 0 || size.1 == 0 {
        return Err(Error::Planes("the picture has another size"));
    }
    Ok(())
}
fn check(s: &Sps, out: &Planes) -> Result<(), Error> {
    fits(s, (out.width, out.height))?;
    let bytes = if s.bits == 8 { 1 } else { 2 };
    let line = out.width as usize * bytes;
    let fits = |d: usize, stride: usize, line: usize, h: usize| stride >= line && stride.checked_mul(h - 1).and_then(|n| n.checked_add(line)).is_some_and(|n| d >= n);
    let (cl, ch) = (out.width.div_ceil(2) as usize * 2 * bytes, if s.chroma == 1 { out.height.div_ceil(2) } else { out.height } as usize);
    if !fits(out.luma.len(), out.luma_stride, line, out.height as usize) || !fits(out.chroma.len(), out.chroma_stride, cl, ch) {
        return Err(Error::Planes("too small"));
    }
    Ok(())
}
/// Where in the coded picture the output begins: where it is shown from, unless more than that is asked for.
fn origin(s: &Sps, size: (u32, u32)) -> (u32, u32) {
    let at = |n: u32, size: u32, before: u32, after: u32| if n > size - before - after { 0 } else { before };
    (at(size.0, s.width, s.crop[0], s.crop[1]), at(size.1, s.height, s.crop[2], s.crop[3]))
}
/// Lines of the output that a coded picture has.
struct Lines {
    first: usize,
    step: usize,
    /// The other field's lines, too.
    every: bool,
}
/// A frame of which one field is there.
fn write_one(s: &Sps, p: [&[u16]; 3], first: usize, out: &mut Planes) {
    write_by(s, p, |y| Some(y / 2 * 2 + first), out)
}
fn write(s: &Sps, p: [&[u16]; 3], l: Lines, out: &mut Planes) {
    // the line of the coded picture that a line of the frame is, if it has it
    let source = |y: usize| if y % l.step == l.first { Some(y / l.step) } else { l.every.then(|| y / l.step) };
    write_by(s, p, source, out)
}
fn write_by(s: &Sps, p: [&[u16]; 3], source: impl Fn(usize) -> Option<usize>, out: &mut Planes) {
    let (shift, wide) = (16 - s.bits, s.bits > 8);
    let (x0, y0) = origin(s, (out.width, out.height));
    let (x0, y0) = (x0 as usize, y0 as usize);
    let put = |d: &mut [u8], i: usize, v: u16| {
        if wide { d[i * 2..i * 2 + 2].copy_from_slice(&(v << shift).to_le_bytes()) } else { d[i] = v as u8 }
    };
    let (w, h, stride) = (out.width as usize, out.height as usize, s.width as usize);
    for y in 0..h {
        let Some(from) = source(y + y0).filter(|f| (f + 1) * stride <= p[0].len()) else { continue };
        let src = &p[0][(from * stride + x0)..][..w];
        let d = &mut out.luma[y * out.luma_stride..];
        src.iter().enumerate().for_each(|(i, v)| put(d, i, *v));
    }
    let ys = if s.chroma == 1 { 2 } else { 1 };
    let cs = stride / 2;
    for y in 0..h.div_ceil(ys) {
        let Some(from) = source(y + y0 / ys).filter(|f| (f + 1) * cs <= p[1].len()) else { continue };
        let at = from * cs + x0 / 2;
        let (cb, cr) = (&p[1][at..][..w.div_ceil(2)], &p[2][at..][..w.div_ceil(2)]);
        let d = &mut out.chroma[y * out.chroma_stride..];
        for (i, (b, r)) in cb.iter().zip(cr).enumerate() {
            put(d, i * 2, *b);
            put(d, i * 2 + 1, *r);
        }
    }
}
struct Used {
    id: u32,
    pps: Pps,
    scale: Scale,
}
/// A coded picture: a frame, or a field.
struct Coded {
    field: Option<bool>,
    slices: Vec<(Vec<u8>, Head)>,
}
struct Decoded {
    planes: [Vec<u16>; 3],
    motion: Vec<Motion>,
    report: Report,
}
impl Coded {
    /// `lists` of each slice (none: all are intra); `moving`: what moves is told.
    fn decode(&self, sps: &Sps, used: &[Used], lists: &[[Vec<Option<Ref>>; 2]], now: &Now, moving: bool, threads: usize) -> Decoded {
        let (w, h) = (sps.width as usize / 16, sps.height as usize / 16);
        let h = if self.field.is_some() { h / 2 } else { h };
        let ch = if sps.chroma == 1 { 8 } else { 16 };
        let shape = Shape { w, h, mixed: self.field.is_none() && sps.adaptive, field: self.field.is_some(), ch, bits: sps.bits };
        let grey = 1u16 << (sps.bits - 1);
        let mut planes = [vec![grey; w * h * 256], vec![grey; w * h * 8 * ch], vec![grey; w * h * 8 * ch]];
        let mut mbs = vec![Mb::default(); w * h];
        let mut motion = if moving { vec![Motion { intra: true, ..Motion::none() }; w * h] } else { vec![] };
        let none = [vec![], vec![]];
        let mut report = Report::default();
        let unit = if shape.mixed { 2 } else { 1 };
        // slices that begin a line of macroblocks begin a band; others go on in the one before
        let mut bands: Vec<(usize, Vec<usize>)> = vec![];
        let mut last = None;
        for (i, (_, head)) in self.slices.iter().enumerate() {
            if last.is_some_and(|l| head.first <= l) || head.first.saturating_mul(unit) >= w * h {
                report.damaged += 1;
                continue;
            }
            last = Some(head.first);
            match bands.last_mut() {
                Some(b) if head.first % w != 0 => b.1.push(i),
                // (what is missing at the beginning belongs to nobody)
                _ => bands.push((head.first / w * w * unit, vec![i])),
            }
        }
        {
            let [y, cb, cr] = &mut planes;
            let (mut y, mut cb, mut cr, mut m, mut v) = (&mut y[..], &mut cb[..], &mut cr[..], &mut mbs[..], &mut motion[..]);
            let mut work = vec![];
            let mut at = 0;
            for (k, (first, slices)) in bands.iter().enumerate() {
                let end = bands.get(k + 1).map_or(w * h, |b| b.0);
                let skip = first - at;
                (y, cb, cr, m, v) = (&mut y[skip * 256..], &mut cb[skip * 8 * ch..], &mut cr[skip * 8 * ch..], &mut m[skip..], &mut v[if moving { skip } else { 0 }..]);
                let n = end - first;
                let a = y.split_at_mut(n * 256);
                let b = cb.split_at_mut(n * 8 * ch);
                let c = cr.split_at_mut(n * 8 * ch);
                let d = m.split_at_mut(n);
                let e = v.split_at_mut(if moving { n } else { 0 });
                work.push((Band { y: a.0, c: [b.0, c.0], mbs: d.0, motion: e.0, first: *first }, slices));
                (y, cb, cr, m, v) = (a.1, b.1, c.1, d.1, e.1);
                at = end;
            }
            let queue = Mutex::new(work.into_iter());
            let run = || {
                let mut bad = 0;
                loop {
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some((mut band, slices)) = next else { return bad };
                    for &i in slices {
                        let (raw, head) = &self.slices[i];
                        let Some(u) = used.iter().find(|u| u.id == head.pps) else { continue };
                        let l = lists.get(i).unwrap_or(&none);
                        bad += usize::from(!Decoder::new(shape, &u.pps, &u.scale, head, l, now, i as u32 + 1, &mut band).run(raw));
                    }
                }
            };
            report.damaged += std::thread::scope(|s| {
                let more = bands.len().min(threads).saturating_sub(1);
                let helpers: Vec<_> = (0..more).map_while(|_| std::thread::Builder::new().name("avc".into()).spawn_scoped(s, run).ok()).collect();
                let mut bad = run();
                for t in helpers {
                    match t.join() {
                        Ok(n) => bad += n,
                        Err(e) => std::panic::resume_unwind(e),
                    }
                }
                bad
            });
        }
        report.missing = mbs.iter().filter(|m| m.kind == Kind::None).count();
        let slices: Vec<(&Head, &Pps)> = self.slices.iter().filter_map(|(_, h)| Some((h, &used.iter().find(|u| u.id == h.pps)?.pps))).collect();
        deblock::picture(&shape, &mut planes, &mbs, &motion, &slices);
        Decoded { planes, motion, report }
    }
}
