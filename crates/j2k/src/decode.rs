//! A codestream decoded: tiles, packets, code-blocks, dequantization, wavelets, the component transform (T.800 Annexes B, D, E, F, G).
use crate::dwt::{self, Level};
use crate::header::{self, HT, Header, TilePart};
use crate::t1::{self, Flags};
use crate::t2::{self, Bits};
use crate::tile::{Kind, TileComp};
use crate::{Component, Error, Image, Options, Result, damaged};
use rayon::prelude::*;

/// Decodes a codestream (from SOC to EOC).
pub fn decode(data: &[u8], o: &Options) -> Result<Image> {
    let h = header::read(data)?;
    let siz = &h.siz;
    let k = o.reduce as u32;
    let red = |c: u32, s: u32| -> u32 { ((c as u64 + (1u64 << s) - 1) >> s) as u32 };
    let mut comps: Vec<Component> = siz
        .comps
        .iter()
        .map(|c| {
            let (x0, y0) = (red(siz.x0.div_ceil(c.dx as u32), k), red(siz.y0.div_ceil(c.dy as u32), k));
            let (x1, y1) = (red(siz.x1.div_ceil(c.dx as u32), k), red(siz.y1.div_ceil(c.dy as u32), k));
            let (w, h) = (x1 - x0, y1 - y0);
            Component {
                width: w,
                height: h,
                x0,
                y0,
                dx: c.dx,
                dy: c.dy,
                bits: c.bits,
                signed: c.signed,
                data: vec![0; w as usize * h as usize],
            }
        })
        .collect();
    // tile-parts by tile, and the packed headers of each from PPM in the order of the codestream
    let tiles = (siz.tiles_x() * siz.tiles_y()) as usize;
    let mut by_tile: Vec<Vec<(usize, &TilePart)>> = vec![vec![]; tiles];
    let mut packed: Vec<Vec<u8>> = vec![vec![]; tiles];
    let mut ppm_at = 0usize;
    for (i, tp) in h.parts.iter().enumerate() {
        by_tile[tp.tile as usize].push((i, tp));
        if let Some(ppm) = &h.ppm {
            let n = ppm
                .get(ppm_at..ppm_at + 4)
                .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
                .ok_or_else(|| damaged("PPM holds fewer headers than there are tile-parts"))?;
            let d = ppm.get(ppm_at + 4..ppm_at + 4 + n).ok_or_else(|| damaged("PPM is cut short"))?;
            packed[tp.tile as usize].extend_from_slice(d);
            ppm_at += 4 + n;
        }
    }
    let damaged_tiles = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<Result<(usize, Vec<TileOut>)>> = by_tile
        .par_iter()
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(t, parts)| {
            let mut parts = parts.clone();
            parts.sort_by_key(|p| (p.1.index, p.0));
            let parts: Vec<&TilePart> = parts.iter().map(|p| p.1).collect();
            let (out, whole) = tile(data, &h, t as u32, &parts, h.ppm.as_ref().map(|_| &packed[t][..]), o, &mut None)?;
            if !whole {
                damaged_tiles.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok((t, out))
        })
        .collect();
    let mut seen = 0;
    for r in done {
        let (_, outs) = r?;
        seen += 1;
        for (c, t) in outs.into_iter().enumerate() {
            let comp = &mut comps[c];
            let (w, hgt) = (t.rect[2] - t.rect[0], t.rect[3] - t.rect[1]);
            // (a tile that is the whole component is it)
            if (t.rect[0], t.rect[1], w, hgt) == (comp.x0, comp.y0, comp.width, comp.height) && t.data.len() == comp.data.len() {
                comp.data = t.data;
                continue;
            }
            for y in 0..hgt {
                let dy = (t.rect[1] + y - comp.y0) as usize;
                let dx = (t.rect[0] - comp.x0) as usize;
                let row = &mut comp.data[dy * comp.width as usize + dx..][..w as usize];
                row.copy_from_slice(&t.data[(y * w) as usize..((y + 1) * w) as usize]);
            }
        }
    }
    let missing = tiles - seen;
    Ok(Image {
        width: siz.x1 - siz.x0,
        height: siz.y1 - siz.y0,
        components: comps,
        damaged: damaged_tiles.into_inner() + missing,
        rsiz: siz.rsiz,
    })
}

pub(crate) struct TileOut {
    pub rect: [u32; 4],
    pub data: Vec<i32>,
}

/// A code-block to decode: where its coefficients go.
struct Job<'a> {
    comp: usize,
    blk: &'a t2::Block,
    kind: Kind,
    mb: u8,
    roi: u8,
    style: u8,
    w: usize,
    h: usize,
    /// Its place in the tile-component's buffer.
    at: usize,
    step: f32,
}

/// Decodes a tile. With `before` the irreversible coefficients are given there as they are before the wavelets, and nothing else is done.
fn tile(
    data: &[u8],
    h: &Header,
    t: u32,
    parts: &[&TilePart],
    ppm: Option<&[u8]>,
    o: &Options,
    before: &mut Option<(Vec<crate::CoefficientPlane>, bool)>,
) -> Result<(Vec<TileOut>, bool)> {
    let siz = &h.siz;
    let tp = header::resolve(h, parts);
    let rect = siz.tile_rect(t);
    let tcs: Vec<TileComp> =
        (0..siz.comps.len()).map(|c| TileComp::new(rect, siz.comps[c], &tp.coding[c], &tp.quant[c], tp.roi[c])).collect::<Result<_>>()?;
    for tc in &tcs {
        if (tc.coding.levels as u32) < o.reduce as u32 {
            return Err(Error::Unsupported(format!(
                "a tile has {} levels: it cannot be made {} times smaller",
                tc.coding.levels,
                1 << o.reduce
            )));
        }
        if tc.coding.style & HT != 0 && tc.coding.style & header::MIXED != 0 {
            return Err(Error::Unsupported("code-blocks of mixed Part 1 and HT coding".into()));
        }
    }
    let mut precs = t2::Precincts::new();
    // the packets' bodies, and where their headers are
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(&data[p.body.clone()]);
    }
    let mut ppt = Vec::new();
    let mut ppts: Vec<&(u8, Vec<u8>)> = parts.iter().flat_map(|p| p.ppt.iter()).collect();
    ppts.sort_by_key(|p| p.0);
    for p in ppts {
        ppt.extend_from_slice(&p.1);
    }
    let headers: Option<&[u8]> = if !ppt.is_empty() { Some(&ppt) } else { ppm };
    let mut hb = Bits::new(headers.unwrap_or(&body), 0);
    let mut at = 0usize;
    let mut whole = true;
    t2::each(&tcs, rect, &tp.global, &tp.poc, &mut |p| {
        let tc = &tcs[p.comp as usize];
        if tp.global.sop && body.get(at..at + 2) == Some(&[0xff, 0x91]) {
            at += 6;
        }
        let r = match headers {
            Some(_) => t2::read_packet(&mut hb, &body, &mut at, p, tc, &mut precs, &tp.global, false),
            None => {
                let mut b = Bits::new(&body, at);
                t2::read_packet(&mut b, &body, &mut at, p, tc, &mut precs, &tp.global, true)
            }
        };
        // what came before is decoded; the rest of the tile is missing
        whole = r.is_ok();
        whole
    });
    // code-blocks
    let k = o.reduce as usize;
    let mut sizes = vec![];
    for tc in &tcs {
        let top = &tc.resolutions[tc.resolutions.len() - 1 - k];
        sizes.push(((top.rect[2] - top.rect[0]) as usize, (top.rect[3] - top.rect[1]) as usize));
    }
    let mut jobs = vec![];
    for (&(c, r, p), bands) in &precs {
        let (c, r) = (c as usize, r as usize);
        let tc = &tcs[c];
        if r >= tc.resolutions.len() - k {
            continue;
        }
        let stride = sizes[c].0;
        // where the bands of this resolution begin in the buffer
        let (lw, lh) = if r == 0 {
            (0, 0)
        } else {
            let lo = &tc.resolutions[r - 1].rect;
            ((lo[2] - lo[0]) as usize, (lo[3] - lo[1]) as usize)
        };
        for (b, (band, st)) in tc.resolutions[r].bands.iter().zip(bands).enumerate() {
            let (ox, oy) = match band.kind {
                Kind::LL => (0, 0),
                Kind::HL => (lw, 0),
                Kind::LH => (0, lh),
                Kind::HH => (lw, lh),
            };
            let pb = tc.precinct_band(r, b, p);
            for (n, blk) in st.blocks.iter().enumerate() {
                if !blk.included || blk.segs.is_empty() {
                    continue;
                }
                let (i, j) = (pb.cb[0] + n as u32 % pb.w(), pb.cb[1] + n as u32 / pb.w());
                let br = TileComp::block_rect(band, i, j);
                let at = (oy + (br[1] - band.rect[1]) as usize) * stride + ox + (br[0] - band.rect[0]) as usize;
                jobs.push(Job {
                    comp: c,
                    blk,
                    kind: band.kind,
                    mb: band.mb,
                    roi: tc.roi,
                    style: tc.coding.style,
                    w: (br[2] - br[0]) as usize,
                    h: (br[3] - br[1]) as usize,
                    at,
                    step: band.step,
                });
            }
        }
    }
    let decoded: Vec<(usize, Result<Vec<i32>>)> = jobs
        .par_iter()
        .enumerate()
        .map_init(
            || Flags::new(64, 64),
            |fl, (n, j)| {
                let mut out = vec![0i32; j.w * j.h];
                let r = block(j, &mut out, fl);
                (n, r.map(|()| out))
            },
        )
        .collect();
    let rev: Vec<bool> = tcs.iter().map(|t| t.coding.reversible).collect();
    let mut ints: Vec<Vec<i32>> = vec![];
    let mut floats: Vec<Vec<f32>> = vec![];
    for (c, s) in sizes.iter().enumerate() {
        if rev[c] {
            ints.push(vec![0; s.0 * s.1]);
            floats.push(vec![]);
        } else {
            ints.push(vec![]);
            floats.push(vec![0.0; s.0 * s.1]);
        }
    }
    for (n, r) in decoded {
        let j = &jobs[n];
        let v = match r {
            Ok(v) => v,
            Err(_) => {
                whole = false;
                continue;
            }
        };
        let stride = sizes[j.comp].0;
        if rev[j.comp] {
            let buf = &mut ints[j.comp];
            for y in 0..j.h {
                for (d, s) in buf[j.at + y * stride..][..j.w].iter_mut().zip(&v[y * j.w..(y + 1) * j.w]) {
                    *d = *s / 2;
                }
            }
        } else {
            let buf = &mut floats[j.comp];
            let q = j.step / 2.0;
            for y in 0..j.h {
                for (d, s) in buf[j.at + y * stride..][..j.w].iter_mut().zip(&v[y * j.w..(y + 1) * j.w]) {
                    *d = *s as f32 * q;
                }
            }
        }
    }
    if let Some(b) = before.as_mut() {
        if rev.iter().any(|r| *r != rev[0]) {
            return Err(Error::Unsupported("coefficients of reversible and irreversible components together".into()));
        }
        b.0 = tcs
            .iter()
            .zip(floats.into_iter().zip(ints))
            .enumerate()
            .map(|(c, (tc, (data, ints)))| crate::CoefficientPlane {
                data,
                ints,
                reversible: rev[c],
                stride: sizes[c].0,
                width: sizes[c].0 as u32,
                height: sizes[c].1 as u32,
                levels: (1..tc.resolutions.len() - k).map(|r| tc.resolutions[r].rect).collect(),
                bits: tc.comp.bits,
                signed: tc.comp.signed,
            })
            .collect();
        b.1 = tp.global.mct == 1 && tcs.len() >= 3;
        return Ok((vec![], whole));
    }
    // wavelets
    tcs.par_iter().zip(ints.par_iter_mut().zip(floats.par_iter_mut())).enumerate().for_each(|(c, (tc, (iv, fv)))| {
        let stride = sizes[c].0;
        for r in 1..tc.resolutions.len() - k {
            let rr = tc.resolutions[r].rect;
            let l = Level { x0: rr[0], y0: rr[1], x1: rr[2], y1: rr[3] };
            if rev[c] {
                dwt::inverse(iv, stride, l);
            } else {
                dwt::inverse(fv, stride, l);
            }
        }
    });
    // the component transform (G.2, G.3)
    if tp.global.mct == 1 && tcs.len() >= 3 {
        if sizes[0] != sizes[1] || sizes[0] != sizes[2] {
            return Err(damaged("the component transform of components of other sizes"));
        }
        if rev[0] && rev[1] && rev[2] {
            let (a, rest) = ints.split_at_mut(1);
            let (b, c) = rest.split_at_mut(1);
            crate::mct::inv_rct(&mut a[0], &mut b[0], &mut c[0]);
        } else if !rev[0] && !rev[1] && !rev[2] {
            let (a, rest) = floats.split_at_mut(1);
            let (b, c) = rest.split_at_mut(1);
            crate::mct::inv_ict(&mut a[0], &mut b[0], &mut c[0]);
        } else {
            return Err(Error::Unsupported("a component transform of reversible and irreversible components".into()));
        }
    }
    // level shift and range (G.1.2)
    let outs = tcs
        .iter()
        .enumerate()
        .map(|(c, tc)| {
            let top = tc.resolutions[tc.resolutions.len() - 1 - k].rect;
            let comp = tc.comp;
            let (lo, hi) =
                if comp.signed { (-(1i64 << (comp.bits - 1)), (1i64 << (comp.bits - 1)) - 1) } else { (0, (1i64 << comp.bits) - 1) };
            let shift = if comp.signed { 0 } else { 1i64 << (comp.bits - 1) };
            let data: Vec<i32> = if rev[c] {
                ints[c].iter().map(|v| (*v as i64 + shift).clamp(lo, hi) as i32).collect()
            } else {
                floats[c].iter().map(|v| ((v.round_ties_even() as i64) + shift).clamp(lo, hi) as i32).collect()
            };
            TileOut { rect: top, data }
        })
        .collect();
    Ok((outs, whole))
}

/// The coefficients of a codestream of one tile whose components are not subsampled and all of one wavelet, before the wavelets; None when it
/// is another one.
pub fn coefficients(data: &[u8], o: &Options) -> Result<Option<crate::Coefficients>> {
    let h = header::read(data)?;
    let siz = &h.siz;
    if siz.tiles_x() * siz.tiles_y() != 1 || siz.comps.iter().any(|c| (c.dx, c.dy) != (1, 1)) || h.ppm.is_some() {
        return Ok(None);
    }
    let parts: Vec<&TilePart> = {
        let mut p: Vec<(usize, &TilePart)> = h.parts.iter().enumerate().collect();
        p.sort_by_key(|p| (p.1.index, p.0));
        p.into_iter().map(|p| p.1).collect()
    };
    if parts.is_empty() {
        return Ok(None);
    }
    let tp = header::resolve(&h, &parts);
    if tp.coding.iter().any(|c| c.reversible != tp.coding[0].reversible) {
        return Ok(None);
    }
    let mut before = Some((vec![], false));
    let (_, whole) = tile(data, &h, 0, &parts, None, o, &mut before)?;
    let (planes, mct) = before.expect("filled");
    Ok(Some(crate::Coefficients {
        width: siz.x1 - siz.x0,
        height: siz.y1 - siz.y0,
        planes,
        mct,
        damaged: (!whole) as usize,
        rsiz: siz.rsiz,
    }))
}

fn block(j: &Job, out: &mut [i32], fl: &mut Flags) -> Result<()> {
    let b = j.blk;
    // (32 bits hold no more; Table A.26 lets a region be shifted by up to 255)
    if j.mb as u32 + j.roi as u32 > 37 {
        return Err(damaged(format!("{} bit-planes and a region of interest {} above them", j.mb, j.roi)));
    }
    if j.style & HT != 0 {
        let cleanup = b.segs[0].1 as usize;
        let passes = b.passes() as u8;
        let coded = pn_htj2k::Coded {
            data: &b.data,
            cleanup,
            passes,
            mb: j.mb + j.roi,
            zero: b.zero,
            width: j.w,
            height: j.h,
            causal: j.style & header::CAUSAL != 0,
        };
        let lsb = pn_htj2k::decode(&coded, out, j.w).map_err(|e| damaged(e.to_string()))?;
        // to the doubled values of the Part 1 coder: twice the index, and the middle of what is not known (half a step below bit-plane 0)
        let half = 1i32 << lsb;
        for v in out.iter_mut() {
            if *v != 0 {
                let m = (v.unsigned_abs() as i32) * 2 + half;
                *v = if *v < 0 { -m } else { m };
            }
        }
    } else {
        if fl.w != j.w || fl.h != j.h {
            *fl = Flags::new(j.w, j.h);
        }
        let p0 = j.mb as i32 + j.roi as i32 - 1 - b.zero as i32;
        t1::decode(&b.data, &b.segs, p0, t1::Style { style: j.style, band: t1::band_index(j.kind) }, j.w, j.h, out, fl)?;
    }
    if j.roi > 0 {
        // H.1: what has a bit in the planes of the region (an index of 2^roi or more) was shifted up; the values here are doubled indices
        let t = 2i64 << (j.roi as u32);
        for v in out.iter_mut() {
            let m = v.unsigned_abs() as i64;
            if m >= t {
                let s = (m >> j.roi) as i32;
                *v = if *v < 0 { -s } else { s };
            }
        }
    }
    Ok(())
}
