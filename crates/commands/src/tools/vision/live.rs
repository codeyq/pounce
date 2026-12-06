//! What a running track has found so far, for whoever shows it meanwhile.
use super::*;
use parking_lot::Mutex;
use pn_vision::track::{PlaneSample, PointSample, PointState, Status, TrackPoint};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// A window that is being tracked, at the frame tracked last. Places are fractions of the timeline's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub seq: Id,
    pub t: Time,
    /// What is followed, closed; empty for points.
    pub outline: Vec<[f32; 2]>,
    /// What it is followed by; false: lost here, or not part of the motion.
    pub points: Vec<([f32; 2], bool)>,
}
/// By application (`App::session`: another one in the process, with a copy of the project perhaps, has windows of the same numbers and tracks
/// nothing of these), project and window.
static RUNS: LazyLock<Mutex<HashMap<(u64, String, Id), Live>>> = LazyLock::new(Default::default);
/// None: the window is not being tracked by this application.
pub fn tracking(app: &App, project: &str, window: Id) -> Option<Live> {
    RUNS.lock().get(&(app.session, project.to_string(), window)).cloned()
}

/// More often nobody sees it.
const EVERY: Duration = Duration::from_millis(12);
/// Reports one run; its end is reported by dropping it.
pub(super) struct Report<'a> {
    s: &'a Shot,
    key: (u64, String, Id),
    /// Reference, and the region there.
    at: usize,
    outline: Vec<P2>,
    /// Shown frame by source frame.
    shown: HashMap<i64, usize>,
    told: Cell<Option<Instant>>,
}
impl<'a> Report<'a> {
    pub fn new(app: &App, project: &str, window: Id, s: &'a Shot, at: usize, region: &Region) -> Report<'a> {
        let (w, h) = (s.seq.width.max(1) as f64, s.seq.height.max(1) as f64);
        let outline = region.outline_px(w, h).iter().map(|p| [p[0] / w, p[1] / h]).collect();
        // of several places that show one frame: the first
        let shown = s.shows.iter().enumerate().rev().map(|(i, x)| (x.2, i)).collect();
        Report { s, key: (app.session, project.to_string(), window), at, outline, shown, told: Cell::new(None) }
    }
    /// The shown frame, when it is time to say something about it.
    fn due(&self, frame: i64) -> Option<usize> {
        let i = *self.shown.get(&frame)?;
        if self.told.get().is_some_and(|t| t.elapsed() < EVERY) {
            return None;
        }
        self.told.set(Some(Instant::now()));
        Some(i)
    }
    fn put(&self, i: usize, outline: Vec<[f32; 2]>, points: Vec<([f32; 2], bool)>) {
        let x = Live { seq: self.s.seq.id, t: self.s.shows[i].0, outline, points };
        RUNS.lock().insert(self.key.clone(), x);
    }
    pub fn region(&self, x: &PlaneSample, points: &[TrackPoint]) {
        let Some(i) = self.due(x.frame) else { return };
        let back = geom::inverse(&self.s.to_source(i));
        let m = geom::compose(&back, &geom::compose(&geom::Mat3(x.matrix), &self.s.to_source(self.at)));
        let place = |m: &geom::Mat3, p: P2| geom::apply(m, p).map(|v| v as f32);
        let dots = points.iter().map(|p| (place(&back, p.p), p.state == PointState::Inlier)).collect();
        self.put(i, self.outline.iter().map(|p| place(&m, *p)).collect(), dots)
    }
    pub fn points(&self, frame: i64, now: &[PointSample]) {
        let Some(i) = self.due(frame) else { return };
        let back = geom::inverse(&self.s.to_source(i));
        let dots: Vec<_> = now.iter().map(|x| (geom::apply(&back, x.p).map(|v| v as f32), x.status != Status::Lost)).collect();
        self.put(i, vec![], dots)
    }
}
impl Drop for Report<'_> {
    fn drop(&mut self) {
        RUNS.lock().remove(&self.key);
    }
}
