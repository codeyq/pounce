//! What of somebody is hair where it hangs down: the colours and streaks of the hair above the face are known, and so are those of skin and of what is worn; which of the
//! rest goes with which is the smallest cut through the picture, as of skin (`super::skin`), so that hair ends where it ends and not at a height.
use super::Mask;
use super::parts::P;
use super::skin::{self, Look, Looks};
use crate::frames::Picture;
use crate::heal::cut::Cut;
use rayon::prelude::*;

/// What is known of a place before it is looked at.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Place {
    /// Hair, if it is no skin.
    Hair,
    Never,
    /// Too far away to be asked.
    Far,
    /// Rather clothes: they are learned there.
    Worn(f32),
    /// Higher than anything is worn, but farther away than a head is large: hair that stands away from it, or something behind it.
    Away,
    /// Nobody knows. How much speaks against it.
    Maybe(f32),
    /// The same, and how much it is before the throat: what is black there is a collar.
    Throat(f32, f32),
}
pub(super) struct Tresses {
    /// How much it is hair, 0 to 1 at every pixel (whether somebody is there or not).
    pub v: Vec<f32>,
    /// Clothes look like the hair.
    pub alike: bool,
    /// Places that are nothing else, whatever is beside them.
    clear: Vec<bool>,
    k: f32,
    w: usize,
}
impl Tresses {
    /// Whether what is at a pixel is like this hair and like nothing else.
    pub fn clear(&self, x: usize, y: usize) -> bool {
        self.clear.get((y as f32 / self.k) as usize * self.w + (x as f32 / self.k) as usize).is_some_and(|v| *v)
    }
}
/// What is so much less like hair than most of it is like nothing that is known.
const NONE: f32 = 6.0;
/// The same of what stands away from a head.
const AWAY: f32 = 10.0;
/// The light of what is black (of its logarithm).
const BLACK: f32 = -2.4;
/// How much more like skin than like hair a shade of it is that was not found to be skin.
const SHADE: f32 = 3.0;
/// How large a shade within hair may be, in squares of the distance of the eyes.
const HOLE: f32 = 0.2;
/// `of_skin`: how much every pixel is skin. `unit`: pixels between the eyes. `aside`: they look to a side. None: there is no hair above the face.
pub(super) fn hair(p: &Picture, there: &Mask, of_skin: &[f32], unit: f32, aside: bool, what: &(dyn Fn(P) -> Place + Sync)) -> Option<Tresses> {
    let (pw, ph) = (p.w as usize, p.h as usize);
    let k = (unit / 24.0).max(((pw * ph) as f32 / 600_000.0).sqrt()).max(1.0);
    let (w, h) = ((pw as f32 / k).ceil() as usize, (ph as f32 / k).ceil() as usize);
    let cells = skin::cells(p, there, k);
    let bare: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x0, y0, n) = (((i % w) as f32 * k) as usize, ((i / w) as f32 * k) as usize, k.ceil() as usize);
            let (mut s, mut c) = (0.0, 0.0);
            for y in y0..(y0 + n).min(ph) {
                for x in x0..(x0 + n).min(pw) {
                    s += of_skin[y * pw + x] / (there.v[y * pw + x] as f32 / 255.0).max(0.1);
                    c += 1.0
                }
            }
            if c > 0.0 { s / c } else { 0.0 }
        })
        .collect();
    let (list, says): (Vec<usize>, Vec<Place>) = (0..w * h).into_par_iter().filter(|i| cells[*i].1 > 0.3).map(|i| (i, what([((i % w) as f32 + 0.5) * k, ((i / w) as f32 + 0.5) * k]))).filter(|x| x.1 != Place::Far).unzip();
    let mut no = vec![u32::MAX; w * h];
    list.iter().enumerate().for_each(|(n, i)| no[*i] = n as u32);
    // (how rough it is, around every place)
    let looks: Vec<Look> = list
        .par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let (mut s, mut n) = (0f32, 0f32);
            for (u, v) in (-2..=2).flat_map(|b| (-2..=2).map(move |a| (x + a, y + b))).filter(|(u, v)| *u >= 0 && *v >= 0 && *u < w as i32 && *v < h as i32) {
                let j = v as usize * w + u as usize;
                if no[j] != u32::MAX {
                    s += cells[j].0[3];
                    n += 1.0
                }
            }
            let c = cells[*i].0;
            [c[0], c[1], c[2], s / n]
        })
        .collect();
    let light = |n: usize| cells[list[n]].2.iter().all(|v| *v > 0.955);
    let sure = |n: &usize| cells[list[*n]].1 > 0.8 && !light(*n);
    let part = |f: &dyn Fn(usize) -> bool| -> Vec<Look> { (0..list.len()).filter(|n| f(*n)).map(|n| looks[n]).collect() };
    let first = part(&|n| says[n] == Place::Hair && bare[list[n]] < 0.1 && sure(&n));
    if first.len() < 8 {
        return None;
    }
    let start = Looks::of(&first);
    let mut own = Looks::of(&first);
    let most = { let mut v: Vec<f32> = first.iter().map(|c| own.off(c)).collect(); v.sort_by(f32::total_cmp); v[v.len() * 9 / 10] };
    let worn = part(&|n| matches!(says[n], Place::Worn(_)) && bare[list[n]] < 0.1 && sure(&n));
    // (hair may be so long that it lies where clothes are thought to be; of somebody who looks aside it does as a rule)
    let rest: Vec<Look> = worn.iter().filter(|c| own.off(c) > most + 2.0).copied().collect();
    let alike = !aside && worn.len() >= 8 && rest.len() * 4 < worn.len() * 3;
    let some = |v: &[Look]| (v.len() >= 8).then(|| Looks::of(v));
    let mut clothes = some(if aside || rest.len() * 3 > worn.len() { &rest } else { &worn });
    let face = some(&part(&|n| bare[list[n]] > 0.9));
    let near: Vec<[u32; 4]> = list.iter().map(|i| { let (x, y) = (i % w, i / w); [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i - 1), (y + 1 < h).then_some(i + w), (y > 0).then(|| i - w)].map(|n| n.map_or(u32::MAX, |n| no[n])) }).collect();
    let step = |a: usize, b: usize| (0..3).map(|c| (cells[a].2[c] - cells[b].2[c]).powi(2)).sum::<f32>();
    let pairs = || (0..list.len()).flat_map(|n| [0usize, 2].map(|d| (n, d))).filter(|(n, d)| near[*n][*d] != u32::MAX);
    let (sum, count) = pairs().fold((0.0, 0.0), |a, (n, d)| (a.0 + step(list[n], list[near[n][d] as usize]), a.1 + 1.0));
    let beta = 0.5 / (sum / f32::max(count, 1.0)).max(1e-6);
    let mut is = vec![false; list.len()];
    for turn in 0..2 {
        let mut c = Cut::new(near.clone());
        let against = |n: usize| match says[n] {
            Place::Never | Place::Far => 60.0,
            // (light itself is none: a window or the sky behind it)
            _ if bare[list[n]] > 0.6 || light(n) => 60.0,
            Place::Hair => -60.0,
            Place::Away => (own.off(&looks[n]) - most - AWAY).clamp(-8.0, 8.0),
            Place::Worn(a) | Place::Maybe(a) | Place::Throat(a, _) => {
                // (what is skin was found before: what is still like it may be its shade)
                let other = [(&clothes, 0.0), (&face, SHADE)].iter().filter_map(|(l, a)| l.as_ref().map(|l| l.off(&looks[n]) + a)).fold(most + NONE, f32::min);
                (own.off(&looks[n]) - other).clamp(-8.0, 8.0) + a + if let Place::Throat(_, t) = says[n] { 8.0 * t * (looks[n][2] < BLACK) as u8 as f32 } else { 0.0 }
            }
        };
        let costs: Vec<f32> = (0..list.len()).into_par_iter().map(against).collect();
        costs.iter().enumerate().for_each(|(n, v)| c.cost(n, *v));
        pairs().for_each(|(n, d)| {
            let e = 1.0 + 9.0 * (-beta * step(list[n], list[near[n][d] as usize])).exp();
            c.pair(n, d, e, e)
        });
        is = c.solve();
        if turn == 1 {
            break;
        }
        // (what it is now thought to be, as far as it is not too far from what was sure)
        let more = part(&|n| is[n] && sure(&n) && start.off(&looks[n]) < most + 8.0);
        let less = part(&|n| !is[n] && bare[list[n]] < 0.1 && sure(&n) && matches!(says[n], Place::Worn(_)) && start.off(&looks[n]) > most);
        own = if more.len() >= 8 { Looks::of(&more) } else { own };
        clothes = some(&less).or(clothes)
    }
    // a small dark place within it is its shade
    {
        let open = |n: usize| !is[n] && says[n] != Place::Never && bare[list[n]] < 0.5;
        let (mut seen, mut more) = (vec![false; list.len()], vec![]);
        for i in 0..list.len() {
            if seen[i] || !open(i) {
                continue;
            }
            seen[i] = true;
            let (mut piece, mut todo, mut rim, mut hair) = (vec![], vec![i], 0, 0);
            while let Some(n) = todo.pop() {
                piece.push(n);
                for q in near[n] {
                    if q != u32::MAX && open(q as usize) {
                        if !seen[q as usize] {
                            seen[q as usize] = true;
                            todo.push(q as usize)
                        }
                    } else {
                        rim += 1;
                        hair += (q != u32::MAX && is[q as usize]) as usize
                    }
                }
            }
            if (piece.len() as f32) * k * k < HOLE * unit * unit && hair * 4 > rim * 3 {
                more.extend(piece)
            }
        }
        more.into_iter().for_each(|n| is[n] = true)
    }
    // ---- at every pixel, between the places (softly: where there is an edge in the picture it is laid onto it)
    let label: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            if no[i] == u32::MAX {
                return f32::NAN;
            }
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let (mut s, mut n) = (0f32, 0f32);
            for (a, b) in (-1..=1).flat_map(|b| (-1..=1).map(move |a| (a, b))) {
                let (u, v) = (x + a, y + b);
                if u >= 0 && v >= 0 && u < w as i32 && v < h as i32 && no[v as usize * w + u as usize] != u32::MAX {
                    let g = [1.0, 0.6, 0.36][(a.abs() + b.abs()) as usize];
                    s += g * is[no[v as usize * w + u as usize] as usize] as u8 as f32;
                    n += g
                }
            }
            s / n
        })
        .collect();
    let v = (0..pw * ph)
        .into_par_iter()
        .map(|i| {
            if there.v[i] == 0 {
                return 0.0;
            }
            let (x, y) = (((i % pw) as f32 + 0.5) / k - 0.5, ((i / pw) as f32 + 0.5) / k - 0.5);
            let (mut s, mut n) = (0.0, 0.0);
            for (e, f) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(b, c)| (x.floor() + b, y.floor() + c)) {
                if e >= 0.0 && f >= 0.0 && (e as usize) < w && (f as usize) < h {
                    let t = label[f as usize * w + e as usize];
                    if !t.is_nan() {
                        let g = (1.0 - (x - e).abs()) * (1.0 - (y - f).abs());
                        s += g * t;
                        n += g
                    }
                }
            }
            if n > 0.0 { s / n } else { 0.0 }
        })
        .collect();
    let mut clear = vec![false; w * h];
    for (n, i) in list.iter().enumerate() {
        clear[*i] = is[n] && own.off(&looks[n]) < [&clothes, &face].iter().filter_map(|l| l.as_ref().map(|l| l.off(&looks[n]))).fold(most + NONE, f32::min)
    }
    Some(Tresses { v, alike, clear, k, w })
}
