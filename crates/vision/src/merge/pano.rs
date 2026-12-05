//! Photographs that overlap become one wider picture: the camera turned about itself, and how far it did is what explains where the same things are seen in two of them
//! (Brown, Lowe: Automatic panoramic image stitching using invariant features, 2007). Where two of them meet the border runs where they agree, so that nobody is there
//! twice or by half (borders by watershed: Gracias et al., Fast image blending using watersheds and graph cuts, 2009).
use super::place::{self, Both, Looked};
use crate::fit::Dof;
use crate::geom::P2;
use half::f16;
use pn_color::Mat3;
use pn_media::Light;
use rayon::prelude::*;

type V3 = [f64; 3];
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-300);
    a.map(|v| v / l)
}
fn turned_back(m: &Mat3) -> Mat3 {
    let m = &m.0;
    Mat3([m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]])
}
/// Turned about an axis by its length.
fn turn(w: V3) -> Mat3 {
    let a = dot(w, w).sqrt();
    let k = unit(w);
    let (s, c) = (a.sin(), 1.0 - a.cos());
    let [x, y, z] = k;
    Mat3([1.0 - c * (y * y + z * z), c * x * y - s * z, c * x * z + s * y, c * x * y + s * z, 1.0 - c * (x * x + z * z), c * y * z - s * x, c * x * z - s * y, c * y * z + s * x, 1.0 - c * (x * x + y * y)])
}
/// How flat pictures become one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Projection {
    /// What is straight stays straight. Not wider than a wide lens.
    Perspective,
    /// What stands upright stays so; the horizon goes all the way round.
    Cylindrical,
    Spherical,
}
impl Projection {
    pub const ALL: [Projection; 3] = [Projection::Perspective, Projection::Cylindrical, Projection::Spherical];
    pub fn id(self) -> &'static str {
        match self {
            Projection::Perspective => "perspective",
            Projection::Cylindrical => "cylindrical",
            Projection::Spherical => "spherical",
        }
    }
    pub fn of(id: &str) -> Option<Projection> {
        Projection::ALL.into_iter().find(|p| p.id() == id)
    }
    fn at(self, d: V3) -> Option<P2> {
        let flat = d[0].hypot(d[2]);
        match self {
            Projection::Perspective => (d[2] > 0.17 * dot(d, d).sqrt()).then(|| [d[0] / d[2], d[1] / d[2]]),
            Projection::Cylindrical => (flat > 0.12 * dot(d, d).sqrt()).then(|| [d[0].atan2(d[2]), d[1] / flat]),
            Projection::Spherical => Some([d[0].atan2(d[2]), d[1].atan2(flat)]),
        }
    }
    fn back(self, p: P2) -> V3 {
        match self {
            Projection::Perspective => [p[0], p[1], 1.0],
            Projection::Cylindrical => [p[0].sin(), p[1], p[0].cos()],
            Projection::Spherical => [p[0].sin() * p[1].cos(), p[1].sin(), p[0].cos() * p[1].cos()],
        }
    }
}
/// What becomes of the uneven border.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Edges {
    /// The largest frame that is full.
    Crop,
    /// The outer parts are stretched until the frame is full.
    Fill,
    /// As it is: what nobody took is black.
    Leave,
}
impl Edges {
    pub const ALL: [&str; 3] = ["crop", "fill", "leave"];
    pub fn of(id: &str) -> Option<Edges> {
        [Edges::Crop, Edges::Fill, Edges::Leave].into_iter().zip(Edges::ALL).find(|e| e.1 == id).map(|e| e.0)
    }
}

/// The same place in two photographs, from the middle of each, in widths of a photograph.
struct Link {
    a: usize,
    b: usize,
    at: Vec<[P2; 2]>,
}
/// The lens: its focal length in widths, and how it bends what is straight.
#[derive(Copy, Clone, Debug)]
struct Lens {
    f: f64,
    k: f64,
}
/// Where a place of the photograph would be without that: it grows with the square of how far it is from the middle.
fn ray(p: P2, l: Lens) -> V3 {
    let g = 1.0 + l.k * (p[0] * p[0] + p[1] * p[1]);
    unit([p[0] * g / l.f, p[1] * g / l.f, 1.0])
}
/// Where a direction in front of the camera is on the photograph.
fn on(d: V3, l: Lens) -> Option<P2> {
    if d[2] < 0.05 * dot(d, d).sqrt() {
        return None;
    }
    let q = [l.f * d[0] / d[2], l.f * d[1] / d[2]];
    let mut p = q;
    for _ in 0..5 {
        let g = 1.0 + l.k * (p[0] * p[0] + p[1] * p[1]);
        if g < 0.4 {
            return None;
        }
        p = q.map(|v| v / g)
    }
    Some(p)
}
/// The turn that brings the rays of `b` to those of `a` (Horn: Closed-form solution of absolute orientation using unit quaternions, 1987).
fn between(at: &[[P2; 2]], f: Lens) -> Mat3 {
    let mut s = [[0f64; 3]; 3];
    for [p, q] in at {
        let (p, q) = (ray(*p, f), ray(*q, f));
        (0..3).for_each(|i| (0..3).for_each(|j| s[i][j] += q[i] * p[j]))
    }
    let n = [
        [s[0][0] + s[1][1] + s[2][2], s[1][2] - s[2][1], s[2][0] - s[0][2], s[0][1] - s[1][0]],
        [s[1][2] - s[2][1], s[0][0] - s[1][1] - s[2][2], s[0][1] + s[1][0], s[2][0] + s[0][2]],
        [s[2][0] - s[0][2], s[0][1] + s[1][0], s[1][1] - s[0][0] - s[2][2], s[1][2] + s[2][1]],
        [s[0][1] - s[1][0], s[2][0] + s[0][2], s[1][2] + s[2][1], s[2][2] - s[0][0] - s[1][1]],
    ];
    let m = strongest(n);
    let [w, x, y, z] = m;
    Mat3([w * w + x * x - y * y - z * z, 2.0 * (x * y - w * z), 2.0 * (x * z + w * y), 2.0 * (x * y + w * z), w * w - x * x + y * y - z * z, 2.0 * (y * z - w * x), 2.0 * (x * z - w * y), 2.0 * (y * z + w * x), w * w - x * x - y * y + z * z])
}
/// The direction of a symmetric matrix that grows most (Jacobi's rotations).
fn strongest<const N: usize>(a: [[f64; N]; N]) -> [f64; N] {
    let (v, e) = directions(a);
    let i = (0..N).max_by(|i, j| e[*i].total_cmp(&e[*j])).unwrap_or(0);
    std::array::from_fn(|k| v[k][i])
}
fn directions<const N: usize>(mut a: [[f64; N]; N]) -> ([[f64; N]; N], [f64; N]) {
    let mut v = [[0f64; N]; N];
    (0..N).for_each(|i| v[i][i] = 1.0);
    for _ in 0..60 {
        for p in 0..N {
            for q in p + 1..N {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let t = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
                let (s, c) = t.sin_cos();
                for k in 0..N {
                    let (x, y) = (a[k][p], a[k][q]);
                    (a[k][p], a[k][q]) = (c * x - s * y, s * x + c * y)
                }
                for k in 0..N {
                    let (x, y) = (a[p][k], a[q][k]);
                    (a[p][k], a[q][k]) = (c * x - s * y, s * x + c * y)
                }
                for k in 0..N {
                    let (x, y) = (v[k][p], v[k][q]);
                    (v[k][p], v[k][q]) = (c * x - s * y, s * x + c * y)
                }
            }
        }
    }
    (v, std::array::from_fn(|i| a[i][i]))
}
/// Where a place of `b` is seen in `a`.
fn seen(p: P2, f: Lens, ra: &Mat3, rb: &Mat3) -> Option<P2> {
    on(turned_back(ra).apply(rb.apply(ray(p, f))), f)
}
/// Mean distance, outliers cut off, of the best turns for a focal length.
fn misses(links: &[Link], f: f64) -> f64 {
    let f = Lens { f, k: 0.0 };
    let (mut s, mut n) = (0.0, 0.0);
    for l in links {
        let r = between(&l.at, f);
        for [p, q] in &l.at {
            let d = seen(*q, f, &Mat3::ID, &r).map_or(1.0, |e| crate::geom::dist(e, *p));
            s += d.min(0.01);
            n += 1.0
        }
    }
    s / f64::max(n, 1.0)
}
/// What the camera did.
#[derive(Clone, Debug)]
pub struct Cameras {
    /// In widths of a photograph.
    pub focal: f64,
    /// How much longer the width from the middle to a side is made (0.01: one per cent).
    pub bend: f64,
    /// From a photograph to the world; None: it is none of them.
    pub turns: Vec<Option<Mat3>>,
    /// Pixels of the small pictures by which the same place is seen beside itself.
    pub off: f64,
    /// The same where each gives way.
    pub left: f64,
    /// What turning does not explain, of each photograph.
    near: Vec<Near>,
}
/// The camera was not only turned: a hand moved it, and what is near lies elsewhere. Where two photographs meet, both give way by half.
#[derive(Clone, Debug, Default)]
struct Near {
    /// Of a photograph, in widths, over a grid.
    d: Vec<[f32; 2]>,
    high: f64,
}
const COLS: usize = 33;
const ROWS: usize = 25;
/// As far as a point speaks for what is about it, and how many have to.
const ABOUT: f64 = 0.03;
const FEW: f64 = 1.5;
impl Near {
    fn find(n: usize, links: &[&Link], l: Lens, turns: &[Option<Mat3>], high: f64) -> Near {
        let mut at: Vec<(P2, P2)> = vec![];
        for k in links.iter().filter(|k| k.a == n || k.b == n) {
            let (Some(ra), Some(rb)) = (&turns[k.a], &turns[k.b]) else { continue };
            let me = if k.a == n { ra } else { rb };
            for [p, q] in &k.at {
                let (a, b) = (ra.apply(ray(*p, l)), rb.apply(ray(*q, l)));
                let mine = if k.a == n { *p } else { *q };
                if let Some(x) = on(turned_back(me).apply([a[0] + b[0], a[1] + b[1], a[2] + b[2]]), l) {
                    let d = [mine[0] - x[0], mine[1] - x[1]];
                    if d[0].hypot(d[1]) < 0.02 {
                        at.push((x, d))
                    }
                }
            }
        }
        if at.is_empty() {
            return Near::default();
        }
        let d = (0..COLS * ROWS)
            .into_par_iter()
            .map(|i| {
                let c = [(i % COLS) as f64 / (COLS - 1) as f64 - 0.5, ((i / COLS) as f64 / (ROWS - 1) as f64 - 0.5) * high];
                let (mut s, mut n) = ([0.0; 2], FEW);
                for (x, d) in &at {
                    let r = ((x[0] - c[0]).powi(2) + (x[1] - c[1]).powi(2)) / (2.0 * ABOUT * ABOUT);
                    if r < 9.0 {
                        let w = (-r).exp();
                        (s, n) = ([s[0] + w * d[0], s[1] + w * d[1]], n + w)
                    }
                }
                s.map(|v| (v / n) as f32)
            })
            .collect();
        Near { d, high }
    }
    fn at(&self, p: P2) -> P2 {
        if self.d.is_empty() {
            return [0.0; 2];
        }
        let (x, y) = (((p[0] + 0.5) * (COLS - 1) as f64).clamp(0.0, (COLS - 1) as f64), ((p[1] / self.high + 0.5) * (ROWS - 1) as f64).clamp(0.0, (ROWS - 1) as f64));
        let (i, j) = ((x as usize).min(COLS - 2), (y as usize).min(ROWS - 2));
        let (u, v) = (x - i as f64, y - j as f64);
        let q = |i: usize, j: usize| self.d[j * COLS + i].map(f64::from);
        let (a, b, c, d) = (q(i, j), q(i + 1, j), q(i, j + 1), q(i + 1, j + 1));
        [0, 1].map(|k| (a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v)
    }
}
/// A photograph, reduced by a whole number: pixels that are left over at its right and bottom are not in it.
pub struct Small {
    pub l: Light,
    /// Its whole size in its own pixels.
    w: f64,
    h: f64,
    /// Pixels of the photograph across.
    whole: usize,
}
/// The longest side of a small photograph.
const LESS: usize = 1800;
impl Small {
    pub fn of(l: &Light) -> Small {
        let k = l.w.max(l.h).div_ceil(LESS).max(1);
        let (w, h) = ((l.w / k).max(1), (l.h / k).max(1));
        let mut px = vec![[f16::ZERO; 3]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let mut s = [0f32; 3];
                for j in 0..k {
                    for p in &l.px[(y * k + j) * l.w + x * k..][..k] {
                        (0..3).for_each(|c| s[c] += p[c].to_f32())
                    }
                }
                *o = s.map(|v| f16::from_f32(v / (k * k) as f32))
            }
        });
        Small { l: Light { w, h, px, ..*l }, w: l.w as f64 / k as f64, h: l.h as f64 / k as f64, whole: l.w }
    }
}
/// `gains`: what makes them equally bright; `focal`: as the files say it, in widths.
pub fn cameras(small: &[Small], gains: &[f32], focal: Option<f64>) -> Result<Cameras, String> {
    let w = small[0].w;
    let n = small.len();
    if small.iter().any(|s| (s.w, s.h) != (small[0].w, small[0].h)) {
        return Err("these photos are of different sizes, or some stand upright".into());
    }
    let top = small.iter().zip(gains).map(|(s, g)| s.l.full * g).fold(f32::MAX, f32::min);
    let looks: Vec<_> = small.par_iter().zip(gains).map(|(s, g)| place::pyramid(&s.l, *g, Both { low: 0.01, top: 0.9 * top })).collect();
    let looked: Vec<Looked> = looks.par_iter().map(Looked::new).collect();
    let pairs: Vec<(usize, usize)> = (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b))).filter(|(a, b)| n <= 14 || b - a <= 3 || b - a >= n - 2 || (b - a) % 5 < 2 && b - a < 40).collect();
    let middle = |l: &Small, p: P2| [(p[0] - l.w * 0.5) / w, (p[1] - l.h * 0.5) / w];
    let mut links: Vec<Link> = pairs
        .into_par_iter()
        .filter_map(|(a, b)| {
            let p = place::place(&looked[a], &looked[b], Dof::PERSPECTIVE)?;
            Some(Link { a, b, at: p.at.iter().map(|[x, y]| [middle(&small[a], *x), middle(&small[b], *y)]).collect() })
        })
        .filter(|l| l.at.len() >= 12)
        .collect();
    if links.is_empty() {
        return Err("no two of these photos overlap".into());
    }
    let f = focal.unwrap_or_else(|| {
        let at = |i: usize| 0.35 * 1.05f64.powi(i as i32);
        let best = (0..70).into_par_iter().map(|i| (misses(&links, at(i)), i)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))).map_or(20, |b| b.1);
        at(best)
    });
    // two trees that are alike are no turn of a camera
    links.retain(|l| misses(std::slice::from_ref(l), f) < 0.007);
    if links.is_empty() {
        return Err("these photos were not taken from one place".into());
    }
    let mut f = Lens { f, k: 0.0 };
    // from the one that sees most, along what is seen best
    let mut turns: Vec<Option<Mat3>> = vec![None; n];
    let count = |i: usize| links.iter().filter(|l| l.a == i || l.b == i).map(|l| l.at.len()).sum::<usize>();
    let first = (0..n).max_by_key(|i| (count(*i), usize::MAX - i.abs_diff(n / 2))).unwrap_or(0);
    turns[first] = Some(Mat3::ID);
    while let Some(l) = links.iter().filter(|l| turns[l.a].is_some() != turns[l.b].is_some()).max_by_key(|l| l.at.len()) {
        let r = between(&l.at, f);
        match (turns[l.a], turns[l.b]) {
            (Some(a), None) => turns[l.b] = Some(a.mul(&r)),
            (_, b) => turns[l.a] = b.map(|b| b.mul(&turned_back(&r))),
        }
    }
    let used: Vec<&Link> = links.iter().filter(|l| turns[l.a].is_some() && turns[l.b].is_some()).collect();
    // what the file says is true to a few hundredths; where near things were seen from several places another focal length may make them meet, and is taken when they do
    let mut off = f64::MAX;
    if let Some(k) = focal {
        let (mut f2, mut t2) = (f, turns.clone());
        off = adjust(&used, &mut f2, &mut t2, first, [k * 0.94, k * 1.06]);
        let free = adjust(&used, &mut f, &mut turns, first, [0.2, 12.0]);
        if off < free * 1.8 || off * w < 1.0 { (f, turns) = (f2, t2) } else { off = free }
    } else {
        off = off.min(adjust(&used, &mut f, &mut turns, first, [0.2, 12.0]))
    }
    let near: Vec<Near> = (0..n).map(|i| if turns[i].is_some() { Near::find(i, &used, f, &turns, small[i].h / w) } else { Near::default() }).collect();
    // what is left of it
    let left = {
        let back = |i: usize, p: P2| { let mut x = p; for _ in 0..4 { let d = near[i].at(x); x = [p[0] - d[0], p[1] - d[1]] } x };
        let mut d: Vec<f64> = used.iter().flat_map(|l| l.at.iter().filter_map(|[p, q]| Some(crate::geom::dist(seen(back(l.b, *q), f, turns[l.a].as_ref()?, turns[l.b].as_ref()?)?, back(l.a, *p))))).collect();
        d.sort_by(f64::total_cmp);
        d.get(d.len() / 2).copied().unwrap_or(off)
    };
    upright(&mut turns);
    Ok(Cameras { focal: f.f, bend: f.k * 0.25, turns, off: off * w, left: left * w, near })
}
const MOST: usize = 64;
/// How much lenses bend, usually: 0.04 at the sides.
const BEND: f64 = 0.16;
/// All turns and the focal length together, so that the same places meet (Gauss, Newton; Levenberg; Huber).
fn adjust(links: &[&Link], f: &mut Lens, turns: &mut [Option<Mat3>], first: usize, within: [f64; 2]) -> f64 {
    let who: Vec<usize> = (0..turns.len()).filter(|i| turns[*i].is_some() && *i != first).take(MOST - 1).collect();
    let size = who.len() * 3 + 2;
    let place = |i: usize| who.iter().position(|w| *w == i).map(|p| p * 3 + 2);
    let huber = |d: f64, s: f64| if d <= s { 1.0 } else { s / d };
    let cost = |f: Lens, t: &[Option<Mat3>], s: f64| -> f64 {
        (f.k / BEND * s).powi(2) + links.iter().map(|l| match (&t[l.a], &t[l.b]) {
            (Some(a), Some(b)) => l.at.iter().map(|[p, q]| { let d = seen(*q, f, a, b).map_or(1.0, |e| crate::geom::dist(e, *p)); if d <= s { d * d } else { 2.0 * s * d - s * s } }).sum::<f64>(),
            _ => 0.0,
        }).sum::<f64>()
    };
    let (mut damp, mut s) = (1e-3, 3e-3);
    let mut now = cost(*f, turns, s);
    for step in 0..40 {
        if step == 10 {
            s = 1e-3;
            now = cost(*f, turns, s)
        }
        let mut a = vec![0f64; size * size];
        let mut b = vec![0f64; size];
        for l in links {
            let (Some(ra), Some(rb)) = (turns[l.a], turns[l.b]) else { continue };
            // a step of each: the focal length, three of `a`, three of `b`
            let h = 1e-6;
            let ts: Vec<(Lens, Mat3, Mat3, Option<usize>)> = (0..8).map(|k| {
                let mut w = [0.0; 3];
                match k {
                    0 => (Lens { f: f.f * (1.0 + h), ..*f }, ra, rb, Some(0)),
                    7 => (Lens { k: f.k + h, ..*f }, ra, rb, Some(1)),
                    1..=3 => { w[k - 1] = h; (*f, turn(w).mul(&ra), rb, place(l.a).map(|p| p + k - 1)) }
                    _ => { w[k - 4] = h; (*f, ra, turn(w).mul(&rb), place(l.b).map(|p| p + k - 4)) }
                }
            }).collect();
            for [p, q] in &l.at {
                let Some(e) = seen(*q, *f, &ra, &rb) else { continue };
                let r = [e[0] - p[0], e[1] - p[1]];
                let w = huber(r[0].hypot(r[1]), s);
                let d: Vec<(usize, P2)> = ts.iter().filter_map(|(f, ra, rb, at)| { let e2 = seen(*q, *f, ra, rb)?; Some(((*at)?, [(e2[0] - e[0]) / h, (e2[1] - e[1]) / h])) }).collect();
                for (i, di) in &d {
                    b[*i] -= w * (di[0] * r[0] + di[1] * r[1]);
                    for (j, dj) in &d {
                        a[i * size + j] += w * (di[0] * dj[0] + di[1] * dj[1])
                    }
                }
            }
        }
        let mut better = false;
        for _ in 0..8 {
            let mut m = a.clone();
            for i in 0..size {
                m[i * size + i] += damp * a[i * size + i].max(1e-9)
            }
            // (a lens that is corrected bends nothing: little has to speak for it)
            m[size + 1] += (s / BEND).powi(2);
            let mut b = b.clone();
            b[1] -= (s / BEND).powi(2) * f.k;
            let Some(x) = solve(m, b, size) else { damp *= 10.0; continue };
            let f2 = Lens { f: (f.f * (1.0 + x[0].clamp(-0.2, 0.2))).clamp(within[0], within[1]), k: f.k + x[1] };
            let t2: Vec<Option<Mat3>> = turns.iter().enumerate().map(|(i, t)| match (t, place(i)) { (Some(t), Some(p)) => Some(turn([x[p], x[p + 1], x[p + 2]]).mul(t)), (t, _) => *t }).collect();
            let c = cost(f2, &t2, s);
            if c < now && f2.k.abs() < 0.6 {
                better = now - c > now * 1e-7;
                (*f, now, damp) = (f2, c, damp * 0.3);
                turns.copy_from_slice(&t2);
                break;
            }
            damp *= 10.0
        }
        if !better && step > 10 {
            break;
        }
    }
    let mut d: Vec<f64> = links.iter().flat_map(|l| l.at.iter().filter_map(|[p, q]| Some(crate::geom::dist(seen(*q, *f, turns[l.a].as_ref()?, turns[l.b].as_ref()?)?, *p)))).collect();
    if d.is_empty() {
        return 0.0;
    }
    let n = d.len() / 2;
    *d.select_nth_unstable_by(n, f64::total_cmp).1
}
fn solve(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for c in 0..n {
        let p = (c..n).max_by(|i, j| a[i * n + c].abs().total_cmp(&a[j * n + c].abs()))?;
        if a[p * n + c].abs() < 1e-14 {
            return None;
        }
        if p != c {
            (0..n).for_each(|k| a.swap(p * n + k, c * n + k));
            b.swap(p, c)
        }
        for r in c + 1..n {
            let k = a[r * n + c] / a[c * n + c];
            if k != 0.0 {
                (c..n).for_each(|j| a[r * n + j] -= k * a[c * n + j]);
                b[r] -= k * b[c]
            }
        }
    }
    for c in (0..n).rev() {
        b[c] = (b[c] - (c + 1..n).map(|j| a[c * n + j] * b[j]).sum::<f64>()) / a[c * n + c]
    }
    b.iter().all(|v| v.is_finite()).then_some(b)
}
/// The horizon lies level: photographers hold their cameras so, whichever way they turn them (Brown, Lowe, section 5).
fn upright(turns: &mut [Option<Mat3>]) {
    let axis = |t: &Mat3, k: usize| [t.0[k], t.0[3 + k], t.0[6 + k]];
    let all: Vec<Mat3> = turns.iter().flatten().copied().collect();
    let mut s = [[0f64; 3]; 3];
    let (mut down, mut ahead) = ([0.0; 3], [0.0; 3]);
    for t in &all {
        let x = axis(t, 0);
        (0..3).for_each(|i| (0..3).for_each(|j| s[i][j] += x[i] * x[j]));
        let (y, z) = (axis(t, 1), axis(t, 2));
        (0..3).for_each(|i| { down[i] += y[i]; ahead[i] += z[i] })
    }
    let (v, e) = directions(s);
    let mut order = [0, 1, 2];
    order.sort_by(|a, b| e[*a].total_cmp(&e[*b]));
    let least: V3 = std::array::from_fn(|k| v[k][order[0]]);
    // (a row of pictures above each other, or a few beside each other: their sides are nearly one line, and the middle of what is down says more)
    let y = if e[order[1]] > 0.02 * all.len() as f64 { if dot(least, down) < 0.0 { least.map(|v| -v) } else { least } } else { unit(down) };
    let side: V3 = std::array::from_fn(|k| v[k][order[2]]);
    let y = if e[order[1]] > 0.02 * all.len() as f64 { y } else { let d = dot(y, side); unit([y[0] - d * side[0], y[1] - d * side[1], y[2] - d * side[2]]) };
    let d = dot(ahead, y);
    let z = [ahead[0] - d * y[0], ahead[1] - d * y[1], ahead[2] - d * y[2]];
    let z = if dot(z, z) < 1e-6 { unit(cross(side, y)) } else { unit(z) };
    let x = cross(y, z);
    let world = Mat3([x[0], x[1], x[2], y[0], y[1], y[2], z[0], z[1], z[2]]);
    turns.iter_mut().flatten().for_each(|t| *t = world.mul(t))
}

// ------------------------------------------------------------------ the picture
/// Pixels of a side of the pictures in which borders are found, of the panorama.
const SMALL: usize = 1400;
/// The longest side that a picture may have, and how many pixels.
const SIDE: f64 = 16384.0;
const AREA: f64 = 220e6;
/// A small panorama of one value.
struct Map {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
impl Map {
    /// In shares of the picture.
    fn at(&self, x: f64, y: f64) -> f32 {
        let (x, y) = ((x * self.w as f64 - 0.5).clamp(0.0, self.w as f64 - 1.0), (y * self.h as f64 - 0.5).clamp(0.0, self.h as f64 - 1.0));
        let (i, j) = (x as usize, y as usize);
        let (u, v) = ((x - i as f64) as f32, (y - j as f64) as f32);
        let q = |i: usize, j: usize| self.v[j.min(self.h - 1) * self.w + i.min(self.w - 1)];
        (q(i, j) * (1.0 - u) + q(i + 1, j) * u) * (1.0 - v) + (q(i, j + 1) * (1.0 - u) + q(i + 1, j + 1) * u) * v
    }
}
/// Means of squares of side 2 r + 1, several times: nearly a bell.
pub(super) fn soft(v: &mut [f32], w: usize, r: usize, times: usize) {
    let h = v.len() / w;
    let line = |s: &[f32]| -> Vec<f32> {
        let mut sum = vec![0f64; s.len() + 1];
        (0..s.len()).for_each(|i| sum[i + 1] = sum[i] + s[i] as f64);
        // (beyond the border there is nothing: the mean of what is there)
        (0..s.len()).map(|i| { let (a, b) = (i.saturating_sub(r), (i + r + 1).min(s.len())); ((sum[b] - sum[a]) / (b - a) as f64) as f32 }).collect()
    };
    for _ in 0..times {
        v.par_chunks_mut(w).for_each(|row| { let o = line(row); row.copy_from_slice(&o) });
        let cols: Vec<Vec<f32>> = (0..w).into_par_iter().map(|x| line(&(0..h).map(|y| v[y * w + x]).collect::<Vec<_>>())).collect();
        v.par_chunks_mut(w).enumerate().for_each(|(y, row)| row.iter_mut().enumerate().for_each(|(x, o)| *o = cols[x][y]))
    }
}
pub struct Pano {
    pub w: usize,
    pub h: usize,
    pub projection: Projection,
    pub cameras: Cameras,
    /// Times smaller than the photographs are in its middle; 1 = as they are.
    pub reduced: f64,
    /// How bright the lens is at the sides of a photograph, where its middle is 1.
    pub sides: f64,
    /// Degrees that are seen.
    pub wide: f64,
    pub high: f64,
    /// Place of its left top corner and size, in the plane of the projection.
    frame: [f64; 4],
    /// Where its long borders are, if they are stretched, along it: in shares of its shorter side. Whether they are top and bottom.
    stretch: Option<([Vec<f64>; 2], bool)>,
    /// How much of each photograph is seen, and how much brighter it is made, of each part.
    share: Vec<Option<Map>>,
    even: Vec<Option<Map>>,
    acc: Vec<[f32; 4]>,
}
/// A small photograph, at a place in widths of it from its middle.
fn pick(s: &Small, p: P2) -> Option<[f32; 3]> {
    let l = &s.l;
    let (x, y) = (p[0] * s.w + s.w * 0.5 - 0.5, p[1] * s.w + s.h * 0.5 - 0.5);
    if !(x > -0.5 && y > -0.5 && x < l.w as f64 - 0.5 && y < l.h as f64 - 0.5) {
        return None;
    }
    let (i, j) = (x.max(0.0) as usize, y.max(0.0) as usize);
    let (u, v) = ((x - i as f64).max(0.0) as f32, (y - j as f64).max(0.0) as f32);
    let q = |i: usize, j: usize| l.at(i.min(l.w - 1), j.min(l.h - 1));
    let (a, b, c, d) = (q(i, j), q(i + 1, j), q(i, j + 1), q(i + 1, j + 1));
    Some(std::array::from_fn(|k| (a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v))
}
impl Cameras {
    /// Where a direction of the world is on a photograph, in widths from its middle.
    fn on(&self, i: usize, d: V3) -> Option<P2> {
        let p = on(turned_back(self.turns[i].as_ref()?).apply(d), self.lens())?;
        let d = self.near[i].at(p);
        Some([p[0] + d[0], p[1] + d[1]])
    }
    fn lens(&self) -> Lens {
        Lens { f: self.focal, k: self.bend * 4.0 }
    }
}
/// How high a photograph is, in widths.
fn shape(s: &Small) -> f64 {
    s.h / s.w
}
impl Pano {
    /// `gains`: what makes them equally bright.
    pub fn new(small: &[Small], gains: &[f32], cameras: Cameras, projection: Option<Projection>, edges: Edges) -> Result<Pano, String> {
        let turns = || cameras.turns.iter().enumerate().filter_map(|(i, t)| Some((i, t.as_ref()?)));
        // what is seen at all
        let border = |i: usize| {
            let k = shape(&small[i]) * 0.5;
            (0..=48).flat_map(move |n| { let t = n as f64 / 48.0 - 0.5; [[t, -k], [t, k], [-0.5, 2.0 * k * t], [0.5, 2.0 * k * t], [t * 0.5, t * k]] })
        };
        let spread = |p: Projection| {
            let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for (i, t) in turns() {
                for q in border(i) {
                    if let Some([x, y]) = p.at(t.apply(ray(q, cameras.lens()))) {
                        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
                    }
                }
            }
            b
        };
        let s = spread(Projection::Spherical);
        let (wide, high) = ((s[2] - s[0]).to_degrees(), (s[3] - s[1]).to_degrees());
        let projection = projection.unwrap_or(if wide < 75.0 && high < 75.0 { Projection::Perspective } else if high < 80.0 { Projection::Cylindrical } else { Projection::Spherical });
        if projection == Projection::Perspective && (wide > 150.0 || high > 150.0) {
            return Err(format!("{wide:.0} x {high:.0} degrees are too wide for perspective: cylindrical or spherical"));
        }
        let mut frame = spread(projection);
        let mut me = Pano { w: 0, h: 0, projection, cameras, reduced: 1.0, sides: 1.0, wide, high, frame, stretch: None, share: vec![], even: vec![], acc: vec![] };
        // small at first: where there is something, and who shows it
        let size = |f: &[f64; 4], most: f64| { let (w, h) = (f[2] - f[0], f[3] - f[1]); let k = most / w.max(h); (((w * k).round() as usize).max(8), ((h * k).round() as usize).max(8)) };
        let there = |me: &Pano, w: usize, h: usize| -> Vec<bool> { (0..w * h).into_par_iter().map(|i| { let d = me.direction((i % w) as f64 / w as f64 + 0.5 / w as f64, (i / w) as f64 / h as f64 + 0.5 / h as f64); (0..small.len()).any(|n| me.cameras.on(n, d).is_some_and(|p| p[0].abs() < 0.499 && p[1].abs() < 0.499 * shape(&small[n]))) }).collect() };
        let (w, h) = size(&frame, SMALL as f64);
        let full = there(&me, w, h);
        match edges {
            Edges::Leave => {}
            Edges::Crop => {
                let [x0, y0, x1, y1] = largest(&full, w, h).ok_or("nothing of them is a full frame")?;
                let at = |f: [f64; 4], x: f64, y: f64| [f[0] + (f[2] - f[0]) * x, f[1] + (f[3] - f[1]) * y];
                // (a square of the small picture may be half full)
                let (a, b) = (at(frame, (x0 as f64 + 0.6) / w as f64, (y0 as f64 + 0.6) / h as f64), at(frame, (x1 as f64 - 0.6) / w as f64, (y1 as f64 - 0.6) / h as f64));
                frame = [a[0], a[1], b[0], b[1]];
                if frame[2] <= frame[0] || frame[3] <= frame[1] {
                    return Err("nothing of them is a full frame".into());
                }
            }
            Edges::Fill => {
                let lies = w >= h;
                let turned: Vec<bool>;
                let (f, n, m) = if lies { (&full, w, h) } else { turned = (0..w * h).map(|i| full[(i % h) * w + i / h]).collect(); (&turned, h, w) };
                let (part, borders) = stretched(f, n, m).ok_or("nothing of them is a full frame")?;
                let part = if lies { part } else { [part[1], part[0], part[3], part[2]] };
                let of = |a: usize, t: f64| frame[a] + (frame[a + 2] - frame[a]) * t;
                frame = [of(0, part[0]), of(1, part[1]), of(0, part[2]), of(1, part[3])];
                me.stretch = Some((borders, lies))
            }
        }
        me.frame = frame;
        // as many pixels as the photographs have in their middle, unless it would be more than a picture may have
        let k = me.cameras.focal * small[0].whole as f64;
        let (fw, fh) = ((frame[2] - frame[0]) * k, (frame[3] - frame[1]) * k);
        me.reduced = (fw / SIDE).max(fh / SIDE).max((fw * fh / AREA).sqrt()).max(1.0);
        (me.w, me.h) = (((fw / me.reduced) as usize).max(1), ((fh / me.reduced) as usize).max(1));
        me.borders(small, gains);
        me.acc = vec![[0.0; 4]; me.w * me.h];
        Ok(me)
    }
    /// The direction of the world that a place of the picture shows (in shares).
    pub fn direction(&self, x: f64, y: f64) -> V3 {
        let (x, y) = match &self.stretch {
            None => (x, y),
            Some(([first, last], lies)) => {
                let at = |v: &[f64], t: f64| { let p = (t * v.len() as f64 - 0.5).clamp(0.0, v.len() as f64 - 1.0); let i = (p as usize).min(v.len().saturating_sub(2)); v[i] + (v[(i + 1).min(v.len() - 1)] - v[i]) * (p - i as f64) };
                // (what is far from a border does not move)
                let pull = |t: f64, a: f64, b: f64| { let k = |t: f64| (1.0 - t / 0.6).max(0.0).powi(2); t + a * k(t) - b * k(1.0 - t) };
                if *lies { (x, pull(y, at(first, x), at(last, x))) } else { (pull(x, at(first, y), at(last, y)), y) }
            }
        };
        let f = &self.frame;
        self.projection.back([f[0] + (f[2] - f[0]) * x, f[1] + (f[3] - f[1]) * y])
    }
    /// Who shows what, and how bright.
    fn borders(&mut self, small: &[Small], gains: &[f32]) {
        let k = SMALL as f64 / self.w.max(self.h) as f64;
        let (w, h) = (((self.w as f64 * k) as usize).max(8), ((self.h as f64 * k) as usize).max(8));
        let dirs: Vec<V3> = (0..w * h).into_par_iter().map(|i| self.direction(((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / h as f64)).collect();
        // each as it lies there, and how far from its own border
        type Laid = (Vec<[f32; 3]>, Vec<f32>);
        let mut laid: Vec<Option<Laid>> = (0..small.len())
            .into_par_iter()
            .map(|n| {
                self.cameras.turns[n].as_ref()?;
                let l = &small[n];
                let half = shape(l) * 0.5;
                let all: Vec<([f32; 3], f32)> = dirs.iter().map(|d| match self.cameras.on(n, *d).and_then(|p| Some((p, pick(l, p)?))) {
                    Some((p, c)) => (c.map(|v| v * gains[n]), ((0.5 - p[0].abs()).min(half - p[1].abs()) as f32).max(1e-4)),
                    None => ([0.0; 3], 0.0),
                }).collect();
                Some(all.into_iter().unzip())
            })
            .collect();
        let shade = self.shades(small, gains, &dirs, &mut laid);
        // from the middle outwards, each takes what nobody has, and shares what others have along a border where both show the same
        let mut order: Vec<usize> = (0..small.len()).filter(|n| laid[*n].is_some()).collect();
        let ahead = |n: usize| self.cameras.turns[n].map_or(0.0, |t| t.0[8]);
        order.sort_by(|a, b| ahead(*b).total_cmp(&ahead(*a)).then(a.cmp(b)));
        let mut owner = vec![u16::MAX; w * h];
        let mut shown = vec![[0f32; 3]; w * h];
        for n in &order {
            let Some((c, far)) = &laid[*n] else { continue };
            let mine = meet(&owner, &shown, c, far, w, h, *n as u16);
            for i in 0..w * h {
                if mine[i] {
                    owner[i] = *n as u16;
                    shown[i] = c[i]
                }
            }
        }
        // light that is uneven (the corners of a lens, an exposure that was rounded) is made even where they overlap, slowly; where they show something else,
        // nothing can be said
        let r = (w.max(h) / 40).max(2);
        let y = |c: &[f32; 3]| 0.25 * c[0] + 0.6 * c[1] + 0.15 * c[2];
        // (a photograph that is full says nothing either)
        let top: Vec<f32> = small.iter().zip(gains).map(|(s, g)| s.l.full * g * 0.7).collect();
        let mean: Vec<Option<f32>> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let here = || laid.iter().zip(&top).filter_map(|(l, t)| Some((l.as_ref()?, *t))).filter(|(l, _)| l.1[i] > 0.0).map(|(l, t)| (l.0[i], l.1[i] * l.1[i], t));
                let (mut s, mut n, mut lo, mut hi) = (0f32, 0.0, f32::MAX, 0f32);
                for (c, k, top) in here() {
                    if c[0].max(c[1]).max(c[2]) > top {
                        return None;
                    }
                    let y = y(&c);
                    (s, n, lo, hi) = (s + y * k, n + k, lo.min(y), hi.max(y))
                }
                (n > 0.0 && hi + 0.01 < 1.3 * (lo + 0.01)).then(|| s / n)
            })
            .collect();
        self.even = laid
            .par_iter()
            .map(|l| {
                let (c, far) = l.as_ref()?;
                let known = |i: usize| mean[i].filter(|_| far[i] > 0.0);
                let mut a: Vec<f32> = (0..w * h).map(|i| known(i).map_or(0.0, |m| m + 1e-3)).collect();
                let mut b: Vec<f32> = (0..w * h).map(|i| known(i).map_or(0.0, |_| y(&c[i]) + 1e-3)).collect();
                soft(&mut a, w, r, 3);
                soft(&mut b, w, r, 3);
                a.iter_mut().zip(&b).for_each(|(a, b)| *a = if *b > 1e-5 { (*a / b).clamp(0.7, 1.4) } else { 1.0 });
                Some(Map { w, h, v: a })
            })
            .collect();
        // and where two meet, each size of shade goes over within its own width (Burt, Adelson: A multiresolution spline, 1983): clouds that went on have no edge
        let mut left: Vec<Option<Vec<f32>>> = laid.par_iter().zip(&self.even).map(|(l, e)| { let (l, e) = (l.as_ref()?, e.as_ref()?); Some((0..w * h).map(|i| if l.1[i] > 0.0 { y(&l.0[i]).min(8.0) * e.v[i] + 1e-3 } else { 0.0 }).collect()) }).collect();
        for r in [(w.max(h) / 24).max(4), (w.max(h) / 70).max(2), 4, 1] {
            let parts: Vec<Option<(Vec<f32>, Vec<f32>)>> = (0..small.len())
                .into_par_iter()
                .map(|n| {
                    let (v, (_, far)) = (left[n].as_ref()?, laid[n].as_ref()?);
                    let mut mean = v.clone();
                    let mut there: Vec<f32> = far.iter().map(|f| (*f > 0.0) as u8 as f32).collect();
                    let mut mine: Vec<f32> = owner.iter().map(|o| (*o == n as u16) as u8 as f32).collect();
                    soft(&mut mean, w, r, 2);
                    soft(&mut there, w, r, 2);
                    soft(&mut mine, w, r, 2);
                    (0..w * h).for_each(|i| { mean[i] = if far[i] > 0.0 { mean[i] / there[i].max(1e-4) } else { 0.0 }; if far[i] <= 0.0 { mine[i] = 0.0 } });
                    Some((mean, mine))
                })
                .collect();
            let all: Vec<f32> = (0..w * h).into_par_iter().map(|i| { let (mut s, mut n) = (0.0, 0.0); for (m, k) in parts.iter().flatten() { s += m[i] * k[i]; n += k[i] } if n > 1e-4 { s / n } else { 0.0 } }).collect();
            for ((v, p), e) in left.iter_mut().zip(&parts).zip(&mut self.even) {
                let (Some(v), Some((mean, _)), Some(e)) = (v, p, e) else { continue };
                for i in 0..w * h {
                    if mean[i] > 0.0 && all[i] > 0.0 {
                        let g = (all[i] / mean[i]).clamp(0.5, 2.0);
                        v[i] *= g;
                        e.v[i] *= g
                    }
                }
            }
        }
        // (so far they were looked at as if their corners were as bright as their middle)
        self.even.iter_mut().zip(&shade).for_each(|(e, s)| if let Some(e) = e { e.v.iter_mut().zip(s).for_each(|(e, s)| *e *= s) });
        self.share = (0..small.len())
            .into_par_iter()
            .map(|n| {
                laid[n].as_ref()?;
                let mut v: Vec<f32> = owner.iter().map(|o| (*o == n as u16) as u8 as f32).collect();
                soft(&mut v, w, 1, 1);
                Some(Map { w, h, v })
            })
            .collect();
    }
    /// The corners of a lens are darker, and exposures are rounded: what it is, is seen where photographs overlap (Goldman: Vignette and exposure calibration and
    /// compensation, 2010; here a sum of logarithms). `laid` becomes as it would be without; returned is what makes each pixel so.
    fn shades(&mut self, small: &[Small], gains: &[f32], dirs: &[V3], laid: &mut [Option<(Vec<[f32; 3]>, Vec<f32>)>]) -> Vec<Vec<f32>> {
        let n = small.len();
        let y = |c: &[f32; 3]| 0.25 * c[0] + 0.6 * c[1] + 0.15 * c[2];
        let far = |i: usize, d: V3| self.cameras.on(i, d).map_or(0.3, |p| (p[0] * p[0] + p[1] * p[1]).min(0.4));
        // where two or more show the same: (one, the other, ratio, how far each from its middle)
        let some: Vec<(usize, usize, f64, f64, f64)> = (0..dirs.len())
            .into_par_iter()
            .step_by(3)
            .flat_map_iter(|i| {
                let here: Vec<(usize, f64)> = laid.iter().enumerate().filter_map(|(k, l)| { let l = l.as_ref()?; let c = l.0[i]; (l.1[i] > 0.0 && c[0].max(c[1]).max(c[2]) < small[k].l.full * gains[k] * 0.7 && y(&c) > 0.01).then(|| (k, (y(&c) as f64).ln())) }).collect();
                here.windows(2).map(|w| (w[0].0, w[1].0, w[0].1 - w[1].1, far(w[0].0, dirs[i]), far(w[1].0, dirs[i]))).filter(|s| s.2.abs() < 0.5).collect::<Vec<_>>()
            })
            .collect();
        // exposure of each, then two of the lens
        let size = n + 2;
        let mut x = vec![0f64; size];
        let row = |s: &(usize, usize, f64, f64, f64)| [(s.0, 1.0), (s.1, -1.0), (n, s.3 - s.4), (n + 1, s.3 * s.3 - s.4 * s.4)];
        for most in [0.5, 0.2, 0.1, 0.06] {
            let (mut a, mut b) = (vec![0f64; size * size], vec![0f64; size]);
            for s in &some {
                let r = row(s);
                let off = s.2 - r.iter().map(|(i, k)| k * x[*i]).sum::<f64>();
                if off.abs() > most {
                    continue;
                }
                for (i, k) in &r {
                    b[*i] += k * s.2;
                    r.iter().for_each(|(j, l)| a[i * size + j] += k * l)
                }
            }
            // (what nothing speaks for is nothing)
            (0..size).for_each(|i| a[i * size + i] += if i < n { 20.0 } else { 2.0 });
            x = solve(a, b, size).unwrap_or(x)
        }
        let (p, q) = (x[n].clamp(-3.0, 1.0), x[n + 1].clamp(-8.0, 8.0));
        self.sides = (p * 0.25 + q * 0.0625).exp();
        (0..n)
            .map(|k| {
                let v: Vec<f32> = dirs.par_iter().map(|d| { let r = far(k, *d); (-(x[k] + p * r + q * r * r)).exp().clamp(0.4, 3.0) as f32 }).collect();
                if let Some((c, _)) = &mut laid[k] {
                    c.iter_mut().zip(&v).for_each(|(c, v)| *c = c.map(|x| x * v))
                }
                v
            })
            .collect()
    }
    /// A whole photograph takes its place. `gain`: what makes it as bright as the others.
    pub fn add(&mut self, n: usize, l: &Light, gain: f32) {
        let (Some(share), Some(even)) = (&self.share[n], &self.even[n]) else { return };
        let (w, h) = (self.w, self.h);
        let mut acc = std::mem::take(&mut self.acc);
        let me = &*self;
        let k = l.w as f64;
        let half = [0.5, 0.5 * l.h as f64 / l.w as f64];
        acc.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let fy = (y as f64 + 0.5) / h as f64;
            const N: usize = 8;
            // every eighth place is calculated, what is between lies between
            let mut line: Vec<Option<P2>> = vec![None; w.div_ceil(N) + 1];
            let mut known = vec![false; line.len()];
            for (x, o) in row.iter_mut().enumerate() {
                let fx = (x as f64 + 0.5) / w as f64;
                let s = share.at(fx, fy);
                if s <= 0.0 {
                    continue;
                }
                for i in [x / N, x / N + 1] {
                    if !known[i] {
                        known[i] = true;
                        line[i] = me.cameras.on(n, me.direction(((i * N) as f64 + 0.5) / w as f64, fy))
                    }
                }
                let (Some(a), Some(b)) = (line[x / N], line[x / N + 1]) else { continue };
                let u = (x % N) as f64 / N as f64;
                let p = [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                if p[0].abs() > half[0] + 1e-3 || p[1].abs() > half[1] + 1e-3 {
                    continue;
                }
                let Some(c) = place::near(l, (p[0] * k + l.w as f64 * 0.5) as f32, (p[1] * k + l.h as f64 * 0.5) as f32) else { continue };
                let gain = gain * even.at(fx, fy) * s;
                (0..3).for_each(|k| o[k] += c[k] * gain);
                o[3] += s
            }
        });
        self.acc = acc
    }
    pub fn light(&self, like: &Light) -> Light {
        let px = self.acc.par_iter().map(|a| { let k = if a[3] > 0.02 { 1.0 / a[3] } else { 0.0 }; [0, 1, 2].map(|c| f16::from_f32(a[c] * k)) }).collect();
        Light { w: self.w, h: self.h, px, full: like.full, kelvin: like.kelvin, tint: like.tint }
    }
}
/// What of a new photograph is seen. Where others are, both grow from where only one of them is, over what differs first: so the border between them comes to lie
/// where they agree.
fn meet(owner: &[u16], shown: &[[f32; 3]], c: &[[f32; 3]], far: &[f32], w: usize, h: usize, _me: u16) -> Vec<bool> {
    const NONE: u8 = 0;
    const OLD: u8 = 1;
    const NEW: u8 = 2;
    let mut of = vec![NONE; w * h];
    let mut differs = vec![0f32; w * h];
    for i in 0..w * h {
        match (owner[i] != u16::MAX, far[i] > 0.0) {
            (true, false) => of[i] = OLD,
            (false, true) => of[i] = NEW,
            (true, true) => {
                let d = (0..3).map(|k| ((shown[i][k] + 0.01) / (c[i][k] + 0.01)).log2().abs()).fold(0.0, f32::max);
                differs[i] = d
            }
            _ => {}
        }
    }
    soft(&mut differs, w, 2, 1);
    let levels = 12;
    let level = |i: usize| ((differs[i] * 6.0) as usize).min(levels - 1);
    let mut queue: Vec<std::collections::VecDeque<u32>> = vec![Default::default(); levels];
    let around = |i: usize| { let (x, y) = (i % w, i / w); [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)] };
    let both = |i: usize| owner[i] != u16::MAX && far[i] > 0.0;
    for i in 0..w * h {
        if of[i] != NONE && around(i).iter().flatten().any(|j| both(*j)) {
            queue[level(i)].push_back(i as u32)
        }
    }
    // (what is flooded later than its turn goes on at once)
    while let Some(l) = (0..levels).rev().find(|l| !queue[*l].is_empty()) {
        let Some(i) = queue[l].pop_front() else { break };
        let i = i as usize;
        for j in around(i).into_iter().flatten() {
            if of[j] == NONE && both(j) {
                of[j] = of[i];
                queue[level(j)].push_back(j as u32)
            }
        }
    }
    of.iter().zip(far).map(|(o, f)| *o == NEW && *f > 0.0).collect()
}
/// The largest frame in which everything is full: left, top, right, bottom.
fn largest(full: &[bool], w: usize, h: usize) -> Option<[usize; 4]> {
    let mut high = vec![0usize; w + 1];
    let mut best: Option<(usize, [usize; 4])> = None;
    for y in 0..h {
        (0..w).for_each(|x| high[x] = if full[y * w + x] { high[x] + 1 } else { 0 });
        let mut stack: Vec<usize> = vec![];
        for x in 0..=w {
            while let Some(t) = stack.last().copied().filter(|t| high[*t] > high[x]) {
                stack.pop();
                let left = stack.last().map_or(0, |l| l + 1);
                let area = high[t] * (x - left);
                if best.is_none_or(|b| area > b.0) {
                    best = Some((area, [left, y + 1 - high[t], x, y + 1]))
                }
            }
            stack.push(x)
        }
    }
    best.map(|b| b.1)
}
/// A border may be stretched by so much of the shorter side: more would be seen.
const STRETCH: f64 = 0.16;
/// The part of a wide picture that is kept (left, top, right, bottom in shares), and by how much it falls short of that at top and bottom, along it.
fn stretched(full: &[bool], w: usize, h: usize) -> Option<([f64; 4], [Vec<f64>; 2])> {
    // its ends are cut where they are no longer about as high as the rest
    let high: Vec<usize> = (0..w).map(|x| (0..h).filter(|y| full[y * w + x]).count()).collect();
    let mut sorted = high.clone();
    sorted.sort_unstable();
    let least = sorted[w / 2] * 9 / 10;
    let (x0, x1) = (high.iter().position(|n| *n >= least && *n > 0)?, high.iter().rposition(|n| *n >= least)? + 1);
    let raw: Vec<[usize; 2]> = (x0..x1).map(|x| { let full = |y: &usize| full[y * w + x]; [(0..h).find(full).unwrap_or(h), (0..h).rev().find(full).map_or(0, |y| y + 1)] }).collect();
    let n = raw.len();
    // the worst of those about it, smoothly, so that nothing shows
    let r = n / 16 + 1;
    let calm = |v: Vec<f64>| -> Vec<f64> {
        let about = |v: &[f64], i: usize| v[i.saturating_sub(r)..(i + r + 1).min(n)].to_vec();
        let worst: Vec<f64> = (0..n).map(|i| about(&v, i).into_iter().fold(0.0, f64::max)).collect();
        (0..n).map(|i| { let s = about(&worst, i); s.iter().sum::<f64>() / s.len() as f64 }).collect()
    };
    let (top, low) = (calm(raw.iter().map(|r| r[0] as f64 + 1.0).collect()), calm(raw.iter().map(|r| (h - r[1]) as f64 + 1.0).collect()));
    let most = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
    let (y0, y1) = ((most(&top) - STRETCH * h as f64).max(0.0), h as f64 - (most(&low) - STRETCH * h as f64).max(0.0));
    let size = y1 - y0;
    let share = |v: Vec<f64>, cut: f64| v.into_iter().map(|t| ((t - cut) / size).max(0.0)).collect();
    (size > 1.0).then(|| ([x0 as f64 / w as f64, y0 / h as f64, x1 as f64 / w as f64, y1 / h as f64], [share(top, y0), share(low, h as f64 - y1)]))
}
