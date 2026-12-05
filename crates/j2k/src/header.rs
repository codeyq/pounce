//! Marker segments of the main header and of tile-part headers (T.800 Annex A), and where every tile-part lies.
use crate::{Error, Result, damaged};
use std::collections::BTreeMap;

/// What a codestream may have at most. A header of a hundred bytes can say anything; what is beyond these is not taken from memory.
/// Tiles: T.800 A.4.2 (Isot has 16 bits, 0 to 65 534); components: A.5.1 (Csiz). Samples of all components together, and tile-components, are Pounce's own
/// limits: four components of half a gigapixel, and four of every tile that there may be (and those of T.803 with 257).
pub const TILES: u64 = 65_535;
pub const COMPONENTS: usize = 16_384;
pub const SAMPLES: u64 = 1 << 31;
pub const TILE_COMPONENTS: u64 = 1 << 20;

/// SIZ (A.5.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Siz {
    /// Capabilities (Rsiz): profile, and bit 14 for Part 15 (HTJ2K).
    pub rsiz: u16,
    pub x1: u32,
    pub y1: u32,
    pub x0: u32,
    pub y0: u32,
    pub tw: u32,
    pub th: u32,
    pub tx0: u32,
    pub ty0: u32,
    pub comps: Vec<Comp>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comp {
    pub bits: u8,
    pub signed: bool,
    pub dx: u8,
    pub dy: u8,
}
impl Siz {
    pub fn tiles_x(&self) -> u32 {
        (self.x1 - self.tx0).div_ceil(self.tw)
    }
    pub fn tiles_y(&self) -> u32 {
        (self.y1 - self.ty0).div_ceil(self.th)
    }
    /// The area of tile `t` on the reference grid (B.3).
    pub fn tile_rect(&self, t: u32) -> [u32; 4] {
        let (p, q) = ((t % self.tiles_x()) as u64, (t / self.tiles_x()) as u64);
        // (a tile may end beyond what 32 bits count)
        let x = |n: u64| (self.tx0 as u64 + n * self.tw as u64).clamp(self.x0 as u64, self.x1 as u64) as u32;
        let y = |n: u64| (self.ty0 as u64 + n * self.th as u64).clamp(self.y0 as u64, self.y1 as u64) as u32;
        [x(p), y(q), x(p + 1), y(q + 1)]
    }
}
/// What COD and COC say of one component (SPcod, SPcoc; A.6.1, A.6.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Coding {
    pub levels: u8,
    /// Code-block width and height exponents (2 + xcb, 2 + ycb of the marker).
    pub xcb: u8,
    pub ycb: u8,
    /// Code-block style (Table A.19; bit 6 HT, T.814 A.2).
    pub style: u8,
    pub reversible: bool,
    /// (PPx, PPy) by resolution, 0 = the lowest.
    pub precincts: Vec<(u8, u8)>,
}
pub const BYPASS: u8 = 1;
pub const RESET: u8 = 2;
pub const TERMALL: u8 = 4;
pub const CAUSAL: u8 = 8;
pub const PTERM: u8 = 16;
pub const SEGSYM: u8 = 32;
pub const HT: u8 = 64;
pub const MIXED: u8 = 128;
/// SGcod and Scod (A.6.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Global {
    pub sop: bool,
    pub eph: bool,
    pub order: u8,
    pub layers: u16,
    pub mct: u8,
}
/// QCD, QCC (A.6.4, A.6.5).
#[derive(Clone, Debug, PartialEq)]
pub struct Quant {
    /// 0 none, 1 scalar derived, 2 scalar expounded.
    pub style: u8,
    pub guard: u8,
    /// (exponent, mantissa) by sub-band: LL, then HL, LH, HH from the lowest resolution up.
    pub steps: Vec<(u8, u16)>,
}
/// One progression of POC (A.6.6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Poc {
    pub rs: u8,
    pub cs: u16,
    pub lye: u16,
    pub re: u8,
    pub ce: u16,
    pub order: u8,
}
/// What a header (main or of a tile) says; later ones replace earlier ones as A.6 orders them. Of components only what is said of them is kept: a tile-part
/// may have fourteen bytes, and a picture 16,384 components.
#[derive(Clone, Debug, Default)]
pub struct Params {
    pub global: Option<Global>,
    pub cod: Option<Coding>,
    pub coc: BTreeMap<usize, Coding>,
    pub qcd: Option<Quant>,
    pub qcc: BTreeMap<usize, Quant>,
    /// ROI max-shift by component (RGN, A.6.3).
    pub rgn: BTreeMap<usize, u8>,
    pub poc: Vec<Poc>,
}
#[derive(Clone, Debug)]
pub struct TilePart {
    pub tile: u16,
    pub index: u8,
    pub count: u8,
    pub params: Params,
    /// PPT data in the order of Zppt.
    pub ppt: Vec<(u8, Vec<u8>)>,
    /// Where its packets lie (after SOD).
    pub body: std::ops::Range<usize>,
}
#[derive(Clone, Debug)]
pub struct Header {
    pub siz: Siz,
    pub main: Params,
    /// PPM data, in the order of Zppm, concatenated: Nppm and Ippm of every tile-part.
    pub ppm: Option<Vec<u8>>,
    /// CAP (Pcap, Ccap of every bit that is set).
    pub cap: Option<(u32, Vec<u16>)>,
    pub tlm: bool,
    pub comments: Vec<String>,
    pub parts: Vec<TilePart>,
    /// Where the first tile-part begins.
    pub start: usize,
}

struct Rd<'a> {
    d: &'a [u8],
    at: usize,
}
impl<'a> Rd<'a> {
    fn u8(&mut self) -> Result<u8> {
        let v = *self.d.get(self.at).ok_or_else(|| damaged("a marker segment is cut short"))?;
        self.at += 1;
        Ok(v)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok((self.u8()? as u16) << 8 | self.u8()? as u16)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok((self.u16()? as u32) << 16 | self.u16()? as u32)
    }
    fn left(&self) -> usize {
        self.d.len() - self.at
    }
}

fn coding(r: &mut Rd, user_precincts: bool) -> Result<Coding> {
    let levels = r.u8()?;
    let (xcb, ycb, style, t) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
    if levels > 32 {
        return Err(damaged(format!("{levels} decomposition levels (at most 32)")));
    }
    if xcb > 8 || ycb > 8 || xcb + ycb > 8 {
        return Err(damaged(format!("code-blocks of 2^{} by 2^{} (A.6.1: at most 4096 samples)", xcb + 2, ycb + 2)));
    }
    if t > 1 {
        return Err(Error::Unsupported(format!("wavelet transform {t} (Part 2)")));
    }
    let mut precincts = vec![(15, 15); levels as usize + 1];
    if user_precincts {
        for p in precincts.iter_mut() {
            let b = r.u8()?;
            *p = (b & 15, b >> 4);
        }
        if precincts[1..].iter().any(|p| p.0 == 0 || p.1 == 0) {
            return Err(damaged("precincts of size 1 beyond the lowest resolution"));
        }
    }
    Ok(Coding { levels, xcb: xcb + 2, ycb: ycb + 2, style, reversible: t == 1, precincts })
}
fn quant(r: &mut Rd, len: usize) -> Result<Quant> {
    let s = r.u8()?;
    let (style, guard) = (s & 31, s >> 5);
    let steps: Vec<(u8, u16)> = match style {
        0 => (0..len - 1).map(|_| r.u8().map(|b| (b >> 3, 0))).collect::<Result<_>>()?,
        1 | 2 => (0..(len - 1) / 2).map(|_| r.u16().map(|v| ((v >> 11) as u8, v & 0x7ff))).collect::<Result<_>>()?,
        _ => return Err(damaged(format!("quantization style {style}"))),
    };
    if steps.is_empty() {
        return Err(damaged("quantization without steps"));
    }
    Ok(Quant { style, guard, steps })
}
fn comp_index(r: &mut Rd, n: usize) -> Result<usize> {
    Ok(if n < 257 { r.u8()? as usize } else { r.u16()? as usize })
}
/// The component of a COC, QCC or RGN, which has to be there.
fn of_component(r: &mut Rd, n: usize, what: &str) -> Result<usize> {
    let c = comp_index(r, n)?;
    if c < n { Ok(c) } else { Err(damaged(format!("{what} of component {c}"))) }
}

/// Reads a marker segment of a main or tile-part header into `p`. Returns false for markers it does not know of (they are skipped).
fn segment(m: u16, body: &[u8], siz: &Siz, p: &mut Params) -> Result<bool> {
    let n = siz.comps.len();
    let mut r = Rd { d: body, at: 0 };
    match m {
        0xff52 => {
            let scod = r.u8()?;
            let g = Global { sop: scod & 2 != 0, eph: scod & 4 != 0, order: r.u8()?, layers: r.u16()?, mct: r.u8()? };
            if g.order > 4 {
                return Err(damaged(format!("progression order {}", g.order)));
            }
            if g.layers == 0 {
                return Err(damaged("no quality layers"));
            }
            p.global = Some(g);
            p.cod = Some(coding(&mut r, scod & 1 != 0)?);
        }
        0xff53 => {
            let c = of_component(&mut r, n, "COC")?;
            let s = r.u8()?;
            let k = coding(&mut r, s & 1 != 0)?;
            p.coc.insert(c, k);
        }
        0xff5c => p.qcd = Some(quant(&mut r, body.len())?),
        0xff5d => {
            let c = of_component(&mut r, n, "QCC")?;
            let used = r.at;
            let q = quant(&mut r, body.len() - used)?;
            p.qcc.insert(c, q);
        }
        0xff5e => {
            let c = of_component(&mut r, n, "RGN")?;
            let (s, shift) = (r.u8()?, r.u8()?);
            if s != 0 {
                return Err(Error::Unsupported(format!("region of interest of style {s}")));
            }
            p.rgn.insert(c, shift);
        }
        0xff5f => {
            let one = if n < 257 { 7 } else { 9 };
            while r.left() >= one {
                let (rs, cs) = (r.u8()?, comp_index(&mut r, n)? as u16);
                let (lye, re) = (r.u16()?, r.u8()?);
                let ce = comp_index(&mut r, n)? as u16;
                let order = r.u8()?;
                p.poc.push(Poc { rs, cs, lye, re, ce: if ce == 0 { 256 } else { ce }, order });
                if order > 4 {
                    return Err(damaged(format!("progression order {order} in POC")));
                }
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn be16(d: &[u8], at: usize) -> Result<u16> {
    match d.get(at..at + 2) {
        Some(b) => Ok(u16::from_be_bytes([b[0], b[1]])),
        None => Err(damaged("the codestream is cut short")),
    }
}

/// Reads the main header and finds every tile-part.
pub fn read(d: &[u8]) -> Result<Header> {
    let mut h = read_main(d)?;
    h.parts = parts(d, &h)?;
    Ok(h)
}
/// Reads the main header alone.
pub fn read_main(d: &[u8]) -> Result<Header> {
    if be16(d, 0)? != 0xff4f {
        return Err(damaged("no SOC marker: not a JPEG 2000 codestream"));
    }
    if be16(d, 2)? != 0xff51 {
        return Err(damaged("SIZ does not follow SOC"));
    }
    let len = be16(d, 4)? as usize;
    let body = d.get(6..4 + len).ok_or_else(|| damaged("SIZ is cut short"))?;
    let siz = read_siz(body)?;
    let mut main = Params::default();
    let mut at = 4 + len;
    let (mut ppm, mut cap, mut tlm, mut comments) = (Vec::<(u8, Vec<u8>)>::new(), None, false, vec![]);
    loop {
        let m = be16(d, at)?;
        if m == 0xff90 {
            break;
        }
        if m == 0xffd9 {
            return Err(damaged("no tile-part before EOC"));
        }
        if m >> 8 != 0xff {
            return Err(damaged(format!("{m:#06x} where a marker should be in the main header")));
        }
        if (0xff30..=0xff3f).contains(&m) {
            // (markers without segments, A.1.3)
            at += 2;
            continue;
        }
        let l = be16(d, at + 2)? as usize;
        let body = d.get(at + 4..at + 2 + l).filter(|_| l >= 2).ok_or_else(|| damaged(format!("marker {m:#06x} is cut short")))?;
        if !segment(m, body, &siz, &mut main)? {
            match m {
                0xff60 => ppm.push((*body.first().ok_or_else(|| damaged("empty PPM"))?, body[1..].to_vec())),
                0xff55 => tlm = true,
                0xff64 if body.len() >= 2 => comments.push(String::from_utf8_lossy(&body[2..]).into_owned()),
                0xff50 => {
                    let mut r = Rd { d: body, at: 0 };
                    let pcap = r.u32()?;
                    let c = (0..pcap.count_ones()).map(|_| r.u16()).collect::<Result<Vec<_>>>()?;
                    cap = Some((pcap, c));
                }
                _ => {}
            }
        }
        at += 2 + l;
    }
    if main.global.is_none() || main.cod.is_none() {
        return Err(damaged("no COD in the main header"));
    }
    if main.qcd.is_none() {
        return Err(damaged("no QCD in the main header"));
    }
    ppm.sort_by_key(|p| p.0);
    let ppm = (!ppm.is_empty()).then(|| ppm.into_iter().flat_map(|p| p.1).collect());
    Ok(Header { siz, main, ppm, cap, tlm, comments, parts: vec![], start: at })
}
fn parts(d: &[u8], h: &Header) -> Result<Vec<TilePart>> {
    let siz = &h.siz;
    let mut at = h.start;
    let mut parts = vec![];
    let tiles = siz.tiles_x() as u64 * siz.tiles_y() as u64;
    while at + 2 <= d.len() {
        let m = be16(d, at)?;
        if m == 0xffd9 {
            break;
        }
        if m != 0xff90 {
            return Err(damaged(format!("{m:#06x} where a tile-part should begin")));
        }
        let mut r = Rd { d, at: at + 4 };
        if be16(d, at + 2)? != 10 {
            return Err(damaged("SOT of another length than 10"));
        }
        let (tile, psot, index, count) = (r.u16()?, r.u32()? as usize, r.u8()?, r.u8()?);
        if tile as u64 >= tiles {
            return Err(damaged(format!("tile {tile} of {tiles}")));
        }
        let end = if psot == 0 { d.len().saturating_sub(2).max(at + 12) } else { at + psot };
        if psot != 0 && psot < 14 {
            return Err(damaged("a tile-part shorter than its header"));
        }
        // (a stream cut short is read as far as it goes)
        let end = end.min(d.len());
        let mut tp = TilePart { tile, index, count, params: Params::default(), ppt: vec![], body: 0..0 };
        let mut p = at + 12;
        loop {
            let m = be16(d, p)?;
            if m == 0xff93 {
                p += 2;
                break;
            }
            let l = be16(d, p + 2)? as usize;
            let body = d
                .get(p + 4..p + 2 + l)
                .filter(|_| l >= 2 && p + 2 + l <= end)
                .ok_or_else(|| damaged(format!("marker {m:#06x} of a tile-part is cut short")))?;
            if !segment(m, body, siz, &mut tp.params)? && m == 0xff61 {
                tp.ppt.push((*body.first().ok_or_else(|| damaged("empty PPT"))?, body[1..].to_vec()));
            }
            p += 2 + l;
        }
        tp.body = p.min(end)..end;
        parts.push(tp);
        at = end;
        if psot == 0 {
            break;
        }
    }
    Ok(parts)
}

fn read_siz(body: &[u8]) -> Result<Siz> {
    let mut r = Rd { d: body, at: 0 };
    let rsiz = r.u16()?;
    let (x1, y1, x0, y0) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
    let (tw, th, tx0, ty0) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
    let n = r.u16()? as usize;
    if n > COMPONENTS {
        return Err(damaged(format!("{n} components")));
    }
    let mut comps = Vec::with_capacity(n);
    for _ in 0..n {
        let (s, dx, dy) = (r.u8()?, r.u8()?, r.u8()?);
        let bits = (s & 0x7f) + 1;
        if bits > 38 || dx == 0 || dy == 0 {
            return Err(damaged(format!("component of {bits} bits sampled every {dx} by {dy}")));
        }
        if bits > 31 {
            return Err(Error::Unsupported(format!("samples of {bits} bits")));
        }
        comps.push(Comp { bits, signed: s & 0x80 != 0, dx, dy });
    }
    if n == 0
        || x1 <= x0
        || y1 <= y0
        || tw == 0
        || th == 0
        || tx0 > x0
        || ty0 > y0
        || tx0 as u64 + tw as u64 <= x0 as u64
        || ty0 as u64 + th as u64 <= y0 as u64
    {
        return Err(damaged("the image and tile sizes of SIZ do not fit together"));
    }
    if x1 - x0 > 1 << 17 || y1 - y0 > 1 << 17 {
        return Err(Error::Unsupported(format!("pictures of {} by {}", x1 - x0, y1 - y0)));
    }
    let siz = Siz { rsiz, x1, y1, x0, y0, tw, th, tx0, ty0, comps };
    let tiles = siz.tiles_x() as u64 * siz.tiles_y() as u64;
    if tiles > TILES {
        return Err(damaged(format!("{tiles} tiles")));
    }
    let of = |a: u32, b: u32, d: u8| (b.div_ceil(d as u32) - a.div_ceil(d as u32)) as u64;
    let samples: u64 = siz.comps.iter().map(|c| of(x0, x1, c.dx) * of(y0, y1, c.dy)).sum();
    if samples > SAMPLES || tiles * n as u64 > TILE_COMPONENTS {
        return Err(Error::Unsupported(format!("{n} components of {} by {} in {tiles} tiles", x1 - x0, y1 - y0)));
    }
    Ok(siz)
}

/// What holds for one tile, after A.6's order: tile COC, tile COD, main COC, main COD (and the same for quantization).
#[derive(Clone, Debug)]
pub struct TileParams {
    pub global: Global,
    pub coding: Vec<Coding>,
    pub quant: Vec<Quant>,
    pub roi: Vec<u8>,
    pub poc: Vec<Poc>,
}
pub fn resolve(h: &Header, tile: &[&TilePart]) -> TileParams {
    let n = h.siz.comps.len();
    let first = tile.iter().find(|t| t.index == 0).or(tile.first()).map(|t| &t.params);
    let m = &h.main;
    let global = first.and_then(|p| p.global).or(m.global).expect("checked in read");
    let coding = (0..n)
        .map(|c| {
            first
                .and_then(|p| p.coc.get(&c).cloned().or_else(|| p.cod.clone()))
                .or_else(|| m.coc.get(&c).cloned())
                .or_else(|| m.cod.clone())
                .expect("checked in read")
        })
        .collect();
    let quant = (0..n)
        .map(|c| {
            first
                .and_then(|p| p.qcc.get(&c).cloned().or_else(|| p.qcd.clone()))
                .or_else(|| m.qcc.get(&c).cloned())
                .or_else(|| m.qcd.clone())
                .expect("checked in read")
        })
        .collect();
    let roi = (0..n).map(|c| first.and_then(|p| p.rgn.get(&c)).or(m.rgn.get(&c)).copied().unwrap_or(0)).collect();
    // POC of the tile's parts replace those of the main header
    let tp: Vec<Poc> = tile.iter().flat_map(|t| t.params.poc.iter().copied()).collect();
    let poc = if tp.is_empty() { m.poc.clone() } else { tp };
    TileParams { global, coding, quant, roi, poc }
}
