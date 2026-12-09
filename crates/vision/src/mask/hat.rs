//! What shows of somebody's hair below what they have on their head: what lies beside the face and is neither skin nor like the top of the hat, and looks as hair does.
//! What encloses a head (a helmet) shows none; nor does a scarf or a hood, which lie beside the face as they do above it.
use super::Mask;
use super::parts::P;
use super::skin::{self, Look, Looks};
use crate::apple;
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::*;

/// How sure the system is of something that is worn on a head, in three parts of the picture around it. (Of 75 heads without anything on them never surer than 0.1, of
/// 11 with a hat, a helmet or a scarf never less than 0.14.) Below and above `CLEAR` the first of them says enough.
const COVERED: f32 = 0.125;
const CLEAR: (f32, f32) = (0.05, 0.4);
/// So sure that nothing else is asked.
const PLAIN: f32 = 0.6;
/// How much surer it is of a helmet than of a hat where one is closed.
const CLOSED: f32 = 2.0;
/// How much less sure it may be of a hat with a brim than of one without.
const BRIM: f32 = 0.4;
/// How much of hair is seen at the least, in squares of the distance of the eyes; from how high up beside the face, and how far down.
const SHOWS: f32 = 0.06;
const HANGS: (f32, f32) = (0.15, 0.2);
/// The same below a brim, whose shade is as dark as hair; and on both sides.
const LONG: f32 = 0.6;
/// How much colder and how much warmer than skin hair may be (red less blue), how much greener, and how much lighter (of its logarithm).
const COLD: f32 = 0.2;
const WARM: f32 = 0.25;
const GREEN: f32 = 0.045;
const LIGHT: f32 = 0.35;
/// How much rougher than a cheek it is that was taken for skin (the same), and how far from its colour.
const ROUGH: f32 = 0.9;
const TINT: f32 = 0.04;
/// How much darker than the top of a hat its shade is, or lighter.
const SHADE: (f32, f32) = (1.2, 0.3);
/// How much of what is beside a face is like the top of a hat where that hangs down, and how much of it lies below the chin.
const SAME: f32 = 0.65;
const ROUND: f32 = 0.4;
/// What is thought to be a hat is hair: how much hair is beside the face, how much of it is like what is above it and that like it, how little of that is below the
/// chin, and how much rougher than a cheek it is.
const BARE: (f32, f32, f32, f32, f32) = (0.5, 0.6, 0.8, 0.1, 1.0);
/// What the colour of skin is where none is seen (a mask before the mouth).
const SKIN: Look = [0.43, 0.26, -0.7, -3.0];

/// What somebody has on their head.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum On {
    Nothing,
    /// A hat or a scarf.
    Hat(Kind),
    /// What encloses all of the head.
    Helmet,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Kind {
    /// It is plain to see.
    pub plain: bool,
    /// It has a brim all around.
    brim: bool,
}
/// What they have on it, as the system calls it: it is worn, and no hair. `eyes`: where they are, or the middle of the head as high as they; `u`: how far they are apart
/// (seen from before).
pub(super) fn on(p: &Picture, eyes: P, u: f32) -> Result<On> {
    let (w, h) = (p.w as f32, p.h as f32);
    let ask = |aside: f32, up: f32, down: f32| -> Result<[f32; 5]> {
        let part = Box2::new((eyes[0] - aside * u) / w, (eyes[1] - up * u) / h, 2.0 * aside * u / w, (up + down) * u / h).clamped();
        if part.w * w < 40.0 || part.h * h < 40.0 {
            return Ok([0.0; 5]);
        }
        let all = apple::labels(&p.crop(&part), 0.0)?;
        let of = |n: &str| all.iter().find(|x| x.0 == n).map_or(0.0, |x| x.1);
        let sum = |n: &[&str]| n.iter().map(|n| of(n)).sum::<f32>();
        Ok([of("headgear"), sum(&["helmet", "headphones"]), of("hat").max(of("hardhat")), sum(&["sunhat", "fedora", "cowboy_hat", "sombrero"]), sum(&["baseball_hat", "beanie", "hardhat"])])
    };
    let mut v = ask(2.6, 3.2, 2.6)?;
    if (CLEAR.0..CLEAR.1).contains(&v[0]) {
        let (a, b) = (ask(3.4, 3.8, 3.4)?, ask(2.8, 4.0, 1.2)?);
        v = std::array::from_fn(|k| (v[k] + a[k] + b[k]) / 3.0)
    }
    Ok(if v[0] < COVERED { On::Nothing } else if v[1] > CLOSED * v[2] && v[1] > COVERED { On::Helmet } else { On::Hat(Kind { plain: v[0] > PLAIN, brim: v[3] > BRIM * v[4] }) })
}
/// Where a place of a head is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Where {
    /// Above the face, and well above it.
    Over,
    Crown,
    /// Beside the face, so far down, to the right or the left.
    Side(f32, bool),
    /// Below that, where long hair hangs.
    Low,
    /// The face below the eyes.
    Face,
    /// Below the chin.
    Chin,
    Else,
}
/// Hair that shows below a hat.
pub(super) struct Shows {
    /// Places that are hair for sure, and places that are no skin.
    sure: Vec<bool>,
    bare: Vec<bool>,
    k: f32,
    w: usize,
    /// Skin was thought to be where hair is.
    pub taken: bool,
}
impl Shows {
    fn get(&self, v: &[bool], q: P) -> bool {
        q[0] >= 0.0 && q[1] >= 0.0 && (q[0] / self.k) < self.w as f32 && v.get((q[1] / self.k) as usize * self.w + (q[0] / self.k) as usize).is_some_and(|v| *v)
    }
    pub fn hair(&self, q: P) -> bool {
        self.get(&self.sure, q)
    }
    pub fn no_skin(&self, q: P) -> bool {
        self.get(&self.bare, q)
    }
}
pub(super) enum Under {
    None,
    Hair(Shows),
    /// It is no hat: the same hair above the face as beside it.
    Bare,
}
/// `p`: the head, `there`: where they are, `of_skin`: how much a place is skin, `kind`: what is on it.
pub(super) fn under(p: &Picture, there: &Mask, u: f32, kind: Kind, of_skin: &dyn Fn(P) -> f32, at: &dyn Fn(P) -> Where) -> Under {
    let k = (u / 24.0).max(1.0);
    let w = (p.w as f32 / k).ceil() as usize;
    let cells = skin::cells(p, there, k);
    let places: Vec<(usize, Where, f32)> = (0..cells.len()).filter(|i| cells[*i].1 > 0.8).map(|i| { let q = [((i % w) as f32 + 0.5) * k, ((i / w) as f32 + 0.5) * k]; (i, at(q), of_skin(q)) }).collect();
    let looks = |f: &dyn Fn(&(usize, Where, f32)) -> bool| -> Vec<Look> { places.iter().filter(|x| f(x)).map(|x| cells[x.0].0).collect() };
    let mid = |v: &[Look]| -> Look { std::array::from_fn(|n| { let mut w: Vec<f32> = v.iter().map(|c| c[n]).collect(); w.sort_by(f32::total_cmp); w.get(w.len() / 2).copied().unwrap_or(0.0) }) };
    let cheek = looks(&|x| x.1 == Where::Face && x.2 > 0.9);
    let over = { let v = looks(&|x| x.1 == Where::Crown && x.2 < 0.1); if v.len() >= 8 { v } else { looks(&|x| x.1 == Where::Over && x.2 < 0.1) } };
    if cheek.len() < 8 || over.len() < 8 {
        return Under::None;
    }
    let (face, top) = (mid(&cheek), mid(&over));
    let masked = face[0] < face[1];
    let face = if masked { SKIN } else { face };
    let known = |v: &[Look]| { let l = Looks::of(v); let mut o: Vec<f32> = v.iter().map(|c| l.off(c)).collect(); o.sort_by(f32::total_cmp); (o[o.len() * 9 / 10], l) };
    let (most, hat) = known(&over);
    let size = |n: usize| n as f32 * k * k / (u * u);
    let like_hair = |c: &Look| { let (warm, less) = ((c[0] - c[1]) - (face[0] - face[1]), (c[0] + c[1]) - (face[0] + face[1])); (-COLD..WARM).contains(&warm) && less > if masked { -1.5 * GREEN } else { -GREEN } && c[2] < face[2] + LIGHT };
    // (what was taken for skin, and is rough, and of another colour)
    let streaked = |c: &Look| c[3] > face[3] + ROUGH && (masked || (c[0] - face[0]).hypot(c[1] - face[1]) > TINT);
    let shade = |c: &Look| hat.tint(c) < 2.0 && (top[2] - SHADE.0..top[2] + SHADE.1).contains(&c[2]);
    let of_hat = |c: &Look| hat.off(c) < most + 2.0 || shade(c);
    // ---- the same above and beside
    let beside = looks(&|x| matches!(x.1, Where::Side(..)) && x.2 < 0.1 && like_hair(&cells[x.0].0));
    if beside.len() >= 8 {
        let (most_b, own) = known(&beside);
        let share = |v: &[Look], l: &Looks, m: f32| v.iter().filter(|c| l.off(c) < m + 2.0).count() as f32 / v.len().max(1) as f32;
        let chin = looks(&|x| x.1 == Where::Chin);
        let wrapped = places.iter().filter(|x| x.1 == Where::Chin && x.2 < 0.5 && hat.off(&cells[x.0].0) < most + 2.0).count() as f32 / chin.len().max(1) as f32;
        let (a, b, c, r) = (share(&beside, &hat, most), share(&over, &own, most_b), wrapped, mid(&beside)[3] - face[3]);
        if !kind.plain && size(beside.len()) > BARE.0 && a > BARE.1 && b > BARE.2 && c < BARE.3 && r > BARE.4 {
            return Under::Bare;
        }
        if a > SAME || c > ROUND {
            return Under::None;
        }
    }
    // ---- what hangs from below it
    let may = |x: &(usize, Where, f32)| like_hair(&cells[x.0].0) && (x.2 < 0.1 || streaked(&cells[x.0].0));
    let mut down = vec![f32::NAN; cells.len()];
    for x in &places {
        if let (_, Where::Side(d, _), _) = x && may(x) && !of_hat(&cells[x.0].0) {
            down[x.0] = *d
        }
    }
    let (mut sure, mut bare) = (vec![false; cells.len()], vec![false; cells.len()]);
    let mut n = 0;
    // (over the gaps between its strands)
    let beside_one = |i: usize| [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w].iter().any(|j| down.get(*j).is_some_and(|d| !d.is_nan()));
    for v in super::hair::pieces(w, cells.len() / w, &|i| !down[i].is_nan() || beside_one(i)) {
        let v: Vec<usize> = v.into_iter().filter(|i| !down[*i].is_nan()).collect();
        let (a, b) = v.iter().fold((f32::MAX, f32::MIN), |m, i| (m.0.min(down[*i]), m.1.max(down[*i])));
        if size(v.len()) > SHOWS && a < HANGS.0 && b > if kind.brim { LONG } else { HANGS.1 } {
            n += v.len();
            v.into_iter().for_each(|i| sure[i] = true)
        }
    }
    let on_side = |s: bool| places.iter().any(|x| sure[x.0] && matches!(x.1, Where::Side(_, r) if r == s));
    if n == 0 || kind.brim && !(on_side(false) && on_side(true)) {
        return Under::None;
    }
    let mut taken = 0;
    for x in places.iter().filter(|x| x.2 > 0.1 && (sure[x.0] || x.1 == Where::Low && may(x))) {
        bare[x.0] = true;
        taken += 1
    }
    Under::Hair(Shows { sure, bare, k, w, taken: size(taken) > SHOWS })
}
