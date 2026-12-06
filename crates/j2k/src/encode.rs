//! The encoder: component transform, wavelets and quantization (`fwd`, or a GPU's that does the same), the block coder of Part 1 (`t1enc`) or of
//! HTJ2K, rate allocation over the whole picture and packets (`rate`), tile-parts, TLM. What is the same for every picture of a size is made once
//! (`Encoder`).
use crate::dwt;
use crate::fwd::{self, Scale, Scales};
use crate::header::{Coding, Comp, Global, Poc, Quant, Siz};
use crate::rate::{self, Block, Over, Pack, Packet, Rates};
use crate::t1::band_index;
use crate::t1enc::{Coders, FRAC, Job, SIGN};
use crate::tile::{Kind, TileComp};
use crate::{Error, Result, t2};
use rayon::prelude::*;

/// How tile-parts are cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileParts {
    One,
    /// A new one where the component changes (DCI: one per component; with POC, one per component and progression).
    ByComponent,
    ByResolution,
}
#[derive(Clone, Debug)]
pub struct Settings {
    /// 5/3 on integers (lossless when nothing is cut) or 9/7 on floats.
    pub reversible: bool,
    pub levels: u8,
    /// Code-block width and height exponents.
    pub block: (u8, u8),
    /// (PPx, PPy) from the lowest resolution up; the last holds for those above it. Empty: one precinct per resolution.
    pub precincts: Vec<(u8, u8)>,
    /// 0 LRCP, 1 RLCP, 2 RPCL, 3 PCRL, 4 CPRL.
    pub order: u8,
    /// The component transform on the first three components (RCT or ICT, as the wavelet is).
    pub mct: bool,
    pub tile: Option<(u32, u32)>,
    pub guard: u8,
    /// The block coder of HTJ2K (T.814) in place of that of Part 1.
    pub ht: bool,
    pub rsiz: u16,
    pub tlm: bool,
    pub tile_parts: TileParts,
    pub poc: Vec<Poc>,
    pub sop: bool,
    pub eph: bool,
    /// The most bytes of the codestream.
    pub budget: Option<usize>,
    /// The most bytes that one component may have (its tile-parts, DCI).
    pub component_budget: Option<usize>,
    /// Quantization step of the 9/7 path, in code values of 12 bits (of a picture of 10 bits a quarter of its own, of 16 bits 16 of them); what the
    /// rate allocation cuts is on top of it, and cut by a budget a coarser step gives the same picture with fewer passes coded.
    pub step: f32,
    /// Quantization derived from the step of the lowest band (T.800 E-5) in place of a step for every band (9/7 only).
    pub derived: bool,
    /// A region of interest (T.800 Annex H, Maxshift; Part 1 code-blocks only).
    pub roi: Option<Roi>,
}
/// A region of interest: the coefficients of one component whose place lies in a rectangle (x0, y0, x1, y1 on the grid of that component) are
/// shifted above every other one (H.2), so that they are coded first and a budget cuts the rest first. The shift is the least that H-6 allows: the
/// bit-planes of the largest coefficient outside of the region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roi {
    pub component: u16,
    pub rect: [u32; 4],
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            reversible: true,
            levels: 5,
            block: (6, 6),
            precincts: vec![],
            order: 0,
            mct: true,
            tile: None,
            guard: 2,
            ht: false,
            rsiz: 0,
            tlm: false,
            tile_parts: TileParts::One,
            poc: vec![],
            sop: false,
            eph: false,
            budget: None,
            component_budget: None,
            step: 1.0,
            derived: false,
            roi: None,
        }
    }
}
/// One component to encode: samples on its own grid, row by row (unsigned 0 to 2^bits − 1, or signed).
#[derive(Clone, Copy, Debug)]
pub struct Plane<'a> {
    pub data: &'a [i32],
    pub dx: u8,
    pub dy: u8,
    pub bits: u8,
    pub signed: bool,
}
#[derive(Clone, Debug)]
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    pub planes: Vec<Plane<'a>>,
}

/// A band of a tile-component, as the encoder sees it.
struct Band {
    comp: usize,
    res: usize,
    kind: Kind,
    mb: u8,
    /// What a squared quantization step of it weighs in the picture.
    weight: f32,
}
/// A code-block: its band, where it lies in the transformed tile-component, its size.
struct Place {
    band: u32,
    at: usize,
    w: u16,
    h: u16,
}
struct Tile {
    index: u32,
    tcs: Vec<TileComp>,
    bands: Vec<Band>,
    places: Vec<Place>,
    packs: Vec<Pack>,
    /// Of every component, what a resolution's coefficients are made with.
    scales: Vec<Vec<Scales>>,
}
/// Codes pictures of one size, one after the other or several at once.
pub struct Encoder {
    set: Settings,
    siz: Siz,
    coding: Coding,
    quants: Vec<Quant>,
    global: Global,
    tiles: Vec<Tile>,
}
/// A component of a picture that something else transforms and quantizes (`Encoder::plan`, `Encoder::code`): a tile that covers it, from its first
/// sample on.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Width and height of every resolution, from the lowest up.
    pub resolutions: Vec<(u32, u32)>,
    /// What makes the coefficients of HL, LH and HH of each (of the lowest: of its LL, in all three): what they are multiplied with, the largest magnitude.
    pub scales: Vec<[(f32, u32); 3]>,
}

/// Codes one picture.
pub fn encode(p: &Picture, s: &Settings) -> Result<Vec<u8>> {
    let comps: Vec<Comp> = p.planes.iter().map(|q| Comp { bits: q.bits, signed: q.signed, dx: q.dx, dy: q.dy }).collect();
    Encoder::new(p.width, p.height, &comps, s)?.encode(p)
}

impl Encoder {
    pub fn new(width: u32, height: u32, comps: &[Comp], s: &Settings) -> Result<Encoder> {
        check(width, height, comps, s)?;
        let (tw, th) = s.tile.unwrap_or((width, height));
        let siz = Siz { rsiz: s.rsiz, x1: width, y1: height, x0: 0, y0: 0, tw, th, tx0: 0, ty0: 0, comps: comps.to_vec() };
        let mut precincts = vec![(15u8, 15u8); s.levels as usize + 1];
        for (r, pp) in precincts.iter_mut().enumerate() {
            if let Some(v) = s.precincts.get(r).or(s.precincts.last()) {
                *pp = *v;
            }
        }
        let coding = Coding {
            levels: s.levels,
            xcb: s.block.0,
            ycb: s.block.1,
            style: if s.ht { crate::header::HT } else { 0 },
            reversible: s.reversible,
            precincts,
        };
        let quants: Vec<Quant> = comps.iter().map(|c| quant(c, s, s.mct && comps.len() >= 3)).collect();
        let global = Global { sop: s.sop, eph: s.eph, order: s.order, layers: 1, mct: (s.mct && comps.len() >= 3) as u8 };
        let tiles = (0..siz.tiles_x() * siz.tiles_y()).map(|t| tile(t, &siz, &coding, &quants, &global, s)).collect::<Result<_>>()?;
        Ok(Encoder { set: s.clone(), siz, coding, quants, global, tiles })
    }
    /// What makes the coefficients that `code` takes. None: they are made here alone (several tiles, a region of interest).
    pub fn plan(&self) -> Option<Vec<Plan>> {
        let [t] = &self.tiles[..] else { return None };
        if self.set.roi.is_some() {
            return None;
        }
        let of = |(tc, s): (&TileComp, &Vec<Scales>)| Plan {
            resolutions: tc.resolutions.iter().map(|r| (r.rect[2] - r.rect[0], r.rect[3] - r.rect[1])).collect(),
            scales: s.iter().map(|s| s.map(|s| (s.mul, s.most))).collect(),
        };
        Some(t.tcs.iter().zip(&t.scales).map(of).collect())
    }
    /// Codes the coefficients of a picture, transformed and quantized as `plan` says: of every component its sub-bands where T.800 F.3 places them
    /// (as many coefficients across as the component is wide), each its magnitude with four bits below the quantization index and its sign in bit 31.
    pub fn code(&self, planes: &[&[u32]]) -> Result<Vec<u8>> {
        let [t] = &self.tiles[..] else { return Err(Error::Unsupported("coefficients of several tiles".into())) };
        if planes.len() != t.tcs.len() || planes.iter().zip(&t.tcs).any(|(p, tc)| p.len() != area(tc)) {
            return Err(Error::Unsupported("coefficients of another size".into()));
        }
        self.single(t, planes, None)
    }
    pub fn encode(&self, p: &Picture) -> Result<Vec<u8>> {
        let same = |(q, c): (&Plane, &Comp)| (q.bits, q.signed, q.dx, q.dy) == (c.bits, c.signed, c.dx, c.dy);
        let form = (p.width, p.height, p.planes.len()) == (self.siz.x1, self.siz.y1, self.siz.comps.len());
        if !form || !p.planes.iter().zip(&self.siz.comps).all(same) {
            return Err(Error::Unsupported("a picture of another size or form than the encoder was made for".into()));
        }
        for (i, q) in p.planes.iter().enumerate() {
            let n = p.width.div_ceil(q.dx as u32) as usize * p.height.div_ceil(q.dy as u32) as usize;
            if q.data.len() != n {
                return Err(Error::Unsupported(format!("component {i} has {} samples, not {n}", q.data.len())));
            }
        }
        let roi = match self.set.roi {
            Some(r) => Some((r, self.shift(p, &r)?)),
            None => None,
        };
        let coefficients = |t: &Tile| -> Vec<Vec<u32>> {
            let mut c = self.transformed(p, t);
            if let Some((r, shift)) = roi {
                each_coefficient(&t.tcs[r.component as usize], |kind, level, u, v, k| {
                    if inside(&r, kind, level, u, v) {
                        // (Maxshift: what is of the region lies above every bit-plane of the rest)
                        let m = &mut c[r.component as usize][k];
                        let x = *m & !SIGN;
                        *m = (*m & SIGN) | ((x >> FRAC) << (FRAC + shift as u32)) | (x & ((1 << FRAC) - 1));
                    }
                });
            }
            c
        };
        if let [t] = &self.tiles[..] {
            let c = coefficients(t);
            return self.single(t, &slices(&c), roi);
        }
        let none = vec![0.0; self.siz.comps.len()];
        let code = |t: &Tile| self.blocks(t, &slices(&coefficients(t)), roi.map_or(0, |r| r.1), None, &none, false);
        self.finish(self.tiles.iter().map(code).collect(), none.clone(), &|_, _| vec![], roi)
    }
    /// The blocks of a picture of one tile, coded as far as its bytes ask for, and the codestream.
    ///
    /// A few blocks, chosen among those of every band, are coded first: what they would take at every slope says at which slope the bytes run out,
    /// about, and the rest is coded only so far. What is coded depends on nothing but the picture.
    fn single(&self, t: &Tile, planes: &[&[u32]], roi: Option<(Roi, u8)>) -> Result<Vec<u8>> {
        let s = &self.set;
        let shift = roi.map_or(0, |r| r.1);
        let code = |which: Option<&[u32]>, least: &[f32], few: bool| self.blocks(t, planes, shift, which, least, few);
        let mut least = vec![0.0f32; self.siz.comps.len()];
        if s.budget.is_none() || t.places.len() < 1000 || roi.is_some() {
            return self.finish(vec![code(None, &least, false)], least, &|w, l| code(Some(w), l, false), roi);
        }
        // the blocks of the lowest resolutions, and one of 32 of the others
        let band = |i: u32| &t.bands[t.places[i as usize].band as usize];
        let low = |i: u32| band(i).res < 3;
        let (some, rest): (Vec<u32>, Vec<u32>) = (0..t.places.len() as u32).partition(|i| low(*i) || first(*i));
        let times = t.places.len() as f64 / some.iter().filter(|i| !low(**i)).count().max(1) as f64;
        let stands = |i: u32| if low(i) { 1.0 } else { times };
        let guess = self.guess(t, planes, &some, &stands);
        let blocks = code(Some(&some), &guess, false);
        let parts: Vec<_> = some.iter().zip(&blocks).map(|(i, b)| (b, band(*i).comp, stands(*i))).collect();
        least = rate::slopes(&parts, least.len(), s.budget, s.component_budget);
        least.iter_mut().for_each(|l| *l *= SURE);
        let mut all: Vec<Block> = Vec::new();
        all.resize_with(t.places.len(), Block::default);
        for (i, b) in some.into_iter().zip(blocks) {
            all[i as usize] = b;
        }
        for (b, i) in code(Some(&rest), &least, true).into_iter().zip(rest) {
            all[i as usize] = b;
        }
        self.finish(vec![all], least, &|w, l| code(Some(w), l, false), roi)
    }
    /// A slope of every component that is surely below that at which the bytes run out, from the sizes of the coefficients of some blocks alone.
    fn guess(&self, t: &Tile, planes: &[&[u32]], some: &[u32], stands: &dyn Fn(u32) -> f64) -> Vec<f32> {
        // coefficients by their size in the picture, in half octaves from 2^-32 on
        let nc = self.siz.comps.len();
        let mut n = vec![[0.0f64; 160]; nc];
        for i in some {
            let p = &t.places[*i as usize];
            let b = &t.bands[p.band as usize];
            let stride = (t.tcs[b.comp].rect[2] - t.tcs[b.comp].rect[0]) as usize;
            let mut of = [0u32; 33];
            for y in 0..p.h as usize {
                for x in &planes[b.comp][p.at + y * stride..][..p.w as usize] {
                    of[(32 - (x & !SIGN).leading_zeros()) as usize] += 1;
                }
            }
            let w = b.weight.log2().round() as i32;
            for (e, k) in of.iter().enumerate().skip(FRAC as usize + 1) {
                n[b.comp][(2 * (e as i32 - FRAC as i32 - 1) + w + 64).clamp(0, 159) as usize] += *k as f64 * stands(*i);
            }
        }
        // what they take when they are coded down to a size: the bits from there up, and some more for where they lie and their signs
        let bytes = |n: &[f64; 160]| {
            (0..160).map(|d| n[d..].iter().enumerate().map(|(k, n)| n * (k as f64 / 2.0 + 3.0)).sum::<f64>() / 8.0).collect()
        };
        let bytes: Vec<Vec<f64>> = n.iter().map(bytes).collect();
        let slope = |d: usize| if d == 0 { 0.0 } else { 2f32.powi(d as i32 - 64) * GUESS };
        rate::steps(&bytes, self.set.budget, self.set.component_budget).into_iter().map(slope).collect()
    }
    /// The shift of the region (H.2.2): the bit-planes of the largest coefficient outside of it, in every tile.
    fn shift(&self, p: &Picture, r: &Roi) -> Result<u8> {
        let c = r.component as usize;
        // (bit-planes of the largest index outside of the region and inside of it)
        let (mut out, mut ins) = (0u32, 0u32);
        for t in &self.tiles {
            let v = self.transformed(p, t);
            each_coefficient(&t.tcs[c], |kind, level, x, y, k| {
                let n = 32 - ((v[c][k] & !SIGN) >> FRAC).leading_zeros();
                if inside(r, kind, level, x, y) { ins = ins.max(n) } else { out = out.max(n) }
            });
        }
        // the magnitudes of the block coder (31 bits, FRAC of them below an index) and of the decoder (30 bit-planes of a band)
        let top = self.quants[c].steps.iter().map(|(e, _)| self.set.guard as u32 + *e as u32 - 1).max().unwrap_or(0);
        if ins + out + FRAC > 31 || top + out > 30 {
            return Err(Error::Unsupported(format!("a region of interest shifted by {out} above {top} bit-planes")));
        }
        Ok(out as u8)
    }
    /// The coefficients of a tile.
    fn transformed(&self, p: &Picture, t: &Tile) -> Vec<Vec<u32>> {
        if self.set.reversible { self.transformed_as::<i32>(p, t) } else { self.transformed_as::<f32>(p, t) }
    }
    fn transformed_as<T: fwd::Value>(&self, p: &Picture, t: &Tile) -> Vec<Vec<u32>> {
        let mut v: Vec<Vec<T>> = t
            .tcs
            .iter()
            .zip(&p.planes)
            .map(|(tc, q)| {
                let stride = p.width.div_ceil(q.dx as u32) as usize;
                let (x, y) = (tc.rect[0] as usize, tc.rect[1] as usize);
                let size = ((tc.rect[2] - tc.rect[0]) as usize, (tc.rect[3] - tc.rect[1]) as usize);
                fwd::take(q.data, stride, (x, y), size, if q.signed { 0 } else { 1 << (q.bits - 1) })
            })
            .collect();
        if self.global.mct != 0 {
            fwd::colour(&mut v);
        }
        v.into_par_iter()
            .zip(&t.tcs)
            .zip(&t.scales)
            .map(|((v, tc), s)| {
                let rects: Vec<[u32; 4]> = tc.resolutions.iter().map(|r| r.rect).collect();
                fwd::analyse(v, &rects, s)
            })
            .collect()
    }
    /// Code-blocks of a tile, coded (`which`, or all). `least`: no lower slope will be asked for of a component (0: everything is coded); `few`:
    /// nor much higher ones (HT).
    fn blocks(&self, t: &Tile, planes: &[&[u32]], shift: u8, which: Option<&[u32]>, least: &[f32], few: bool) -> Vec<Block> {
        let cut = self.set.budget.is_some() || self.set.component_budget.is_some();
        let all: Vec<u32>;
        let which = match which {
            Some(w) => w,
            None => {
                all = (0..t.places.len() as u32).collect();
                &all
            }
        };
        let job = |i: &u32| {
            let p = &t.places[*i as usize];
            let b = &t.bands[p.band as usize];
            let stride = (t.tcs[b.comp].rect[2] - t.tcs[b.comp].rect[0]) as usize;
            let mb = b.mb + if self.set.roi.is_some_and(|r| r.component as usize == b.comp) { shift } else { 0 };
            let (v, band, least) = (&planes[b.comp][p.at..], band_index(b.kind), least[b.comp] / b.weight);
            (Job { v, stride, w: p.w as usize, h: p.h as usize, mb, band, least }, b.weight)
        };
        let blocks = which.par_chunks(48).map_init(Coders::default, |coders, some| {
            if self.set.ht {
                return some.iter().map(&job).map(|(j, weight)| Block::ht(&j, weight, cut, few)).collect::<Vec<Block>>();
            }
            let jobs: Vec<Job> = some.iter().map(|i| job(i).0).collect();
            coders.encode(&jobs).into_iter().zip(some).map(|(c, i)| Block::of(c, job(i).1, job(i).0.mb)).collect()
        });
        blocks.collect::<Vec<_>>().into_iter().flatten().collect()
    }
    /// Rate allocation, packets, headers. `least`: what the coder counted on; where a lower slope was found, the blocks that it cut are coded `again`.
    fn finish(
        &self,
        mut all: Vec<Vec<Block>>,
        mut least: Vec<f32>,
        again: &dyn Fn(&[u32], &[f32]) -> Vec<Block>,
        roi: Option<(Roi, u8)>,
    ) -> Result<Vec<u8>> {
        let s = &self.set;
        let packs: Vec<&[Pack]> = self.tiles.iter().map(|t| &t.packs[..]).collect();
        let head = self.main_header(roi);
        let parts: usize = self.tiles.iter().map(|t| t.packs.iter().filter(|p| p.first).count()).sum();
        // SOT and SOD of every tile-part, TLM, EOC
        let tlm = if s.tlm { 6 + parts * if self.tiles.len() > 255 { 6 } else { 5 } } else { 0 };
        let rates = Rates {
            packs: &packs,
            comps: self.siz.comps.len(),
            fixed: head.len() + tlm + parts * 14 + 2,
            // (a component's bytes are those of its tile-parts: SOT and SOD count, as libdcp's verifier counts the limit of DCI)
            part: if s.tile_parts == TileParts::ByComponent { 14 } else { 0 },
            budget: s.budget,
            component: s.component_budget,
            sop: s.sop,
            eph: s.eph,
        };
        let packets = loop {
            let r = rates.allocate(&all);
            // (where nothing more can be cut there is nothing to add)
            let found = r.as_ref().map_or(vec![f32::MAX; least.len()], |a| a.lambda.clone());
            let short: Vec<bool> = least.iter().zip(&found).map(|(l, f)| *f < l * NEAR).collect();
            if short.contains(&true) {
                let t = &self.tiles[0];
                let which: Vec<u32> = (0..all[0].len() as u32)
                    .filter(|i| all[0][*i as usize].cut && short[t.bands[t.places[*i as usize].band as usize].comp])
                    .collect();
                for c in (0..least.len()).filter(|c| short[*c]) {
                    least[c] = if found[c] < least[c] / 64.0 { 0.0 } else { found[c] / 2.0 };
                }
                if !which.is_empty() {
                    for (b, i) in again(&which, &least).into_iter().zip(which) {
                        all[0][i as usize] = b;
                    }
                    continue;
                }
            }
            break r
                .map_err(|Over(n)| Error::Unsupported(format!("{n} bytes do not fit into the budget even with nothing but headers")))?
                .packets;
        };
        self.stream(head, &rates, &packets, &all)
    }
    /// Headers and packets, as they are sent.
    fn stream(&self, head: Vec<u8>, rates: &Rates, packets: &[Vec<Packet>], all: &[Vec<Block>]) -> Result<Vec<u8>> {
        let s = &self.set;
        // tile-parts: a new one where the packets say so
        let mut lengths: Vec<(u32, usize)> = vec![];
        for (t, packets) in self.tiles.iter().zip(packets) {
            for (k, p) in t.packs.iter().zip(packets) {
                if k.first {
                    lengths.push((t.index, 14));
                }
                if let Some(l) = lengths.last_mut() {
                    l.1 += p.len();
                }
            }
        }
        let mut o = head;
        o.reserve(rates.fixed + lengths.iter().map(|l| l.1).sum::<usize>());
        if s.tlm {
            // TLM (A.7.1): tile index of 8 or 16 bits, lengths of 32 bits
            let wide = self.tiles.len() > 255;
            let mut b = vec![0u8, if wide { 0x60 } else { 0x50 }];
            for (t, l) in &lengths {
                if wide {
                    b.extend_from_slice(&(*t as u16).to_be_bytes())
                } else {
                    b.push(*t as u8)
                }
                b.extend_from_slice(&(*l as u32).to_be_bytes());
            }
            segment(&mut o, 0xff55, &b);
        }
        let mut next = lengths.iter();
        for ((t, packets), blocks) in self.tiles.iter().zip(packets).zip(all) {
            let n = t.packs.iter().filter(|p| p.first).count();
            let mut i = 0u8;
            for (k, p) in t.packs.iter().zip(packets) {
                if k.first {
                    let l = next.next().map_or(14, |l| l.1);
                    o.extend_from_slice(&[0xff, 0x90, 0, 10]);
                    o.extend_from_slice(&(t.index as u16).to_be_bytes());
                    o.extend_from_slice(&(l as u32).to_be_bytes());
                    o.extend_from_slice(&[i, n as u8, 0xff, 0x93]);
                    i = i.wrapping_add(1);
                }
                p.write(k, blocks, &mut o);
            }
        }
        o.extend_from_slice(&[0xff, 0xd9]);
        Ok(o)
    }
    /// SOC, SIZ, CAP, COD, QCD, QCC, RGN and POC.
    fn main_header(&self, roi: Option<(Roi, u8)>) -> Vec<u8> {
        let (s, siz, coding, quants, g) = (&self.set, &self.siz, &self.coding, &self.quants, &self.global);
        let nc = siz.comps.len();
        let mut o = vec![0xff, 0x4f];
        let mut b = vec![];
        b.extend_from_slice(&siz.rsiz.to_be_bytes());
        for v in [siz.x1, siz.y1, siz.x0, siz.y0, siz.tw, siz.th, siz.tx0, siz.ty0] {
            b.extend_from_slice(&v.to_be_bytes());
        }
        b.extend_from_slice(&(nc as u16).to_be_bytes());
        for c in &siz.comps {
            b.extend_from_slice(&[(c.bits - 1) | if c.signed { 0x80 } else { 0 }, c.dx, c.dy]);
        }
        segment(&mut o, 0xff51, &b);
        if s.ht {
            // CAP (T.814 A.3): Part 15; Ccap15 says HT only, one set, irreversible or not, and the most bit-planes (as OpenJPH 0.26 writes it)
            let bmax = quants.iter().flat_map(|q| q.steps.iter().map(|(e, _)| q.guard as u32 + *e as u32 - 1)).max().unwrap_or(0);
            let bp = if bmax <= 8 {
                0
            } else if bmax < 28 {
                bmax - 8
            } else {
                13 + (bmax >> 2)
            };
            let ccap = (if s.reversible { 0 } else { 0x20 }) | bp as u16;
            let mut b = 0x0002_0000u32.to_be_bytes().to_vec();
            b.extend_from_slice(&ccap.to_be_bytes());
            segment(&mut o, 0xff50, &b);
        }
        let mut b = vec![(s.precincts.is_empty() as u8 ^ 1) | (s.sop as u8) << 1 | (s.eph as u8) << 2, g.order];
        b.extend_from_slice(&g.layers.to_be_bytes());
        b.push(g.mct);
        b.extend_from_slice(&[coding.levels, coding.xcb - 2, coding.ycb - 2, coding.style, coding.reversible as u8]);
        if !s.precincts.is_empty() {
            b.extend(coding.precincts.iter().map(|(x, y)| x | y << 4));
        }
        segment(&mut o, 0xff52, &b);
        let qbytes = |q: &Quant| -> Vec<u8> {
            let mut b = vec![q.style | q.guard << 5];
            for (e, m) in &q.steps {
                if q.style == 0 {
                    b.push(e << 3);
                } else {
                    b.extend_from_slice(&((*e as u16) << 11 | m).to_be_bytes());
                }
            }
            b
        };
        segment(&mut o, 0xff5c, &qbytes(&quants[0]));
        for (c, q) in quants.iter().enumerate().skip(1) {
            if q != &quants[0] {
                let mut b = if nc < 257 { vec![c as u8] } else { (c as u16).to_be_bytes().to_vec() };
                b.extend(qbytes(q));
                segment(&mut o, 0xff5d, &b);
            }
        }
        if let Some((r, shift)) = roi {
            // RGN (A.6.3): implicit, Maxshift
            let mut b = if nc < 257 { vec![r.component as u8] } else { r.component.to_be_bytes().to_vec() };
            b.extend_from_slice(&[0, shift]);
            segment(&mut o, 0xff5e, &b);
        }
        if !s.poc.is_empty() {
            let mut b = vec![];
            for p in &s.poc {
                b.push(p.rs);
                if nc < 257 {
                    b.push(p.cs as u8)
                } else {
                    b.extend_from_slice(&p.cs.to_be_bytes())
                }
                b.extend_from_slice(&p.lye.to_be_bytes());
                b.push(p.re);
                let ce = if p.ce >= 256 && nc < 257 { 0 } else { p.ce };
                if nc < 257 {
                    b.push(ce as u8)
                } else {
                    b.extend_from_slice(&ce.to_be_bytes())
                }
                b.push(p.order);
            }
            segment(&mut o, 0xff5f, &b);
        }
        o
    }
}
/// How much of the slopes that a few blocks let expect is counted on for the rest.
const SURE: f32 = 0.75;
/// How far below what was counted on a slope may be found before blocks are coded again.
const NEAR: f32 = 0.8;
/// The slope that a few blocks have where they run out of bytes is 4.7 to 7.3 times what their coefficients let expect (measured): this is surely less.
const GUESS: f32 = 2.5;

fn segment(o: &mut Vec<u8>, m: u16, body: &[u8]) {
    o.extend_from_slice(&m.to_be_bytes());
    o.extend_from_slice(&(body.len() as u16 + 2).to_be_bytes());
    o.extend_from_slice(body);
}
/// One block of 32 is coded before the others: which ones follows no pattern.
fn first(i: u32) -> bool {
    i.wrapping_mul(0x9e37_79b1) >> 27 == 0
}
fn slices(c: &[Vec<u32>]) -> Vec<&[u32]> {
    c.iter().map(Vec::as_slice).collect()
}
fn area(tc: &TileComp) -> usize {
    (tc.rect[2] - tc.rect[0]) as usize * (tc.rect[3] - tc.rect[1]) as usize
}
/// The geometry of a tile: its bands, code-blocks and packets.
fn tile(index: u32, siz: &Siz, coding: &Coding, quants: &[Quant], g: &Global, s: &Settings) -> Result<Tile> {
    let rect = siz.tile_rect(index);
    let tcs: Vec<TileComp> =
        (0..siz.comps.len()).map(|c| TileComp::new(rect, siz.comps[c], coding, &quants[c], 0)).collect::<Result<_>>()?;
    let (mut bands, mut places) = (vec![], vec![]);
    // the blocks of every band of every [component][resolution][precinct]: across, down, the first one
    let mut begin: Vec<Vec<Vec<Vec<(u32, u32, u32)>>>> = vec![];
    for (c, tc) in tcs.iter().enumerate() {
        let stride = (tc.rect[2] - tc.rect[0]) as usize;
        let mut of_comp = vec![];
        for (r, res) in tc.resolutions.iter().enumerate() {
            let first = bands.len();
            for band in &res.bands {
                let d = if s.reversible { 1.0 } else { band.step as f64 };
                let nm = norm(s.reversible, band.kind, band.level as u32);
                let weight = (d * d * nm * nm * comp_weight(c, g.mct != 0, s.reversible)) as f32;
                bands.push(Band { comp: c, res: r, kind: band.kind, mb: band.mb, weight });
            }
            let mut of_res = vec![];
            for pi in 0..res.npx * res.npy {
                let mut of_prec = vec![];
                for (b, band) in res.bands.iter().enumerate() {
                    let (ox, oy) = band_origin(tc, r, band.kind);
                    let pb = tc.precinct_band(r, b, pi);
                    of_prec.push((pb.w(), pb.h(), places.len() as u32));
                    for n in 0..pb.count() as u32 {
                        let br = TileComp::block_rect(band, pb.cb[0] + n % pb.w(), pb.cb[1] + n / pb.w());
                        places.push(Place {
                            band: (first + b) as u32,
                            at: (oy + (br[1] - band.rect[1]) as usize) * stride + ox + (br[0] - band.rect[0]) as usize,
                            w: (br[2] - br[0]) as u16,
                            h: (br[3] - br[1]) as u16,
                        });
                    }
                }
                of_res.push(of_prec);
            }
            of_comp.push(of_res);
        }
        begin.push(of_comp);
    }
    let mut last: Option<(u16, u8)> = None;
    let mut order = vec![];
    t2::each(&tcs, rect, g, &s.poc, &mut |p| {
        order.push(p);
        true
    });
    let packs: Vec<Pack> = order
        .into_iter()
        .enumerate()
        .map(|(i, pk)| {
            let key = match s.tile_parts {
                TileParts::One => None,
                TileParts::ByComponent => Some((pk.comp, 0)),
                TileParts::ByResolution => Some((0, pk.res)),
            };
            let first = i == 0 || key.is_some() && key != last;
            last = key;
            let lists = begin[pk.comp as usize][pk.res as usize][pk.prec as usize].clone();
            Pack { comp: pk.comp as usize, first, lists }
        })
        .collect();
    let scales = tcs.iter().map(|tc| scales(tc, s.reversible)).collect();
    Ok(Tile { index, tcs, bands, places, packs, scales })
}
/// What makes the coefficients of every resolution. 9/7 is lifted without its scaling (T.800 F.4.8.2: 1/K on the low samples, K on the high ones),
/// which is in here; a direction of one sample has none.
fn scales(tc: &TileComp, reversible: bool) -> Vec<Scales> {
    let nr = tc.resolutions.len();
    let mut out = vec![[Scale { mul: 0.0, most: 0 }; 3]; nr];
    let mut low = 1.0f64;
    for r in (0..nr).rev() {
        let res = &tc.resolutions[r];
        let (nx, ny) = (res.rect[2] - res.rect[0], res.rect[3] - res.rect[1]);
        let k = |n: u32, high: bool| match (n, high) {
            (1, _) => 1.0,
            (_, true) => dwt::K as f64,
            _ => 1.0 / dwt::K as f64,
        };
        for (b, band) in res.bands.iter().enumerate() {
            let f = match band.kind {
                Kind::LL => low,
                Kind::HL => low * k(nx, true) * k(ny, false),
                Kind::LH => low * k(nx, false) * k(ny, true),
                Kind::HH => low * k(nx, true) * k(ny, true),
            };
            let mul = if reversible { (1u32 << FRAC) as f32 } else { (f / band.step as f64 * (1u32 << FRAC) as f64) as f32 };
            // (no more bit-planes than the band has)
            let most = if band.mb as u32 + FRAC >= 31 { SIGN - 1 } else { ((1 << band.mb) - 1) << FRAC };
            out[r][b] = Scale { mul, most };
        }
        if res.bands.len() == 1 {
            out[r] = [out[r][0]; 3];
        }
        low *= k(nx, false) * k(ny, false);
    }
    out
}
/// Every coefficient of a tile-component: its band, level, place in the band's own coordinates, and index in the array.
fn each_coefficient(tc: &TileComp, mut f: impl FnMut(Kind, u8, u32, u32, usize)) {
    let stride = (tc.rect[2] - tc.rect[0]) as usize;
    for (r, res) in tc.resolutions.iter().enumerate() {
        for band in &res.bands {
            let (ox, oy) = band_origin(tc, r, band.kind);
            for v in band.rect[1]..band.rect[3] {
                for u in band.rect[0]..band.rect[2] {
                    f(band.kind, band.level, u, v, (oy + (v - band.rect[1]) as usize) * stride + ox + (u - band.rect[0]) as usize);
                }
            }
        }
    }
}
/// What is asked can be coded.
fn check(width: u32, height: u32, comps: &[Comp], s: &Settings) -> Result<()> {
    let no = |w: String| Err(Error::Unsupported(w));
    if comps.is_empty() || comps.len() > 16384 {
        return no(format!("{} components", comps.len()));
    }
    if width == 0 || height == 0 {
        return no("an empty picture".into());
    }
    for (i, q) in comps.iter().enumerate() {
        if !(1..=16).contains(&q.bits) || q.dx == 0 || q.dy == 0 {
            return no(format!("component {i}: {} bits sampled every {} by {}", q.bits, q.dx, q.dy));
        }
    }
    if s.levels > 32 || !(2..=10).contains(&s.block.0) || !(2..=10).contains(&s.block.1) || s.block.0 + s.block.1 > 12 {
        return no(format!("{} levels, code-blocks of 2^{} by 2^{}", s.levels, s.block.0, s.block.1));
    }
    if s.mct
        && comps.len() >= 3
        && (comps[1].dx, comps[1].dy, comps[2].dx, comps[2].dy) != (comps[0].dx, comps[0].dy, comps[0].dx, comps[0].dy)
    {
        return no("the component transform of components of other sizes".into());
    }
    if let Some(r) = s.roi
        && (r.component as usize >= comps.len() || s.ht || r.rect[0] >= r.rect[2] || r.rect[1] >= r.rect[3])
    {
        return no(format!(
            "a region of interest of component {} at {:?}{}",
            r.component,
            r.rect,
            if s.ht { " with HT code-blocks" } else { "" }
        ));
    }
    if s.order > 4 || s.guard > 7 || s.step <= 0.0 {
        return no("progression, guard bits or step out of their range".into());
    }
    if s.precincts.iter().enumerate().any(|(r, p)| p.0 > 15 || p.1 > 15 || (r > 0 || s.precincts.len() == 1) && (p.0 == 0 || p.1 == 0)) {
        return no("precincts out of their range".into());
    }
    Ok(())
}
/// The quantization of a component: reversible, the exponents of Table E.1's gains; irreversible, steps that make each band's error count the same
/// in the picture (the step divided by the norm of the band's synthesis).
fn quant(c: &Comp, s: &Settings, mct: bool) -> Quant {
    let mut steps = vec![];
    // a magnitude of Mb bits may have an exponent of Mb + 1 (T.814 Table 1, 7.6), and FFmpeg refuses that: with a bit of room (and one for the colour transform, whose
    // differences have one more: T.800 G.2) no exponent is larger than Mb. It costs a bit or two for each sub-band of a precinct
    let room = if s.ht { 1 + mct as i32 } else { 0 };
    for r in 0..=s.levels as u32 {
        let kinds: &[Kind] = if r == 0 { &[Kind::LL] } else { &[Kind::HL, Kind::LH, Kind::HH] };
        let nb = if r == 0 { s.levels as u32 } else { s.levels as u32 - r + 1 };
        for &k in kinds {
            let range = c.bits as i32 + k.gain() as i32;
            if s.reversible {
                steps.push(((range + room) as u8, 0));
            } else {
                let d = (s.step as f64 * 2f64.powi(c.bits as i32 - 12) / norm(false, k, nb)).max(1e-9);
                let e = d.log2().floor();
                let exp = (range - e as i32).clamp(0, 31);
                let mant = ((d / 2f64.powi(range - exp) - 1.0) * 2048.0).round().clamp(0.0, 2047.0) as u16;
                steps.push((exp as u8, mant));
            }
        }
    }
    if s.derived && !s.reversible {
        // (the others follow from that of LL: E-5)
        steps.truncate(1);
        return Quant { style: 1, guard: s.guard, steps };
    }
    Quant { style: if s.reversible { 0 } else { 2 }, guard: s.guard, steps }
}

/// The L2 norm of the synthesis of one coefficient of a band (what its error weighs in the picture).
pub(crate) fn norm(reversible: bool, k: Kind, level: u32) -> f64 {
    if level == 0 {
        return 1.0;
    }
    let (hx, hy) = match k {
        Kind::LL => (false, false),
        Kind::HL => (true, false),
        Kind::LH => (false, true),
        Kind::HH => (true, true),
    };
    norm1(reversible, hx, level) * norm1(reversible, hy, level)
}
fn norm1(reversible: bool, high: bool, level: u32) -> f64 {
    let n = 1usize << (level + 5);
    let mut x = vec![0f32; n];
    let band = n >> level;
    // the middle of the band
    x[if high { band + band / 2 } else { band / 2 }] = 1.0;
    for l in (1..=level).rev() {
        let len = n >> (l - 1);
        let nl = len / 2;
        let mut t = vec![0f32; len];
        for i in 0..len {
            t[i] = if i % 2 == 0 { x[i / 2] } else { x[nl + i / 2] };
        }
        if reversible {
            inv53f(&mut t);
        } else {
            dwt::inv1(&mut t, false);
        }
        x[..len].copy_from_slice(&t);
    }
    x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>().sqrt()
}
fn inv53f(x: &mut [f32]) {
    let n = x.len();
    let m = |i: isize| -> usize {
        (if i < 0 {
            -i
        } else if i >= n as isize {
            2 * (n as isize - 1) - i
        } else {
            i
        }) as usize
    };
    for i in (0..n).step_by(2) {
        x[i] -= (x[m(i as isize - 1)] + x[m(i as isize + 1)]) / 4.0;
    }
    for i in (1..n).step_by(2) {
        x[i] += (x[m(i as isize - 1)] + x[m(i as isize + 1)]) / 2.0;
    }
}

/// The weight of a component's error in the picture after the inverse component transform.
fn comp_weight(c: usize, mct: bool, reversible: bool) -> f64 {
    if !mct || c > 2 {
        return 1.0;
    }
    if reversible {
        // inverse RCT: G = Y − (U+V)/4, R = V + G, B = U + G
        [3.0, 0.6875, 0.6875][c]
    } else {
        // inverse ICT: columns of G-12 to G-14
        [3.0, 0.344_13f64.powi(2) + 1.772f64.powi(2), 1.402f64.powi(2) + 0.714_14f64.powi(2)][c]
    }
}
/// Where in the array of a transformed tile-component each band lies.
fn band_origin(tc: &TileComp, r: usize, kind: Kind) -> (usize, usize) {
    let (lw, lh) = if r == 0 {
        (0, 0)
    } else {
        let lo = &tc.resolutions[r - 1].rect;
        ((lo[2] - lo[0]) as usize, (lo[3] - lo[1]) as usize)
    };
    match kind {
        Kind::LL => (0, 0),
        Kind::HL => (lw, 0),
        Kind::LH => (0, lh),
        Kind::HH => (lw, lh),
    }
}
/// Is a coefficient of the region: the place on the component's grid that the middle of its support has (B-15 the other way round).
fn inside(r: &Roi, kind: Kind, level: u8, u: u32, v: u32) -> bool {
    let (xo, yo) = match kind {
        Kind::LL => (0, 0),
        Kind::HL => (1, 0),
        Kind::LH => (0, 1),
        Kind::HH => (1, 1),
    };
    let at = |c: u32, o: u32| if level == 0 { c as u64 } else { ((2 * c as u64 + o as u64) << level) >> 1 };
    let (x, y) = (at(u, xo), at(v, yo));
    (r.rect[0] as u64..r.rect[2] as u64).contains(&x) && (r.rect[1] as u64..r.rect[3] as u64).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn decoded(d: &[u8]) -> Vec<Vec<i32>> {
        crate::decode(d, &crate::Options::default()).unwrap().components.into_iter().map(|c| c.data).collect()
    }
    /// The blocks that are coded first say more than the others hold: what was cut for it is coded again, and the bytes are used. (Coefficients are made
    /// here: the blocks of the sample large, the others small.)
    #[test]
    fn what_was_cut_too_short_is_coded_again() {
        let (w, h) = (1998u32, 1080u32);
        let comps = vec![Comp { bits: 12, signed: false, dx: 1, dy: 1 }; 3];
        let s = crate::profile::Profile::Cinema2k.settings(w, h, 24.0, None).unwrap();
        let e = Encoder::new(w, h, &comps, &s).unwrap();
        let t = &e.tiles[0];
        let mut x = 9u32;
        let mut planes = vec![vec![0u32; (w * h) as usize]; 3];
        for (i, p) in t.places.iter().enumerate() {
            let b = &t.bands[p.band as usize];
            let large = b.res < 3 || first(i as u32);
            for y in 0..p.h as usize {
                for c in &mut planes[b.comp][p.at + y * w as usize..][..p.w as usize] {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    *c = (x >> if large { 18 } else { 24 }).min(t.scales[b.comp][b.res][0].most) | (x << 31);
                }
            }
        }
        let planes = slices(&planes);
        // what comes when everything is coded
        let blocks = e.blocks(t, &planes, 0, None, &[0.0; 3], false);
        let want = decoded(&e.finish(vec![blocks], vec![0.0; 3], &|_, _| unreachable!(), None).unwrap());
        let d = e.code(&planes).unwrap();
        assert!(d.len() <= s.budget.unwrap() && d.len() > s.budget.unwrap() * 99 / 100, "{} bytes", d.len());
        let got = decoded(&d);
        let apart: f64 =
            got.iter().zip(&want).flat_map(|(a, b)| a.iter().zip(b)).map(|(a, b)| (a - b).pow(2) as f64).sum::<f64>() / (3 * w * h) as f64;
        println!("{} bytes, the pictures {apart:.3} apart (squared)", d.len());
        assert!(apart < 0.5, "{apart}");
    }
    /// Several at once, on however many threads: the same picture is the same codestream, and one encoder serves all.
    #[test]
    fn a_picture_is_one_codestream() {
        let (w, h) = (1200u32, 700u32);
        let comps = vec![Comp { bits: 12, signed: false, dx: 1, dy: 1 }; 3];
        for ht in [false, true] {
            let s = Settings { ht, budget: Some(300_000), reversible: false, block: (5, 5), step: 2.0, ..Settings::default() };
            let e = Encoder::new(w, h, &comps, &s).unwrap();
            let picture = |k: usize| -> Vec<Vec<i32>> {
                let at = |c: usize, i: usize| ((i * (k + 3) + c * 99) % 3001) as i32 + ((i * i * (k + 1)) >> 3 & 255) as i32;
                (0..3).map(|c| (0..(w * h) as usize).map(|i| at(c, i)).collect()).collect()
            };
            let pictures: Vec<_> = (0..4).map(picture).collect();
            let code = |p: &Vec<Vec<i32>>| {
                let planes = p.iter().map(|d| Plane { data: d, dx: 1, dy: 1, bits: 12, signed: false }).collect();
                e.encode(&Picture { width: w, height: h, planes }).unwrap()
            };
            let alone: Vec<Vec<u8>> = pictures.iter().map(code).collect();
            let together: Vec<Vec<u8>> = std::thread::scope(|s| {
                let t: Vec<_> = pictures.iter().map(|p| s.spawn(|| code(p))).collect();
                t.into_iter().map(|t| t.join().unwrap()).collect()
            });
            assert!(alone == together, "HT {ht}: other bytes when several are coded at once");
            let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
            assert!(one.install(|| code(&pictures[0])) == alone[0], "HT {ht}: other bytes on one thread");
        }
    }
}
