//! Loudness as the interface keeps it: what was heard while playing, the last measurement of the whole programme, the target.
use super::*;
use pn_engine::loudness::{Report, STEP};
use pn_ui::prelude::{Color, Theme};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Delivery standards: (id, LUFS, dBTP, tolerance in LU).
pub const TARGETS: [(&str, f64, f64, f64); 5] = [("ebu", -23.0, -1.0, 0.5), ("atsc", -24.0, -2.0, 2.0), ("streaming14", -14.0, -1.0, 1.0), ("streaming16", -16.0, -1.0, 1.0), ("dialogue", -27.0, -2.0, 2.0)];

/// A finished measurement and what it was made of.
#[derive(Clone)]
pub struct Done {
    pub seq: Id,
    /// State of the timeline then: the numbers say when they are out of date.
    pub stamp: u64,
    pub range: (f64, f64),
    pub report: Arc<Report>,
    /// Of a main output of more than two channels: all of it (`report.measure` is that of the whole), and what stereo and mono leave.
    pub bed: Option<Arc<pn_audio::analysis::measure::BedMeasure>>,
}
#[derive(Default)]
pub struct Loud {
    seq: Id,
    /// Momentary, short-term and highest true peak per step of the programme, as played.
    pub heard: BTreeMap<i64, [f32; 3]>,
    pub done: Option<Done>,
    inbox: Arc<Mutex<Option<Done>>>,
    pub task: Option<crate::tasks::Task>,
    pub max: [f32; 3],
}
impl Loud {
    pub fn heard(&mut self, t: f64, m: &MeterFrame) {
        let l = &m.loudness;
        let tp = db(m.true_peak[0].max(m.true_peak[1]));
        let e = self.heard.entry((t / STEP) as i64).or_insert([-120.0; 3]);
        *e = [l.momentary, l.short_term, e[2].max(tp)];
        self.max = [self.max[0].max(l.momentary), self.max[1].max(l.short_term), self.max[2].max(tp)];
    }
    /// The programme's integrated loudness: of the measurement while it is valid, else of what was heard.
    pub fn integrated(&self, live: &LoudnessStats) -> f32 {
        match &self.done {
            Some(d) => d.report.measure.loudness.integrated,
            None => live.integrated,
        }
    }
    pub fn reset(&mut self) {
        self.heard.clear();
        self.done = None;
        self.max = [-120.0; 3];
    }
    pub fn running(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.state() == crate::tasks::TaskState::Running)
    }
}
/// Identity of a timeline's content, and of the recordings it sounds from.
pub fn stamp(p: &ProjectRef, q: &SequenceRef) -> u64 {
    thread_local! { static LAST: std::cell::RefCell<Option<(ProjectRef, SequenceRef, u64)>> = const { std::cell::RefCell::new(None) }; }
    LAST.with_borrow_mut(|l| {
        if let Some((_, _, x)) = l.as_ref().filter(|l| Arc::ptr_eq(&l.0, p) && Arc::ptr_eq(&l.1, q)) {
            return *x;
        }
        let mut h = crate::number::number(q) as u64;
        pn_engine::reached::used(p, q, Time::ZERO, q.duration(), &mut |u| {
            if !u.video && let Some(m) = p.media.get(&u.clip.media) {
                h = hash64(&m.info.stamp().to_le_bytes(), h)
            }
        });
        *l = Some((p.clone(), q.clone(), h));
        h
    })
}
pub fn frame(s: &mut Session, _ui: &mut Ui) {
    let id = s.seq().map_or(0, |q| q.id);
    let l = &mut s.audio.loud;
    if l.seq != id {
        l.seq = id;
        l.reset();
    }
    if let Some(d) = l.inbox.lock().unwrap_or_else(|e| e.into_inner()).take() {
        if d.seq == id {
            l.done = Some(d);
        }
    }
}
/// Loudness target and true-peak limit: those of the timeline, else of the next render job, so that there is one truth (the job normalises to them).
pub fn target(s: &Session) -> (f32, f32) {
    let v = |id: &str| pn_engine::job::draft_number(&s.f.p, id);
    let (own, peak) = s.seq().map_or((None, None), |q| (q.loudness, q.true_peak));
    (own.unwrap_or_else(|| v("loudness_lufs")), peak.unwrap_or_else(|| v("true_peak")))
}
/// The timeline aims at something of its own.
pub fn own(s: &Session) -> Option<u64> {
    s.seq().filter(|q| q.loudness.is_some() || q.true_peak.is_some()).map(|q| q.id)
}
/// Name of the standard that the target is, if it is one.
pub fn standard(target: f32, limit: f32) -> Option<usize> {
    TARGETS.iter().position(|t| (t.1 as f32 - target).abs() < 0.01 && (t.2 as f32 - limit).abs() < 0.01)
}
/// `ok` within tolerance, `warn` within 2 LU, `err` beyond.
pub fn color(t: &Theme, v: f32, target: f32) -> Color {
    if v <= -70.0 {
        return t.text_1;
    }
    match (v - target).abs() {
        d if d <= 0.5 => t.ok,
        d if d <= 2.0 => t.warn,
        _ => t.err,
    }
}
/// Measure the programme (its marked range) faster than real time, as a task.
pub fn analyse(s: &mut Session, ui: &mut Ui) {
    let Some(q) = s.seq().cloned() else { return };
    if s.audio.loud.running() {
        return;
    }
    let range = (q.mark_in.unwrap_or(Time::ZERO), q.mark_out.unwrap_or(q.duration()));
    if range.1 <= range.0 {
        return;
    }
    let (p, assets, inbox) = (s.f.p.clone(), s.app.engine.sound.assets.clone(), s.audio.loud.inbox.clone());
    let name = format!("{} · {}", ui.cmds.label("audio.analyse"), q.name);
    s.audio.loud.task = Some(s.tasks.spawn(name, "loudness", ui.waker(), move |task| {
        let mut report = pn_engine::loudness::measure(&assets, &p, &q, range, &|x| task.progress(x as f32, ""), &|| task.cancelled())?;
        let bed = pn_engine::loudness::measure_bed(&assets, &p, &q, range, &|x| task.progress(x as f32, ""), &|| task.cancelled())?.map(Arc::new);
        if let Some(b) = &bed {
            report.measure = b.all;
        }
        let d = Done { seq: q.id, stamp: stamp(&p, &q), range: (range.0.secs(), range.1.secs()), report: Arc::new(report), bed };
        *inbox.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
        Ok(())
    }));
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What was measured is of the recordings that sounded then, also inside of compounds.
    #[test]
    fn a_replaced_recording_makes_the_numbers_old() {
        let mut p = Project::default();
        let info = MediaInfo { audio: vec![AudioStream { channels: 2, ..Default::default() }], file_size: 5, mtime_ns: 7, ..Default::default() };
        let m = p.add_media(MediaItem { name: "a".into(), info: info.clone(), ..Default::default() });
        let other = p.add_media(MediaItem { name: "b".into(), info, ..Default::default() });
        let c = Clip { id: 100, media: m, dur: Time::SECOND, ..Default::default() };
        let inner = Sequence { audio: vec![Arc::new(Track { id: 101, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() };
        let inner = p.add_sequence(inner);
        let k = Clip { id: 102, kind: ClipKind::Compound, sequence: inner, dur: Time::SECOND, ..Default::default() };
        let id = p.add_sequence(Sequence { audio: vec![Arc::new(Track { id: 103, kind: TrackKind::Audio, clips: vec![Arc::new(k)], ..Default::default() })], ..Default::default() });
        let (p, q) = (Arc::new(p.clone()), p.seq(id).unwrap().clone());
        let with = |x: Id| {
            let mut p = Project::clone(&p);
            Arc::make_mut(p.media.get_mut(&x).unwrap()).info.mtime_ns = 8;
            Arc::new(p)
        };
        assert_eq!(stamp(&p, &q), stamp(&p, &q));
        assert_eq!(stamp(&p, &q), stamp(&with(other), &q), "it does not sound");
        assert_ne!(stamp(&p, &q), stamp(&with(m), &q));
    }
    #[test]
    fn heard_again_replaces() {
        let mut l = Loud::default();
        let m = |x: f32, p: f32| MeterFrame { loudness: LoudnessStats { momentary: x, short_term: x, ..Default::default() }, true_peak: [p, 0.0], ..Default::default() };
        l.heard(0.55, &m(-20.0, 1.2));
        l.heard(0.58, &m(-21.0, 0.5));
        assert_eq!(l.heard.len(), 1);
        assert_eq!(l.heard[&5][0], -21.0);
        assert!(l.heard[&5][2] > 1.0, "the highest true peak of a step stays");
        l.reset();
        assert!(l.heard.is_empty() && l.max[0] == -120.0);
        assert_eq!(standard(-23.0, -1.0), Some(0));
        assert_eq!(standard(-22.0, -1.0), None);
    }
}
