//! Tracking jobs over clips: a region (cloud of features), or single points, followed forwards and backwards from a reference frame.
use crate::fit::Dof;
use crate::frames::*;
use crate::geom::*;
use crate::image::Pyramid;
use crate::point::*;
use crate::register::*;
use crate::track::*;
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

#[derive(Copy, Clone, Debug)]
pub struct TrackOptions {
    pub dof: Dof,
    /// Longest side of the working picture.
    pub size: u32,
    /// Features in the region.
    pub features: usize,
    /// Tolerance for parts that do not move like a plane (faces, cloth), in thousandths of the region radius.
    pub looseness: f64,
}
impl Default for TrackOptions {
    fn default() -> Self {
        TrackOptions { dof: Dof::SIMILARITY, size: 1920, features: 200, looseness: 6.0 }
    }
}
/// Interactive region tracker: one frame at a time, in any direction.
pub struct CloudTracker {
    r: Registrar,
    w: f64,
    h: f64,
    reference: i64,
    /// Motion up to the last frame that was looked at.
    last: Mat3,
}
impl CloudTracker {
    /// `first` shows `region` at source frame `reference`.
    pub fn new(first: Arc<Pyramid>, reference: i64, region: &Region, o: &TrackOptions) -> Result<CloudTracker> {
        CloudTracker::behind(first, reference, region, o, &[])
    }
    /// The same where something lies in front (outlines, normalized).
    pub fn behind(first: Arc<Pyramid>, reference: i64, region: &Region, o: &TrackOptions, hidden: &[Vec<P2>]) -> Result<CloudTracker> {
        let (w, h) = (first.w() as f64, first.h() as f64);
        let outline = region.outline_px(w, h);
        let radius = (area(&outline) / std::f64::consts::PI).sqrt();
        ensure!(radius >= 4.0, "the region is too small to track");
        let c = region.center();
        let patch = if radius < 40.0 { 7 } else { 10 };
        let ro = crate::register::Options {
            dof: o.dof,
            features: o.features,
            patch,
            threshold: (radius * o.looseness / 1000.0).clamp(1.2, 5.0),
            ..Default::default()
        };
        let r = Registrar::behind(first, outline, [c[0] * w, c[1] * h], ro, pixels(hidden, w, h))
            .context("the region has too little texture to track: enlarge it or add points by hand")?;
        Ok(CloudTracker { r, w, h, reference, last: Mat3::ID })
    }
    /// What lies in front in the next picture (outlines, normalized).
    pub fn hide(&mut self, what: &[Vec<P2>]) {
        self.r.hide(pixels(what, self.w, self.h))
    }
    pub fn step(&mut self, frame: i64, cur: Arc<Pyramid>) -> PlaneSample {
        let s = self.r.step(cur);
        self.last = px_to_unit(&s.matrix, self.w, self.h);
        PlaneSample {
            frame,
            matrix: self.last.0,
            status: s.status,
            confidence: s.confidence,
            inliers: s.inliers as u32,
            visible: s.visible as u32,
            residual: (s.rms / self.h * 1000.0) as f32,
        }
    }
    /// A frame without a picture: nothing is known about it, and nothing is forgotten.
    pub fn missed(&self, frame: i64) -> PlaneSample {
        PlaneSample { frame, matrix: self.last.0, status: Status::Lost, confidence: 0.0, inliers: 0, visible: 0, residual: 0.0 }
    }
    /// The state at the reference frame.
    pub fn start(&self) -> PlaneSample {
        let n = self.r.points().len() as u32;
        PlaneSample {
            frame: self.reference,
            matrix: Mat3::ID.0,
            status: Status::Tracked,
            confidence: 1.0,
            inliers: n,
            visible: n,
            residual: 0.0,
        }
    }
    /// The features as they lie in the current frame.
    pub fn points(&self) -> &[TrackPoint] {
        self.r.points()
    }
    /// Adds a point at a normalized position of the current frame; returns its id.
    pub fn add_point(&mut self, p: P2) -> Result<u32> {
        self.r.add_point(p).context("nothing to track here: the picture is flat or only an edge")
    }
    /// Removes points by what they look like now (position, state, id); returns how many.
    pub fn remove_points(&mut self, f: impl Fn(&TrackPoint) -> bool) -> usize {
        self.r.remove_points(f)
    }
}
fn pixels(v: &[Vec<P2>], w: f64, h: f64) -> Vec<Vec<P2>> {
    v.iter().map(|o| o.iter().map(|p| [p[0] * w, p[1] * h]).collect()).collect()
}
fn gray(f: Frame) -> Result<Arc<Pyramid>> {
    f.luma.context("no luma picture")
}
/// The frame something is followed from.
pub(crate) fn start(src: &Arc<dyn VideoSource>, i: i64, want: &Want) -> Result<Frame> {
    let f = grab(src, i, want)?;
    ensure!(!f.concealed, "the picture of frame {i} is damaged; start from another one");
    Ok(f)
}
fn checked(src: &dyn VideoSource, reference: i64, from: i64, to: i64) -> Result<()> {
    let n = src.frame_count();
    ensure!(
        from <= reference && reference <= to && from >= 0 && to < n,
        "frames {from}..{to} with reference {reference} do not fit a source of {n} frames"
    );
    Ok(())
}

/// Follows `region` from source frame `reference` through `from..=to`. `seen` is called for every finished frame (live display) and may stop the
/// job by returning false: what exists is kept. Gaps are bridged; `PlaneTrack::unreliable` tells where to look.
pub fn track_region(
    src: &Arc<dyn VideoSource>,
    region: &Region,
    reference: i64,
    from: i64,
    to: i64,
    o: &TrackOptions,
    ctl: &Ctl,
    seen: impl FnMut(&PlaneSample, &[TrackPoint]) -> bool,
) -> Result<PlaneTrack> {
    track_behind(src, region, reference, from, to, o, &|_| vec![], ctl, seen)
}
/// The same where something lies in front: `hidden` says what of a source frame is not to be looked at (outlines, normalized).
#[allow(clippy::too_many_arguments)]
pub fn track_behind(
    src: &Arc<dyn VideoSource>,
    region: &Region,
    reference: i64,
    from: i64,
    to: i64,
    o: &TrackOptions,
    hidden: &dyn Fn(i64) -> Vec<Vec<P2>>,
    ctl: &Ctl,
    seen: impl FnMut(&PlaneSample, &[TrackPoint]) -> bool,
) -> Result<PlaneTrack> {
    track_chosen(src, region, reference, from, to, o, &Chosen::default(), hidden, ctl, seen)
}
/// What somebody says of the features in a region, as it lies in the reference frame (normalized).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    /// Places with a radius (in heights of the picture) where no feature counts; they go where the region goes.
    pub leave_out: Vec<(P2, f64)>,
    /// Features that are there besides.
    pub add: Vec<P2>,
}
impl Chosen {
    /// The places that are left out, moved by what the region did.
    fn outlines(&self, m: &Mat3, aspect: f64) -> Vec<Vec<P2>> {
        let ring = |(c, r): &(P2, f64)| (0..16).map(|i| (i as f64 / 16.0 * std::f64::consts::TAU).sin_cos()).map(|(s, k)| apply(m, [c[0] + k * r / aspect, c[1] + s * r])).collect();
        self.leave_out.iter().map(ring).collect()
    }
    fn tracker(&self, first: Arc<Pyramid>, reference: i64, region: &Region, o: &TrackOptions, hidden: Vec<Vec<P2>>) -> Result<CloudTracker> {
        let aspect = first.w() as f64 / first.h() as f64;
        let out: Vec<Vec<P2>> = self.outlines(&Mat3::ID, aspect);
        let mut t = CloudTracker::behind(first, reference, region, o, &[hidden, out].concat())?;
        // (also those that were only near enough to be measured)
        let out = &self.leave_out;
        t.remove_points(|p| out.iter().any(|(c, r)| ((p.p[0] - c[0]) * aspect).hypot(p.p[1] - c[1]) <= *r));
        for p in &self.add {
            t.add_point(*p)?;
        }
        ensure!(t.points().len() >= 3, "{} feature(s) are left in the region: leave fewer out, or add some", t.points().len());
        Ok(t)
    }
}
/// The features that a region would be followed by, in a frame.
pub fn features(src: &Arc<dyn VideoSource>, region: &Region, reference: i64, o: &TrackOptions, chosen: &Chosen) -> Result<Vec<TrackPoint>> {
    let first = gray(start(src, reference, &Want::luma(o.size, 5))?)?;
    Ok(chosen.tracker(first, reference, region, o, vec![])?.points().to_vec())
}
/// The same with a word about its features.
#[allow(clippy::too_many_arguments)]
pub fn track_chosen(
    src: &Arc<dyn VideoSource>,
    region: &Region,
    reference: i64,
    from: i64,
    to: i64,
    o: &TrackOptions,
    chosen: &Chosen,
    hidden: &dyn Fn(i64) -> Vec<Vec<P2>>,
    ctl: &Ctl,
    mut seen: impl FnMut(&PlaneSample, &[TrackPoint]) -> bool,
) -> Result<PlaneTrack> {
    checked(src.as_ref(), reference, from, to)?;
    let want = Want::luma(o.size, 5);
    let first = gray(start(src, reference, &want)?)?;
    let (w, h) = (first.w() as f64, first.h() as f64);
    let radius = (area(&region.outline_px(w, h)) / std::f64::consts::PI).sqrt() / h;
    let mut out = PlaneTrack { reference, aspect: w / h, center: region.center(), radius, dof: o.dof, samples: vec![] };
    let total = (to - from).max(1) as f64;
    let mut done = 0.0;
    let mut go = true;
    for end in [to, from] {
        if end == reference || !go {
            continue;
        }
        let mut t = chosen.tracker(first.clone(), reference, region, o, hidden(reference))?;
        out.push(t.start());
        let base = done;
        let progress = |p: f64| (ctl.progress)((base + p * (end - reference).abs() as f64) / total);
        let dir = (end - reference).signum();
        read_all(src, Order::new(reference + dir, end), &want, &Ctl { progress: &progress, cancelled: ctl.cancelled }, |f| {
            let i = f.index;
            t.hide(&[hidden(i), chosen.outlines(&t.last, w / h)].concat());
            let s = if f.concealed { t.missed(i) } else { t.step(i, gray(f)?) };
            out.push(s);
            go = seen(&s, t.points());
            Ok(go)
        })?;
        done += (end - reference).abs() as f64;
    }
    if out.samples.is_empty() {
        out.push(chosen.tracker(first, reference, region, o, hidden(reference))?.start());
    }
    out.fill_gaps();
    Ok(out)
}
/// Follows single points (normalized positions at `reference`) through `from..=to`. `seen` is called for every finished frame with where the points
/// are there, and may stop the job by returning false: what exists is kept.
pub fn track_points(
    src: &Arc<dyn VideoSource>,
    points: &[P2],
    reference: i64,
    from: i64,
    to: i64,
    size: u32,
    o: &PointOptions,
    ctl: &Ctl,
    mut seen: impl FnMut(i64, &[PointSample]) -> bool,
) -> Result<Vec<PointTrack>> {
    checked(src.as_ref(), reference, from, to)?;
    ensure!(!points.is_empty(), "no points to track");
    let want = Want::luma(size, 5);
    let first = gray(start(src, reference, &want)?)?;
    let (w, h) = (first.w() as f64, first.h() as f64);
    let start = PointSample { frame: reference, p: [0.0; 2], status: Status::Tracked, confidence: 1.0 };
    let mut out: Vec<PointTrack> =
        points.iter().map(|p| PointTrack { reference, aspect: w / h, samples: vec![PointSample { p: *p, ..start }] }).collect();
    let total = (to - from).max(1) as f64;
    let (mut done, mut go) = (0.0, true);
    for end in [to, from] {
        if end == reference || !go {
            continue;
        }
        let mut t = points
            .iter()
            .map(|p| {
                PointTracker::new(first.clone(), [p[0] * w, p[1] * h], *o)
                    .with_context(|| format!("nothing to track at ({:.3}, {:.3}): the picture is flat or only an edge there", p[0], p[1]))
            })
            .collect::<Result<Vec<_>>>()?;
        let base = done;
        let progress = |p: f64| (ctl.progress)((base + p * (end - reference).abs() as f64) / total);
        let dir = (end - reference).signum();
        let mut last: Vec<P2> = points.to_vec();
        read_all(src, Order::new(reference + dir, end), &want, &Ctl { progress: &progress, cancelled: ctl.cancelled }, |f| {
            let i = f.index;
            let g = (!f.concealed).then(|| gray(f)).transpose()?;
            let mut now = Vec::with_capacity(t.len());
            for ((t, o), last) in t.iter_mut().zip(&mut out).zip(&mut last) {
                let s = match &g {
                    Some(g) => {
                        let s = t.step(g.clone());
                        *last = [s.p[0] / w, s.p[1] / h];
                        PointSample { frame: i, p: *last, status: s.status, confidence: s.confidence }
                    }
                    // nothing to look at
                    None => PointSample { frame: i, p: *last, status: Status::Lost, confidence: 0.0 },
                };
                o.samples.push(s);
                now.push(s);
            }
            go = seen(i, &now);
            Ok(go)
        })?;
        done += (end - reference).abs() as f64;
    }
    for t in &mut out {
        t.samples.sort_by_key(|s| s.frame);
        bridge(t);
    }
    Ok(out)
}
/// Straight motion across frames on which a point was lost.
fn bridge(t: &mut PointTrack) {
    let found: Vec<usize> = (0..t.samples.len()).filter(|i| t.samples[*i].status != Status::Lost).collect();
    for w in found.windows(2).filter(|w| w[1] > w[0] + 1) {
        let (a, b) = (t.samples[w[0]].p, t.samples[w[1]].p);
        for i in w[0] + 1..w[1] {
            let x = (i - w[0]) as f64 / (w[1] - w[0]) as f64;
            t.samples[i].p = [a[0] + (b[0] - a[0]) * x, a[1] + (b[1] - a[1]) * x];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What is left out lies on the region: where that went, turned and grew, its places are.
    #[test]
    fn what_is_left_out_lies_on_the_region() {
        let c = Chosen { leave_out: vec![([0.5, 0.5], 0.1)], add: vec![] };
        let mid = |o: &[P2]| o.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / o.len() as f64, a[1] + p[1] / o.len() as f64]);
        let here = &c.outlines(&Mat3::ID, 2.0)[0];
        assert!((mid(here)[0] - 0.5).abs() < 1e-9 && here.iter().all(|p| (((p[0] - 0.5) * 2.0).hypot(p[1] - 0.5) - 0.1).abs() < 1e-9), "a circle of the picture");
        let there = &c.outlines(&Mat3([2.0, 0.0, -0.4, 0.0, 2.0, -0.6, 0.0, 0.0, 1.0]), 2.0)[0];
        let m = mid(there);
        assert!((m[0] - 0.6).abs() < 1e-9 && (m[1] - 0.4).abs() < 1e-9, "{m:?}");
        assert!(there.iter().all(|p| (((p[0] - m[0]) * 2.0).hypot(p[1] - m[1]) - 0.2).abs() < 1e-9), "twice as large");
    }
}
