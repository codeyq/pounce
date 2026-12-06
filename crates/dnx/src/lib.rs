// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! VC-3 (SMPTE ST 2019-1, sold as Avid DNxHD and DNxHR) decoder in 100 % safe Rust, bit-exact with ffmpeg's. VideoToolbox cannot decode these files
//! without Apple's Pro Video Formats package, so this is the decoder that is there on every Mac.
//!
//! `info` reads the header of a frame, `decode` writes the picture straight into bi-planar memory (an IOSurface): luma, and interleaved Cb Cr.
//! Rows of macroblocks are independent and decoded in parallel. Hostile frames cannot panic, hang or allocate: every size is checked against the data,
//! and whatever could not be decoded is in the report (tests/fuzz.rs).
#![forbid(unsafe_code)]
mod alpha;
mod bits;
mod header;
mod idct;
mod row;
mod tables;
mod vlc;

pub use alpha::{Alpha, decode_with_alpha, has_alpha};
use header::{Header, ROW_TABLE};
use idct::{D8, D10, D12, Depth};
use row::{Band, Decoder, Outcome, Params};
use std::sync::Mutex;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Chroma {
    /// Half the lines of the colours (DNxHR).
    C420,
    C422,
    C444,
    /// Green in the luma plane, blue and red where Cb and Cr would be (H.273 matrix 0).
    Rgb444,
}
/// What the header of a frame says. The bitstream does not say whether the range is full or video.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// Samples of the picture, both fields.
    pub width: u32,
    pub height: u32,
    /// Shape of a sample; not 1:1 for the thin raster formats (1440 for 1920, 960 for 1280).
    pub pixel_aspect: (u32, u32),
    /// 8, 10 or 12.
    pub bits: u8,
    pub chroma: Chroma,
    /// The frame carries alpha, in the rows of the picture; `has_alpha` knows pictures of alpha behind the picture, too.
    pub alpha: bool,
    /// The colours were multiplied with it.
    pub premultiplied: bool,
    /// The lines belong to two fields, whether these are coded apart or as one frame. Without a word about their order in the frame the upper one is first.
    pub interlaced: bool,
    pub top_field_first: bool,
    pub cid: u32,
    /// "DNxHR HQX", "DNxHD 145" (the bit rate class at 29.97 frames per second) …
    pub profile: &'static str,
    /// H.273 colour primaries and matrix of the header's colour volume, 2 = unknown.
    pub primaries: u16,
    pub matrix: u16,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No VC-3 frame starts here.
    NotDnx,
    /// The data ends inside the header.
    Truncated {
        need: usize,
        have: usize,
    },
    UnknownCid(u32),
    Unsupported(&'static str),
    /// A header value that makes no sense.
    Invalid(&'static str),
    /// The caller's memory does not fit the picture.
    Planes(&'static str),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotDnx => write!(f, "not a DNxHD/DNxHR frame"),
            Error::Truncated { need, have } => write!(f, "DNx frame ends after {have} bytes, its header needs {need}"),
            Error::UnknownCid(c) => write!(f, "unknown DNx compression id {c}"),
            Error::Unsupported(s) => write!(f, "DNx: {s} not supported"),
            Error::Invalid(s) => write!(f, "damaged DNx header: {s}"),
            Error::Planes(s) => write!(f, "DNx output memory: {s}"),
        }
    }
}
impl std::error::Error for Error {}

/// Where the picture goes: 8 bit samples as bytes, deeper ones as little-endian 16 bit, left-aligned (`value << (16 - bits)`).
pub struct Planes<'a> {
    pub luma: &'a mut [u8],
    /// Bytes from line to line; what lies between the picture and the stride is not touched.
    pub luma_stride: usize,
    /// Cb Cr pairs, `(width + 1) / 2` of them per line in 4:2:2 and 4:2:0, which has half the lines.
    pub chroma: &'a mut [u8],
    pub chroma_stride: usize,
}
/// A row of 16 macroblock lines that is not as it was recorded.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BadRow {
    /// Row in its coding unit.
    pub row: u16,
    /// Coding unit (0, 1 = first, second field in the order of the data).
    pub unit: u8,
    /// Could not be decoded: its lines repeat the nearest good line above (below at the top, grey without any). Otherwise it was decoded, but left data
    /// over or breaks a rule of the format, so its content is doubtful.
    pub concealed: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Sorted; empty = the whole picture is exact.
    pub rows: Vec<BadRow>,
    /// Some macroblocks of a 4:4:4 picture are in the other colour model than `Info::chroma` (RGB inside YCbCr or the reverse). They are stored as they
    /// are coded, like ffmpeg does, so their colours are wrong.
    pub color_switch: bool,
}

/// Reads the header of a frame. The first 0x170 bytes are enough.
pub fn info(frame: &[u8]) -> Result<Info, Error> {
    Header::parse(frame).map(|h| h.info())
}

/// A field, or the only coding unit of a progressive frame.
struct Unit<'a> {
    rows: usize,
    bottom_field: bool,
    table: &'a [u8],
    data: &'a [u8],
}
impl<'a> Unit<'a> {
    fn new(h: &Header, d: &'a [u8], bottom_field: bool) -> Option<Self> {
        Some(Unit { rows: h.rows, bottom_field, table: d.get(ROW_TABLE..ROW_TABLE + h.rows * 4)?, data: d.get(h.data_offset..)? })
    }
    fn offset(&self, row: usize) -> Option<usize> {
        self.table.get(row * 4..)?.first_chunk().map(|b| u32::from_be_bytes(*b) as usize)
    }
    fn decode<D: Depth>(&self, row: usize, dec: &mut Decoder, band: &mut Band) -> Outcome {
        let Some(data) = self.offset(row).filter(|_| row < self.rows).and_then(|o| self.data.get(o..)).filter(|d| !d.is_empty()) else {
            return Outcome::Bad;
        };
        let start = self.data.len() - data.len();
        // the last row is followed by padding and an end mark
        match self.offset(row + 1).map(|next| next.checked_sub(start)) {
            None => dec.row::<D>(data, None, band),
            Some(size @ Some(_)) => dec.row::<D>(data, size, band),
            Some(None) => match dec.row::<D>(data, None, band) {
                Outcome::Ok => Outcome::Suspect,
                o => o,
            },
        }
    }
}

/// Decodes a frame on up to `threads` threads (the calling one included). Fails only when the header or the planes are unusable; damage to the picture
/// data is in the report.
pub fn decode(frame: &[u8], out: &mut Planes<'_>, threads: usize) -> Result<Report, Error> {
    decode_frame(frame, out, None, threads)
}
fn decode_frame(frame: &[u8], out: &mut Planes<'_>, alpha: Option<&mut Alpha<'_>>, threads: usize) -> Result<Report, Error> {
    let h = Header::parse(frame)?;
    let split = if h.fields { alpha::unit(&h).min(frame.len()) } else { frame.len() };
    let (first, second) = frame.split_at(split);
    let unit = Unit::new(&h, first, h.bottom_field).ok_or(Error::Truncated { need: h.data_offset, have: first.len() })?;
    let mut units = [Some(unit), None];
    if h.fields {
        let same = |g: &Header| {
            (g.cid.cid, g.width, g.height, g.bits, g.fields, g.is_444, g.mbaff)
                == (h.cid.cid, h.width, h.height, h.bits, true, h.is_444, h.mbaff)
        };
        units[1] = Header::parse(second).ok().filter(same).and_then(|g| Unit::new(&g, second, !h.bottom_field));
    }
    match h.bits {
        8 => decode_units::<D8>(&h, &units, out, alpha, threads),
        10 => decode_units::<D10>(&h, &units, out, alpha, threads),
        _ => decode_units::<D12>(&h, &units, out, alpha, threads),
    }
}
fn decode_units<D: Depth>(h: &Header, units: &[Option<Unit>; 2], out: &mut Planes<'_>, alpha: Option<&mut Alpha<'_>>, threads: usize) -> Result<Report, Error> {
    let p = Params::new(h);
    let height = h.height as usize;
    let (luma_line, chroma_line) = p.line_bytes();
    let fits_lines = |data: &[u8], stride: usize, line: usize, lines: usize| {
        stride >= line && stride.checked_mul(lines - 1).and_then(|n| n.checked_add(line)).is_some_and(|n| data.len() >= n)
    };
    let fits = |data: &[u8], stride: usize, line: usize| fits_lines(data, stride, line, height);
    // lines of luma to one of colour
    let sub = if h.is_420 { 2 } else { 1 };
    if !fits(out.luma, out.luma_stride, luma_line) {
        return Err(Error::Planes("luma plane too small"));
    }
    if !fits_lines(out.chroma, out.chroma_stride, chroma_line, height.div_ceil(sub)) {
        return Err(Error::Planes("chroma plane too small"));
    }
    let (none, alpha_line) = (&mut [][..], p.width * 2);
    let (alpha, alpha_stride) = alpha.filter(|_| h.alpha).map_or((none, 0), |a| (&mut *a.data, a.stride));
    if alpha_stride > 0 && !fits(alpha, alpha_stride, alpha_line) {
        return Err(Error::Planes("alpha plane too small"));
    }
    let fields = if h.fields { 2 } else { 1 };
    let (luma_stride, chroma_stride) = (out.luma_stride, out.chroma_stride);
    let luma = out.luma.chunks_mut(luma_stride.saturating_mul(16 * fields));
    let bands = height.div_ceil(16 * fields);
    let mut alphas = alpha.chunks_mut(alpha_stride.saturating_mul(16 * fields).max(1));
    let each = luma.zip(out.chroma.chunks_mut(chroma_stride.saturating_mul(16 / sub * fields))).take(bands);
    let each: Vec<(&mut [u8], &mut [u8], &mut [u8])> = each.map(|(l, c)| (l, c, alphas.next().unwrap_or(&mut []))).collect();
    let queue = Mutex::new(each.into_iter().enumerate());
    let work = || {
        let mut dec = Decoder::new(&p);
        let mut bad = Vec::new();
        loop {
            let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
            let Some((row, (luma, chroma, alpha))) = next else { return (bad, dec.act_seen) };
            let lines = (height - row * 16 * fields).min(16 * fields);
            for (n, unit) in units.iter().take(fields).enumerate() {
                let bottom = unit.as_ref().map_or(n == 1, |u| u.bottom_field);
                let mut band = Band { luma, luma_stride, chroma, chroma_stride, alpha, alpha_stride, first: usize::from(bottom), step: fields, lines };
                let outcome = unit.as_ref().map_or(Outcome::Bad, |u| u.decode::<D>(row, &mut dec, &mut band));
                if outcome != Outcome::Ok {
                    bad.push(BadRow { row: row as u16, unit: n as u8, concealed: outcome == Outcome::Bad });
                }
            }
        }
    };
    let (mut rows, mut seen) = (Vec::new(), 0);
    std::thread::scope(|s| {
        let helpers: Vec<_> =
            (1..threads.clamp(1, bands)).map_while(|_| std::thread::Builder::new().name("dnx".into()).spawn_scoped(s, work).ok()).collect();
        let mut add = |(bad, act): (Vec<BadRow>, u8)| {
            rows.extend(bad);
            seen |= act;
        };
        add(work());
        for t in helpers {
            match t.join() {
                Ok(r) => add(r),
                Err(e) => std::panic::resume_unwind(e),
            }
        }
    });
    rows.sort_unstable();
    if rows.iter().any(|r| r.concealed) {
        let mut good = vec![true; height];
        for r in rows.iter().filter(|r| r.concealed) {
            let other = units[0].as_ref().is_some_and(|u| u.bottom_field) as usize ^ r.unit as usize;
            let first = r.row as usize * 16 * fields + if fields == 2 { other } else { 0 };
            good[first.min(height)..].iter_mut().step_by(fields).take(16).for_each(|g| *g = false);
        }
        let grey: &[u8] = if h.bits == 8 { &[0x80] } else { &[0, 0x80] };
        conceal(out.luma, luma_stride, luma_line, &good, grey);
        let good_colour: Vec<bool> = good.iter().copied().step_by(sub).collect();
        conceal(out.chroma, chroma_stride, chroma_line, &good_colour, grey);
        if alpha_stride > 0 {
            conceal(alpha, alpha_stride, alpha_line, &good, &[0xff, 0xff]);
        }
    }
    Ok(Report { rows, color_switch: h.is_444 && seen & (1 << u8::from(!h.act)) != 0 })
}
/// Replaces the lines that are not good by the nearest good one above, else the first good one below, else grey.
fn conceal(data: &mut [u8], stride: usize, line: usize, good: &[bool], grey: &[u8]) {
    let Some(first) = good.iter().position(|&g| g) else {
        for l in data.chunks_mut(stride).take(good.len()) {
            l[..line].chunks_exact_mut(grey.len()).for_each(|s| s.copy_from_slice(grey));
        }
        return;
    };
    let mut from = first;
    for (y, &g) in good.iter().enumerate() {
        if g {
            from = y;
        } else {
            data.copy_within(from * stride..from * stride + line, y * stride);
        }
    }
}
