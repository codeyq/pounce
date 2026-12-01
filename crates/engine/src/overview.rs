//! A whole timeline in a strip of so many columns, next to a detail of it: what an always visible overview draws, where a place in it is, and what
//! the detail shows. Ten thousand clips cost what the columns cost; nothing is drawn smaller than one of them.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

/// Part of a row: columns [from, to) that look the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub from: u32,
    pub to: u32,
    pub kind: ClipKind,
    pub label: LabelColor,
    /// The clip that has the most of it; 0: several small ones.
    pub clip: Id,
    pub enabled: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub track: Id,
    pub audio: bool,
    pub bars: Vec<Bar>,
}
/// Every track of a timeline in `columns` columns.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    pub columns: u32,
    pub end: Time,
    /// Top to bottom: video from the top track down, then sound.
    pub rows: Vec<Row>,
    /// Columns with a cut of the picture of the lowest video track that has one there.
    pub cuts: Vec<u32>,
    of: Option<SequenceRef>,
}
impl Strip {
    pub fn new(seq: &SequenceRef, columns: u32) -> Strip {
        Strip::default().update(seq, columns)
    }
    /// The strip of another state of the timeline; tracks that did not change are not looked at again.
    pub fn update(mut self, seq: &SequenceRef, columns: u32) -> Strip {
        let columns = columns.max(1);
        if self.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, seq)) && self.columns == columns {
            return self;
        }
        let end = seq.duration().max(seq.rate.frame_dur());
        let same = (self.columns, self.end) == (columns, end);
        let old = std::mem::take(&mut self.rows);
        let of = self.of.take();
        let kept = |t: &TrackRef| -> Option<Row> {
            let before = of.as_ref()?.track(t.id)?;
            if same && Arc::ptr_eq(before, t) { old.iter().find(|r| r.track == t.id).cloned() } else { None }
        };
        let col = |t: Time| -> f64 { t.0 as f64 * columns as f64 / end.0 as f64 };
        let tracks = seq.video.iter().rev().chain(&seq.audio);
        let rows = tracks
            .map(|t| kept(t).unwrap_or_else(|| Row { track: t.id, audio: t.kind == TrackKind::Audio, bars: bars(t, columns, &col) }))
            .collect();
        let mut cuts: Vec<u32> = vec![];
        if let Some(t) = seq.video.iter().find(|t| !t.clips.is_empty()) {
            for c in &t.clips {
                let x = (col(c.start) as u32).min(columns - 1);
                if c.start.0 > 0 && cuts.last() != Some(&x) {
                    cuts.push(x)
                }
            }
        }
        Strip { columns, end, rows, cuts, of: Some(seq.clone()) }
    }
    /// Time at a place of the strip (columns, fractions allowed), on a frame.
    pub fn time_at(&self, x: f64, rate: FrameRate) -> Time {
        let t = self.end.mul_f64((x / self.columns.max(1) as f64).clamp(0.0, 1.0));
        rate.snap_down(t.min(self.end - rate.frame_dur())).max(Time::ZERO)
    }
    pub fn column_of(&self, t: Time) -> f64 {
        (t.0 as f64 * self.columns as f64 / self.end.0.max(1) as f64).clamp(0.0, self.columns as f64)
    }
    /// The clip under a place: (track, clip). Of several small ones the one at that time.
    pub fn clip_at(&self, row: usize, x: f64) -> Option<(Id, Id)> {
        let seq = self.of.as_ref()?;
        let r = self.rows.get(row)?;
        let t = seq.track(r.track)?;
        let at = self.time_at(x, seq.rate);
        t.at(at).map(|(_, c)| (t.id, c.id))
    }
}
fn bars(t: &Track, columns: u32, col: &dyn Fn(Time) -> f64) -> Vec<Bar> {
    let mut v: Vec<Bar> = vec![];
    // how much of the last column the clip that owns it covers
    let mut most = 0.0f64;
    for c in &t.clips {
        let (a, b) = (col(c.start), col(c.end()));
        let (from, to) = ((a as u32).min(columns - 1), (b.ceil() as u32).clamp(a as u32 + 1, columns.max(a as u32 + 1)).min(columns));
        let from = match v.last() {
            // a column belongs to the clip that covers most of it
            Some(l) if l.to > from => {
                let share = b.min(l.to as f64) - a;
                if to <= l.to && share <= most {
                    if l.to - l.from == 1 {
                        v.last_mut().expect("there").clip = 0
                    }
                    continue;
                }
                l.to
            }
            _ => from,
        };
        if from >= to {
            continue;
        }
        most = (b - (to - 1) as f64).min(b - a);
        match v.last_mut() {
            // a cut between two columns shows as a cut: bars are joined only when they are small and alike
            Some(l) if l.to == from && l.clip == 0 && to - from == 1 && (l.kind, l.label, l.enabled) == (c.kind, c.label, c.enabled) => {
                l.to = to
            }
            _ => v.push(Bar { from, to, kind: c.kind, label: c.label, clip: c.id, enabled: c.enabled }),
        }
    }
    v
}
/// The part of a timeline that the detail shows.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Detail {
    pub from: Time,
    pub to: Time,
}
impl Detail {
    /// `span` around a place, inside the timeline: the detail of the overview while a playhead moves through it.
    pub fn around(at: Time, span: Time, end: Time) -> Detail {
        let span = span.min(end).max(Time(1));
        let from = (at - span / 2).max(Time::ZERO).min(end - span);
        Detail { from, to: from + span }
    }
    /// Follows the playhead page by page: the same until it leaves it.
    pub fn follow(self, at: Time, end: Time) -> Detail {
        if at >= self.from && at < self.to {
            return self;
        }
        let span = self.to - self.from;
        let from = if at >= self.to { at } else { at - span + Time(1) };
        let from = from.max(Time::ZERO).min((end - span).max(Time::ZERO));
        Detail { from, to: from + span }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const R: FrameRate = FrameRate::new(24, 1);
    fn f(n: i64) -> Time {
        R.from_frame(n)
    }
    fn track(id: Id, clips: &[(i64, i64)]) -> TrackRef {
        let clips = clips
            .iter()
            .enumerate()
            .map(|(i, (a, n))| Arc::new(Clip { id: id * 100_000 + i as Id, start: f(*a), dur: f(*n), ..Default::default() }))
            .collect();
        Arc::new(Track { id, clips, ..Default::default() })
    }
    fn seq(video: Vec<TrackRef>) -> SequenceRef {
        Arc::new(Sequence { rate: R, video, ..Default::default() })
    }
    #[test]
    fn clips_are_where_they_are() {
        let s = seq(vec![track(1, &[(0, 100), (100, 50), (200, 200)]), track(2, &[(50, 10)])]);
        let o = Strip::new(&s, 400);
        assert_eq!(o.rows.iter().map(|r| r.track).collect::<Vec<_>>(), [2, 1]);
        let v: Vec<(u32, u32)> = o.rows[1].bars.iter().map(|b| (b.from, b.to)).collect();
        assert_eq!(v, [(0, 100), (100, 150), (200, 400)]);
        assert_eq!(o.cuts, [100, 200]);
        assert_eq!(o.time_at(100.0, R), f(100));
        assert_eq!(o.time_at(9999.0, R), f(399));
        assert_eq!(o.clip_at(1, 120.0), Some((1, 100_001)));
        assert_eq!(o.clip_at(1, 170.0), None);
        assert_eq!(o.column_of(f(200)), 200.0);
    }
    #[test]
    fn small_clips_share_columns() {
        let clips: Vec<(i64, i64)> = (0..10_000).map(|i| (i * 5, 5)).collect();
        let s = seq(vec![track(1, &clips)]);
        let o = Strip::new(&s, 300);
        let b = &o.rows[0].bars;
        assert!(b.len() <= 300 && b.first().unwrap().from == 0 && b.last().unwrap().to == 300);
        assert!(b.windows(2).all(|w| w[0].to == w[1].from), "no gaps where there are none");
        // nothing invisible: one frame among empty space has a column
        let s = seq(vec![track(1, &[(0, 1), (40_000, 1), (99_999, 1)])]);
        let b = Strip::new(&s, 300).rows[0].bars.clone();
        assert_eq!(b.iter().map(|b| b.to - b.from).collect::<Vec<_>>(), [1, 1, 1]);
    }
    #[test]
    fn a_change_costs_its_track() {
        let clips: Vec<(i64, i64)> = (0..10_000).map(|i| (i * 5, 5)).collect();
        let s = seq(vec![track(1, &clips), track(2, &clips)]);
        let t = std::time::Instant::now();
        let o = Strip::new(&s, 1800);
        let whole = t.elapsed();
        let mut n = (*s).clone();
        Arc::make_mut(&mut Arc::make_mut(&mut n.video[1]).clips[0]).enabled = false;
        let n = Arc::new(n);
        let o = o.update(&n, 1800);
        assert_eq!(o.rows, Strip::new(&n, 1800).rows);
        eprintln!("20,000 clips in 1800 columns: {whole:?}");
        assert!(whole.as_millis() < 200);
    }
    #[test]
    fn the_detail_stays_in_the_timeline() {
        let end = f(1000);
        assert_eq!(Detail::around(f(500), f(100), end), Detail { from: f(450), to: f(550) });
        assert_eq!(Detail::around(f(10), f(100), end), Detail { from: f(0), to: f(100) });
        assert_eq!(Detail::around(f(990), f(100), end), Detail { from: f(900), to: f(1000) });
        assert_eq!(Detail::around(f(5), f(5000), end), Detail { from: f(0), to: f(1000) });
        let d = Detail { from: f(100), to: f(200) };
        assert_eq!(d.follow(f(150), end), d);
        assert_eq!(d.follow(f(200), end), Detail { from: f(200), to: f(300) });
        assert_eq!(d.follow(f(990), end), Detail { from: f(900), to: f(1000) });
        let d = Detail { from: f(300), to: f(400) };
        assert_eq!(d.follow(f(250), end).to, f(250) + Time(1));
        assert_eq!(d.follow(f(20), end), Detail { from: f(0), to: f(100) });
    }
}
