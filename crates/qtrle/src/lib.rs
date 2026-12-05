//! A decoder of QuickTime Animation ('rle '), written from public documents and measured from outside on files of Apple's QuickTime:
//!
//! - The coding: M. Melanson, "Description of the Apple Quicktime Animation (RLE) Format", v0.3 (2004), and the MultimediaWiki page "Apple
//!   QuickTime RLE": a sample begins with four bytes of its size and two of a header; with header bit 0x0008 there follow the first line and the
//!   number of lines (each followed by two bytes nobody knows); a sample shorter than 8 bytes changes nothing. A line is a skip byte (one more than
//!   what is skipped; 0 ends the sample) and codes: 0 another skip byte, -1 the end of the line, n > 0 n units that follow, n < -1 one unit -n
//!   times. A unit is 4 bytes of 8 numbers of 4 bits or 4 numbers of 8, one pixel of 16 bits (xrrrrrgg gggbbbbb), 24 (r, g, b) or 32 (a, r, g, b).
//! - What those leave open, measured on the Apple files of fate-suite.ffmpeg.org/qtrle against another program's decoding (`tests.rs`): a skip
//!   counts units, not pixels (16 pixels of 2 bits, 8 of 4, 4 of 8); 2 bits are 16 pixels in a unit of 4 bytes; 1 bit is coded otherwise: pairs of
//!   a byte that skips (its highest bit goes to the next line, the first one to the first line, and begins it; the other bits are units of 16 pixels
//!   to skip) and a code (0 nothing, n > 0 n units of 2 bytes, n < 0 one unit -n times), until the sample ends.
//! - Depth, colour table ID and the table that may follow it: Apple, QuickTime File Format Specification (2001-03-01), "Video Sample
//!   Description" (1, 2, 4, 8, 16, 24, 32: colours; 34, 36, 40: 2, 4 and 8 bits of grey; ID -1: the standard table of the depth; ID 0: the table
//!   follows) and "Color Table Atoms" (seed, flags, size - 1, entries of four 16-bit numbers).
//! - Tables that a file names and does not carry: Apple, Inside Macintosh: Imaging With QuickDraw (1994), as `palette` says beside each.
#![forbid(unsafe_code)]
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// What the file asks for cannot be shown here.
    Unsupported(String),
    /// The data ends before what it says, or says what cannot be.
    Damaged(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported(s) => write!(f, "{s}"),
            Error::Damaged(s) => write!(f, "damaged QuickTime Animation: {s}"),
        }
    }
}
impl std::error::Error for Error {}
type R<T> = Result<T, Error>;
fn damaged<T>(s: impl Into<String>) -> R<T> {
    Err(Error::Damaged(s.into()))
}

/// Red, green and blue of every number.
pub type Palette = [[u8; 3]; 256];
/// What the sample description says: depth and colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    /// As the file says it: 1 to 32, or 33 to 40 for grey.
    pub depth: u16,
    /// The colours of numbers (1 to 8 bits); None for 16, 24 and 32 bits.
    pub palette: Option<Arc<Palette>>,
}
impl Format {
    /// What the demuxer hands on: depth (2 bytes), colour table ID (2), and the table that follows an ID of 0, as the sample description has them.
    pub fn record(depth: u16, id: i16, table: &[u8]) -> Vec<u8> {
        [&depth.to_be_bytes()[..], &id.to_be_bytes(), table].concat()
    }
    pub fn of(record: &[u8]) -> R<Format> {
        let [d0, d1, i0, i1, table @ ..] = record else { return damaged("the sample description has no depth") };
        let (depth, id) = (u16::from_be_bytes([*d0, *d1]), i16::from_be_bytes([*i0, *i1]));
        Ok(Format { depth, palette: palette(depth, id, table)?.map(Arc::new) })
    }
    /// Bits of a pixel.
    pub fn bits(&self) -> u32 {
        bits(self.depth).unwrap_or(0)
    }
}
fn bits(depth: u16) -> Option<u32> {
    match depth {
        1 | 2 | 4 | 8 | 16 | 24 | 32 => Some(depth as u32),
        33 | 34 | 36 | 40 => Some(depth as u32 - 32),
        _ => None,
    }
}
/// The eight colours of basic QuickDraw, which the 'clut' resource 127 holds (Inside Macintosh: Imaging With QuickDraw, 4-105), with the values that
/// Table 4-4 ("The colors defined by the global variable QDColors", 4-71) gives them: black, yellow, magenta, red, cyan, green, blue, white.
const QD_COLORS: [[u16; 3]; 8] = [
    [0x0000, 0x0000, 0x0000],
    [0xFC00, 0xF37D, 0x052F],
    [0xF2D7, 0x0856, 0x84EC],
    [0xDD6B, 0x08C2, 0x06A2],
    [0x0241, 0xAB54, 0xEAFF],
    [0x0000, 0x64AF, 0x11B0],
    [0x0000, 0x0000, 0xD400],
    [0xFFFF, 0xFFFF, 0xFFFF],
];
/// A component of 16 bits as 8, the nearest.
fn eight(v: u16) -> u8 {
    ((v as u32 * 255 + 32767) / 65535) as u8
}
/// Black, greys and white, evenly between (Inside Macintosh: Imaging With QuickDraw, Table 4-5, 4-92: the grey tables 32 + n for n bits), 0 white and
/// the highest number black, as in a bit image ("If a bit's value is 0, its screen pixel is white; if the bit's value is 1, it is black", 2-9,
/// "Bitmaps"). What lies beyond the numbers of n bits is black.
fn greys(n: u32) -> Palette {
    let top = (1u32 << n) - 1;
    std::array::from_fn(|i| if i as u32 <= top { [(255 * (top - i as u32) / top) as u8; 3] } else { [0; 3] })
}
/// The colours of a sample description's numbers.
fn palette(depth: u16, id: i16, table: &[u8]) -> R<Option<Palette>> {
    let Some(n) = bits(depth) else { return Err(Error::Unsupported(format!("QuickTime Animation of depth {depth} is not read"))) };
    if n > 8 {
        return Ok(None);
    }
    if id == 0 {
        return inline(table).map(Some);
    }
    // the tables of the system: the grey ones of 32 + n bits and the colour ones of n bits (4-92, 4-93, 4-105); -1 is the one of the depth
    let grey = depth > 32;
    match id {
        -1 if grey => Ok(Some(greys(n))),
        33 | 34 | 36 | 40 if id as u32 - 32 == n => Ok(Some(greys(n))),
        // (the colour table of 1 bit is black and white)
        -1 | 1 if n == 1 => Ok(Some(greys(1))),
        127 => Ok(Some(std::array::from_fn(|i| QD_COLORS.get(i).map_or([0; 3], |c| c.map(eight))))),
        _ => Err(Error::Unsupported(format!(
            "QuickTime Animation of {n} bits in the colours of the standard Macintosh colour table {id} is not read: the file does not carry them"
        ))),
    }
}
/// A table as the sample description carries it ("Color Table Atoms"; Inside Macintosh: Imaging With QuickDraw, 4-104: flags 0x8000 for a table of
/// a device, whose entries lie in their order, 0 for a table of a pixel map, whose entries say their numbers). Numbers that it does not name are
/// black.
fn inline(t: &[u8]) -> R<Palette> {
    let Some(head) = t.get(..8) else { return damaged("the colour table of the sample description is cut short") };
    let (flags, n) = (u16::from_be_bytes([head[4], head[5]]), u16::from_be_bytes([head[6], head[7]]) as usize + 1);
    if n > 256 {
        return damaged(format!("a colour table of {n} colours"));
    }
    let Some(e) = t.get(8..8 + n * 8) else { return damaged("the colour table of the sample description is cut short") };
    let e = e.as_chunks::<8>().0;
    let values: Vec<usize> = e.iter().map(|c| u16::from_be_bytes([c[0], c[1]]) as usize).collect();
    // (a table that says the same number twice, or one beyond 255, lies in its order)
    let mut seen = [false; 256];
    let by_value = flags & 0x8000 == 0 && values.iter().all(|v| *v < 256 && !std::mem::replace(&mut seen[*v], true));
    let mut p = [[0; 3]; 256];
    for (k, c) in e.iter().enumerate() {
        let at = if by_value { values[k] } else { k };
        p[at] = [0, 1, 2].map(|i| eight(u16::from_be_bytes([c[2 + i * 2], c[3 + i * 2]])));
    }
    Ok(p)
}

/// A picture as the samples made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Bits of a pixel: 1, 2, 4 or 8 (numbers of the palette, a byte each), 16, 24 or 32 (as stored: xrrrrrgg gggbbbbb; r, g, b; a, r, g, b).
    pub bits: u32,
    /// Bytes of a line: units of numbers go to the end of their last unit.
    stride: usize,
    data: Vec<u8>,
}
impl Picture {
    /// A line of it, as many pixels as the picture is wide.
    pub fn line(&self, y: usize) -> &[u8] {
        &self.data[y * self.stride..][..self.width * self.bytes()]
    }
    fn bytes(&self) -> usize {
        (self.bits as usize / 8).max(1)
    }
    /// A line as blue, green, red and alpha of 8 bits. Alpha is that of 32 bits as it is stored (not multiplied); 255 for the others. 5 bits are
    /// made 8 by the nearest value.
    pub fn bgra(&self, y: usize, palette: Option<&Palette>, out: &mut [u8]) {
        let l = self.line(y);
        let out = &mut out[..self.width * 4];
        match self.bits {
            16 => {
                let five = |v: u16| ((v as u32 * 255 + 15) / 31) as u8;
                for (o, c) in out.as_chunks_mut::<4>().0.iter_mut().zip(l.as_chunks::<2>().0) {
                    let v = u16::from_be_bytes(*c);
                    *o = [five(v & 31), five(v >> 5 & 31), five(v >> 10 & 31), 255];
                }
            }
            24 => {
                for (o, c) in out.as_chunks_mut::<4>().0.iter_mut().zip(l.as_chunks::<3>().0) {
                    *o = [c[2], c[1], c[0], 255];
                }
            }
            32 => {
                for (o, c) in out.as_chunks_mut::<4>().0.iter_mut().zip(l.as_chunks::<4>().0) {
                    *o = [c[3], c[2], c[1], c[0]];
                }
            }
            _ => {
                for (o, n) in out.as_chunks_mut::<4>().0.iter_mut().zip(l) {
                    let [r, g, b] = palette.map_or([0; 3], |p| p[*n as usize]);
                    *o = [b, g, r, 255];
                }
            }
        }
    }
}

/// Pictures larger than this are refused before anything is allocated (8192 x 8192).
pub const MOST: usize = 1 << 26;
/// A stream of samples, each against the picture before.
pub struct Decoder {
    picture: Arc<Picture>,
    /// Pixels and bytes of a unit.
    group: usize,
    unit: usize,
}
impl Decoder {
    /// Of the size of the sample description; `depth` as it says it. The picture before the first sample is all 0.
    pub fn new(width: u32, height: u32, depth: u16) -> R<Decoder> {
        let Some(bits) = bits(depth) else { return Err(Error::Unsupported(format!("QuickTime Animation of depth {depth} is not read"))) };
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || w > 1 << 16 || h > 1 << 16 || w * h > MOST {
            return Err(Error::Unsupported(format!("QuickTime Animation of {width} x {height} is not read")));
        }
        let (group, unit) = match bits {
            1 => (16, 2),
            2 => (16, 4),
            4 => (8, 4),
            8 => (4, 4),
            b => (1, b as usize / 8),
        };
        let stride = if bits <= 8 { w.next_multiple_of(group) } else { w * unit };
        let picture = Arc::new(Picture { width: w, height: h, bits, stride, data: vec![0; stride * h] });
        Ok(Decoder { picture, group, unit })
    }
    /// The picture as the last sample left it. (It is copied only when the next sample changes it while this one is still held.)
    pub fn picture(&self) -> Arc<Picture> {
        self.picture.clone()
    }
    /// The next sample: what it does not touch stays as it was. A damaged one may have changed some lines before what is wrong in it.
    pub fn decode(&mut self, d: &[u8]) -> R<()> {
        // (Melanson: a sample of less than 8 bytes is the picture before)
        if d.len() < 8 {
            return Ok(());
        }
        let (group, unit) = (self.group, self.unit);
        let p = Arc::make_mut(&mut self.picture);
        let mut r = Bytes { d, at: 4 };
        let header = r.u16()?;
        let (start, lines) = match header & 8 {
            0 => (0, p.height),
            _ => {
                let start = r.u16()? as usize;
                r.u16()?;
                let n = r.u16()? as usize;
                r.u16()?;
                (start, n)
            }
        };
        if start + lines > p.height {
            return damaged(format!("lines {start} to {} of a picture of {}", start + lines, p.height));
        }
        if p.bits == 1 {
            return mono(p, &mut r, start, start + lines);
        }
        for y in start..start + lines {
            let skip = r.u8()?;
            if skip == 0 {
                break;
            }
            let mut x = (skip as usize - 1) * group;
            loop {
                match r.u8()? as i8 {
                    0 => match r.u8()? {
                        0 => return damaged(format!("a skip of -1 in line {y}")),
                        s => x += (s as usize - 1) * group,
                    },
                    -1 => break,
                    n if n > 0 => {
                        let n = n as usize;
                        put(p, y, x, r.take(n * unit)?, 1)?;
                        x += n * group;
                    }
                    n => {
                        let n = n.unsigned_abs() as usize;
                        put(p, y, x, r.take(unit)?, n)?;
                        x += n * group;
                    }
                }
            }
        }
        Ok(())
    }
}
/// 1 bit: pairs of a byte that skips and a code, until the sample ends.
fn mono(p: &mut Picture, r: &mut Bytes, start: usize, end: usize) -> R<()> {
    let mut y = None;
    let mut x = 0;
    while r.at < r.d.len() {
        let (k, code) = (r.u8()?, r.u8()? as i8);
        if k & 0x80 != 0 {
            y = Some(y.map_or(start, |y| y + 1));
            x = (k & 0x7f) as usize * 16;
        } else {
            x += k as usize * 16;
        }
        if code == 0 {
            continue;
        }
        let Some(at) = y.filter(|y| *y < end) else { return damaged("pixels of 1 bit outside the lines of the sample") };
        let n = code.unsigned_abs() as usize;
        if code > 0 {
            put(p, at, x, r.take(n * 2)?, 1)?;
        } else {
            put(p, at, x, r.take(2)?, n)?;
        }
        x += n * 16;
    }
    Ok(())
}
/// Units at pixel `x` of line `y`, `times` times each.
fn put(p: &mut Picture, y: usize, x: usize, units: &[u8], times: usize) -> R<()> {
    let bits = p.bits as usize;
    let line = &mut p.data[y * p.stride..][..p.stride];
    if bits >= 16 {
        let (at, n) = (x * (bits / 8), units.len() * times);
        let Some(to) = line.get_mut(at..at + n) else { return damaged(format!("pixels beyond the end of line {y}")) };
        if times == 1 {
            to.copy_from_slice(units);
        } else {
            to.chunks_exact_mut(units.len()).for_each(|c| c.copy_from_slice(units));
        }
        return Ok(());
    }
    let per = 8 / bits;
    let n = units.len() * per;
    let Some(to) = line.get_mut(x..x + n * times) else { return damaged(format!("pixels beyond the end of line {y}")) };
    let mask = u8::MAX >> (8 - bits);
    for (i, o) in to[..n].iter_mut().enumerate() {
        *o = units[i / per] >> (8 - bits - i % per * bits) & mask;
    }
    for k in 1..times {
        to.copy_within(..n, k * n);
    }
    Ok(())
}
struct Bytes<'a> {
    d: &'a [u8],
    at: usize,
}
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let Some(b) = self.d.get(self.at..self.at + n) else { return damaged("the sample ends before its lines") };
        self.at += n;
        Ok(b)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> R<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
}
#[doc(hidden)]
pub mod made;
#[cfg(test)]
mod tests;
