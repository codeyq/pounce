//! The same person in every photo of a set.
//!
//! Somebody is known by the colours of what they wear and of their hair, by how they look as a whole, and by where they were a photo before. Faces are not compared
//! (it was tried: they tell people apart much worse than their clothes do), nothing of it is written anywhere, and it says nothing about who somebody is.
use super::{Mask, figure};
use crate::apple;
use crate::frames::Picture;
use pn_base::*;

/// Somebody in a photo.
#[derive(Clone, Debug, Default)]
pub struct Somebody {
    /// A place on them and on nobody else, 0..1.
    pub at: [f32; 2],
    middle: [f32; 2],
    /// How much there is of every colour, as roots: of all of them, and of their head (empty: it is not seen).
    colours: Vec<f32>,
    head: Vec<f32>,
    /// Unit length.
    look: Vec<f32>,
}
const LIGHTS: usize = 6;
const HUES: usize = 12;
fn colour(p: &Picture, i: usize) -> usize {
    let [b, g, r] = [0, 1, 2].map(|k| p.bgra[i * 4 + k] as f32 / 255.0);
    let l = (0.3 * r + 0.6 * g + 0.1 * b).clamp(0.0, 0.999);
    // (in the dark a colour says nothing)
    let n = r + g + b + 0.15;
    let (u, v) = (((r / n - 0.3) * 2.2 + 0.5).clamp(0.0, 0.999), ((b / n - 0.3) * 2.2 + 0.5).clamp(0.0, 0.999));
    ((l * LIGHTS as f32) as usize * HUES + (u * HUES as f32) as usize) * HUES + (v * HUES as f32) as usize
}
fn roots(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().sum::<f32>();
    if n < 1.0 {
        return vec![];
    }
    v.iter_mut().for_each(|v| *v = (*v / n).sqrt());
    v
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
/// Everybody in a photo, and which of them is at a place.
pub fn everybody(p: &Picture, q: Option<[f32; 2]>) -> Result<(Vec<Somebody>, Option<usize>)> {
    let all = figure::each(p)?;
    let here = q.and_then(|q| at(&all, q));
    Ok((all.iter().map(|(f, m)| one(p, f, m)).collect::<Result<_>>()?, here))
}
fn one(p: &Picture, f: &figure::Figure, m: &Mask) -> Result<Somebody> {
    let b = m.bounds().unwrap_or(f.area);
    let k = p.w as f32 / p.h as f32;
    let (mut all, mut head) = (vec![0f32; LIGHTS * HUES * HUES], vec![0f32; LIGHTS * HUES * HUES]);
    let mut part = p.crop(&b);
    let (x0, y0) = ((b.x * p.w as f32).floor() as u32, (b.y * p.h as f32).floor() as u32);
    for y in 0..part.h {
        for x in 0..part.w {
            let (u, v) = ((x0 + x).min(p.w - 1), (y0 + y).min(p.h - 1));
            let a = m.v[(v * p.w + u) as usize];
            let q = (y * part.w + x) as usize;
            if a > 230 && (x + y) % 2 == 0 {
                let c = colour(p, (v * p.w + u) as usize);
                all[c] += 1.0;
                if f.head.is_some_and(|h| ((u as f32 / p.w as f32 - h[0]) * k).hypot(v as f32 / p.h as f32 - h[1]) < f.unit * 0.3) {
                    head[c] += 1.0
                }
            }
            // (what is behind them is not them)
            let a = a as f32 / 255.0;
            (0..3).for_each(|c| part.bgra[q * 4 + c] = (part.bgra[q * 4 + c] as f32 * a + 127.0 * (1.0 - a)) as u8)
        }
    }
    let mut look = apple::feature_print(&part)?;
    let n = dot(&look, &look).sqrt().max(1e-9);
    look.iter_mut().for_each(|v| *v /= n);
    Ok(Somebody { at: inside(m), middle: super::segment::centroid(m), colours: roots(all), head: roots(head), look })
}
/// The place that is furthest inside of a mask.
fn inside(m: &Mask) -> [f32; 2] {
    let n = m.w.max(m.h).div_ceil(512).max(1);
    let (w, h) = ((m.w / n).max(1) as usize, (m.h / n).max(1) as usize);
    let mut d: Vec<f32> = (0..w * h).map(|i| if m.v[((i / w) as u32 * n * m.w + (i % w) as u32 * n) as usize] > 200 { 1e6 } else { 0.0 }).collect();
    // how far it is to where it ends, once from each side (the border of the picture is an end as well)
    for back in [false, true] {
        for k in 0..w * h {
            let i = if back { w * h - 1 - k } else { k };
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            let s = if back { 1 } else { -1 };
            for (dx, dy, far) in [(s, 0, 1.0), (0, s, 1.0), (s, s, 1.414), (-s, s, 1.414)] {
                let (u, v) = (x + dx, y + dy);
                let o = if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 { 0.0 } else { d[v as usize * w + u as usize] };
                d[i] = d[i].min(o + far)
            }
        }
    }
    let i = (0..w * h).max_by(|a, b| d[*a].total_cmp(&d[*b]).then(b.cmp(a))).unwrap_or(0);
    [((i % w) as f32 * n as f32 + 0.5) / m.w as f32, ((i / w) as f32 * n as f32 + 0.5) / m.h as f32]
}
/// (How far somebody went says no more beyond a quarter of the picture: people run.)
/// How much speaks for it that two are the same, so many photos apart; above nothing they are. Measured with 317 pairs of the same and 889 of different people.
fn speaks(a: &Somebody, b: &Somebody, apart: usize) -> f32 {
    let mut colours = dot(&a.colours, &b.colours);
    if !a.head.is_empty() && !b.head.is_empty() {
        colours = colours * 0.75 + dot(&a.head, &b.head) * 0.25
    }
    let away = (a.middle[0] - b.middle[0]).hypot(a.middle[1] - b.middle[1]).min(0.28);
    10.3 * colours + 5.1 * dot(&a.look, &b.look) - 20.0 * away / (apart.max(1) as f32).sqrt() - 7.3
}
/// Who is who in the photos of a set, in their order: a number for everybody, the same number for the same person. Nobody is twice in a photo.
pub fn same(set: &[Vec<Somebody>]) -> Vec<Vec<usize>> {
    // where everybody was seen so far, the last at the end
    let mut known: Vec<Vec<(usize, usize)>> = vec![];
    let mut out = vec![];
    for (j, here) in set.iter().enumerate() {
        let score: Vec<Vec<f32>> = known
            .iter()
            .map(|k| {
                let k = &k[k.len().saturating_sub(4)..];
                here.iter()
                    .map(|b| {
                        let v: Vec<f32> = k.iter().map(|(i, x)| speaks(&set[*i][*x], b, j - i)).collect();
                        (v.iter().copied().fold(f32::MIN, f32::max) + v.iter().sum::<f32>() / v.len() as f32) * 0.5
                    })
                    .collect()
            })
            .collect();
        let of = pairs(&score, here.len());
        let mut ids = vec![usize::MAX; here.len()];
        for (k, x) in of.iter().enumerate().filter_map(|(k, x)| Some((k, (*x)?))) {
            ids[x] = k;
            known[k].push((j, x))
        }
        for (x, id) in ids.iter_mut().enumerate().filter(|x| *x.1 == usize::MAX) {
            *id = known.len();
            known.push(vec![(j, x)])
        }
        out.push(ids)
    }
    out
}
/// Who goes with whom, so that all of it together speaks most for it; who has nothing for him goes with nobody. (Shortest ways through the pairs that are made so far.)
fn pairs(score: &[Vec<f32>], n: usize) -> Vec<Option<usize>> {
    let m = score.len();
    // as many places that mean "nobody" as there are people
    let wide = n + m;
    let cost = |i: usize, j: usize| if j < n { (-score[i][j]).min(0.0) + if score[i][j] <= 0.0 { 1e3 } else { 0.0 } } else { 0.0 };
    let (mut u, mut v, mut p, mut way) = (vec![0f32; m + 1], vec![0f32; wide + 1], vec![0usize; wide + 1], vec![0usize; wide + 1]);
    for i in 1..=m {
        p[0] = i;
        let mut j0 = 0;
        let (mut least, mut used) = (vec![f32::MAX; wide + 1], vec![false; wide + 1]);
        loop {
            used[j0] = true;
            let (i0, mut delta, mut j1) = (p[j0], f32::MAX, 0);
            for j in 1..=wide {
                if !used[j] {
                    let c = cost(i0 - 1, j - 1) - u[i0] - v[j];
                    if c < least[j] {
                        (least[j], way[j]) = (c, j0)
                    }
                    if least[j] < delta {
                        (delta, j1) = (least[j], j)
                    }
                }
            }
            for j in 0..=wide {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta
                } else {
                    least[j] -= delta
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        while j0 != 0 {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1
        }
    }
    let mut out = vec![None; m];
    for j in 1..=n {
        if p[j] != 0 && score[p[j] - 1][j - 1] > 0.0 {
            out[p[j] - 1] = Some(j - 1)
        }
    }
    out
}
/// Who stands at a place.
pub(super) fn at(who: &[(figure::Figure, Mask)], q: [f32; 2]) -> Option<usize> {
    (0..who.len()).filter(|i| who[*i].1.at(q) > 0.5).min_by(|a, b| who[*a].1.area().total_cmp(&who[*b].1.area()))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Somebody in clothes of one colour, at a place.
    fn one(colour: usize, x: f32) -> Somebody {
        let mut colours = vec![0f32; 8];
        (colours[colour], colours[7]) = (0.98, 0.2);
        Somebody { at: [x, 0.5], middle: [x, 0.5], colours, look: vec![1.0], ..Default::default() }
    }
    /// Two who change places stay who they are, in whatever order they are found.
    #[test]
    fn who_changes_places_stays_who_he_is() {
        let set: Vec<Vec<Somebody>> = (0..6)
            .map(|i| {
                let k = i as f32 * 0.1;
                let mut v = vec![one(0, 0.25 + k), one(1, 0.75 - k)];
                if i % 2 == 1 { v.reverse() }
                v
            })
            .collect();
        let ids = same(&set);
        for (i, v) in ids.iter().enumerate() {
            let want = if i % 2 == 1 { [1, 0] } else { [0, 1] };
            assert_eq!(v[..], want, "photo {i}: {ids:?}")
        }
    }
    /// Three in the same clothes are told apart by where they were, and none is taken twice.
    #[test]
    fn the_same_clothes_are_told_apart_by_the_place() {
        let set: Vec<Vec<Somebody>> = (0..5)
            .map(|i| {
                let mut v = [0.2f32, 0.5, 0.8].map(|x| one(0, x + i as f32 * 0.04)).to_vec();
                // (they are found in any order)
                if i % 2 == 1 { v.reverse() }
                v
            })
            .collect();
        for (i, v) in same(&set).iter().enumerate() {
            let want = if i % 2 == 1 { [2, 1, 0] } else { [0, 1, 2] };
            assert_eq!(v[..], want, "photo {i}: {:?}", same(&set))
        }
    }
    /// Nobody is taken twice: two who look like the same newcomer do not both become him.
    #[test]
    fn two_do_not_become_one() {
        let set = vec![vec![one(0, 0.4), one(0, 0.5)], vec![one(0, 0.45), one(0, 0.9)]];
        let ids = same(&set);
        let mut v = ids[1].clone();
        v.sort_unstable();
        assert_eq!(v, [0, 1], "{ids:?}")
    }
    /// Who leaves is not taken for who stays near by, and is known again when he comes back.
    #[test]
    fn who_leaves_and_comes_back_is_known_again() {
        let set = vec![vec![one(0, 0.2), one(1, 0.6)], vec![one(1, 0.45)], vec![one(1, 0.3)], vec![one(1, 0.3), one(0, 0.15)]];
        assert_eq!(same(&set), [vec![0, 1], vec![1], vec![1], vec![1, 0]])
    }
    /// All pairs together speak most for it: the best single pair may not stand.
    #[test]
    fn pairs_are_the_best_together() {
        assert_eq!(pairs(&[vec![5.0, 4.0], vec![4.5, 0.5]], 2), [Some(1), Some(0)]);
        assert_eq!(pairs(&[vec![5.0], vec![6.0]], 1), [None, Some(0)]);
        assert_eq!(pairs(&[vec![-1.0, -2.0]], 2), [None]);
        assert!(pairs(&[], 3).is_empty())
    }
    #[test]
    fn a_place_inside_is_far_from_the_edge() {
        let mut m = Mask::empty(64, 48);
        (0..64 * 48).filter(|i| (10..30).contains(&(i % 64)) && (8..40).contains(&(i / 64))).for_each(|i| m.v[i] = 255);
        let q = inside(&m);
        assert!((q[0] * 64.0 - 19.5).abs() < 2.0 && (14.0..34.0).contains(&(q[1] * 48.0)), "{q:?}")
    }
}
