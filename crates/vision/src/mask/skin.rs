//! What of somebody is skin: the colours of their cheeks and nose are known, and so are those at the rim of their head and of what they wear; which of the rest goes with
//! which is the smallest cut through the picture (Rother, Kolmogorov, Blake, "GrabCut", SIGGRAPH 2004), so that a forehead ends where the hair begins and not where a
//! forehead usually ends.
use super::Mask;
use super::parts::{P, smooth};
use crate::frames::Picture;
use crate::heal::cut::Cut;
use rayon::prelude::*;

/// A place: two of its colour, its light, and how rough it is (hair is streaked, skin is not).
pub(crate) type Look = [f32; 4];
const N: usize = 4;
/// What the light and the roughness count for against colour, and the least spread of each.
const SPREAD: Look = [0.010, 0.010, 0.10, 0.22];

/// Looks of something: a few of them, each with its spread and its share.
pub(crate) struct Looks {
    v: Vec<(Look, Look, f32)>,
    /// It shines: what is lighter of the same colour belongs to it.
    shines: bool,
}
impl Looks {
    pub(crate) fn of(v: &[Look]) -> Looks {
        // (the darkest, the lightest and those between begin)
        let mut by: Vec<&Look> = v.iter().collect();
        by.sort_by(|a, b| a[2].total_cmp(&b[2]));
        let k = (v.len() / 12).clamp(1, 5);
        let mut mid: Vec<Look> = (0..k).map(|i| *by[(2 * i + 1) * by.len() / (2 * k)]).collect();
        let near = |mid: &[Look], c: &Look| (0..mid.len()).min_by(|a, b| { let d = |i: usize| (0..N).map(|n| ((c[n] - mid[i][n]) / SPREAD[n]).powi(2)).sum::<f32>(); d(*a).total_cmp(&d(*b)) }).unwrap_or(0);
        let mut own: Vec<usize> = vec![0; v.len()];
        for _ in 0..6 {
            v.iter().zip(&mut own).for_each(|(c, o)| *o = near(&mid, c));
            for (i, m) in mid.iter_mut().enumerate() {
                let n = own.iter().filter(|o| **o == i).count() as f32;
                if n > 0.0 {
                    *m = std::array::from_fn(|k| v.iter().zip(&own).filter(|x| *x.1 == i).map(|x| x.0[k]).sum::<f32>() / n)
                }
            }
        }
        let all = v.len() as f32;
        let v = mid
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let n = own.iter().filter(|o| **o == i).count() as f32;
                let s = std::array::from_fn(|k| (v.iter().zip(&own).filter(|x| *x.1 == i).map(|x| (x.0[k] - m[k]).powi(2)).sum::<f32>() / n.max(1.0)).sqrt().hypot(SPREAD[k]));
                (n > 0.0).then_some((*m, s, n / all))
            })
            .collect();
        Looks { v, shines: false }
    }
    fn of_skin(v: &[Look]) -> Looks {
        Looks { shines: true, ..Looks::of(v) }
    }
    /// How far its colour is from all of them, whatever its light.
    pub(super) fn tint(&self, c: &Look) -> f32 {
        self.v.iter().map(|(m, s, _)| ((c[0] - m[0]) / s[0]).hypot((c[1] - m[1]) / s[1])).fold(f32::MAX, f32::min)
    }
    /// How unlike a place is to all of them.
    pub(crate) fn off(&self, c: &Look) -> f32 {
        let far = |m: &Look, s: &Look, k: usize| (c[k] - m[k]) / if self.shines && k == 2 && c[k] > m[k] { s[k] * 3.0 } else { s[k] };
        self.v.iter().map(|(m, s, w)| (0..N).map(|k| 0.5 * far(m, s, k).powi(2) + (s[k] / SPREAD[k]).ln()).sum::<f32>() - w.ln()).fold(f32::MAX, f32::min)
    }
}
/// What is known of a place of somebody before it is looked at.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Known {
    Skin,
    /// The rim of the head: hair, if there is any, or a hat.
    Head,
    Worn,
    /// Beside the face, where ears are: in their own shade, and skin rather than hair (to the right, or the left).
    Ear(bool),
    /// Above the face and beside it, where hair is if there is any: no shade of the face goes on into it; what it is, its colour says.
    Crown,
    /// Nobody knows: of the head, or below it.
    Above,
    /// The same over the brows, where hair may hang.
    Fringe,
    /// Beside the head, as far down as the chin: behind the ears.
    Beside,
    /// The same below the ears, beside the jaw (to the right, or the left): hair that is long hangs there.
    Jaw(bool),
    /// Under the chin, in its shade.
    Throat,
    Below,
    /// As `Beside`, below the jaw, and as `Below`, beside the throat: where the shade of a jaw falls.
    Under,
    Neck,
    /// It was looked at before, from nearer by.
    Is(bool),
}
/// How much rougher than most of a cheek what is no skin for sure is (of its logarithm).
const ROUGHER: f32 = 0.7;
/// How much rougher than it what is above a face is hair, and not a bald head: from where on it may be, and where it surely is.
const STREAKED: (f32, f32) = (0.35, 0.75);
/// How near to the colours of the cheeks, in their spreads, how much is where an ear is seen beside long hair.
const EAR: (f32, f32) = (0.6, 0.12);
/// How much lighter than the light of it, the same: hair with a window behind it.
const BRIGHT: (f32, f32) = (0.55, 0.9);
/// How far from their colours what is beside long hair may be, and from where on it is hair.
const LIKE: (f32, f32) = (1.2, 2.2);
/// How much farther above a face: a temple in the light is.
const ABOVE: f32 = 0.6;
/// How light hair is at the least that can be told from the dark (of its logarithm).
const BLACK: f32 = -2.25;
/// How much hair hangs beside a jaw that is long, in squares of the distance of the eyes, and which share of all that is there it is.
const HANGS: f32 = 0.2;
const SHARE: f32 = 0.75;
/// How much of somebody is beside their jaw, on each side and on both, that is more than a neck.
const BOTH: (f32, f32) = (0.07, 0.18);
/// How much of what is black is beside a jaw, on one side of it, where black hair hangs.
const BLACKS: f32 = 0.06;
/// How far above where it ends its shade may begin, in distances of the eyes.
const EDGE: f32 = 0.4;
/// How rough the shade below a jaw may be: from that of skin on to that of hair.
const SHADE: f32 = 0.75;
/// What is so much less like skin than most of it is like nothing that is known.
const NONE: f32 = 7.0;
/// How far colours may be from those of skin, in their spreads, whatever the light.
const TINT: f32 = 4.5;
/// The same of a hand, all of it together.
const HAND: f32 = 2.2;
/// The same of an arm beside a hand; and how far from it that begins, in distances of the eyes.
const ARM: f32 = 3.8;
const WRIST: f32 = 0.45;
/// How much of it is seen at the least, in squares of that: less may be the cuff of a sleeve.
const FOREARM: f32 = 0.8;
/// How far from skin above and below the line of shade under a jaw lies, in distances of the eyes.
const JAW: f32 = 0.1;
/// How narrow the rim of a bald head is (half of it), in distances of the eyes, and how much of all that is above a face is skin then.
const RIM: f32 = 0.1;
const BARE: f32 = 0.87;
/// How large the shade below it is at the most, in squares of it.
const JAWS: f32 = 0.5;
/// How far below the rest of a neck what a chain parts from it begins, in distances of the eyes.
const NECK: f32 = 0.25;
/// The places of a picture, `k` pixels wide: how each looks, how much of it is somebody, and its colour.
pub(super) fn cells(p: &Picture, there: &Mask, k: f32) -> Vec<(Look, f32, [f32; 3])> {
    let (pw, ph) = (p.w as usize, p.h as usize);
    let (w, h) = ((pw as f32 / k).ceil() as usize, (ph as f32 / k).ceil() as usize);
    let px = |x: usize, y: usize| { let o = (y.min(ph - 1) * pw + x.min(pw - 1)) * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]].map(|v| v as f32 / 255.0) };
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x0, y0) = (((i % w) as f32 * k) as usize, ((i / w) as f32 * k) as usize);
            let n = k.ceil() as usize;
            // (how rough it is, of three pixels at the least: so are the faces of people far away)
            let wide = n.max(3);
            let (mut c, mut l, mut l2, mut a) = ([0f32; 3], 0f32, 0f32, 0f32);
            for y in y0..y0 + wide {
                for x in x0..x0 + wide {
                    let v = px(x, y);
                    let y1 = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
                    l += y1;
                    l2 += y1 * y1;
                    if y < y0 + n && x < x0 + n {
                        (0..3).for_each(|k| c[k] += v[k]);
                        a += there.v[y.min(ph - 1) * pw + x.min(pw - 1)] as f32 / 255.0
                    }
                }
            }
            let (m, r) = ((n * n) as f32, (wide * wide) as f32);
            let (c, l, l2) = (c.map(|v| v / m), l / r, l2 / r);
            let s = (c[0] + c[1] + c[2]).max(0.05);
            let rough = (l2 - l * l).max(0.0).sqrt() / (l + 0.04);
            let light = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            ([c[0] / s, c[2] / s, (light + 0.03).ln(), (rough + 0.01).ln()], a / m, c)
        })
        .collect()
}
/// Skin of somebody in a part of a picture, 0 to 1 at every pixel, and whether long hair hangs beside their jaw. `there`: where they are.
/// `rest`: it is of the face, and no skin (eyes, brows, lips): it goes with the skin around it and says nothing of its colour. `unit`: pixels between the eyes.
/// `still`: of a photo (in film what is so fine would come and go).
pub(super) fn skin(p: &Picture, there: &Mask, unit: f32, still: bool, known: &(dyn Fn(P) -> Known + Sync), rest: &(dyn Fn(P) -> bool + Sync)) -> (Vec<f32>, bool) {
    let (pw, ph) = (p.w as usize, p.h as usize);
    // so fine that an ear is a few places wide, and not more of them than are parted soon
    let k = (unit / 28.0).max(((pw * ph) as f32 / 60_000.0).sqrt()).max(1.0);
    let (w, h) = ((pw as f32 / k).ceil() as usize, (ph as f32 / k).ceil() as usize);
    let at = |i: usize| [((i % w) as f32 + 0.5) * k, ((i / w) as f32 + 0.5) * k];
    let px = |x: usize, y: usize| { let o = (y.min(ph - 1) * pw + x.min(pw - 1)) * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]].map(|v| v as f32 / 255.0) };
    let cells = cells(p, there, k);
    let on: Vec<bool> = cells.iter().map(|c| c.1 > 0.5).collect();
    let mut no = vec![u32::MAX; w * h];
    let list: Vec<usize> = (0..w * h).filter(|i| on[*i]).collect();
    list.iter().enumerate().for_each(|(n, i)| no[*i] = n as u32);
    let says: Vec<(Known, bool)> = list.par_iter().map(|i| (known(at(*i)), rest(at(*i)))).collect();
    // (how rough it is on the smoothest side of every place: where hair begins the skin before it is smooth still)
    let calm: Vec<f32> = list
        .par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            [(0, 0), (-2, 0), (0, -2), (-2, -2)]
                .iter()
                .map(|(a, b)| {
                    let (mut s, mut n) = (0f32, 0f32);
                    for (u, v) in (0..3).flat_map(|d| (0..3).map(move |c| (x + a + c, y + b + d))).filter(|(u, v)| *u >= 0 && *v >= 0 && *u < w as i32 && *v < h as i32) {
                        let j = v as usize * w + u as usize;
                        if no[j] != u32::MAX && !says[no[j] as usize].1 {
                            s += cells[j].0[3];
                            n += 1.0
                        }
                    }
                    if n > 4.0 { s / n } else { f32::MAX }
                })
                .fold(f32::MAX, f32::min)
        })
        .collect();
    // (and all around it: one streak of hair may lie smooth, and one pore of skin is none)
    let mut cells = cells;
    let around = {
        let rough: Vec<f32> = list
            .par_iter()
            .map(|i| {
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                let (mut s, mut n) = (0f32, 0f32);
                for b in -2..=2 {
                    for a in -2..=2 {
                        let (u, v) = (x + a, y + b);
                        if u >= 0 && v >= 0 && u < w as i32 && v < h as i32 {
                            let j = v as usize * w + u as usize;
                            if no[j] != u32::MAX && !says[no[j] as usize].1 {
                                s += cells[j].0[3];
                                n += 1.0
                            }
                        }
                    }
                }
                if n > 0.0 { s / n } else { cells[*i].0[3] }
            })
            .collect();
        // (an ear is full of edges)
        list.iter().zip(&rough).zip(&says).for_each(|((i, r), s)| cells[*i].0[3] = if matches!(s.0, Known::Ear(_)) { r.min(cells[*i].0[3]) } else { *r });
        rough
    };
    let of = |n: usize| &cells[list[n]].0;
    let all: Vec<Look> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false)).map(|n| *of(n)).collect();
    let deep = all.iter().map(|c| c[2]).fold(f32::MAX, f32::min);
    // (a moustache lies where skin is thought to be sure, and is rough: what is as rough is not sure)
    let mut says = says;
    let plain = {
        let mut v: Vec<f32> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false)).map(|n| of(n)[3]).collect();
        v.sort_by(f32::total_cmp);
        let m = v.get(v.len() / 3).copied().unwrap_or(f32::MAX);
        let rough: Vec<usize> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false) && of(*n)[3] > m + ROUGHER).collect();
        rough.into_iter().for_each(|n| says[n].0 = Known::Above);
        m
    };
    let says = says;
    let bright = { let mut v: Vec<f32> = all.iter().map(|c| c[2]).collect(); v.sort_by(f32::total_cmp); v.get(v.len() * 9 / 10).copied().unwrap_or(0.0) };
    let sure: Vec<Look> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false)).map(|n| *of(n)).collect();
    if sure.len() < 12 {
        return (vec![0.0; pw * ph], false);
    }
    let first = Looks::of_skin(&sure);
    // (with the shades beside a nose, which are rough for their edges: where a face has others)
    let every = Looks::of_skin(&all);
    // what they are not is asked again: the rim of a bald head is skin
    // (most of them, the edges of the nose as well as far as they are not much less like it)
    let most = |v: &[Look]| { let mut v: Vec<f32> = v.iter().map(|c| first.off(c)).collect(); v.sort_by(f32::total_cmp); v[v.len() * 9 / 10] };
    let usual = most(&all).min(most(&sure) + 3.0);
    let seeds = |k: fn(Known) -> bool| (0..list.len()).filter(|n| k(says[*n].0) && first.off(of(*n)) > usual + 2.5).map(|n| *of(n)).collect::<Vec<Look>>();
    let (head, worn) = (seeds(|k| matches!(k, Known::Head | Known::Is(false))), seeds(|k| k == Known::Worn));
    let others = |a: &[Look], b: &[Look]| -> Vec<Looks> { [a, b].into_iter().filter(|v| v.len() >= 8).map(Looks::of).collect() };
    let mut not = others(&head, &worn);
    // long hair hangs before the ears: where what is beside the jaw is like the hair above, and neither like skin nor like clothes, nothing is thought to be an ear
    // (nor on the other side, as far as somebody is seen there)
    let (long, hangs, hairy) = {
        let of_hair: Vec<Look> = (0..list.len()).filter(|n| matches!(says[*n].0, Known::Head | Known::Crown) && first.off(of(*n)) > usual + 2.5).map(|n| *of(n)).collect();
        let beside = |s: bool, f: &dyn Fn(usize) -> bool| (0..list.len()).filter(|n| says[*n] == (Known::Jaw(s), false) && f(*n)).count() as f32 * k * k / (unit * unit);
        // (beside black hair what is black may be anything)
        let light = { let mut v: Vec<f32> = of_hair.iter().map(|c| c[2]).collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied().unwrap_or(f32::MIN) };
        let rough = { let mut v: Vec<f32> = of_hair.iter().map(|c| c[3]).collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied() };
        // (how rough it is; and that some of it that is black may hang beside the jaw)
        let hairy = (rough, of_hair.len() >= 8 && light < BLACK && [false, true].iter().any(|s| beside(*s, &|n| first.off(of(n)) > usual + 2.5 && of(n)[2] < BLACK + 0.5) > BLACKS));
        if of_hair.len() < 8 || light < BLACK {
            (false, [false; 2], hairy)
        } else {
            let hair = Looks::of(&of_hair);
            let most = { let mut v: Vec<f32> = of_hair.iter().map(|c| hair.off(c)).collect(); v.sort_by(f32::total_cmp); v[v.len() * 9 / 10] };
            // (hair may be so long that it lies where clothes are thought to be)
            let bare: Vec<Look> = worn.iter().filter(|c| hair.off(c) > most + 2.0).copied().collect();
            let clothes = if bare.len() * 3 > worn.len() { &bare } else { &worn };
            let clothes = (clothes.len() >= 8).then(|| Looks::of(clothes));
            let long = [false, true].map(|s| beside(s, &|n| first.off(of(n)) > usual + 2.5 && clothes.as_ref().is_none_or(|w| hair.off(of(n)) < w.off(of(n)))));
            let all = [false, true].map(|s| beside(s, &|_| true));
            // (or on both sides of it something is that nobody wears: no neck is as wide)
            let wide = [false, true].map(|s| beside(s, &|n| clothes.as_ref().is_none_or(|w| w.off(of(n)) > first.off(of(n)).min(hair.off(of(n))))));
            let hangs = (0..2).any(|s| long[s] > HANGS && long[s] > all[s] * SHARE) || wide.iter().all(|v| *v > BOTH.0) && wide[0] + wide[1] > BOTH.1;
            // (an ear that is seen beside hair has the colour of the cheeks)
            let bare = [false, true].map(|s| { let (c, n) = (0..list.len()).filter(|n| says[*n].0 == Known::Ear(s)).fold((0, 0), |a, n| (a.0 + (first.tint(of(n)) < EAR.0) as usize, a.1 + 1)); c as f32 >= EAR.1 * n as f32 });
            (hangs, [0, 1].map(|s| hangs && all[s] > HANGS * 0.5 && !bare[s]), hairy)
        }
    };
    let ear = |n: usize| matches!(says[n].0, Known::Ear(s) if !hangs[s as usize]);
    // (beside long hair, above it and below only what has the colours of the cheeks is skin)
    let hair_there = |n: usize| {
        long && match says[n].0 {
            Known::Beside | Known::Under | Known::Jaw(_) | Known::Crown | Known::Head | Known::Fringe | Known::Below | Known::Neck | Known::Worn => true,
            Known::Ear(_) => !ear(n),
            _ => false,
        }
    };
    let shade = |n: usize| matches!(says[n].0, Known::Above | Known::Fringe | Known::Throat) || ear(n);
    let tint = |n: usize| { let t = first.tint(of(n)); if shade(n) { t.min(every.tint(of(n))) } else { t } };
    // (below a jaw, where no hair hangs, and no beard: those are rough)
    let smooth_shade = plain + SHADE * (hairy.0.unwrap_or(plain + 1.2) - plain).max(0.0);
    let dark = { let mut v: Vec<f32> = all.iter().map(|c| c[2]).collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 10).copied().unwrap_or(f32::MIN) };
    let below = |n: usize| matches!(says[n].0, Known::Throat | Known::Under | Known::Neck);
    let shaded = |n: usize| still && !long && !hairy.1 && of(n)[2] < dark && calm[n].min(of(n)[3]) < smooth_shade && tint(n) < TINT;
    let dusk = |n: usize| below(n) && shaded(n);
    let mut cloth = (worn.len() >= 8).then(|| Looks::of(&worn));
    let near: Vec<[u32; 4]> = list.iter().map(|i| { let (x, y) = (i % w, i / w); [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i - 1), (y + 1 < h).then_some(i + w), (y > 0).then(|| i - w)].map(|n| n.map_or(u32::MAX, |n| no[n])) }).collect();
    let mut is: Vec<bool>;
    if not.is_empty() {
        is = (0..list.len()).map(|n| says[n].1 || first.off(of(n)) < usual + 6.0).collect()
    } else {
        let mut own = Looks::of_skin(&sure);
        let step = |a: usize, b: usize| (0..3).map(|c| (cells[a].2[c] - cells[b].2[c]).powi(2)).sum::<f32>();
        let pairs = || (0..list.len()).flat_map(|n| [0usize, 2].map(|d| (n, d))).filter(|(n, d)| near[*n][*d] != u32::MAX);
        let (mut sum, mut count) = (0.0, 0.0);
        pairs().for_each(|(n, d)| { sum += step(list[n], list[near[n][d] as usize]); count += 1.0 });
        let beta = 0.5 / (sum / f32::max(count, 1.0)).max(1e-6);
        is = vec![false; list.len()];
        for turn in 0..5 {
            let mut c = Cut::new(near.clone());
            for n in 0..list.len() {
                // (above 0: it is rather none)
                let look = { let mut c = *of(n); if matches!(says[n].0, Known::Ear(_)) && !ear(n) { c[3] = around[n] } c };
                let off = |l: &[Looks]| l.iter().map(|l| l.off(&look)).fold(f32::MAX, f32::min);
                let v = match says[n] {
                    (_, true) | (Known::Skin | Known::Is(true), _) => -60.0,
                    (Known::Is(false), _) => 60.0,
                    (Known::Head, _) if first.off(of(n)) > usual + 2.5 => 60.0,
                    // (what has none of the colours of skin is none, whatever else it is like)
                    _ if tint(n) > TINT => 8.0,
                    // (what is like nothing known is none, unless it lies where a face has shades)
                    _ => if shade(n) { own.off(&look).min(every.off(&look)) - off(&not) } else { own.off(&look) - off(&not).min(usual + NONE) }.clamp(-8.0, 8.0) - if ear(n) { 3.5 } else { 0.0 } + if hair_there(n) { 8.0 * { let more = if matches!(says[n].0, Known::Crown | Known::Head | Known::Fringe) { ABOVE } else { 0.0 }; smooth(LIKE.0 + more, LIKE.1 + more, first.tint(&look)) }.max(if matches!(says[n].0, Known::Beside | Known::Under | Known::Jaw(_)) { smooth(STREAKED.1, STREAKED.1 + 0.4, calm[n].min(look[3]) - plain) } else { 0.0 }) } else { 0.0 } + if matches!(says[n].0, Known::Crown | Known::Head) { 8.0 * (smooth(STREAKED.0, STREAKED.1, calm[n].min(look[3]) - plain) * smooth(0.4, 0.8, first.tint(&look))).max(smooth(BRIGHT.0, BRIGHT.1, look[2] - bright)) } else { 0.0 },
                };
                c.cost(n, v)
            }
            pairs().for_each(|(n, d)| {
                let e = 1.0 + 9.0 * (-beta * step(list[n], list[near[n][d] as usize])).exp();
                c.pair(n, d, e, e)
            });
            let now = c.solve();
            let same = now == is;
            is = now;
            if same || turn == 4 {
                break;
            }
            // (what it is now thought to be, as far as it is not too far from what was sure)
            let part = |f: &dyn Fn(usize) -> bool| (0..list.len()).filter(|n| !says[*n].1 && f(*n)).map(|n| *of(n)).collect::<Vec<_>>();
            let skin = part(&|n| is[n] && first.off(of(n)) < usual + 8.0);
            // (what is dark beside a face or under its chin says nothing of hair and clothes: it may be its shade)
            let hair = |n: usize| matches!(says[n].0, Known::Head | Known::Crown | Known::Is(false)) && first.off(of(n)) > usual + 2.5;
            let wear = part(&|n| !is[n] && (says[n].0 == Known::Worn || matches!(says[n].0, Known::Below | Known::Neck) && tint(n) > TINT * 0.8));
            let more = others(&part(&|n| !is[n] && hair(n)), &wear);
            cloth = (wear.len() >= 8).then(|| Looks::of(&wear)).or(cloth);
            if skin.len() < 12 || more.is_empty() {
                break;
            }
            (own, not) = (Looks::of_skin(&skin), more)
        }
        // the shade of a jaw is as dark as hair: but where no hair hangs it is skin, or something that is worn
        if let Some(cloth) = cloth.as_ref().filter(|_| (0..list.len()).any(|n| dusk(n) && !is[n])) {
            // (and as far up from there as the edge of a jaw is)
            let reach = (EDGE * unit / k).round() as usize;
            let mut low = vec![false; w * h];
            for i in (0..list.len()).filter(|n| below(*n)).map(|n| list[n]) {
                (0..=reach).filter(|r| i >= r * w).for_each(|r| low[i - r * w] = true)
            }
            let dusk = |n: usize| dusk(n) || low[list[n]] && says[n].0 == Known::Above && shaded(n);
            let mut c = Cut::new(near.clone());
            for n in 0..list.len() {
                c.cost(n, if is[n] { -60.0 } else if dusk(n) { (own.off(of(n)).min(every.off(of(n))) - cloth.off(of(n))).clamp(-8.0, 8.0) } else { 60.0 })
            }
            pairs().for_each(|(n, d)| {
                let e = 1.0 + 9.0 * (-beta * step(list[n], list[near[n][d] as usize])).exp();
                c.pair(n, d, e, e)
            });
            is = c.solve()
        }
    }
    // skin goes on where its light changes by little at a time: the cheek in the shade, whose light is of another colour (a blue window, a green shirt beside it),
    // hangs together with the one in the light by a soft slope; hair, clothes and what is behind begin at an edge, are rough, or darker than any shade of a face
    let light = |a: usize| 0.2126 * cells[a].2[0] + 0.7152 * cells[a].2[1] + 0.0722 * cells[a].2[2];
    // (as a share of the light there: a step in the dark is no smaller than the same in the light)
    let change = |a: usize, b: usize| (0..3).map(|c| (cells[a].2[c] - cells[b].2[c]).powi(2)).sum::<f32>().sqrt() / (0.5 * (light(a) + light(b)) + 0.04);
    let soft = {
        let rough = |n: usize| of(n)[3];
        let sure: Vec<usize> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false)).collect();
        let quantile = |mut v: Vec<f32>, q: usize| { v.sort_by(f32::total_cmp); v.get(v.len() * q / 10).copied() };
        let smooth_skin = quantile(sure.iter().map(|n| rough(*n)).collect(), 9).unwrap_or(f32::MAX);
        let lightest = quantile(sure.iter().map(|n| -of(*n)[2]).collect(), 0).map_or(0.0, |v| -v);
        let darkest = deep;
        // (and its colour: a shade turns it slowly, where grey or brown hair begins it turns at once)
        let hue = |a: usize, b: usize| (of(a)[0] - of(b)[0]).hypot(of(a)[1] - of(b)[1]);
        let inside: Vec<(usize, usize)> = (0..list.len()).filter(|n| is[*n]).flat_map(|n| [0usize, 2].map(|d| (n, d))).filter(|(n, d)| near[*n][*d] != u32::MAX && is[near[*n][*d] as usize]).map(|(n, d)| (n, near[n][d] as usize)).collect();
        let soft = quantile(inside.iter().map(|(a, b)| change(list[*a], list[*b])).collect(), 7).unwrap_or(0.0).max(0.01) * 1.5;
        let soft_hue = quantile(inside.iter().map(|(a, b)| hue(*a, *b)).collect(), 7).unwrap_or(0.0).max(0.002) * 1.5;
        // (where clothes are sure to be, a neck may still go on in the shade: as little of another colour as below the chin)
        let may = |n: usize| {
            let far = if hair_there(n) { LIKE.0 } else if matches!(says[n].0, Known::Below | Known::Neck | Known::Throat | Known::Worn | Known::Beside | Known::Under | Known::Jaw(_)) { TINT * 0.8 } else { TINT * 2.0 };
            !says[n].1 && !matches!(says[n].0, Known::Head | Known::Crown | Known::Is(_)) && (ear(n) || !matches!(says[n].0, Known::Ear(_))) && rough(n) <= smooth_skin + 0.15 && tint(n) < far && (darkest - 0.8..lightest + 0.3).contains(&of(n)[2])
        };
        // (what has the colour that most of the clothes have is worn, however softly the neck goes over into it)
        let clothes = (worn.len() >= 8).then(|| [0, 1].map(|k| { let m = quantile(worn.iter().map(|c| c[k]).collect(), 5).unwrap_or(0.0); (m, (quantile(worn.iter().map(|c| (c[k] - m).abs()).collect(), 5).unwrap_or(0.0) * 1.5).clamp(0.01, 0.02)) }));
        let is_worn = |n: usize| clothes.is_some_and(|m| ((of(n)[0] - m[0].0) / m[0].1).hypot((of(n)[1] - m[1].0) / m[1].1) < first.tint(of(n)).min(2.0));
        let may = |n: usize| may(n) && !(matches!(says[n].0, Known::Below | Known::Neck | Known::Worn | Known::Beside | Known::Under | Known::Jaw(_)) && is_worn(n));
        let mut todo: Vec<usize> = (0..list.len()).filter(|n| is[*n]).collect();
        while let Some(n) = todo.pop() {
            for q in near[n].iter().filter(|q| **q != u32::MAX).map(|q| *q as usize) {
                if !is[q] && may(q) && change(list[n], list[q]) < soft && hue(n, q) < soft_hue {
                    is[q] = true;
                    todo.push(q)
                }
            }
        }
        // (how much two places side by side may differ that both are of skin)
        soft
    };
    // what hangs together
    let pieces = |is: &[bool], want: bool| -> Vec<Vec<usize>> {
        let (mut seen, mut out) = (vec![false; list.len()], vec![]);
        for i in 0..list.len() {
            if seen[i] || is[i] != want {
                continue;
            }
            seen[i] = true;
            let (mut todo, mut all) = (vec![i], vec![]);
            while let Some(n) = todo.pop() {
                all.push(n);
                for q in near[n].iter().filter(|q| **q != u32::MAX).map(|q| *q as usize) {
                    if is[q] == want && !seen[q] {
                        seen[q] = true;
                        todo.push(q)
                    }
                }
            }
            out.push(all)
        }
        out
    };
    let size = |v: &[usize]| v.len() as f32 * k * k / (unit * unit);
    // between the jaw and the neck lies a line of shade, as dark as hair and as hard as its edge: what is so narrow there, with skin above and below, is skin
    {
        let reach = (JAW * unit / k).ceil() as i32;
        // (whether one of the places from it in a direction is as asked)
        let has = |n: usize, (a, b): (i32, i32), f: &dyn Fn(usize) -> bool| {
            let (x, y) = ((list[n] % w) as i32, (list[n] / w) as i32);
            (1..=reach).any(|r| { let (u, v) = (x + a * r, y + b * r); u >= 0 && v >= 0 && u < w as i32 && v < h as i32 && { let q = no[v as usize * w + u as usize]; q != u32::MAX && f(q as usize) } })
        };
        const WAYS: [(i32, i32); 3] = [(0, 1), (1, 1), (1, -1)];
        let (skin, low) = (|n: usize| is[n], |n: usize| matches!(says[n].0, Known::Throat | Known::Below | Known::Neck));
        let under = |n: usize| says[n].0 == Known::Throat || matches!(says[n].0, Known::Above | Known::Fringe | Known::Beside | Known::Under | Known::Jaw(_)) && WAYS.iter().any(|d| has(n, *d, &low) || has(n, (-d.0, -d.1), &low));
        let between: Vec<usize> = (0..list.len()).filter(|n| !is[*n] && !says[*n].1 && tint(*n) < TINT * 2.0 && under(*n) && WAYS.iter().any(|d| has(*n, *d, &skin) && has(*n, (-d.0, -d.1), &skin))).collect();
        between.into_iter().for_each(|n| is[n] = true)
    }
    // a small place that is lighter than all the rest, and mostly within skin, is where it shines
    {
        let mut v: Vec<f32> = sure.iter().map(|c| c[2]).collect();
        v.sort_by(f32::total_cmp);
        let top = v[v.len() * 9 / 10];
        let shines: Vec<bool> = (0..list.len()).map(|n| !is[n] && of(n)[2] > top && matches!(says[n].0, Known::Above | Known::Fringe | Known::Crown | Known::Ear(_))).collect();
        for v in pieces(&shines, true).into_iter().filter(|v| size(v) < 0.2) {
            let (mut all, mut skin) = (0, 0);
            for q in v.iter().flat_map(|n| near[*n]).filter(|q| *q == u32::MAX || !shines[*q as usize]) {
                all += 1;
                skin += (q != u32::MAX && is[q as usize]) as usize
            }
            if skin * 2 > all {
                v.iter().for_each(|n| is[*n] = true)
            }
        }
    }
    // a small dark place in the skin of a head is a shade of it: the inside of an ear
    let calm_at = calm;
    for v in pieces(&is, false) {
        let of_head = v.iter().all(|n| matches!(says[*n].0, Known::Ear(_) | Known::Above | Known::Fringe | Known::Beside | Known::Under | Known::Jaw(_) | Known::Skin));
        // (and one anywhere in skin without an edge around it: light of another colour falls there, from a shirt or a lamp)
        // (what lies beyond the part that is looked at may be skin)
        let beyond = |n: usize, d: usize| { let (x, y) = (list[n] % w, list[n] / w); [x + 1 == w, x == 0, y + 1 == h, y == 0][d] };
        let rim = || v.iter().flat_map(|n| (0..4).map(move |d| (*n, d))).filter(|x| !beyond(x.0, x.1)).map(|(n, d)| (n, near[n][d])).filter(|x| x.1 == u32::MAX || is[x.1 as usize]);
        let inside = || !v.iter().any(|n| matches!(says[*n].0, Known::Head | Known::Crown | Known::Is(_)) && size(&v) > 0.02) && rim().all(|x| x.1 != u32::MAX);
        let calm = || { let (s, c) = rim().fold((0.0, 0.0), |a, x| (a.0 + change(list[x.0], list[x.1 as usize]), a.1 + 1.0)); s < c * soft * 2.0 };
        // (and what is left below a jaw with skin all around it: no hair hangs there, and a beard is rough)
        let jaw = || {
            let some = |f: &dyn Fn(usize) -> bool| v.iter().filter(|n| f(**n)).count() as f32 / v.len() as f32;
            still && !long && v.iter().all(|n| matches!(says[*n].0, Known::Above | Known::Under | Known::Jaw(_) | Known::Throat | Known::Neck | Known::Beside)) && some(&|n| matches!(says[n].0, Known::Under | Known::Throat | Known::Neck)) > 0.25 && some(&|n| calm_at[n].min(of(n)[3]) < smooth_shade) > 0.7 && inside()
        };
        if size(&v) < 0.15 && (of_head || inside() && calm()) || size(&v) < JAWS && jaw() {
            v.iter().for_each(|n| is[*n] = true)
        }
    }
    // above a bald head there is a rim that is none of its skin, where the light behind it falls on it: what is so narrow everywhere is no hair
    if still {
        let above = |n: usize| matches!(says[n].0, Known::Head | Known::Crown | Known::Fringe) && !says[n].1;
        let (all, skin) = (0..list.len()).filter(|n| above(*n)).fold((0, 0), |a, n| (a.0 + 1, a.1 + is[n] as usize));
        let rim: Vec<bool> = (0..w * h).map(|i| no[i] != u32::MAX && above(no[i] as usize) && !is[no[i] as usize]).collect();
        let r = (RIM * unit / k).round() as usize;
        let wide = |x: usize, y: usize| x >= r && y >= r && x + r < w && y + r < h && (y - r..=y + r).all(|b| rim[b * w + x - r..=b * w + x + r].iter().all(|v| *v));
        if skin as f32 > BARE * all as f32 && !(0..w * h).any(|i| rim[i] && wide(i % w, i / w)) {
            (0..w * h).filter(|i| rim[*i]).for_each(|i| is[no[i] as usize] = true)
        }
    }
    // what hangs together with none of the face is a hand or an arm, or something of their colour: a patch, a visor
    let (of_face, apart): (Vec<_>, Vec<_>) = pieces(&is, true).into_iter().partition(|v| v.iter().any(|n| matches!(says[*n].0, Known::Skin | Known::Is(true))));
    // (so near the face that only a chain or the edge of a collar lies between is the neck)
    let beside = |v: &mut dyn Iterator<Item = usize>, is: &[bool], far: f32| {
        let reach = (far * unit / k).ceil() as i32;
        let mut close = vec![false; w * h];
        for i in v.map(|n| list[n]) {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            // (what lies within is marked already)
            if near[no[i] as usize].iter().all(|q| *q != u32::MAX && is[*q as usize]) {
                continue;
            }
            for v in (y - reach).max(0)..=(y + reach).min(h as i32 - 1) {
                (((x - reach).max(0))..=((x + reach).min(w as i32 - 1))).for_each(|u| close[v as usize * w + u as usize] = true)
            }
        }
        close
    };
    let close = beside(&mut of_face.iter().flatten().copied(), &is, NECK);
    let (mut hands, mut arms): (Vec<Vec<usize>>, Vec<Vec<usize>>) = (vec![], vec![]);
    for v in apart {
        let tint = v.iter().map(|n| first.tint(of(*n))).sum::<f32>() / v.len() as f32;
        let neck = v.iter().filter(|n| close[list[**n]]).count() * 10 > v.len() && v.iter().all(|n| matches!(says[*n].0, Known::Below | Known::Neck | Known::Throat | Known::Worn));
        // (a finger is small, and so are the stripes of a flag: those have to be nearer)
        let most = if neck { HAND } else { HAND * (0.55 + 0.45 * ((size(&v) - 0.35) / 0.65).clamp(0.0, 1.0)) };
        // (what is seen of a neck below a beard may be less than a finger, and of an ear behind a lock)
        let least = if v.iter().filter(|n| says[**n].0 == Known::Throat || ear(**n)).count() * 2 > v.len() { 0.01 } else { 0.04 };
        // (above the face there is none but it)
        let above = v.iter().all(|n| matches!(says[*n].0, Known::Head | Known::Crown));
        if size(&v) < least || tint > most || above {
            v.iter().for_each(|n| is[*n] = false);
            if still && size(&v) > FOREARM && tint < ARM && !above {
                arms.push(v)
            }
        } else if size(&v) > 1.0 {
            hands.push(v)
        }
    }
    // (an arm that goes on beyond a watch or a cuff is in another light than the hand)
    if !hands.is_empty() && !arms.is_empty() {
        let close = beside(&mut hands.iter().flatten().copied(), &is, WRIST);
        // (and looks more like skin than like what is worn)
        let like = |v: &[usize]| cloth.as_ref().is_none_or(|c| v.iter().filter(|n| first.off(of(**n)) < c.off(of(**n))).count() * 4 > v.len() * 3);
        arms.iter().filter(|v| v.iter().any(|n| close[list[*n]]) && like(v)).for_each(|v| v.iter().for_each(|n| is[*n] = true))
    }
    // ---- at every pixel: between the two, by the colours that both have right there
    let label = |i: usize| (no[i] != u32::MAX).then(|| is[no[i] as usize]);
    let mean = |want: bool| -> Vec<([f32; 3], f32)> {
        const R: i32 = 4;
        let one = |v: &[([f32; 3], f32)], across: bool| -> Vec<([f32; 3], f32)> {
            (0..w * h)
                .into_par_iter()
                .map(|i| {
                    let (x, y) = ((i % w) as i32, (i / w) as i32);
                    let (mut c, mut n) = ([0f32; 3], 0f32);
                    for r in -R..=R {
                        let (u, q) = if across { (x + r, y) } else { (x, y + r) };
                        if u >= 0 && q >= 0 && u < w as i32 && q < h as i32 {
                            let o = &v[q as usize * w + u as usize];
                            let k = 1.0 - r.abs() as f32 / (R + 1) as f32;
                            (0..3).for_each(|j| c[j] += o.0[j] * k);
                            n += o.1 * k
                        }
                    }
                    (c, n)
                })
                .collect()
        };
        let v: Vec<([f32; 3], f32)> = (0..w * h).map(|i| if label(i) == Some(want) && !(want && says[no[i] as usize].1) { (cells[i].2, 1.0) } else { ([0.0; 3], 0.0) }).collect();
        one(&one(&v, true), false)
    };
    let (skin, none) = (mean(true), mean(false));
    // (where hair and skin look the same the edge is told by the cut alone, in steps: there it is soft)
    let soft: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (mut l, mut m) = (0.0, 0.0);
            for b in -3..=3i32 {
                for a in -3..=3i32 {
                    let (x, y) = ((i % w) as i32 + a, (i / w) as i32 + b);
                    if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && let Some(t) = label(y as usize * w + x as usize) {
                        let g = (-((a * a + b * b) as f32) / 4.5).exp();
                        l += g * t as u8 as f32;
                        m += g
                    }
                }
            }
            if m > 0.0 { l / m } else { 0.0 }
        })
        .collect();
    let v = (0..pw * ph)
        .into_par_iter()
        .map(|i| {
            let a = there.v[i] as f32 / 255.0;
            if a <= 0.02 {
                return 0.0;
            }
            let (x, y) = ((i % pw) as f32 / k, (i / pw) as f32 / k);
            let j = (y as usize).min(h - 1) * w + (x as usize).min(w - 1);
            let (s, n) = (&skin[j], &none[j]);
            // (as far as anybody is there: between places by how near they are)
            let (u, v) = (x - 0.5, y - 0.5);
            let (mut l, mut m, mut e2) = (0.0, 0.0, 0.0);
            for (b, c) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (e, f) = (u.floor() + b as f32, v.floor() + c as f32);
                if e >= 0.0 && f >= 0.0 && (e as usize) < w && (f as usize) < h && let Some(t) = label(f as usize * w + e as usize) {
                    let g = (1.0 - (u - e).abs()) * (1.0 - (v - f).abs());
                    l += g * t as u8 as f32;
                    e2 += g * soft[f as usize * w + e as usize];
                    m += g
                }
            }
            let (l, wide) = if m > 0.0 { (l / m, e2 / m) } else { let t = (s.1 > n.1) as u8 as f32; (t, t) };
            if s.1 < 0.05 || n.1 < 0.05 {
                return a * l;
            }
            let (s, n) = (s.0.map(|v| v / s.1), n.0.map(|v| v / n.1));
            let c = px(i % pw, i / pw);
            let d: [f32; 3] = std::array::from_fn(|k| s[k] - n[k]);
            let far = d.iter().map(|v| v * v).sum::<f32>();
            let t = (0..3).map(|k| (c[k] - n[k]) * d[k]).sum::<f32>() / far.max(1e-6);
            // (where both look alike only the cut says which it is)
            let clear = smooth(0.004, 0.02, far);
            let own = smooth(0.2, 0.8, t * 0.8 + l * 0.2);
            // a pixel may go with the other side near the edge alone, some cells wide: where wisps of hair made cells of skin none, the edge follows the
            // pixels and not the cells
            let edge = 1.0 - (2.0 * wide - 1.0).abs().powi(4);
            let told = l + (own - l) * edge.max(0.0);
            a * (wide + (told - wide) * clear)
        })
        .collect();
    (v, long)
}

#[cfg(test)]
mod tests {
    use super::*;
    const U: f32 = 60.0;
    const CHIN: f32 = 1.95;
    /// A head that is drawn, its eyes at [0, 0] and one apart: what colour a place has (None: nobody is there), and how far it goes up and down.
    fn seen(still: bool, colour: &dyn Fn(P) -> Option<([f32; 3], f32)>) -> impl Fn(f32, f32) -> f32 {
        let (w, h) = (420u32, 480u32);
        let place = |q: P| [(q[0] - 210.0) / U, (q[1] - 150.0) / U];
        let (mut p, mut there) = (Picture { w, h, bgra: vec![255; (w * h * 4) as usize] }, Mask::empty(w, h));
        let mut s = 1u32;
        for i in 0..(w * h) as usize {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            if let Some((c, rough)) = colour(place([(i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5])) {
                let n = ((s >> 16) as f32 / 65535.0 - 0.5) * rough;
                (0..3).for_each(|k| p.bgra[i * 4 + 2 - k] = (c[k] * (1.0 + n)).clamp(0.0, 255.0) as u8);
                there.v[i] = 255
            }
        }
        let known = |q: P| {
            let d = place(q);
            let face = (d[0] / 1.15).hypot((d[1] - 0.4) / 1.55) < 1.0;
            if (0.3..0.8).contains(&d[1]) && d[0].abs() < 0.75 {
                Known::Skin
            } else if d[1] < -0.5 && (d[0] / 1.3).hypot((d[1] - 0.3) / 1.75) > 0.88 {
                Known::Head
            } else if d[1] > CHIN + 0.8 && (1.3..2.6).contains(&d[0].abs()) {
                Known::Worn
            } else if d[1] < -0.2 && !face {
                Known::Crown
            } else if d[1] < CHIN {
                if !face { Known::Beside } else if d[1] < -0.45 { Known::Fringe } else { Known::Above }
            } else if d[1] < CHIN + 0.9 && d[0].abs() < 0.85 {
                Known::Throat
            } else {
                Known::Below
            }
        };
        let v = skin(&p, &there, U, still, &known, &|_| false).0;
        move |a, d| {
            let (x, y) = ((210.0 + a * U) as usize, (150.0 + d * U) as usize);
            (0..49).map(|k| v[(y + k / 7 - 3) * w as usize + x + k % 7 - 3]).sum::<f32>() / 49.0
        }
    }
    const SKIN: [f32; 3] = [205.0, 150.0, 120.0];
    fn body(d: P) -> Option<([f32; 3], f32)> {
        if (d[0] / 1.3).hypot((d[1] - 0.3) / 1.75) < 1.0 {
            Some((SKIN, 0.03))
        } else if d[0].abs() < 0.8 && (1.0..3.0).contains(&d[1]) {
            Some((SKIN.map(|v| v * 0.8), 0.03))
        } else {
            (d[1] > 2.5 && d[0].abs() < 2.9).then_some(([30.0, 60.0, 140.0], 0.1))
        }
    }
    /// The shade of a jaw is of the colour of the hair above, and as dark; but it is smooth, and no hair hangs there.
    #[test]
    fn the_shade_below_a_jaw_is_skin_however_dark() {
        let hair = |d: P| body(d).map(|c| if d[1] < -0.65 { ([46.0, 32.0, 25.0], 0.9) } else { c });
        let shaded = |d: P| hair(d).map(|c| if d[0].abs() < 0.8 && (2.0..2.45).contains(&d[1]) && (d[0] / 1.3).hypot((d[1] - 0.3) / 1.75) > 1.0 { ([48.0, 33.0, 25.0], 0.06) } else { c });
        let (now, film) = (seen(true, &shaded), seen(false, &shaded));
        for (what, a, d, is) in [("cheek", 0.5, 0.5, true), ("neck", 0.0, 2.7, true), ("shade", 0.0, 2.25, true), ("shade", 0.5, 2.25, true), ("hair", 0.0, -1.1, false), ("worn", 1.8, 3.2, false)] {
            println!("{what} {a} {d}: {:.2}, in film {:.2}", now(a, d), film(a, d));
            assert!(if is { now(a, d) > 0.8 } else { now(a, d) < 0.2 }, "{what}: {}", now(a, d))
        }
        // (the rule is what makes it skin)
        assert!(film(0.0, 2.25) < 0.5);
        // what is as dark and streaked is a beard
        let beard = |d: P| shaded(d).map(|c| if c.1 == 0.06 { (c.0, 0.9) } else { c });
        assert!(seen(true, &beard)(0.0, 2.25) < 0.5)
    }
}
