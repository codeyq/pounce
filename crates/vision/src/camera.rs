//! The camera's own motion through a clip: frame-to-frame motion of the picture as a whole, cuts, and the rolling-shutter readout time.
//!
//! Coordinates here are *centered*: origin in the middle of the picture, unit = picture height, y down. The row of a point relative to the middle
//! row, as a fraction of the picture height, is simply its y.
use crate::fit::*;
use crate::frames::*;
use crate::geom::*;
use crate::image::*;
use crate::klt::Klt;
use crate::register::{Options, Registrar, Status};
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What the camera may do between two frames.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Model {
    Translation,
    #[default]
    Similarity,
    Perspective,
    /// Turns that the camera has recorded (`gyro`).
    Gyro,
}
impl From<pn_model::StabModel> for Model {
    fn from(m: pn_model::StabModel) -> Model {
        match m {
            pn_model::StabModel::Translation => Model::Translation,
            pn_model::StabModel::Similarity => Model::Similarity,
            pn_model::StabModel::Perspective => Model::Perspective,
            pn_model::StabModel::Gyro => Model::Gyro,
            // (the film is held where it lay: shifts alone)
            pn_model::StabModel::Perforations => Model::Translation,
        }
    }
}
impl Model {
    fn dof(self) -> Dof {
        match self {
            Model::Translation | Model::Similarity => Dof::SIMILARITY,
            Model::Perspective | Model::Gyro => Dof::PERSPECTIVE,
        }
    }
}
/// Time between the first and the last row of a picture, as a fraction of the frame interval.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Readout {
    /// Global shutter, or not wanted.
    #[default]
    Off,
    Known(f64),
    /// Measured from how the picture bends while the camera shakes.
    Measure,
}
/// Motion from the previous frame to this one.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Motion {
    pub m: Mat3,
    pub confidence: f32,
    /// Nothing connects this frame with the previous one.
    pub cut: bool,
    /// Expected error of the motion at the picture border, picture heights.
    pub sigma: f32,
    /// How differently near and far parts move, as a share of the motion itself: about 0 for a camera that turns or zooms, more for one that travels.
    /// None where the picture has hardly moved.
    pub depth: Option<f32>,
}
/// Camera motion of consecutive frames. `motion[0]` belongs to frame `first` and is the identity.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraPath {
    pub first: i64,
    /// Width / height.
    pub aspect: f64,
    pub model: Model,
    /// Fraction of the frame interval; 0 = global shutter.
    pub readout: f64,
    pub motion: Vec<Motion>,
}
#[derive(Copy, Clone, Debug)]
pub struct CameraOptions {
    pub model: Model,
    /// Longest side of the working picture.
    pub size: u32,
    pub features: usize,
    pub readout: Readout,
    /// Also measure whether near and far parts move differently (for telling a travelling camera from one that turns or zooms).
    pub depth: bool,
}
impl Default for CameraOptions {
    fn default() -> Self {
        CameraOptions { model: Model::Similarity, size: 1280, features: 260, readout: Readout::Off, depth: false }
    }
}

/// Evidence of one frame, kept for the rolling-shutter solution: (previous frame, this frame), centered.
type Record = Vec<(P2, P2)>;
/// Frames in a row that may be lost (flash, whip blur) before a cut is declared.
const PATIENCE: usize = 3;
const PAIRS: usize = 110;

/// Frame-by-frame camera motion estimator.
pub struct CameraTracker {
    o: CameraOptions,
    reg: Option<Registrar>,
    /// Frames waiting for the decision whether the picture comes back.
    pending: Vec<Option<Arc<Pyramid>>>,
    path: CameraPath,
    records: Vec<Option<Record>>,
    last: Arc<Pyramid>,
    /// The last picture that has its place in the path.
    known: Arc<Pyramid>,
    probe: Option<Probe>,
    w: f64,
    h: f64,
}
/// Points followed without any assumption about common motion, for a few frames.
struct Probe {
    start: Vec<P2>,
    now: Vec<P2>,
    since: usize,
}
/// Frames a probe lives.
const PROBE: usize = 8;
impl Probe {
    fn new(g: &Pyramid, at: usize) -> Probe {
        let l = 1.min(g.levels.len() - 1);
        let k = (1u32 << l) as f64;
        let img = &g.levels[l];
        let o = CornerOptions { max: 140, spacing: img.w as f64 / 40.0, cell: img.w as f64 / 14.0, ..Default::default() };
        let start: Vec<P2> =
            corners(img, [0.0, 0.0, img.w as f64, img.h as f64], |_| true, &o).iter().map(|c| [c.p[0] * k, c.p[1] * k]).collect();
        Probe { now: start.clone(), start, since: at }
    }
    fn follow(&mut self, a: &Pyramid, b: &Pyramid) {
        let top = a.levels.len() - 1;
        let k = Klt { r: 8, top: top.min(3), bottom: 1.min(top), interp: Interp::Linear };
        let found: Vec<Option<P2>> = self
            .now
            .par_iter()
            .map_init(Default::default, |(s, buf): &mut (Scratch, Vec<f32>), p| {
                k.track_checked(a, b, *p, *p, 1.0, s, buf).filter(|h| h.ncc > 0.7).map(|h| h.p)
            })
            .collect();
        let start = std::mem::take(&mut self.start);
        self.now.clear();
        for (s, f) in start.into_iter().zip(found) {
            if let Some(f) = f {
                self.start.push(s);
                self.now.push(f);
            }
        }
    }
    /// Deviation of the upper quarter of the points from the motion they have in common, as a share of that motion. A camera that only turns or zooms
    /// moves everything alike; one that travels moves near things more than far ones.
    fn depth(&self, w: f64, h: f64) -> Option<f32> {
        if self.start.len() < 24 {
            return None;
        }
        let pairs: Vec<Pair> = self.start.iter().zip(&self.now).map(|(a, b)| Pair::new(*a, *b)).collect();
        let f = fit(
            &pairs,
            &FitOptions { dof: Dof::SIMILARITY, center: [w * 0.5, h * 0.5], radius: h * 0.5, threshold: 3.0, rounds: 150 },
            None,
        )?;
        let mut off: Vec<f64> = pairs.iter().map(|p| dist(apply(&f.matrix, p.a), p.b)).collect();
        let mut moved: Vec<f64> = pairs.iter().map(|p| dist(p.a, p.b)).collect();
        let (i, j) = (off.len() * 3 / 4, moved.len() / 2);
        let (off, moved) = (*off.select_nth_unstable_by(i, f64::total_cmp).1, *moved.select_nth_unstable_by(j, f64::total_cmp).1);
        // what tracking noise explains is not depth
        (moved > 1.5).then(|| ((off - 0.12).max(0.0) / moved) as f32)
    }
}
impl CameraTracker {
    pub fn new(first_frame: i64, first: Arc<Pyramid>, o: CameraOptions) -> CameraTracker {
        let (w, h) = (first.w() as f64, first.h() as f64);
        let path = CameraPath { first: first_frame, aspect: w / h, model: o.model, readout: 0.0, motion: vec![STILL] };
        let reg = start(&first, &o);
        let probe = o.depth.then(|| Probe::new(&first, 0));
        CameraTracker { o, reg, pending: vec![], path, records: vec![None], known: first.clone(), last: first, probe, w, h }
    }
    /// The first picture belongs to the frame `n` frames later: those before have none.
    fn begin_late(&mut self, n: usize) {
        self.path.motion.resize(1 + n, Motion { confidence: 0.0, ..STILL });
        self.records.resize_with(1 + n, || None);
        if let Some(p) = &mut self.probe {
            p.since = n
        }
    }
    /// Pixel motion -> centered.
    fn centered(&self, m: &Mat3) -> Mat3 {
        let n = scaling(1.0 / self.h, 1.0 / self.h).mul(&translation([-self.w * 0.5, -self.h * 0.5]));
        normalized(&n.mul(m).mul(&n.inverse()))
    }
    fn center_point(&self, p: P2) -> P2 {
        [(p[0] - self.w * 0.5) / self.h, (p[1] - self.h * 0.5) / self.h]
    }
    pub fn step(&mut self, cur: Arc<Pyramid>) {
        self.measure_depth(&cur);
        self.advance(cur);
    }
    fn measure_depth(&mut self, cur: &Arc<Pyramid>) {
        // index this frame will get
        let i = self.path.motion.len() + self.pending.len();
        if let Some(p) = &mut self.probe {
            p.follow(&self.last, cur);
            if i - p.since >= PROBE || p.start.len() < 24 {
                let d = p.depth(self.w, self.h);
                let since = p.since;
                for m in self.path.motion.iter_mut().skip(since + 1) {
                    m.depth = d;
                }
                self.probe = Some(Probe::new(cur, i));
            }
        }
        self.last = cur.clone();
    }
    fn advance(&mut self, cur: Arc<Pyramid>) {
        let s = self.reg.as_mut().map(|r| r.step(cur.clone()));
        match s {
            Some(s) if s.status != Status::Lost && s.confidence > 0.12 => {
                self.known = cur.clone();
                let m = self.centered(&s.motion);
                let sigma = (s.sigma / self.h) as f32;
                // the gap is crossed by the motion between its ends, spread evenly
                let gap = std::mem::take(&mut self.pending).len();
                let part = root(&m, gap + 1);
                for _ in 0..gap {
                    self.path.motion.push(Motion { m: part, confidence: 0.1, cut: false, sigma, depth: None });
                    self.records.push(None);
                }
                self.path.motion.push(Motion { m: part, confidence: s.confidence, cut: false, sigma, depth: None });
                let pairs = self.reg.as_ref().unwrap().pairs();
                let every = pairs.len().div_ceil(PAIRS).max(1);
                let record = pairs.iter().step_by(every).map(|(a, b)| (self.center_point(*a), self.center_point(*b))).collect();
                self.records.push((gap == 0 && self.o.readout != Readout::Off).then_some(record));
            }
            _ => {
                self.pending.push(Some(cur));
                if self.pending.len() > PATIENCE || self.reg.is_none() {
                    self.cut();
                }
            }
        }
    }
    /// A frame without a picture of its own: the motion across it is that between its neighbours.
    pub fn miss(&mut self) {
        self.pending.push(None);
        if self.pending.len() > PATIENCE || self.reg.is_none() {
            self.cut();
        }
    }
    /// The pending frames start something new.
    fn cut(&mut self) {
        let frames = std::mem::take(&mut self.pending);
        let mut it = frames.into_iter();
        let first = loop {
            match it.next() {
                Some(Some(f)) => break f,
                // nothing is known about frames without a picture
                Some(None) => {
                    self.path.motion.push(Motion { confidence: 0.0, ..STILL });
                    self.records.push(None);
                }
                None => {
                    self.reg = None;
                    return;
                }
            }
        };
        // one blank picture after the other (black, fog, a covered lens) is not a cut after the other
        let blank = self.reg.is_none();
        self.reg = start(&first, &self.o);
        // (nor is a picture in which nothing can be held on to but its noise, and that looks as the one before it did)
        let cut = !(blank && self.reg.is_none()) && !alike(&self.known, &first);
        self.known = first;
        self.path.motion.push(Motion { cut, confidence: 0.0, ..STILL });
        self.records.push(None);
        for f in it {
            match f {
                Some(f) => self.advance(f),
                None => self.miss(),
            }
        }
    }
    /// The finished path. Rolling shutter is solved here because it needs the motion around every frame.
    pub fn finish(mut self) -> CameraPath {
        while !self.pending.is_empty() {
            self.cut();
        }
        if let Some(d) =
            self.probe.take().filter(|p| self.path.motion.len() > p.since + 2).and_then(|p| Some((p.since, p.depth(self.w, self.h)?)))
        {
            self.path.motion.iter_mut().skip(d.0 + 1).for_each(|m| m.depth = Some(d.1));
        }
        let (mut readout, measure) = match self.o.readout {
            Readout::Off => return self.path,
            Readout::Known(r) => (r.clamp(0.0, 1.0), false),
            Readout::Measure => (0.0, true),
        };
        // the motion as the registrar measured it, which stays where no readout is found
        let found: Vec<Mat3> = self.path.motion.iter().map(|m| m.m).collect();
        // every round corrects the evidence a little better, so more of the bent rows agree and the next estimate sees them too
        for round in 0..8 {
            let (seen, motion) = self.solve(readout);
            let mut step = 0.0;
            if measure {
                step = match seen {
                    Some(d) => (readout + d).clamp(0.0, 1.0) - readout,
                    // not distinguishable from a global shutter, or not what the parts of the picture agree on
                    None if round == 0 => return self.path,
                    None => 0.0,
                };
                readout += step;
            }
            for (p, m) in self.path.motion.iter_mut().zip(motion) {
                if let Some(m) = m {
                    p.m = m;
                }
            }
            if step.abs() < 0.004 && round > 2 {
                break;
            }
        }
        if readout <= 0.0 {
            // (straight rows: the motion is what was measured, not what two frames alone fit it to be, which moves near and far things less alike)
            self.path.motion.iter_mut().zip(&found).for_each(|(p, m)| p.m = *m);
        }
        self.path.readout = readout;
        self.path
    }
    /// Frame-to-frame motions from evidence with a given readout taken out, and how much the readout should change according to the residuals
    /// (None: nothing significant).
    fn solve(&self, readout: f64) -> (Option<f64>, Vec<Option<Mat3>>) {
        let around: Vec<Around> = (0..self.path.motion.len()).map(|i| Around::of(&self.path, i)).collect();
        let k = scaling(self.h, self.h);
        // fitted in pixels, where the thresholds of `fit` are meant
        let o = FitOptions { dof: self.o.model.dof(), center: [0.0; 2], radius: 0.5 * self.h, threshold: 1.5, rounds: 80 };
        // the whole picture, and its top, bottom, left and right halves: a shutter bends every part alike, near and far things moving differently do not
        let (mut out, mut sums, mut parts) = (vec![], Sums::default(), [Sums::default(), Sums::default(), Sums::default(), Sums::default()]);
        for (i, r) in self.records.iter().enumerate() {
            let Some(r) = r else {
                out.push(None);
                continue;
            };
            let (va, vb) = (&around[i - 1], &around[i]);
            let flat: Vec<(P2, P2)> = r.iter().map(|(a, b)| (va.unroll(*a, readout), vb.unroll(*b, readout))).collect();
            let px = |p: P2| [p[0] * self.h, p[1] * self.h];
            let pairs: Vec<Pair> = flat.iter().map(|(a, b)| Pair::new(px(*a), px(*b))).collect();
            let guess = normalized(&k.mul(&self.path.motion[i].m).mul(&k.inverse()));
            let Some(f) = fit(&pairs, &o, Some(&guess)) else {
                out.push(None);
                continue;
            };
            let h = normalized(&k.inverse().mul(&f.matrix).mul(&k));
            let rows: Vec<(P2, P2, P2)> = (0..flat.len())
                .filter(|j| f.inlier[*j])
                .map(|j| {
                    let (a, b) = flat[j];
                    let (q, jac) = (apply(&h, a), jacobian(&h, a));
                    let (ga, gb) = (va.rate(r[j].0, readout), vb.rate(r[j].1, readout));
                    (b, [b[0] - q[0], b[1] - q[1]], [gb[0] - jac[0] * ga[0] - jac[1] * ga[1], gb[1] - jac[2] * ga[0] - jac[3] * ga[1]])
                })
                .collect();
            let half = |k: usize, p: &P2| match k {
                0 => p[1] < 0.0,
                1 => p[1] >= 0.0,
                2 => p[0] < 0.0,
                _ => p[0] >= 0.0,
            };
            for (k, sums) in std::iter::once((4, &mut sums)).chain(parts.iter_mut().enumerate()) {
                let rows: Vec<(P2, P2, P2)> = rows.iter().filter(|r| k == 4 || half(k, &r.0)).copied().collect();
                match self.o.model {
                    Model::Perspective => sums.add::<8>(&rows, |p| {
                        [
                            [1.0, 0.0],
                            [0.0, 1.0],
                            [-p[1], p[0]],
                            p,
                            [p[0], -p[1]],
                            [p[1], p[0]],
                            [p[0] * p[0], p[0] * p[1]],
                            [p[0] * p[1], p[1] * p[1]],
                        ]
                    }),
                    _ => sums.add::<4>(&rows, |p| [[1.0, 0.0], [0.0, 1.0], [-p[1], p[0]], p]),
                }
            }
            out.push(Some(h));
        }
        let all = sums.estimate(readout > 0.0);
        // where the halves of the picture disagree on how late its rows are, what bends them is not the shutter (or not it alone): things near and far
        // that move differently as the camera travels, below or above. Rows cannot straighten that, and a readout guessed of it bends the picture where
        // it was straight. (Measured on drawn walks: there one half says less than a tenth of the whole or the opposite; a shutter alone makes each half
        // say 0.6 to 1.5 times the whole, the top and the bottom a little apart where the readout is long, as the first estimate is a straight line.)
        let agree = |d: f64| d <= 0.0 || parts.iter().all(|p| p.estimate(true).is_none_or(|(e, sigma)| e + 3.0 * sigma >= 0.4 * d && e - 3.0 * sigma <= 2.5 * d));
        (all.filter(|(d, _)| readout > 0.0 || agree(*d)).map(|(d, _)| d), out)
    }
}
/// Least squares for one common factor: how much of the residuals late rows explain, after removing everything the motion model could explain.
#[derive(Default)]
struct Sums {
    num: f64,
    den: f64,
    res: f64,
    count: usize,
}
impl Sums {
    /// (position, residual, effect of one unit of readout) per pair; `basis`: tangent of the motion model.
    fn add<const N: usize>(&mut self, rows: &[(P2, P2, P2)], basis: impl Fn(P2) -> [P2; N]) {
        if rows.len() < N * 2 + 8 {
            return;
        }
        let mut h = [[0.0; N]; N];
        let (mut ge, mut gg) = ([0.0; N], [0.0; N]);
        for (p, e, g) in rows {
            let b = basis(*p);
            for x in 0..N {
                ge[x] += b[x][0] * e[0] + b[x][1] * e[1];
                gg[x] += b[x][0] * g[0] + b[x][1] * g[1];
                for y in 0..N {
                    h[x][y] += b[x][0] * b[y][0] + b[x][1] * b[y][1];
                }
            }
        }
        for (x, row) in h.iter_mut().enumerate() {
            row[x] += 1e-9;
        }
        let mut m = h;
        if !cholesky(&mut m, &mut ge) || !cholesky(&mut h, &mut gg) {
            return;
        }
        for (p, e, g) in rows {
            let b = basis(*p);
            let rest = |v: &P2, c: &[f64; N]| -> P2 { [0, 1].map(|k| v[k] - (0..N).map(|x| c[x] * b[x][k]).sum::<f64>()) };
            let (e, g) = (rest(e, &ge), rest(g, &gg));
            self.num += e[0] * g[0] + e[1] * g[1];
            self.den += g[0] * g[0] + g[1] * g[1];
            self.res += e[0] * e[0] + e[1] * e[1];
            self.count += 2;
        }
    }
    /// The change of the readout and its uncertainty.
    fn estimate(&self, started: bool) -> Option<(f64, f64)> {
        if self.den < 1e-12 || self.count < 200 {
            return None;
        }
        let d = self.num / self.den;
        let sigma = ((self.res - d * self.num).max(0.0) / self.count as f64 / self.den).sqrt();
        (started || (d > 0.03 && d > 5.0 * sigma)).then_some((d, sigma))
    }
}
/// The picture's motion from one frame to its neighbours: where the content of the frame is up to two frames earlier and later.
struct Around {
    /// (frames from here, frame -> there), ascending, a contiguous run around 0.
    nodes: Vec<(f64, Mat3)>,
}
impl Around {
    fn of(p: &CameraPath, i: usize) -> Around {
        let mut nodes = vec![(0.0, Mat3::ID)];
        let mut m = Mat3::ID;
        for k in 0..2 {
            if i < k || p.motion[i - k].cut || i - k == 0 {
                break;
            }
            m = compose(&inverse(&p.motion[i - k].m), &m);
            nodes.insert(0, (-(k as f64) - 1.0, m));
        }
        m = Mat3::ID;
        for k in 1..=2 {
            match p.motion.get(i + k).filter(|x| !x.cut) {
                Some(x) => m = compose(&x.m, &m),
                None => break,
            }
            nodes.push((k as f64, m));
        }
        Around { nodes }
    }
    /// Displacement after `t` frames of what is at `x` now, and its rate: the polynomial through the neighbouring positions.
    fn drift(&self, x: P2, t: f64) -> (P2, P2) {
        let (mut d, mut v) = ([0.0; 2], [0.0; 2]);
        for (i, (ti, m)) in self.nodes.iter().enumerate() {
            if *ti == 0.0 {
                continue;
            }
            let p = apply(m, x);
            let (mut w, mut dw, mut norm) = (1.0, 0.0, 1.0);
            for (j, (tj, _)) in self.nodes.iter().enumerate() {
                if j != i {
                    dw = dw * (t - tj) + w;
                    w *= t - tj;
                    norm *= ti - tj;
                }
            }
            for c in 0..2 {
                d[c] += w / norm * (p[c] - x[c]);
                v[c] += dw / norm * (p[c] - x[c]);
            }
        }
        (d, v)
    }
    /// Where a point would be with a global shutter: its row (y) is captured y readouts after the middle row.
    fn unroll(&self, x: P2, readout: f64) -> P2 {
        let d = self.drift(x, readout * x[1]).0;
        [x[0] - d[0], x[1] - d[1]]
    }
    /// Displacement per unit of readout.
    fn rate(&self, x: P2, readout: f64) -> P2 {
        let v = self.drift(x, readout * x[1]).1;
        [v[0] * x[1], v[1] * x[1]]
    }
}
/// Two pictures are the same from afar, where grain is none: brightness by parts of a sixteenth of the working size.
fn alike(a: &Pyramid, b: &Pyramid) -> bool {
    let l = 4.min(a.levels.len() - 1).min(b.levels.len() - 1);
    let (a, b) = (&a.levels[l], &b.levels[l]);
    if (a.w, a.h) != (b.w, b.h) || a.w * a.h == 0 {
        return false;
    }
    let (mut sum, mut most) = (0.0f32, 0.0f32);
    for (x, y) in a.px.iter().zip(&b.px) {
        let d = x.abs_diff(*y) as f32 / 65535.0;
        (sum, most) = (sum + d, most.max(d));
    }
    sum / (a.w * a.h) as f32 <= 0.01 && most <= 0.04
}
const STILL: Motion = Motion { m: Mat3::ID, confidence: 1.0, cut: false, sigma: 0.0, depth: None };
fn start(first: &Arc<Pyramid>, o: &CameraOptions) -> Option<Registrar> {
    Registrar::roaming(
        first.clone(),
        Options { dof: o.model.dof(), features: o.features, anchor_age: 45, threshold: 1.6, min_inliers: 12, ..Default::default() },
    )
}
/// n-th root of a small motion.
fn root(m: &Mat3, n: usize) -> Mat3 {
    if n <= 1 {
        return *m;
    }
    match Pose::from_matrix(m, [0.0; 2]) {
        Some(p) => {
            let k = 1.0 / n as f64;
            Pose {
                pos: [p.pos[0] * k, p.pos[1] * k],
                scale: p.scale.powf(k),
                rotation: p.rotation * k,
                shear: p.shear.map(|v| v * k),
                persp: p.persp.map(|v| v * k),
            }
            .matrix([0.0; 2])
        }
        None => Mat3::ID,
    }
}
impl CameraPath {
    pub fn len(&self) -> usize {
        self.motion.len()
    }
    pub fn is_empty(&self) -> bool {
        self.motion.is_empty()
    }
    /// Ranges of frames (indices, end exclusive) between cuts.
    pub fn shots(&self) -> Vec<(usize, usize)> {
        let mut edges: Vec<usize> = (0..self.motion.len()).filter(|i| *i == 0 || self.motion[*i].cut).collect();
        edges.push(self.motion.len());
        edges.windows(2).map(|w| (w[0], w[1])).filter(|w| w.1 > w.0).collect()
    }
    /// Position of each frame's content relative to the start of its shot: the product of the motions.
    pub fn accumulated(&self) -> Vec<Mat3> {
        let mut c = Mat3::ID;
        self.motion
            .iter()
            .map(|m| {
                c = if m.cut { Mat3::ID } else { compose(&m.m, &c) };
                c
            })
            .collect()
    }
    /// Displacement after `t` frames (-0.5..0.5) of what is at a centered point in frame `i`.
    pub fn drift(&self, i: usize, x: P2, t: f64) -> P2 {
        Around::of(self, i).drift(x, t).0
    }
    /// Picture velocity at a centered point of frame `i`, picture heights per frame.
    pub fn velocity(&self, i: usize, x: P2) -> P2 {
        Around::of(self, i).drift(x, 0.0).1
    }
}
/// Camera motion of frames `from..=to`.
pub fn analyze(src: &Arc<dyn VideoSource>, from: i64, to: i64, o: &CameraOptions, ctl: &Ctl) -> Result<CameraPath> {
    ensure!(from <= to, "no frames to analyse");
    let mut t: Option<CameraTracker> = None;
    read_all(src, Order::new(from, to), &Want::luma(o.size, 5), ctl, |f| {
        match (&mut t, f.concealed) {
            (Some(t), true) => t.miss(),
            (Some(t), false) => t.step(f.luma.context("no luma picture")?),
            (None, true) => {}
            (None, false) => {
                let mut x = CameraTracker::new(from, f.luma.context("no luma picture")?, *o);
                x.begin_late((f.index - from) as usize);
                t = Some(x)
            }
        }
        Ok(true)
    })?;
    Ok(t.context("no frames to analyse")?.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Layer, Scene, Texture, shake};
    fn pyr(s: &Scene, t: f64) -> Arc<Pyramid> {
        Arc::new(Pyramid::build(s.frame(t), 5))
    }
    /// A hand-held move: slow pan plus shake in position, roll and zoom. Pixels of a 960 x 540 picture.
    pub(crate) fn handheld(pan: f64, amount: f64) -> impl Fn(f64) -> Mat3 + Send + Sync + Clone {
        let (x, y, r, z) = (shake(1, 0.06, 0.25), shake(2, 0.06, 0.25), shake(3, 0.05, 0.2), shake(4, 0.02, 0.08));
        move |t| {
            about([480.0, 270.0], 1.0 + 0.004 * amount * z(t), 0.006 * amount * r(t), [pan * t + 6.0 * amount * x(t), 5.0 * amount * y(t)])
        }
    }
    fn truth(f: &impl Fn(f64) -> Mat3, i: usize) -> Mat3 {
        let n = scaling(1.0 / 540.0, 1.0 / 540.0).mul(&translation([-480.0, -270.0]));
        normalized(&n.mul(&compose(&f(i as f64), &inverse(&f(i as f64 - 1.0)))).mul(&n.inverse()))
    }
    /// RMS error of the frame-to-frame motion over the picture, pixels.
    fn error(p: &CameraPath, f: &impl Fn(f64) -> Mat3) -> f64 {
        let (mut s, mut n) = (0.0, 0);
        for i in 1..p.len() {
            let want = truth(f, i);
            for x in [[-0.6, -0.35], [0.6, -0.35], [0.0, 0.0], [-0.6, 0.35], [0.6, 0.35]] {
                s += dist(apply(&p.motion[i].m, x), apply(&want, x)).powi(2);
                n += 1;
            }
        }
        (s / n as f64).sqrt() * 540.0
    }
    fn analyse(s: &Scene, frames: usize, o: CameraOptions) -> CameraPath {
        let mut t = CameraTracker::new(0, pyr(s, 0.0), o);
        for i in 1..frames {
            t.step(pyr(s, i as f64));
        }
        t.finish()
    }
    #[test]
    fn frame_to_frame_motion_is_precise_over_a_long_pan() {
        let tex = Texture::new(31);
        let f = handheld(9.0, 1.0);
        let s = Scene::new(960, 540, vec![Layer::new(&tex, f.clone())]).noise(0.006);
        let p = analyse(&s, 90, CameraOptions::default());
        assert!(p.len() == 90 && p.shots() == vec![(0, 90)]);
        let e = error(&p, &f);
        assert!(e < 0.06, "{e} px");
    }
    #[test]
    fn flashes_are_bridged_and_cuts_are_found() {
        let (a, b) = (Texture::new(32), Texture::new(33));
        let f = handheld(2.0, 0.5);
        let s1 = Scene::new(960, 540, vec![Layer::new(&a, f.clone())]);
        let s2 = Scene::new(960, 540, vec![Layer::new(&b, f.clone())]);
        let white = Arc::new(Pyramid::build(Gray::from_fn(960, 540, |_, _| 1.0), 5));
        let mut t = CameraTracker::new(100, pyr(&s1, 0.0), CameraOptions::default());
        for i in 1..40 {
            // frames 15 and 16 are a flash, the scene changes at 25
            t.step(if i == 15 || i == 16 {
                white.clone()
            } else if i < 25 {
                pyr(&s1, i as f64)
            } else {
                pyr(&s2, i as f64)
            });
        }
        let p = t.finish();
        assert_eq!((p.len(), p.first), (40, 100));
        assert_eq!(p.shots(), vec![(0, 25), (25, 40)]);
        // the motion across the flash adds up to the true one
        let across = compose(&p.motion[17].m, &compose(&p.motion[16].m, &p.motion[15].m));
        let want = compose(&truth(&f, 17), &compose(&truth(&f, 16), &truth(&f, 15)));
        assert!(dist(apply(&across, [0.3, 0.2]), apply(&want, [0.3, 0.2])) * 540.0 < 0.15);
    }
    #[test]
    fn a_travelling_camera_with_parallax_has_no_false_cuts() {
        // near ground and far background grow at different rates for a long time, at the low contrast of log footage
        let (near, far) = (Texture::with(35, 0.25), Texture::with(36, 0.25));
        let c = [240.0, 135.0];
        let ground = Layer::new(&near, move |t| about(c, 1.006f64.powf(t), 0.0, [-0.2 * t, 0.3 * t])).shaped(vec![
            [-2000.0, 140.0],
            [2480.0, 140.0],
            [2480.0, 2000.0],
            [-2000.0, 2000.0],
        ]);
        let s =
            Scene::new(480, 270, vec![ground, Layer::new(&far, move |t| about(c, 1.001f64.powf(t), 0.0, [-0.1 * t, 0.0]))]).noise(0.002);
        let p = analyse(&s, 130, CameraOptions { size: 480, ..Default::default() });
        assert_eq!(p.shots(), vec![(0, 130)]);
        let low = p.motion.iter().map(|m| m.confidence).fold(1.0, f32::min);
        assert!(low > 0.25, "least confidence {low}");
    }
    #[test]
    fn blank_pictures_are_one_shot() {
        // 12 textured frames, 30 of plain grey, 12 textured again
        let tex = Texture::with(37, 0.4);
        let s = Scene::new(480, 270, vec![Layer::new(&tex, |t| about([240.0, 135.0], 1.0, 0.0, [0.5 * t, 0.0]))]);
        let o = CameraOptions { size: 480, ..Default::default() };
        let grey = Arc::new(Pyramid::build(Gray::from_fn(480, 270, |_, _| 0.25), 5));
        let at = |i: usize| if (12..42).contains(&i) { grey.clone() } else { pyr(&s, i as f64) };
        let mut t = CameraTracker::new(0, at(0), o);
        (1..54).for_each(|i| t.step(at(i)));
        let p = t.finish();
        assert_eq!(p.len(), 54);
        assert_eq!(p.shots(), vec![(0, 12), (12, 42), (42, 54)]);
        // blank from the start
        let mut t = CameraTracker::new(0, grey.clone(), o);
        (1..20).for_each(|_| t.step(grey.clone()));
        assert_eq!(t.finish().shots(), vec![(0, 20)]);
    }
    /// Flat pictures with grain: there is nothing to hold on to, and nothing that changes. Where they change it is a cut, and textured ones behind it are another shot.
    #[test]
    fn flat_pictures_with_grain_are_one_shot() {
        let tex = Texture::with(39, 0.4);
        let s = Scene::new(480, 270, vec![Layer::new(&tex, |t| about([240.0, 135.0], 1.0, 0.0, [0.5 * t, 0.0]))]);
        let o = CameraOptions { size: 480, ..Default::default() };
        let grain = |x: usize, y: usize, i: usize, how: f32| {
            let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (i as u32).wrapping_mul(0xC2B2_AE3D);
            h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
            (((h ^ (h >> 13)) & 0xffff) as f32 / 32767.5 - 1.0) * how
        };
        let flat = |i: usize, v: f32, how: f32| {
            Arc::new(Pyramid::build(
                Gray::from_fn(480, 270, |x, y| v as f64 + 0.1 * y / 270.0 + grain(x as usize, y as usize, i, how) as f64),
                5,
            ))
        };
        for how in [0.004f32, 0.015, 0.04, 0.1] {
            let mut t = CameraTracker::new(0, flat(0, 0.3, how), o);
            (1..60).for_each(|i| t.step(flat(i, 0.3, how)));
            assert_eq!(t.finish().shots(), vec![(0, 60)], "grain of {how}");
            let mut t = CameraTracker::new(0, flat(0, 0.3, how), o);
            (1..60).for_each(|i| {
                t.step(if i < 20 {
                    flat(i, 0.3, how)
                } else if i < 40 {
                    flat(i, 0.55, how)
                } else {
                    pyr(&s, i as f64)
                })
            });
            // (where nothing at all can be held on to, pictures without anything are one shot, whatever they are)
            let want = if how < 0.01 { vec![(0, 40), (40, 60)] } else { vec![(0, 20), (20, 40), (40, 60)] };
            assert_eq!(t.finish().shots(), want, "grain of {how}, and what it changes to");
            // (what is another picture in a small part of it is another picture)
            if how == 0.04 {
                let lit = |i: usize| {
                    Arc::new(Pyramid::build(
                        Gray::from_fn(480, 270, |x, y| {
                            0.3 + 0.1 * y / 270.0
                                + grain(x as usize, y as usize, i, how) as f64
                                + if (200.0..260.0).contains(&x) && (100.0..160.0).contains(&y) { 0.2 } else { 0.0 }
                        }),
                        5,
                    ))
                };
                let mut t = CameraTracker::new(0, flat(0, 0.3, how), o);
                (1..40).for_each(|i| t.step(if i < 20 { flat(i, 0.3, how) } else { lit(i) }));
                assert_eq!(t.finish().shots(), vec![(0, 20), (20, 40)]);
            }
        }
    }
    #[test]
    fn readout_time_is_measured_and_taken_out() {
        let tex = Texture::new(34);
        let f = handheld(1.0, 3.0);
        for readout in [0.0, 0.45, 0.8] {
            let s = Scene::new(960, 540, vec![Layer::new(&tex, f.clone())]).rolling(readout).noise(0.003);
            let p = analyse(&s, 60, CameraOptions { readout: Readout::Measure, ..Default::default() });
            assert!((p.readout - readout).abs() < 0.08, "{readout}: measured {}", p.readout);
            if readout > 0.0 {
                let plain = analyse(&s, 60, CameraOptions::default());
                let (a, b) = (error(&p, &f), error(&plain, &f));
                assert!(a < b * 0.6, "{readout}: {a} px with, {b} px without");
            }
        }
    }
}
