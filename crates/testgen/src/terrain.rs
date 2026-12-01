//! Landscape synthesis: multi-resolution stream-power erosion with depression routing, talus limiting and diffusion (FastScape family),
//! plus the GPU assets needed to render it (height mips, max pyramid, sun-shadow heights, sky visibility).
// the diagonal step 1.4142 is part of the recipe of every cached landscape
#![allow(clippy::approx_constant)]
use crate::engine::*;
use crate::math::*;
use pn_base::*;
use pn_gpu::*;
use rayon::prelude::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::path::PathBuf;

/// Square heightfield centred on the origin, texel centres at (i + 0.5) dx - size / 2.
#[derive(Clone)]
pub struct Height { pub n: usize, pub size: f32, pub h: Vec<f32>, /* log10 drainage area m² */ pub flow: Vec<f32> }
impl Height {
    pub fn dx(&self) -> f32 { self.size / self.n as f32 }
    pub fn pos(&self, i: usize, j: usize) -> (f32, f32) { let d = self.dx(); ((i as f32 + 0.5) * d - self.size * 0.5, (j as f32 + 0.5) * d - self.size * 0.5) }
    pub fn at(&self, x: f32, z: f32) -> f32 { sample(&self.h, self.n, (x + self.size * 0.5) / self.dx() - 0.5, (z + self.size * 0.5) / self.dx() - 0.5) }
    pub fn range(&self) -> (f32, f32) { self.h.par_iter().fold(|| (f32::MAX, f32::MIN), |a, &v| (a.0.min(v), a.1.max(v))).reduce(|| (f32::MAX, f32::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1))) }
    pub fn map(&mut self, f: impl Fn(f32, f32, f32) -> f32 + Sync) {
        let (n, size) = (self.n, self.size);
        let d = size / n as f32;
        self.h.par_chunks_mut(n).enumerate().for_each(|(j, r)| for (i, v) in r.iter_mut().enumerate() { *v = f((i as f32 + 0.5) * d - size * 0.5, (j as f32 + 0.5) * d - size * 0.5, *v) });
    }
    /// Separable box-like blur, `r` texels, repeated.
    pub fn blur(&mut self, r: usize, times: usize) { for _ in 0..times { self.h = blur(&self.h, self.n, r) } }
}
fn sample(h: &[f32], n: usize, x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(0.0, n as f32 - 1.001), y.clamp(0.0, n as f32 - 1.001));
    let (i, j) = (x as usize, y as usize);
    let (f, g) = (x - i as f32, y - j as f32);
    lerp(lerp(h[j * n + i], h[j * n + i + 1], f), lerp(h[(j + 1) * n + i], h[(j + 1) * n + i + 1], f), g)
}
pub fn blur(h: &[f32], n: usize, r: usize) -> Vec<f32> {
    let pass = |s: &[f32]| -> Vec<f32> {
        // horizontal box then transpose
        let mut o = vec![0f32; n * n];
        let rows: Vec<Vec<f32>> = (0..n).into_par_iter().map(|j| { let row = &s[j * n..(j + 1) * n]; (0..n).map(|i| { let (a, b) = (i.saturating_sub(r), (i + r).min(n - 1)); row[a..=b].iter().sum::<f32>() / (b - a + 1) as f32 }).collect() }).collect();
        o.par_chunks_mut(n).enumerate().for_each(|(i, c)| for (j, v) in c.iter_mut().enumerate() { *v = rows[j][i] });
        o
    };
    pass(&pass(h))
}
fn upsample(h: &[f32], n: usize) -> Vec<f32> { let m = n * 2; let mut o = vec![0f32; m * m]; o.par_chunks_mut(m).enumerate().for_each(|(j, r)| for (i, v) in r.iter_mut().enumerate() { *v = sample(h, n, (i as f32 + 0.5) * 0.5 - 0.5, (j as f32 + 0.5) * 0.5 - 0.5) }); o }

#[derive(PartialEq)]
struct Q(f32, u32);
impl Eq for Q {}
impl PartialOrd for Q { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
impl Ord for Q { fn cmp(&self, o: &Self) -> Ordering { o.0.total_cmp(&self.0).then(o.1.cmp(&self.1)) } }

#[derive(Clone, Copy, Debug)]
pub struct Erode { pub n: usize, pub size: f32, pub start: usize, /* relief scale U/K */ pub uk: f32, /* iterations at the coarsest level; fewer and fewer above */ pub iters: usize, pub talus: f32, pub diffuse: f32, pub dt: f32 }
impl Default for Erode { fn default() -> Self { Erode { n: 2048, size: 14000.0, start: 128, uk: 260.0, iters: 120, talus: 1.15, diffuse: 0.02, dt: 1.0 } } }
/// `uplift(x, z)` 0..1+, `base(x, z)` Some(h) pins a cell (lakes, coast).
pub fn erode(o: &Erode, uplift: impl Fn(f32, f32) -> f32 + Sync, base: impl Fn(f32, f32) -> Option<f32> + Sync, init: impl Fn(f32, f32) -> f32 + Sync) -> Height {
    let mut n = o.start;
    let mut h: Vec<f32> = {
        let d = o.size / n as f32;
        (0..n * n).into_par_iter().map(|k| { let (x, z) = (((k % n) as f32 + 0.5) * d - o.size * 0.5, ((k / n) as f32 + 0.5) * d - o.size * 0.5); base(x, z).unwrap_or(init(x, z)) }).collect()
    };
    let mut flow;
    let mut iters = o.iters as f32;
    loop {
        let d = o.size / n as f32;
        let pos = |k: usize| (((k % n) as f32 + 0.5) * d - o.size * 0.5, ((k / n) as f32 + 0.5) * d - o.size * 0.5);
        let up: Vec<f32> = (0..n * n).into_par_iter().map(|k| { let (x, z) = pos(k); uplift(x, z) }).collect();
        let pin: Vec<f32> = (0..n * n).into_par_iter().map(|k| { let (x, z) = pos(k); let (i, j) = (k % n, k / n); base(x, z).unwrap_or(if i == 0 || j == 0 || i == n - 1 || j == n - 1 { init(x, z) } else { f32::NAN }) }).collect();
        let mut area = vec![0f32; n * n];
        for _ in 0..(iters.round() as usize).max(2) {
            // priority flood: ascending visit order and a drainage graph without pits
            let mut heap = BinaryHeap::with_capacity(n * 8);
            let mut fill = vec![f32::INFINITY; n * n];
            for k in 0..n * n { if !pin[k].is_nan() { h[k] = pin[k]; fill[k] = h[k]; heap.push(Q(h[k], k as u32)) } }
            let mut order: Vec<u32> = Vec::with_capacity(n * n);
            let mut recv: Vec<u32> = (0..(n * n) as u32).collect();
            while let Some(Q(e, k)) = heap.pop() {
                order.push(k);
                let (i, j) = ((k as usize % n) as i32, (k as usize / n) as i32);
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    let (a, b) = (i + dx, j + dy);
                    if a < 0 || b < 0 || a >= n as i32 || b >= n as i32 { continue }
                    let q = b as usize * n + a as usize;
                    if fill[q].is_infinite() { fill[q] = h[q].max(e + 1e-4); recv[q] = k; heap.push(Q(fill[q], q as u32)) }
                }
            }
            // steepest descent on the filled surface
            recv.par_iter_mut().enumerate().for_each(|(k, r)| {
                if !pin[k].is_nan() { *r = k as u32; return }
                let (i, j) = ((k % n) as i32, (k / n) as i32);
                let mut best = 0.0;
                for (dx, dy, l) in [(-1, 0, 1.0), (1, 0, 1.0), (0, -1, 1.0), (0, 1, 1.0), (-1, -1, 1.4142), (1, -1, 1.4142), (-1, 1, 1.4142), (1, 1, 1.4142f32)] {
                    let (a, b) = (i + dx, j + dy);
                    if a < 0 || b < 0 || a >= n as i32 || b >= n as i32 { continue }
                    let q = b as usize * n + a as usize;
                    let s = (fill[k] - fill[q]) / l;
                    if s > best { best = s; *r = q as u32 }
                }
            });
            area.fill(d * d);
            for &k in order.iter().rev() { let r = recv[k as usize]; if r != k { area[r as usize] += area[k as usize] } }
            // implicit stream power, downstream to upstream
            for &k in &order {
                let k = k as usize;
                let r = recv[k] as usize;
                if r == k { continue }
                let diag = (k % n != r % n) && (k / n != r / n);
                let l = d * if diag { 1.4142 } else { 1.0 };
                let f = o.dt * area[k].sqrt() / l / o.uk;
                let z0 = h[k] + o.dt * up[k];
                h[k] = if z0 > h[r] { (z0 + f * h[r]) / (1.0 + f) } else { z0 };
            }
            // talus + creep (Jacobi)
            for _ in 0..2 {
                let src = h.clone();
                h.par_chunks_mut(n).enumerate().for_each(|(j, row)| {
                    if j == 0 || j == n - 1 { return }
                    for i in 1..n - 1 {
                        let c = src[j * n + i];
                        let mut mv = 0.0;
                        let mut lap = 0.0;
                        for (q, l) in [(j * n + i - 1, 1.0f32), (j * n + i + 1, 1.0), ((j - 1) * n + i, 1.0), ((j + 1) * n + i, 1.0), ((j - 1) * n + i - 1, 1.4142), ((j - 1) * n + i + 1, 1.4142), ((j + 1) * n + i - 1, 1.4142), ((j + 1) * n + i + 1, 1.4142)] {
                            let dz = src[q] - c;
                            let lim = o.talus * l * d;
                            if dz > lim { mv += dz - lim } else if dz < -lim { mv += dz + lim }
                            lap += dz / l;
                        }
                        row[i] = c + mv * 0.06 + lap * o.diffuse;
                    }
                });
            }
        }
        for k in 0..n * n { if !pin[k].is_nan() { h[k] = pin[k] } }
        flow = area.iter().map(|a| a.log10()).collect::<Vec<f32>>();
        if n >= o.n { break }
        h = upsample(&h, n);
        n *= 2;
        iters *= 0.52;
    }
    Height { n, size: o.size, h, flow }
}
#[derive(Copy, Clone, Debug)]
pub struct Detail { pub n: usize, pub wavelength: f32, pub amp: f32, pub slope: f32, pub branch: f32, pub rough: f32, pub min_h: f32, pub seed: u32 }
/// Upsample and add fall-line gullies, ribs and rock roughness.
pub fn detail(g: &Gfx, h: &Height, d: &Detail) -> Result<Height> {
    let src = g.texture_f32(h.n as u32, h.n as u32, &h.h);
    let out = g.q.buffer(d.n * d.n * 4);
    let lib = g.lib(&["terrain"], &[])?;
    g.run(&lib, "terrain_detail", d.n as u32, d.n as u32, |e| { e.tex(0, &src); e.buf(0, &out); e.data(1, &[[h.size, d.n as f32, d.wavelength, d.amp], [d.slope, d.branch, d.seed as f32, d.min_h], [d.rough, 0., 0., 0.]]) })?;
    let mut flow = h.flow.clone();
    let mut m = h.n;
    while m < d.n { flow = upsample(&flow, m); m *= 2 }
    Ok(Height { n: d.n, size: h.size, h: out.read(0, d.n * d.n), flow })
}
pub fn cache_dir() -> PathBuf { let d = std::env::var("PN_TESTGEN_CACHE").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/.cache")); let _ = std::fs::create_dir_all(&d); d }
/// Memoise a heightfield on disk.
pub fn cached(key: &str, f: impl FnOnce() -> Height) -> Height {
    let p = cache_dir().join(format!("terrain-{:016x}.bin", hash64(key.as_bytes(), 7)));
    if let Ok(b) = std::fs::read(&p) {
        if b.len() > 16 {
            let n = u64::from_le_bytes(b[0..8].try_into().unwrap()) as usize;
            let size = f32::from_le_bytes(b[8..12].try_into().unwrap());
            if b.len() == 16 + n * n * 8 { let v: Vec<f32> = b[16..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect(); return Height { n, size, h: v[..n * n].to_vec(), flow: v[n * n..].to_vec() } }
        }
    }
    let t = std::time::Instant::now();
    let h = f();
    logi!("testgen", "terrain '{}' {}² in {:.1} s", key.split('|').next().unwrap_or(key), h.n, t.elapsed().as_secs_f32());
    let mut b = (h.n as u64).to_le_bytes().to_vec();
    b.extend(h.size.to_le_bytes());
    b.extend([0; 4]);
    b.extend_from_slice(bytemuck::cast_slice(&h.h));
    b.extend_from_slice(bytemuck::cast_slice(&h.flow));
    let _ = std::fs::write(&p, b);
    h
}

/// GPU side of a heightfield.
pub struct Terrain { pub height: Tex, pub aux: Tex, pub shadow: Tex, pub pyramid: Buf, pub n: u32, pub size: f32, pub hmin: f32, pub hmax: f32 }
impl Terrain {
    pub fn new(g: &Gfx, h: &Height) -> Result<Terrain> {
        let n = h.n;
        ensure!(n.is_power_of_two(), "terrain size must be a power of two");
        let (hmin, hmax) = h.range();
        // level 0: maximum over the four corners of every bilinear cell
        let mut pyr: Vec<f32> = vec![0.0; (4 * n * n - 1) / 3];
        pyr[..n * n].par_chunks_mut(n).enumerate().for_each(|(j, r)| for (i, v) in r.iter_mut().enumerate() { let (a, b) = ((i + 1).min(n - 1), (j + 1).min(n - 1)); *v = h.h[j * n + i].max(h.h[j * n + a]).max(h.h[b * n + i]).max(h.h[b * n + a]) });
        let (mut off, mut m) = (0, n);
        while m > 1 {
            let k = m / 2;
            let (lo, hi) = pyr.split_at_mut(off + m * m);
            let src = &lo[off..];
            hi[..k * k].par_chunks_mut(k).enumerate().for_each(|(j, r)| for (i, v) in r.iter_mut().enumerate() { *v = src[2 * j * m + 2 * i].max(src[2 * j * m + 2 * i + 1]).max(src[(2 * j + 1) * m + 2 * i]).max(src[(2 * j + 1) * m + 2 * i + 1]) });
            off += m * m;
            m = k;
        }
        let height = g.texture_f32_mips(n as u32, n as u32, &h.h)?;
        let flow = g.texture_f32(n as u32, n as u32, &h.flow);
        let half = (n / 2) as u32;
        let aux = g.tex_mips(half, half, fmt::RGBA16F);
        let t = Terrain { height, aux, shadow: g.tex_mips(half, half, fmt::RGBA32F), pyramid: g.q.buffer_with(&pyr), n: n as u32, size: h.size, hmin, hmax };
        let lib = g.lib(&["terrain"], &[])?;
        g.run(&lib, "terrain_aux", half, half, |e| { e.tex(0, &t.height); e.tex(1, &flow); e.tex(2, &t.aux); e.data(0, &[t.param()]) })?;
        g.mipmap(&t.aux)?;
        Ok(t)
    }
    /// size, n, hmin, hmax
    pub fn param(&self) -> [f32; 4] { [self.size, self.n as f32, self.hmin, self.hmax] }
    /// Height below which a point is in the shadow of the terrain, for a sun direction.
    pub fn update_shadow(&self, g: &Gfx, sun: V3) -> Result<()> {
        let lib = g.lib(&["terrain"], &[])?;
        g.run(&lib, "terrain_shadow", self.shadow.width(), self.shadow.height(), |e| { e.tex(0, &self.height); e.tex(1, &self.shadow); e.data(0, &[self.param(), [sun[0], sun[1], sun[2], 0.0]]) })?;
        g.mipmap(&self.shadow)
    }
}
/// Let sand slide until no slope exceeds `talus` (tangent).
pub fn avalanche(h: &mut Height, talus: f32, iters: usize) {
    let n = h.n;
    let d = h.dx();
    for _ in 0..iters {
        let src = h.h.clone();
        h.h.par_chunks_mut(n).enumerate().for_each(|(j, row)| {
            for i in 0..n {
                let c = src[j * n + i];
                let mut mv = 0.0;
                for (dx, dy, l) in [(-1i32, 0i32, 1.0f32), (1, 0, 1.0), (0, -1, 1.0), (0, 1, 1.0), (-1, -1, 1.4142), (1, -1, 1.4142), (-1, 1, 1.4142), (1, 1, 1.4142)] {
                    let (a, b) = (i as i32 + dx, j as i32 + dy);
                    if a < 0 || b < 0 || a >= n as i32 || b >= n as i32 { continue }
                    let dz = src[b as usize * n + a as usize] - c;
                    let lim = talus * l * d;
                    if dz > lim { mv += dz - lim } else if dz < -lim { mv += dz + lim }
                }
                row[i] = c + mv * 0.10;
            }
        });
    }
}
pub fn double(h: &Height) -> Height { Height { n: h.n * 2, size: h.size, h: upsample(&h.h, h.n), flow: upsample(&h.flow, h.n) } }
/// Build a heightfield from a function.
pub fn build(n: usize, size: f32, f: impl Fn(f32, f32) -> f32 + Sync) -> Height { let mut h = Height { n, size, h: vec![0.0; n * n], flow: vec![4.0; n * n] }; h.map(|x, z, _| f(x, z)); h }
