//! Which frames of a timeline should be kept, and which are: the timeline is cut where what is drawn changes, each piece is measured once (by what
//! has to be done for it, whatever it shows), and what cannot be drawn in time is wanted. What was chosen by hand is wanted anyway.
use super::*;
use serde::Serialize;

/// Frames that late frames are counted together for.
pub const STEP: i64 = 48;
/// Pieces are no longer than this, seconds: what a compound clip shows changes inside of it.
const PIECE: i64 = 10;
/// So many late frames of a piece say more than any measurement.
const LATE: u32 = 12;

/// How long the pictures of a piece take, at the size and quality of playback.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cost {
    pub gpu_ms: f32,
    /// Decoding, for each frame while several are decoded.
    pub decode_ms: f32,
    /// What there is time for.
    pub frame_ms: f32,
}
impl Cost {
    /// It cannot be drawn as fast as it plays (what else the GPU does while playing needs its share).
    pub fn heavy(&self) -> bool {
        self.frame_ms > 0.0 && (self.gpu_ms > 0.75 * self.frame_ms || self.decode_ms > 0.9 * self.frame_ms)
    }
    pub fn fps(&self) -> f32 {
        1000.0 / self.gpu_ms.max(self.decode_ms).max(0.01)
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// On disk.
    Kept,
    /// In memory, until something else needs the room.
    Memory,
    /// Wanted, and not there yet.
    Missing,
    /// It cannot be kept; `Span::why` says why.
    Never,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Span {
    /// Frames [from, to).
    pub from: i64,
    pub to: i64,
    pub what: What,
    /// Frames per second that could be drawn without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub timeline: Id,
    /// Size of kept pictures.
    pub size: (u32, u32),
    pub spans: Vec<Span>,
    pub wanted: i64,
    pub kept: i64,
    /// Frames of pieces that nobody has measured yet.
    pub unmeasured: i64,
    /// Why nothing more is kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full: Option<store::Full>,
    /// What is kept by itself, as far as it is.
    #[serde(skip)]
    pub parts: Vec<parts::PartStatus>,
}
/// Frame ranges in which the same clips are drawn.
pub fn pieces(seq: &Sequence) -> Vec<(i64, i64)> {
    let r = seq.rate;
    let up = |t: Time| r.to_frame(t - Time(1)) + 1;
    let mut cuts: Vec<i64> = vec![];
    let mut covered: Vec<(i64, i64)> = vec![];
    for t in seq.video.iter().chain(&seq.subs).filter(|t| !t.muted) {
        for (i, c) in t.clips.iter().enumerate().filter(|c| c.1.enabled) {
            let (a, b) = (up(c.start), up(c.end()));
            cuts.extend([a, b]);
            covered.push((a, b));
            if let Some(h) = c.head.as_ref().filter(|h| !h.off) {
                let before = if t.adjacent_prev(i).is_some() { h.dur.mul_f64(h.align as f64) } else { Time::ZERO };
                cuts.extend([up(c.start - before), up(c.start - before + h.dur)])
            }
            if let Some(h) = c.tail.as_ref().filter(|h| !h.off && t.adjacent_next(i).is_none()) {
                cuts.push(up(c.end() - h.dur))
            }
        }
    }
    covered.sort_unstable();
    let mut spans: Vec<(i64, i64)> = vec![];
    for (a, b) in covered {
        match spans.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => spans.push((a, b)),
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let long = (PIECE * r.nominal()).max(1);
    let mut out = vec![];
    for (a, b) in spans {
        let inner = &cuts[cuts.partition_point(|c| *c <= a)..cuts.partition_point(|c| *c < b)];
        let mut at = a.max(0);
        for end in inner.iter().copied().chain([b]).filter(|e| *e > a) {
            while end - at > long {
                out.push((at, at + long));
                at += long;
            }
            if end > at {
                out.push((at, end));
                at = end;
            }
        }
    }
    out
}
/// One wanted frame.
#[derive(Clone, Debug)]
pub(super) struct Wanted {
    pub frame: i64,
    pub key: Option<Key>,
    pub what: What,
    pub fps: Option<f32>,
    pub why: Option<String>,
}
/// A piece that somebody has to measure.
#[derive(Clone, Debug)]
pub(super) struct Unknown {
    pub from: i64,
    pub to: i64,
    pub recipe: Key,
}
#[derive(Default)]
pub(super) struct Survey {
    pub wanted: Vec<Wanted>,
    pub unknown: Vec<Unknown>,
    pub unmeasured: i64,
    /// Seconds since 1970 when it began: what is used later is used by it.
    pub since: u32,
}
impl Cache {
    /// How playback draws this timeline now; that is what is measured.
    pub(super) fn playing(&self, seq: &Sequence) -> RenderOpts {
        let o = self.opts(seq);
        let v = self.viewing.lock();
        let (w, h) = if v.w > 0 && v.h > 0 { (v.w, v.h) } else { (o.w, o.h) };
        RenderOpts { w, h, quality: Quality::Draft, ..o }
    }
    /// Looks at every wanted frame. `stop`: something has changed, what is found does not count any more.
    pub(super) fn survey(&self, p: &ProjectRef, seq: &SequenceRef, stop: &dyn Fn() -> bool) -> Option<Survey> {
        let _p = perf::scope("cache.survey");
        let s = self.settings();
        let mut out = Survey { since: store::clock(), ..Default::default() };
        // (from, to, fps)
        let mut want: Vec<(i64, i64, Option<f32>)> =
            s.ranges_of(&p.uuid, seq.id).iter().map(|r| (r[0].max(0), r[1].min(seq.frame_count()), None)).collect();
        if s.mode == Mode::Smart {
            let play = self.playing(seq);
            for (a, b) in pieces(seq) {
                if stop() {
                    return None;
                }
                let Ok(recipe) = Plan::build(p, seq, seq.rate.from_frame((a + b) / 2), &play).recipe() else { continue };
                let late = {
                    let g = self.late.lock();
                    (a.div_euclid(STEP)..=(b - 1).div_euclid(STEP)).map(|k| g.get(&(seq.id, k)).copied().unwrap_or(0)).sum::<u32>()
                };
                let cost = self.costs.lock().get(&recipe).copied();
                match cost {
                    Some(c) if c.heavy() => want.push((a, b, Some(c.fps()))),
                    Some(_) if late >= LATE => want.push((a, b, None)),
                    Some(_) => {}
                    None => {
                        out.unmeasured += b - a;
                        if !out.unknown.iter().any(|u| u.recipe == recipe) {
                            out.unknown.push(Unknown { from: a, to: b, recipe })
                        }
                    }
                }
            }
        }
        want.sort_by_key(|w| (w.0, w.1));
        let (o, store) = (self.opts(seq), self.store());
        let mut at = 0;
        for (a, b, fps) in want {
            for f in a.max(at)..b {
                if f % 64 == 0 && stop() {
                    return None;
                }
                let w = |key, what, why| Wanted { frame: f, key, what, fps, why };
                let named = Plan::build(p, seq, seq.rate.from_frame(f), &o).identity().map(|id| Identity { key: self.on_disk(id.key), ..id });
                out.wanted.push(match named {
                    Err(no) => w(None, What::Never, Some(unkeyed(no).into())),
                    Ok(id) if store.touch(id.key) => w(Some(id.key), What::Kept, None),
                    Ok(id) => match self.failed.lock().get(&id.key) {
                        Some(e) => w(Some(id.key), What::Never, Some(e.clone())),
                        None => w(Some(id.key), What::Missing, None),
                    },
                });
            }
            at = at.max(b);
        }
        Some(out)
    }
    /// What the ruler shows of it, with what is in memory.
    pub(super) fn status_of(&self, p: &ProjectRef, seq: &SequenceRef, s: &Survey) -> Status {
        let o = self.opts(seq);
        let mut frames: Vec<(i64, What, Option<f32>, Option<&str>)> =
            s.wanted.iter().map(|w| (w.frame, w.what, w.fps, w.why.as_deref())).collect();
        // what was played: whether it is still that picture is looked at again
        let near: Vec<(i64, Key)> =
            self.placed.lock().iter().filter(|(k, v)| k.0 == seq.id && self.ram.has(**v)).map(|(k, v)| (k.1, *v)).collect();
        if !near.is_empty() {
            let play = self.playing(seq);
            let still = RenderOpts { quality: Quality::Normal, ..play.clone() };
            for (f, k) in near {
                let t = seq.rate.from_frame(f);
                let same = |o: &RenderOpts| Plan::build(p, seq, t, o).identity().is_ok_and(|i| i.key == k);
                if same(&play) || same(&still) {
                    frames.push((f, What::Memory, None, None))
                }
            }
        }
        frames.sort_by_key(|f| (f.0, f.1 as u8));
        // what is kept in more than one way is said once, and kept on disk counts more than missing there
        let mut spans: Vec<Span> = vec![];
        let mut last = i64::MIN;
        for (f, what, fps, why) in frames {
            if f == last {
                if let Some(l) = spans.last_mut().filter(|l| l.what == What::Missing && what == What::Memory && l.to == f + 1) {
                    if l.to - l.from == 1 {
                        l.what = What::Memory
                    }
                }
                continue;
            }
            last = f;
            match spans.last_mut() {
                Some(l) if l.to == f && l.what == what && l.fps == fps && l.why.as_deref() == why => l.to += 1,
                _ => spans.push(Span { from: f, to: f + 1, what, fps, why: why.map(str::to_string) }),
            }
        }
        Status {
            timeline: seq.id,
            size: (o.w, o.h),
            spans,
            wanted: s.wanted.iter().filter(|w| w.what != What::Never).count() as i64,
            kept: s.wanted.iter().filter(|w| w.what == What::Kept).count() as i64,
            unmeasured: s.unmeasured,
            full: self.work.lock().full.clone(),
            parts: vec![],
        }
    }
}
fn unkeyed(no: pn_render::identity::Unkeyed) -> &'static str {
    use pn_render::identity::Unkeyed::*;
    match no {
        Passing => "passing",
        Offline => "offline",
        ImageSequence => "image_sequence",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const R: FrameRate = FrameRate::new(24, 1);
    fn f(n: i64) -> Time {
        R.from_frame(n)
    }
    #[test]
    fn pieces_are_cut_where_the_picture_changes() {
        let c = |a, n| Arc::new(Clip { start: f(a), dur: f(n), ..Default::default() });
        let t = |clips| Arc::new(Track { clips, ..Default::default() });
        let mut s = Sequence { rate: R, video: vec![t(vec![c(0, 100), c(100, 50), c(200, 20)]), t(vec![c(40, 30)])], ..Default::default() };
        assert_eq!(pieces(&s), [(0, 40), (40, 70), (70, 100), (100, 150), (200, 220)]);
        // a centred transition
        let x = Transition { dur: f(10), ..Default::default() };
        Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[1]).head = Some(x);
        assert_eq!(pieces(&s), [(0, 40), (40, 70), (70, 95), (95, 100), (100, 105), (105, 150), (200, 220)]);
        // long ones are cut, hidden ones do not count
        let mut s = Sequence {
            rate: R,
            video: vec![t(vec![c(5, 500)]), Arc::new(Track { muted: true, ..(*t(vec![c(0, 900)])).clone() })],
            ..Default::default()
        };
        assert_eq!(pieces(&s), [(5, 245), (245, 485), (485, 505)]);
        Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]).enabled = false;
        assert!(pieces(&s).is_empty());
        // every frame is in one piece at most, in order
        let mut s = Sequence { rate: R, ..Default::default() };
        s.video = (0..6).map(|k| t((0..200).map(|i| c(i * 37 + k * 5, 11 + k * 4)).collect())).collect();
        let v = pieces(&s);
        assert!(v.windows(2).all(|w| w[0].1 <= w[1].0) && v.iter().all(|p| p.0 < p.1));
    }
    #[test]
    fn heavy_is_what_does_not_keep_up() {
        let c = |gpu_ms, decode_ms| Cost { gpu_ms, decode_ms, frame_ms: 41.6 };
        assert!(!c(10.0, 10.0).heavy() && c(40.0, 1.0).heavy() && c(1.0, 41.0).heavy());
        assert!((c(120.0, 5.0).fps() - 8.33).abs() < 0.01);
    }
}
