//! Of what the system takes for one thing, the things. Things that stand together in front of the background (two flowers on one stem, two sheep side by
//! side) come as one; where they meet they are narrower than the thinner of them is thick, and they are alike in size. A part that is much smaller than what it
//! hangs on (a head on its neck, a wheel on its fork, a wing) is of it, and what is thin (a stem, a handle) goes to whichever thing it is nearer to, within the
//! mask. The things are found from the mask: what is pressed on is the same thing wherever it is pressed. What stands before a thing (somebody taken out of
//! it, a rider's leg across a horse) does not cut it: where the thing is seen on both sides of it, its places count as of the thing when its shape is looked at.
//! A part that hangs on a larger one is a thing of its own where the system, looking closer at it, sees it whole and without the rest (a hummingbird on a feeder;
//! a head is seen with its neck).
use super::Mask;
use std::collections::VecDeque;

/// A narrow place is narrower than so much of how thick the thinner of the two parts is that meet there.
const NARROW: f32 = 0.5;
/// Two parts are two things when the smaller is at least so large beside the larger (a tail, a wheel on its fork, a head on its neck are smaller).
const LARGE: f32 = 0.5;
/// Thinner than so many pixels nothing is told apart.
const LEAST: f32 = 2.0;

/// How far every place of a mask is from its edge, in pixels (3-4 chamfer).
fn depth(on: &[bool], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<f32> = on.iter().map(|o| if *o { f32::MAX } else { 0.0 }).collect();
    let at = |d: &[f32], x: i64, y: i64| if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { 0.0 } else { d[y as usize * w + x as usize] };
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let i = y as usize * w + x as usize;
            if d[i] > 0.0 {
                d[i] = d[i].min(at(&d, x - 1, y) + 3.0).min(at(&d, x, y - 1) + 3.0).min(at(&d, x - 1, y - 1) + 4.0).min(at(&d, x + 1, y - 1) + 4.0)
            }
        }
    }
    for y in (0..h as i64).rev() {
        for x in (0..w as i64).rev() {
            let i = y as usize * w + x as usize;
            if d[i] > 0.0 {
                d[i] = d[i].min(at(&d, x + 1, y) + 3.0).min(at(&d, x, y + 1) + 3.0).min(at(&d, x + 1, y + 1) + 4.0).min(at(&d, x - 1, y + 1) + 4.0)
            }
        }
    }
    d.iter().map(|v| v / 3.0).collect()
}
/// Whether the system, looking closer at a part of a thing (a mask), sees it as a thing by itself and not with the rest of it (a mask).
pub type Closer<'a> = &'a dyn Fn(&Mask, &Mask) -> bool;
/// The thing at a place (0..1) of a mask: other things that hang on it by a narrow place are taken away. A place outside it leaves it as it is. `before`:
/// the other things of the frame, masks of the same size (what of them stands where it is hidden does not cut it); `closer`: see [`Closer`].
pub fn one_at(m: &Mask, p: [f32; 2], before: &[Mask], closer: Option<Closer>) -> Mask {
    let (w, h) = (m.w as usize, m.h as usize);
    let i = ((p[1] * h as f32) as usize).min(h.saturating_sub(1)) * w + ((p[0] * w as f32) as usize).min(w.saturating_sub(1));
    one(m, &Told::of(m, before, closer), |on, of| on[i].then(|| vec![of[i]]))
}
/// What a mask is made of: which places are on, the thing of each of them, the things, and the thing of every place of the mask (`parts`). None: one thing.
/// What takes time of [`one_at`] and [`one_like`], and what does not depend on the frames before: it can be had of several frames at once.
pub struct Told(Option<(Vec<bool>, Vec<u32>, Vec<u32>, Vec<u32>)>);
impl Told {
    /// `before`, `closer`: as for [`one_at`].
    pub fn of(m: &Mask, before: &[Mask], closer: Option<Closer>) -> Told {
        Told(parts(m, before, closer))
    }
}
/// The thing of a mask that is the one of `was` (a mask of the frame before, of the same size): the thing that has most of it, and every other that lies
/// mostly where it was (what came apart in this frame and was one before). `before`, `closer`: as for [`one_at`].
pub fn one_like(m: &Mask, was: &Mask, before: &[Mask], closer: Option<Closer>) -> Mask {
    if (m.w, m.h) != (was.w, was.h) {
        return m.clone();
    }
    one_of(m, was, &Told::of(m, before, closer))
}
/// `one_like` of a mask of which it is known what it is made of.
pub fn one_of(m: &Mask, was: &Mask, told: &Told) -> Mask {
    if (m.w, m.h) != (was.w, was.h) {
        return m.clone();
    }
    one(m, told, |on, of| {
        let mut votes: std::collections::HashMap<u32, (usize, usize)> = Default::default();
        for i in (0..on.len()).filter(|i| on[*i]) {
            let v = votes.entry(of[i]).or_default();
            v.1 += 1;
            v.0 += (was.v[i] > 127) as usize
        }
        let most = votes.iter().filter(|v| v.1.0 > 0).max_by_key(|v| (v.1.0, std::cmp::Reverse(*v.0)))?.0;
        Some(votes.iter().filter(|(k, v)| *k == most || v.0 * 2 >= v.1).map(|v| *v.0).collect())
    })
}
/// Parts of a mask as it is filled from its thickest places outwards.
#[derive(Default)]
struct Parts {
    /// Of each part: the one that it went into, how many places it has, how thick it is, and the parts that are other things.
    up: Vec<u32>,
    size: Vec<usize>,
    thick: Vec<f32>,
    apart: Vec<Vec<u32>>,
    /// Of each part, those that went into it.
    kids: Vec<Vec<u32>>,
    /// Parts that went into a larger one that they hang on by a narrow place (the part, and the one it went into), of at least `least` places.
    hung: Vec<(u32, u32)>,
    least: usize,
    /// Pairs of parts that stay two things.
    keep: Vec<(u32, u32)>,
}
impl Parts {
    fn new_part(&mut self, thick: f32) -> u32 {
        let k = self.up.len() as u32;
        self.up.push(k);
        self.size.push(0);
        self.thick.push(thick);
        self.apart.push(vec![]);
        self.kids.push(vec![]);
        k
    }
    /// The part and every part that went into it.
    fn all_of(&self, k: u32) -> Vec<u32> {
        let mut v = vec![k];
        let mut i = 0;
        while i < v.len() {
            v.extend(self.kids[v[i] as usize].iter().copied());
            i += 1
        }
        v
    }
    fn root(&mut self, mut x: u32) -> u32 {
        while self.up[x as usize] != x {
            self.up[x as usize] = self.up[self.up[x as usize] as usize];
            x = self.up[x as usize]
        }
        x
    }
    /// Two parts meet at a place `across` thick: they become one, unless the place is narrower than the thinner of them is thick and they are alike in size.
    /// The part that `a` is in now.
    fn meet(&mut self, a: u32, b: u32, across: f32) -> u32 {
        let (a, b) = (self.root(a), self.root(b));
        if a == b || self.apart[a as usize].clone().into_iter().any(|x| self.root(x) == b) {
            return a;
        }
        let (sa, sb) = (self.size[a as usize], self.size[b as usize]);
        let thin = self.thick[a as usize].min(self.thick[b as usize]) * NARROW;
        let narrow = thin >= LEAST && across < thin;
        let kept = self.keep.iter().any(|k| *k == (a, b) || *k == (b, a));
        if kept || narrow && sa.min(sb) as f32 >= LARGE * sa.max(sb) as f32 {
            self.apart[a as usize].push(b);
            self.apart[b as usize].push(a);
            return a;
        }
        let (big, small) = if sa >= sb { (a, b) } else { (b, a) };
        if narrow && self.size[small as usize] >= self.least {
            self.hung.push((small, big))
        }
        self.kids[big as usize].push(small);
        self.up[small as usize] = big;
        self.size[big as usize] += self.size[small as usize];
        self.thick[big as usize] = self.thick[big as usize].max(self.thick[small as usize]);
        let gone = std::mem::take(&mut self.apart[small as usize]);
        self.apart[big as usize].extend(gone);
        big
    }
}
/// The places that are on, the farthest from the edge first, of those as far the first first. How far they are (`depth`) is a whole number of thirds of a
/// pixel: they are counted, not compared.
fn thickest_first(on: &[bool], d: &[f32]) -> Vec<u32> {
    let thirds = |d: f32| (d * 3.0).round() as usize;
    let most = on.iter().zip(d).filter(|x| *x.0).map(|x| thirds(*x.1)).max().unwrap_or(0);
    let mut at = vec![0u32; most + 2];
    on.iter().zip(d).filter(|x| *x.0).for_each(|x| at[most - thirds(*x.1) + 1] += 1);
    (0..=most).for_each(|k| at[k + 1] += at[k]);
    let mut order = vec![0u32; at[most + 1] as usize];
    for (i, d) in (0..).zip(d).filter(|x: &(u32, &f32)| on[x.0 as usize]) {
        let k = &mut at[most - thirds(*d)];
        order[*k as usize] = i;
        *k += 1
    }
    order
}
/// A part that went into a larger one that it hangs on: the two, and the numbers of what the part was made of.
type Hung = ((u32, u32), Vec<u32>);
/// Every place that is on, the number of the thing that it belongs to (`u32::MAX` off): the mask is filled from its thickest places outwards, and where two
/// parts meet, they are two things when they meet at a place narrower than the thinner of them is thick and are alike in size (two flowers on one stem); a
/// part that is much smaller or thinner than what it hangs on (a head on its neck, a wheel on its fork, a wing) is of that, unless the two are among `keep`
/// (numbers of parts as an earlier fill of the same mask had them). Also: the parts that went into one they hang on, of at least `least` places, each with
/// the numbers of what it was made of, and of each place the number of the part that it was filled into.
fn things(on: &[bool], d: &[f32], w: usize, h: usize, least: usize, keep: &[(u32, u32)]) -> (Vec<u32>, Vec<Hung>, Vec<u32>) {
    const NONE: u32 = u32::MAX;
    let mut p = Parts { least, keep: keep.to_vec(), ..Default::default() };
    let order = thickest_first(on, d);
    let mut of = vec![NONE; w * h];
    let mut met: Vec<u32> = Vec::with_capacity(4);
    for &i in &order {
        let i = i as usize;
        let (x, y) = (i % w, i / w);
        met.clear();
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < w && ny < h && of[ny * w + nx] != NONE {
                let r = p.root(of[ny * w + nx]);
                if !met.contains(&r) {
                    met.push(r)
                }
            }
        }
        met.sort_by_key(|r| std::cmp::Reverse(p.size[*r as usize]));
        let mut a = match met.first() {
            Some(a) => *a,
            None => p.new_part(d[i]),
        };
        for b in met.iter().skip(1) {
            a = p.meet(a, *b, d[i])
        }
        of[i] = a;
        p.size[a as usize] += 1
    }
    let filled = of.clone();
    let mut of: Vec<u32> = of.into_iter().map(|k| if k == NONE { NONE } else { p.root(k) }).collect();
    // parts that do not touch (one seen through a gap in what stands before it) meet across the gap, the narrowest place of all
    let mut roots: Vec<u32> = of.iter().copied().filter(|k| *k != NONE).collect();
    roots.sort_unstable();
    roots.dedup();
    if roots.len() < 2 {
        let hung = p.hung.iter().map(|x| (*x, p.all_of(x.0))).collect();
        return (of, hung, filled);
    }
    let (mut gap, mut near) = (vec![0u32; w * h], of.clone());
    let mut q: VecDeque<usize> = (0..w * h).filter(|i| of[*i] != NONE).collect();
    let mut meets: std::collections::HashMap<(u32, u32), u32> = Default::default();
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % w, i / w);
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx >= w || ny >= h {
                continue;
            }
            let j = ny * w + nx;
            if near[j] == NONE {
                (near[j], gap[j]) = (near[i], gap[i] + 1);
                q.push_back(j)
            } else if near[j] != near[i] {
                let g = gap[i] + gap[j];
                meets.entry((near[i].min(near[j]), near[i].max(near[j]))).and_modify(|v| *v = (*v).min(g)).or_insert(g);
            }
        }
    }
    let mut meets: Vec<((u32, u32), u32)> = meets.into_iter().collect();
    meets.sort_unstable_by_key(|m| (m.1, m.0));
    for ((a, b), _) in meets {
        p.meet(a, b, 0.0);
    }
    for k in of.iter_mut().filter(|k| **k != NONE) {
        *k = p.root(*k)
    }
    let hung = p.hung.iter().map(|x| (*x, p.all_of(x.0))).collect();
    (of, hung, filled)
}
/// The things of a mask, each by itself (one: the mask as it is).
pub(crate) fn apart(m: &Mask) -> Vec<Mask> {
    match parts(m, &[], None) {
        None => vec![m.clone()],
        Some((_, _, all, near)) => all.iter().map(|k| Mask { w: m.w, h: m.h, v: m.v.iter().zip(&near).map(|(v, n)| if n == k { *v } else { 0 }).collect() }).collect(),
    }
}
/// A part that hangs on another is looked at more closely when it has at least so much of the mask, the largest so many.
const CLOSER: f32 = 0.01;
const LOOKS: usize = 3;
/// How far around a mask what is in front of it is taken to stand where it is hidden, in pixels (what `segment::without_people` takes away around somebody).
pub(super) fn rim(w: u32, h: u32) -> usize {
    (w.max(h) / 256).max(1) as usize
}
/// Of a mask of two things or more: which places are on, the thing of each of them, the things, and of every place of the mask the thing that is nearest
/// within it. `before`, `closer`: as for [`one_at`].
fn parts(m: &Mask, before: &[Mask], closer: Option<Closer>) -> Option<(Vec<bool>, Vec<u32>, Vec<u32>, Vec<u32>)> {
    let (w, h) = (m.w as usize, m.h as usize);
    let on: Vec<bool> = m.v.iter().map(|v| *v > 127).collect();
    // (what stands before it, and as far around that as was taken away with it, is of its shape)
    let shape = hidden(&on, before, w, h);
    let n = on.iter().filter(|o| **o).count();
    let d = depth(&shape, w, h);
    let least = ((n as f32 * CLOSER) as usize).max(64);
    let (mut of, hung, filled) = things(&shape, &d, w, h, least, &[]);
    if let Some(closer) = closer {
        let top = filled.iter().filter(|k| **k != u32::MAX).max().map_or(0, |k| *k as usize + 1);
        let mut hung: Vec<(Hung, Vec<bool>)> = hung
            .into_iter()
            .map(|x| {
                let mut of_it = vec![false; top.max(x.1.iter().max().map_or(0, |k| *k as usize + 1))];
                x.1.iter().for_each(|k| of_it[*k as usize] = true);
                let part: Vec<bool> = (0..w * h).map(|i| on[i] && filled[i] != u32::MAX && of_it[filled[i] as usize]).collect();
                (x, part)
            })
            .filter(|x| x.1.iter().filter(|v| **v).count() >= least)
            .collect();
        hung.sort_by_key(|x| std::cmp::Reverse(x.1.iter().filter(|v| **v).count()));
        let mut keep = vec![];
        for ((pair, _), core) in hung.iter().take(LOOKS) {
            // (the rest: what the part went into; the part reaches as far beyond its core as the core is thick where it ends)
            let into = of.iter().zip(&filled).find(|(_, f)| **f == pair.1).map(|x| *x.0);
            let of_it = |i: usize| on[i] && Some(of[i]) == into;
            let reach = (0..w * h).filter(|i| core[*i]).map(|i| d[i]).fold(f32::MAX, f32::min).ceil() as u32 + 1;
            let mut part = core.clone();
            let mut steps = vec![u32::MAX; w * h];
            let mut q: VecDeque<usize> = (0..w * h).filter(|i| core[*i]).collect();
            q.iter().for_each(|i| steps[*i] = 0);
            while let Some(i) = q.pop_front() {
                let (x, y) = (i % w, i / w);
                for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                    if nx >= w || ny >= h {
                        continue;
                    }
                    let j = ny * w + nx;
                    if steps[j] == u32::MAX && of_it(j) && steps[i] < reach {
                        (steps[j], part[j]) = (steps[i] + 1, true);
                        q.push_back(j)
                    }
                }
            }
            let rest = Mask { w: m.w, h: m.h, v: (0..w * h).map(|i| if of_it(i) && !part[i] { 255 } else { 0 }).collect() };
            let part = Mask { w: m.w, h: m.h, v: part.iter().map(|v| if *v { 255 } else { 0 }).collect() };
            if closer(&part, &rest) {
                keep.push(*pair)
            }
        }
        if !keep.is_empty() {
            of = things(&shape, &d, w, h, least, &keep).0
        }
    }
    let of: Vec<u32> = of.iter().zip(&on).map(|(k, o)| if *o { *k } else { u32::MAX }).collect();
    let mut all: Vec<u32> = of.iter().copied().filter(|k| *k != u32::MAX).collect();
    all.sort_unstable();
    all.dedup();
    if all.len() < 2 {
        return None;
    }
    let mut near = of.clone();
    let mut q: VecDeque<usize> = (0..w * h).filter(|i| near[*i] != u32::MAX).collect();
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % w, i / w);
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < w && ny < h && m.v[ny * w + nx] > 0 && near[ny * w + nx] == u32::MAX {
                near[ny * w + nx] = near[i];
                q.push_back(ny * w + nx)
            }
        }
    }
    Some((on, of, all, near))
}
/// The places of a mask with those where something else in `before` stands (and as far around that as `rim`) between places of it, along a row or a
/// column, as far as `SPAN`: the thing is seen on both sides of what stands before it there (a horse on both sides of its rider's leg).
fn hidden(on: &[bool], before: &[Mask], w: usize, h: usize) -> Vec<bool> {
    let mut shape = on.to_vec();
    if before.is_empty() {
        return shape;
    }
    let r = rim(w as u32, h as u32) + 1;
    let wider = |m: &[bool]| -> Vec<bool> {
        let rows: Vec<bool> = (0..w * h).map(|i| { let x = i % w; (x.saturating_sub(r)..=(x + r).min(w - 1)).any(|u| m[i - x + u]) }).collect();
        (0..w * h).map(|i| { let (x, y) = (i % w, i / w); (y.saturating_sub(r)..=(y + r).min(h - 1)).any(|q| rows[q * w + x]) }).collect()
    };
    let near = wider(on);
    let mut over = vec![false; w * h];
    for b in before.iter().filter(|b| (b.w as usize, b.h as usize) == (w, h)) {
        let it: Vec<bool> = b.v.iter().map(|v| *v > 127).collect();
        // (only what stands close beside it)
        if !it.iter().zip(&near).any(|(a, b)| *a && *b) {
            continue;
        }
        wider(&it).iter().enumerate().filter(|x| *x.1).for_each(|(i, _)| over[i] = true)
    }
    let span = w.max(h) / SPAN;
    // (along rows, then columns: a run of places where something stands before it, with the thing at both ends)
    for (n, len, at) in [(h, w, &(|a: usize, k: usize| a * w + k) as &dyn Fn(usize, usize) -> usize), (w, h, &|a: usize, k: usize| k * w + a)] {
        for a in 0..n {
            let mut from: Option<usize> = None;
            for k in 0..len {
                let i = at(a, k);
                if on[i] {
                    if let Some(f) = from.filter(|f| k - f - 1 <= span && k - f > 1) {
                        (f + 1..k).for_each(|j| shape[at(a, j)] = true)
                    }
                    from = Some(k)
                } else if !over[i] {
                    from = None
                }
            }
        }
    }
    shape
}
/// So much of the longer side of the picture, at most, is what stands before a thing between places of it.
const SPAN: usize = 8;
/// `which`: of the places that are on and the thing of each, the things that are meant.
fn one(m: &Mask, told: &Told, which: impl Fn(&[bool], &[u32]) -> Option<Vec<u32>>) -> Mask {
    let Some((on, of, all, near)) = &told.0 else { return m.clone() };
    let Some(own) = which(on, of) else { return m.clone() };
    if all.iter().all(|k| own.contains(k)) {
        return m.clone();
    }
    Mask { w: m.w, h: m.h, v: m.v.iter().zip(near).map(|(v, n)| if own.contains(n) { *v } else { 0 }).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drawn(w: u32, h: u32, f: impl Fn(f32, f32) -> bool) -> Mask {
        Mask { w, h, v: (0..w * h).map(|i| if f((i % w) as f32, (i / w) as f32) { 255 } else { 0 }).collect() }
    }
    /// Counted, the places of a mask come in the order that sorting them gave: by how far they are from the edge, then by their numbers.
    #[test]
    fn the_thickest_come_first_as_sorted() {
        let mut r = crate::fit::Rng::new(2);
        for (w, h, f) in [(200u32, 100u32, 0.99), (640, 400, 0.9999), (30, 30, 0.5), (5, 4, 0.0), (900, 700, 1.0)] {
            let on: Vec<bool> = (0..w * h).map(|_| r.unit() < f).collect();
            let d = depth(&on, w as usize, h as usize);
            let mut sorted: Vec<u32> = (0..w * h).filter(|i| on[*i as usize]).collect();
            sorted.sort_unstable_by(|a, b| d[*b as usize].total_cmp(&d[*a as usize]).then(a.cmp(b)));
            assert!(thickest_first(&on, &d) == sorted, "{w}x{h} {f}");
        }
    }
    /// Two discs on a thin stem: the one pressed on stays, the other goes, the stem is shared.
    #[test]
    fn two_on_a_stem_are_two() {
        let m = drawn(200, 100, |x, y| (x - 50.0).hypot(y - 50.0) < 30.0 || (x - 150.0).hypot(y - 50.0) < 28.0 || ((y - 50.0).abs() < 2.0 && x > 50.0 && x < 150.0));
        let o = one_at(&m, [0.25, 0.5], &[], None);
        assert!(o.at([0.25, 0.5]) > 0.9 && o.at([0.75, 0.5]) < 0.1 && o.at([0.4, 0.5]) > 0.9, "{} {}", o.at([0.75, 0.5]), o.at([0.4, 0.5]));
        let was = one_at(&m, [0.75, 0.5], &[], None);
        assert!(was.at([0.75, 0.5]) > 0.9 && was.at([0.25, 0.5]) < 0.1);
        assert_eq!(one_like(&m, &was, &[], None).v, was.v);
    }
    /// A body with a head on a neck that is not narrow, a disc with a small bump, a ring: each stays whole.
    #[test]
    fn one_thing_stays_whole() {
        let body = drawn(200, 100, |x, y| ((x - 80.0) / 50.0).powi(2) + ((y - 60.0) / 30.0).powi(2) < 1.0 || (x - 150.0).hypot(y - 35.0) < 18.0 || ((y - 45.0).abs() < 12.0 && x > 110.0 && x < 150.0));
        assert_eq!(one_at(&body, [0.4, 0.6], &[], None).v, body.v);
        let bump = drawn(200, 100, |x, y| (x - 80.0).hypot(y - 50.0) < 35.0 || (x - 125.0).hypot(y - 50.0) < 8.0);
        assert_eq!(one_at(&bump, [0.4, 0.5], &[], None).v, bump.v);
        let ring = drawn(200, 100, |x, y| { let r = (x - 100.0).hypot(y - 50.0); r > 30.0 && r < 36.0 });
        assert_eq!(one_at(&ring, [100.0 / 200.0, 17.0 / 100.0], &[], None).v, ring.v);
    }
    /// What is pressed on is the same thing wherever it is pressed: a head on a narrow neck, a wheel on its fork, a wing are of the body, pressed on them or on
    /// the body.
    #[test]
    fn a_part_is_of_what_it_hangs_on() {
        let duck = drawn(240, 120, |x, y| ((x - 90.0) / 60.0).powi(2) + ((y - 80.0) / 32.0).powi(2) < 1.0 || (x - 185.0).hypot(y - 30.0) < 20.0 || ((x - 150.0 - (y - 60.0) * -1.0).abs() < 4.0 && y > 34.0 && y < 64.0));
        let wheel = drawn(240, 120, |x, y| (x - 40.0).hypot(y - 85.0) < 28.0 || (x > 90.0 && x < 225.0 && y > 30.0 && y < 105.0) || ((y - 75.0).abs() < 4.0 && x > 40.0 && x < 95.0));
        for (name, m, places) in [("duck", &duck, [[185.0, 30.0], [90.0, 80.0]]), ("wheel", &wheel, [[40.0, 85.0], [150.0, 70.0]])] {
            for p in places {
                let o = one_at(m, [p[0] / 240.0, p[1] / 120.0], &[], None);
                assert_eq!(o.v, m.v, "{name} pressed at {p:?}");
            }
        }
    }
    /// Two alike that touch (two sheep side by side) are two.
    #[test]
    fn two_alike_that_touch_are_two() {
        let two = drawn(480, 270, |x, y| (x - 170.0).hypot(y - 135.0) < 52.0 || (x - 266.0).hypot(y - 135.0) < 52.0);
        let o = one_at(&two, [150.0 / 480.0, 0.5], &[], None);
        assert!(o.at([150.0 / 480.0, 0.5]) > 0.9 && o.at([290.0 / 480.0, 0.5]) < 0.1);
    }
    /// Two alike on a stem are two things, each by itself.
    #[test]
    fn things_each_by_itself() {
        let m = drawn(200, 100, |x, y| (x - 50.0).hypot(y - 50.0) < 30.0 || (x - 150.0).hypot(y - 50.0) < 28.0 || ((y - 50.0).abs() < 2.0 && x > 50.0 && x < 150.0));
        let two = apart(&m);
        assert!(two.len() == 2 && two.iter().all(|t| t.at([0.25, 0.5]) > 0.9 || t.at([0.75, 0.5]) > 0.9) && two[0].v.iter().zip(&two[1].v).all(|(a, b)| a.min(b) == &0));
        assert_eq!(apart(&drawn(200, 100, |x, y| (x - 50.0).hypot(y - 50.0) < 30.0)).len(), 1);
    }
    /// A thing that came apart in a frame, in parts alike, and was one in the frame before, stays one.
    #[test]
    fn what_was_one_stays_one() {
        let m = drawn(200, 100, |x, y| (x - 50.0).hypot(y - 50.0) < 30.0 || (x - 150.0).hypot(y - 50.0) < 28.0 || ((y - 50.0).abs() < 2.0 && x > 50.0 && x < 150.0));
        assert_eq!(one_like(&m, &m, &[], None).v, m.v);
    }
    /// A horse whose rider's leg hides its middle (the rider taken out of it, and a rim around them as `segment::without_people` takes: a pixel at 240) is
    /// one horse, pressed on either half; what stands beside two alike things and not between them does not make them one.
    #[test]
    fn what_stands_before_a_thing_does_not_cut_it() {
        let leg = |x: f32, y: f32| (x - 120.0).abs() < 10.0 && y > 10.0 && y < 105.0 || (x - 120.0).hypot(y - 15.0) < 18.0;
        let rider = drawn(240, 120, leg);
        let horse = drawn(240, 120, |x, y| ((x - 120.0) / 90.0).powi(2) + ((y - 60.0) / 26.0).powi(2) < 1.0 && (x - 120.0).abs() >= 11.0);
        for p in [[60.0, 60.0], [180.0, 60.0]] {
            let o = one_at(&horse, [p[0] / 240.0, p[1] / 120.0], std::slice::from_ref(&rider), None);
            assert_eq!(o.v, horse.v, "pressed at {p:?}");
        }
        // (alone, its halves are two things alike)
        assert_ne!(one_at(&horse, [0.25, 0.5], &[], None).v, horse.v);
        let two = drawn(480, 270, |x, y| (x - 170.0).hypot(y - 135.0) < 52.0 || (x - 266.0).hypot(y - 135.0) < 52.0);
        let above = drawn(480, 270, |x, y| x > 120.0 && x < 320.0 && y < 84.0);
        let o = one_at(&two, [150.0 / 480.0, 0.5], std::slice::from_ref(&above), None);
        assert!(o.at([150.0 / 480.0, 0.5]) > 0.9 && o.at([290.0 / 480.0, 0.5]) < 0.1);
    }
    /// A part that hangs on a larger one is a thing of its own where the system, looking closer, sees it alone (a hummingbird on a feeder), pressed on it or
    /// on the rest; where it does not, it is of what it hangs on.
    #[test]
    fn a_part_seen_alone_is_a_thing_of_its_own() {
        let bird = |x: f32, y: f32| (x - 185.0).hypot(y - 30.0) < 20.0;
        let feeder = drawn(240, 120, |x, y| ((x - 90.0) / 60.0).powi(2) + ((y - 80.0) / 32.0).powi(2) < 1.0 || bird(x, y) || ((x - 150.0 - (y - 60.0) * -1.0).abs() < 4.0 && y > 34.0 && y < 64.0));
        let seen = |part: &Mask, rest: &Mask| part.at([185.0 / 240.0, 30.0 / 120.0]) > 0.5 && rest.at([90.0 / 240.0, 80.0 / 120.0]) > 0.5 && part.at([90.0 / 240.0, 80.0 / 120.0]) < 0.5;
        let on_it = one_at(&feeder, [185.0 / 240.0, 30.0 / 120.0], &[], Some(&seen));
        assert!(on_it.at([185.0 / 240.0, 30.0 / 120.0]) > 0.9 && on_it.at([90.0 / 240.0, 80.0 / 120.0]) < 0.1);
        // (all of it, its rim too)
        assert!((0..240 * 120).all(|i| { let (x, y) = ((i % 240) as f32, (i / 240) as f32); !bird(x, y) || (x - 185.0).hypot(y - 30.0) > 18.5 || on_it.v[i] > 0 }));
        let on_rest = one_at(&feeder, [90.0 / 240.0, 80.0 / 120.0], &[], Some(&seen));
        assert!(on_rest.at([185.0 / 240.0, 30.0 / 120.0]) < 0.1 && on_rest.at([90.0 / 240.0, 80.0 / 120.0]) > 0.9);
        let not = |_: &Mask, _: &Mask| false;
        assert_eq!(one_at(&feeder, [185.0 / 240.0, 30.0 / 120.0], &[], Some(&not)).v, feeder.v);
    }
}
