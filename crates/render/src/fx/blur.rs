//! Gaussian blurs of any size at constant cost (anisotropic pyramid) and multi-Gaussian blooms.
use super::*;

pub(super) static M: Module = Module::new("fx.blur", &[include_str!("blur.metal")]);

/// A standard deviation that is none.
const LEAST: f32 = 0.05;

/// Pixels as far as the taps of a Gaussian go.
fn reach(sigma: f32) -> u32 {
    (sigma * 3.6).ceil().max(1.0) as u32
}
/// Bilinear tap list (offset, weight) of a normalized Gaussian; index 0 is the centre.
pub(crate) fn gauss_taps(sigma: f32) -> Vec<[f32; 2]> {
    if sigma < LEAST {
        return vec![[0.0, 1.0]];
    }
    let r = reach(sigma) as usize;
    let mut w: Vec<f64> = (0..=r).map(|n| weight(n, (sigma as f64).powi(2))).collect();
    let sum = w[0] + 2.0 * w[1..].iter().sum::<f64>();
    for x in &mut w {
        *x /= sum
    }
    let mut out = vec![[0.0, w[0] as f32]];
    let mut i = 1;
    while i <= r {
        let (a, b) = (w[i], if i < r { w[i + 1] } else { 0.0 });
        let s = a + b;
        if s > 1e-7 {
            out.push([(i as f64 + b / s) as f32, s as f32])
        }
        i += 2
    }
    let s: f32 = out[0][1] + 2.0 * out[1..].iter().map(|t| t[1]).sum::<f32>();
    for t in &mut out {
        t[1] /= s
    }
    out
}
/// Gaussian weight of the pixel `n` away, variance `t` px². The variance is exact however small, so a blur is the same at every preview size:
/// the integral over the pixel of a Gaussian narrower by the pixel's own variance, fading to exp(-t) I_n(t) where that has nothing left.
fn weight(n: usize, t: f64) -> f64 {
    if t > 12.0 {
        return (-(n as f64).powi(2) / (2.0 * t)).exp();
    }
    let mix = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
    let mix = mix * mix * (3.0 - 2.0 * mix);
    let mut w = 0.0;
    if mix < 1.0 {
        let h = t * 0.5;
        let mut term = (1..=n).fold(1.0, |a, k| a * h / k as f64);
        let mut sum = term;
        for k in 1..60 {
            term *= h * h / (k as f64 * (k + n) as f64);
            sum += term;
        }
        w = (-t).exp() * sum * (1.0 - mix)
    }
    if mix > 0.0 {
        // midpoint rule over the pixel
        let v = t - 1.0 / 12.0;
        let at = |i: usize| (-(n as f64 + (i as f64 + 0.5) / 16.0 - 0.5).powi(2) / (2.0 * v)).exp();
        w += mix * (0..16).map(at).sum::<f64>() / 16.0 / (std::f64::consts::TAU * v).sqrt()
    }
    w
}
/// Variance (in level-0 px²) added by going down to level k with [1 3 3 1] and back up with a cubic B-spline.
fn pyr_var(k: u32) -> f32 {
    if k == 0 {
        0.0
    } else {
        let p = 4f32.powi(k as i32);
        0.25 * (p - 1.0) + p / 3.0
    }
}
/// (pyramid level, residual sigma at that level).
pub(crate) fn pyr_level(sigma: f32) -> (u32, f32) {
    let mut k = 0;
    while k < 8 {
        let p = 4f32.powi(k as i32 + 1);
        // enough blur left at the level that its grid does not show: edges follow the error function within 0.3 % wherever they lie
        if (sigma * sigma - pyr_var(k + 1)) / p < 2.6 {
            break;
        }
        k += 1
    }
    (k, ((sigma * sigma - pyr_var(k)).max(0.0) / 4f32.powi(k as i32)).sqrt())
}
/// What lies outside the picture.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Edge {
    #[default]
    Clamp,
    Mirror,
    Wrap,
    Transparent,
}
impl Edge {
    /// Choice order of the schemas.
    pub fn from_choice(i: i32) -> Edge {
        [Edge::Clamp, Edge::Mirror, Edge::Wrap, Edge::Transparent][i.clamp(0, 3) as usize]
    }
}
/// A pyramid level together with the exact extent of the picture in its texels (levels of odd sizes are rounded up), and how many texels it has on every side
/// beyond the borders of the picture.
#[derive(Clone)]
struct Level {
    t: Tex,
    e: [f32; 2],
    pad: u32,
}
/// What a level of `gaussian_exact` has beyond the borders: what enlarging reads. The outermost of them is what lies outside and nothing of the picture, because
/// two texels of a level are three and more of the one above, and that is as far as [1 3 3 1] mixes.
const PAD: u32 = 2;
impl Level {
    fn full(t: &Tex) -> Level {
        Level { t: t.clone(), e: [t.width() as f32, t.height() as f32], pad: 0 }
    }
    /// With so many texels of what is on the other side of the seam of a picture that is repeated (whole texels wide and high).
    fn around(&self, c: &mut Ctx, pad: u32) -> Result<Level> {
        let size = |n: u32| n - 2 * self.pad + 2 * pad;
        let u = [[self.e[0], self.e[1], self.pad as f32, pad as f32]];
        let t = c.pass(&M, "blur_around").ins(&[&self.t]).u(&u).at(size(self.t.width()), size(self.t.height()), self.t.format())?;
        Ok(Level { t, e: self.e, pad })
    }
    fn down(&self, c: &mut Ctx, fx: u32, fy: u32, edge: Edge, pad: u32) -> Result<Level> {
        let size = |n: u32, f: u32| (n - 2 * self.pad).div_ceil(f) + 2 * pad;
        let (w, h) = (size(self.t.width(), fx), size(self.t.height(), fy));
        let u = [[fx as f32, fy as f32, self.e[0], self.e[1]], [self.pad as f32, pad as f32, 0.0, 0.0]];
        let t = c.pass(&M, "blur_down").modes(&[edge as i32]).ins(&[&self.t]).u(&u).at(w, h, self.t.format())?;
        Ok(Level { t, e: [self.e[0] / fx as f32, self.e[1] / fy as f32], pad })
    }
    fn gauss_1d(&self, c: &mut Ctx, dir: [f32; 2], sigma: f32, edge: Edge) -> Result<Level> {
        self.gauss_1d_of(c, dir, sigma, edge, 1.0, self.pad)
    }
    /// So much of it, with so many texels beyond the borders.
    fn gauss_1d_of(&self, c: &mut Ctx, dir: [f32; 2], sigma: f32, edge: Edge, share: f32, pad: u32) -> Result<Level> {
        let mut taps = gauss_taps(sigma);
        if taps.len() == 1 && share == 1.0 && pad == self.pad {
            return Ok(self.clone());
        }
        taps.iter_mut().for_each(|t| t[1] *= share);
        let u = [[dir[0], dir[1], taps.len() as f32, 0.0], [self.e[0], self.e[1], self.pad as f32, pad as f32]];
        let size = |n: u32| n - 2 * self.pad + 2 * pad;
        let t = c.pass(&M, "blur_1d").modes(&[edge as i32]).ins(&[&self.t]).u(&u).data(&taps).at(size(self.t.width()), size(self.t.height()), self.t.format())?;
        Ok(Level { t, e: self.e, pad })
    }
    fn gauss(&self, c: &mut Ctx, sx: f32, sy: f32, edge: Edge, pad: u32) -> Result<Level> {
        let (x, y) = ([1.0, 0.0], [0.0, 1.0]);
        // what is cut off is cut off by the last pass that there is
        if sy < LEAST {
            return self.gauss_1d_of(c, x, sx, edge, 1.0, pad);
        }
        self.gauss_1d(c, x, sx, edge)?.gauss_1d_of(c, y, sy, edge, 1.0, pad)
    }
}
pub(crate) fn down2(c: &mut Ctx, src: &Tex) -> Result<Tex> {
    Ok(Level::full(src).down(c, 2, 2, Edge::Clamp, 0)?.t)
}
/// Cubic B-spline enlargement by powers of two (exact lattice alignment with `down`).
/// Of a level that has so many texels beyond the borders.
fn up(c: &mut Ctx, src: &Tex, w: u32, h: u32, fx: f32, fy: f32, pad: u32) -> Result<Tex> {
    c.pass(&M, "blur_up").ins(&[src]).u(&[[1.0 / fx, 1.0 / fy, 0.0, pad as f32]]).at(w, h, src.format())
}
/// Gaussian blur (standard deviations in pixels of `src`). Any format; premultiplied pictures stay premultiplied.
pub(crate) fn gaussian_edge(c: &mut Ctx, src: &Tex, sx: f32, sy: f32, edge: Edge) -> Result<Tex> {
    if sx < LEAST && sy < LEAST {
        return Ok(src.clone());
    }
    let l = Level::full(src);
    from_level(c, src, l, sx, sy, edge, 0)
}
/// The same, exact up to the borders: the levels below know what lies beyond a border, which is the picture's last pixel (not the mean of the texels there), or
/// what is on its other side across the seam.
pub(crate) fn gaussian_exact(c: &mut Ctx, src: &Tex, sx: f32, sy: f32, edge: Edge) -> Result<Tex> {
    if sx < LEAST && sy < LEAST {
        return Ok(src.clone());
    }
    let l = Level::full(src);
    match edge {
        Edge::Clamp => from_level(c, src, l, sx, sy, edge, PAD),
        Edge::Wrap => repeated(c, src, l, sx, sy),
        _ => from_level(c, src, l, sx, sy, edge, 0),
    }
}
fn from_level(c: &mut Ctx, src: &Tex, mut l: Level, sx: f32, sy: f32, edge: Edge, pad: u32) -> Result<Tex> {
    let ((kx, rx), (ky, ry)) = (pyr_level(sx), pyr_level(sy));
    if kx == 0 && ky == 0 {
        return Ok(l.gauss(c, rx, ry, edge, 0)?.t);
    }
    for i in 0..kx.max(ky) {
        l = l.down(c, if i < kx { 2 } else { 1 }, if i < ky { 2 } else { 1 }, edge, pad)?
    }
    let l = l.gauss(c, rx, ry, edge, pad)?;
    up(c, &l.t, src.width(), src.height(), (1u32 << kx) as f32, (1u32 << ky) as f32, pad)
}
/// A picture that is repeated. As long as its levels are whole texels wide and high, what lies across the seam lies on their grid; from there on (a side that is not
/// divisible by two any more) it does not, and the last whole level takes as much of its repetition with it as the ones below it read.
fn repeated(c: &mut Ctx, src: &Tex, l: Level, sx: f32, sy: f32) -> Result<Tex> {
    let ((kx, rx), (ky, ry)) = (pyr_level(sx), pyr_level(sy));
    let (k, step) = (kx.max(ky), |i: u32| [if i < kx { 2u32 } else { 1 }, if i < ky { 2 } else { 1 }]);
    let (mut whole, mut size) = (0, [src.width(), src.height()]);
    while whole < k && (0..2).all(|a| size[a] % step(whole)[a] == 0) {
        (0..2).for_each(|a| size[a] /= step(whole)[a]);
        whole += 1
    }
    // the last one: as far as its Gaussian reaches, and what enlarging reads; one above: twice that, and as far as [1 3 3 1] does
    let pads: Vec<u32> = std::iter::successors(Some(reach(rx.max(ry)) + 1 + PAD), |p| Some(2 * p + PAD)).take((k - whole) as usize + 1).collect();
    if size[0].max(size[1]) + 2 * pads[(k - whole) as usize] > pn_gpu::MAX_SIDE {
        // (nothing holds that: a strong blur of 8K with an uneven side; off the grid a few levels are missing at the seam)
        whole = k
    }
    let mut l = if whole > 0 || k == 0 { l.around(c, 1)? } else { l };
    for i in 0..whole {
        l = l.down(c, step(i)[0], step(i)[1], Edge::Wrap, PAD)?
    }
    if k == 0 {
        return Ok(l.gauss(c, rx, ry, Edge::Wrap, 0)?.t);
    }
    let l = if whole == k {
        l.gauss(c, rx, ry, Edge::Wrap, PAD)?
    } else {
        l = l.around(c, pads[(k - whole) as usize])?;
        for i in whole..k {
            l = l.down(c, step(i)[0], step(i)[1], Edge::Clamp, pads[(k - 1 - i) as usize])?
        }
        l.gauss(c, rx, ry, Edge::Clamp, l.pad)?
    };
    up(c, &l.t, src.width(), src.height(), (1u32 << kx) as f32, (1u32 << ky) as f32, l.pad)
}
pub(crate) fn gaussian(c: &mut Ctx, src: &Tex, sx: f32, sy: f32) -> Result<Tex> {
    gaussian_edge(c, src, sx, sy, Edge::Clamp)
}
/// Like `gaussian` but leaves the result at the pyramid level it was computed at: (texture, scale).
pub(crate) fn gaussian_low(c: &mut Ctx, src: &Tex, sigma: f32) -> Result<(Tex, f32)> {
    let (k, r) = pyr_level(sigma);
    let mut l = Level::full(src);
    for _ in 0..k {
        l = l.down(c, 2, 2, Edge::Clamp, 0)?
    }
    Ok((l.gauss(c, r, r, Edge::Clamp, 0)?.t, (1u32 << k) as f32))
}
/// Sum of Gaussians `(sigma px of src, weight)`, evaluated on one shared pyramid. Result has the size of `src`.
pub(crate) fn multi_gaussian(c: &mut Ctx, src: &Tex, list: &[(f32, f32)]) -> Result<Tex> {
    // every component lives at the level where its residual blur is small; enlarging goes level by level (B-spline, 1/3 px² each)
    let chain_var =
        |k: u32| -> f32 { if k == 0 { 0.0 } else { 0.25 * (4f32.powi(k as i32) - 1.0) + (4f32.powi(k as i32 + 1) - 4.0) / 9.0 } };
    let pick = |s: f32| -> (u32, f32) {
        let mut k = 0;
        while k < 9 && (s * s - chain_var(k + 1)) / 4f32.powi(k as i32 + 1) >= 1.2 {
            k += 1
        }
        (k, ((s * s - chain_var(k)).max(0.0) / 4f32.powi(k as i32)).sqrt())
    };
    let comp: Vec<(u32, f32, f32)> = list
        .iter()
        .filter(|x| x.1 > 0.0)
        .map(|(s, w)| {
            let (k, r) = pick(*s);
            (k, r, *w)
        })
        .collect();
    let Some(top) = comp.iter().map(|x| x.0).max() else { return c.pass(&M, "blur_zero").like(src) };
    let mut levels = vec![Level::full(src)];
    for k in 0..top as usize {
        let d = levels[k].down(c, 2, 2, Edge::Clamp, 0)?;
        levels.push(d)
    }
    let add = |c: &mut Ctx, a: &Tex, wa: f32, b: &Tex, wb: f32| c.pass(&M, "blur_add").ins(&[a, b]).u(&[[wa, wb, 0.0, 0.0]]).like(a);
    let mut acc: Option<Tex> = None;
    for k in (0..=top).rev() {
        let lv = levels[k as usize].clone();
        let mut sum: Option<Tex> = None;
        for (_, r, w) in comp.iter().filter(|x| x.0 == k) {
            let x = lv.gauss_1d(c, [1.0, 0.0], *r, Edge::Clamp)?;
            sum = Some(match sum {
                // (its weight goes into the second pass of it)
                None => x.gauss_1d_of(c, [0.0, 1.0], *r, Edge::Clamp, *w, 0)?.t,
                Some(p) => {
                    let b = x.gauss_1d(c, [0.0, 1.0], *r, Edge::Clamp)?.t;
                    add(c, &p, 1.0, &b, *w)?
                }
            });
        }
        acc = match (acc, sum) {
            // enlarge what came from below and add this level's share
            (Some(a), s) => {
                let (st, w) = s.map_or((lv.t.clone(), 0.0), |s| (s, 1.0));
                Some(c.pass(&M, "blur_up_add").ins(&[&a, &st]).u(&[[0.5, 0.5, w, 0.0]]).like(&lv.t)?)
            }
            (None, s) => s,
        };
    }
    acc.context("empty bloom")
}
