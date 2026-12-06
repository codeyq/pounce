//! The sky of a photograph. What the colours say (`surely`) is held against what is said of parts of the photo as a whole: snow, a lake, a white wall and the wall of a
//! studio look like sky by themselves and not with what is around them. Then, at the size of the mask, how much of the sky shows at every place: between leaves, beside
//! hair, through a fence.
use super::look::{Small, small};
use super::surely;
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;

/// What is said of a photo: that there is sky, and of parts of it that overlap also that there is water or snow. 0 to 1, row by row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Says {
    pub all: f32,
    pub wet: f32,
    pub outside: f32,
    pub w: usize,
    pub h: usize,
    pub sky: Vec<f32>,
    pub water: Vec<f32>,
}
/// What is said of a part of a photo (left, top, right, bottom in shares of it): how surely there is sky, water or snow, something built or people, and that it is outside.
pub type Ask<'a> = &'a (dyn Fn([f32; 4]) -> [f32; 4] + 'a);
/// What is said of a photo (of a part of it: a third of that), times how sure the colours are where they are surest: less of it, and there is no sky in it.
const LEAST: f32 = 0.2;
impl Says {
    pub fn of((w, h): (u32, u32), ask: Ask) -> Says {
        // parts of three tenths of its length, each a third of itself beside the next
        let (w, h) = (w as f32, h as f32);
        let side = (w.max(h) * 0.3).min(w).min(h);
        let (nx, ny) = ((w / side * 3.0).round() as usize, (h / side * 3.0).round() as usize);
        let [all, wet, _, outside] = ask([0.0, 0.0, 1.0, 1.0]);
        let mut s = Says { all, wet, outside, w: nx, h: ny, ..Default::default() };
        // (not even a trace of it: nothing more is asked)
        if s.all < 0.004 {
            return s;
        }
        for i in 0..nx * ny {
            let x = ((i % nx) as f32 + 0.5) / nx as f32 * w - side * 0.5;
            let y = ((i / nx) as f32 + 0.5) / ny as f32 * h - side * 0.5;
            let (x, y) = (x.clamp(0.0, w - side), y.clamp(0.0, h - side));
            let v = ask([x / w, y / h, (x + side) / w, (y + side) / h]);
            s.sky.push(v[0]);
            s.water.push(v[1])
        }
        s
    }
    fn at(&self, v: &[f32], uv: [f32; 2]) -> f32 {
        let (x, y) = ((uv[0] * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (uv[1] * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let g = |a: usize, b: usize| v[b.min(self.h - 1) * self.w + a.min(self.w - 1)];
        (g(i, j) * (1.0 - fx) + g(i + 1, j) * fx) * (1.0 - fy) + (g(i, j + 1) * (1.0 - fx) + g(i + 1, j + 1) * fx) * fy
    }
}
fn logit(v: f32) -> f32 {
    let v = v.clamp(0.004, 0.996);
    (v / (1.0 - v)).ln()
}
fn odds(e: f32) -> f32 {
    1.0 / (1.0 + (-e).exp())
}
/// So surely a photo is taken outside.
const OUTSIDE: f32 = 0.35;
/// Something that is as light as a white sky and surely one by its colours reaches from the upper edge over a part of the photo: how light it is.
fn white(s: &Small, own: &[f32]) -> Option<f32> {
    let (w, h) = (s.w, s.h);
    let is = |i: usize| own[i] > 0.8 && s.c[i].iter().all(|v| *v > 0.8);
    let mut of = vec![false; w * h];
    let mut todo: Vec<usize> = (0..w).filter(|i| is(*i)).collect();
    todo.iter().for_each(|i| of[*i] = true);
    let (mut n, mut light) = (0, 0.0);
    while let Some(i) = todo.pop() {
        n += 1;
        light += luma(s.c[i]);
        beside(i, w, h, |j| if !of[j] && is(j) { of[j] = true; todo.push(j) })
    }
    (n * 25 > w * h).then(|| light / n as f32)
}
fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
/// How surely every place of the small picture is sky, and how much of what is around it is said to have sky.
pub fn coarse(s: &Small, ask: Ask) -> (Vec<f32>, Vec<f32>) {
    let (w, h) = (s.w, s.h);
    let mut says = Says::of((w as u32, h as u32), ask);
    let none = || (vec![0.0; w * h], vec![0.0; w * h]);
    if says.sky.is_empty() && says.outside < OUTSIDE {
        return none();
    }
    let own = surely(s);
    // a white sky is hardly said to be one: outside, what is white up to the upper edge is it, and the colours say the rest
    let said = says.sky.iter().fold(says.all, |a, b| a.max(*b * 0.3));
    let pale = if said < LEAST && says.outside >= OUTSIDE { white(s, &own) } else { None };
    if pale.is_some() {
        says = Says { all: 1.0, w: 1, h: 1, sky: vec![1.0], water: vec![0.0], ..says }
    }
    let says = &says;
    if says.sky.is_empty() {
        return none();
    }
    let top = says.sky.iter().fold(says.all, |a, b| a.max(*b)).max(1e-3);
    let place = |i: usize| [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32];
    // a blue wall is said to be none; a plain grey picture is hardly anything: where little is said, the colours have to be sure
    let surest = own.iter().fold(0f32, |a, b| a.max(*b));
    let most = says.sky.iter().fold(0f32, |a, b| a.max(*b));
    if says.all.max(most * 0.3) * surest < LEAST {
        return none();
    }
    // below something that is none: where a lake or a field of snow lies
    let mut under = vec![false; w * h];
    for x in 0..w {
        let (mut sky, mut other) = (false, 0);
        for y in 0..h {
            let i = y * w + x;
            if own[i] > 0.5 { if other < 3 { other = 0 } sky = true } else { other += 1 }
            under[i] = sky && other >= 3
        }
    }
    // where nothing is sure: what is brighter than most around it is sky sooner than what is darker
    let lum: Vec<f32> = s.c.iter().map(|c| luma(*c)).collect();
    let r = w.max(h) / 9;
    let mean = even(&lum.iter().map(|v| [*v, v * v]).collect::<Vec<_>>(), w, h, r);
    let e0: Vec<f32> = (0..w * h)
        .map(|i| {
            let wide = (mean[i][1] - mean[i][0] * mean[i][0]).max(0.0).sqrt() + 0.03;
            let unsure = 1.0 - (2.0 * own[i] - 1.0).powi(2);
            // (and what is yellow, green or brown is leaves and trunks in the sun: an evening sky is sure by itself)
            let c = s.c[i];
            let top = c[0].max(c[1]).max(0.05);
            let light = (((lum[i] - mean[i][0]) / wide).clamp(-1.5, 1.5) * 1.8 - 5.0 * ((top - c[2]) / top - 0.06).clamp(0.0, 0.2) / 0.2) * unsure;
            let uv = place(i);
            let part = says.at(&says.sky, uv) / top;
            // (nothing is as light as a white sky: a pale house before it is darker)
            let dark = pale.map_or(0.0, |l| 12.0 * ramp(0.05, 0.13, l - lum[i]));
            let wet = if under[i] { 5.0 * ((says.at(&says.water, uv) - 0.3) / 0.3).clamp(0.0, 1.0) } else { 0.0 };
            logit(own[i]) * 0.8 + ((part + 0.003) / 0.09).ln().clamp(-3.5, 1.0) - wet - dark + light
        })
        .collect();
    // what the open sky goes over into without a step: the light above a horizon, haze
    let slope: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let g = |j: usize| (0..3).map(|k| (s.c[i][k] - s.c[j][k]).abs()).fold(0.0, f32::max);
            let m = g(y * w + (x + 1).min(w - 1)).max(g((y + 1).min(h - 1) * w + x)).max(g(y * w + x.saturating_sub(1))).max(g(y.saturating_sub(1) * w + x));
            0.0004 + (m - 0.012).max(0.0)
        })
        .collect();
    let mut way = vec![1e6f32; w * h];
    let mut todo: Vec<usize> = (0..w * h).filter(|i| e0[*i] > 1.5 && (*i < w || e0.iter().take(w).all(|e| *e <= 1.5))).collect();
    todo.iter().for_each(|i| way[*i] = 0.0);
    while let Some(i) = todo.pop() {
        beside(i, w, h, |n| if e0[n] > 1.5 && way[n] > 0.0 { way[n] = 0.0; todo.push(n) })
    }
    for _ in 0..3 {
        near(&mut way, w, h, |i| slope[i])
    }
    let part: Vec<f32> = (0..w * h).map(|i| says.at(&says.sky, place(i)) / top).collect();
    let e1: Vec<f32> = (0..w * h).map(|i| if pale.is_some() { e0[i] } else { e0[i] + (2.0 - e0[i]).max(0.0) * (-way[i] / 0.03).exp() * ramp(0.01, 0.04, part[i]) }).collect();
    let mut p = settled(s, &e1);
    let lake: Vec<bool> = (0..w * h).map(|i| under[i] && says.wet > 0.4 && says.at(&says.water, place(i)) > 0.3).collect();
    walls(s, [&own, &way], &mut p, &lake, ask);
    // small places by themselves, far from the open sky or where nothing is said of one: lamps, panes, a white bird
    let mut of = vec![false; w * h];
    let mut pieces: Vec<Vec<usize>> = vec![];
    for i in 0..w * h {
        if of[i] || p[i] <= 0.3 {
            continue;
        }
        let mut piece = vec![i];
        let mut at = 0;
        of[i] = true;
        while at < piece.len() {
            beside(piece[at], w, h, |n| if !of[n] && p[n] > 0.3 { of[n] = true; piece.push(n) });
            at += 1
        }
        pieces.push(piece)
    }
    let mut far = vec![1e6f32; w * h];
    pieces.iter().filter(|v| v.len() >= 150).flatten().for_each(|i| far[*i] = 0.0);
    near(&mut far, w, h, |_| 1.0);
    for v in pieces.iter().filter(|v| v.len() < 150) {
        let said = v.iter().map(|i| part[*i]).sum::<f32>() / v.len() as f32;
        let away = v.iter().map(|i| far[*i]).fold(f32::MAX, f32::min);
        let away = away > w.max(h) as f32 * 0.04;
        // (what the open sky goes over into is it, whatever is said)
        if v.iter().map(|i| way[*i].min(1.0)).sum::<f32>() < 0.03 * v.len() as f32 {
            continue;
        }
        if said < 0.12 || (v.len() < 30 && (said < 0.3 || away)) || (said < 0.5 && away) {
            v.iter().for_each(|i| p[*i] = 0.02)
        }
    }
    (p, part)
}
/// Places that are of one piece and have no way to the upper edge but through something narrow are looked at by themselves: white walls, windows, the roof of a car.
fn walls(s: &Small, [own, way]: [&[f32]; 2], p: &mut [f32], lake: &[bool], ask: Ask) {
    let (w, h) = (s.w, s.h);
    let usual = p.iter().zip(own).filter(|x| *x.0 > 0.5).fold((0.0, 1e-3), |a, x| (a.0 + x.1, a.1 + 1.0));
    let usual = usual.0 / usual.1;
    // (in the last turn what is of one colour is a piece)
    for (least, step) in [(1.0, 1.0), (4.0, 1.0), (0.0, 0.022f32)] {
        let far = depth(&p.iter().map(|v| *v > 0.5).collect::<Vec<_>>(), w, h);
        let mut of = vec![0u16; w * h];
        // left, top, right, bottom, size, of it a lake
        let mut pieces: Vec<[usize; 6]> = vec![];
        for i in 0..w * h {
            if far[i] <= least || of[i] > 0 || pieces.len() > 4000 {
                continue;
            }
            let k = pieces.len() as u16 + 1;
            let mut b = [w, h, 0, 0, 0, 0];
            let mut todo = vec![i];
            of[i] = k;
            while let Some(j) = todo.pop() {
                let (x, y) = (j % w, j / w);
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y), b[4] + 1, b[5] + lake[j] as usize];
                beside(j, w, h, |n| if far[n] > least && of[n] == 0 && (0..3).all(|q| (s.c[n][q] - s.c[j][q]).abs() < step) { of[n] = k; todo.push(n) })
            }
            pieces.push(b)
        }
        let r = least as usize;
        let (mut sure, mut step_to) = (vec![0f32; pieces.len()], vec![0f32; pieces.len()]);
        of.iter().zip(way).filter(|x| *x.0 > 0).for_each(|(k, v)| step_to[*k as usize - 1] += v.min(1.0) / pieces[*k as usize - 1][4] as f32);
        of.iter().zip(own).filter(|x| *x.0 > 0).for_each(|(k, v)| sure[*k as usize - 1] += v / pieces[*k as usize - 1][4] as f32);
        let out: Vec<bool> = pieces
            .iter()
            .enumerate()
            .map(|(k, b)| {
                if b[4] < (if step < 1.0 { 100 } else { 20 }) || b[1] <= r {
                    return false;
                }
                // (what the open sky goes over into)
                if step_to[k] < 0.02 {
                    return false;
                }
                if b[5] * 2 > b[4] {
                    return true;
                }
                // hills in the haze: said to be none, and a step away from the sky
                if sure[k] < 0.5 * usual && step_to[k] > 0.05 {
                    return true;
                }
                let (mx, my) = (1.0 + least + (b[2] - b[0]) as f32 * 0.1, 1.0 + least + (b[3] - b[1]) as f32 * 0.1);
                let a = [(b[0] as f32 - mx) / w as f32, (b[1] as f32 - my) / h as f32, (b[2] as f32 + 1.0 + mx) / w as f32, (b[3] as f32 + 1.0 + my) / h as f32].map(|v| v.clamp(0.0, 1.0));
                let v = ask(a);
                // (of a piece of plain sky by itself little is said; of a wall that it is built)
                v[0] < 0.08 && (v[2] > 0.15 || sure[k] < 0.35)
            })
            .collect();
        if !out.contains(&true) {
            continue;
        }
        // (what is small goes with what is beside it)
        of.iter_mut().for_each(|k| if *k > 0 && step < 1.0 && pieces[*k as usize - 1][4] < 100 { *k = 0 });
        // everything belongs to the piece that is nearest on a way within the sky
        let mut todo: std::collections::VecDeque<usize> = (0..w * h).filter(|i| of[*i] > 0).collect();
        while let Some(j) = todo.pop_front() {
            let k = of[j];
            beside(j, w, h, |n| if of[n] == 0 && p[n] > 0.1 { of[n] = k; todo.push_back(n) })
        }
        p.iter_mut().zip(&of).filter(|x| *x.1 > 0 && out[*x.1 as usize - 1]).for_each(|x| *x.0 = x.0.min(0.02))
    }
}
fn beside(i: usize, w: usize, h: usize, mut f: impl FnMut(usize)) {
    let (x, y) = (i % w, i / w);
    if x > 0 { f(i - 1) }
    if x + 1 < w { f(i + 1) }
    if y > 0 { f(i - w) }
    if y + 1 < h { f(i + w) }
}
/// How far every place is from where `v` ends (beyond the edge of the picture it goes on).
fn depth(v: &[bool], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<f32> = v.iter().map(|v| if *v { 1e6 } else { 0.0 }).collect();
    near(&mut d, w, h, |_| 1.0);
    d
}
/// Every place gets the least of what is there and of what its neighbours have and a step to them costs.
fn near(d: &mut [f32], w: usize, h: usize, cost: impl Fn(usize) -> f32) {
    const S: f32 = std::f32::consts::SQRT_2;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let (c, mut v) = (cost(i), d[i]);
            if x > 0 { v = v.min(d[i - 1] + c) }
            if y > 0 {
                v = v.min(d[i - w] + c);
                if x > 0 { v = v.min(d[i - w - 1] + c * S) }
                if x + 1 < w { v = v.min(d[i - w + 1] + c * S) }
            }
            d[i] = v
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let (c, mut v) = (cost(i), d[i]);
            if x + 1 < w { v = v.min(d[i + 1] + c) }
            if y + 1 < h {
                v = v.min(d[i + w] + c);
                if x + 1 < w { v = v.min(d[i + w + 1] + c * S) }
                if x > 0 { v = v.min(d[i + w - 1] + c * S) }
            }
            d[i] = v
        }
    }
}
/// What is alike and near is the same.
fn settled(s: &Small, e0: &[f32]) -> Vec<f32> {
    let (w, h) = (s.w as i32, s.h as i32);
    const STEPS: [i32; 5] = [-6, -3, 0, 3, 6];
    let mut p: Vec<f32> = e0.iter().map(|e| odds(*e)).collect();
    for turn in 0..10 {
        // (first with what is far, then with what is near)
        let k = if turn < 6 { 1.0 } else { 1.0 / 3.0 };
        p = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let c = s.c[i as usize];
                let (mut t, mut n) = (0.0, 1e-4);
                for b in STEPS {
                    for a in STEPS {
                        let (u, v) = (x + (a as f32 * k) as i32, y + (b as f32 * k) as i32);
                        if (a, b) == (0, 0) || u < 0 || v < 0 || u >= w || v >= h {
                            continue;
                        }
                        let j = (v * w + u) as usize;
                        let d: f32 = (0..3).map(|k| (s.c[j][k] - c[k]).powi(2)).sum();
                        let g = (-d / (2.0 * 0.035 * 0.035)).exp() * if a.abs() + b.abs() > 6 { 0.6 } else { 1.0 };
                        t += g * (2.0 * p[j] - 1.0);
                        n += g
                    }
                }
                odds(e0[i as usize] + 3.0 * t / n * (n / 4.0).min(1.0))
            })
            .collect()
    }
    p
}

/// Mean over a square of (2 r + 1), of several things at once.
fn even<const N: usize>(v: &[[f32; N]], w: usize, h: usize, r: usize) -> Vec<[f32; N]> {
    let along = |v: &[[f32; N]], w: usize, h: usize| -> Vec<[f32; N]> {
        // (turned over, so that the second way is along rows as well)
        let mut rows = vec![[0f32; N]; w * h];
        rows.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(o, v)| {
            let mut s = [0f64; N];
            v[..r.min(w)].iter().for_each(|c| (0..N).for_each(|k| s[k] += c[k] as f64));
            for x in 0..w {
                if x + r < w { (0..N).for_each(|k| s[k] += v[x + r][k] as f64) }
                if x > r { (0..N).for_each(|k| s[k] -= v[x - r - 1][k] as f64) }
                let n = ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f64;
                o[x] = s.map(|s| (s / n) as f32)
            }
        });
        let mut o = vec![[0f32; N]; w * h];
        o.par_chunks_mut(h).enumerate().for_each(|(x, o)| (0..h).for_each(|y| o[y] = rows[y * w + x]));
        o
    };
    along(&along(v, w, h), h, w)
}
/// Light that a code value stands for.
fn light() -> [f32; 256] {
    std::array::from_fn(|i| { let v = i as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } })
}
fn ramp(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// How far from its edge the sky is looked for between leaves, as a share of the longer side: 200 pixels of a photo of 24 million.
const REACH: f32 = 200.0 / 6000.0;
/// The sky of a photograph: how much of it shows at every place. Empty: there is none.
pub fn mask(p: &Picture, ask: Ask) -> Mask {
    let none = Mask::empty(p.w, p.h);
    if p.w < 32 || p.h < 32 {
        return none;
    }
    let s = small(p);
    let (sure, part) = coarse(&s, ask);
    if sure.iter().filter(|v| **v > 0.5).count() * 400 < sure.len() {
        return none;
    }
    let mut m = fine(p, &s, &sure, &part, ask);
    super::hills::out(p, &mut m);
    m
}
fn fine(p: &Picture, s: &Small, sure: &[f32], part: &[f32], ask: Ask) -> Mask {
    let (w, h) = (p.w as usize, p.h as usize);
    let (sw, sh) = (s.w, s.h);
    let cell = w as f32 / sw as f32;
    let lin = light();
    // ---- the colour of the sky, from where it is open, spread to where it is not
    let open = depth(&sure.iter().map(|v| *v > 0.6).collect::<Vec<_>>(), sw, sh);
    let of = |c: [f32; 3]| c.map(|v| lin[(v * 255.0) as usize & 255]);
    let mut sky: Vec<[f32; 4]> = (0..sw * sh).map(|i| { let k = sure[i].powi(3) * if open[i] > 2.0 { 1.0 } else { 0.02 }; let c = of(s.c[i]); [c[0] * k, c[1] * k, c[2] * k, k] }).collect();
    let mut all = vec![[0f32; 4]; sw * sh];
    for r in [2, 5, 11, 24, 60, 224] {
        let m = even(&sky, sw, sh, r);
        // (what is near counts, until there is enough of it)
        all.iter_mut().zip(&m).for_each(|(a, m)| { let k = (0.02 - a[3]).max(0.0) / 0.02; (0..4).for_each(|q| a[q] += m[q] * k) })
    }
    sky.iter_mut().zip(&all).for_each(|(o, a)| *o = if a[3] > 1e-9 { [a[0] / a[3], a[1] / a[3], a[2] / a[3], 1.0] } else { [0.0; 4] });
    // beside a cloud there are two: the deepest blue of the open sky near by as well
    let mut blue: Vec<[f32; 3]> = (0..sw * sh).map(|i| if open[i] > 1.5 { of(s.c[i]) } else { [f32::MAX; 3] }).collect();
    for turn in 0..40 {
        let was = blue.clone();
        for i in 0..sw * sh {
            // (far away only where there is none nearer)
            if turn < 14 || was[i][0] == f32::MAX {
                beside(i, sw, sh, |j| if was[j][0] < blue[i][0] { blue[i] = was[j] })
            }
        }
    }
    blue.iter_mut().zip(&sky).for_each(|(b, s)| if b[0] == f32::MAX { *b = [s[0], s[1], s[2]] });
    let at = |v: &dyn Fn(usize) -> f32, x: usize, y: usize| -> f32 {
        let (u, q) = (((x as f32 + 0.5) / cell - 0.5).clamp(0.0, sw as f32 - 1.0), ((y as f32 + 0.5) * sh as f32 / h as f32 - 0.5).clamp(0.0, sh as f32 - 1.0));
        let (i, j) = (u as usize, q as usize);
        let (fx, fy) = (u - i as f32, q - j as f32);
        let (i1, j1) = ((i + 1).min(sw - 1), (j + 1).min(sh - 1));
        (v(j * sw + i) * (1.0 - fx) + v(j * sw + i1) * fx) * (1.0 - fy) + (v(j1 * sw + i) * (1.0 - fx) + v(j1 * sw + i1) * fx) * fy
    };
    let n = w * h;
    let each = |f: &(dyn Fn(usize, usize, usize) -> f32 + Sync)| -> Vec<f32> { (0..n).into_par_iter().map(|i| f(i, i % w, i / w)).collect() };
    let soft = each(&|_, x, y| at(&|i| sure[i], x, y));
    // (its edge is laid on that of the picture, also where both sides are nearly alike: He and others, "Guided image filtering", PAMI 2013)
    let soft = {
        let r = (cell * 1.6) as usize;
        let y = |i: usize| { let q = i * 4; (p.bgra[q] as f32 * 0.2 + p.bgra[q + 1] as f32 * 0.5 + p.bgra[q + 2] as f32 * 0.3) / 255.0 };
        let m = even(&(0..n).into_par_iter().map(|i| { let g = y(i); [g, soft[i], g * g, g * soft[i]] }).collect::<Vec<_>>(), w, h, r);
        let k = even(&m.par_iter().map(|m| { let a = (m[3] - m[0] * m[1]) / (m[2] - m[0] * m[0] + 2e-5); [a, m[1] - a * m[0]] }).collect::<Vec<_>>(), w, h, r);
        (0..n).into_par_iter().map(|i| ramp(0.12, 0.88, k[i][0] * y(i) + k[i][1])).collect::<Vec<f32>>()
    };
    let px = |i: usize| { let q = i * 4; [lin[p.bgra[q + 2] as usize], lin[p.bgra[q + 1] as usize], lin[p.bgra[q] as usize]] };
    let both: Vec<[f32; 6]> = sky.iter().zip(&blue).map(|(a, b)| [a[0], a[1], a[2], b[0], b[1], b[2]]).collect();
    let place = |x: usize, n: usize, m: usize| -> (usize, usize, f32) { let u = ((x as f32 + 0.5) * m as f32 / n as f32 - 0.5).clamp(0.0, m as f32 - 1.0); (u as usize, (u as usize + 1).min(m - 1), u.fract()) };
    let across: Vec<(usize, usize, f32)> = (0..w).map(|x| place(x, w, sw)).collect();
    let down: Vec<(usize, usize, f32)> = (0..h).map(|y| place(y, h, sh)).collect();
    let skies = |x: usize, y: usize| -> [[f32; 3]; 2] {
        let ((i, i1, fx), (j, j1, fy)) = (across[x], down[y]);
        let (a, b, c, d) = (&both[j * sw + i], &both[j * sw + i1], &both[j1 * sw + i], &both[j1 * sw + i1]);
        let m: [f32; 6] = std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy);
        [[m[0], m[1], m[2]], [m[3], m[4], m[5]]]
    };
    let of_light = |c: &[f32; 3], s: &[f32; 3]| (0..3).map(|k| (c[k] + 0.004) / (s[k] + 0.004)).fold(f32::MAX, f32::min);
    // ---- what stands before it here, and how much of the sky shows
    let mut show = soft.clone();
    let mut sure_of = vec![1f32; n];
    let mut light_of = vec![1f32; n];
    let r = ((w.max(h) as f32 / 3072.0) * 14.0).round().max(3.0) as usize;
    // (how much of the light of the sky there can be in it at most)
    let as_sky = |i: usize, c: [f32; 3]| skies(i % w, i / w).iter().map(|s| of_light(&c, s)).fold(0.0, f32::max);
    for turn in 0..3 {
        let v: Vec<[f32; 4]> = (0..n)
            .into_par_iter()
            .map(|i| {
                let c = px(i);
                // (a wire is a mixture in every place: what is darker says more)
                let a = as_sky(i, c);
                let k = ((1.0 - show[i]).powi(2) + 1e-4 * (1.0 - soft[i])) * (1.0 - a.min(0.9)).powi(2) * (1.0 - ramp(0.5, 0.85, a) * ramp(0.03, 0.2, soft[i])) * (1.0 - ramp(0.88, 0.96, a));
                [c[0] * k, c[1] * k, c[2] * k, k]
            })
            .collect();
        let m = even(&v, w, h, if turn == 0 { r * 2 } else { r });
        let out: Vec<(f32, f32, f32)> = (0..n)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let c = px(i);
                let one = |s: [f32; 3]| {
                    // (where nothing stands before it: a tenth of its light)
                    let g = 3e-3;
                    let f = [0, 1, 2].map(|k| (m[i][k] + 0.1 * s[k] * g) / (m[i][3] + g));
                    let d = [0, 1, 2].map(|k| s[k] - f[k]);
                    let dd: f32 = d.iter().map(|v| v * v).sum();
                    let a = (0..3).map(|k| (c[k] - f[k]) * d[k]).sum::<f32>() / dd.max(1e-9);
                    let bright = s.iter().sum::<f32>() / 3.0;
                    // (a sky nearly as bright as what is before it says little)
                    let k = ramp(0.3, 0.6, dd.sqrt() / (bright + 0.02));
                    // no more of the sky shows than there is of its light
                    let a = ((a.min(of_light(&c, &s) * 1.12) - 0.08) / 0.84).clamp(0.0, 1.0);
                    // a leaf in the sun has less blue than any mixture of both
                    let off = f[2] + a * d[2] - c[2];
                    (a * (1.0 - ramp(0.1, 0.25, off / dd.sqrt().max(1e-4))), k, s.iter().sum::<f32>())
                };
                let [a, b] = skies(x, y).map(one);
                if b.0 * b.1 > a.0 * a.1 { b } else { a }
            })
            .collect();
        for (i, (a, k, s)) in out.into_iter().enumerate() {
            (show[i], sure_of[i], light_of[i]) = (a, k, s)
        }
    }
    // ---- near the sky, on ways that are shorter where it shows
    let mut far: Vec<f32> = soft.iter().map(|v| if *v > 0.6 { 0.0 } else { 1e6 }).collect();
    for _ in 0..2 {
        near(&mut far, w, h, |i| if show[i] > 0.6 { 0.25 } else { 1.0 })
    }
    let most = REACH * w.max(h) as f32;
    // ---- what is as large as a wall and was not taken for sky as a whole: what is said of what is around it?
    let mut wall = {
        let v: Vec<[f32; 1]> = (0..n).into_par_iter().map(|i| [if soft[i] < 0.5 && far[i] < most && as_sky(i, px(i)) > 0.6 { 1.0 } else { 0.0 }]).collect();
        even(&v, w, h, r * 2 / 3).iter().map(|v| if v[0] > 0.93 { 0.0 } else { 1e6 }).collect::<Vec<f32>>()
    };
    let (side, step) = (w.max(h) as f32 * 0.13, (w.max(h) as f32 * 0.05) as usize);
    let mut said: std::collections::HashMap<(usize, usize), bool> = Default::default();
    for i in 0..n {
        if wall[i] == 0.0 {
            let k = (i % w / step, i / w / step);
            let sky = *said.entry(k).or_insert_with(|| {
                let (x, y) = ((k.0 as f32 + 0.5) * step as f32, (k.1 as f32 + 0.5) * step as f32);
                let (x, y) = ((x - side * 0.5).clamp(0.0, w as f32 - side), (y - side * 0.5).clamp(0.0, h as f32 - side));
                let v = ask([x / w as f32, y / h as f32, (x + side) / w as f32, (y + side) / h as f32]);
                v[0] > 0.12 || v[2] < 0.2
            });
            if sky { wall[i] = 1e6 }
        }
    }
    // (with all of it up to its edges)
    near(&mut wall, w, h, |i| if as_sky(i, px(i)) > 0.35 { 1.0 } else { 1e3 });
    // the darkest colour that the open sky has near by
    let least: Vec<[f32; 3]> = (0..sw * sh)
        .map(|i| {
            let (x, y) = (i % sw, i / sw);
            let mut m = [sky[i][0], sky[i][1], sky[i][2]];
            for b in y.saturating_sub(2)..=(y + 2).min(sh - 1) {
                for a in x.saturating_sub(2)..=(x + 2).min(sw - 1) {
                    if open[b * sw + a] > 2.0 { let c = of(s.c[b * sw + a]); (0..3).for_each(|k| m[k] = m[k].min(c[k])) }
                }
            }
            m
        })
        .collect();
    // a gap has a place at which only the sky is seen; a hill in the haze beside dark leaves is half as light everywhere
    let full = {
        let t = (r / 3).max(2);
        let row = each(&|_, x, y| (x.saturating_sub(t)..=(x + t).min(w - 1)).map(|u| show[y * w + u]).fold(0.0, f32::max));
        each(&|_, x, y| (y.saturating_sub(t)..=(y + t).min(h - 1)).map(|v| row[v * w + x]).fold(0.0, f32::max))
    };
    let deep = each(&|_, x, y| at(&|i| open[i].min(9.0), x, y));
    let v: Vec<(f32, f32)> = (0..n)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let said = ramp(0.2, 0.8, soft[i]);
            let m = said + (show[i] - said) * sure_of[i];
            // open sky, with clouds lighter and darker than what is beside them; twigs and wires are darker by far, and leaves have another colour
            let c = px(i);
            let like = (0..3).map(|k| (c[k] + 0.004) / (at(&|i| least[i][k], x, y) + 0.004)).fold(f32::MAX, f32::min);
            let m = m + (1.0 - m) * ramp(2.0, 4.0, deep[i]) * ramp(0.2, 0.45, like);
            let may = (1.0 - ramp(most * 0.75, most, far[i])) * ramp(0.02, 0.07, at(&|i| part[i], x, y)) * if wall[i] < r as f32 * 2.5 { 0.0 } else { ramp(0.5, 0.7, full[i]) };
            let m = m * may.max(ramp(0.3, 0.6, soft[i]));
            // the share of the sky in the light of a place, not of its area: a dark leaf takes little of it away
            let (c, s) = (c.iter().sum::<f32>(), light_of[i]);
            ((m * s / c.max(m * s).max(1e-4)).max(m), c / s.max(1e-4))
        })
        .collect();
    // (a photo is larger than its mask: beside the sky what is dark goes with it, or a thin line of it stays)
    let v = (0..n)
        .into_par_iter()
        .map(|i| {
            let (m, dark) = v[i];
            let mut most = 0f32;
            beside(i, w, h, |j| most = most.max(v[j].0));
            (m.max(most * 0.9 * ramp(0.75, 0.35, dark)) * 255.0).round() as u8
        })
        .collect();
    Mask { w: p.w, h: p.h, v }
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 1200;
    const H: u32 = 800;
    /// A tree before the sky, with gaps: their middles and how wide they are (pixels).
    const GAPS: [([f32; 2], f32); 5] = [([300.0, 415.0], 3.0), ([520.0, 420.0], 2.5), ([610.0, 412.0], 3.0), ([850.0, 424.0], 3.5), ([980.0, 417.0], 2.5)];
    fn drawn(f: impl Fn(f32, f32) -> [f32; 3]) -> Picture {
        let rgb: Vec<u8> = (0..W * H).flat_map(|i| f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect();
        Picture::from_rgb(W, H, &rgb)
    }
    fn sky(y: f32) -> [f32; 3] {
        let k = y / H as f32;
        [0.45 + 0.6 * k, 0.6 + 0.45 * k, 0.88 + 0.12 * k]
    }
    fn leaves(x: f32, y: f32) -> [f32; 3] {
        let n = ((x * 0.71).sin() * (y * 0.63).cos() + (x * 0.23 + y * 0.31).sin() * 0.6) * 0.05;
        [0.12 + n, 0.17 + n, 0.07 + n * 0.5]
    }
    /// What the system says of a photo whose upper half is open sky.
    fn says(a: [f32; 4]) -> [f32; 4] {
        [if a[1] < 0.5 { 0.9 } else { 0.001 }, 0.0, 0.0, 0.0]
    }
    fn at(m: &Mask, x: f32, y: f32) -> u8 {
        m.v[(y as u32 * m.w + x as u32) as usize]
    }
    #[test]
    fn the_sky_between_leaves_belongs_to_it() {
        let p = drawn(|x, y| if y < 400.0 || GAPS.iter().any(|(c, r)| (x - c[0]).hypot(y - c[1]) < *r) { sky(y) } else { leaves(x, y) });
        let m = mask(&p, &says);
        assert!(at(&m, 600.0, 200.0) > 250 && at(&m, 600.0, 600.0) < 5);
        for (c, _) in GAPS {
            assert!(at(&m, c[0], c[1]) > 200, "the gap at {c:?}: {}", at(&m, c[0], c[1]));
            assert!(at(&m, c[0] + 14.0, c[1] + 2.0) < 60, "the leaves beside it: {}", at(&m, c[0] + 14.0, c[1] + 2.0))
        }
    }
    /// Leaves and trunks in the sun, with the sky between them, are brighter than what is around them and none of it.
    #[test]
    fn leaves_in_the_sun_are_no_sky() {
        let n = |x: f32, y: f32, k: f32| ((x * k).sin() * (y * k * 0.83).cos() + (x * k * 0.37 + y * k * 0.51).sin()) * 0.5;
        // trunks, twigs and needles, sunlit; snow below
        let wood = |x: f32, y: f32| { let v = 0.52 + 0.20 * n(x, y * 0.12, 0.23) + 0.14 * n(x, y, 0.53) + 0.10 * n(x, y, 0.05); [v * 1.04, v, v * 0.72] };
        let p = drawn(|x, y| if y < 90.0 + 70.0 * n(x, 0.0, 0.02) || n(x, y, 0.31) > 0.80 && y < 420.0 { [0.74, 0.86, 0.95] } else if y > 520.0 + 20.0 * n(x, y, 0.01) { let v = 0.90 + 0.05 * n(x, y, 0.07); [v, v, v * 1.03] } else { wood(x, y) });
        let m = mask(&p, &says);
        let of: Vec<bool> = (0..4000).map(|i| ((i * 37 % 1180) as f32 + 10.0, 210.0 + (i * 13 % 170) as f32)).filter(|(x, y)| n(*x, *y, 0.31) < 0.6).map(|(x, y)| at(&m, x, y) > 100).collect();
        let share = of.iter().filter(|v| **v).count() as f32 / of.len() as f32;
        println!("{share}");
        assert!(share < 0.04, "{share}");
        assert!(at(&m, 600.0, 30.0) > 250)
    }
    /// Where the system says that there is no sky there is none, however blue it is; and what is said of a wall goes for the wall.
    #[test]
    fn a_studio_and_a_white_wall_are_no_sky() {
        let p = drawn(|x, y| if (x - 600.0).hypot(y - 500.0) < 200.0 { [0.5, 0.3, 0.2] } else { sky(y * 0.5) });
        assert_eq!(mask(&p, &|_| [0.01, 0.0, 0.0, 0.0]).area(), 0.0, "a blue wall");
        // a white house below the trees
        let wall = |x: f32, y: f32| (400.0..700.0).contains(&x) && (470.0..640.0).contains(&y);
        let p = drawn(|x, y| if y < 400.0 { sky(y) } else if wall(x, y) { sky(390.0) } else { leaves(x, y) });
        let m = mask(&p, &|a| { let mid = [(a[0] + a[2]) * 0.5 * W as f32, (a[1] + a[3]) * 0.5 * H as f32]; if a[3] - a[1] < 0.4 && wall(mid[0], mid[1]) { [0.01, 0.0, 0.8, 0.0] } else { says(a) } });
        let most = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|(x, y)| wall(*x as f32, *y as f32)).map(|(x, y)| at(&m, x as f32, y as f32)).max();
        assert!(most < Some(40), "{most:?}");
        assert!(at(&m, 550.0, 200.0) > 250)
    }
    /// People before a white sky: hardly any sky is said, but that there is a house behind them. Before the white wall of a studio nothing is.
    #[test]
    fn a_white_sky_is_one_outside() {
        let person = |x: f32, y: f32| (450.0..700.0).contains(&x) && y > 250.0;
        let p = drawn(|x, y| if person(x, y) { [0.05, 0.22, 0.45] } else if y < 520.0 { let v = 0.965 - 0.02 * y / 520.0; [v, v + 0.004, v + 0.006] } else { leaves(x, y) });
        let m = mask(&p, &|_| [0.01, 0.0, 0.8, 0.6]);
        assert!(at(&m, 200.0, 100.0) > 240 && at(&m, 1000.0, 300.0) > 240, "{} {}", at(&m, 200.0, 100.0), at(&m, 1000.0, 300.0));
        assert!(at(&m, 575.0, 500.0) < 20 && at(&m, 200.0, 700.0) < 20);
        assert_eq!(mask(&p, &|_| [0.001, 0.0, 0.8, 0.003]).area(), 0.0, "a studio");
    }
    /// A lake below the trees on its shore has the colours of the sky, and is none.
    #[test]
    fn a_lake_is_no_sky() {
        let p = drawn(|x, y| if y < 300.0 { sky(y) } else if y < 360.0 || y > 620.0 { leaves(x, y) } else { sky(660.0 - y) });
        let m = mask(&p, &|a| { let below = (a[1] + a[3]) * 0.5 > 0.42; [if a[1] < 0.37 || below { 0.8 } else { 0.3 }, if below || a[3] - a[1] > 0.9 { 0.75 } else { 0.05 }, 0.0, 0.0] });
        assert!(at(&m, 600.0, 150.0) > 250);
        assert!(at(&m, 600.0, 500.0) < 30, "{}", at(&m, 600.0, 500.0))
    }
    /// A cloud that goes over into the sky is sky, though what is said of it is half sure; a meadow of which as much is said is none.
    #[test]
    fn clouds_are_sky_and_meadows_are_not() {
        let cloud = |x: f32, y: f32| (1.0 - ((x - 600.0).hypot(y - 190.0) - 60.0) / 75.0).clamp(0.0, 1.0);
        let p = drawn(|x, y| {
            let k = cloud(x, y);
            if y < 375.0 { [0.25 + 0.65 * k, 0.45 + 0.45 * k, 0.85 + 0.05 * k] } else if y < 560.0 { leaves(x, y) } else { let n = leaves(x, y)[0] - 0.12; [0.40 + n, 0.60 + n, 0.15 + n] }
        });
        let m = mask(&p, &|a| {
            let (x, y) = ((a[0] + a[2]) * 0.5 * W as f32, (a[1] + a[3]) * 0.5 * H as f32);
            [if a[3] - a[1] > 0.9 { 0.9 } else if y < 375.0 { 0.95 - 0.55 * cloud(x, y) } else if y < 560.0 { 0.01 } else { 0.4 }, 0.0, 0.0, 0.0]
        });
        assert!(at(&m, 600.0, 190.0) > 230 && at(&m, 100.0, 100.0) > 250, "the cloud: {}, the sky beside it: {}", at(&m, 600.0, 190.0), at(&m, 100.0, 100.0));
        assert!(at(&m, 600.0, 700.0) < 30, "the meadow: {}", at(&m, 600.0, 700.0));
        assert!(at(&m, 600.0, 470.0) < 10, "the trees between them");
    }
}
