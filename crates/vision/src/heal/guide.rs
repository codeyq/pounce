//! What a hole should show, coarsely: where a kerb goes on, which surface is where. A small network of Pounce's own says it of what is around the hole, and of itself how
//! far it may be off (`tools/guide`). Where nothing stands out there is nothing to say. Where something does, and the patchwork on its own comes to what hardly can be there,
//! it is made again, held to what is said; all that is seen is still taken from the photo.
use super::areas::{Way, differ};
use super::fill::Img;
use crate::net::Net;
use half::f16;
use pn_base::*;
use pn_gpu::{Buf, gpu};
use rayon::prelude::*;

/// Cells that what is said and what is there are the mean of (a standard deviation), and how far beside a place what is said of it may lie.
const SOFT: f32 = 2.0;
const NEAR: i32 = 2;
/// How far the network may be off where it is sure, and where it is not at all.
const SURE: [f32; 2] = [0.05, 0.14];
/// What there has to be in a hole for it to be asked: a step of so much within so many cells on either side, in so much of the hole.
const STEP: f32 = 0.35;
const WITHIN: i32 = 6;
const PART: f32 = 0.03;
/// What hardly can be: so many times as far from what is said as the network may be off; and how much of a hole that has to be, for it to be made as it is said.
const HARDLY: f32 = 3.0;
const SOME: f32 = 0.04;

/// What a hole should show (and around it what is there), and how surely.
#[derive(Clone)]
pub struct Guide {
    px: Img,
    pub sure: Vec<f32>,
    /// The least and the most of each colour nearby.
    lo: Img,
    hi: Img,
}
impl Guide {
    /// `said`: what a hole should show; `sure`: how surely (0..1).
    pub fn new(img: &Img, hole: &[bool], gone: &[bool], said: &[[f32; 3]], sure: Vec<f32>) -> Guide {
        let (w, h) = (img.w as i32, img.h as i32);
        let all = 0..img.px.len();
        let other: Vec<bool> = all.clone().map(|i| gone[i] && !hole[i]).collect();
        let want = blurred(&Img { px: all.clone().map(|i| if hole[i] { said[i] } else { img.px[i] }).collect(), ..*img }, &other, SOFT);
        let have = blurred(img, gone, SOFT);
        let px = Img { px: all.map(|i| if hole[i] { want[i] } else { have[i] }).collect(), ..*img };
        let pass = |v: &Img, dx: i32, dy: i32, f: fn(f32, f32) -> f32| Img { px: (0..w * h).into_par_iter().map(|i| (-NEAR..=NEAR).map(|n| v.at(i % w + n * dx, i / w + n * dy)).reduce(|a, b| [0, 1, 2].map(|c| f(a[c], b[c]))).unwrap_or_default()).collect(), ..*v };
        let (lo, hi) = (pass(&pass(&px, 1, 0, f32::min), 0, 1, f32::min), pass(&pass(&px, 1, 0, f32::max), 0, 1, f32::max));
        Guide { px, sure, lo, hi }
    }
    /// The same, and nothing of other places than these.
    pub fn only(&self, of: &dyn Fn(usize) -> bool) -> Guide {
        Guide { sure: (0..self.sure.len()).map(|i| if of(i) { self.sure[i] } else { 0.0 }).collect(), ..self.clone() }
    }
    pub fn half(&self) -> Guide {
        let no = vec![false; self.sure.len()];
        let less = |v: &Img| v.half(&no).0;
        let sure = less(&Img { px: self.sure.iter().map(|v| [*v; 3]).collect(), ..self.px });
        Guide { px: less(&self.px), sure: sure.px.iter().map(|v| v[0]).collect(), lo: less(&self.lo), hi: less(&self.hi) }
    }
    /// How far what is at one place is from what another should show, squared; as much as that is sure.
    pub fn off(&self, i: usize, from: usize) -> f32 {
        let (lo, hi, q) = (self.lo.px[i], self.hi.px[i], self.px.px[from]);
        (0..3).map(|c| (lo[c] - q[c]).max(q[c] - hi[c]).max(0.0).powi(2)).sum::<f32>() * self.sure[i]
    }
    /// So much of what a hole was filled with is so far from what it should show that it can hardly be.
    pub fn refuses(&self, hole: &[bool], of: &[Option<Way>]) -> bool {
        let w = self.px.w as i32;
        let wrong = |i: usize| of[i].is_some_and(|s| {
            let from = i as i32 + s[1] * w + s[0];
            // (the mean of three colours)
            let off = (self.off(i, from as usize) / self.sure[i].max(1e-6) / 3.0).sqrt();
            self.sure[i] > 0.0 && off > HARDLY * (SURE[1] - self.sure[i] * (SURE[1] - SURE[0]))
        });
        let all: Vec<usize> = (0..hole.len()).filter(|i| hole[*i]).collect();
        all.iter().filter(|i| wrong(**i)).count() as f32 > all.len() as f32 * SOME
    }
    pub fn at(&self, i: usize) -> [f32; 3] {
        self.px.px[i]
    }
    /// Something stands out in the hole.
    fn tells(&self, hole: &[bool]) -> bool {
        let w = self.px.w;
        let step = |i: usize| { let (x, y) = ((i % w) as i32, (i / w) as i32); let t = |a: i32, b: i32| differ(self.px.at(x - a, y - b), self.px.at(x + a, y + b)); t(WITHIN, 0).max(t(0, WITHIN)) * self.sure[i] };
        let all: Vec<usize> = (0..hole.len()).filter(|i| hole[*i]).collect();
        all.iter().filter(|i| step(**i) > STEP).count() as f32 > all.len() as f32 * PART
    }
}
/// What the network says of a hole, if it has something to say. `gone`: the hole, and what else is not there any more.
pub fn guide(img: &Img, hole: &[bool], gone: &[bool]) -> Option<Guide> {
    let (said, off) = think(img, hole, gone).ok()??;
    let g = Guide::new(img, hole, gone, &said, off.iter().map(|b| ((SURE[1] - b.exp()) / (SURE[1] - SURE[0])).clamp(0.0, 1.0)).collect());
    g.tells(hole).then_some(g)
}
/// The mean of what is around every place (a bell of `sigma` cells), of what is not `out`.
fn blurred(v: &Img, out: &[bool], sigma: f32) -> Vec<[f32; 3]> {
    let (w, h) = (v.w as i32, v.h as i32);
    let r = (sigma * 2.5).ceil() as i32;
    let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let pass = |a: &[[f32; 4]], dx: i32, dy: i32| -> Vec<[f32; 4]> {
        (0..w * h)
            .into_par_iter()
            .map(|i| {
                let mut s = [0f32; 4];
                for n in -r..=r {
                    let (x, y) = (i % w + n * dx, i / w + n * dy);
                    if x >= 0 && y >= 0 && x < w && y < h {
                        let c = a[(y * w + x) as usize];
                        (0..4).for_each(|m| s[m] += c[m] * k[(n + r) as usize])
                    }
                }
                s
            })
            .collect()
    };
    let a: Vec<[f32; 4]> = v.px.iter().zip(out).map(|(c, o)| if *o { [0.0; 4] } else { [c[0], c[1], c[2], 1.0] }).collect();
    pass(&pass(&a, 1, 0), 0, 1).into_iter().zip(&v.px).map(|(c, p)| if c[3] > 1e-6 { [c[0] / c[3], c[1] / c[3], c[2] / c[3]] } else { *p }).collect()
}
// ------------------------------------------------------------------ the network
static NUMBERS: &[u8] = include_bytes!("guide.bin");
/// Places of a side of what it sees, and how many times as long as the hole that is.
const N: usize = 128;
const WIDE: f32 = 2.2;
/// Channels of every scale, each half as large as the one before.
const C: [usize; 5] = [24, 48, 96, 128, 176];
/// Channels before and after each step, as they are gone through (`run`).
const STEPS: [(usize, usize); 28] = {
    let c = C;
    [
        (8, c[0]), (c[0], c[0]),
        (c[0], c[1]), (c[1], c[1]), (c[1], c[1]),
        (c[1], c[2]), (c[2], c[2]), (c[2], c[2]),
        (c[2], c[3]), (c[3], c[3]), (c[3], c[3]),
        (c[3], c[4]), (c[4], c[4]), (c[4], c[4]), (c[4], c[4]), (c[4], c[4]),
        (c[4], c[3]), (c[3], c[3]), (c[3], c[3]),
        (c[3], c[2]), (c[2], c[2]), (c[2], c[2]),
        (c[2], c[1]), (c[1], c[1]), (c[1], c[1]),
        (c[1], c[0]), (c[0], c[0]), (c[0], 4),
    ]
};
/// What it says of what it sees (two layers of four channels): colours beside the smear, and how far they are off (as a power of e).
fn run(see: &[[f16; 4]]) -> Result<Vec<[f16; 4]>> {
    static NET: pn_gpu::Kept<Result<Net, String>> = pn_gpu::Kept::new();
    let n = Net::of(&NET, &STEPS, NUMBERS)?;
    let q = &gpu().background;
    let a = gpu().main.buffer_with(see);
    let side = |l: usize| (N >> l, N >> l);
    let room = |l: usize, c: usize| q.buffer((N >> l) * (N >> l) * c * 2);
    // of every scale: what stays until the way back, two for what is on its way, and what the way back begins with
    let r: Vec<[Buf; 4]> = (0..5).map(|l| [0; 4].map(|_| room(l, C[l]))).collect();
    let (small, large): (Vec<Buf>, Vec<Buf>) = (0..4).map(|l| (room(l + 1, C[l]), room(l + 1, C[l]))).unzip();
    let out = room(0, 4);
    let mut cmd = q.cmd("vision.guide");
    cmd.compute("net", |e| {
        n.conv(e, 0, side(0), &a, &r[0][1], true);
        n.conv(e, 1, side(0), &r[0][1], &r[0][0], true);
        let mut s = 2;
        for l in 1..5 {
            n.less(e, C[l - 1], side(l - 1), &r[l - 1][0], &small[l - 1]);
            n.conv(e, s, side(l), &small[l - 1], &r[l][0], true);
            s += 1;
            for _ in 0..if l < 4 { 1 } else { 2 } {
                n.conv(e, s, side(l), &r[l][0], &r[l][1], true);
                n.conv(e, s + 1, side(l), &r[l][1], &r[l][2], false);
                n.sum(e, C[l], side(l), &r[l][0], &r[l][2]);
                s += 2
            }
        }
        for l in (0..4).rev() {
            n.conv(e, s, side(l + 1), if l == 3 { &r[4][0] } else { &r[l + 1][3] }, &large[l], true);
            n.more(e, C[l], side(l), &large[l], &r[l][0], &r[l][3]);
            s += 1;
            if l > 0 {
                n.conv(e, s, side(l), &r[l][3], &r[l][1], true);
                n.conv(e, s + 1, side(l), &r[l][1], &r[l][2], false);
                n.sum(e, C[l], side(l), &r[l][3], &r[l][2]);
                s += 2
            }
        }
        n.conv(e, 26, side(0), &r[0][3], &r[0][1], true);
        n.conv(e, 27, side(0), &r[0][1], &out, false)
    });
    cmd.commit().wait()?;
    Ok(out.read(0, N * N))
}
/// What is known, spread over what is not: the means of ever coarser places.
fn spread(v: &[[f32; 3]], known: &[bool]) -> Vec<[f32; 3]> {
    let mut all: Vec<Vec<[f32; 4]>> = vec![v.iter().zip(known).map(|(c, k)| if *k { [c[0], c[1], c[2], 1.0] } else { [0.0; 4] }).collect()];
    let mut n = N;
    while n > 1 {
        let (a, h) = (&all[all.len() - 1], n / 2);
        let next = (0..h * h).map(|i| { let (x, y) = (i % h * 2, i / h * 2); [0, 1, 2, 3].map(|c| (a[y * n + x][c] + a[y * n + x + 1][c] + a[y * n + n + x][c] + a[y * n + n + x + 1][c]) * 0.25) }).collect();
        all.push(next);
        n = h
    }
    let top = all[all.len() - 1][0];
    let mut y = vec![[0, 1, 2].map(|c| top[c] / top[3].max(1e-6))];
    for a in all.iter().rev().skip(1) {
        let h = n;
        n *= 2;
        y = (0..n * n).map(|i| { let s = y[i / n / 2 * h + i % n / 2]; [0, 1, 2].map(|c| a[i][c] + (1.0 - a[i][3]) * s[c]) }).collect()
    }
    y
}
/// Cells of a hole, as the network says them, and how far it may be off there (a power of e). `gone`: the hole, and what else says nothing.
fn think(img: &Img, hole: &[bool], gone: &[bool]) -> Result<Option<(Vec<[f32; 3]>, Vec<f32>)>> {
    let (w, h) = (img.w as i32, img.h as i32);
    let mut b = [i32::MAX, i32::MAX, 0, 0];
    (0..w * h).filter(|i| hole[*i as usize]).for_each(|i| b = [b[0].min(i % w), b[1].min(i / w), b[2].max(i % w + 1), b[3].max(i / w + 1)]);
    let long = (b[2] - b[0]).max(b[3] - b[1]);
    if long < 24 {
        return Ok(None);
    }
    let d = long as f32 * WIDE / N as f32;
    let at = [0, 1].map(|k| (b[k] + b[k + 2]) as f32 * 0.5 - d * N as f32 * 0.5);
    let seen: Vec<([f32; 3], bool, bool)> = (0..N * N)
        .into_par_iter()
        .map(|i| {
            let (mut c, mut n, mut inside, mut out) = ([0f32; 3], 0.0, false, false);
            for k in 0..16 {
                let (x, y) = ((at[0] + ((i % N) as f32 + ((k % 4) as f32 + 0.5) * 0.25) * d).floor() as i32, (at[1] + ((i / N) as f32 + ((k / 4) as f32 + 0.5) * 0.25) * d).floor() as i32);
                if x < 0 || y < 0 || x >= w || y >= h {
                    out = true;
                    continue;
                }
                let j = (y * w + x) as usize;
                if hole[j] {
                    inside = true
                } else if gone[j] {
                    out = true
                } else {
                    (0..3).for_each(|m| c[m] += img.px[j][m]);
                    n += 1.0
                }
            }
            (c.map(|v| v / f32::max(n, 1.0)), inside && !out, out)
        })
        .collect();
    let known: Vec<bool> = seen.iter().map(|s| !s.1 && !s.2).collect();
    let smear = spread(&seen.iter().map(|s| s.0).collect::<Vec<_>>(), &known);
    let way = |i: usize| (i as f32 + 0.5) / N as f32 * 2.0 - 1.0;
    let f = |v: [f32; 4]| v.map(f16::from_f32);
    let one = (0..N * N).map(|i| f([smear[i][0] - 0.5, smear[i][1] - 0.5, smear[i][2] - 0.5, seen[i].1 as u8 as f32]));
    let two = (0..N * N).map(|i| f([seen[i].2 as u8 as f32, way(i / N), way(i % N), known[i] as u8 as f32]));
    let said = run(&one.chain(two).collect::<Vec<_>>())?;
    let v: Vec<[f32; 4]> = said.iter().zip(&smear).map(|(a, s)| [0, 1, 2, 3].map(|c| if c < 3 { (a[c].to_f32() + s[c]).clamp(0.0, 1.0) } else { a[3].to_f32() })).collect();
    let cells: Vec<[f32; 4]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            if !hole[i as usize] {
                return [0.0; 4];
            }
            let (x, y) = (((i % w) as f32 + 0.5 - at[0]) / d - 0.5, ((i / w) as f32 + 0.5 - at[1]) / d - 0.5);
            let (x0, y0) = (x.floor(), y.floor());
            let p = |a: f32, b: f32| v[b.clamp(0.0, N as f32 - 1.0) as usize * N + a.clamp(0.0, N as f32 - 1.0) as usize];
            let (fx, fy) = (x - x0, y - y0);
            let (a, b, c, e) = (p(x0, y0), p(x0 + 1.0, y0), p(x0, y0 + 1.0), p(x0 + 1.0, y0 + 1.0));
            [0, 1, 2, 3].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + e[k] * fx) * fy)
        })
        .collect();
    Ok(Some((cells.iter().map(|c| [c[0], c[1], c[2]]).collect(), cells.iter().map(|c| c[3]).collect())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Rng;
    /// Cells of a picture with somebody's shape in the middle of it.
    fn cells(f: impl Fn(f32, f32) -> f32) -> (Img, Vec<bool>) {
        let (w, h) = (260usize, 250usize);
        let mut rng = Rng::new(3);
        let px = (0..w * h).map(|i| [f((i % w) as f32, (i / w) as f32) + (rng.unit() as f32 - 0.5) * 0.06; 3]).collect();
        (Img { w, h, px }, (0..w * h).map(|i| ((i % w) as f32 - 130.0).abs() < 20.0 && ((i / w) as f32 - 125.0).abs() < 56.0).collect())
    }
    /// A kerb and a wire that go into a hole come out of it on the other side: between the two the network says light and dark where they are. (What is around spread into it
    /// is off by two to four times as much.)
    #[test]
    fn an_edge_goes_on_through_a_hole() {
        for (thick, turn, most) in [(1e3f32, 0.7f32, 0.03), (1e3, -0.7, 0.03), (1e3, 1.2, 0.04), (10.0, 0.0, 0.025), (10.0, 0.35, 0.03)] {
            let there = |x: f32, y: f32| { let d = y - 125.0 - (x - 130.0) * turn; if d > 0.0 && d < thick * (1.0 + turn * turn).sqrt() { 0.3 } else { 0.7 } };
            let (img, hole) = cells(there);
            // (what stands there says nothing)
            let img = Img { px: img.px.iter().zip(&hole).map(|(c, h)| if *h { [0.9, 0.1, 0.2] } else { *c }).collect(), ..img };
            let (said, off) = think(&img, &hole, &hole).unwrap().unwrap();
            let all: Vec<usize> = (0..hole.len()).filter(|i| hole[*i]).collect();
            let mean = |f: &dyn Fn(usize) -> f32| all.iter().map(|i| f(*i)).sum::<f32>() / all.len() as f32;
            let (wrong, thinks) = (mean(&|i| (said[i][1] - there((i % img.w) as f32, (i / img.w) as f32)).abs()), mean(&|i| off[i].exp()));
            assert!(wrong < most && thinks < SURE[0], "{thick} thick, turned by {turn}: it is off by {wrong} and thinks {thinks}");
            assert!(guide(&img, &hole, &hole).is_some(), "{thick} thick, turned by {turn}: nothing is said")
        }
    }
    /// Of a lawn and of what goes over slowly there is nothing to say, and a hole in it is filled as it always was.
    #[test]
    fn nothing_is_said_of_a_lawn() {
        for f in [(|_, _| 0.45) as fn(f32, f32) -> f32, |_, y| 0.3 + y / 250.0 * 0.4] {
            let (img, hole) = cells(f);
            assert!(guide(&img, &hole, &hole).is_none())
        }
    }
}
