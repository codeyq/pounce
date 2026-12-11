//! Photos for documents: somebody before an even ground, upright, in the middle, with a head of the size that is asked for.
use crate::apple::{self, Face};
use crate::frames::Picture;
use crate::mask::{Edges, Mask, Plate, figure, finish_with};
use pn_base::*;

/// What a document asks for.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Form {
    /// Pixels.
    pub w: u32,
    pub h: u32,
    /// From the chin to the top of the hair, and what is above that: shares of its height.
    pub head: f32,
    pub above: f32,
}
/// Where somebody's head is, in pixels: the middle between the eyes, how far their line is turned (radians), and in the directions along and across that line from there: where the face
/// is in the middle, the top of the hair and the chin.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Head {
    pub eyes: [f32; 2],
    pub turned: f32,
    pub middle: f32,
    pub top: f32,
    pub chin: f32,
}
impl Head {
    fn from(&self, q: [f32; 2]) -> [f32; 2] {
        let (s, c) = self.turned.sin_cos();
        let d = [q[0] - self.eyes[0], q[1] - self.eyes[1]];
        [d[0] * c + d[1] * s, d[1] * c - d[0] * s]
    }
    fn to(&self, q: [f32; 2]) -> [f32; 2] {
        let (s, c) = self.turned.sin_cos();
        [self.eyes[0] + q[0] * c - q[1] * s, self.eyes[1] + q[0] * s + q[1] * c]
    }
}
fn mean(v: &[[f32; 2]]) -> Option<[f32; 2]> {
    let n = v.len() as f32;
    (n > 0.0).then(|| v.iter().fold([0.0; 2], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]))
}
/// The head of a face, with the mask of the person whose it is.
pub fn head(p: &Picture, f: &Face, m: &Mask) -> Head {
    let (w, h) = (p.w as f32, p.h as f32);
    let px = |q: [f32; 2]| [q[0] * w, q[1] * h];
    let b = f.bounds;
    let (fw, fh) = (b.w * w, b.h * h);
    let l = f.landmarks.as_ref();
    let eye = |pupil: Option<[f32; 2]>, v: &[[f32; 2]]| mean(v).or(pupil).map(px);
    let (mut a, mut c) = match l.and_then(|l| Some((eye(l.left_pupil, &l.left_eye)?, eye(l.right_pupil, &l.right_eye)?))) {
        Some(x) => x,
        None => (px([b.x + b.w * 0.3, b.y + b.h * 0.4]), px([b.x + b.w * 0.7, b.y + b.h * 0.4])),
    };
    if a[0] > c[0] {
        std::mem::swap(&mut a, &mut c)
    }
    let turned = (c[1] - a[1]).atan2(c[0] - a[0]);
    let mut o = Head { eyes: [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0], turned: if turned.abs() < 0.5 { turned } else { 0.0 }, middle: 0.0, top: 0.0, chin: 0.0 };
    let edge: Vec<[f32; 2]> = l.map_or(vec![], |l| l.contour.iter().map(|q| o.from(px(*q))).collect());
    let box_chin = o.from(px([b.x + b.w / 2.0, b.y + b.h]))[1];
    o.chin = edge.iter().map(|q| q[1]).fold(f32::MIN, f32::max);
    if edge.len() < 5 || (o.chin - box_chin).abs() > fh * 0.3 {
        o.chin = box_chin
    }
    if edge.len() >= 5 {
        let (x0, x1) = edge.iter().fold((f32::MAX, f32::MIN), |e, q| (e.0.min(q[0]), e.1.max(q[0])));
        // (of a face that is turned aside the eyes say as much as its edges)
        o.middle = (x0 + x1) / 4.0
    }
    // the highest of what is theirs, above the face
    let (mw, mh) = (m.w.max(1), m.h.max(1));
    let mut top = f32::MAX;
    for y in 0..mh {
        for x in 0..mw {
            if m.v[(y * mw + x) as usize] >= 128 {
                let q = o.from([(x as f32 + 0.5) / mw as f32 * w, (y as f32 + 0.5) / mh as f32 * h]);
                if (q[0] - o.middle).abs() < fw * 0.55 && q[1] < top {
                    top = q[1]
                }
            }
        }
    }
    // (a head is so high for its face: what stands higher is a hat, a hand or somebody else)
    let usual = o.chin - fh * 1.45;
    o.top = if top < o.chin - fh * 2.0 || top > o.chin - fh { usual } else { top };
    o
}
/// How a picture of these sizes is cut out: pixels of the result for one of the picture, and where its upper edge lies across the line of the eyes. An error: not enough of the body is seen.
fn cut(o: &Head, form: &Form, (w, h): (f32, f32)) -> Result<(f32, f32)> {
    let high = o.chin - o.top;
    let mut s = form.head * form.h as f32 / high.max(1.0);
    for _ in 0..40 {
        let top = o.top - form.above * form.h as f32 / s;
        let half = form.w as f32 / 2.0 / s;
        // the lower corners are in the picture, or beside it
        let low = [-half, half].map(|x| o.to([o.middle + x, top + form.h as f32 / s])).iter().filter(|q| q[0] >= 0.0 && q[0] <= w).map(|q| q[1]).fold(f32::MIN, f32::max);
        if low <= h + 0.5 {
            return Ok((s, top));
        }
        s *= 1.02;
        ensure!(s * high / form.h as f32 <= form.head * 1.3, "too little is seen below the face: a photo for documents has shoulders");
    }
    bail!("too little is seen below the face: a photo for documents has shoulders")
}
fn linear() -> [f32; 256] {
    std::array::from_fn(|i| { let v = i as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } })
}
fn coded(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8
}
/// Light of one of the two, somebody and what is behind them, also where the other one is: a coarse picture of it.
struct Behind {
    w: usize,
    h: usize,
    v: Vec<[f32; 3]>,
}
impl Behind {
    /// `is`: whether a place of the picture is of it.
    fn of(p: &Picture, lin: &[f32; 256], is: impl Fn(usize, usize) -> bool) -> Behind {
        let n = (p.w.max(p.h) as usize / 160).max(4);
        let (w, h) = ((p.w as usize).div_ceil(n), (p.h as usize).div_ceil(n));
        let mut sum = vec![[0f32; 4]; w * h];
        for y in 0..p.h as usize {
            for x in 0..p.w as usize {
                if is(x, y) {
                    let (c, o) = (&p.bgra[(y * p.w as usize + x) * 4..][..3], &mut sum[y / n * w + x / n]);
                    (0..3).for_each(|k| o[k] += lin[c[2 - k] as usize]);
                    o[3] += 1.0
                }
            }
        }
        // where nothing of it is seen: what is beside
        for _ in 0..w.max(h) {
            if sum.iter().all(|s| s[3] > 0.0) {
                break;
            }
            let was = sum.clone();
            for y in 0..h {
                for x in 0..w {
                    if was[y * w + x][3] == 0.0 {
                        for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                            let (u, v) = (x as i32 + dx, y as i32 + dy);
                            if u >= 0 && v >= 0 && (u as usize) < w && (v as usize) < h {
                                let s = was[v as usize * w + u as usize];
                                if s[3] > 0.0 {
                                    let o = &mut sum[y * w + x];
                                    (0..3).for_each(|k| o[k] += s[k] / s[3]);
                                    o[3] += 1.0
                                }
                            }
                        }
                    }
                }
            }
        }
        Behind { w, h, v: sum.iter().map(|s| std::array::from_fn(|k| s[k] / s[3].max(1.0))).collect() }
    }
    fn at(&self, u: f32, v: f32) -> [f32; 3] {
        let (x, y) = ((u * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (v * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (ix, iy, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
        let g = |x: usize, y: usize| self.v[y.min(self.h - 1) * self.w + x.min(self.w - 1)];
        let (a, b, c, d) = (g(ix, iy), g(ix + 1, iy), g(ix, iy + 1), g(ix + 1, iy + 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}
/// Somebody in a photo, and their mask.
pub struct Sitter {
    pub head: Head,
    mask: Mask,
    behind: Behind,
}
/// The one whose face is the largest. None: no face is seen.
pub fn sitter(p: &Picture) -> Result<Option<Sitter>> {
    let faces = apple::faces(p, true, false)?;
    let Some(f) = faces.iter().max_by(|a, b| (a.bounds.w * a.bounds.h).total_cmp(&(b.bounds.w * b.bounds.h))) else { return Ok(None) };
    let at = [f.bounds.x + f.bounds.w / 2.0, f.bounds.y + f.bounds.h / 2.0];
    let each = figure::each(p)?;
    let mask = match each.into_iter().map(|x| x.1).find(|m| m.at(at) > 0.5) {
        Some(m) => m,
        None => Mask::of(&apple::PersonSegmenter::new(apple::Level::Accurate).next(p)?, p.w, p.h),
    };
    let mask = finish_with(&Plate::new(p)?, &mask, &[], 0.0, Edges::Gently)?;
    let head = head(p, f, &mask);
    let (mask, behind) = strands(p, &head, &mask);
    Ok(Some(Sitter { head, mask, behind }))
}
/// The mean of a mask around every place of it.
fn around(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |v: &[f32], w: usize, h: usize| -> Vec<f32> {
        // along the rows; the result lies on its side
        let mut o = vec![0f32; w * h];
        for y in 0..h {
            let row = &v[y * w..][..w];
            let mut sum: f32 = row[..r.min(w)].iter().sum();
            for x in 0..w {
                if x + r < w {
                    sum += row[x + r]
                }
                if x > r {
                    sum -= row[x - r - 1]
                }
                o[x * h + y] = sum / ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f32
            }
        }
        o
    };
    let one = pass(v, w, h);
    pass(&one, h, w)
}
/// Between strands of hair one sees what is behind: near the edge of the head, what has its colours is it. The mask with that, and what is behind.
fn strands(p: &Picture, o: &Head, m: &Mask) -> (Mask, Behind) {
    let (w, h) = (p.w as usize, p.h as usize);
    let a: Vec<f32> = (0..w * h).map(|i| m.at([((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32])).collect();
    let r = (((o.chin - o.top) * 0.05) as usize).max(2);
    let near = around(&a, w, h, r);
    let lin = linear();
    let behind = Behind::of(p, &lin, |x, y| near[y * w + x] < 0.02);
    let front = Behind::of(p, &lin, |x, y| near[y * w + x] > 0.97);
    let v = (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        let t = a[i];
        if near[i] < 0.02 || near[i] > 0.985 || o.from([x as f32, y as f32])[1] > o.chin - (o.chin - o.top) * 0.1 {
            return (t * 255.0 + 0.5) as u8;
        }
        let (u, q) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
        let (b, f) = (behind.at(u, q), front.at(u, q));
        let c: [f32; 3] = std::array::from_fn(|k| lin[p.bgra[i * 4 + 2 - k] as usize]);
        // (in roots, as one sees them)
        let d = |x: [f32; 3], y: [f32; 3]| (0..3).map(|k| (x[k].sqrt() - y[k].sqrt()).powi(2)).sum::<f32>().sqrt();
        let (apart, away) = (d(b, f), d(c, b));
        // the two look alike: nothing is known
        let sure = ((apart - 0.12) / 0.2).clamp(0.0, 1.0);
        let own = ((away / apart.max(1e-3) - 0.18) / 0.5).clamp(0.0, 1.0);
        ((t * (1.0 - sure) + t.min(own) * sure) * 255.0 + 0.5) as u8
    });
    (Mask { w: p.w, h: p.h, v: v.collect() }, behind)
}
/// Their photo for a document, before a ground of this colour (sRGB).
pub fn made(p: &Picture, s: &Sitter, form: &Form, ground: [u8; 3]) -> Result<Picture> {
    use rayon::prelude::*;
    let (w, h) = (p.w as f32, p.h as f32);
    let (k, top) = cut(&s.head, form, (w, h))?;
    let lin = linear();
    let ground = ground.map(|v| lin[v as usize]);
    let n = ((1.0 / k).ceil() as u32).clamp(1, 6);
    let mut out = Picture { w: form.w, h: form.h, bgra: vec![255; (form.w * form.h * 4) as usize] };
    out.bgra.par_chunks_mut(form.w as usize * 4).enumerate().for_each(|(y, row)| {
        for x in 0..form.w {
            let mut sum = [0f32; 3];
            for i in 0..n * n {
                let (dx, dy) = (((i % n) as f32 + 0.5) / n as f32, ((i / n) as f32 + 0.5) / n as f32);
                let q = s.head.to([s.head.middle + (x as f32 + dx - form.w as f32 / 2.0) / k, top + (y as f32 + dy) / k]);
                let (u, v) = (q[0] / w, q[1] / h);
                let a = if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) { ((s.mask.at([u, v]) - 0.06) / 0.88).clamp(0.0, 1.0) } else { 0.0 };
                if a == 0.0 {
                    (0..3).for_each(|k| sum[k] += ground[k]);
                    continue;
                }
                let (fx, fy) = ((q[0] - 0.5).clamp(0.0, w - 1.0), (q[1] - 0.5).clamp(0.0, h - 1.0));
                let (ix, iy) = (fx as usize, fy as usize);
                let (fx, fy) = (fx.fract(), fy.fract());
                let g = |x: usize, y: usize, c: usize| lin[p.bgra[(y.min(p.h as usize - 1) * p.w as usize + x.min(p.w as usize - 1)) * 4 + 2 - c] as usize];
                let old = s.behind.at(u, v);
                for c in 0..3 {
                    let seen = (g(ix, iy, c) * (1.0 - fx) + g(ix + 1, iy, c) * fx) * (1.0 - fy) + (g(ix, iy + 1, c) * (1.0 - fx) + g(ix + 1, iy + 1, c) * fx) * fy;
                    // what shone through from behind is taken out
                    let own = if a < 0.98 { ((seen - (1.0 - a) * old[c]) / a.max(0.15)).clamp(0.0, 1.0) } else { seen };
                    sum[c] += own * a + ground[c] * (1.0 - a)
                }
            }
            let o = &mut row[x as usize * 4..][..3];
            (0..3).for_each(|c| o[2 - c] = coded(sum[c] / (n * n) as f32))
        }
    });
    Ok(out)
}
/// What is cut out of a photo: people where there are some, else the things that stand out of it. None: nothing does.
pub struct Cut {
    mask: Mask,
    behind: Behind,
    /// Around it, 0..1 of the photo: left, top, right, bottom.
    pub around: [f32; 4],
    pub people: bool,
}
pub fn cut_out(p: &Picture) -> Result<Option<Cut>> {
    let people: Vec<Mask> = figure::each(p)?.into_iter().map(|x| x.1).collect();
    let mut all = people;
    let who = all.iter().any(|m| m.area() > 0.01);
    if !who {
        all = apple::instance_masks(p, apple::Instances::Foreground)?.iter().map(|m| Mask::of(m, p.w, p.h)).collect()
    }
    let Some(mut m) = all.pop() else { return Ok(None) };
    for x in &all {
        m.v.iter_mut().zip(&x.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    let m = finish_with(&Plate::new(p)?, &m, &[], 0.0, Edges::Gently)?;
    let Some(b) = m.bounds().filter(|_| m.area() > 0.002) else { return Ok(None) };
    let (w, h) = (p.w as usize, p.h as usize);
    let a: Vec<f32> = (0..w * h).map(|i| m.at([((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32])).collect();
    let near = around(&a, w, h, (w.max(h) / 150).max(2));
    let behind = Behind::of(p, &linear(), |x, y| near[y * w + x] < 0.02);
    Ok(Some(Cut { mask: m, behind, around: [b.x, b.y, b.x + b.w, b.y + b.h], people: who }))
}
impl Cut {
    /// How much of a place is of it, and its colour there without what shone through from behind (`seen`: sRGB, 0..1).
    pub fn at(&self, uv: [f32; 2], seen: [f32; 3]) -> ([f32; 3], f32) {
        let a = ((self.mask.at(uv) - 0.06) / 0.88).clamp(0.0, 1.0);
        if a <= 0.0 || a >= 0.98 {
            return (seen, if a <= 0.0 { 0.0 } else { 1.0 });
        }
        let old = self.behind.at(uv[0], uv[1]);
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let cod = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (std::array::from_fn(|k| cod(((lin(seen[k].clamp(0.0, 1.0)) - (1.0 - a) * old[k]) / a.max(0.15)).clamp(0.0, 1.0))), a)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const FORM: Form = Form { w: 295, h: 413, head: 0.6, above: 0.1 };
    #[test]
    fn a_head_is_as_large_as_is_asked() {
        // upright, in the middle of a photo: 300 px high
        let o = Head { eyes: [1000.0, 700.0], turned: 0.0, middle: 0.0, top: -150.0, chin: 150.0 };
        let (k, top) = cut(&o, &FORM, (2000.0, 3000.0)).unwrap();
        assert!((k * 300.0 - 0.6 * 413.0).abs() < 1e-3 && (top + 150.0 + 0.1 * 413.0 / k).abs() < 1e-3);
        // where the photo ends a little too soon it comes closer; not where it ends at the chin
        let end = 700.0 + top + 413.0 / k;
        let (near, _) = cut(&o, &FORM, (2000.0, end - 30.0)).unwrap();
        assert!(near > k && near < k * 1.2, "{near} {k}");
        assert!(cut(&o, &FORM, (2000.0, 880.0)).unwrap_err().to_string().contains("shoulders"));
        // turned: there and back
        let o = Head { turned: 0.3, ..o };
        let q = o.from(o.to([12.0, -34.0]));
        assert!((q[0] - 12.0).abs() < 1e-3 && (q[1] + 34.0).abs() < 1e-3);
    }
}
