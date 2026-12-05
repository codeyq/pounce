//! JPEG 2000 in MXF (SMPTE ST 422:2022): the labels of the mapping, the descriptor of its pictures (CDCI, or RGBA for RGB and the X'Y'Z' of
//! D-Cinema) and the JPEG 2000 sub-descriptor made of a codestream's main header (register, Groups: JPEG2000SubDescriptor; Elements: Rsiz …
//! QuantizationDefault, J2CLayout). `write` makes a whole file of codestreams, frame-wrapped in OP1a.
use crate::labels::Ul;
use crate::*;

/// ST 422 Table 2 (byte 15 of an element key): frame wrapped 08h, clip wrapped 09h.
pub const FRAME: u8 = 0x08;
pub const CLIP: u8 = 0x09;
/// Register, Labels: MXFGCJPEG2000PictureMappings, byte 15 01h frame wrapped, 02h clip wrapped.
pub const CONTAINER_FRAME: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x07, 0x0d, 0x01, 0x03, 0x01, 0x02, 0x0c, 0x01, 0x00];
pub const CONTAINER_CLIP: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x07, 0x0d, 0x01, 0x03, 0x01, 0x02, 0x0c, 0x02, 0x00];
/// ST 422:2022: a progressive frame in one codestream, frame wrapped (mode P1; register: MXFGCP1FrameWrappedPictureElement), which
/// ST 2067-21 7.1.2 asks for.
pub const CONTAINER_P1: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x0d, 0x01, 0x03, 0x01, 0x02, 0x0c, 0x06, 0x00];
/// Register, Labels: JPEG2000UndefinedDigitalCinemaProfile (a codestream of no profile that the label names).
pub const CODING_UNDEFINED: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0a, 0x04, 0x01, 0x02, 0x02, 0x03, 0x01, 0x01, 0x7f];
/// Register, Labels: JPEG2000Amd12KDigitalCinemaProfile, JPEG2000Amd14KDigitalCinemaProfile.
pub const CODING_CINEMA_2K: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x09, 0x04, 0x01, 0x02, 0x02, 0x03, 0x01, 0x01, 0x03];
pub const CODING_CINEMA_4K: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x09, 0x04, 0x01, 0x02, 0x02, 0x03, 0x01, 0x01, 0x04];
/// Register, Labels: HTJ2KPictureCodingSchemeGeneric.
pub const CODING_HT: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x04, 0x01, 0x02, 0x02, 0x03, 0x01, 0x08, 0x01];
/// Register, Groups: JPEG2000SubDescriptor.
pub const SUB_DESCRIPTOR: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x01, 0x01, 0x01, 0x01, 0x5a, 0x00];
/// Register, Elements: the items of the sub-descriptor, 04.01.06.03.nn (01 Rsiz … 0D QuantizationDefault of version 0ah; 0E J2CLayout of 0eh).
pub fn item(n: u8) -> Ul {
    [0x06, 0x0e, 0x2b, 0x34, 0x01, 0x01, 0x01, if n >= 0x0e { 0x0e } else { 0x0a }, 0x04, 0x01, 0x06, 0x03, n, 0x00, 0x00, 0x00]
}
/// Register, Labels: the single-tile IMF profiles of T.800 Amd. 8 (J2K_2KIMF_SingleTileLossyProfile_MxSy …): byte 15 the profile (02h to
/// 04h lossy 2K, 4K, 8K; 05h to 07h reversible), byte 16 the place of (main, sub) in the register's order, where main level M has the sub
/// levels 0 to 0, 1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9 (M = 0 … 11).
pub fn imf_coding(size: u8, reversible: bool, main: u8, sub: u8) -> Option<Ul> {
    const SUBS: [u8; 12] = [0, 1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let most = *SUBS.get(main as usize)?;
    if sub > most {
        return None;
    }
    let before: u32 = SUBS[..main as usize].iter().map(|s| *s as u32 + 1).sum();
    let profile = match (size, reversible) {
        (2, false) => 0x02,
        (4, false) => 0x03,
        (8, false) => 0x04,
        (2, true) => 0x05,
        (4, true) => 0x06,
        (8, true) => 0x07,
        _ => return None,
    };
    Some([0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x04, 0x01, 0x02, 0x02, 0x03, 0x01, profile, (before + sub as u32 + 1) as u8])
}
/// The coding label of a codestream by its Rsiz (T.800 Table A.10 and its amendments): cinema, IMF, HT, else undefined.
pub fn coding(rsiz: u16) -> Ul {
    match rsiz {
        3 => CODING_CINEMA_2K,
        4 => CODING_CINEMA_4K,
        r if r & 0x4000 != 0 => CODING_HT,
        r if (0x0400..0x0a00).contains(&(r & 0xff00)) => {
            let (size, reversible) = match r >> 8 {
                4 => (2, false),
                5 => (4, false),
                6 => (8, false),
                7 => (2, true),
                8 => (4, true),
                _ => (8, true),
            };
            imf_coding(size, reversible, (r & 0xf) as u8, (r >> 4 & 0xf) as u8).unwrap_or(CODING_UNDEFINED)
        }
        _ => CODING_UNDEFINED,
    }
}

/// The sub-descriptor of a codestream: what SIZ says (Rsiz … Csiz, the sizing of every component), the segments of COD and QCD of its
/// main header (without marker and length), and J2CLayout of the components. None: no main header that begins with SOC and SIZ.
pub fn sub_descriptor(cs: &[u8], layout: Option<&[(u8, u8)]>) -> Option<Sub> {
    if cs.len() < 42 || !cs.starts_with(&[0xff, 0x4f, 0xff, 0x51]) {
        return None;
    }
    let be16 = |i: usize| u16::from_be_bytes([cs[i], cs[i + 1]]);
    let lsiz = be16(4) as usize;
    let siz = cs.get(6..4 + lsiz)?;
    if siz.len() < 36 {
        return None;
    }
    let mut props = vec![(item(1), siz[0..2].to_vec())];
    for k in 0..8 {
        props.push((item(2 + k as u8), siz[2 + 4 * k..6 + 4 * k].to_vec()));
    }
    let nc = u16::from_be_bytes([siz[34], siz[35]]) as usize;
    props.push((item(0x0a), siz[34..36].to_vec()));
    let sizing = siz.get(36..36 + 3 * nc)?;
    props.push((item(0x0b), batch(&sizing.chunks(3).collect::<Vec<_>>())));
    let mut at = 4 + lsiz;
    while at + 4 <= cs.len() {
        let (m, l) = (be16(at), be16(at + 2) as usize);
        if m == 0xff90 || l < 2 || at + 2 + l > cs.len() {
            break;
        }
        match m {
            0xff52 => props.push((item(0x0c), cs[at + 4..at + 2 + l].to_vec())),
            0xff5c => props.push((item(0x0d), cs[at + 4..at + 2 + l].to_vec())),
            _ => {}
        }
        at += 2 + l;
    }
    if let Some(l) = layout {
        let mut v = [0u8; 16];
        for (i, (c, b)) in l.iter().take(8).enumerate() {
            v[2 * i] = *c;
            v[2 * i + 1] = *b;
        }
        props.push((item(0x0e), v.to_vec()));
    }
    Some(Sub { key: SUB_DESCRIPTOR, props })
}

/// Pictures of a file of codestreams.
#[derive(Clone, Debug)]
pub struct Pictures {
    pub width: u32,
    pub height: u32,
    /// Frames a second, as a fraction.
    pub rate: (u32, u32),
    /// RGB (or X'Y'Z') in an RGBA descriptor, else Y'CbCr in a CDCI descriptor with this sampling (422, 420, 444).
    pub rgb: bool,
    pub chroma: u16,
    pub bits: u8,
    /// X'Y'Z' of D-Cinema (ST 428-1): the descriptor says so (register: ColorPrimaries_SMPTE_DCDM, TransferCharacteristic_SMPTE_DCDM).
    pub xyz: bool,
    /// The time code of the first frame: frames from midnight, frames of a time code second, drop frame.
    pub timecode: Option<(i64, u16, bool)>,
}
/// Register, Labels: ColorPrimaries_SMPTE_DCDM and TransferCharacteristic_SMPTE_DCDM.
pub const PRIMARIES_DCDM: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, 0x04, 0x01, 0x01, 0x01, 0x03, 0x05, 0x00, 0x00];
pub const TRANSFER_DCDM: Ul = [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x08, 0x04, 0x01, 0x01, 0x01, 0x01, 0x07, 0x00, 0x00];
/// Component codes of an RGBA layout (ST 377-1:2019 G.2.40): R, G, B (52h, 47h, 42h); the DCDM X', Y', Z' of ST 428-1 (D8h, D9h, DAh, not
/// the ASCII 'X', 'Y', 'Z', which name other things).
pub const RGB: [u8; 3] = *b"RGB";
pub const XYZ: [u8; 3] = [0xd8, 0xd9, 0xda];
impl Pictures {
    /// The layout of an RGBA descriptor.
    pub fn layout(&self) -> Vec<(u8, u8)> {
        (if self.xyz { XYZ } else { RGB }).iter().map(|c| (*c, self.bits)).collect()
    }
    /// The picture track of these codestreams; `first` gives the coding label and the sub-descriptor.
    pub fn picture(&self, first: &[u8]) -> Picture {
        let (hs, vs) = match self.chroma {
            422 => (2, 1),
            420 => (2, 2),
            _ => (1, 1),
        };
        let k = (self.bits as u32).saturating_sub(8);
        let g = gcd(self.width, self.height).max(1);
        let rsiz = if first.len() > 8 { u16::from_be_bytes([first[6], first[7]]) } else { 0 };
        Picture {
            coding: coding(rsiz),
            container: (CONTAINER_FRAME, CONTAINER_CLIP),
            element: (FRAME, CLIP),
            width: self.width,
            height: self.height,
            stored: (self.width, self.height),
            aspect: (self.width / g, self.height / g),
            line_map: (0, 0),
            depth: self.bits as u32,
            subsampling: (hs, vs),
            levels: (16 << k, 235 << k, (224 << k) + 1),
            transfer: self.xyz.then_some(TRANSFER_DCDM),
            primaries: self.xyz.then_some(PRIMARIES_DCDM),
            equations: None,
            signal_standard: 0,
            constant: None,
            rgba: self.rgb.then(|| Rgba { min: 0, max: (1 << self.bits) - 1, layout: self.layout() }),
        }
    }
}
fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}
/// A description of an OP1a file of these pictures, frame-wrapped; the ids are of `seed`.
pub fn description(p: &Pictures, first: &[u8], seed: [u8; 16]) -> Description {
    let mut subs = vec![];
    if let Some(s) = sub_descriptor(first, p.rgb.then(|| p.layout()).as_deref()) {
        subs.push((0, s));
    }
    Description {
        pattern: Pattern::Op1a,
        rate: Rate { num: p.rate.0, den: p.rate.1 },
        tracks: vec![Track::Picture(p.picture(first))],
        timecode: p.timecode.map(|(start, base, drop)| Timecode { start, base, drop }),
        name: String::new(),
        company: "Pounce".into(),
        product: "Pounce".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        product_uid: *b"Pounce\0MXF\0\0\0\0\0\x01",
        when: (2026, 12, 3, 0, 0, 0),
        seed,
        as11: None,
        wrapping: Wrapping::Frame,
        package_id: None,
        header_only: false,
        extra: vec![],
        subs,
        interop: false,
        layout: Layout::Plain,
    }
}
/// Writes an MXF file of these codestreams (one a frame); `first` describes them (else the first frame). The ids are of the codestreams, so
/// that the same frames make the same bytes.
pub fn write<W: Write + Seek>(out: W, frames: &[Vec<u8>], p: &Pictures, first: Option<&[u8]>) -> io::Result<W> {
    let first = first.or(frames.first().map(Vec::as_slice)).unwrap_or_default();
    let mut seed = [0u8; 16];
    let h = first.iter().take(4096).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    seed[..8].copy_from_slice(&(h ^ (p.width as u64) << 32 ^ p.height as u64).to_le_bytes());
    seed[8..].copy_from_slice(&(frames.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).to_le_bytes());
    let mut w = Writer::new(out, description(p, first, seed))?;
    for f in frames {
        w.frame(&[f])?;
    }
    Ok(w.finish()?.1)
}
