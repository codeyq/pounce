//! Single-point tracking with sub-pixel precision: the picture around a point is matched against a reference patch with six parameters, light
//! change included. Frame-to-frame tracking (checked backwards) only predicts; the reference removes its drift.
use crate::geom::*;
use crate::image::*;
use crate::klt::*;
use crate::register::{Status, coarse_shift};
use std::sync::Arc;

#[derive(Copy, Clone, Debug)]
pub struct PointOptions {
    /// Radius of the pattern, working pixels.
    pub pattern: usize,
    /// Largest motion per frame, working pixels.
    pub search: f64,
    /// Correlation below which a match is not believed.
    pub min_match: f32,
    pub adapt: Adapt,
}
/// When a new reference is taken from what the point looks like.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Adapt {
    /// Only the first pattern counts.
    Never,
    /// When the look has changed as a whole, and the old reference still agrees everywhere.
    #[default]
    Change,
    /// In every frame, whatever it becomes: nothing is lost because of its look, what comes in front takes it along, and small errors add up.
    Every,
}
impl Default for PointOptions {
    fn default() -> Self {
        PointOptions { pattern: 14, search: 96.0, min_match: 0.75, adapt: Adapt::Change }
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PointStep {
    /// Working pixels.
    pub p: P2,
    pub status: Status,
    pub confidence: f32,
}
struct Reference {
    t: AffineTemplate,
    /// Kept for searching after a loss.
    pyr: Arc<Pyramid>,
    at: P2,
    /// Deformation reference -> last frame.
    a: [f64; 4],
}
pub struct PointTracker {
    o: PointOptions,
    first: Reference,
    latest: Option<Reference>,
    prev: Arc<Pyramid>,
    p: P2,
    v: P2,
    lost: u32,
    /// Frames since a reference matched.
    unproven: u32,
    /// Frames since the point was found again.
    back: u32,
    s: Scratch,
    buf: Vec<f32>,
}
const FLAT: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
/// Reference and frame-to-frame results may differ by this much, pixels.
const AGREE: f64 = 1.5;
/// Frames a point may be followed without any reference matching before it counts as lost.
const GRACE: u32 = 4;

impl PointTracker {
    /// None when there is nothing to hold on to at `p` (working pixels).
    pub fn new(first: Arc<Pyramid>, p: P2, o: PointOptions) -> Option<PointTracker> {
        let mut s = Scratch::default();
        if !(p[0] >= 0.0 && p[1] >= 0.0 && p[0] <= first.w() as f64 && p[1] <= first.h() as f64) {
            return None;
        }
        Template::new(&first.levels[0], p, o.pattern, &mut s)?;
        let t = AffineTemplate::new(&first.levels[0], p, o.pattern, &mut s)?;
        let r = Reference { t, pyr: first.clone(), at: p, a: FLAT };
        Some(PointTracker { o, first: r, latest: None, prev: first, p, v: [0.0; 2], lost: 0, unproven: 0, back: u32::MAX, s, buf: vec![] })
    }
    pub fn position(&self) -> P2 {
        self.p
    }
    pub fn step(&mut self, cur: Arc<Pyramid>) -> PointStep {
        let followed = if self.lost == 0 { self.follow(&cur) } else { None };
        let seed = followed.map(|h| h.p).or_else(|| self.search(&cur));
        let found = seed.and_then(|q| self.refine(&cur, q, followed));
        let out = match found {
            Some(m) => {
                self.v = if self.lost == 0 { [m.p[0] - self.p[0], m.p[1] - self.p[1]] } else { [0.0; 2] };
                self.back = if self.lost > 0 { 0 } else { self.back.saturating_add(1) };
                self.p = m.p;
                self.lost = 0;
                self.unproven = if m.proven { 0 } else { self.unproven + 1 };
                let edge = coverage(&cur.levels[0], m.p, self.o.pattern as f64) as f32;
                let clear = 1.0 - m.covered as f32 / 6.0;
                let confidence = ((m.ncc - 0.5) / 0.45).clamp(0.0, 1.0) * edge * clear.max(0.0) * if m.proven { 1.0 } else { 0.5 };
                PointStep { p: m.p, status: if confidence > 0.55 { Status::Tracked } else { Status::Weak }, confidence }
            }
            None => {
                self.lost += 1;
                // coast for a moment, then stay
                if self.lost <= 3 {
                    self.p = [self.p[0] + self.v[0], self.p[1] + self.v[1]];
                }
                PointStep { p: self.p, status: Status::Lost, confidence: 0.0 }
            }
        };
        self.prev = cur;
        out
    }
    /// Previous frame -> this frame, through the pyramid and back.
    fn follow(&mut self, cur: &Pyramid) -> Option<Hit> {
        let top = ((self.o.search / self.o.pattern as f64).max(1.0).log2().ceil() as usize + 1).min(self.prev.levels.len() - 1);
        let k = Klt { r: self.o.pattern.min(12), top, bottom: 0, interp: Interp::Fine };
        let ahead = [self.p[0] + self.v[0], self.p[1] + self.v[1]];
        let mut best: Option<Hit> = None;
        for guess in [ahead, self.p] {
            if let Some(h) = k
                .track_checked(&self.prev, cur, self.p, guess, 0.7, &mut self.s, &mut self.buf)
                .filter(|h| h.ncc > 0.6 && dist(h.p, self.p) < self.o.search * 1.5)
            {
                if best.is_none_or(|b| h.ncc > b.ncc) {
                    best = Some(h);
                }
            }
            if best.is_some_and(|b| b.ncc > 0.9) {
                break;
            }
        }
        best
    }
    /// After a loss, or when following failed: look for a reference around the expected place. Strict on purpose: a wrong answer here starts a
    /// confident track of the wrong thing, so the pattern must match without any freedom but position, and so must its wider surroundings.
    fn search(&mut self, cur: &Pyramid) -> Option<P2> {
        let reach = (self.o.search * (1.0 + self.lost as f64 * 0.25)).min(cur.w() as f64 * 0.4);
        let r = self.o.pattern as f64 * 1.6;
        let o = Align { interp: Interp::Fine, steps: 20, eps: 0.01, reach: self.o.pattern as f64 };
        let mut best: Option<(f32, P2)> = None;
        for f in [self.latest.as_ref(), Some(&self.first)].into_iter().flatten() {
            let (a, c) = (f.a, f.at);
            let m =
                Mat3([a[0], a[1], self.p[0] - a[0] * c[0] - a[1] * c[1], a[2], a[3], self.p[1] - a[2] * c[0] - a[3] * c[1], 0.0, 0.0, 1.0]);
            let square = [[c[0] - r, c[1] - r], [c[0] + r, c[1] - r], [c[0] + r, c[1] + r], [c[0] - r, c[1] + r]];
            let Some(d) = coarse_shift(&f.pyr, &m, &square, cur, 18.0, reach / cur.w() as f64) else { continue };
            let q = [self.p[0] + d[0], self.p[1] + d[1]];
            let det = a[0] * a[3] - a[1] * a[2];
            if det.abs() < 0.05 {
                continue;
            }
            let inv = [a[3] / det, -a[1] / det, -a[2] / det, a[0] / det];
            let Some(t) = Template::warped(&f.pyr.levels[0], c, inv, self.o.pattern) else { continue };
            let Some(h) = t.align(&cur.levels[0], q, &o, &mut self.s, &mut self.buf).filter(|h| h.converged && h.ncc > 0.9) else {
                continue;
            };
            let wide = Template::warped(&f.pyr.levels[0], c, inv, self.o.pattern * 3 / 2);
            let context = wide.map(|t| t.score(&cur.levels[0], h.p, &mut self.s, &mut self.buf)).unwrap_or(1.0);
            if context > 0.8 && best.is_none_or(|b| h.ncc > b.0) {
                best = Some((h.ncc, h.p));
            }
        }
        best.map(|b| b.1)
    }
    /// Position against the references; the frame-to-frame result stands in for a few frames when none matches.
    fn refine(&mut self, cur: &Arc<Pyramid>, q: P2, followed: Option<Hit>) -> Option<Match> {
        let img = &cur.levels[0];
        let mut best: Option<(AffineHit, bool)> = None;
        // the first reference carries no accumulated error: it wins whenever it matches
        for (f, is_first) in [(Some(&self.first), true), (self.latest.as_ref(), false)] {
            let Some(f) = f else { continue };
            let Some(h) = f.t.align(img, q, f.a, 30, &mut self.buf) else { continue };
            let near = dist(h.p, q) <= if followed.is_some() { AGREE } else { self.o.pattern as f64 * 0.5 };
            // between two frames a pattern does not change its shape much
            let calm = h.a.iter().zip(&f.a).all(|(x, y)| (x - y).abs() < 0.2);
            // an alignment that is still moving must look better to be believed
            if !near || !calm || h.ncc < self.o.min_match + if h.converged { 0.0 } else { 0.1 } {
                continue;
            }
            if best.as_ref().is_none_or(|b| h.ncc > b.0.ncc + 0.03) {
                best = Some((h, is_first));
            }
        }
        if let Some((h, is_first)) = best {
            let f = if is_first { &mut self.first } else { self.latest.as_mut()? };
            f.a = h.a;
            let covered = f.t.covered(img, &h, &mut self.buf);
            // the appearance is changing as a whole, the old reference still agrees everywhere, and the point has been safe for a while
            let renew = match self.o.adapt {
                Adapt::Never => false,
                Adapt::Change => h.ncc < 0.9 && covered == 0 && self.back > 5 && followed.is_some_and(|f| f.ncc > 0.92),
                Adapt::Every => followed.is_some_and(|f| f.ncc > 0.8),
            };
            if renew {
                self.renew(cur, h.p);
            }
            return Some(Match { p: h.p, ncc: h.ncc, covered, proven: true });
        }
        let f = followed.filter(|f| f.ncc > 0.85 && self.unproven < GRACE && self.back > GRACE)?;
        Some(Match { p: f.p, ncc: f.ncc * 0.9, covered: 0, proven: false })
    }
    fn renew(&mut self, cur: &Arc<Pyramid>, p: P2) {
        // a patch half outside the picture must not become the reference
        if coverage(&cur.levels[0], p, self.o.pattern as f64 + 2.0) < 0.95 {
            return;
        }
        if let Some(t) = AffineTemplate::new(&cur.levels[0], p, self.o.pattern, &mut self.s) {
            self.latest = Some(Reference { t, pyr: cur.clone(), at: p, a: FLAT });
        }
    }
}
struct Match {
    p: P2,
    ncc: f32,
    /// Parts of the pattern hidden by something else.
    covered: usize,
    /// Confirmed by a reference.
    proven: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::*;
    fn pyr(s: &Scene, t: f64) -> Arc<Pyramid> {
        Arc::new(Pyramid::build(s.frame(t), 5))
    }
    /// RMS and worst error of a point that starts at `p`, frames that were reported lost.
    fn run(s: &Scene, truth: impl Fn(f64) -> Mat3, p: P2, n: usize) -> (f64, f64, usize) {
        let mut t = PointTracker::new(pyr(s, 0.0), p, PointOptions::default()).unwrap();
        let world = apply(&inverse(&truth(0.0)), p);
        let (mut sum, mut worst, mut lost, mut count) = (0.0, 0.0f64, 0, 0);
        for i in 1..n {
            let st = t.step(pyr(s, i as f64));
            if st.status == Status::Lost {
                lost += 1;
                continue;
            }
            let e = dist(st.p, apply(&truth(i as f64), world));
            sum += e * e;
            count += 1;
            worst = worst.max(e);
        }
        ((sum / count.max(1) as f64).sqrt(), worst, lost)
    }
    fn corner(s: &Scene, around: P2) -> P2 {
        let g = s.frame(0.0);
        let c = corners(&g, [around[0] - 60.0, around[1] - 60.0, around[0] + 60.0, around[1] + 60.0], |_| true, &CornerOptions::default());
        c.iter().max_by(|a, b| a.score.total_cmp(&b.score)).unwrap().p
    }
    #[test]
    fn rotation_zoom_light_and_noise_stay_under_a_tenth_of_a_pixel() {
        let tex = Texture::new(21);
        let truth = |t: f64| {
            about([480.0, 270.0], 1.0 + 0.2 * (t * 0.12).sin(), 0.4 * (t * 0.06).sin(), [40.0 * (t * 0.1).sin(), 25.0 * (t * 0.14).sin()])
        };
        let s = Scene::new(960, 540, vec![Layer::new(&tex, truth)]).noise(0.006).light(|t| (1.0 - 0.3 * (t * 0.05).sin() as f32, 0.04));
        let p = corner(&s, [430.0, 250.0]);
        let (rms, worst, lost) = run(&s, truth, p, 50);
        assert!(rms < 0.1 && worst < 0.3 && lost == 0, "rms {rms} worst {worst} lost {lost}");
    }
    #[test]
    fn found_again_after_a_full_occlusion() {
        let tex = Texture::new(22);
        let other = Texture::new(23);
        let truth = |t: f64| translation([2.0 * t, 0.5 * t]);
        // a bar crosses the point between frames 12 and 22
        let bar = Layer::new(&other, |t| translation([-260.0 + 45.0 * t, 0.0])).shaped(vec![
            [0.0, 0.0],
            [330.0, 0.0],
            [330.0, 540.0],
            [0.0, 540.0],
        ]);
        let s = Scene::new(960, 540, vec![bar, Layer::new(&tex, truth)]);
        let p = corner(&s, [480.0, 270.0]);
        let mut t = PointTracker::new(pyr(&s, 0.0), p, PointOptions::default()).unwrap();
        let mut states = vec![];
        for i in 1..34 {
            let st = t.step(pyr(&s, i as f64));
            let e = dist(st.p, apply(&truth(i as f64), p));
            states.push((i, st.status, e));
        }
        assert!(states.iter().any(|s| s.1 == Status::Lost), "never reported lost");
        let last = states.last().unwrap();
        assert!(last.1 == Status::Tracked && last.2 < 0.15, "{last:?}");
        // what is reported as tracked is right
        assert!(states.iter().filter(|s| s.1 == Status::Tracked).all(|s| s.2 < 0.6), "{states:?}");
    }
    #[test]
    fn refuses_flat_or_outside_starts() {
        let flat = Arc::new(Pyramid::build(Gray::from_fn(200, 200, |_, _| 0.4), 3));
        assert!(PointTracker::new(flat.clone(), [100.0, 100.0], PointOptions::default()).is_none());
        assert!(PointTracker::new(flat, [-5.0, 100.0], PointOptions::default()).is_none());
    }
}
