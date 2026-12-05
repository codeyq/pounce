//! How a tile divides: tile-components, resolutions, sub-bands, precincts, code-blocks (T.800 B.2 to B.7).
use crate::header::{Coding, Comp, Quant};
use crate::{Result, damaged};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    LL = 0,
    HL = 1,
    LH = 2,
    HH = 3,
}
impl Kind {
    /// log2 of the nominal gain (Table E.1).
    pub fn gain(self) -> u8 {
        match self {
            Kind::LL => 0,
            Kind::HL | Kind::LH => 1,
            Kind::HH => 2,
        }
    }
}
pub fn ceil_div(a: u32, b: u32) -> u32 {
    a.div_ceil(b)
}
fn cdiv2(a: u32, s: u32) -> u32 {
    if s >= 32 { (a != 0) as u32 } else { ((a as u64 + (1u64 << s) - 1) >> s) as u32 }
}

#[derive(Clone, Debug)]
pub struct Band {
    pub kind: Kind,
    /// Its rectangle in its own coordinates (B-15).
    pub rect: [u32; 4],
    /// Decomposition level nb (0 for the LL of a tile without levels).
    pub level: u8,
    /// Magnitude bit-planes Mb (E-2).
    pub mb: u8,
    /// Quantization step (1 when reversible).
    pub step: f32,
    /// Code-block size exponents in this band (B.7).
    pub xcb: u8,
    pub ycb: u8,
}
impl Band {
    pub fn empty(&self) -> bool {
        self.rect[0] >= self.rect[2] || self.rect[1] >= self.rect[3]
    }
}
#[derive(Clone, Debug)]
pub struct Resolution {
    pub rect: [u32; 4],
    pub ppx: u8,
    pub ppy: u8,
    /// Precincts across and down, and the index of the first one in the grid anchored at 0.
    pub npx: u32,
    pub npy: u32,
    pub px0: u32,
    pub py0: u32,
    pub bands: Vec<Band>,
}
/// The code-blocks of one band of one precinct.
#[derive(Clone, Debug)]
pub struct PrecinctBand {
    /// Code-block indices in the band's grid: [i0, j0, i1, j1).
    pub cb: [u32; 4],
}
impl PrecinctBand {
    pub fn w(&self) -> u32 {
        self.cb[2] - self.cb[0]
    }
    pub fn h(&self) -> u32 {
        self.cb[3] - self.cb[1]
    }
    pub fn count(&self) -> usize {
        self.w() as usize * self.h() as usize
    }
}
#[derive(Clone, Debug)]
pub struct TileComp {
    pub rect: [u32; 4],
    pub coding: Coding,
    pub resolutions: Vec<Resolution>,
    pub comp: Comp,
    pub roi: u8,
}
impl TileComp {
    pub fn new(tile: [u32; 4], comp: Comp, coding: &Coding, q: &Quant, roi: u8) -> Result<TileComp> {
        let (dx, dy) = (comp.dx as u32, comp.dy as u32);
        let rect = [ceil_div(tile[0], dx), ceil_div(tile[1], dy), ceil_div(tile[2], dx), ceil_div(tile[3], dy)];
        let nl = coding.levels as u32;
        let mut resolutions = Vec::with_capacity(nl as usize + 1);
        let mut band_index = 0usize;
        for r in 0..=nl {
            let s = nl - r;
            let rr = [cdiv2(rect[0], s), cdiv2(rect[1], s), cdiv2(rect[2], s), cdiv2(rect[3], s)];
            let (ppx, ppy) = coding.precincts[r as usize];
            let (npx, px0) = if rr[2] > rr[0] { (cdiv2(rr[2], ppx as u32) - (rr[0] >> ppx), rr[0] >> ppx) } else { (0, 0) };
            let (npy, py0) = if rr[3] > rr[1] { (cdiv2(rr[3], ppy as u32) - (rr[1] >> ppy), rr[1] >> ppy) } else { (0, 0) };
            let kinds: &[Kind] = if r == 0 { &[Kind::LL] } else { &[Kind::HL, Kind::LH, Kind::HH] };
            let nb = if r == 0 { nl } else { nl - r + 1 };
            let (xcb, ycb) =
                if r == 0 { (coding.xcb.min(ppx), coding.ycb.min(ppy)) } else { (coding.xcb.min(ppx - 1), coding.ycb.min(ppy - 1)) };
            let mut bands = vec![];
            for &kind in kinds {
                let (xo, yo) = match kind {
                    Kind::LL => (0, 0),
                    Kind::HL => (1, 0),
                    Kind::LH => (0, 1),
                    Kind::HH => (1, 1),
                };
                let off = |c: u32, o: u32| -> u32 {
                    if nb == 0 {
                        return c;
                    }
                    let h = (1u64 << (nb - 1)) * o as u64;
                    (((c as u64).saturating_sub(h) + (1u64 << nb) - 1) >> nb) as u32
                };
                let br = [off(rect[0], xo), off(rect[1], yo), off(rect[2], xo), off(rect[3], yo)];
                let (exp, mant) = step(q, band_index, nl, nb)?;
                band_index += 1;
                let range = comp.bits as u32 + kind.gain() as u32;
                let mb = (q.guard as i32 + exp as i32 - 1).max(0) as u8;
                let step =
                    if coding.reversible { 1.0 } else { (2f64.powi(range as i32 - exp as i32) * (1.0 + mant as f64 / 2048.0)) as f32 };
                bands.push(Band { kind, rect: br, level: nb as u8, mb, step, xcb, ycb });
            }
            resolutions.push(Resolution { rect: rr, ppx, ppy, npx, npy, px0, py0, bands });
        }
        Ok(TileComp { rect, coding: coding.clone(), resolutions, comp, roi })
    }
    /// The code-blocks of band `b` in precinct `p` of resolution `r`.
    pub fn precinct_band(&self, r: usize, b: usize, p: u32) -> PrecinctBand {
        let res = &self.resolutions[r];
        let band = &res.bands[b];
        if band.empty() || res.npx == 0 {
            return PrecinctBand { cb: [0; 4] };
        }
        let (gx, gy) = (res.px0 + p % res.npx, res.py0 + p / res.npx);
        let (ppx, ppy) = if r == 0 { (res.ppx as u32, res.ppy as u32) } else { (res.ppx as u32 - 1, res.ppy as u32 - 1) };
        let (xcb, ycb) = (band.xcb as u32, band.ycb as u32);
        let (b0x, b0y) = (band.rect[0] >> xcb, band.rect[1] >> ycb);
        let (b1x, b1y) = (cdiv2(band.rect[2], xcb), cdiv2(band.rect[3], ycb));
        let (sx, sy) = (ppx - xcb, ppy - ycb);
        let i0 = ((gx as u64) << sx).max(b0x as u64).min(b1x as u64) as u32;
        let i1 = ((gx as u64 + 1) << sx).min(b1x as u64).max(i0 as u64) as u32;
        let j0 = ((gy as u64) << sy).max(b0y as u64).min(b1y as u64) as u32;
        let j1 = ((gy as u64 + 1) << sy).min(b1y as u64).max(j0 as u64) as u32;
        PrecinctBand { cb: [i0, j0, i1, j1] }
    }
    /// The rectangle of code-block (i, j) of a band, in band coordinates.
    pub fn block_rect(band: &Band, i: u32, j: u32) -> [u32; 4] {
        // (the last one may end beyond what 32 bits count)
        let of = |i: u32, s: u8, a: u32, b: u32| ((i as u64) << s).clamp(a as u64, b as u64) as u32;
        let ([x0, y0, x1, y1], (xcb, ycb)) = (band.rect, (band.xcb, band.ycb));
        [of(i, xcb, x0, x1), of(j, ycb, y0, y1), of(i + 1, xcb, x0, x1), of(j + 1, ycb, y0, y1)]
    }
}
/// (exponent, mantissa) of a band (E-5 for derived quantization).
fn step(q: &Quant, index: usize, nl: u32, nb: u32) -> Result<(u8, u16)> {
    match q.style {
        1 => {
            let (e0, m0) = q.steps[0];
            let e = e0 as i32 - nl as i32 + nb as i32;
            if e < 0 {
                return Err(damaged("a derived quantization step below 0"));
            }
            Ok((e as u8, m0))
        }
        _ => q.steps.get(index).copied().ok_or_else(|| damaged(format!("no quantization step for sub-band {index}"))),
    }
}
