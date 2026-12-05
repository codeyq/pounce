//! Deep pictures in a composition (comp-deep): what nodes make of their samples, on the processor, and the flat picture of them on the GPU. Samples are
//! premultiplied light at a depth (z) or over a stretch of depth (z to zback). How overlapping samples are split and joined is that of "Interpreting OpenEXR
//! Deep Pixels" (Peter Hillman, openexr.com): a stretch keeps the share 1 - (1 - alpha)^part of its light in each part of it; samples over the same stretch
//! join with alpha 1 - (1 - a1)(1 - a2), their colours weighted by -ln(1 - alpha).
//! The colour of a sample may come of a flat picture (`deep.recolor`), which only the GPU has: it is kept as so much of the colour of a pixel of that picture,
//! and becomes light where the flat picture is made. Everything that is done to colours is linear, so that this stays so.
use crate::*;
use std::sync::Arc;

/// So much of the colour without alpha that flat picture `of` (a number of the inputs of the flat picture, from 1; 0: none) has at a place, as parts of the frame.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct Ref {
    pub k: f32,
    pub of: u32,
    pub at: [f32; 2],
}
/// Colours of flat pictures that a sample holds at the most.
pub(crate) const REFS: usize = 4;
/// One sample.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct S {
    pub z: f32,
    pub zb: f32,
    pub c: [f32; 4],
    pub r: [Ref; REFS],
}
impl S {
    fn scaled(mut self, k: f32) -> S {
        (0..3).for_each(|i| self.c[i] *= k);
        self.r.iter_mut().for_each(|r| r.k *= k);
        self
    }
}
/// The picture that pixels are of: its size, and where the first of them lies in it. (A file has the pixels of its picture; what was merged with another one or moved has others.)
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct Within {
    pub x: i64,
    pub y: i64,
    pub w: usize,
    pub h: usize,
}
/// A deep picture: the samples of every pixel, from the top left.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct D {
    pub w: usize,
    pub h: usize,
    pub of: Within,
    pub px: Vec<Vec<S>>,
}
impl D {
    /// Its light brought from the colour space that the file names into `to` (primaries; light is linear in both).
    pub fn of_file(d: &pn_media::DeepPicture, to: pn_color::Gamut) -> D {
        let from = pn_color::find_space(&d.space).map_or(to, |s| s.space.gamut);
        let m = (from != to).then(|| from.to(to));
        let lit = |c: [f32; 4]| match &m {
            Some(m) => {
                let v = m.apply([c[0] as f64, c[1] as f64, c[2] as f64]);
                [v[0] as f32, v[1] as f32, v[2] as f32, c[3]]
            }
            None => c,
        };
        let px = (0..d.w * d.h).map(|i| d.samples(i).map(|k| S { z: d.z[k], zb: d.zback[k].max(d.z[k]), c: lit(d.rgba[k]), r: Default::default() }).collect()).collect();
        D { w: d.w, h: d.h, of: Within { x: 0, y: 0, w: d.w, h: d.h }, px }
    }
    fn like(&self, px: Vec<Vec<S>>) -> D {
        D { w: self.w, h: self.h, of: self.of, px }
    }
    fn at(&self, x: usize, y: usize) -> &[S] {
        if x < self.w && y < self.h { &self.px[y * self.w + x] } else { &[] }
    }
    /// What identifies it for those who keep pictures.
    pub fn hash(&self) -> u64 {
        let mut h = vec![];
        h.extend((self.w as u64).to_le_bytes());
        h.extend((self.h as u64).to_le_bytes());
        [self.of.x, self.of.y, self.of.w as i64, self.of.h as i64].iter().for_each(|x| h.extend(x.to_le_bytes()));
        for v in &self.px {
            h.extend((v.len() as u32).to_le_bytes());
            for s in v {
                h.extend(s.z.to_le_bytes());
                h.extend(s.zb.to_le_bytes());
                s.c.iter().for_each(|c| h.extend(c.to_le_bytes()));
                s.r.iter().filter(|r| r.of != 0).for_each(|r| h.extend([r.k.to_bits(), r.of, r.at[0].to_bits(), r.at[1].to_bits()].iter().flat_map(|x| x.to_le_bytes())));
            }
        }
        hash64(&h, 0x6465_6570)
    }
}
/// Alphas so near one are taken as one less a little: what is opaque has a density without end.
const OPAQUE: f32 = 1.0 - 1e-6;
fn density(a: f32) -> f32 {
    -(1.0 - a.clamp(0.0, OPAQUE)).ln()
}
/// A stretch split at depths that lie inside of it: each part with its share of the light.
fn split(s: S, at: &[f32]) -> Vec<S> {
    if s.zb <= s.z {
        return vec![s];
    }
    let cuts: Vec<f32> = at.iter().copied().filter(|z| *z > s.z && *z < s.zb).collect();
    if cuts.is_empty() {
        return vec![s];
    }
    let (len, a) = (s.zb - s.z, s.c[3].clamp(0.0, 1.0));
    let mut out = vec![];
    let mut from = s.z;
    for to in cuts.into_iter().chain([s.zb]) {
        let part = (to - from) / len;
        let ap = if a >= 1.0 { 1.0 } else { 1.0 - (1.0 - a).powf(part) };
        // (of light without alpha: its share of the stretch)
        let k = if a > 0.0 { ap / a } else { part };
        let mut p = s.scaled(k);
        (p.z, p.zb, p.c[3]) = (from, to, ap);
        out.push(p);
        from = to
    }
    out
}
/// Colours of flat pictures together, the same ones once.
fn refs(a: &[Ref; REFS], ka: f32, b: &[Ref; REFS], kb: f32) -> [Ref; REFS] {
    let mut v: Vec<Ref> = vec![];
    for r in a.iter().map(|r| Ref { k: r.k * ka, ..*r }).chain(b.iter().map(|r| Ref { k: r.k * kb, ..*r })).filter(|r| r.of != 0) {
        match v.iter_mut().find(|x| x.of == r.of && x.at == r.at) {
            Some(x) => x.k += r.k,
            None => v.push(r),
        }
    }
    // (more than there is room for: the least go)
    v.sort_by(|x, y| y.k.abs().total_cmp(&x.k.abs()));
    std::array::from_fn(|i| v.get(i).copied().unwrap_or_default())
}
/// Two samples over the same stretch as one.
fn join(a: S, b: S) -> S {
    let (ua, ub) = (density(a.c[3]), density(b.c[3]));
    let alpha = 1.0 - (1.0 - a.c[3].clamp(0.0, 1.0)) * (1.0 - b.c[3].clamp(0.0, 1.0));
    let u = ua + ub;
    // the light of each per density, together over the density of both
    let w = |s: &S, us: f32| if u <= 0.0 { 1.0 } else if s.c[3] > 0.0 { us / s.c[3].min(OPAQUE).max(1e-12) * alpha / u } else { alpha / u };
    let (wa, wb) = (w(&a, ua), w(&b, ub));
    let c: [f32; 3] = std::array::from_fn(|k| a.c[k] * wa + b.c[k] * wb);
    S { z: a.z, zb: a.zb, c: [c[0], c[1], c[2], alpha], r: refs(&a.r, wa, &b.r, wb) }
}
/// The samples of a pixel in order, none of them overlapping another: stretches split where others begin and end, what then lies over the same stretch joined.
pub(crate) fn tidy(v: &[S]) -> Vec<S> {
    let mut at: Vec<f32> = v.iter().flat_map(|s| [s.z, s.zb]).collect();
    at.sort_by(f32::total_cmp);
    at.dedup();
    let mut parts: Vec<S> = v.iter().flat_map(|s| split(*s, &at)).collect();
    parts.sort_by(|a, b| a.z.total_cmp(&b.z).then(a.zb.total_cmp(&b.zb)));
    let mut out: Vec<S> = vec![];
    for s in parts {
        match out.last_mut() {
            Some(l) if l.z == s.z && l.zb == s.zb => *l = join(*l, s),
            _ => out.push(s),
        }
    }
    out
}
/// The samples of both in a frame of this shape, wherever one of them has some.
pub(crate) fn merge(a: &Arc<D>, b: &Arc<D>, w: f64, h: f64) -> D {
    let (a, b) = together(a, b, w, h, true);
    a.like((0..a.w * a.h).map(|i| a.px[i].iter().chain(b.at(i % a.w, i / a.w)).copied().collect()).collect())
}
/// How a deep picture lies in a frame, as footage does: as large as it fits, in the middle. (pixels of the frame for one of its own, where it begins)
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Fit {
    pub k: f64,
    pub x: f64,
    pub y: f64,
}
pub(crate) fn fit(d: &D, w: f64, h: f64) -> Fit {
    let k = (w / d.of.w.max(1) as f64).min(h / d.of.h.max(1) as f64);
    Fit { k, x: (w - d.of.w as f64 * k) * 0.5 + d.of.x as f64 * k, y: (h - d.of.h as f64 * k) * 0.5 + d.of.y as f64 * k }
}
/// Two deep pictures on the same pixels, the finer ones of the two: those that one of them has (`all`; what lies further from the frame than the frame is large is left out), or
/// those of the first one.
fn together(a: &Arc<D>, b: &Arc<D>, w: f64, h: f64, all: bool) -> (Arc<D>, Arc<D>) {
    if (a.w, a.h, a.of) == (b.w, b.h, b.of) {
        return (a.clone(), b.clone());
    }
    let (fa, fb) = (fit(a, w, h), fit(b, w, h));
    let (fine, f) = if fa.k <= fb.k { (a, fa) } else { (b, fb) };
    // where each begins and ends, in pixels of the finer one
    let span = |at: f64, n: usize, k: f64, zero: f64| {
        let from = (at - zero) / f.k;
        [(from + 1e-6).floor() as i64, (from + n as f64 * k / f.k - 1e-6).ceil() as i64]
    };
    let side = |a: [i64; 2], b: [i64; 2], zero: f64, frame: f64| {
        let far = span(-frame, 3, frame, zero);
        if all { [a[0].min(b[0]).max(far[0]), a[1].max(b[1]).min(far[1])] } else { a }
    };
    let x = side(span(fa.x, a.w, fa.k, f.x), span(fb.x, b.w, fb.k, f.x), f.x, w);
    let y = side(span(fa.y, a.h, fa.k, f.y), span(fb.y, b.h, fb.k, f.y), f.y, h);
    let to = D { w: (x[1] - x[0]).max(0) as usize, h: (y[1] - y[0]).max(0) as usize, of: Within { x: fine.of.x + x[0], y: fine.of.y + y[0], ..fine.of }, px: vec![] };
    (on(a, &to, w, h), on(b, &to, w, h))
}
/// A deep picture with the pixels of another one, where both lie in a frame of this shape.
fn on(d: &Arc<D>, to: &D, w: f64, h: f64) -> Arc<D> {
    if (d.w, d.h, d.of) == (to.w, to.h, to.of) {
        return d.clone();
    }
    let (from, f) = (fit(d, w, h), fit(to, w, h));
    let px = (0..to.w * to.h).map(|i| {
        let x = (((i % to.w) as f64 + 0.5) * f.k + f.x - from.x) / from.k;
        let y = (((i / to.w) as f64 + 0.5) * f.k + f.y - from.y) / from.k;
        if x < 0.0 || y < 0.0 { vec![] } else { d.at(x as usize, y as usize).to_vec() }
    });
    Arc::new(to.like(px.collect()))
}
/// A deep picture with no more than `most` pixels to a side, as a texture has them: what lies in the frame, and as much beside it as there is room for. One that has more in the
/// frame itself is drawn with larger ones.
pub(crate) fn drawable(d: &Arc<D>, w: f64, h: f64, most: usize) -> Arc<D> {
    if d.w.max(d.h) <= most {
        return d.clone();
    }
    let k = fit(d, w, h).k;
    let step = ((w / k).max(h / k) / most as f64).ceil().max(1.0);
    let coarse = |n: i64| (n as f64 / step).round() as i64;
    let of = Within { x: coarse(d.of.x), y: coarse(d.of.y), w: coarse(d.of.w as i64).max(1) as usize, h: coarse(d.of.h as i64).max(1) as usize };
    let all = D { w: coarse(d.w as i64).max(1) as usize, h: coarse(d.h as i64).max(1) as usize, of, px: vec![] };
    let f = fit(&all, w, h);
    let part = |n: usize, zero: f64, frame: f64| {
        let [a, b] = [(0.0 - zero) / f.k, (frame - zero) / f.k].map(|x| (x.round().max(0.0) as usize).min(n));
        let from = (a + b).saturating_sub(most) / 2;
        (from.min(n.saturating_sub(most)), n.min(most))
    };
    let ((x, w_), (y, h_)) = (part(all.w, f.x, w), part(all.h, f.y, h));
    on(d, &D { w: w_, h: h_, of: Within { x: of.x + x as i64, y: of.y + y as i64, ..of }, px: vec![] }, w, h)
}
/// How much of the light of a depth comes through what lies in front of it.
fn through(v: &[S], z: f32) -> f32 {
    let mut t = 1.0f32;
    for s in v.iter().filter(|s| s.z < z) {
        let a = s.c[3].clamp(0.0, 1.0);
        // (of a stretch the part in front)
        let part = if s.zb > s.z { ((z.min(s.zb) - s.z) / (s.zb - s.z)).clamp(0.0, 1.0) } else { 1.0 };
        t *= if a >= 1.0 { 0.0 } else { (1.0 - a).powf(part) }
    }
    t
}
/// The samples of `d` with what of them `by` lets through, both in a frame of this shape.
pub(crate) fn holdout(d: &Arc<D>, by: &Arc<D>, w: f64, h: f64) -> D {
    let (d, by) = together(d, by, w, h, false);
    d.like(
        (0..d.w * d.h)
            .map(|i| {
                let h = by.at(i % d.w, i / d.w);
                d.px[i].iter().map(|s| {
                    let t = through(h, s.z);
                    let mut o = s.scaled(t);
                    o.c[3] *= t;
                    o
                }).collect()
            })
            .collect(),
    )
}
/// The colour of flat picture `of` (without its alpha), which is as large as the frame, on every sample, as much as its alpha.
pub(crate) fn recolor(d: &D, of: u32, w: f64, h: f64) -> D {
    let f = fit(d, w, h);
    d.like(
        (0..d.w * d.h)
            .map(|i| d.px[i].iter().map(|s| {
                let mut r = [Ref::default(); REFS];
                let at = [(((i % d.w) as f64 + 0.5) * f.k + f.x) / w, (((i / d.w) as f64 + 0.5) * f.k + f.y) / h];
                r[0] = Ref { k: s.c[3], of, at: at.map(|x| x as f32) };
                S { c: [0.0, 0.0, 0.0, s.c[3]], r, ..*s }
            }).collect())
            .collect(),
    )
}
/// Moved by (dx, dy) pixels (between pixels shared by the four it covers), its depths scaled and moved. All of it, also beyond the picture that it was: the frame cuts it.
pub(crate) fn transform(d: &D, dx: f32, dy: f32, z_scale: f32, z_offset: f32) -> D {
    let (fx, fy) = (dx.floor(), dy.floor());
    let (ax, ay) = (dx - fx, dy - fy);
    let (w, h) = (d.w + (ax > 0.0) as usize, d.h + (ay > 0.0) as usize);
    let mut px: Vec<Vec<S>> = vec![vec![]; w * h];
    for j in 0..d.h {
        for i in 0..d.w {
            for s in &d.px[j * d.w + i] {
                let (mut z, mut zb) = (s.z * z_scale + z_offset, s.zb * z_scale + z_offset);
                if zb < z {
                    std::mem::swap(&mut z, &mut zb)
                }
                for (ox, oy, wt) in [(0, 0, (1.0 - ax) * (1.0 - ay)), (1, 0, ax * (1.0 - ay)), (0, 1, (1.0 - ax) * ay), (1, 1, ax * ay)] {
                    let (x, y) = (i + ox, j + oy);
                    if wt <= 0.0 || x >= w || y >= h {
                        continue;
                    }
                    // (a share of a pixel covers as much less; shares of one surface that land in one pixel cover it together)
                    let mut o = s.scaled(wt);
                    (o.z, o.zb, o.c[3]) = (z, zb, s.c[3] * wt);
                    let to = &mut px[y * w + x];
                    match to.iter_mut().find(|q| q.z == z && q.zb == zb) {
                        Some(q) => {
                            (0..4).for_each(|k| q.c[k] += o.c[k]);
                            q.c[3] = q.c[3].min(1.0);
                            q.r = refs(&q.r, 1.0, &o.r, 1.0)
                        }
                        None => to.push(o),
                    }
                }
            }
        }
    }
    D { w, h, of: Within { x: d.of.x + fx as i64, y: d.of.y + fy as i64, ..d.of }, px }
}
/// Places in space of the samples (`every`: all of them, else the nearest of every pixel), as a camera with this field of view sees them that stands where the
/// frame is 1080 high in px@1080 at the place (0, 0, 0), as `3d.camera` does: its depth `unit` px@1080 a unit; as space is, x to the right, y down, z away. At most `most`.
/// `k`: px@1080 for one of its pixels.
pub(crate) fn points(d: &D, k: f64, fov: f64, unit: f64, every: bool, most: usize) -> Vec<[f64; 3]> {
    let f = 540.0 / (fov.to_radians() * 0.5).tan();
    let mut v = vec![];
    for (i, s) in d.px.iter().enumerate() {
        let (x, y) = ((i % d.w) as f64 + 0.5 + d.of.x as f64 - d.of.w as f64 * 0.5, (i / d.w) as f64 + 0.5 + d.of.y as f64 - d.of.h as f64 * 0.5);
        let mut s = s.clone();
        s.sort_by(|a, b| a.z.total_cmp(&b.z));
        for s in s.iter().take(if every { usize::MAX } else { 1 }) {
            let z = s.z as f64 * unit;
            v.push([x * k * z / f, y * k * z / f, z - f])
        }
    }
    if v.len() > most {
        let step = v.len().div_ceil(most);
        v = v.into_iter().step_by(step).collect()
    }
    v
}
/// The deep pictures of files in the light of `to`, kept while they stay as they are.
pub(crate) fn read(path: &str, to: pn_color::Gamut) -> Result<Arc<D>> {
    type Kept = Mutex<Vec<((String, Option<std::time::SystemTime>, u64, pn_color::Gamut), Arc<D>)>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let m = std::fs::metadata(path).with_context(|| format!("{path} is not there"))?;
    let key = (path.to_string(), m.modified().ok(), m.len(), to);
    let kept = KEPT.get_or_init(Default::default);
    if let Some((_, d)) = kept.lock().iter().find(|x| x.0 == key) {
        return Ok(d.clone());
    }
    let d = Arc::new(D::of_file(&pn_media::deep(std::path::Path::new(path))?, to));
    let mut k = kept.lock();
    k.push((key, d.clone()));
    if k.len() > 8 {
        k.remove(0);
    }
    Ok(d)
}
/// A flat picture of a deep one: its tidy samples, pixel by pixel (`first`: where those of each begin), for the GPU.
#[derive(Clone, Debug)]
pub(crate) struct Flat {
    pub w: usize,
    pub h: usize,
    pub first: Vec<u32>,
    pub samples: Vec<[f32; 4 + 4 * REFS]>,
    pub key: u64,
}
/// `w`, `h`: the frame, whose pictures colour it.
pub(crate) fn flat(d: &D, w: f64, h: f64) -> Flat {
    let mut first = Vec::with_capacity(d.w * d.h + 1);
    let mut samples = vec![];
    first.push(0);
    for v in &d.px {
        for s in tidy(v) {
            let mut row = [0.0f32; 4 + 4 * REFS];
            row[..4].copy_from_slice(&s.c);
            for (i, r) in s.r.iter().enumerate() {
                row[4 + i * 4..8 + i * 4].copy_from_slice(&[r.k, r.of as f32, r.at[0] * w as f32, r.at[1] * h as f32])
            }
            samples.push(row)
        }
        first.push(samples.len() as u32)
    }
    Flat { w: d.w, h: d.h, first, samples, key: hash64(bytemuck::cast_slice(&[w, h]), d.hash()) }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A stretch in thousands of thin parts, every part over what lies behind it: what the tidy samples make.
    #[test]
    fn stretches_are_split_and_joined_as_thin_slices_make_them() {
        let s = |z: f32, zb: f32, c: [f32; 4]| S { z, zb, c, r: Default::default() };
        let v = vec![s(1.0, 3.0, [0.3, 0.1, 0.05, 0.5]), s(2.0, 4.0, [0.05, 0.2, 0.4, 0.6]), s(2.5, 2.5, [0.2, 0.2, 0.2, 0.3])];
        let mut thin: Vec<S> = vec![];
        for x in &v {
            if x.zb == x.z {
                thin.push(*x);
                continue;
            }
            let n = 4000;
            let a = 1.0 - (1.0 - x.c[3]).powf(1.0 / n as f32);
            for k in 0..n {
                let z = x.z + (x.zb - x.z) * (k as f32 + 0.5) / n as f32;
                thin.push(s(z, z, [x.c[0] * a / x.c[3], x.c[1] * a / x.c[3], x.c[2] * a / x.c[3], a]))
            }
        }
        thin.sort_by(|a, b| a.z.total_cmp(&b.z));
        let over = |v: &[S]| v.iter().fold([0.0f32; 4], |o, s| std::array::from_fn(|k| o[k] + s.c[k] * (1.0 - o[3])));
        let (a, b) = (over(&tidy(&v)), over(&thin));
        assert!((0..4).all(|k| (a[k] - b[k]).abs() < 2e-3), "{a:?} {b:?}");
        // nothing overlaps any more
        let t = tidy(&v);
        assert!(t.windows(2).all(|w| w[0].zb <= w[1].z), "{t:?}");
    }
}
static M: crate::fx::Module = crate::fx::Module::new("comp.deep", &[include_str!("deep.metal")]);
/// The flat picture, pixel for pixel; `pics`: the pictures its samples name, in that order, as they lie in the frame.
pub(super) fn drawn(c: &mut crate::fx::Ctx, f: &Flat, pics: &[Tex]) -> Result<Tex> {
    let mut words: Vec<u32> = Vec::with_capacity(f.first.len() + f.samples.len() * (4 + 4 * REFS));
    words.extend(&f.first);
    for s in &f.samples {
        words.extend(s.iter().map(|x| x.to_bits()))
    }
    let none = crate::fx::dummy2();
    let ins: Vec<&Tex> = (0..4).map(|i| pics.get(i).unwrap_or(&none)).collect();
    c.pass(&M, "dp_flat").ins(&ins).u(&[[f.w as f32, f.h as f32, 0.0, 0.0]]).data(&words).at(f.w as u32, f.h as u32, fmt::RGBA16F)
}
