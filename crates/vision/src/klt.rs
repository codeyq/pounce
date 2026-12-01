//! Sub-pixel patch alignment (Lucas-Kanade, inverse compositional). Every alignment solves for gain and bias together with the
//! displacement, so changing light does not move the result.
use crate::fit::cholesky;
use crate::geom::P2;
use crate::image::*;

/// Window that is flat in the middle and falls to a small value at the rim.
fn window(r: usize) -> Vec<f32> {
    let n = 2 * r + 1;
    let s = 2.0 * (0.75 * r as f32).powi(2);
    let mut w: Vec<f32> = (0..n * n)
        .map(|k| {
            let (x, y) = ((k % n) as f32 - r as f32, (k / n) as f32 - r as f32);
            (-(x * x + y * y) / s).exp()
        })
        .collect();
    let sum: f32 = w.iter().sum();
    w.iter_mut().for_each(|v| *v /= sum);
    w
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    // fixed-width lanes: vectorizes and adds in the same order everywhere
    let mut s = [0f32; 8];
    let (ca, cb) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in ca.0.iter().zip(cb.0) {
        for k in 0..8 {
            s[k] += x[k] * y[k];
        }
    }
    s.iter().sum::<f32>() + ca.1.iter().zip(cb.1).map(|(x, y)| x * y).sum::<f32>()
}

/// Result of an alignment.
#[derive(Copy, Clone, Debug)]
pub struct Hit {
    pub p: P2,
    /// Weighted normalized correlation with the template, -1..1.
    pub ncc: f32,
    pub converged: bool,
}
#[derive(Copy, Clone, Debug)]
pub struct Align {
    pub interp: Interp,
    pub steps: u32,
    /// Stop when a step is shorter than this, pixels.
    pub eps: f64,
    /// Give up farther than this from the start, pixels.
    pub reach: f64,
}

/// A reference patch prepared for alignment.
#[derive(Clone)]
pub struct Template {
    r: usize,
    /// Steepest-descent images times the inverse Hessian: gain * displacement = sum(s * patch).
    sx: Vec<f32>,
    sy: Vec<f32>,
    /// Weighted, zero-mean template and weights.
    wt: Vec<f32>,
    w: Vec<f32>,
    /// Sum of w * t^2.
    energy: f32,
}
impl Template {
    /// Patch of radius r around `c`.
    pub fn new(img: &Gray, c: P2, r: usize, s: &mut Scratch) -> Option<Template> {
        let mut t = vec![];
        patch_shift(img, c, r + 1, Interp::Fine, s, &mut t);
        Template::prepare(&t, r)
    }
    /// Patch seen through a linear map: the template of what the surroundings of `c` will look like after its inverse.
    pub fn warped(img: &Gray, c: P2, a: [f64; 4], r: usize) -> Option<Template> {
        let mut t = vec![];
        patch_affine(img, c, a, r + 1, &mut t);
        Template::prepare(&t, r)
    }
    fn prepare(t: &[f32], r: usize) -> Option<Template> {
        let (n, m) = (2 * r + 1, 2 * r + 3);
        let w = window(r);
        let mut v: Vec<f32> = Vec::with_capacity(n * n);
        let (mut gx, mut gy) = (Vec::with_capacity(n * n), Vec::with_capacity(n * n));
        for j in 1..=n {
            let (a, b, c) = (&t[(j - 1) * m..j * m], &t[j * m..(j + 1) * m], &t[(j + 1) * m..(j + 2) * m]);
            for i in 1..=n {
                v.push(b[i]);
                gx.push(0.5 * (b[i + 1] - b[i - 1]));
                gy.push(0.5 * (c[i] - a[i]));
            }
        }
        let center = |x: &mut [f32]| {
            let mean = dot(x, &w);
            x.iter_mut().for_each(|v| *v -= mean);
        };
        center(&mut v);
        center(&mut gx);
        center(&mut gy);
        let weigh = |x: &[f32]| x.iter().zip(&w).map(|(a, b)| a * b).collect::<Vec<f32>>();
        let wt = weigh(&v);
        let energy = dot(&wt, &v);
        if energy < 1e-8 {
            return None;
        }
        // remove what gain can explain
        for g in [&mut gx, &mut gy] {
            let k = dot(&wt, g) / energy;
            g.iter_mut().zip(&v).for_each(|(g, t)| *g -= k * t);
        }
        let (wx, wy) = (weigh(&gx), weigh(&gy));
        let (a, b, c) = (dot(&wx, &gx) as f64, dot(&wx, &gy) as f64, dot(&wy, &gy) as f64);
        let det = a * c - b * b;
        // smaller eigenvalue: an edge fixes the position only across itself
        if !(0.5 * (a + c - ((a - c).powi(2) + 4.0 * b * b).sqrt()) > 1e-9 && det > 0.0) {
            return None;
        }
        let (ia, ib, ic) = ((c / det) as f32, (-b / det) as f32, (a / det) as f32);
        let mix = |p: f32, q: f32| wx.iter().zip(&wy).map(|(x, y)| p * x + q * y).collect::<Vec<f32>>();
        Some(Template { r, sx: mix(ia, ib), sy: mix(ib, ic), wt, w, energy })
    }
    /// Finds the template near `start`.
    pub fn align(&self, img: &Gray, start: P2, o: &Align, s: &mut Scratch, buf: &mut Vec<f32>) -> Option<Hit> {
        let mut q = start;
        let mut last = f64::MAX;
        let mut converged = false;
        for step in 0..o.steps {
            patch_shift(img, q, self.r, o.interp, s, buf);
            let gain = dot(&self.wt, buf) / self.energy;
            // far from the match the fitted gain can be anything, even negative: the contrast ratio keeps the step finite and in the right direction
            let ratio = (self.variance(buf) / self.energy).sqrt();
            if !(ratio > 0.05 && ratio < 20.0) {
                return None;
            }
            let g = if gain > 0.5 * ratio { gain } else { ratio };
            let d = [(dot(&self.sx, buf) / g) as f64, (dot(&self.sy, buf) / g) as f64];
            let len = d[0].hypot(d[1]);
            // steps that grow are damped so that a bad start cannot run away
            let k = if len > 2.0 {
                2.0 / len
            } else if step > 4 && len > last {
                0.5
            } else {
                1.0
            };
            q = [q[0] - d[0] * k, q[1] - d[1] * k];
            last = len;
            if crate::geom::dist(q, start) > o.reach || !q[0].is_finite() {
                return None;
            }
            if len < o.eps {
                converged = true;
                break;
            }
        }
        patch_shift(img, q, self.r, o.interp, s, buf);
        let ncc = self.ncc(buf);
        Some(Hit { p: q, ncc, converged: converged || last < o.eps * 4.0 })
    }
    fn variance(&self, patch: &[f32]) -> f32 {
        let mean = dot(&self.w, patch);
        self.w.iter().zip(patch).map(|(w, p)| w * (p - mean) * (p - mean)).sum()
    }
    /// Correlation of a patch of the same size with the template.
    pub fn ncc(&self, patch: &[f32]) -> f32 {
        let e = self.variance(patch);
        if e < 1e-9 { 0.0 } else { dot(&self.wt, patch) / (e * self.energy).sqrt() }
    }
    /// Correlation at a position without alignment.
    pub fn score(&self, img: &Gray, p: P2, s: &mut Scratch, buf: &mut Vec<f32>) -> f32 {
        patch_shift(img, p, self.r, Interp::Linear, s, buf);
        self.ncc(buf)
    }
}

/// Frame-to-frame tracking of one point through the pyramid.
#[derive(Copy, Clone, Debug)]
pub struct Klt {
    pub r: usize,
    /// Coarsest pyramid level used (0 = full size only).
    pub top: usize,
    /// Finest level (1 = half size is precise enough).
    pub bottom: usize,
    pub interp: Interp,
}
impl Klt {
    pub fn track(&self, a: &Pyramid, b: &Pyramid, p: P2, guess: P2, s: &mut Scratch, buf: &mut Vec<f32>) -> Option<Hit> {
        let top = self.top.min(a.levels.len() - 1).min(b.levels.len() - 1);
        let mut q = guess;
        let mut hit = None;
        for l in (self.bottom.min(top)..=top).rev() {
            let k = (1u32 << l) as f64;
            let (img, cur) = (&a.levels[l], &b.levels[l]);
            let c = [p[0] / k, p[1] / k];
            // a patch that is mostly border says nothing
            if l > self.bottom && coverage(img, c, self.r as f64) < 0.6 {
                continue;
            }
            let Some(t) = Template::new(img, c, self.r, s) else {
                if l == self.bottom {
                    return None;
                }
                continue;
            };
            let fine = l == self.bottom;
            let o = Align {
                interp: if fine { self.interp } else { Interp::Linear },
                steps: if fine { 14 } else { 10 },
                eps: if fine { 0.002 } else { 0.03 },
                reach: self.r as f64 * if fine { 1.0 } else { 1.5 },
            };
            match t.align(cur, [q[0] / k, q[1] / k], &o, s, buf) {
                Some(h) => {
                    q = [h.p[0] * k, h.p[1] * k];
                    hit = Some(Hit { p: q, ..h });
                }
                None if fine => return None,
                None => {}
            }
        }
        let h = hit?;
        (h.p[0] >= 0.0 && h.p[1] >= 0.0 && h.p[0] <= b.w() as f64 && h.p[1] <= b.h() as f64).then_some(h)
    }
    /// Track there and back; None when the way back does not return to within `tol` pixels.
    pub fn track_checked(&self, a: &Pyramid, b: &Pyramid, p: P2, guess: P2, tol: f64, s: &mut Scratch, buf: &mut Vec<f32>) -> Option<Hit> {
        let h = self.track(a, b, p, guess, s, buf)?;
        let back = Klt { top: self.top.min(self.bottom + 1), interp: Interp::Linear, ..*self }.track(b, a, h.p, p, s, buf)?;
        (crate::geom::dist(back.p, p) <= tol).then_some(h)
    }
}

/// Local deformation between a template and the picture: x' = p + a (x - c).
#[derive(Copy, Clone, Debug)]
pub struct AffineHit {
    pub p: P2,
    pub a: [f64; 4],
    pub ncc: f32,
    pub converged: bool,
}
/// Reference patch aligned with six parameters, for single points that rotate, scale or shear.
#[derive(Clone)]
pub struct AffineTemplate {
    r: usize,
    t: Vec<f32>,
    w: Vec<f32>,
    /// Steepest-descent images (6 per sample) with gain and bias removed, weighted.
    sd: Vec<[f32; 6]>,
    h: [[f64; 6]; 6],
    energy: f32,
}
impl AffineTemplate {
    pub fn new(img: &Gray, c: P2, r: usize, s: &mut Scratch) -> Option<AffineTemplate> {
        let (n, m) = (2 * r + 1, 2 * r + 3);
        let mut src = vec![];
        patch_shift(img, c, r + 1, Interp::Fine, s, &mut src);
        let w = window(r);
        let mut t = Vec::with_capacity(n * n);
        let mut sd: Vec<[f32; 6]> = Vec::with_capacity(n * n);
        for j in 0..n {
            for i in 0..n {
                let k = (j + 1) * m + i + 1;
                let (gx, gy) = (0.5 * (src[k + 1] - src[k - 1]), 0.5 * (src[k + m] - src[k - m]));
                let (u, v) = (i as f32 - r as f32, j as f32 - r as f32);
                t.push(src[k]);
                sd.push([gx * u, gx * v, gy * u, gy * v, gx, gy]);
            }
        }
        let mean = dot(&t, &w);
        t.iter_mut().for_each(|v| *v -= mean);
        let energy: f32 = t.iter().zip(&w).map(|(t, w)| t * t * w).sum();
        if energy < 1e-8 {
            return None;
        }
        for c in 0..6 {
            let mean: f32 = sd.iter().zip(&w).map(|(s, w)| s[c] * w).sum();
            sd.iter_mut().for_each(|s| s[c] -= mean);
            let k: f32 = sd.iter().zip(&w).zip(&t).map(|((s, w), t)| s[c] * w * t).sum::<f32>() / energy;
            sd.iter_mut().zip(&t).for_each(|(s, t)| s[c] -= k * t);
        }
        let mut h = [[0.0f64; 6]; 6];
        for (s, w) in sd.iter().zip(&w) {
            for a in 0..6 {
                for b in 0..6 {
                    h[a][b] += (s[a] * s[b] * w) as f64;
                }
            }
        }
        for (s, w) in sd.iter_mut().zip(&w) {
            s.iter_mut().for_each(|v| *v *= w);
        }
        let (mut m, mut b) = (h, [0.0; 6]);
        cholesky(&mut m, &mut b).then_some(AffineTemplate { r, t, w, sd, h, energy })
    }
    /// `p`, `a`: expected position and deformation. The deformation is refined too.
    pub fn align(&self, img: &Gray, p: P2, a: [f64; 4], steps: u32, buf: &mut Vec<f32>) -> Option<AffineHit> {
        let (start, mut p, mut a) = (p, p, a);
        let mut converged = false;
        let rf = self.r as f64;
        for _ in 0..steps {
            patch_affine(img, p, a, self.r, buf);
            let gain = self.t.iter().zip(&self.w).zip(buf.iter()).map(|((t, w), i)| t * w * i).sum::<f32>() / self.energy;
            if !(gain > 0.05 && gain < 20.0) {
                return None;
            }
            let mut b = [0.0f64; 6];
            for (s, i) in self.sd.iter().zip(buf.iter()) {
                for k in 0..6 {
                    b[k] += (s[k] * i) as f64;
                }
            }
            let mut h = self.h;
            if !cholesky(&mut h, &mut b) {
                return None;
            }
            let d = b.map(|v| v / gain as f64);
            // W <- W after the inverse of the increment
            let (i0, i1, i2, i3) = (1.0 + d[0], d[1], d[2], 1.0 + d[3]);
            let det = i0 * i3 - i1 * i2;
            if det.abs() < 0.2 {
                return None;
            }
            let inv = [i3 / det, -i1 / det, -i2 / det, i0 / det];
            let na = [
                a[0] * inv[0] + a[1] * inv[2],
                a[0] * inv[1] + a[1] * inv[3],
                a[2] * inv[0] + a[3] * inv[2],
                a[2] * inv[1] + a[3] * inv[3],
            ];
            p = [p[0] - na[0] * d[4] - na[1] * d[5], p[1] - na[2] * d[4] - na[3] * d[5]];
            a = na;
            if crate::geom::dist(p, start) > rf * 1.5 || !a.iter().all(|v| v.is_finite() && v.abs() < 8.0) {
                return None;
            }
            let size = (d[4] * d[4] + d[5] * d[5]).sqrt() + (d[0].abs() + d[1].abs() + d[2].abs() + d[3].abs()) * rf * 0.5;
            if size < 0.004 {
                converged = true;
                break;
            }
        }
        patch_affine(img, p, a, self.r, buf);
        Some(AffineHit { p, a, ncc: self.ncc(buf), converged })
    }
    fn ncc(&self, patch: &[f32]) -> f32 {
        let mean = dot(&self.w, patch);
        let e: f32 = self.w.iter().zip(patch).map(|(w, p)| w * (p - mean) * (p - mean)).sum();
        let c: f32 = self.t.iter().zip(&self.w).zip(patch).map(|((t, w), p)| t * w * p).sum();
        if e < 1e-9 { 0.0 } else { c / (e * self.energy).sqrt() }
    }
    /// How many of the 3 x 3 parts of the patch no longer look like the reference. A change of light or sharpness touches all parts alike, something
    /// in front of the point covers some of them completely.
    pub fn covered(&self, img: &Gray, h: &AffineHit, buf: &mut Vec<f32>) -> usize {
        patch_affine(img, h.p, h.a, self.r, buf);
        let n = 2 * self.r + 1;
        (0..9)
            .filter(|cell| {
                let span = |k: usize| k * n / 3..(k + 1) * n / 3;
                let (mut m, mut st, mut sp, mut stt, mut spp, mut stp) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
                for y in span(cell / 3) {
                    for x in span(cell % 3) {
                        let (t, p) = (self.t[y * n + x], buf[y * n + x]);
                        m += 1.0;
                        st += t;
                        sp += p;
                        stt += t * t;
                        spp += p * p;
                        stp += t * p;
                    }
                }
                let (vt, vp, c) = (stt - st * st / m, spp - sp * sp / m, stp - st * sp / m);
                // a part without detail cannot tell
                vt > self.energy * m * 0.08 && c < 0.45 * (vt * vp).sqrt()
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Band-limited texture with detail down to a wavelength of about 4 pixels.
    fn texture(x: f64, y: f64) -> f64 {
        let mut v = 0.5;
        for (k, (a, b, p)) in [
            (0.31, 0.17, 0.3),
            (-0.22, 0.41, 1.1),
            (0.53, -0.38, 2.0),
            (0.71, 0.62, 0.7),
            (-0.93, 0.55, 1.9),
            (1.25, 0.2, 0.1),
            (0.12, 1.31, 2.4),
        ]
        .iter()
        .enumerate()
        {
            v += 0.07 / (1.0 + k as f64 * 0.15) * (a * x + b * y + p).sin();
        }
        v
    }
    #[test]
    fn translation_is_unbiased_at_every_fraction() {
        let a = Gray::from_fn(200, 160, texture);
        let (mut s, mut buf) = (Scratch::default(), vec![]);
        let o = Align { interp: Interp::Fine, steps: 20, eps: 1e-4, reach: 8.0 };
        for k in 0..20 {
            let d = [k as f64 * 0.05, 0.37 - k as f64 * 0.04];
            // the light changes too
            let b = Gray::from_fn(200, 160, |x, y| 0.1 + 0.7 * texture(x - d[0], y - d[1]));
            let p = [101.3, 77.8];
            let t = Template::new(&a, p, 10, &mut s).unwrap();
            let h = t.align(&b, p, &o, &mut s, &mut buf).unwrap();
            let e = [h.p[0] - p[0] - d[0], h.p[1] - p[1] - d[1]];
            assert!(e[0].hypot(e[1]) < 0.004, "{k}: {e:?}");
            assert!(h.converged && h.ncc > 0.9995, "{h:?}");
        }
    }
    #[test]
    fn large_motion_through_the_pyramid_with_noise() {
        let tex = crate::synth::Texture::new(11);
        let d = [63.4, -41.7];
        let scene = crate::synth::Scene::new(
            960,
            540,
            vec![crate::synth::Layer::new(&tex, move |t| crate::geom::translation([d[0] * t, d[1] * t]))],
        )
        .noise(0.008);
        let (a, b) = (Pyramid::build(scene.frame(0.0), 5), Pyramid::build(scene.frame(1.0), 5));
        let (mut s, mut buf) = (Scratch::default(), vec![]);
        let k = Klt { r: 10, top: 4, bottom: 0, interp: Interp::Fine };
        let (mut sum, mut count) = (0.0, 0);
        for i in 0..60 {
            let p = [200.0 + (i % 10) as f64 * 55.3, 120.0 + (i / 10) as f64 * 52.1];
            if let Some(h) = k.track_checked(&a, &b, p, p, 0.5, &mut s, &mut buf).filter(|h| h.ncc > 0.9) {
                let e = [h.p[0] - p[0] - d[0], h.p[1] - p[1] - d[1]];
                sum += e[0] * e[0] + e[1] * e[1];
                count += 1;
            }
        }
        let rms = (sum / count as f64).sqrt();
        assert!(count >= 55 && rms < 0.12, "{count} {rms}");
    }
    #[test]
    fn affine_alignment() {
        let a = Gray::from_fn(240, 200, texture);
        let (mut s, mut buf) = (Scratch::default(), vec![]);
        let p = [118.4, 96.2];
        let m = [1.06, -0.09, 0.07, 0.95];
        let (q, det) = ([120.9, 94.7], m[0] * m[3] - m[1] * m[2]);
        let inv = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
        let b = Gray::from_fn(240, 200, |x, y| {
            let (u, v) = (x - q[0], y - q[1]);
            0.05 + 0.8 * texture(p[0] + inv[0] * u + inv[1] * v, p[1] + inv[2] * u + inv[3] * v)
        });
        let t = AffineTemplate::new(&a, p, 12, &mut s).unwrap();
        let h = t.align(&b, p, [1.0, 0.0, 0.0, 1.0], 40, &mut buf).unwrap();
        assert!(crate::geom::dist(h.p, q) < 0.01, "{h:?}");
        assert!(h.a.iter().zip(m).all(|(x, y)| (x - y).abs() < 0.003) && h.ncc > 0.999, "{h:?}");
    }
    #[test]
    fn structureless_patches_are_refused() {
        let g = Gray::from_fn(100, 100, |_, _| 0.5);
        let edge = Gray::from_fn(100, 100, |x, _| if x < 50.0 { 0.2 } else { 0.8 });
        let mut s = Scratch::default();
        assert!(Template::new(&g, [50.0, 50.0], 8, &mut s).is_none());
        assert!(Template::new(&edge, [50.0, 50.0], 8, &mut s).is_none());
    }
}
