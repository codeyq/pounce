//! What somebody holds (a guitar, a banjo, a bottle). The network that sees people and the one that sees what stands out give it with whoever holds it, and a
//! press on it was a press on them. What a hand is in contact with is an object or a person (Shan, Geng, Shu, Fouhey, "Understanding human hands in contact at
//! internet scale", CVPR 2020); hands, the joints of bodies and faces have detectors of their own (Vision: `VNDetectHumanHandPoseRequest`,
//! `VNDetectHumanBodyPoseRequest`, `VNDetectFaceRectanglesRequest`). Pressed on, a held thing is what has the colours under the press and not those of the
//! person (where those detectors see their face, hands and limbs), as far as an edge (Boykov, Jolly, "Interactive graph cuts for optimal boundary and region
//! segmentation", ICCV 2001; Rother, Kolmogorov, Blake, "GrabCut", SIGGRAPH 2004). It is held where a hand is at it, it is smaller than the person and within
//! their reach (where the detectors see them), no face and no joint of their trunk is on it, and its colours are not among theirs; else the press is on the
//! person.
use super::touched::{Kinds, whole};
use super::{Mask, MaskTrack, Subject, edges, pick};
use crate::apple::{self, Instances};
use crate::frames::*;
use crate::geom::Box2;
use crate::heal::cut::Cut;
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

/// The longest side of the grid that a held thing is told on, in cells.
const CELLS: usize = 200;
/// How sure a joint of a hand or a body has to be to say where the person is, and to say where a hand is.
const SURE: f32 = 0.3;
const HAND: f32 = 0.15;
/// What is under a press, of the height of the picture; the person is not looked at nearer to it than `APART` times that.
const UNDER: f32 = 0.02;
const APART: f32 = 3.0;
/// How far from what it holds a hand may be, of the height.
const REACH: f32 = 0.03;
/// What is held is at most so much of the person and what is with them: it is smaller than who holds it.
const PART: f32 = 0.5;
/// What stands out at the press is at least so much of the person: else it is something that they are on or beside (a horse, a cart), which is told from them
/// by `segment::without_people`.
const MOSTLY: f32 = 0.5;
/// Of the places where the person is seen, at most so many may be of what they hold.
const ON_IT: f32 = 0.2;
/// How many of the places where the person is seen may have the colours of the thing rather than their own.
const WORN: f32 = 0.3;
/// How much more a place is of the thing where what stands out has it and the network of people less, per share of the difference.
const STANDS: f32 = 3.0;
/// What it costs to part two neighbours of the same colour (a held thing may be thin: the neck of a guitar).
const SMOOTH: f32 = 4.0;
/// Where the network of people is so sure, somebody is: looked at where no detector sees their face, hands or body (an arm that comes into the picture).
const SURELY: f32 = 0.97;
/// The lines of a body that are of the person whatever they hold: the head, the shoulders, arms and legs (the middle of the body is where a guitar is held).
const OWN: [(usize, usize); 11] = [(0, 7), (7, 5), (7, 6), (5, 8), (8, 10), (6, 9), (9, 11), (12, 15), (15, 17), (13, 16), (16, 18)];
/// The joints of a body that what is worn covers and what is held does not, and those of a head: the nose, eyes, ears, shoulders, neck, hips and knees.
const TRUNK: [usize; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 12, 13, 14, 15, 16];
/// How much of what is held lies where the detectors of faces and bodies see who holds it, those places widened by so much of their size on every side.
const REACHED: f32 = 0.75;
pub(super) const ROUND: f32 = 0.1;
/// Whether a place (0..1) lies within the reach of somebody: where a detector sees them, widened so.
pub(super) fn near(b: &Box2, q: [f32; 2]) -> bool {
    q[0] >= b.x - b.w * ROUND && q[0] <= b.x + b.w * (1.0 + ROUND) && q[1] >= b.y - b.h * ROUND && q[1] <= b.y + b.h * (1.0 + ROUND)
}
/// Where so much of somebody as the network of people has them lies where they cannot be (`body`), it has them with something else.
const STRAY: f32 = 0.1;
/// Words of the system for what people are on or at and what the network of people gives with them, and how surely it has to say one of them.
const THINGS: [&str; 4] = ["animal", "vehicle", "musical_instrument", "book"];
const TOLD: f32 = 0.3;
/// Where it was so in the frame before (or in the one pressed on), so much of `STRAY` and `TOLD` is enough for it to be so still.
const STILL: f32 = 0.5;
/// So much of the thing (of somebody) that network misses, at least, for that to say what the thing is like.
const MISSED: f32 = 0.25;
/// How near to a joint (cells) what is worn comes.
const NEAR_JOINT: usize = 2;
/// What the detectors see of people (`seen`).
type Seen = (Vec<bool>, Vec<Vec<[f32; 2]>>, Vec<[f32; 2]>);
/// The lines of a hand: from the wrist along the thumb and every finger.
const FINGERS: [[usize; 5]; 5] = [[0, 1, 2, 3, 4], [0, 5, 6, 7, 8], [0, 9, 10, 11, 12], [0, 13, 14, 15, 16], [0, 17, 18, 19, 20]];

/// The colours of a held thing and of what is around it, to find it again in the frames before and after.
pub(super) struct Held {
    thing: Kinds,
    other: Kinds,
}
/// Cells over the box of a mask: where they lie, and of every cell its colour as the eye sees it and how much of it the mask covers.
struct Grid {
    x0: usize,
    y0: usize,
    /// The side of a cell, in pixels.
    s: usize,
    w: usize,
    h: usize,
    c: Vec<[f32; 3]>,
    of: Vec<f32>,
    /// How much of it the network of people has.
    who: Vec<f32>,
}
impl Grid {
    fn new(p: &Picture, m: &Mask, person: Option<&Mask>) -> Option<Grid> {
        let (pw, ph) = (p.w as usize, p.h as usize);
        if (m.w as usize, m.h as usize) != (pw, ph) {
            return None;
        }
        let (mut lo, mut hi) = ([usize::MAX; 2], [0usize; 2]);
        for (y, row) in m.v.chunks(pw.max(1)).enumerate() {
            let Some(a) = row.iter().position(|v| *v >= 64) else { continue };
            let b = row.iter().rposition(|v| *v >= 64).unwrap_or(a);
            (lo, hi) = ([lo[0].min(a), lo[1].min(y)], [hi[0].max(b + 1), y + 1]);
        }
        if lo[0] >= hi[0] {
            return None;
        }
        let e = (hi[0] - lo[0]).max(hi[1] - lo[1]) / 20 + 2;
        let (x0, y0, x1, y1) = (lo[0].saturating_sub(e), lo[1].saturating_sub(e), (hi[0] + e).min(pw), (hi[1] + e).min(ph));
        let s = (x1 - x0).max(y1 - y0).div_ceil(CELLS).max(1);
        let (w, h) = ((x1 - x0).div_ceil(s), (y1 - y0).div_ceil(s));
        let person = person.filter(|q| (q.w, q.h) == (m.w, m.h));
        // (sums of whole numbers, far below what a float holds exactly: a row of pixels at a time)
        let mut sums = vec![[0u32; 5]; w * h];
        for y in y0..(y0 + h * s).min(ph) {
            let row = y * pw + x0..y * pw + (x0 + w * s).min(pw);
            let (px, of) = (p.bgra[row.start * 4..row.end * 4].as_chunks::<4>().0, &m.v[row.clone()]);
            let cells = sums[(y - y0) / s * w..][..w].iter_mut();
            match person {
                Some(q) => cells.zip(px.chunks(s)).zip(of.chunks(s)).zip(q.v[row].chunks(s)).for_each(|(((o, c), of), who)| {
                    c.iter().for_each(|c| (0..3).for_each(|k| o[k] += c[2 - k] as u32));
                    o[3] += of.iter().map(|v| *v as u32).sum::<u32>();
                    o[4] += who.iter().map(|v| *v as u32).sum::<u32>()
                }),
                None => cells.zip(px.chunks(s)).zip(of.chunks(s)).for_each(|((o, c), of)| {
                    c.iter().for_each(|c| (0..3).for_each(|k| o[k] += c[2 - k] as u32));
                    o[3] += of.iter().map(|v| *v as u32).sum::<u32>()
                }),
            }
        }
        let mut g = Grid { x0, y0, s, w, h, c: Vec::with_capacity(w * h), of: Vec::with_capacity(w * h), who: Vec::with_capacity(w * h) };
        for (i, o) in sums.iter().enumerate() {
            let (cx, cy) = (x0 + i % w * s, y0 + i / w * s);
            let n = ((cx + s).min(pw) - cx) as f32 * ((cy + s).min(ph) - cy) as f32;
            let [c0, c1, c2, of, who] = o.map(|v| v as f32);
            let c = [c0, c1, c2].map(|v| v / 255.0 / n.max(1.0));
            let l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            g.c.push([l, (c[0] - l) * 1.6, (c[2] - l) * 1.3]);
            g.of.push(of / 255.0 / n.max(1.0));
            g.who.push(who / 255.0 / n.max(1.0))
        }
        Some(g)
    }
    /// The middle of a cell, in pixels.
    fn mid(&self, i: usize) -> [f32; 2] {
        [(self.x0 + i % self.w * self.s) as f32 + self.s as f32 / 2.0, (self.y0 + i / self.w * self.s) as f32 + self.s as f32 / 2.0]
    }
    /// The cells within `r` pixels of a line from `a` to `b` (pixels).
    fn along(&self, a: [f32; 2], b: [f32; 2], r: f32, out: &mut [bool]) {
        let s = self.s as f32;
        let (x0, x1) = (((a[0].min(b[0]) - r - self.x0 as f32) / s).floor().max(0.0) as usize, (((a[0].max(b[0]) + r - self.x0 as f32) / s).ceil().max(0.0) as usize).min(self.w));
        let (y0, y1) = (((a[1].min(b[1]) - r - self.y0 as f32) / s).floor().max(0.0) as usize, (((a[1].max(b[1]) + r - self.y0 as f32) / s).ceil().max(0.0) as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let q = self.mid(y * self.w + x);
                if super::away(q, a, b) <= r {
                    out[y * self.w + x] = true
                }
            }
        }
    }
    /// The cell of a place (pixels). None: it is not on the grid.
    fn cell(&self, q: [f32; 2]) -> Option<usize> {
        let (x, y) = ((q[0] - self.x0 as f32) / self.s as f32, (q[1] - self.y0 as f32) / self.s as f32);
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h).then(|| y as usize * self.w + x as usize)
    }
    /// Cells within `r` cells of one that is on, along rows and columns (a square around each).
    fn wider(&self, on: &[bool], r: usize) -> Vec<bool> {
        let (w, h) = (self.w, self.h);
        let rows: Vec<bool> = (0..w * h).map(|i| { let x = i % w; (x.saturating_sub(r)..=(x + r).min(w - 1)).any(|u| on[i - x + u]) }).collect();
        (0..w * h).map(|i| { let (x, y) = (i % w, i / w); (y.saturating_sub(r)..=(y + r).min(h - 1)).any(|v| rows[v * w + x]) }).collect()
    }
    /// Pairs of neighbours of every cell (right, left, below, above).
    fn pairs(&self) -> Vec<[u32; 4]> {
        let (w, h) = (self.w, self.h);
        (0..w * h).map(|i| { let (x, y) = (i % w, i / w); [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i - 1), (y + 1 < h).then_some(i + w), (y > 0).then(|| i - w)].map(|v| v.map_or(u32::MAX, |v| v as u32)) }).collect()
    }
    /// The cells that `says` (above 0: of the thing) and the colours put on the side of the thing: a cut of least cost, where colours change little between
    /// neighbours costs most.
    fn cut(&self, cut: &mut Cut, says: &[f32]) -> Vec<bool> {
        // (what parting them costs is the same in every cut of these cells)
        if !cut.again() {
            self.parted(cut);
            cut.again();
        }
        says.iter().enumerate().for_each(|(i, s)| cut.cost(i, -s));
        cut.solve()
    }
    /// What it costs to part neighbours, put into `cut` and kept there.
    fn parted(&self, cut: &mut Cut) {
        let (w, n) = (self.w, self.w * self.h);
        let step = |a: usize, b: usize| (0..3).map(|k| (self.c[a][k] - self.c[b][k]).powi(2)).sum::<f32>();
        let (mut s, mut m) = (0f64, 0f64);
        (0..n).filter(|i| i % w + 1 < w && self.of[*i] >= 0.5).for_each(|i| { s += step(i, i + 1) as f64; m += 1.0 });
        let edge = ((s / m.max(1.0)) as f32).max(2e-5);
        cut.clear();
        for i in 0..n {
            for (k, j) in [(0, i + 1), (2, i + w)] {
                if (k == 0 && i % w + 1 < w) || (k == 2 && j < n) {
                    let e = SMOOTH * (-step(i, j) / (2.0 * edge)).exp() + 0.2;
                    cut.pair(i, k, e, e)
                }
            }
        }
        cut.keep()
    }
    /// A mask of the picture where the cells `on` are, its edges laid on those of the picture.
    fn mask(&self, p: &Picture, on: &[bool], inst: &Mask) -> Mask {
        let m = edges::laid(p, &self.sampled(p.w as usize, p.h as usize, on, inst), (self.s as f32 * 2.0).clamp(3.0, 14.0));
        Mask { w: p.w, h: p.h, v: m.iter().map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8).collect() }
    }
    /// The cells `on` at every pixel of a picture of `pw` by `ph` where `inst` has something (as `Mask::at` gives them of a mask of the cells).
    fn sampled(&self, pw: usize, ph: usize, on: &[bool], inst: &Mask) -> Vec<f32> {
        let (gw, gh) = ((self.w * self.s) as f32, (self.h * self.s) as f32);
        // (nothing of it lies beyond the grid: from its last cell on, what a place is of the grid is more than 1)
        let (x1, y1) = ((self.x0 + self.w * self.s).min(pw), (self.y0 + self.h * self.s).min(ph));
        // (of each column, and of each row below: the cell, the next one, and how far it is between them)
        let between = |v: f32, n: usize| { let x = (v * n as f32 - 0.5).clamp(0.0, n as f32 - 1.0); (x as usize, (x as usize + 1).min(n - 1), x - (x as usize) as f32) };
        let across: Vec<(usize, usize, f32)> = (self.x0..x1).map(|x| ((x - self.x0) as f32 + 0.5) / gw).take_while(|q| *q <= 1.0).map(|q| between(q, self.w)).collect();
        let mut m = vec![0f32; pw * ph];
        for y in self.y0..y1 {
            let q = ((y - self.y0) as f32 + 0.5) / gh;
            if q > 1.0 {
                break;
            }
            let (a, b, fy) = between(q, self.h);
            let (a, b) = (&on[a * self.w..][..self.w], &on[b * self.w..][..self.w]);
            if !a.iter().zip(b).any(|(a, b)| *a || *b) {
                continue;
            }
            let of = |v: bool| v as u8 as f32;
            for ((o, i), (x, x2, fx)) in m[y * pw + self.x0..y * pw + x1].iter_mut().zip(&inst.v[y * pw + self.x0..]).zip(&across) {
                if *i >= 64 {
                    *o = (of(a[*x]) * (1.0 - fx) + of(a[*x2]) * fx) * (1.0 - fy) + (of(b[*x]) * (1.0 - fx) + of(b[*x2]) * fx) * fy
                }
            }
        }
        m
    }
}
/// What the detectors of faces, bodies and hands see in a picture, asked once for a press (`at`) and for everybody in it whom `own` looks at: the faces are
/// those that `segment::witnessed` found, the bodies and hands are asked for when they are first needed.
pub(super) struct Detected {
    faces: Vec<apple::Face>,
    bodies: Option<Vec<apple::Body>>,
    hands: Option<Vec<apple::Hand>>,
    told: Option<f32>,
    /// What `own` said of somebody can be another thing when it is told otherwise of the frame before (`before`).
    pub(super) hangs: bool,
}
/// How surely the system says that there is something that people are on or at (`THINGS`).
fn thing_told(p: &Picture) -> Result<f32> {
    Ok(apple::labels(p, 0.0)?.iter().filter(|x| THINGS.contains(&x.0.as_str())).map(|x| x.1).fold(0.0, f32::max))
}
impl Detected {
    pub(super) fn new(faces: Vec<apple::Face>) -> Detected {
        Detected { faces, bodies: None, hands: None, told: None, hangs: false }
    }
    /// Asks of a picture what is not known of it yet, all at once: each answers what it answers alone.
    fn ask(&mut self, p: &Picture, told: bool, bodies: bool, hands: bool) -> Result<()> {
        let (t, (b, h)) = rayon::join(
            || (told && self.told.is_none()).then(|| thing_told(p)),
            || rayon::join(|| (bodies && self.bodies.is_none()).then(|| apple::bodies(p)), || (hands && self.hands.is_none()).then(|| apple::hands(p, 4))),
        );
        if let Some(t) = t {
            self.told = Some(t?)
        }
        if let Some(b) = b {
            self.bodies = Some(b?)
        }
        if let Some(h) = h {
            self.hands = Some(h?)
        }
        Ok(())
    }
    fn seen(&mut self, p: &Picture, g: &Grid) -> Result<Seen> {
        self.ask(p, false, true, true)?;
        seen_of(p, g, &self.faces, self.bodies.as_deref().unwrap_or(&[]), self.hands.as_deref().unwrap_or(&[]))
    }
}
/// The lines of a body with its trunk, along which somebody is; and how wide they may be around them, of their size (`size_of`): clothes, hair, a bag.
const LINES: [(usize, usize); 18] = [(0, 7), (7, 5), (7, 6), (5, 8), (8, 10), (6, 9), (9, 11), (7, 14), (5, 12), (6, 13), (12, 14), (13, 14), (12, 15), (15, 17), (13, 16), (16, 18), (12, 13), (5, 6)];
const WIDTH: f32 = 0.5;
/// Where a limb is not seen it may be anywhere around the last joint of it that is, so far (of their size): from the hip, the knee, the shoulder, the elbow.
const LIMBS: [(usize, usize, f32); 8] = [(12, 15, 2.2), (13, 16, 2.2), (15, 17, 1.4), (16, 18, 1.4), (5, 8, 1.6), (6, 9, 1.6), (8, 10, 1.1), (9, 11, 1.1)];
/// How large somebody is in the picture (pixels): the longest of their trunk, thighs, shanks and (a little wider) shoulders, as one of them may point at the camera.
fn size_of(j: &dyn Fn(usize) -> Option<[f32; 2]>) -> Option<f32> {
    [(7, 14, 1.0), (12, 15, 1.0), (13, 16, 1.0), (15, 17, 1.0), (16, 18, 1.0), (5, 6, 1.3)].iter().filter_map(|(a, b, k)| { let (a, b) = (j(*a)?, j(*b)?); Some((a[0] - b[0]).hypot(a[1] - b[1]) * k) }).max_by(f32::total_cmp)
}
/// Around the lines of a body (of their size) and around a face (of its size) somebody is rather than a thing that they are on, by so much of the difference of
/// colours; where they cannot be, the thing is, by as much.
const CLOSE: f32 = 0.2;
const RATHER: f32 = 2.0;
/// Around their head they are, so many times as surely: whatever the colours say (which count 5 at most).
const HEAD: f32 = 2.5;
/// Of every cell that the network of people has: -1 where the one whose joints are there cannot be, farther from the lines of their body than they are wide; 1 close
/// to those lines and around their face, `HEAD` around their head; 0 between. `before`: in the frame before they were given with a thing,
/// and then a limb that is not seen in this one says nothing (the detector of bodies sees a leg behind a horse in one frame and not in the next, and the two
/// came together and apart). None: no body is seen there whose trunk is, so nothing is known.
fn body(g: &Grid, bodies: &[apple::Body], faces: &[apple::Face], pw: f32, ph: f32, before: bool) -> Option<Vec<f32>> {
    let n = g.w * g.h;
    let (mut may, mut close, mut head) = (vec![false; n], vec![false; n], vec![false; n]);
    let mut any = false;
    for body in bodies {
        let j = |k: usize| (body[k][2] >= SURE).then(|| [body[k][0] * pw, body[k][1] * ph]);
        // (theirs: most of the joints that are seen lie in the mask)
        let all: Vec<[f32; 2]> = (0..body.len()).filter_map(j).collect();
        let inside = all.iter().filter(|q| g.cell(**q).is_some_and(|i| g.who[i] >= 0.5)).count();
        let Some(size) = size_of(&j).filter(|_| inside * 2 > all.len() && j(7).is_some() && (j(12).is_some() || j(13).is_some() || j(14).is_some())) else { continue };
        any = true;
        for (a, b) in LINES.iter().filter_map(|(a, b)| Some((j(*a)?, j(*b)?))) {
            g.along(a, b, size * WIDTH, &mut may);
            g.along(a, b, size * CLOSE, &mut close)
        }
        LIMBS.iter().filter(|l| !before && j(l.1).is_none()).filter_map(|l| Some((j(l.0)?, l.2))).for_each(|(a, k)| g.along(a, a, size * k, &mut may));
        // (the head with its hair or a hat, where the nose is not seen too)
        if let Some(a) = j(7) { g.along(a, a, size * 0.9, &mut may) }
    }
    for f in faces {
        let (x, y, r) = ((f.bounds.x + f.bounds.w / 2.0) * pw, f.bounds.y * ph, f.bounds.h * ph);
        // (with their hair or a hat, whatever colour it has: a straw hat is as pale as a horse)
        g.along([x, y - r * 0.8], [x, y + r * 0.7], r, &mut close);
        g.along([x, y - r * 0.8], [x, y + r * 0.2], r, &mut head)
    }
    any.then(|| (0..n).map(|i| if g.who[i] < 0.5 { 0.0 } else if head[i] { HEAD } else if close[i] { 1.0 } else if !may[i] { -1.0 } else { 0.0 }).collect())
}
/// Where people are in the grid (their faces, hands and the lines of their bodies), the places of each of their hands, and of the joints of their trunks and
/// legs (pixels).
fn seen_of(p: &Picture, g: &Grid, faces: &[apple::Face], bodies: &[apple::Body], held: &[apple::Hand]) -> Result<Seen> {
    let (pw, ph) = (p.w as f32, p.h as f32);
    let r = (g.s as f32).max(ph * 0.006);
    let mut on = vec![false; g.w * g.h];
    let mut hands = vec![];
    let px = |j: &[f32; 3]| [j[0] * pw, j[1] * ph];
    let mut trunk = vec![];
    for f in faces {
        let b = f.bounds;
        trunk.push([(b.x + b.w / 2.0) * pw, (b.y + b.h / 2.0) * ph]);
        let (a, c) = ([(b.x + b.w * 0.3) * pw, (b.y + b.h * 0.5) * ph], [(b.x + b.w * 0.7) * pw, (b.y + b.h * 0.5) * ph]);
        g.along(a, c, b.h * ph * 0.2, &mut on)
    }
    for body in bodies {
        trunk.extend(TRUNK.iter().map(|k| body[*k]).filter(|j| j[2] >= SURE).map(|j| px(&j)));
        for (a, b) in OWN.iter().map(|(a, b)| (body[*a], body[*b])).filter(|(a, b)| a[2] >= SURE && b[2] >= SURE) {
            g.along(px(&a), px(&b), r, &mut on)
        }
        hands.extend([body[10], body[11]].iter().filter(|j| j[2] >= HAND).map(|j| vec![px(j)]));
    }
    for hand in held {
        for line in FINGERS {
            for k in line.windows(2).filter(|k| hand[k[0]][2] >= SURE && hand[k[1]][2] >= SURE) {
                g.along(px(&hand[k[0]]), px(&hand[k[1]]), r, &mut on)
            }
        }
        hands.push(hand.iter().filter(|j| j[2] >= HAND).map(px).collect());
    }
    Ok((on, hands, trunk))
}
/// The person at `at` (0..1) of a picture and what stands out with them there: the mask of the person, and of both. None: no person is there (the network
/// of people invents some: a detector of faces or bodies has to see them too, as `subject_at` asks).
pub(super) fn of_people(p: &Picture, at: [f32; 2]) -> Result<Option<(Mask, Mask, Vec<Box2>, Detected)>> {
    let people: Vec<Mask> = apple::instance_masks(p, Instances::Person)?.iter().map(|m| Mask::of(m, p.w, p.h)).filter(|m| m.area() > 2e-4).collect();
    let Some(m) = pick(&people, at).and_then(|k| people.into_iter().nth(k)) else { return Ok(None) };
    let (faces, boxes) = super::segment::witnessed(p)?;
    let boxes: Vec<Box2> = boxes.into_iter().filter(|b| super::covers(&m, b) > 0.3).collect();
    if boxes.is_empty() {
        return Ok(None);
    }
    let fg: Vec<Mask> = apple::instance_masks(p, Instances::Foreground)?.iter().map(|m| Mask::of(m, p.w, p.h)).filter(|f| f.at(at) > 0.5).collect();
    // (the horse that they ride is no held thing, though its head is within their reach)
    let mut detected = Detected::new(faces);
    if super::segment::ridden(p, &m, &fg, &boxes, &mut detected, at)? == Some(true) {
        return Ok(None);
    }
    Ok(Some((m.clone(), with(&m, &fg), boxes, detected)))
}
/// Of somebody in or on a thing, whom the network of people gives with much of the thing (a rider with the neck and the legs of the horse): what is theirs.
/// A cut of least cost between the colours where the detectors see them (their face, hands and the lines of their body) or that network is surest of them,
/// and those of the thing where that network does not have them, held to what hangs together with those places (as `at` tells a held thing from them).
/// They are given with a thing where much of them lies far from the lines of their body (`body`), or beyond where the detectors see them (`segment::beyond`);
/// `pressed`: for a press on them, which is on the thing only where the first is so, or the second and no body is seen; `before`: it was so in the frame
/// before or in the one pressed on, and less is enough for it to be so still (`STILL`). Also: whether the lines of their body said it. None: they are not, or
/// nothing tells (too little of either to know its colours); they are as that network has them.
pub(super) fn own(p: &Picture, person: &Mask, thing: &Mask, boxes: &[Box2], detected: &mut Detected, pressed: bool, before: bool) -> Result<Option<(Mask, bool)>> {
    if (person.w, person.h) != (p.w, p.h) || (thing.w, thing.h) != (p.w, p.h) {
        return Ok(None);
    }
    // (a long gown lies far from the lines of a body as well, and is theirs: that says only something where the system says that there is something that people
    // are on or at)
    let beyond = super::segment::beyond(person, boxes) > super::segment::BEYOND;
    // (where all of them are needed, the labels and the detectors at once)
    let all_of_them = beyond && !pressed || before;
    detected.ask(p, true, all_of_them, all_of_them)?;
    let sure = detected.told.unwrap_or(0.0);
    let told = |before: bool| sure >= if before { TOLD * STILL } else { TOLD };
    if !(beyond && !pressed) && !told(before) {
        detected.hangs |= told(true);
        return Ok(None);
    }
    let Some(g) = Grid::new(p, &with(person, std::slice::from_ref(thing)), Some(person)) else { return Ok(None) };
    let n = g.w * g.h;
    // (how much of every cell the thing has, at its middle)
    let it: Vec<f32> = (0..n).map(|i| { let m = g.mid(i); thing.v[(m[1] as usize).min(p.h as usize - 1) * p.w as usize + (m[0] as usize).min(p.w as usize - 1)] as f32 / 255.0 }).collect();
    // (where they cannot be: beyond what the detectors see of them, or far from the lines of their body)
    let reached = |i: usize| { let m = g.mid(i); let q = [m[0] / p.w as f32, m[1] / p.h as f32]; boxes.iter().any(|b| near(b, q)) };
    detected.ask(p, false, true, false)?;
    let count = |f: &dyn Fn(usize) -> bool| (0..n).filter(|i| f(*i)).count();
    let all = count(&|i| g.who[i] >= 0.5) as f32;
    let seen_of = |before: bool| {
        let body = body(&g, detected.bodies.as_deref().unwrap_or(&[]), &detected.faces, p.w as f32, p.h as f32, before);
        let stray = if before { STRAY * STILL } else { STRAY };
        let off = body.as_ref().is_some_and(|v| count(&|i| v[i] < 0.0) as f32 > stray * all);
        (body, off)
    };
    let (body, off) = seen_of(before);
    // (would it be another thing if it were told otherwise of the frame before? With no word of the system for a thing, nothing else counts)
    if !pressed && told(true) && !detected.hangs {
        let (body2, off2) = seen_of(!before);
        detected.hangs = told(true) != told(false) || off != off2 || off && body != body2
    }
    let missed = count(&|i| it[i] >= 0.5 && g.who[i] < 0.25) as f32 >= MISSED * all;
    let told = (off || beyond) && told(before);
    let strays = off && told;
    if !strays && !(beyond && (!pressed || told && body.is_none())) {
        return Ok(None);
    }
    let (seen, _, _) = detected.seen(p, &g)?;
    // (the thing is where that network does not have them. Where it has nearly all of the thing as well, a horse whole with the rider, the thing is where it has
    // them and they cannot be, and its being sure says nothing of who is there: it is as sure of the horse)
    let far: Vec<bool> = (0..n).map(|i| !missed && told && g.who[i] >= 0.5 && !seen[i] && match &body { Some(v) => strays && v[i] < 0.0, None => !reached(i) }).collect();
    let surely = !far.iter().any(|v| *v);
    let body = body.filter(|_| !surely);
    // (and where that network is surest, somebody is: their hair, a helmet, the clothes on their trunk)
    let theirs: Vec<bool> = (0..n).map(|i| seen[i] && g.who[i] >= 0.5 || surely && g.who[i] >= SURELY).collect();
    let other: Vec<bool> = (0..n).map(|i| it[i] >= 0.5 && g.who[i] < 0.25 || far[i]).collect();
    let pick = |on: &dyn Fn(usize) -> bool| -> Vec<[f32; 3]> { (0..n).filter(|i| on(*i)).map(|i| g.c[i]).collect() };
    let mut cut = Cut::new(g.pairs());
    let mut on = theirs.clone();
    for k in 0..5 {
        // (at first where they are seen against the thing where that network does not have them; then what each side has)
        let (a, b) = (pick(&|i| theirs[i] || (k > 0 && on[i])), pick(&|i| other[i] || (k > 0 && !on[i] && g.of[i] >= 0.5)));
        if a.len() < 24 || b.len() < 24 {
            return Ok(None);
        }
        let (they, of_it) = (Kinds::of(&a), Kinds::of(&b));
        let (of_it, they) = (of_it.offs(&g.c), they.offs(&g.c));
        let says: Vec<f32> = (0..n).map(|i| if theirs[i] { 60.0 } else if g.who[i] < 0.25 { -60.0 } else { (of_it[i] - they[i]).clamp(-5.0, 5.0) + RATHER * body.as_ref().map_or(0.0, |v| v[i]) }).collect();
        let new = whole(&g.cut(&mut cut, &says), g.w, g.h, &|i| theirs[i]);
        let same = new == on;
        on = new;
        if same {
            break;
        }
    }
    let m = g.mask(p, &on, person);
    Ok(Some((Mask { w: p.w, h: p.h, v: m.v.iter().zip(&person.v).map(|(a, b)| *a.min(b)).collect() }, strays)))
}
/// A person and what stands out with them: the most of either at every place.
pub(super) fn with(person: &Mask, fg: &[Mask]) -> Mask {
    let mut inst = person.clone();
    for f in fg.iter().filter(|f| (f.w, f.h) == (person.w, person.h)) {
        inst.v.iter_mut().zip(&f.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    inst
}
/// What is held at `at` (0..1) of a picture: `person` is the mask of who is there, `inst` of them and what stands out with them. None: the press is on the
/// person, or nothing tells.
pub(super) fn at(p: &Picture, person: &Mask, inst: &Mask, boxes: &[Box2], at: [f32; 2], detected: &mut Detected) -> Result<Option<(Mask, Held)>> {
    if inst.at(at) < 0.5 || (person.w, person.h) != (p.w, p.h) {
        return Ok(None);
    }
    let Some(g) = Grid::new(p, inst, Some(person)) else { return Ok(None) };
    let n = g.w * g.h;
    let (all, theirs_all) = ((0..n).filter(|i| g.of[*i] >= 0.5).count(), (0..n).filter(|i| g.of[*i] >= 0.5 && g.who[*i] >= 0.5).count());
    if (theirs_all as f32) < MOSTLY * all as f32 {
        return Ok(None);
    }
    let ph = p.h as f32;
    let q = [at[0] * p.w as f32, at[1] * ph];
    let dist = |i: usize| { let m = g.mid(i); (m[0] - q[0]).hypot(m[1] - q[1]) };
    let r = (ph * UNDER).max(g.s as f32 * 2.0);
    let mine: Vec<bool> = (0..n).map(|i| dist(i) <= r && g.of[i] >= 0.5).collect();
    let (mut theirs, hands, trunk) = detected.seen(p, &g)?;
    let mut hands: Vec<[f32; 2]> = hands.iter().flatten().copied().collect();
    let held = hands.clone();
    theirs.iter_mut().enumerate().for_each(|(i, t)| *t = *t && g.of[i] >= 0.5 && dist(i) > r * APART);
    let seen = theirs.iter().filter(|t| **t).count();
    // (nobody is seen whole: where the network of people is surest is the person, and where it is, is where they hold it)
    if seen < 8 {
        theirs = (0..n).map(|i| g.who[i] >= SURELY && dist(i) > r * APART).collect();
        hands = (0..n).filter(|i| theirs[*i]).map(|i| g.mid(i)).collect();
    }
    if theirs.iter().filter(|t| **t).count() < 8 || mine.iter().filter(|t| **t).count() < 4 || hands.is_empty() {
        return Ok(None);
    }
    let pick = |on: &dyn Fn(usize) -> bool| -> Vec<[f32; 3]> { (0..n).filter(|i| on(*i)).map(|i| g.c[i]).collect() };
    let mut cut = Cut::new(g.pairs());
    let mut on = mine.clone();
    let mut models = None;
    for k in 0..5 {
        // (at first what is under the press against where the person is seen; then what each side has)
        let (a, b) = (pick(&|i| on[i] && g.of[i] >= 0.5), pick(&|i| theirs[i] || (k > 0 && !on[i] && g.of[i] >= 0.5)));
        if a.len() < 24 || b.len() < 24 {
            return Ok(None);
        }
        let (thing, other) = (Kinds::of(&a), Kinds::of(&b));
        let (of_other, of_thing) = (other.offs(&g.c), thing.offs(&g.c));
        let says: Vec<f32> = (0..n)
            .map(|i| {
                if mine[i] {
                    60.0
                } else if g.of[i] < 0.25 {
                    -60.0
                } else {
                    // (what stands out where the network of people is not sure of it is rather of the thing)
                    let stands = STANDS * (g.of[i] - g.who[i]).max(0.0);
                    (of_other[i] - of_thing[i]).clamp(-5.0, 5.0) + stands - if theirs[i] { 6.0 } else if g.of[i] < 0.5 { 1.0 } else { 0.0 }
                }
            })
            .collect();
        let new = beyond(&g, &g.cut(&mut cut, &says), &mine, &held, ph * REACH);
        models = Some(Held { thing, other });
        let same = new == on;
        on = new;
        if same {
            break;
        }
    }
    let Some(models) = models else { return Ok(None) };
    // held: smaller than them, not where they are seen, a hand at it, and its colours are not theirs
    let own = on.iter().filter(|v| **v).count();
    if own < 16 || own as f32 > PART * all as f32 {
        return Ok(None);
    }
    let (seen, over) = (theirs.iter().filter(|t| **t).count(), (0..n).filter(|i| theirs[*i] && on[*i]).count());
    let reach = ph * REACH + g.s as f32;
    let at_it = g.wider(&on, (reach / g.s as f32).ceil() as usize);
    let touches = hands.iter().any(|h| g.cell(*h).is_some_and(|i| at_it[i]));
    // (of the places where they are seen, how many have its colours rather than their own)
    let (it, they) = (Kinds::of(&pick(&|i| on[i])), Kinds::of(&pick(&|i| theirs[i])));
    let like = (0..n).filter(|i| theirs[*i] && it.off(&g.c[*i]) <= they.off(&g.c[*i])).count() as f32 / seen.max(1) as f32;
    // (it is within their reach: where the detectors see them, a little round it; a horse that they ride is not)
    let reached = |i: usize| { let m = g.mid(i); let q = [m[0] / p.w as f32, m[1] / ph]; boxes.iter().any(|b| near(b, q)) };
    let inside = (0..n).filter(|i| on[*i] && reached(*i)).count() as f32 / own.max(1) as f32;
    // (and what has a face, or the joints of their shoulders, hips or knees on it is somebody, or what they wear)
    let by = g.wider(&on, NEAR_JOINT);
    let worn = like > WORN || trunk.iter().any(|q| g.cell(*q).is_some_and(|i| by[i]));
    if over as f32 > ON_IT * seen as f32 || !touches || worn || inside < REACHED {
        return Ok(None);
    }
    Ok(Some((g.mask(p, &on, inst), models)))
}
/// What hangs together with the press (`core`) of what the colours say is of the thing (`cut`), and what goes on beyond a hand that holds it there: the
/// pieces that a hand at that reaches as well, its places within `reach` pixels of them.
fn beyond(g: &Grid, cut: &[bool], core: &[bool], hands: &[[f32; 2]], reach: f32) -> Vec<bool> {
    let (w, h) = (g.w, g.h);
    let mut piece = vec![u32::MAX; w * h];
    let mut size = vec![];
    for i in 0..w * h {
        if !cut[i] || piece[i] != u32::MAX {
            continue;
        }
        let k = size.len() as u32;
        let (mut list, mut n) = (vec![i], 0usize);
        piece[i] = k;
        while let Some(j) = list.pop() {
            n += 1;
            let (x, y) = (j % w, j / w);
            for v in [(x + 1 < w).then_some(j + 1), (x > 0).then(|| j - 1), (y + 1 < h).then_some(j + w), (y > 0).then(|| j - w)].into_iter().flatten() {
                if cut[v] && piece[v] == u32::MAX {
                    piece[v] = k;
                    list.push(v)
                }
            }
        }
        size.push(n)
    }
    let mut keep = vec![false; size.len()];
    (0..w * h).filter(|i| core[*i] && piece[*i] != u32::MAX).for_each(|i| keep[piece[i] as usize] = true);
    let near = |q: [f32; 2]| -> Vec<u32> {
        let (s, k) = (g.s as f32, (reach / g.s as f32).ceil() as i64 + 1);
        let (cx, cy) = (((q[0] - g.x0 as f32) / s) as i64, ((q[1] - g.y0 as f32) / s) as i64);
        let (x0, x1, y0, y1) = ((cx - k).max(0) as usize, ((cx + k + 1).max(0) as usize).min(w), (cy - k).max(0) as usize, ((cy + k + 1).max(0) as usize).min(h));
        let mut v: Vec<u32> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * w + x)).filter(|i| piece[*i] != u32::MAX && { let m = g.mid(*i); (m[0] - q[0]).hypot(m[1] - q[1]) <= reach }).map(|i| piece[i]).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    for q in hands {
        let at = near(*q);
        if at.iter().any(|k| keep[*k as usize]) {
            at.iter().filter(|k| size[**k as usize] >= 16).for_each(|k| keep[*k as usize] = true)
        }
    }
    whole(cut, w, h, &|i| core[i] || (piece[i] != u32::MAX && keep[piece[i] as usize]))
}
/// The held thing in another frame: what of `inst` (who holds it and what stands out with them) has its colours rather than those around it, and holds
/// together with the middle of where it was (`was`); what stands out where the network of people (`person`) is not sure of it is rather of it, as in the
/// frame pressed on (without that, a bottle in a hand lost a twentieth of itself from the second frame on). None: none of it is there.
pub(super) fn again(p: &Picture, inst: &Mask, person: &Mask, was: &Mask, h: &Held) -> Option<Mask> {
    let both = with(inst, std::slice::from_ref(was));
    let g = Grid::new(p, &both, Some(person))?;
    let n = g.w * g.h;
    let s = g.s;
    let at = |m: &Mask, i: usize| { let (x, y) = (g.x0 + i % g.w * s + s / 2, g.y0 + i / g.w * s + s / 2); m.v[y.min(p.h as usize - 1) * p.w as usize + x.min(p.w as usize - 1)] };
    let of: Vec<f32> = (0..n).map(|i| at(inst, i) as f32 / 255.0).collect();
    let near: Vec<bool> = (0..n).map(|i| at(was, i) >= 230).collect();
    // (the middle of where it was: two cells from its edge)
    let mine: Vec<bool> = (0..n).map(|i| { let (x, y) = (i % g.w, i / g.w); of[i] >= 0.5 && (x.saturating_sub(2)..(x + 3).min(g.w)).all(|u| (y.saturating_sub(2)..(y + 3).min(g.h)).all(|v| near[v * g.w + u])) }).collect();
    if mine.iter().filter(|v| **v).count() < 4 {
        return None;
    }
    // (what stands out where the network of people is not sure of it is rather of the thing, as in the frame pressed on)
    let stands = |i: usize| STANDS * (g.of[i] - g.who[i]).max(0.0);
    let (other, thing) = (h.other.offs(&g.c), h.thing.offs(&g.c));
    let says: Vec<f32> = (0..n).map(|i| if mine[i] { 60.0 } else if of[i] < 0.25 { -60.0 } else { (other[i] - thing[i]).clamp(-5.0, 5.0) + stands(i) }).collect();
    let mut cut = Cut::new(g.pairs());
    let on = whole(&g.cut(&mut cut, &says), g.w, g.h, &|i| mine[i]);
    Some(g.mask(p, &on, inst))
}
/// A press on what somebody holds (`o.at` of frame `o.frame`), through frames `o.first` to `o.last`. None: it is not a press on things, or not on what
/// somebody holds.
pub(super) fn track(src: &Arc<dyn VideoSource>, media: u64, stream: u32, view: View, o: &pn_model::Outline, ctl: &Ctl) -> Result<Option<MaskTrack>> {
    let Some(at) = o.at.filter(|_| o.of == pn_model::OutlineOf::Objects) else { return Ok(None) };
    let last = (src.frame_count() - 1).min(o.last);
    let first = o.first.max(0);
    if o.frame < first || o.frame > last {
        return Ok(None);
    }
    let want = Want::picture(o.size.clamp(128, 3840).max(320), view);
    let pic = |f: i64| -> Result<Picture> { grab(src, f, &want)?.picture.context("no picture") };
    let here = pic(o.frame)?;
    let Some((person, inst, boxes, mut detected)) = of_people(&here, at)? else { return Ok(None) };
    let Some((m, held)) = self::at(&here, &person, &inst, &boxes, at, &mut detected)? else { return Ok(None) };
    let (w, h) = (here.w, here.h);
    let n = (last - first + 1) as usize;
    let mut all: Vec<Mask> = vec![Mask::empty(w, h); n];
    all[(o.frame - first) as usize] = m.clone();
    let mut done = 1usize;
    // (what the networks see in a frame does not depend on where the thing was in the one before: some frames at once)
    let see = |f: i64| -> Result<(i64, Picture, Vec<Mask>, Vec<Mask>)> {
        let p = pic(f)?;
        let of = |k: Instances| -> Result<Vec<Mask>> { Ok(apple::instance_masks(&p, k)?.iter().map(|x| Mask::of(x, p.w, p.h)).collect()) };
        let (people, things) = (of(Instances::Person)?, of(Instances::Foreground)?);
        Ok((f, p, people, things))
    };
    for frames in [(o.frame + 1..=last).collect::<Vec<i64>>(), (first..o.frame).rev().collect()] {
        let mut was = m.clone();
        for seen in super::looked(&frames, &see) {
            ctl.check()?;
            let (f, p, people, things) = seen?;
            // (who holds it, and what stands out with them, where it was)
            let near = |x: &Mask| { let (own, both) = x.v.iter().zip(&was.v).fold((0u64, 0u64), |(a, b), (v, u)| (a + (*u > 127) as u64, b + (*u > 127 && *v > 127) as u64)); both * 3 >= own && own > 0 };
            let mut there: Vec<Mask> = people.iter().filter(|x| near(x)).cloned().collect();
            there.extend(things.into_iter().filter(|x| near(x)));
            // (everybody whom the network of people sees: where none of them is, nothing of them is taken for the thing)
            let person = people.first().map_or_else(|| Mask::empty(p.w, p.h), |x| with(x, &people[1..]));
            if let Some(x) = there.first().map(|x| with(x, &there[1..])).and_then(|inst| again(&p, &inst, &person, &was, &held)) {
                all[(f - first) as usize] = x.clone();
                was = x
            }
            done += 1;
            (ctl.progress)(done as f64 / n as f64)
        }
    }
    let mut out = MaskTrack::new(media, stream, Subject::Objects, 1, first, w, h);
    all.iter().for_each(|m| out.push(m));
    Ok(Some(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 400;
    const H: u32 = 300;
    /// Cells over a mask are the bits of the code before (2026-12-15, kept here), which took each cell's pixels one by one: where they lie, their colours,
    /// how much of them the mask and the person have; masks in the middle and at the edges of a picture, cells of one pixel and of some, with nobody as well.
    #[test]
    fn cells_are_what_they_were_bit_for_bit() {
        fn before(p: &Picture, m: &Mask, person: Option<&Mask>) -> Option<Grid> {
            let (pw, ph) = (p.w as usize, p.h as usize);
            let (mut lo, mut hi) = ([usize::MAX; 2], [0usize; 2]);
            for (i, _) in m.v.iter().enumerate().filter(|v| *v.1 >= 64) {
                let (x, y) = (i % pw, i / pw);
                (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x + 1), hi[1].max(y + 1)]);
            }
            if lo[0] >= hi[0] {
                return None;
            }
            let e = (hi[0] - lo[0]).max(hi[1] - lo[1]) / 20 + 2;
            let (x0, y0, x1, y1) = (lo[0].saturating_sub(e), lo[1].saturating_sub(e), (hi[0] + e).min(pw), (hi[1] + e).min(ph));
            let s = (x1 - x0).max(y1 - y0).div_ceil(CELLS).max(1);
            let (w, h) = ((x1 - x0).div_ceil(s), (y1 - y0).div_ceil(s));
            let cells: Vec<([f32; 3], f32, f32)> = (0..w * h)
                .map(|i| {
                    let (cx, cy) = (x0 + i % w * s, y0 + i / w * s);
                    let (mut c, mut of, mut who, mut n) = ([0f32; 3], 0f32, 0f32, 0f32);
                    for y in cy..(cy + s).min(ph) {
                        for x in cx..(cx + s).min(pw) {
                            let o = (y * pw + x) * 4;
                            (0..3).for_each(|k| c[k] += p.bgra[o + 2 - k] as f32);
                            of += m.v[y * pw + x] as f32;
                            who += person.map_or(0.0, |q| q.v[y * pw + x] as f32);
                            n += 1.0
                        }
                    }
                    let c = c.map(|v| v / 255.0 / n.max(1.0));
                    let l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
                    ([l, (c[0] - l) * 1.6, (c[2] - l) * 1.3], of / 255.0 / n.max(1.0), who / 255.0 / n.max(1.0))
                })
                .collect();
            Some(Grid { x0, y0, s, w, h, c: cells.iter().map(|c| c.0).collect(), of: cells.iter().map(|c| c.1).collect(), who: cells.iter().map(|c| c.2).collect() })
        }
        let mut r = crate::fit::Rng::new(5);
        for (w, h) in [(90u32, 70u32), (333, 201), (901, 640)] {
            let n = (w * h) as usize;
            let p = Picture { w, h, bgra: (0..n * 4).map(|_| (r.unit() * 255.9) as u8).collect() };
            let person = Mask { w, h, v: (0..n).map(|_| (r.unit() * 255.9) as u8).collect() };
            for [x0, y0, x1, y1] in [[0.0, 0.0, 1.0, 1.0], [0.3, 0.4, 0.5, 0.9], [0.8, 0.7, 1.0, 1.0], [0.0, 0.0, 0.02, 0.03], [2.0, 2.0, 2.0, 2.0]] {
                let inside = |i: usize| { let q = [(i % w as usize) as f64 / w as f64, (i / w as usize) as f64 / h as f64]; q[0] >= x0 && q[0] < x1 && q[1] >= y0 && q[1] < y1 };
                let m = Mask { w, h, v: (0..n).map(|i| if inside(i) { 40 + (r.unit() * 200.0) as u8 } else { (r.unit() * 63.0) as u8 }).collect() };
                for who in [None, Some(&person)] {
                    let bits = |g: &Grid| (g.x0, g.y0, g.s, g.w, g.h, g.c.iter().map(|c| c.map(f32::to_bits)).collect::<Vec<_>>(), g.of.iter().chain(&g.who).map(|v| v.to_bits()).collect::<Vec<_>>());
                    let (a, b) = (Grid::new(&p, &m, who), before(&p, &m, who));
                    assert!(a.as_ref().map(bits) == b.as_ref().map(bits), "{w}x{h} {x0} {y0} {x1} {y1}, somebody: {}", who.is_some());
                }
            }
        }
    }
    /// The same cells cut again and again with what parting them costs found once are parted as each time by itself.
    #[test]
    fn cells_cut_again_are_cut_as_at_first() {
        let mut r = crate::fit::Rng::new(6);
        let (w, h) = (60, 45);
        let g = Grid { x0: 0, y0: 0, s: 1, w, h, c: (0..w * h).map(|i| [((i % w) / 20) as f32 * 0.3 + r.unit() as f32 * 0.1, 0.1, r.unit() as f32 * 0.05]).collect(), of: vec![1.0; w * h], who: vec![1.0; w * h] };
        let mut again = Cut::new(g.pairs());
        for k in 0..5 {
            let says: Vec<f32> = (0..w * h).map(|i| if i % w < 3 + k { 60.0 } else if i % w > 55 { -60.0 } else { (r.unit() as f32 - 0.5) * 6.0 }).collect();
            let (a, b) = (g.cut(&mut again, &says), g.cut(&mut Cut::new(g.pairs()), &says));
            assert!(a == b && a.iter().any(|v| *v) && a.iter().any(|v| !*v), "cut {k}");
        }
    }
    /// The cells of a grid at every pixel are what they were when every pixel of the picture was looked at (the code before, 2026-12-14, kept here):
    /// grids within the picture, at its edges and beyond them, cells of one pixel and more, what is there and is not where `inst` is about 64.
    #[test]
    fn what_a_grid_is_at_every_pixel_is_what_it_was() {
        fn before(g: &Grid, pw: usize, ph: usize, on: &[bool], inst: &Mask) -> Vec<f32> {
            let small = Mask { w: g.w as u32, h: g.h as u32, v: on.iter().map(|v| *v as u8 * 255).collect() };
            let (gw, gh) = ((g.w * g.s) as f32, (g.h * g.s) as f32);
            (0..pw * ph)
                .map(|i| {
                    let (x, y) = (i % pw, i / pw);
                    if x < g.x0 || y < g.y0 || inst.v[i] < 64 {
                        return 0.0;
                    }
                    let q = [((x - g.x0) as f32 + 0.5) / gw, ((y - g.y0) as f32 + 0.5) / gh];
                    if q[0] > 1.0 || q[1] > 1.0 { 0.0 } else { small.at(q) }
                })
                .collect()
        }
        let mut seed = 7u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let mut n = 0;
        for (pw, ph) in [(50, 40), (333, 211), (64, 300)] {
            for (x0, y0, s, w, h) in [(0, 0, 1, 50, 40), (5, 3, 3, 10, 9), (20, 10, 7, 9, 8), (0, 0, 4, 90, 60), (40, 30, 2, 200, 200), (49, 39, 1, 1, 1)] {
                if x0 >= pw || y0 >= ph {
                    continue;
                }
                let g = Grid { x0, y0, s, w, h, c: vec![[0.0; 3]; w * h], of: vec![0.0; w * h], who: vec![0.0; w * h] };
                let on: Vec<bool> = (0..w * h).map(|_| next() % 3 > 0).collect();
                let inst = Mask { w: pw as u32, h: ph as u32, v: (0..pw * ph).map(|_| [0, 63, 64, 65, 200, 255][next() % 6]).collect() };
                let (a, b) = (g.sampled(pw, ph, &on, &inst), before(&g, pw, ph, &on, &inst));
                assert_eq!(a.len(), b.len());
                assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()), "{pw}x{ph}, grid {x0} {y0} {s} {w}x{h}");
                n += a.iter().filter(|v| **v > 0.0).count();
            }
        }
        assert!(n > 10_000, "{n}");
    }
    /// Somebody seen as no detector sees them (a head, a sweater, trousers) who holds a dark round thing before them, `by` pixels to the right; the mask of
    /// the network of people (less sure of the thing, as it is of a bottle in a hand), and of them and what stands out with them.
    fn scene(by: f32) -> (Picture, Mask, Mask, impl Fn(f32, f32) -> bool) {
        let head = move |x: f32, y: f32| (x - 180.0 - by).hypot(y - 50.0) < 35.0;
        let sweater = move |x: f32, y: f32| (110.0 + by..250.0 + by).contains(&x) && (85.0..220.0).contains(&y);
        let trousers = move |x: f32, y: f32| (120.0 + by..240.0 + by).contains(&x) && (220.0..300.0).contains(&y);
        let thing = move |x: f32, y: f32| (x - 180.0 - by).hypot(y - 170.0) < 40.0;
        let rgb: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5);
                let n = (i.wrapping_mul(2654435761) >> 27) as f32 - 16.0;
                let c = if thing(x, y) { [40.0, 60.0, 140.0] } else if head(x, y) { [225.0, 180.0, 150.0] } else if sweater(x, y) { [190.0, 150.0, 100.0] } else if trousers(x, y) { [110.0, 110.0, 125.0] } else { [200.0, 205.0, 200.0] };
                c.map(|v| (v + n).clamp(0.0, 255.0) as u8)
            })
            .collect();
        let of = |sure: u8| Mask { w: W, h: H, v: (0..W * H).map(|i| { let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5); if thing(x, y) { sure } else if head(x, y) || sweater(x, y) || trousers(x, y) { 255 } else { 0 } }).collect() };
        (Picture::from_rgb(W, H, &rgb), of(200), of(255), thing)
    }
    fn overlap(m: &Mask, there: impl Fn(f32, f32) -> bool) -> f32 {
        let t = Mask { w: W, h: H, v: (0..W * H).map(|i| if there((i % W) as f32 + 0.5, (i / W) as f32 + 0.5) { 255 } else { 0 }).collect() };
        m.iou(&t)
    }
    /// Pressed on what somebody holds, it is that thing, and it is found again where it went in the next frame; pressed on what they wear, nothing is held there.
    #[test]
    fn what_somebody_holds_is_a_thing_of_its_own() {
        let (p, person, inst, thing) = scene(0.0);
        let det = || Detected::new(apple::faces(&p, false, false).unwrap());
        // (where a detector would see them)
        let seen = [Box2::new(100.0 / W as f32, 10.0 / H as f32, 160.0 / W as f32, 290.0 / H as f32)];
        let (m, held) = at(&p, &person, &inst, &seen, [180.0 / W as f32, 170.0 / H as f32], &mut det()).unwrap().expect("the thing that is held");
        assert!(overlap(&m, &thing) > 0.9, "{}", overlap(&m, &thing));
        assert!(at(&p, &person, &inst, &seen, [130.0 / W as f32, 110.0 / H as f32], &mut det()).unwrap().is_none(), "the sweater is worn, not held");
        assert!(at(&p, &person, &inst, &[Box2::new(0.0, 0.0, 0.2, 0.2)], [180.0 / W as f32, 170.0 / H as f32], &mut det()).unwrap().is_none(), "out of their reach");
        let (q, person, inst, moved) = scene(6.0);
        let n = again(&q, &inst, &person, &m, &held).expect("found again");
        assert!(overlap(&n, &moved) > 0.85, "{}", overlap(&n, &moved));
    }
    /// Somebody on a horse whom the network of people gives with the neck, the chest and the forelegs of the horse (less sure of them): what is theirs is
    /// the rider, and none of the horse beyond them.
    #[test]
    fn a_rider_is_not_the_horse() {
        let rider = |x: f32, y: f32| (x - 150.0).hypot(y - 40.0) < 18.0 || (125.0..175.0).contains(&x) && (58.0..150.0).contains(&y) || (140.0..165.0).contains(&x) && (150.0..235.0).contains(&y);
        let body = |x: f32, y: f32| ((x - 170.0) / 110.0).powi(2) + ((y - 170.0) / 40.0).powi(2) < 1.0;
        let neck = |x: f32, y: f32| (240.0..300.0).contains(&x) && y > 80.0 + (300.0 - x) * 0.3 && y < 175.0;
        let head = |x: f32, y: f32| ((x - 320.0) / 40.0).powi(2) + ((y - 95.0) / 22.0).powi(2) < 1.0;
        let legs = |x: f32, y: f32| y >= 190.0 && y < 290.0 && [90.0, 120.0, 230.0, 255.0].iter().any(|l| (x - l).abs() < 8.0);
        let fore = |x: f32, y: f32| neck(x, y) || head(x, y) || x > 215.0 && (body(x, y) || legs(x, y));
        let horse = move |x: f32, y: f32| body(x, y) || neck(x, y) || head(x, y) || legs(x, y);
        let rgb: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5);
                let n = (i.wrapping_mul(2654435761) >> 27) as f32 - 16.0;
                let c = if (x - 150.0).hypot(y - 40.0) < 18.0 { [225.0, 180.0, 150.0] } else if rider(x, y) { [40.0, 45.0, 80.0] } else if horse(x, y) { [160.0, 90.0, 45.0] } else { [90.0, 150.0, 70.0] };
                c.map(|v| (v + n).clamp(0.0, 255.0) as u8)
            })
            .collect();
        let p = Picture::from_rgb(W, H, &rgb);
        let at = |f: &dyn Fn(f32, f32) -> u8| Mask { w: W, h: H, v: (0..W * H).map(|i| f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5)).collect() };
        let person = at(&|x, y| if rider(x, y) { 255 } else if fore(x, y) { 220 } else { 0 });
        let thing = at(&|x, y| if rider(x, y) || horse(x, y) { 255 } else { 0 });
        // (where a detector would see them)
        let seen = [Box2::new(125.0 / W as f32, 22.0 / H as f32, 50.0 / W as f32, 213.0 / H as f32)];
        let own = own(&p, &person, &thing, &seen, &mut Detected::new(apple::faces(&p, false, false).unwrap()), false, true).unwrap().expect("what is theirs").0;
        assert!(overlap(&own, &rider) > 0.85, "{}", overlap(&own, &rider));
        let of_horse = (0..W * H).filter(|i| { let (x, y) = ((i % W) as f32 + 0.5, (i / W) as f32 + 0.5); fore(x, y) && !rider(x, y) && own.v[*i as usize] > 127 }).count();
        assert!(of_horse < 50, "{of_horse} places of the horse are the rider's");
    }
    /// Somebody on a horse, as a detector of bodies sees them (their joints, on the drawing of `a_rider_is_not_the_horse`): along the lines of their body they
    /// are, the head of the horse, its legs and its hindquarters are where they cannot be; of somebody standing nothing is, and where a leg is not seen it may
    /// be anywhere near.
    #[test]
    fn who_rides_is_not_where_the_horse_ends() {
        let rgb = vec![128u8; (W * H * 3) as usize];
        let p = Picture::from_rgb(W, H, &rgb);
        let of = |f: &dyn Fn(f32, f32) -> bool| Mask { w: W, h: H, v: (0..W * H).map(|i| if f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5) { 255 } else { 0 }).collect() };
        let rider = |x: f32, y: f32| (x - 150.0).hypot(y - 40.0) < 18.0 || (125.0..175.0).contains(&x) && (58.0..150.0).contains(&y) || (140.0..165.0).contains(&x) && (150.0..235.0).contains(&y);
        let horse = |x: f32, y: f32| ((x - 170.0) / 110.0).powi(2) + ((y - 170.0) / 40.0).powi(2) < 1.0 || ((x - 320.0) / 40.0).powi(2) + ((y - 95.0) / 22.0).powi(2) < 1.0 || (240.0..300.0).contains(&x) && (95.0..175.0).contains(&y);
        let mut joints = [[0f32; 3]; 19];
        for (k, x, y) in [(0, 150.0, 45.0), (5, 168.0, 65.0), (6, 132.0, 65.0), (7, 150.0, 62.0), (8, 180.0, 95.0), (9, 120.0, 95.0), (10, 185.0, 120.0), (11, 125.0, 120.0), (12, 160.0, 145.0), (13, 140.0, 145.0), (14, 150.0, 145.0), (15, 158.0, 190.0), (16, 145.0, 190.0), (17, 155.0, 232.0), (18, 148.0, 232.0)] {
            joints[k] = [x / W as f32, y / H as f32, 0.9]
        }
        let both = of(&|x, y| rider(x, y) || horse(x, y));
        let g = Grid::new(&p, &both, Some(&both)).unwrap();
        let v = body(&g, &[joints], &[], W as f32, H as f32, false).expect("a body is seen");
        let at = |x: f32, y: f32| v[g.cell([x, y]).unwrap()];
        assert_eq!([at(150.0, 100.0), at(150.0, 200.0)], [1.0, 1.0], "along the lines of their body");
        assert_eq!([at(320.0, 95.0), at(270.0, 130.0), at(75.0, 170.0)], [-1.0; 3], "the head, the neck and the hindquarters of the horse");
        let far = |m: &Mask, j: &[[f32; 3]; 19]| { let g = Grid::new(&p, m, Some(m)).unwrap(); let v = body(&g, &[*j], &[], W as f32, H as f32, false).expect("a body is seen"); v.iter().filter(|v| **v < 0.0).count() as f32 / g.who.iter().filter(|v| **v >= 0.5).count() as f32 };
        assert!(far(&both, &joints) > 2.0 * STRAY, "{}", far(&both, &joints));
        assert!(far(&of(&rider), &joints) < 0.01, "{}", far(&of(&rider), &joints));
        // (one leg is not seen: what hangs where it may be is no thing)
        let mut less = joints;
        (less[15][2], less[17][2]) = (0.0, 0.0);
        let leg = of(&|x, y| rider(x, y) || (165.0..235.0).contains(&x) && (140.0..165.0).contains(&y));
        assert!(far(&leg, &less) < 0.01, "{}", far(&leg, &less));
        // (unless they were on a horse in the frame before: then what is not seen says nothing)
        let g2 = Grid::new(&p, &leg, Some(&leg)).unwrap();
        assert!(body(&g2, &[less], &[], W as f32, H as f32, true).expect("a body is seen").iter().filter(|v| **v < 0.0).count() > 8);
        assert!(body(&g, &[[[0.0; 3]; 19]], &[], W as f32, H as f32, false).is_none(), "nobody is seen");
    }
}
