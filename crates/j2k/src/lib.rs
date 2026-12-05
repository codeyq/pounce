//! JPEG 2000 (ITU-T T.800 | ISO/IEC 15444-1) and High-Throughput JPEG 2000 (ITU-T T.814 | ISO/IEC 15444-15): codestreams decoded and encoded.
//!
//! Written from the recommendations; the block coder of HTJ2K is `pn-htj2k`. Code-blocks, wavelets and the component transforms work on several
//! threads (rayon).
#![forbid(unsafe_code)]
mod decode;
mod dwt;
mod encode;
mod fwd;
pub mod header;
pub mod jp2;
mod mct;
mod mq;
pub mod profile;
mod rate;
mod t1;
mod t1enc;
mod t2;
mod tile;
pub use encode::{Encoder, Picture, Plan, Plane, Roi, Settings, TileParts};

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The data cannot be what an encoder made.
    Damaged(String),
    /// What T.800 or T.814 allows and is not done here (said in words), or what is asked of the encoder and cannot be.
    Unsupported(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Damaged(w) => write!(f, "damaged JPEG 2000 codestream: {w}"),
            Error::Unsupported(w) => write!(f, "JPEG 2000 not supported: {w}"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;
pub(crate) fn damaged(w: impl Into<String>) -> Error {
    Error::Damaged(w.into())
}

/// One component of a decoded picture: samples as the file has them (unsigned 0 to 2^bits − 1, or signed), row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Component {
    pub width: u32,
    pub height: u32,
    /// Where it begins on its own grid (the image offset divided by the sampling).
    pub x0: u32,
    pub y0: u32,
    pub dx: u8,
    pub dy: u8,
    pub bits: u8,
    pub signed: bool,
    pub data: Vec<i32>,
}
#[derive(Clone, Debug)]
pub struct Image {
    /// The image area (SIZ: Xsiz − XOsiz by Ysiz − YOsiz), at full resolution.
    pub width: u32,
    pub height: u32,
    pub components: Vec<Component>,
    /// Tiles that were damaged or missing: what of them could be read is there, the rest is mid grey.
    pub damaged: usize,
    pub rsiz: u16,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Resolutions left out: 1 decodes at half the size, 2 at a quarter.
    pub reduce: u8,
}

/// What the main header says.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub components: Vec<header::Comp>,
    pub rsiz: u16,
    /// Code-blocks of HTJ2K.
    pub ht: bool,
    pub reversible: bool,
    pub levels: u8,
    pub layers: u16,
    pub mct: bool,
    pub tiles: u32,
}
impl Info {
    /// In words, e.g. "HTJ2K 4:4:4 12 bit, irreversible, Cinema 4K".
    pub fn profile(&self) -> String {
        let c = &self.components;
        let sampling = match c.len() {
            1 => "grey".to_string(),
            _ if c.len() >= 3 && c[1].dx == 2 && c[1].dy == 2 => "4:2:0".into(),
            _ if c.len() >= 3 && c[1].dx == 2 => "4:2:2".into(),
            4 => "4:4:4:4".into(),
            _ => "4:4:4".into(),
        };
        let mut s = format!(
            "{} {sampling} {} bit, {}",
            if self.ht { "HTJ2K" } else { "JPEG 2000" },
            c[0].bits,
            if self.reversible { "reversible" } else { "irreversible" }
        );
        if let Some(p) = profile_name(self.rsiz) {
            s += ", ";
            s += &p;
        }
        s
    }
}
/// The name of a profile of Rsiz (T.800 Table A.10, and its amendments for cinema, broadcast and IMF).
pub fn profile_name(rsiz: u16) -> Option<String> {
    let p = rsiz & !0x4000;
    let (main, sub) = (p & 0xf, (p >> 4) & 0xf);
    Some(match p {
        0 => return None,
        1 => "Profile 0".into(),
        2 => "Profile 1".into(),
        3 => "Cinema 2K".into(),
        4 => "Cinema 4K".into(),
        5 => "Scalable Cinema 2K".into(),
        6 => "Scalable Cinema 4K".into(),
        7 => "Cinema long-term storage".into(),
        0x0100..=0x01ff => format!("Broadcast single tile, level {main}"),
        0x0200..=0x02ff => format!("Broadcast multi-tile, level {main}"),
        0x0300..=0x03ff => format!("Broadcast multi-tile reversible, level {main}"),
        0x0400..=0x09ff => {
            let k = ["2K", "4K", "8K", "2K reversible", "4K reversible", "8K reversible"][((p >> 8) - 4) as usize];
            format!("IMF {k}, level {main}.{sub}")
        }
        _ => format!("profile {p:#06x}"),
    })
}

/// Reads the main header of a codestream.
pub fn info(data: &[u8]) -> Result<Info> {
    let h = header::read_main(data)?;
    let g = h.main.global.expect("checked when read");
    let cod = h.main.cod.as_ref().expect("checked when read");
    Ok(Info {
        width: h.siz.x1 - h.siz.x0,
        height: h.siz.y1 - h.siz.y0,
        components: h.siz.comps.clone(),
        rsiz: h.siz.rsiz,
        ht: cod.style & header::HT != 0 || h.siz.rsiz & 0x4000 != 0,
        reversible: cod.reversible,
        levels: cod.levels,
        layers: g.layers,
        mct: g.mct == 1,
        tiles: h.siz.tiles_x() * h.siz.tiles_y(),
    })
}

/// The coefficients of one component before the wavelets: dequantized, in the places of their sub-bands (T.800 F.3: low before high in each
/// direction), as `dwt` synthesizes them; for a synthesis elsewhere (the GPU).
#[derive(Clone, Debug)]
pub struct CoefficientPlane {
    /// Of the 9/7 wavelet (else empty).
    pub data: Vec<f32>,
    /// Of the 5/3 wavelet (else empty).
    pub ints: Vec<i32>,
    pub reversible: bool,
    pub stride: usize,
    /// The size of what comes out (the highest resolution that is decoded).
    pub width: u32,
    pub height: u32,
    /// The rectangles of the resolutions to synthesize, the lowest first, each in its own coordinates (x0, y0, x1, y1): its low samples are
    /// those whose coordinate is even.
    pub levels: Vec<[u32; 4]>,
    pub bits: u8,
    pub signed: bool,
}
/// What `coefficients` gives: the planes, and whether the component transform (RCT or ICT, as the wavelet is) follows the wavelets of the
/// first three.
#[derive(Clone, Debug)]
pub struct Coefficients {
    pub width: u32,
    pub height: u32,
    pub planes: Vec<CoefficientPlane>,
    pub mct: bool,
    pub damaged: usize,
    pub rsiz: u16,
}
/// Of a codestream of one tile without subsampling (what cinema and IMF have): the coefficients before the wavelet (9/7 or 5/3). None of other
/// ones. `decode` does the rest on the processor; this is for doing it elsewhere.
pub fn coefficients(data: &[u8], o: &Options) -> Result<Option<Coefficients>> {
    decode::coefficients(data, o)
}
/// The lifting constants of the 9/7 wavelet (T.800 Table F.4): alpha, beta, gamma, delta, K.
pub const LIFTING_97: [f32; 5] = [dwt::ALPHA, dwt::BETA, dwt::GAMMA, dwt::DELTA, dwt::K];

/// Decodes a codestream.
pub fn decode(data: &[u8], o: &Options) -> Result<Image> {
    decode::decode(data, o)
}

/// Encodes a picture.
pub fn encode(p: &Picture, s: &Settings) -> Result<Vec<u8>> {
    encode::encode(p, s)
}
