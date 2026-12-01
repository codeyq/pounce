//! Tracking an object by its box. Two trackers work together: a cloud of features, which is exact on anything that keeps its shape and unmoved by
//! things passing in front, and Vision's object tracker, which still recognizes an object that turns or deforms. The cloud leads while it is sure of
//! itself; otherwise Vision does, corrected by how its boxes differed from the cloud's, and the cloud starts again from there.
use crate::apple::BoxTracker;
use crate::fit::Dof;
use crate::frames::*;
use crate::geom::*;
use crate::image::Pyramid;
use crate::register::{Options, Registrar, Status};
use crate::track::{PlaneSample, PlaneTrack};
use pn_base::*;
use pn_media::VideoSource;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxSample {
    pub frame: i64,
    pub bounds: Box2,
    pub status: Status,
    /// 0..1
    pub confidence: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxTrack {
    pub reference: i64,
    /// Width / height of the picture.
    pub aspect: f64,
    /// Ascending.
    pub samples: Vec<BoxSample>,
}
impl BoxTrack {
    pub fn at(&self, frame: i64) -> Option<&BoxSample> {
        self.samples.binary_search_by_key(&frame, |s| s.frame).ok().map(|i| &self.samples[i])
    }
    /// Position and size as a plane track, for driving windows (`PlaneTrack::window_keys`).
    pub fn plane(&self) -> Option<PlaneTrack> {
        let r = self.at(self.reference)?.bounds;
        let c = r.center().map(|v| v as f64);
        let dof = Dof { rotate: false, ..Dof::SIMILARITY };
        let mut t = PlaneTrack {
            reference: self.reference,
            aspect: self.aspect,
            center: c,
            radius: ((r.w as f64 * self.aspect * r.h as f64) / std::f64::consts::PI).sqrt(),
            dof,
            samples: vec![],
        };
        for s in &self.samples {
            let k = ((s.bounds.w * s.bounds.h) as f64 / (r.w * r.h).max(1e-9) as f64).sqrt();
            let d = s.bounds.center();
            let m = about(c, k, 0.0, [d[0] as f64 - c[0], d[1] as f64 - c[1]]);
            t.push(PlaneSample {
                frame: s.frame,
                matrix: m.0,
                status: s.status,
                confidence: s.confidence,
                inliers: 0,
                visible: 0,
                residual: 0.0,
            });
        }
        Some(t)
    }
}

/// Confidence from which the cloud alone decides.
const SURE: f32 = 0.6;
/// Frames of doubt after which the cloud starts again.
const RESEED: u32 = 3;
pub struct ObjectTracker {
    vision: Option<BoxTracker>,
    cloud: Option<Registrar>,
    /// Box the cloud started from.
    seed: Box2,
    now: Box2,
    /// Cloud box against Vision box: center offset in units of the box, size ratios.
    bias: [f32; 4],
    doubt: u32,
}
fn quad(b: &Box2, w: f64, h: f64) -> Vec<P2> {
    let (x0, y0, x1, y1) = (b.x as f64 * w, b.y as f64 * h, b.r() as f64 * w, b.b() as f64 * h);
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}
fn seed_cloud(g: &Arc<Pyramid>, b: &Box2) -> Option<Registrar> {
    let (w, h) = (g.w() as f64, g.h() as f64);
    let c = b.center();
    let dof = Dof { rotate: false, ..Dof::SIMILARITY };
    let radius = ((b.w as f64 * w * b.h as f64 * h) / std::f64::consts::PI).sqrt();
    let o = Options {
        dof,
        features: 150,
        patch: if radius < 40.0 { 7 } else { 10 },
        threshold: (radius * 0.02).clamp(1.5, 4.0),
        min_inliers: 5,
        ..Default::default()
    };
    Registrar::new(g.clone(), quad(b, w, h), [c[0] as f64 * w, c[1] as f64 * h], o)
}
impl ObjectTracker {
    /// `p` and `g` show the same frame; the object fills `b`.
    pub fn new(p: &Picture, g: &Arc<Pyramid>, b: Box2) -> Result<ObjectTracker> {
        let b = b.clamped();
        ensure!(b.w * p.w as f32 >= 8.0 && b.h * p.h as f32 >= 8.0, "the box is too small to track");
        let cloud = seed_cloud(g, &b);
        let vision = BoxTracker::new(p, &b).ok();
        ensure!(cloud.is_some() || vision.is_some(), "nothing to track in this box");
        Ok(ObjectTracker { vision, cloud, seed: b, now: b, bias: [0.0, 0.0, 1.0, 1.0], doubt: 0 })
    }
    pub fn step(&mut self, p: &Picture, g: &Arc<Pyramid>) -> Result<(Box2, Status, f32)> {
        let cloud = self.cloud.as_mut().map(|r| {
            let s = r.step(g.clone());
            let (w, h) = (g.w() as f64, g.h() as f64);
            let b = bounds(&quad(&self.seed, w, h).iter().map(|q| apply(&s.matrix, *q)).collect::<Vec<_>>());
            (
                Box2::new((b[0] / w) as f32, (b[1] / h) as f32, ((b[2] - b[0]) / w) as f32, ((b[3] - b[1]) / h) as f32),
                s.confidence,
                s.status,
            )
        });
        let vision = match &mut self.vision {
            Some(v) => v.next(p)?,
            None => None,
        };
        if vision.is_none() {
            self.vision = None;
        }
        let sure = cloud.filter(|c| c.1 >= SURE && c.2 != Status::Lost && sane(&c.0, &self.now));
        let (b, status, confidence) = match (sure, vision) {
            (Some(c), v) => {
                if let Some((v, _)) = v.filter(|v| v.0.iou(&c.0) > 0.3) {
                    // slowly: Vision's boxes are nervous
                    let (a, o) = (c.0.center(), v.center());
                    let fresh =
                        [(a[0] - o[0]) / v.w.max(1e-4), (a[1] - o[1]) / v.h.max(1e-4), c.0.w / v.w.max(1e-4), c.0.h / v.h.max(1e-4)];
                    for (b, f) in self.bias.iter_mut().zip(fresh) {
                        *b += (f - *b) * 0.15;
                    }
                }
                self.doubt = 0;
                (c.0, c.2, c.1)
            }
            (None, Some((v, conf))) if conf > 0.25 => {
                let o = v.center();
                let b = Box2::centered([o[0] + self.bias[0] * v.w, o[1] + self.bias[1] * v.h], v.w * self.bias[2], v.h * self.bias[3]);
                // between frames an object does not jump in size
                let b = if sane(&b, &self.now) { self.now.lerp(&b, 0.7) } else { self.now.lerp(&b, 0.3) };
                self.doubt += 1;
                (b, if conf > 0.6 { Status::Tracked } else { Status::Weak }, conf * 0.8)
            }
            (None, _) => {
                self.doubt += 1;
                match cloud.filter(|c| c.2 != Status::Lost && sane(&c.0, &self.now)) {
                    Some(c) => (c.0, Status::Weak, c.1),
                    None => (self.now, Status::Lost, 0.0),
                }
            }
        };
        self.now = b;
        if self.doubt >= RESEED && status != Status::Lost {
            if let Some(r) = seed_cloud(g, &b.clamped()) {
                (self.cloud, self.seed, self.doubt) = (Some(r), b.clamped(), 0);
            }
        }
        Ok((b, status, confidence))
    }
}
/// A plausible next box.
fn sane(b: &Box2, last: &Box2) -> bool {
    let k = (b.w * b.h / (last.w * last.h).max(1e-9)).sqrt();
    let (a, c) = (b.center(), last.center());
    (0.7..1.43).contains(&k) && (a[0] - c[0]).abs() < last.w.max(0.1) && (a[1] - c[1]).abs() < last.h.max(0.1)
}
/// Follows the object in `b` from `reference` through `from..=to`. `view` must be a display view. `seen` may stop the job; what exists is kept.
pub fn track_box(
    src: &Arc<dyn VideoSource>,
    b: Box2,
    reference: i64,
    from: i64,
    to: i64,
    view: View,
    ctl: &Ctl,
    mut seen: impl FnMut(&BoxSample) -> bool,
) -> Result<BoxTrack> {
    let n = src.frame_count();
    ensure!(
        from <= reference && reference <= to && from >= 0 && to < n,
        "frames {from}..{to} with reference {reference} do not fit a source of {n} frames"
    );
    let want = Want { luma: Some((1280, 5)), picture: Some((960, view)), pixels: None };
    let both = |f: Frame| -> Result<(i64, Picture, Arc<Pyramid>)> {
        Ok((f.index, f.picture.context("no picture")?, f.luma.context("no luma picture")?))
    };
    let (_, p, g) = both(crate::cloud::start(src, reference, &want)?)?;
    let mut out = BoxTrack {
        reference,
        aspect: g.w() as f64 / g.h() as f64,
        samples: vec![BoxSample { frame: reference, bounds: b, status: Status::Tracked, confidence: 1.0 }],
    };
    let total = (to - from).max(1) as f64;
    let (mut done, mut go) = (0.0, true);
    for end in [to, from] {
        if end == reference || !go {
            continue;
        }
        let mut t = ObjectTracker::new(&p, &g, b)?;
        let base = done;
        let progress = |x: f64| (ctl.progress)((base + x * (end - reference).abs() as f64) / total);
        let dir = (end - reference).signum();
        let mut last = b;
        read_all(src, Order::new(reference + dir, end), &want, &Ctl { progress: &progress, cancelled: ctl.cancelled }, |f| {
            let s = if f.concealed {
                BoxSample { frame: f.index, bounds: last, status: Status::Lost, confidence: 0.0 }
            } else {
                let (i, p, g) = both(f)?;
                let (bounds, status, confidence) = t.step(&p, &g)?;
                last = bounds;
                BoxSample { frame: i, bounds, status, confidence }
            };
            out.samples.push(s);
            go = seen(&s);
            Ok(go)
        })?;
        done += (end - reference).abs() as f64;
    }
    out.samples.sort_by_key(|s| s.frame);
    Ok(out)
}
