//! The sky of a film holds from one look to the next. It is looked for in every so many frames, each time anew, and what it is told by (colours, how surely the system says sky of a part) may tip over where
//! the picture is the same: a sky came and went as a camera moved over it. So a look is held against the one before it, as that was settled, and against the four after it, each where the same part of the
//! picture lies in them; where they say otherwise by more than it does, they are right. The one before stands for all before it: what each of them said of a part of the picture goes along with it and is
//! counted up, so the longer the same was said of it, the more looks have to say otherwise: as a camera goes nearer some in a row may lose a sky that is as blue as it was. Where the picture is
//! another one there (a cloud comes, somebody walks in, the camera has turned to a wall, a door opens) nothing is held, and what leaves the picture is forgotten. And what all the looks that are asked say is
//! so from the first of them on: nothing comes late.
use super::Mask;
use super::finish::{Plate, motion};
use crate::frames::Picture;
use pn_base::*;
use rayon::prelude::*;

/// A frame in which the sky was looked for, and what was found.
pub(super) struct Look {
    pub p: Picture,
    pub m: Mask,
}
/// Cells along the longer side of the picture.
const CELLS: usize = 160;
/// The look before as it was settled, and what was said of it so far.
pub(super) struct Settled {
    pub look: Look,
    pub so_far: SoFar,
}
/// Of each cell: what every look at that part of the picture said, added up (half for the sky, or half against, where one is sure), and the colour that it had when that began.
pub(super) struct SoFar {
    said: Vec<f32>,
    began: Vec<[f32; 3]>,
}
/// How much the look before counts beside what was said before it; each look after counts 1.
const BEFORE: f32 = 1.5;
/// More than so much is not counted up: what this look and all that are asked after it say (`AFTER`) is more than all that was before, so what is so from now on is so from the first look at it.
const MOST: f32 = 1.5;
/// So many looks after one have a say in it.
pub(super) const AFTER: usize = 4;
/// So many looks take what was counted from all for the sky to all against it: what was before them has no say any more.
pub(super) const FORGETS: usize = (2.0 * MOST / 0.5) as usize;
/// So much may a colour differ (of 1) from one look to the next where the picture is the same, and so much from what it was when that part of the picture was first seen: where a shot goes over into
/// another one, or into black, slowly, what was said before is of another picture.
const SAME: f32 = 0.08;
const DRIFT: f32 = 0.12;
/// What is put right is so much of the picture at least.
const MUCH: f32 = 0.004;

struct Cells {
    w: usize,
    h: usize,
    sky: Vec<f32>,
    colour: Vec<[f32; 3]>,
}
impl Cells {
    fn of(p: &Picture, m: Option<&Mask>) -> Cells {
        let (pw, ph) = (p.w as usize, p.h as usize);
        let s = pw.max(ph).div_ceil(CELLS).max(1);
        let (w, h) = ((pw / s).max(1), (ph / s).max(1));
        let all: Vec<(f32, [f32; 3])> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (mut sky, mut c) = (0u32, [0u32; 3]);
                let (x1, y1) = (((i % w + 1) * s).min(pw), ((i / w + 1) * s).min(ph));
                let (x0, y0) = (x1 - s.min(x1), y1 - s.min(y1));
                for y in y0..y1 {
                    sky += m.map_or(0, |m| m.v[y * pw + x0..y * pw + x1].iter().map(|v| *v as u32).sum::<u32>());
                    for q in p.bgra[(y * pw + x0) * 4..(y * pw + x1) * 4].as_chunks::<4>().0 {
                        (0..3).for_each(|k| c[k] += q[k] as u32)
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)).max(1) as f32 * 255.0;
                (sky as f32 / n, c.map(|v| v as f32 / n))
            })
            .collect();
        let (sky, colour) = all.into_iter().unzip();
        Cells { w, h, sky, colour }
    }
    /// Where a place (0..1) lies among the cells: the four around it and how much each counts.
    fn four(&self, q: [f32; 2]) -> [(usize, f32); 4] {
        let p = |v: f32, n: usize| (v * n as f32 - 0.5).clamp(0.0, n as f32 - 1.0);
        let (x, y) = (p(q[0], self.w), p(q[1], self.h));
        let (i, j, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
        let at = |a: usize, b: usize| b.min(self.h - 1) * self.w + a.min(self.w - 1);
        [(at(i, j), (1.0 - fx) * (1.0 - fy)), (at(i + 1, j), fx * (1.0 - fy)), (at(i, j + 1), (1.0 - fx) * fy), (at(i + 1, j + 1), fx * fy)]
    }
    /// Where each of these cells is in another picture, by how its places went there (`motion`); none: it is not in it, or the picture is another one there.
    fn in_other(&self, o: &Cells, (fw, fh, flow): &(usize, usize, Vec<[f32; 2]>)) -> Vec<Option<[f32; 2]>> {
        (0..self.w * self.h).into_par_iter().map(|i| {
            let q = [((i % self.w) as f32 + 0.5) / self.w as f32, ((i / self.w) as f32 + 0.5) / self.h as f32];
            let f = flow[((q[1] * *fh as f32) as usize).min(fh - 1) * fw + ((q[0] * *fw as f32) as usize).min(fw - 1)];
            let q = [q[0] + f[0] / *fw as f32, q[1] + f[1] / *fh as f32];
            (q.iter().all(|v| (0.0..=1.0).contains(v)) && near(o.colour_at(&o.colour, q), self.colour[i], SAME)).then_some(q)
        }).collect()
    }
    /// What colours of the cells are at a place.
    fn colour_at(&self, of: &[[f32; 3]], q: [f32; 2]) -> [f32; 3] {
        let f = self.four(q);
        std::array::from_fn(|k| f.iter().map(|(i, v)| of[*i][k] * v).sum())
    }
}
/// Two colours that differ by less than so much.
fn near(a: [f32; 3], b: [f32; 3], most: f32) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < most)
}
/// Cells of a look's sky of which nobody says anything (`unsaid`), in parts of it of which more than half is wrong.
fn left_over(own: &Cells, wrong: &[bool], unsaid: &dyn Fn(usize) -> bool) -> Vec<bool> {
    let (w, h) = (own.w, own.h);
    let (mut out, mut seen) = (vec![false; w * h], vec![false; w * h]);
    for i in 0..w * h {
        if seen[i] || own.sky[i] <= 0.5 {
            continue;
        }
        let (mut list, mut k) = (vec![i], 0);
        seen[i] = true;
        while k < list.len() {
            let (c, x, y) = (list[k], list[k] % w, list[k] / w);
            k += 1;
            for j in [(x > 0).then(|| c - 1), (x + 1 < w).then_some(c + 1), (y > 0).then(|| c - w), (y + 1 < h).then_some(c + w)].into_iter().flatten() {
                if own.sky[j] > 0.5 && !seen[j] {
                    seen[j] = true;
                    list.push(j)
                }
            }
        }
        if list.iter().filter(|j| wrong[**j]).count() * 2 > list.len() {
            list.iter().filter(|j| !wrong[**j] && unsaid(**j)).for_each(|j| out[*j] = true)
        }
    }
    out
}
/// How much of a picture is in the one before it, wherever it went there.
pub(super) fn goes_on(was: &Picture, now: &Picture) -> Result<f32> {
    if (was.w, was.h) != (now.w, now.h) {
        return Ok(0.0);
    }
    let there = Cells::of(now, None).in_other(&Cells::of(was, None), &motion(&Plate::new(now)?, &Plate::new(was)?)?);
    Ok(there.iter().flatten().count() as f32 / there.len() as f32)
}
/// Whether two looks differ by as much as is put right, as they lie: then it is asked where the picture went.
fn differ(a: &Cells, b: &Cells) -> bool {
    a.sky.iter().zip(&b.sky).filter(|(a, b)| (*a - *b).abs() > 0.5).count() as f32 >= MUCH * a.sky.len() as f32
}
/// What is the sky in `this`, held against the settled look before it and the ones after it (of one shot, the nearest first), and what was said of each of its cells so far, this one with it. It is the mask of
/// `this` itself where nothing contradicts it.
pub(super) fn held(before: Option<&Settled>, this: &Look, after: &[&Look]) -> Result<(Mask, SoFar)> {
    let own = Cells::of(&this.p, Some(&this.m));
    let (w, h) = (own.w, own.h);
    let size = |l: &Look| (l.p.w, l.p.h) == (this.p.w, this.p.h);
    let before = before.filter(|b| size(&b.look) && b.so_far.said.len() == w * h);
    let after: Vec<&Look> = after.iter().copied().filter(|l| size(l)).collect();
    let count = |was: &[f32]| -> Vec<f32> { was.iter().zip(&own.sky).map(|(w, s)| (w + s - 0.5).clamp(-MOST, MOST)).collect() };
    // (where this one says what was settled before there is nothing to ask, and the camera hardly moved; of the first look, where all after it say the same)
    let unlike = |l: &Look| differ(&own, &Cells::of(&l.p, Some(&l.m)));
    if !before.map_or_else(|| after.iter().any(|l| unlike(l)), |b| unlike(&b.look)) {
        let so_far = match before {
            Some(b) => SoFar { said: count(&b.so_far.said), began: b.so_far.began.clone() },
            None => SoFar { said: count(&vec![0.0; w * h]), began: own.colour },
        };
        return Ok((this.m.clone(), so_far));
    }
    let plate = Plate::new(&this.p)?;
    let others: Vec<(&Look, f32)> = before.map(|b| (&b.look, BEFORE)).into_iter().chain(after.iter().map(|l| (*l, 1.0))).collect();
    // (where each cell is in each other look, and what that says there; None: it is not in it, or the picture is another one there)
    let mut says: Vec<Vec<Option<f32>>> = vec![];
    let mut flows = vec![];
    let (mut was, mut began) = (vec![0.0; w * h], own.colour.clone());
    for (k, (l, _)) in others.iter().enumerate() {
        let flow = motion(&plate, &Plate::new(&l.p)?)?;
        let c = Cells::of(&l.p, Some(&l.m));
        let mut there = own.in_other(&c, &flow);
        let first = before.filter(|_| k == 0);
        if let Some(b) = first {
            there.iter_mut().zip(&own.colour).for_each(|(q, now)| *q = q.filter(|q| near(c.colour_at(&b.so_far.began, *q), *now, DRIFT)))
        }
        says.push(there.par_iter().map(|q| q.map(|q| l.m.at(q))).collect());
        if let Some(b) = first {
            was = there.iter().map(|q| q.map_or(0.0, |q| c.four(q).iter().map(|(i, k)| b.so_far.said[*i] * k).sum())).collect();
            there.iter().zip(&mut began).for_each(|(q, c0)| if let Some(q) = q { *c0 = c.colour_at(&b.so_far.began, *q) })
        }
        flows.push(flow)
    }
    // what most of them say, where that is not what this one says
    let votes: Vec<f32> = (0..w * h).map(|i| own.sky[i] - 0.5 + was[i] + others.iter().zip(&says).filter_map(|(o, s)| Some((s[i]? - 0.5) * o.1)).sum::<f32>()).collect();
    let mut wrong: Vec<bool> = (0..w * h).map(|i| votes[i].abs() > 0.1 && (votes[i] > 0.0) != (own.sky[i] > 0.5)).collect();
    // (a part of this look's sky of which most is none is none altogether, also where no other look says anything)
    let gone = left_over(&own, &wrong, &|i| says.iter().all(|s| s[i].is_none()));
    gone.iter().zip(&mut wrong).for_each(|(g, w)| *w |= g);
    // (and one cell over its edge)
    let mut wide = wrong.clone();
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        wide[i] |= (x > 0 && wrong[i - 1]) || (x + 1 < w && wrong[i + 1]) || (y > 0 && wrong[i - w]) || (y + 1 < h && wrong[i + w])
    }
    let so_far = SoFar { said: count(&was), began };
    if (wide.iter().filter(|v| **v).count() as f32) < MUCH * (w * h) as f32 {
        return Ok((this.m.clone(), so_far));
    }
    // whose mask is taken there: the first of them that says what most say
    let of: Vec<Option<usize>> = (0..w * h).map(|i| if wide[i] { (0..others.len()).find(|o| says[*o][i].is_some_and(|v| (v > 0.5) == (votes[i] > 0.0))) } else { None }).collect();
    let (pw, ph) = (this.p.w as usize, this.p.h as usize);
    let mut out = this.m.clone();
    out.v.par_iter_mut().enumerate().for_each(|(i, v)| {
        let q = [((i % pw) as f32 + 0.5) / pw as f32, ((i / pw) as f32 + 0.5) / ph as f32];
        // (how much of what is around the pixel is put right, so that it goes over where it ends)
        let four = own.four(q);
        let left: f32 = four.iter().map(|(c, k)| if gone[*c] { 0.0 } else { *k }).sum();
        *v = (*v as f32 * left).round() as u8;
        let (mut much, mut best) = (0.0, (0.0, None));
        for (c, k) in four {
            if let Some(o) = of[c] {
                much += k;
                if k > best.0 { best = (k, Some(o)) }
            }
        }
        if let Some(o) = best.1 {
            let (fw, fh, flow) = &flows[o];
            let f = flow[((q[1] * *fh as f32) as usize).min(fh - 1) * fw + ((q[0] * *fw as f32) as usize).min(fw - 1)];
            let there = others[o].0.m.at([q[0] + f[0] / *fw as f32, q[1] + f[1] / *fh as f32]) * 255.0;
            *v = (*v as f32 * (1.0 - much) + there * much).round() as u8
        }
    });
    Ok((out, so_far))
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 640;
    const H: u32 = 360;
    /// A ridge under a sky that moves by `by` pixels, with something in the sky; and a mask of what of it is sky (`whole`: all, else only the left third).
    fn look(by: f32, whole: bool, sky: [u8; 3]) -> Look {
        let mut bgra = vec![];
        let mut v = vec![];
        for i in 0..W * H {
            let (x, y) = ((i % W) as f32 + by, (i / W) as f32);
            let up = y < 200.0 + 40.0 * (x * 0.02).sin() + 15.0 * (x * 0.07).sin();
            let g = ((x * 0.31).sin() * (y * 0.23).cos() * 30.0) as i32;
            let c = if up { sky } else { [60 + g, 90 + g, 70 + g].map(|v| v.clamp(0, 255) as u8) };
            bgra.extend([c[2], c[1], c[0], 255]);
            v.push(if up && (whole || x < by + 220.0) { 255 } else { 0 })
        }
        Look { p: Picture { w: W, h: H, bgra }, m: Mask { w: W, h: H, v } }
    }
    const BLUE: [u8; 3] = [90, 140, 220];
    /// A look that nothing was before.
    fn settled(l: &Look) -> Settled {
        let look = Look { p: l.p.clone(), m: l.m.clone() };
        let so_far = held(None, &look, &[]).unwrap().1;
        Settled { look, so_far }
    }
    /// One look that has a third of the sky, between looks that have all of it, has all of it; the first of a film too, and the last; and the same the other way round.
    #[test]
    fn one_look_is_outvoted() {
        let (a, odd, b, c) = (look(0.0, true, BLUE), look(16.0, false, BLUE), look(32.0, true, BLUE), look(48.0, true, BLUE));
        let truth = look(16.0, true, BLUE).m;
        let m = held(Some(&settled(&a)), &odd, &[&b, &c]).unwrap().0;
        assert!(m.iou(&truth) > 0.985, "between: {}", m.iou(&truth));
        let m = held(None, &odd, &[&b, &c]).unwrap().0;
        assert!(m.iou(&truth) > 0.985, "first: {}", m.iou(&truth));
        let m = held(Some(&settled(&a)), &odd, &[]).unwrap().0;
        assert!(m.iou(&truth) > 0.985, "last: {}", m.iou(&truth));
        let (a, odd, b, c) = (look(0.0, false, BLUE), look(16.0, true, BLUE), look(32.0, false, BLUE), look(48.0, false, BLUE));
        let m = held(Some(&settled(&a)), &odd, &[&b, &c]).unwrap().0;
        assert!(m.area() < truth.area() * 0.5, "{} of {}", m.area(), truth.area());
    }
    /// What this look and all that are asked after it say is so from now on, however long it was otherwise before; two of them that say nothing of it are no reason to wait.
    #[test]
    fn what_stays_comes_at_once() {
        let at = |i: usize, whole: bool| look(i as f32 * 4.0, whole, BLUE);
        let v = film((0..16).map(|i| at(i, i >= 8)).collect());
        assert!(v[7].area() < v[8].area() * 0.5 && v[8] == at(8, true).m, "{:?}", v.iter().map(|m| m.area()).collect::<Vec<_>>());
        let (a, b, c, d) = (at(0, false), at(1, true), at(2, true), at(3, true));
        assert!(held(Some(&settled(&a)), &b, &[&c, &d]).unwrap().0.iou(&b.m) > 0.97)
    }
    /// Where the picture is another one nothing is held: the sky went behind a wall of another colour.
    #[test]
    fn another_picture_is_not_held() {
        let (a, wall, b) = (look(0.0, true, BLUE), Look { m: Mask::empty(W, H), ..look(16.0, true, [150, 110, 90]) }, look(32.0, true, BLUE));
        assert!(held(Some(&settled(&a)), &wall, &[&b]).unwrap().0 == wall.m);
    }
    /// Looks that agree are left alone to the byte.
    #[test]
    fn what_agrees_stays_as_it_is() {
        let (a, b) = (look(0.0, true, BLUE), look(16.0, true, BLUE));
        assert!(held(Some(&settled(&a)), &b, &[]).unwrap().0 == b.m);
    }
    /// The looks of a film, each held against the ones around it as a film does it.
    fn film(looks: Vec<Look>) -> Vec<Mask> {
        let (mut out, mut before) = (vec![], None::<Settled>);
        for (i, l) in looks.iter().enumerate() {
            let after: Vec<&Look> = looks[i + 1..].iter().take(AFTER).collect();
            let (m, so_far) = held(before.as_ref(), l, &after).unwrap();
            before = Some(Settled { look: Look { p: l.p.clone(), m: m.clone() }, so_far });
            out.push(m)
        }
        out
    }
    /// **The longer it was so, the more looks have to say otherwise**: a sky that was there for five looks is there when four lose it and the rest have it again (as a camera goes nearer it was gone from the first three
    /// that lost it), and one that goes over into grey goes with its colour.
    #[test]
    fn what_was_so_for_long_is_not_given_up_for_a_few_looks() {
        let at = |i: usize, whole: bool, c: [u8; 3]| look(i as f32 * 6.0, whole, c);
        let has = |i: usize, m: &Mask| m.iou(&look(i as f32 * 6.0, true, BLUE).m) > 0.97;
        let v = film((0..14).map(|i| at(i, !(5..9).contains(&i), BLUE)).collect());
        let bad: Vec<usize> = (0..14).filter(|i| !has(*i, &v[*i])).collect();
        assert!(bad.is_empty(), "looks {bad:?} lost it: {:?}", v.iter().map(|m| m.area()).collect::<Vec<_>>());
        // (it goes over into grey within eight looks: each hardly differs from the one before)
        let grey = |i: usize| { let t = (i as f32 - 4.0).clamp(0.0, 8.0) / 8.0; [0, 1, 2].map(|k| (BLUE[k] as f32 * (1.0 - t) + 128.0 * t) as u8) };
        let v = film((0..16).map(|i| at(i, i < 7, grey(i))).collect());
        let gone = (0..16).find(|i| v[*i].area() < v[0].area() * 0.6);
        assert!(gone.is_some_and(|i| i <= 8), "{gone:?}: {:?}", v.iter().map(|m| m.area()).collect::<Vec<_>>());
    }
}
