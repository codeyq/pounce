//! A decoder of FFV1, written from RFC 9043 (versions 0, 1 and 3; range and Golomb Rice coding; Y'CbCr with or without chroma and
//! transparency, RGB by the JPEG 2000 RCT; 8 to 16 bits; slices). Sections are named beside what they make.
#![forbid(unsafe_code)]

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// What the bitstream says is not of the versions or values this decoder knows.
    Unsupported(String),
    /// The data ends before what it says, or says what cannot be.
    Damaged(&'static str),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported(s) => write!(f, "FFV1: {s} is not supported"),
            Error::Damaged(s) => write!(f, "damaged FFV1 frame: {s}"),
        }
    }
}
impl std::error::Error for Error {}
type R<T> = Result<T, Error>;

/// 3.8.1.5, Figure 24: the default state transition table.
const DEFAULT_TRANSITION: [u8; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46,
    47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 75, 76, 77, 78,
    79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 107, 108,
    109, 110, 111, 112, 113, 114, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 133,
    134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 152, 153, 154, 155, 156, 157, 158, 159,
    160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185,
    186, 187, 188, 189, 190, 190, 191, 192, 194, 194, 195, 196, 197, 198, 199, 200, 201, 202, 202, 204, 205, 206, 207, 208, 209, 209, 210,
    211, 212, 213, 215, 215, 216, 217, 218, 219, 220, 220, 222, 223, 224, 225, 226, 227, 227, 229, 229, 230, 231, 232, 234, 234, 235, 236,
    237, 238, 239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 248, 0, 0, 0, 0, 0, 0, 0,
];
/// 3.8.2.2.1.
const LOG2_RUN: [u8; 41] = [
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
    24,
];
const CONTEXT_SIZE: usize = 32;

/// The tables of the state transitions (3.8.1.4, Figures 22 and 23).
#[derive(Clone)]
struct Transitions {
    one: [u8; 256],
    zero: [u8; 256],
}
impl Transitions {
    fn new(delta: &[i32; 256]) -> Transitions {
        let mut one = [0u8; 256];
        for i in 0..256 {
            one[i] = (DEFAULT_TRANSITION[i] as i32 + delta[i]).clamp(0, 255) as u8;
        }
        let mut zero = [0u8; 256];
        for i in 1..256 {
            zero[i] = (256 - one[256 - i] as i32).clamp(0, 255) as u8;
        }
        Transitions { one, zero }
    }
}

/// The range decoder of 3.8.1.1 (Figures 18 to 20), in closed mode: bytes beyond the end are read as 0.
struct Rac<'a> {
    b: &'a [u8],
    pos: usize,
    low: u32,
    range: u32,
    end: bool,
}
impl<'a> Rac<'a> {
    fn new(b: &'a [u8]) -> Rac<'a> {
        let byte = |i: usize| b.get(i).copied().unwrap_or(0) as u32;
        let mut r = Rac { b, pos: 2, low: byte(0) << 8 | byte(1), range: 0xff00, end: false };
        if r.low >= r.range {
            r.low = r.range;
            r.end = true;
        }
        r
    }
    fn refill(&mut self) {
        if self.range < 256 {
            self.range <<= 8;
            self.low <<= 8;
            if !self.end {
                self.low += self.b.get(self.pos).copied().unwrap_or(0) as u32;
                self.pos += 1;
                if self.pos >= self.b.len() {
                    self.end = true;
                }
            }
        }
    }
    fn bit(&mut self, state: &mut u8, t: &Transitions) -> bool {
        let off = (self.range * *state as u32) >> 8;
        self.range -= off;
        if self.low < self.range {
            *state = t.zero[*state as usize];
            self.refill();
            false
        } else {
            self.low -= self.range;
            *state = t.one[*state as usize];
            self.range = off;
            self.refill();
            true
        }
    }
    /// 3.8.1.2, Figure 21.
    fn symbol(&mut self, s: &mut [u8; CONTEXT_SIZE], signed: bool, t: &Transitions) -> i32 {
        if self.bit(&mut s[0], t) {
            return 0;
        }
        let mut e = 0usize;
        while self.bit(&mut s[1 + e.min(9)], t) {
            e += 1;
            if e > 31 {
                return 0;
            }
        }
        let mut a: i64 = 1;
        for i in (0..e).rev() {
            a = a * 2 + self.bit(&mut s[22 + i.min(9)], t) as i64;
        }
        let a = a.min(i32::MAX as i64) as i32;
        if signed && self.bit(&mut s[11 + e.min(10)], t) { -a } else { a }
    }
}
/// A Golomb Rice reader (3.8.2), the first bit the highest.
struct Bits<'a> {
    b: &'a [u8],
    pos: usize,
}
impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        let v = self.b.get(self.pos >> 3).map_or(0, |x| x >> (7 - (self.pos & 7)) & 1);
        self.pos += 1;
        v as u32
    }
    fn get(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |a, _| a << 1 | self.bit())
    }
    /// Figure 26.
    fn ur_golomb(&mut self, k: u32, bits: u32) -> u32 {
        for prefix in 0..12 {
            if self.bit() == 1 {
                return self.get(k) + (prefix << k);
            }
        }
        self.get(bits) + 11
    }
    /// Figure 27.
    fn sr_golomb(&mut self, k: u32, bits: u32) -> i32 {
        let v = self.ur_golomb(k, bits);
        if v & 1 == 1 { -((v >> 1) as i32) - 1 } else { (v >> 1) as i32 }
    }
}
/// 3.8.2.4 and 3.8.2.5: the state of a context in Golomb Rice mode.
#[derive(Copy, Clone)]
struct Vlc {
    drift: i32,
    error_sum: i32,
    bias: i32,
    count: i32,
}
impl Default for Vlc {
    fn default() -> Vlc {
        Vlc { drift: 0, error_sum: 4, bias: 0, count: 1 }
    }
}
fn sign_extend(v: i32, bits: u32) -> i32 {
    let neg = 1i32 << (bits - 1);
    let mask = neg - 1;
    let o = v & mask;
    if v & neg != 0 { o - neg } else { o }
}

/// Parameters (4.2) and the quantization table sets (4.1).
#[derive(Clone)]
pub struct Parameters {
    pub version: u32,
    pub micro_version: u32,
    pub coder_type: u32,
    t: Transitions,
    /// 0 Y'CbCr, 1 RGB by the JPEG 2000 RCT.
    pub colorspace: u32,
    pub bits: u32,
    pub chroma_planes: bool,
    pub log2_h: u32,
    pub log2_v: u32,
    pub extra_plane: bool,
    pub num_h_slices: u32,
    pub num_v_slices: u32,
    quant: Vec<[[i32; 256]; 5]>,
    context_count: Vec<usize>,
    initial: Vec<Vec<[u8; CONTEXT_SIZE]>>,
    pub ec: u32,
    pub intra: u32,
}
fn ur(c: &mut Rac, s: &mut [u8; CONTEXT_SIZE], t: &Transitions) -> u32 {
    c.symbol(s, false, t).max(0) as u32
}
impl Parameters {
    /// Figure 28, with the states of its own.
    fn read(c: &mut Rac, configuration: bool) -> R<Parameters> {
        let t0 = Transitions::new(&[0; 256]);
        let mut s = [128u8; CONTEXT_SIZE];
        let version = ur(c, &mut s, &t0);
        if !matches!(version, 0 | 1 | 3) {
            return Err(Error::Unsupported(format!("version {version}")));
        }
        if version >= 3 && !configuration {
            return Err(Error::Damaged("version 3 without a configuration record"));
        }
        let micro_version = if version >= 3 { ur(c, &mut s, &t0) } else { 0 };
        let coder_type = ur(c, &mut s, &t0);
        if coder_type > 2 {
            return Err(Error::Unsupported(format!("coder type {coder_type}")));
        }
        let mut delta = [0i32; 256];
        if coder_type > 1 {
            for d in delta.iter_mut().skip(1) {
                *d = c.symbol(&mut s, true, &t0);
            }
        }
        let colorspace = ur(c, &mut s, &t0);
        if colorspace > 1 {
            return Err(Error::Unsupported(format!("colour space {colorspace}")));
        }
        let bits = if version >= 1 { ur(c, &mut s, &t0) } else { 8 };
        let bits = if bits == 0 { 8 } else { bits };
        if !(1..=16).contains(&bits) {
            return Err(Error::Unsupported(format!("{bits} bits")));
        }
        let chroma_planes = c.bit(&mut s[0], &t0);
        if colorspace == 1 && !chroma_planes {
            return Err(Error::Damaged("RGB without colours"));
        }
        let (log2_h, log2_v) = (ur(c, &mut s, &t0), ur(c, &mut s, &t0));
        if log2_h > 4 || log2_v > 4 {
            return Err(Error::Damaged("chroma subsampling"));
        }
        let extra_plane = c.bit(&mut s[0], &t0);
        let (mut num_h_slices, mut num_v_slices, mut sets) = (1, 1, 1);
        if version >= 3 {
            num_h_slices = ur(c, &mut s, &t0) + 1;
            num_v_slices = ur(c, &mut s, &t0) + 1;
            sets = ur(c, &mut s, &t0);
        }
        if !(1..=8).contains(&sets) || num_h_slices > 1024 || num_v_slices > 1024 {
            return Err(Error::Damaged("tables or slices"));
        }
        let mut quant = vec![];
        let mut context_count = vec![];
        for _ in 0..sets {
            // 4.1: QuantizationTableSet
            let mut set = [[0i32; 256]; 5];
            let mut scale = 1i64;
            for table in set.iter_mut() {
                // a table has states of its own (4.1 says the set: what ffmpeg writes ends exactly with states for each table, not so)
                let mut qs = [128u8; CONTEXT_SIZE];
                let mut v = 0i32;
                let mut k = 0usize;
                while k < 128 {
                    // (a run beyond the half is written over by the other half, as the pseudocode does)
                    let len = ur(c, &mut qs, &t0) as usize + 1;
                    for _ in 0..len.min(128 - k) {
                        table[k] = (scale * v as i64) as i32;
                        k += 1;
                    }
                    v += 1;
                }
                for k in 1..128 {
                    table[256 - k] = -table[k];
                }
                table[128] = -table[127];
                scale *= 2 * v as i64 - 1;
                if scale > 1 << 20 {
                    return Err(Error::Damaged("quantization table"));
                }
            }
            let n = ((scale + 1) / 2) as usize;
            if n > 32768 {
                return Err(Error::Damaged("contexts"));
            }
            quant.push(set);
            context_count.push(n);
        }
        let mut initial: Vec<Vec<[u8; CONTEXT_SIZE]>> = context_count.iter().map(|n| vec![[128u8; CONTEXT_SIZE]; *n]).collect();
        let (mut ec, mut intra) = (0, 0);
        if version >= 3 {
            for (i, init) in initial.iter_mut().enumerate() {
                if c.bit(&mut s[0], &t0) {
                    // 4.2.15: k is the index of the states that code it
                    let mut ds = [[128u8; CONTEXT_SIZE]; CONTEXT_SIZE];
                    for j in 0..context_count[i] {
                        for k in 0..CONTEXT_SIZE {
                            let pred = if j > 0 { init[j - 1][k] as i32 } else { 128 };
                            let d = c.symbol(&mut ds[k], true, &t0);
                            init[j][k] = ((pred + d) & 255) as u8;
                        }
                    }
                }
            }
            ec = ur(c, &mut s, &t0);
            intra = ur(c, &mut s, &t0);
        }
        Ok(Parameters {
            version,
            micro_version,
            coder_type,
            t: Transitions::new(&delta),
            colorspace,
            bits,
            chroma_planes,
            log2_h,
            log2_v,
            extra_plane,
            num_h_slices,
            num_v_slices,
            quant,
            context_count,
            initial,
            ec,
            intra,
        })
    }
    /// The planes that are coded (4.7.1).
    pub fn planes(&self) -> usize {
        1 + if self.chroma_planes { 2 } else { 0 } + self.extra_plane as usize
    }
}
/// 4.3: the configuration record of version 3, with the CRC of 4.3.2 checked.
pub fn configuration(record: &[u8]) -> R<Parameters> {
    if record.len() < 4 {
        return Err(Error::Damaged("configuration record"));
    }
    if crc(record) != 0 {
        return Err(Error::Damaged("the parity of the configuration record"));
    }
    let mut c = Rac::new(&record[..record.len() - 4]);
    Parameters::read(&mut c, true)
}
/// 4.2 of a key frame of versions 0 and 1, where the parameters are in the frame (4.4): None of a frame that is no key frame.
pub fn key_frame_parameters(frame: &[u8]) -> R<Option<Parameters>> {
    if frame.is_empty() {
        return Err(Error::Damaged("an empty frame"));
    }
    let mut c = Rac::new(frame);
    let mut ks = [128u8; CONTEXT_SIZE];
    if !c.bit(&mut ks[0], &Transitions::new(&[0; 256])) {
        return Ok(None);
    }
    Parameters::read(&mut c, false).map(Some)
}
/// 4.9.3: the CRC of IEEE 802.3 without inversions, initial value 0.
fn crc(b: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, v) in t.iter_mut().enumerate() {
            let mut c = (i as u32) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 { c << 1 ^ 0x04c1_1db7 } else { c << 1 };
            }
            *v = c;
        }
        t
    });
    b.iter().fold(0u32, |c, x| c << 8 ^ t[((c >> 24) as u8 ^ x) as usize])
}

/// The decoded picture: one plane after another (Y, Cb, Cr, transparency; of RGB: R, G, B, transparency), samples as they are.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub planes: Vec<Vec<u16>>,
    /// Width and height of each plane.
    pub sizes: Vec<(usize, usize)>,
    pub bits: u32,
    pub rgb: bool,
}
/// The states of a slice that a frame which is no key frame goes on with (3.8.1.3, 3.8.2.5).
#[derive(Clone, Default)]
struct SliceState {
    states: Vec<Vec<[u8; CONTEXT_SIZE]>>,
    vlc: Vec<Vec<Vlc>>,
}
pub struct Decoder {
    width: usize,
    height: usize,
    params: Option<Parameters>,
    /// From the configuration record (version 3).
    record: bool,
    slices: Vec<SliceState>,
}
impl Decoder {
    /// `record`: the configuration record of the container (version 3), or None (versions 0 and 1).
    pub fn new(width: u32, height: u32, record: Option<&[u8]>) -> R<Decoder> {
        if width == 0 || height == 0 || width > 32768 || height > 32768 {
            return Err(Error::Damaged("size"));
        }
        let params = record.map(configuration).transpose()?;
        Ok(Decoder { width: width as usize, height: height as usize, record: params.is_some(), params, slices: vec![] })
    }
    pub fn parameters(&self) -> Option<&Parameters> {
        self.params.as_ref()
    }
    /// One frame (4.4).
    pub fn decode(&mut self, frame: &[u8]) -> R<Picture> {
        if frame.is_empty() {
            return Err(Error::Damaged("an empty frame"));
        }
        let mut c = Rac::new(frame);
        // (the table of the stream is that of every symbol after its parameters: 3.8.1.4)
        let t = self.params.as_ref().map_or_else(|| Transitions::new(&[0; 256]), |p| p.t.clone());
        let mut ks = [128u8; CONTEXT_SIZE];
        let key = c.bit(&mut ks[0], &t);
        if key && !self.record {
            self.params = Some(Parameters::read(&mut c, false)?);
        }
        let p = self.params.clone().ok_or(Error::Damaged("the first frame is no key frame"))?;
        if p.intra == 1 && !key {
            return Err(Error::Damaged("a frame that is no key frame in an intra stream"));
        }
        let planes = p.planes();
        let (cw, ch) = (self.width.div_ceil(1 << p.log2_h), self.height.div_ceil(1 << p.log2_v));
        let sizes: Vec<(usize, usize)> = (0..planes)
            .map(|i| if p.chroma_planes && (i == 1 || i == 2) && p.colorspace == 0 { (cw, ch) } else { (self.width, self.height) })
            .collect();
        let mut pic =
            Picture { planes: sizes.iter().map(|(w, h)| vec![0u16; w * h]).collect(), sizes, bits: p.bits, rgb: p.colorspace == 1 };
        // where the slices are: of version 3 from the end, by the sizes in their footers (4.9.1)
        let mut parts: Vec<(usize, usize)> = vec![];
        if p.version >= 3 {
            let mut end = frame.len();
            let footer = 3 + if p.ec != 0 { 5 } else { 0 };
            while end > 0 {
                if end < footer {
                    return Err(Error::Damaged("slice footer"));
                }
                let size = u32::from_be_bytes([0, frame[end - footer], frame[end - footer + 1], frame[end - footer + 2]]) as usize;
                if size == 0 || size + footer > end {
                    return Err(Error::Damaged("slice size"));
                }
                if p.ec != 0 && crc(&frame[end - footer - size..end]) != 0 {
                    return Err(Error::Damaged("the parity of a slice"));
                }
                parts.push((end - footer - size, end - footer));
                end -= footer + size;
                if parts.len() > 4096 {
                    return Err(Error::Damaged("slices"));
                }
            }
            parts.reverse();
        } else {
            parts.push((0, frame.len()));
        }
        // (contexts of a slice, 4.1, take 48 bytes each: a frame of some kilobytes may say thousands of slices with 32,768 of them)
        let most = p.context_count.iter().max().copied().unwrap_or(0);
        if parts.len() as u64 * planes as u64 * most as u64 * 48 > 3 << 29 {
            return Err(Error::Unsupported(format!("{} slices of {most} contexts", parts.len())));
        }
        if self.slices.len() != parts.len() || key {
            self.slices = vec![SliceState::default(); parts.len()];
        }
        for (k, (a, b)) in parts.iter().enumerate() {
            // the first slice goes on from the frame header; the others begin with a range decoder of their own
            let mut sc = if k == 0 { std::mem::replace(&mut c, Rac::new(&[])) } else { Rac::new(&frame[*a..*b]) };
            if k == 0 {
                sc.b = &frame[..*b];
            }
            let base = if k == 0 { 0 } else { *a };
            self.slice(&p, &mut sc, base, frame, *b, key, k, &mut pic)?;
        }
        Ok(pic)
    }
    #[allow(clippy::too_many_arguments)]
    fn slice(
        &mut self,
        p: &Parameters,
        c: &mut Rac,
        base: usize,
        frame: &[u8],
        end: usize,
        key: bool,
        k: usize,
        pic: &mut Picture,
    ) -> R<()> {
        let t0 = &p.t;
        let (mut sx, mut sy, mut sw, mut sh) = (0u32, 0u32, 1u32, 1u32);
        let index_count = 1 + (p.chroma_planes || p.version <= 3) as usize + p.extra_plane as usize;
        let mut qi = vec![0usize; index_count];
        if p.version >= 3 {
            // 4.6, with states of its own
            let mut s = [128u8; CONTEXT_SIZE];
            macro_rules! u {
                () => {
                    ur(c, &mut s, t0)
                };
            }
            sx = u!();
            sy = u!();
            sw = u!() + 1;
            sh = u!() + 1;
            for q in qi.iter_mut() {
                *q = u!() as usize;
                if *q >= p.quant.len() {
                    return Err(Error::Damaged("quantization table set index"));
                }
            }
            // picture_structure and the aspect are the container's to say
            let _ = (u!(), u!(), u!());
            if sx + sw > p.num_h_slices || sy + sh > p.num_v_slices {
                return Err(Error::Damaged("slice position"));
            }
        }
        // 4.7.4, 4.8.3 and the sizes of 4.7.3, 4.8.2
        let (fw, fh) = (self.width as u64, self.height as u64);
        let x0 = (sx as u64 * fw / p.num_h_slices as u64) as usize;
        let y0 = (sy as u64 * fh / p.num_v_slices as u64) as usize;
        let w = ((sx + sw) as u64 * fw / p.num_h_slices as u64) as usize - x0;
        let h = ((sy + sh) as u64 * fh / p.num_v_slices as u64) as usize - y0;
        let planes = p.planes();
        // 3.6: the table set of every plane
        let set_of = |plane: usize| -> usize {
            match plane {
                0 => qi[0],
                1 | 2 if p.chroma_planes => qi[1],
                _ => qi[if p.version <= 3 || p.chroma_planes { 2 } else { 1 }.min(qi.len() - 1)],
            }
        };
        let st = &mut self.slices[k];
        if st.states.len() != planes || key {
            st.states = (0..planes).map(|i| p.initial[set_of(i)].clone()).collect();
            st.vlc = (0..planes).map(|i| vec![Vlc::default(); p.context_count[set_of(i)]]).collect();
        }
        let rct = p.colorspace == 1;
        let bits = p.bits + rct as u32;
        let golomb = p.coder_type == 0;
        let mut g = Bits { b: &frame[..end], pos: 0 };
        if golomb {
            // 3.8.1.1.1: the header of a slice ends with a symbol of state 129 (sentinel), one byte is read beyond it. Versions 0 and 1 have no such header, and what
            // ffmpeg writes of them decodes only without the symbol
            if p.version >= 3 {
                let _ = c.bit(&mut 129u8, t0);
            }
            g.pos = (base + c.pos.saturating_sub(1)) * 8;
        }
        let sub = |i: usize| -> (usize, usize, usize, usize) {
            if p.chroma_planes && (i == 1 || i == 2) && !rct {
                // 4.7.2 and 4.8.1: ceil(size / subsampling) samples from where the slice begins; a line or column that two slices share is
                // coded in both
                let (h2, v2) = (1usize << p.log2_h, 1usize << p.log2_v);
                let (cx, cy) = (x0 >> p.log2_h, y0 >> p.log2_v);
                let (cw, ch) = (self.width.div_ceil(h2), self.height.div_ceil(v2));
                (cx, cy, w.div_ceil(h2).min(cw - cx), h.div_ceil(v2).min(ch - cy))
            } else {
                (x0, y0, w, h)
            }
        };
        // three lines of every plane with two samples before and one behind (3.1)
        let mut lines: Vec<[Vec<i32>; 3]> = (0..planes)
            .map(|i| {
                let n = sub(i).2 + 3;
                [vec![0; n], vec![0; n], vec![0; n]]
            })
            .collect();
        // (reset for each plane, 3.8.2.2.1; the planes of the RCT, whose lines lie between one another, go on with one: what ffmpeg writes decodes only so)
        let mut run_indices = vec![0usize; planes];
        // a line of a plane; what it holds is in `lines` then, after two samples that are not its own
        let mut line = |i: usize, y: usize, c: &mut Rac, g: &mut Bits, pic: &mut Picture, st: &mut SliceState, lines: &mut [[Vec<i32>; 3]]| -> R<()> {
            let (px, py, pw, _) = sub(i);
            let q = &p.quant[set_of(i)];
            // the two planes of colour (Cb and Cr, or those of the RCT) go on with the same states: what ffmpeg writes decodes only so (the
            // RFC does not say it)
            let si = if p.chroma_planes && i == 2 { 1 } else { i };
            let mask = (1i64 << bits) - 1;
            let [prev2, prev, cur] = &mut lines[i];
            std::mem::swap(prev2, prev);
            std::mem::swap(prev, cur);
            // (prev: line above, prev2: two above; cur is filled now)
            cur[0] = 0;
            cur[1] = prev[2];
            let sixteen = p.colorspace == 0 && p.bits == 16 && p.coder_type >= 1;
            let signed = |v: i32| if sixteen && v >= 32768 { v - 65536 } else { v };
            let (mut run_mode, mut run_count) = (0u8, 0u32);
            let run_index = &mut run_indices[if rct { 0 } else { i }];
            let mut x = 0usize;
            while x < pw {
                let (l, tl, t, tr) = (cur[x + 1], prev[x + 1], prev[x + 2], prev[x + 3]);
                let (ll, tt) = (cur[x], prev2[x + 2]);
                let ctx = q[0][((l - tl) & 255) as usize]
                    + q[1][((tl - t) & 255) as usize]
                    + q[2][((t - tr) & 255) as usize]
                    + q[3][((ll - l) & 255) as usize]
                    + q[4][((tt - t) & 255) as usize];
                let (sl, st_, stl) = (signed(l), signed(t), signed(tl));
                let pred = median(sl, st_, sl + st_ - stl);
                let (ctx_abs, flip) = if ctx < 0 { ((-ctx) as usize, true) } else { (ctx as usize, false) };
                if ctx_abs >= st.states[si].len() {
                    return Err(Error::Damaged("context"));
                }
                let mut diff = if !golomb {
                    c.symbol(&mut st.states[si][ctx_abs], true, &p.t)
                } else {
                    // 3.8.2.2: run mode where the context is 0
                    if ctx_abs == 0 && run_mode == 0 {
                        run_mode = 1;
                    }
                    if run_mode != 0 {
                        if run_count == 0 && run_mode == 1 {
                            if g.bit() == 1 {
                                run_count = 1 << LOG2_RUN[*run_index];
                                if x + run_count as usize <= pw {
                                    *run_index = (*run_index + 1).min(40);
                                }
                            } else {
                                run_count = if LOG2_RUN[*run_index] > 0 { g.get(LOG2_RUN[*run_index] as u32) } else { 0 };
                                *run_index = run_index.saturating_sub(1);
                                run_mode = 2;
                            }
                        }
                        if run_count > 0 {
                            // inside of the run
                            run_count -= 1;
                            0
                        } else {
                            // 3.8.2.4.1: the level after a run is never 0
                            let mut d = vlc(&mut st.vlc[si][ctx_abs], g, bits);
                            if d >= 0 {
                                d += 1;
                            }
                            run_mode = 0;
                            d
                        }
                    } else {
                        vlc(&mut st.vlc[si][ctx_abs], g, bits)
                    }
                };
                if flip {
                    diff = -diff;
                }
                let v = ((pred as i64 + diff as i64) & mask) as i32;
                cur[x + 2] = v;
                x += 1;
            }
            cur[pw + 2] = cur[pw + 1];
            if rct && i < 3 {
                return Ok(());
            }
            let (fw, plane) = (pic.sizes[i].0, &mut pic.planes[i]);
            let row = &mut plane[(py + y) * fw + px..][..pw];
            for (o, v) in row.iter_mut().zip(&cur[2..pw + 2]) {
                *o = *v as u16;
            }
            Ok(())
        };
        if !rct {
            for i in 0..planes {
                for y in 0..sub(i).3 {
                    line(i, y, c, &mut g, pic, st, &mut lines)?;
                }
            }
        } else {
            for y in 0..h {
                for i in 0..planes {
                    line(i, y, c, &mut g, pic, st, &mut lines)?;
                }
                // (its colours have a bit more than a sample: 17 of RGB of 16 bits)
                colours(p, &lines, pic, (y0 + y) * self.width + x0, w);
            }
        }
        Ok(())
    }
}
fn median(a: i32, b: i32, c: i32) -> i32 {
    a.max(b).min(a.min(b).max(c))
}
/// 3.8.2.4: a difference in Golomb Rice mode.
fn vlc(s: &mut Vlc, g: &mut Bits, bits: u32) -> i32 {
    let mut i = s.count;
    let mut k = 0u32;
    while i < s.error_sum && k < 31 {
        k += 1;
        i += i;
    }
    let mut v = g.sr_golomb(k, bits);
    if 2 * s.drift < -s.count {
        v = -1 - v;
    }
    let ret = sign_extend(v + s.bias, bits);
    s.error_sum += v.abs();
    s.drift += v;
    if s.count == 128 {
        s.count >>= 1;
        s.drift >>= 1;
        s.error_sum >>= 1;
    }
    s.count += 1;
    if s.drift <= -s.count {
        s.bias = (s.bias - 1).max(-128);
        s.drift = (s.drift + s.count).max(-s.count + 1);
    } else if s.drift > 0 {
        s.bias = (s.bias + 1).min(127);
        s.drift = (s.drift - s.count).min(0);
    }
    ret
}
/// 3.7.2: a line of Y, Cb and Cr of the RCT becomes red, green and blue, from sample `at` of the picture on.
fn colours(p: &Parameters, lines: &[[Vec<i32>; 3]], pic: &mut Picture, at: usize, w: usize) {
    let off = 1i32 << p.bits;
    let exception = (9..=15).contains(&p.bits) && !p.extra_plane;
    let max = (1i32 << p.bits) - 1;
    let [Some([_, _, ys]), Some([_, _, cbs]), Some([_, _, crs])] = [0, 1, 2].map(|i| lines.get(i)) else { return };
    let [r, g, b, ..] = &mut pic.planes[..] else { return };
    let (r, g, b) = (&mut r[at..][..w], &mut g[at..][..w], &mut b[at..][..w]);
    for k in 0..w {
        let (y, cb, cr) = (ys[k + 2], cbs[k + 2] - off, crs[k + 2] - off);
        let c = if exception {
            let b = y - ((cb + cr) >> 2);
            [cr + b, cb + b, b]
        } else {
            let g = y - ((cb + cr) >> 2);
            [cr + g, g, cb + g]
        };
        (r[k], g[k], b[k]) = (c[0].clamp(0, max) as u16, c[1].clamp(0, max) as u16, c[2].clamp(0, max) as u16);
    }
}
#[cfg(test)]
mod tests;
