//! CineForm (GoPro's wavelet codec, `CFHD`): pictures decoded in safe Rust, after the decoder of the SDK that GoPro published
//! (https://github.com/gopro/cineform-sdk, MIT licence; see NOTICE.md). Y'CbCr 4:2:2 at 10 bits, RGB 4:4:4 and RGBA 4:4:4:4 at 12 bits, at full size or
//! at half size, where the last level of the wavelet is not inverted at all.
//!
//! A sample holds its channels one after the other with their sizes in front; every channel is decoded on a thread of its own, the inverse wavelets
//! by rows on several. Damaged samples are an error with words, never a panic, a hang or an allocation that the sample's size does not justify.
#![forbid(unsafe_code)]
mod codebook;
mod tables;
mod wavelet;

use wavelet::Plane;

/// How the colours are coded.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Y'CbCr 4:2:2.
    Yuv422,
    /// RGB 4:4:4.
    Rgb444,
    /// RGB and alpha 4:4:4:4.
    Rgba4444,
}
/// What a sample says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub kind: Kind,
    /// Bits of the samples that come out: 10 for Y'CbCr, 12 for RGB.
    pub bits: u8,
    /// Two pictures are coded together (a group); the second sample of a group only points back at it.
    pub group: bool,
    /// The sample is the second picture of the group before it, and holds no coefficients.
    pub second: bool,
    /// Lines of two fields.
    pub interlaced: bool,
    /// Y'CbCr of BT.601 rather than BT.709.
    pub bt601: bool,
    /// RGB with black at 16/256 and white at 235/256 of the range (video levels); otherwise full range.
    pub studio: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a sample of CineForm, or one that ends too early.
    Damaged(&'static str),
    /// A sample that is valid but that this decoder does not decode.
    Unsupported(&'static str),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Damaged(s) => write!(f, "damaged CineForm sample: {s}"),
            Error::Unsupported(s) => write!(f, "CineForm: {s} is not decoded"),
        }
    }
}
impl std::error::Error for Error {}

/// A decoded picture: planes of unsigned samples of `bits` bits, in the order Y, Cb, Cr (Cb and Cr half as wide) or R, G, B and A.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub kind: Kind,
    pub bits: u8,
    /// RGB at video levels (see `Info::studio`).
    pub studio: bool,
    pub planes: Vec<Samples>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Samples {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u16>,
}

const SAMPLE: i16 = 1;
const MARKER: i16 = 4;
const LOWPASS_HEADER: u16 = 0x1a4a;
const LOWPASS_BAND: u16 = 0x0f0f;
/// The largest side that the SDK writes.
const MOST: u32 = 32768;

/// The state of the tags read so far, as the SDK's `UpdateCodecState` keeps it.
#[derive(Clone, Debug, Default)]
struct State {
    sample: u16,
    sizes: Vec<u32>,
    channels: u16,
    transform: u16,
    frames: u16,
    wavelets: u16,
    subbands: u16,
    width: u16,
    height: u16,
    display_height: u16,
    format: u16,
    precision: u16,
    flags: u16,
    prescale: [u8; 8],
    colorspace: u16,
    input_format: u16,
    // lowpass band
    lp_w: u16,
    lp_h: u16,
    lp_offset: u16,
    lp_quant: u16,
    lp_depth: u16,
    // highpass band
    band_w: u16,
    band_h: u16,
    band_subband: u16,
    band_encoding: u16,
    band_quant: u16,
    codebook: u16,
    difference: bool,
    // the table of peaks of the next band: where it begins (`CODEC_TAG_PEAK_TABLE_OFFSET_L` and `_H`, from behind the first), above what level
    peak_offset: u32,
    peak_from: usize,
    peak_level: u16,
}

/// Big-endian tag and value pairs.
struct Tags<'a> {
    d: &'a [u8],
    at: usize,
}
impl Tags<'_> {
    fn next(&mut self) -> Result<(i16, u16), Error> {
        let t = self.d.get(self.at..self.at + 4).ok_or(Error::Damaged("it ends inside its tags"))?;
        self.at += 4;
        Ok((i16::from_be_bytes([t[0], t[1]]), u16::from_be_bytes([t[2], t[3]])))
    }
}

/// Applies a tag that is not about coefficients. Ok(false): the tag is not known.
fn update(s: &mut State, t: &mut Tags, tag: i16, value: u16) -> Result<bool, Error> {
    let optional = tag < 0;
    let t16 = tag.unsigned_abs();
    match t16 {
        2 => {
            // the sizes of the channels follow
            let n = value as usize;
            if n == 0 || n > 4 {
                return Err(Error::Damaged("it has more channels than four"));
            }
            s.sizes.clear();
            for _ in 0..n {
                let b = t.d.get(t.at..t.at + 4).ok_or(Error::Damaged("it ends inside its index"))?;
                s.sizes.push(u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
                t.at += 4;
            }
            s.channels = value;
        }
        10 => {
            s.transform = value;
            s.prescale = prescale(s.transform, s.precision);
        }
        11 => s.frames = value,
        12 => s.channels = value,
        13 => s.wavelets = value,
        14 => s.subbands = value,
        15 | 16 | 17 | 69 | 79 | 80 | 81 | 63 | 64 | 65 | 66 | 62 | 22 | 23 | 19 | 86 | 87 | 88 | 92 | 93 | 94 | 95 | 128 => {}
        20 => s.width = value,
        21 => s.height = value,
        68 => s.flags = value,
        70 => {
            s.precision = value;
            s.prescale = prescale(s.transform, s.precision);
        }
        71 => s.input_format = value,
        83 => {
            for i in 0..8 {
                s.prescale[i] = (value >> (14 - 2 * i) & 3) as u8;
            }
        }
        // a table of peaks: values above its level that the band holds elsewhere (`DecodeBandFSM16sNoGapWithPeaks`); without a level there are none
        75 => {
            s.peak_offset = s.peak_offset & !0xffff | value as u32;
            s.peak_from = t.at;
            s.peak_level = 0;
        }
        76 => {
            s.peak_offset = s.peak_offset & 0xffff | (value as u32) << 16;
            s.peak_level = 0;
        }
        74 => {
            s.peak_level = value;
            s.peak_from = s.peak_from.saturating_add(s.peak_offset as usize);
        }
        // (the table itself, after its band: skipped, and the next band has none)
        0x4001 => {
            s.peak_level = 0;
            t.at =
                t.at.checked_add(value as usize * 4)
                    .filter(|a| *a <= t.d.len())
                    .ok_or(Error::Damaged("a table of peaks is longer than the sample"))?;
        }
        84 | 0x4003 => s.format = value,
        85 => s.display_height = value,
        89..=91 => s.colorspace = value,
        25 | 26 | 29..=32 | 43..=46 | 37..=40 | 41 | 42 | 48 | 54 => {}
        52 => s.band_encoding = value,
        27 => s.lp_w = value,
        28 => s.lp_h = value,
        33 => s.lp_offset = value,
        34 => s.lp_quant = value,
        35 => s.lp_depth = value,
        49 => s.band_w = value,
        50 => s.band_h = value,
        51 => s.band_subband = value,
        53 => s.band_quant = value,
        72 => {
            s.codebook = value & 15;
            s.difference = value >> 4 & 1 == 1;
        }
        _ if t16 & 0x4000 != 0 => {
            // a chunk that may be skipped
            let size = if t16 & 0x2000 != 0 { (t16 as usize & 0xff) << 16 | value as usize } else { value as usize };
            t.at = t.at.checked_add(size * 4).filter(|a| *a <= t.d.len()).ok_or(Error::Damaged("a chunk is longer than the sample"))?;
        }
        _ if t16 & 0x2000 != 0 => {
            if t16 & 0xff00 == 0x2300 {
                return Err(Error::Unsupported("an uncompressed sample"));
            }
            // sizes of what follows: its tags are read as they come
        }
        _ => return Ok(optional),
    }
    Ok(true)
}

/// The prescale of every wavelet where the sample has no table of them (`GetTransformPrescale` of `Codec/wavelet.c`).
fn prescale(transform: u16, precision: u16) -> [u8; 8] {
    match (precision, transform) {
        (10, 0) => [0, 2, 0, 0, 0, 0, 0, 0],
        (10, 2) => [0, 0, 0, 0, 2, 0, 0, 0],
        (12, 0) => [0, 2, 2, 0, 0, 0, 0, 0],
        (12, 2) => [0, 0, 0, 2, 2, 2, 0, 0],
        _ => [0; 8],
    }
}

/// The header of a sample and where the first channel starts (its lowpass header marker).
fn header(d: &[u8]) -> Result<(State, usize), Error> {
    let mut s = State { lp_quant: 1, lp_depth: 16, band_quant: 1, band_encoding: 3, ..Default::default() };
    let mut t = Tags { d, at: 0 };
    let (tag, value) = t.next()?;
    if tag != SAMPLE {
        return Err(Error::Damaged("it does not begin with the type of the sample"));
    }
    s.sample = value;
    loop {
        let here = t.at;
        let (tag, value) = t.next()?;
        if tag == MARKER && value == LOWPASS_HEADER {
            return Ok((s, here));
        }
        if tag == 24 || tag == 18 {
            return Ok((s, here));
        }
        if !update(&mut s, &mut t, tag, value)? {
            return Err(Error::Damaged("its header has a tag that the SDK does not know"));
        }
    }
}

fn info_of(s: &State) -> Result<Info, Error> {
    let kind = match (s.format, s.channels) {
        (0 | 1, 3) => Kind::Yuv422,
        (3, 3) | (4, 3) => Kind::Rgb444,
        (4, 4) => Kind::Rgba4444,
        (2, _) => return Err(Error::Unsupported("Bayer (CineForm RAW)")),
        (5, _) => return Err(Error::Unsupported("Y'CbCrA 4:4:4:4")),
        _ => return Err(Error::Damaged("its colours are coded in a way that the SDK does not know")),
    };
    let bits = match kind {
        Kind::Yuv422 => 10,
        _ => 12,
    };
    if s.width == 0 || s.height == 0 || s.width as u32 > MOST || s.height as u32 > MOST {
        return Err(Error::Damaged("its size is out of range"));
    }
    let height = if s.display_height > 0 && s.display_height <= s.height { s.display_height } else { s.height };
    Ok(Info {
        width: s.width as u32,
        height: height as u32,
        kind,
        bits,
        group: s.frames == 2,
        second: false,
        interlaced: s.flags & 1 == 0,
        bt601: s.colorspace & 1 != 0,
        studio: s.colorspace & 4 != 0,
    })
}

/// What a sample is, from its header.
pub fn info(d: &[u8]) -> Result<Info, Error> {
    let (s, _) = header(d)?;
    if s.sample == SECOND {
        return Err(Error::Unsupported("the second picture of a group alone"));
    }
    info_of(&s)
}

/// The sample only stands for the second picture of the group in the sample before it.
pub fn is_second(d: &[u8]) -> bool {
    d.get(..4) == Some(&[0, 1, 0, 1])
}

/// The sample types (`SAMPLE_TYPE_*` of `Codec/codec.h`): the second picture of a group, a group, a picture coded alone.
const SECOND: u16 = 1;
const GROUP: u16 = 2;
const INTRA_FRAME: u16 = 9;

/// How the wavelets of a sample lie: subband → (wavelet, band) (`subband_wavelet_index`, `subband_band_index` of `DecodeSampleIntraFrame` and
/// `DecodeSampleGroup`), the wavelet with the lowpass band, how many times its size every wavelet is, the subbands needed at half size.
struct Layout {
    subbands: &'static [(usize, usize)],
    top: usize,
    size: &'static [usize],
    half: usize,
}
/// Three spatial levels.
const INTRA: Layout = Layout {
    subbands: &[(2, 0), (2, 1), (2, 2), (2, 3), (1, 1), (1, 2), (1, 3), (0, 1), (0, 2), (0, 3)],
    top: 2,
    size: &[4, 2, 1],
    half: 7,
};
/// Two pictures (`TRANSFORM_TYPE_FIELDPLUS`): the frame wavelets 0 and 1, the temporal one 2 (lowpass and highpass of the frames' lowpass bands), a
/// spatial one on its highpass (3), two on its lowpass (4, 5).
const PAIR: Layout = Layout {
    subbands: &[
        (5, 0),
        (5, 1),
        (5, 2),
        (5, 3),
        (4, 1),
        (4, 2),
        (4, 3),
        (3, 0),
        (3, 1),
        (3, 2),
        (3, 3),
        (1, 1),
        (1, 2),
        (1, 3),
        (0, 1),
        (0, 2),
        (0, 3),
    ],
    top: 5,
    size: &[4, 4, 4, 2, 2, 1],
    half: 11,
};

/// The bands of one channel, [wavelet][band].
type Bands = Vec<[Plane; 4]>;

/// A highpass band to decode: where it is and how it is coded.
#[derive(Clone)]
struct Job {
    wav: usize,
    band: usize,
    w: usize,
    h: usize,
    quant: i32,
    codebook: u16,
    difference: bool,
    encoding: u16,
    /// Its coefficients, from the first one on.
    at: usize,
    /// Where its table of peaks begins and the level above which values are taken from it.
    peaks: Option<(usize, i32)>,
}

/// Decodes a band; returns it and the bytes up to the tag after it, its trailer.
fn decode_band(d: &[u8], j: &Job) -> Result<(Plane, usize), Error> {
    let whole = d;
    let (w, h) = (j.w, j.h);
    let book = codebook::book(j.codebook)?;
    let d = d.get(j.at..).ok_or(Error::Damaged("a band begins beyond the sample"))?;
    // (rows lie 16 bytes apart: a band of 12 has 4 zeros after every row, as the encoder's memory had them)
    let pitch = w.next_multiple_of(8);
    let mut p = Plane::new(w, h);
    let used = if j.encoding == 4 {
        // 16-bit values as they are (`DecodeBand16s`), big-endian, row after row
        let src = d.get(..w * h * 2).ok_or(Error::Damaged("a band is cut short"))?;
        for (o, v) in p.v.iter_mut().zip(src.as_chunks::<2>().0) {
            *o = (i16::from_be_bytes(*v) as i32 * j.quant) as i16;
        }
        // (then the code that ends a band, in a word of its own)
        let after = (w * h * 2).next_multiple_of(4);
        after + if d.get(after..after + 4) == Some(&[0, 56, 0, 0]) { 0 } else { 4 }
    } else if j.encoding != 3 {
        return Err(Error::Unsupported("a band coded losslessly"));
    } else if pitch == w {
        codebook::band(book, d, j.quant, &mut p.v)?
    } else {
        let mut flat = vec![0i16; pitch * h];
        let used = codebook::band(book, d, j.quant, &mut flat)?;
        for (to, from) in p.v.chunks_exact_mut(w).zip(flat.chunks_exact(pitch)) {
            to.copy_from_slice(&from[..w]);
        }
        used
    };
    if d.get(used..used + 4) != Some(&[0, 56, 0, 0]) {
        return Err(Error::Damaged("a band does not end where its codes do"));
    }
    if let Some((from, level)) = j.peaks {
        // values beyond the level stand for the next one of the table (16 bits, little-endian as the encoder's memory had them)
        let mut table = whole.get(from..).unwrap_or(&[]).as_chunks::<2>().0.iter();
        for v in p.v.iter_mut().filter(|v| (**v as i32).abs() > level) {
            *v = i16::from_le_bytes(*table.next().ok_or(Error::Damaged("a table of peaks is shorter than its band"))?);
        }
    }
    if j.difference {
        for r in p.v.chunks_exact_mut(w) {
            for x in 1..w {
                r[x] = r[x].wrapping_add(r[x - 1]);
            }
        }
    }
    Ok((p, used))
}

/// Decodes the bands of one channel whose lowpass header marker is at `at` and that is `size` bytes long.
/// Bands whose place and size the sample says (a chunk of `CODEC_TAG_SUBBAND_SIZE` around them) are left for `Job`s, decoded in parallel; the others
/// are decoded on the way.
fn channel(d: &[u8], head: &State, at: usize, size: usize, half: bool, l: &Layout) -> Result<(Bands, Vec<Job>), Error> {
    let end = at.checked_add(size).filter(|e| *e <= d.len()).ok_or(Error::Damaged("a channel is longer than the sample"))?;
    let d = &d[..end];
    let mut s = head.clone();
    let mut t = Tags { d, at };
    let mut c: Bands = vec![Default::default(); l.size.len()];
    let mut done = vec![false; l.subbands.len()];
    let needed = if half { l.half } else { l.subbands.len() };
    let mut lp = (0, 0);
    let mut jobs = vec![];
    // where the chunk that the last size tag announced ends
    let mut chunk = None;
    while t.at < end && !done[..needed].iter().all(|x| *x) {
        let (tag, value) = t.next()?;
        let t16 = tag.unsigned_abs();
        // (the size of a band: `CODEC_TAG_SUBBAND_SIZE`, 24 bits of four bytes)
        if t16 & 0xff00 == 0x2000 {
            chunk = Some(t.at + 4 * ((t16 as usize & 0xff) << 16 | value as usize));
        }
        match tag {
            MARKER if value == LOWPASS_BAND => {
                let (w, h) = (s.lp_w as usize, s.lp_h as usize);
                if w < 3 || h < 3 || w > MOST as usize / 8 || h > MOST as usize / 8 {
                    return Err(Error::Damaged("its lowpass band has an impossible size"));
                }
                let used = lowpass(&d[t.at..], &s, w, h)?;
                t.at += used.0;
                c[l.top][0] = used.1;
                lp = (w, h);
                chunk = None;
                done[0] = true;
            }
            MARKER => {}
            55 if s.band_subband == 255 => {
                // the empty highpass band of the temporal wavelet: nothing but its trailer (`DecodeSampleEmptyBand`)
                chunk = None;
                let (trailer, zero) = t.next()?;
                if trailer != 56 || zero != 0 {
                    return Err(Error::Damaged("an empty band is not empty"));
                }
            }
            55 => {
                let sub = s.band_subband as usize;
                let &(wav, band) =
                    l.subbands.get(sub).filter(|_| sub > 0).ok_or(Error::Damaged("a band has a number that does not exist"))?;
                let (w, h) = (s.band_w as usize, s.band_h as usize);
                // (every band is as large as the lowpass band, or 2 or 4 times: that bounds what is allocated by the size of the sample)
                if lp.0 == 0 || w < 3 || h < 3 || w > lp.0 * l.size[wav] || h > lp.1 * l.size[wav] {
                    return Err(Error::Damaged("a band has an impossible size"));
                }
                if sub >= needed {
                    // (the bands of the largest level come last; none of them is needed)
                    break;
                }
                let job = Job {
                    wav,
                    band,
                    w,
                    h,
                    quant: s.band_quant.max(1) as i32,
                    codebook: s.codebook,
                    difference: s.difference,
                    encoding: s.band_encoding,
                    at: t.at,
                    peaks: (s.peak_level > 0).then_some((s.peak_from, s.peak_level as i32)),
                };
                // a band whose end is known is decoded later, beside others; its chunk ends with its trailer
                match chunk.take().filter(|&e| e > t.at && e <= end && d.get(e - 4..e) == Some(&[0, 56, 0, 0])) {
                    Some(e) => {
                        jobs.push(job);
                        t.at = e;
                    }
                    None => {
                        let (p, used) = decode_band(d, &job)?;
                        t.at += used + 4;
                        c[wav][band] = p;
                    }
                }
                // (the codebook, the difference coding and the encoding are said again for every band)
                s.codebook = 0;
                s.difference = false;
                s.band_encoding = 3;
                done[sub] = true;
            }
            SAMPLE if value == 3 => break,
            24 | 18 => break,
            _ => {
                if !update(&mut s, &mut t, tag, value)? {
                    return Err(Error::Damaged("a channel has a tag that the SDK does not know"));
                }
            }
        }
    }
    if !done[..needed].iter().all(|x| *x) {
        return Err(Error::Damaged("a channel lacks bands"));
    }
    Ok((c, jobs))
}

/// The lowpass band: 16-bit values (`DecodeSampleLowPassBand`). Returns the bytes used, up to the next tag, and the band.
fn lowpass(d: &[u8], s: &State, w: usize, h: usize) -> Result<(usize, Plane), Error> {
    let gop2 = s.frames == 2;
    if s.lp_depth == 16 && w.is_multiple_of(2) {
        // the offset that the SDK adds for its outputs of 10 bits (YU64, v210) and of 16 bits (RG48, b64a)
        let offset = match (s.precision, gop2) {
            (8, false) => 32,
            (8, true) => 64,
            (10, false) => 4,
            (10, true) => 14,
            _ => 0,
        };
        let need = w * h * 2;
        // one colour all over
        if let Some(b) = d.get(..16) {
            let word = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            if word(0) == u32::MAX && word(8) == w as u32 && word(12) == h as u32 {
                let v = (word(4) as i32 as i16 as i32 + offset).min(0x7fff) as i16;
                return Ok((16, Plane { w, h, v: vec![v; w * h] }));
            }
        }
        let src = d.get(..need).ok_or(Error::Damaged("its lowpass band is cut short"))?;
        let v = src.as_chunks::<2>().0.iter().map(|v| (i16::from_be_bytes(*v) as i32 + offset).min(0x7fff) as i16).collect();
        return Ok((need.next_multiple_of(4), Plane { w, h, v }));
    }
    if !matches!(s.lp_depth, 8..=16) {
        return Err(Error::Damaged("its lowpass band has an impossible depth"));
    }
    // bits one after the other, quantised
    let offset = match (s.precision, s.lp_depth, gop2) {
        (_, d, _) if d != 16 => 0,
        (8, _, false) => 32,
        (8, _, true) => 64,
        (10, _, false) => 5,
        (10, _, true) => 10,
        _ => 0,
    };
    let bits = s.lp_depth as usize;
    let need = (w * h * bits).div_ceil(8);
    let src = d.get(..need).ok_or(Error::Damaged("its lowpass band is cut short"))?;
    let mut at = 0usize;
    let (q, off) = (s.lp_quant as i32, s.lp_offset as i32);
    let mut p = Plane::new(w, h);
    for o in p.v.iter_mut() {
        let mut v = 0u32;
        for _ in 0..bits {
            v = v << 1 | (src[at / 8] >> (7 - at % 8) & 1) as u32;
            at += 1;
        }
        *o = (q as i64 * v as i64 + off as i64 + offset as i64).clamp(i16::MIN as i64, i16::MAX as i64) as i16;
    }
    Ok((need.next_multiple_of(4), p))
}

/// Decodes a sample that holds a picture by itself, or the first picture of a group, at full or half size, with up to `threads` threads.
pub fn decode(d: &[u8], half: bool, threads: usize) -> Result<Picture, Error> {
    let mut p = decode_all(d, half, threads, false)?;
    Ok(p.swap_remove(0))
}

/// Decodes both pictures of a group (or the one of a sample coded alone).
pub fn decode_group(d: &[u8], half: bool, threads: usize) -> Result<Vec<Picture>, Error> {
    decode_all(d, half, threads, true)
}

fn decode_all(d: &[u8], half: bool, threads: usize, both: bool) -> Result<Vec<Picture>, Error> {
    let (head, first) = header(d)?;
    let info = info_of(&head)?;
    let layout = match head.sample {
        INTRA_FRAME => &INTRA,
        GROUP => &PAIR,
        SECOND => return Err(Error::Unsupported("the second picture of a group alone")),
        _ => return Err(Error::Damaged("it is a sample of a type that holds no picture")),
    };
    match (head.sample, head.transform, head.wavelets, head.frames) {
        (INTRA_FRAME, 0, 3, 1) | (GROUP, 2, 6, 2) => {}
        _ => return Err(Error::Unsupported("a transform other than three spatial levels, or than two pictures in a group")),
    }
    let n = head.channels as usize;
    if head.sizes.len() != n {
        return Err(Error::Damaged("its index does not have a size for every channel"));
    }
    // where every channel starts: the first after the header, the others behind the one before, after their own few tags
    let mut starts = vec![first];
    for k in 1..n {
        let from = starts[k - 1].checked_add(head.sizes[k - 1] as usize).ok_or(Error::Damaged("its index is wrong"))?;
        let mut t = Tags { d, at: from };
        let at = loop {
            let here = t.at;
            let (tag, value) = t.next()?;
            if tag == MARKER && value == LOWPASS_HEADER {
                break here;
            }
            if t.at - from > 256 {
                return Err(Error::Damaged("a channel does not begin where the index says"));
            }
        };
        starts.push(at);
    }
    let pictures = if both && head.sample == GROUP { 2 } else { 1 };
    // (threads for the inverse wavelets of a channel as it is large: luma of 4:2:2 has as many samples as both colours)
    let weight = |k: usize| if info.kind == Kind::Yuv422 && k == 0 { 2 } else { 1 };
    let all: usize = (0..n).map(weight).sum();
    let per = |k: usize| (threads * weight(k) / all.max(1)).max(1);
    let threads = threads.max(1);
    // the tags of every channel, and its bands that cannot wait
    let scanned: Vec<Result<(Bands, Vec<Job>), Error>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..n)
            .map(|k| {
                let (head, start, size) = (&head, starts[k], head.sizes[k] as usize);
                s.spawn(move || channel(d, head, start, size, half, layout))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(Err(Error::Damaged("a channel could not be decoded")))).collect()
    });
    let mut bands = vec![];
    let mut jobs = vec![];
    for (k, r) in scanned.into_iter().enumerate() {
        let (b, j) = r?;
        bands.push(b);
        jobs.extend(j.into_iter().map(|j| (k, j)));
    }
    // the other bands on every thread, the largest first
    jobs.sort_by_key(|(_, j)| std::cmp::Reverse(j.w * j.h));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let decoded: Vec<Vec<(usize, usize, usize, Result<Plane, Error>)>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads.min(jobs.len()))
            .map(|_| {
                let (jobs, next) = (&jobs, &next);
                s.spawn(move || {
                    let mut out = vec![];
                    while let Some((k, j)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        out.push((*k, j.wav, j.band, decode_band(d, j).map(|x| x.0)));
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    let mut got = 0;
    for (k, wav, band, p) in decoded.into_iter().flatten() {
        bands[k][wav][band] = p?;
        got += 1;
    }
    if got != jobs.len() {
        return Err(Error::Damaged("a band could not be decoded"));
    }
    let results: Vec<Result<Vec<Samples>, Error>> = std::thread::scope(|s| {
        let handles: Vec<_> = bands
            .into_iter()
            .enumerate()
            .map(|(k, c)| {
                let (head, info) = (&head, &info);
                let per = per(k);
                s.spawn(move || rebuild(c, head, half, per, info, k, pictures))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(Err(Error::Damaged("a channel could not be decoded")))).collect()
    });
    let mut channels = vec![];
    for r in results {
        channels.push(r?);
    }
    let (width, height) = if half { (info.width.div_ceil(2), info.height.div_ceil(2)) } else { (info.width, info.height) };
    let mut out = vec![];
    for k in 0..pictures {
        let mut planes: Vec<Samples> =
            channels.iter_mut().map(|c| std::mem::replace(&mut c[k], Samples { width: 0, height: 0, data: vec![] })).collect();
        // the order of the outputs: CineForm keeps Y Cr Cb and G R B A
        match info.kind {
            Kind::Yuv422 => planes.swap(1, 2),
            _ => planes.swap(0, 1),
        }
        out.push(Picture { width, height, kind: info.kind, bits: info.bits, studio: info.studio && info.kind != Kind::Yuv422, planes });
    }
    Ok(out)
}

/// How a level is inverted (`TransformInverseSpatialQuantLowpass` of `Codec/wavelet.c`): with prescale 1 nothing is halved horizontally, with more it
/// is doubled where the samples have 10 bits or more.
fn lowpass_scale(prescale: u8, precision: u16) -> u8 {
    match prescale {
        0 => 0,
        1 => 1,
        _ if precision >= 10 => 2,
        _ => 1,
    }
}

/// Inverts the wavelets of a channel and makes samples of the first picture, or of both of a group.
fn rebuild(
    mut c: Bands,
    head: &State,
    half: bool,
    threads: usize,
    info: &Info,
    index: usize,
    pictures: usize,
) -> Result<Vec<Samples>, Error> {
    let same = |b: &[Plane; 4], from: usize| b[from..].iter().all(|p| p.w == b[3].w && p.h == b[3].h);
    let invert = |b: &[Plane; 4], scale: u8, shifted: bool| -> Result<Plane, Error> {
        if !same(b, 0) {
            return Err(Error::Damaged("the bands of a level have different sizes"));
        }
        Ok(wavelet::invert(&b[0], &b[1], &b[2], &b[3], scale, shifted, threads))
    };
    let p = &head.prescale;
    let fit =
        |a: &Plane, b: &Plane| if (a.w, a.h) == (b.w, b.h) { Ok(()) } else { Err(Error::Damaged("the levels do not fit each other")) };
    // the lowpass bands of the frame wavelets
    let frames: Vec<Plane> = if c.len() == 3 {
        let l1 = invert(&c[2], lowpass_scale(p[2], head.precision), false)?;
        fit(&l1, &c[1][1])?;
        c[1][0] = l1;
        vec![invert(&c[1], lowpass_scale(p[1], head.precision), false)?]
    } else {
        // (a level of four without prescale is inverted by `InvertSpatialQuantOverflowProtected16s`)
        let l4 = invert(&c[5], lowpass_scale(p[5], head.precision), p[5] == 0)?;
        fit(&l4, &c[4][1])?;
        c[4][0] = l4;
        let low = invert(&c[4], lowpass_scale(p[4], head.precision), false)?;
        // (`TransformInverseSpatialQuantHighpass`: its prescale halves, keeps or doubles as it is 0, 1 or 3, or 2)
        let s3 = if head.precision >= 10 { p[3] } else { 0 };
        let high = invert(
            &c[3],
            match s3 {
                0 => 0,
                2 => 2,
                _ => 1,
            },
            s3 == 0,
        )?;
        fit(&low, &high)?;
        // the temporal inverse (`InvertTemporalQuant16s`): the first picture is the difference, the second the sum, both halved
        let sat = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let f0 = low.v.iter().zip(&high.v).map(|(&l, &h)| sat((l as i32 - h as i32) >> 1)).collect();
        // (8 bits: a dither of the second, as the SDK has it)
        let w = low.w;
        let dither = |i: usize| if head.precision == 8 { ((i % w + i / w) & 1) as i32 } else { 0 };
        let f1 = low.v.iter().zip(&high.v).enumerate().map(|(i, (&l, &h))| sat((l as i32 + h as i32 + dither(i)) >> 1)).collect();
        vec![Plane { w: low.w, h: low.h, v: f0 }, Plane { w: low.w, h: low.h, v: f1 }]
    };
    let alpha = index == 3;
    let max = (1i32 << info.bits) - 1;
    let (pw, ph) = if index > 0 && info.kind == Kind::Yuv422 {
        (info.width as usize / 2, info.height as usize)
    } else {
        (info.width as usize, info.height as usize)
    };
    let mut out = vec![];
    for (k, l0) in frames.into_iter().enumerate().take(pictures) {
        let mut data;
        if half {
            let (pw, ph) = (pw.div_ceil(2), ph.div_ceil(2));
            if l0.w < pw || l0.h < ph {
                return Err(Error::Damaged("its bands are smaller than its picture"));
            }
            data = Vec::with_capacity(pw * ph);
            for y in 0..ph {
                // (the SDK truncates)
                data.extend(l0.row(y)[..pw].iter().map(|&v| finish(v as i32 >> 2, alpha, max)));
            }
            out.push(Samples { width: pw, height: ph, data });
            continue;
        }
        fit(&l0, &c[k][1])?;
        c[k][0] = l0;
        let b = &c[k];
        if !same(b, 0) {
            return Err(Error::Damaged("the bands of a level have different sizes"));
        }
        if 2 * b[0].w < pw || 2 * b[0].h < ph {
            return Err(Error::Damaged("its bands are smaller than its picture"));
        }
        // (the last level always halves: `InvertSpatialTopRow10bit16s` and the like); of an interlaced picture it holds the fields
        // (alpha apart: the samples of the other planes are clamped and nothing else)
        let clamp = |v: i16| (v as i32).clamp(0, max) as u16;
        let expand = |v: i16| finish(v as i32, true, max);
        data = match (info.interlaced, alpha) {
            (true, false) => wavelet::invert_fields_into(&b[0], &b[1], &b[2], &b[3], pw, ph, threads, clamp),
            (true, true) => wavelet::invert_fields_into(&b[0], &b[1], &b[2], &b[3], pw, ph, threads, expand),
            (false, false) => wavelet::invert_into(&b[0], &b[1], &b[2], &b[3], pw, ph, threads, clamp),
            (false, true) => wavelet::invert_into(&b[0], &b[1], &b[2], &b[3], pw, ph, threads, expand),
        };
        out.push(Samples { width: pw, height: ph, data });
    }
    Ok(out)
}

/// A sample as it comes out: alpha expanded from how it is coded (`alphacompandDCoffset`, `alphacompandGain` of `Codec/codec.h`), all clamped.
#[inline(always)]
fn finish(v: i32, alpha: bool, max: i32) -> u16 {
    // (in 64 bits: the SDK's 32 overflow for codes that no encoder makes)
    let v = if alpha { ((((v as i64 - 256) << 3) * 9400) >> 16) as i32 } else { v };
    v.clamp(0, max) as u16
}
