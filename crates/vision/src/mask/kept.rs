//! Strokes of a brush that stop at the edges of the picture: from the middle of a stroke on, as far as nothing changes much on the way.
use super::away;
use crate::frames::Picture;
use crate::geom::Box2;
use rayon::prelude::*;

/// Where a stroke is laid: places of a part of the picture, read once for all of them.
pub struct Kept {
    /// Left, top, right, bottom in shares of the picture.
    area: [f32; 4],
    w: usize,
    h: usize,
    on: Vec<u8>,
}
impl Kept {
    pub fn read(text: &str) -> Option<Kept> {
        let mut it = text.split_ascii_whitespace();
        let mut area = [0f32; 4];
        for v in &mut area {
            *v = it.next()?.parse().ok().filter(|v: &f32| v.is_finite())?
        }
        let (w, h): (usize, usize) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
        if w == 0 || h == 0 || w > LONG * 2 || h > LONG * 2 || area[2] <= area[0] || area[3] <= area[1] {
            return None;
        }
        let (mut on, mut v) = (Vec::with_capacity(w * h), 0);
        for n in it {
            let n = n.parse::<usize>().ok()?.min(w * h - on.len());
            on.resize(on.len() + n, v);
            v = 1 - v
        }
        on.resize(w * h, 0);
        Some(Kept { area, w, h, on })
    }
    /// What of the picture it is of: left, top, right, bottom.
    pub(super) fn area(&self) -> Box2 {
        Box2::new(self.area[0], self.area[1], self.area[2] - self.area[0], self.area[3] - self.area[1])
    }
    /// The place of it that is farthest from its edge (0..1 of the picture). None: there is nothing of it.
    pub fn innermost(&self) -> Option<[f32; 2]> {
        let (w, h) = (self.w, self.h);
        // (how many cells away the nearest is that is none of it: there and back)
        let mut d = vec![0u32; w * h];
        for i in 0..w * h {
            if self.on[i] == 1 {
                d[i] = 1 + if i % w == 0 || i < w { 0 } else { d[i - 1].min(d[i - w]).min(d[i - w - 1]) }
            }
        }
        for i in (0..w * h).rev() {
            let last = i % w == w - 1 || i / w == h - 1;
            d[i] = d[i].min(1 + if last { 0 } else { d[i + 1].min(d[i + w]).min(d[i + w + 1]) })
        }
        let i = (0..w * h).max_by_key(|i| (d[*i], std::cmp::Reverse(*i))).filter(|i| d[*i] > 0)?;
        Some([self.area[0] + (self.area[2] - self.area[0]) * ((i % w) as f32 + 0.5) / w as f32, self.area[1] + (self.area[3] - self.area[1]) * ((i / w) as f32 + 0.5) / h as f32])
    }
    /// How much of a stroke is there at a place (0..1 of the picture).
    pub fn at(&self, q: [f32; 2]) -> f32 {
        let p = |k: usize, n: usize| ((q[k] - self.area[k]) / (self.area[k + 2] - self.area[k]) * n as f32 - 0.5).clamp(0.0, n as f32 - 1.0);
        let (x, y) = (p(0, self.w), p(1, self.h));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let g = |a: usize, b: usize| self.on[b.min(self.h - 1) * self.w + a.min(self.w - 1)] as f32;
        (g(i, j) * (1.0 - fx) + g(i + 1, j) * fx) * (1.0 - fy) + (g(i, j + 1) * (1.0 - fx) + g(i + 1, j + 1) * fx) * fy
    }
}
/// The same in a photo that was turned by quarters (`heal::turned`).
pub fn kept_turned(text: &str, quarters: u16) -> String {
    let Some(k) = Kept::read(text) else { return text.to_string() };
    let at = |q: [f32; 2]| crate::heal::turned(q, quarters);
    let (a, b) = (at([k.area[0], k.area[1]]), at([k.area[2], k.area[3]]));
    let area = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
    let (w, h) = if quarters % 2 == 1 { (k.h, k.w) } else { (k.w, k.h) };
    let cell = |v: f32, lo: f32, hi: f32, n: usize| (((v - lo) / (hi - lo) * n as f32) as usize).min(n - 1);
    let on = (0..w * h).map(|i| {
        let q = [area[0] + (area[2] - area[0]) * ((i % w) as f32 + 0.5) / w as f32, area[1] + (area[3] - area[1]) * ((i / w) as f32 + 0.5) / h as f32];
        let q = crate::heal::turned(q, (4 - quarters % 4) % 4);
        k.on[cell(q[1], k.area[1], k.area[3], k.h) * k.w + cell(q[0], k.area[0], k.area[2], k.w)] == 1
    });
    write(area, w, h, on)
}
/// Places that are looked at along a stroke.
pub(super) const LONG: usize = 1400;
/// How much may change on the way from the middle of a stroke, beyond what always changes there.
const MOST: f32 = 0.09;
/// Where a stroke (shares of the picture, its radius in heights) is laid when it stops at edges, as `Kept::read` reads it.
pub fn keep(p: &Picture, points: &[[f32; 2]], radius: f32) -> String {
    if points.is_empty() || p.w < 8 || p.h < 8 {
        return String::new();
    }
    let (pw, ph) = (p.w as f32, p.h as f32);
    let aspect = pw / ph;
    let e = |k: usize, f: fn(f32, f32) -> f32| points.iter().map(|p| p[k]).fold(points[0][k], f);
    let r = radius * 1.02 + 1.0 / ph;
    let area = [(e(0, f32::min) - r / aspect).max(0.0), (e(1, f32::min) - r).max(0.0), (e(0, f32::max) + r / aspect).min(1.0), (e(1, f32::max) + r).min(1.0)];
    let (aw, ah) = ((area[2] - area[0]) * pw, (area[3] - area[1]) * ph);
    if aw < 2.0 || ah < 2.0 {
        return String::new();
    }
    let k = (LONG as f32 / aw.max(ah)).min(1.0);
    let (w, h) = (((aw * k) as usize).max(2), ((ah * k) as usize).max(2));
    let place = |i: usize| [area[0] + (area[2] - area[0]) * ((i % w) as f32 + 0.5) / w as f32, area[1] + (area[3] - area[1]) * ((i / w) as f32 + 0.5) / h as f32];
    let at = |x: i32, y: i32| { let q = ((y.clamp(0, p.h as i32 - 1) as u32 * p.w + x.clamp(0, p.w as i32 - 1) as u32) * 4) as usize; [p.bgra[q], p.bgra[q + 1], p.bgra[q + 2]].map(|v| v as f32 / 255.0) };
    // (the mean of nine: noise is no edge)
    let c: Vec<[f32; 3]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let q = place(i);
            let (x, y) = ((q[0] * pw) as i32, (q[1] * ph) as i32);
            let mut s = [0f32; 3];
            (-1..=1).for_each(|b| (-1..=1).for_each(|a| { let v = at(x + a, y + b); (0..3).for_each(|k| s[k] += v[k] / 9.0) }));
            s
        })
        .collect();
    let m = |q: [f32; 2]| [q[0] * aspect, q[1]];
    let far: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let q = m(place(i));
            if points.len() == 1 { away(q, m(points[0]), m(points[0])) } else { points.windows(2).map(|v| away(q, m(v[0]), m(v[1]))).fold(f32::MAX, f32::min) }
        })
        .collect();
    let core = (radius * 0.3).max(1.5 / (ph * k));
    let step = |i: usize, j: usize| (0..3).map(|k| (c[i][k] - c[j][k]).abs()).fold(0.0, f32::max);
    // what always changes there: leaves, a weave
    let mut usual: Vec<f32> = (0..w * h).filter(|i| far[*i] < core && i % w + 1 < w).map(|i| step(i, i + 1)).collect();
    if usual.is_empty() {
        return String::new();
    }
    usual.sort_by(f32::total_cmp);
    let usual = usual[usual.len() * 4 / 5] * 1.5 + 0.004;
    let mut d: Vec<f32> = far.iter().map(|f| if *f < core { 0.0 } else { 1e6 }).collect();
    let cost = |i: usize, j: usize| (step(i, j) - usual).max(0.0) + 1e-5;
    for _ in 0..3 {
        for i in 0..w * h {
            if i % w > 0 { d[i] = d[i].min(d[i - 1] + cost(i, i - 1)) }
            if i >= w { d[i] = d[i].min(d[i - w] + cost(i, i - w)) }
        }
        for i in (0..w * h).rev() {
            if i % w + 1 < w { d[i] = d[i].min(d[i + 1] + cost(i, i + 1)) }
            if i + w < w * h { d[i] = d[i].min(d[i + w] + cost(i, i + w)) }
        }
    }
    // (single places go with what is around them)
    let on = |x: i32, y: i32| x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && d[y as usize * w + x as usize] < MOST;
    let v: Vec<bool> = (0..w * h).map(|i| (-1..=1).map(|b| (-1..=1).filter(|a| on((i % w) as i32 + a, (i / w) as i32 + b)).count()).sum::<usize>() > 4).collect();
    write(area, w, h, v.into_iter())
}
/// Places of an area, row by row, as `Kept::read` reads them.
pub(super) fn write(area: [f32; 4], w: usize, h: usize, v: impl Iterator<Item = bool>) -> String {
    let mut o = format!("{:.5} {:.5} {:.5} {:.5} {w} {h}", area[0], area[1], area[2], area[3]);
    let (mut now, mut n) = (false, 0);
    for x in v {
        if x != now {
            o += &format!(" {n}");
            (now, n) = (x, 0)
        }
        n += 1
    }
    o += &format!(" {n}");
    o
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A photo that is turned takes along where a stroke is, and back.
    #[test]
    fn what_is_kept_is_turned() {
        let on = (0..40 * 30).map(|i| i % 40 < 10 && i / 40 < 20);
        let was = write([0.2, 0.1, 0.6, 0.5], 40, 30, on);
        for n in 0..4u16 {
            let now = kept_turned(&was, n);
            let (a, b) = (Kept::read(&was).unwrap(), Kept::read(&now).unwrap());
            for q in [[0.22, 0.12], [0.28, 0.35], [0.35, 0.2], [0.25, 0.45]] {
                assert_eq!(a.at(q) > 0.5, b.at(crate::heal::turned(q, n)) > 0.5, "{n} {q:?}")
            }
            assert_eq!(Kept::read(&kept_turned(&now, (4 - n) % 4)).unwrap().on, a.on, "{n}")
        }
    }
    /// A stroke along the edge between two colours stays on its side, over a weave it covers all of its width.
    #[test]
    fn a_stroke_stops_at_an_edge() {
        let (w, h) = (600u32, 400u32);
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let weave = if (x / 2 + y / 2) % 2 == 0 { 8 } else { 0 };
                if y < 200 { [60 + weave, 90 + weave, 160 + weave] } else { [150 + weave, 140 + weave, 90 + weave] }
            })
            .collect();
        let p = Picture::from_rgb(w, h, &rgb);
        let k = Kept::read(&keep(&p, &[[0.2, 0.46], [0.8, 0.46]], 0.08)).unwrap();
        assert!(k.at([0.5, 0.40]) > 0.9 && k.at([0.5, 0.48]) > 0.9, "its own side: {} {}", k.at([0.5, 0.40]), k.at([0.5, 0.48]));
        assert!(k.at([0.5, 0.515]) < 0.1 && k.at([0.3, 0.53]) < 0.1, "beyond the edge: {} {}", k.at([0.5, 0.515]), k.at([0.3, 0.53]));
    }
}
