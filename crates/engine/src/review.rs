//! Fast review: a timeline is gone through at a speed that depends on what is seen, longer clips faster than short ones.
use pn_base::*;
use pn_model::*;

/// Up to this long a clip plays as it is.
const SHORT: f64 = 3.0;
/// A clip that is a number of times as long is this power of it as fast: one of twenty times the length takes three times as long to see.
const FASTER: f64 = 0.6;
/// The pitch is kept up to here (`pn_audio::Player::play`).
const FASTEST: f64 = 16.0;

/// How fast something of this length is gone through.
pub fn speed_of(dur: Time) -> f64 {
    (dur.secs() / SHORT).max(1.0).powf(FASTER).min(FASTEST)
}
/// A part of a timeline in which one clip is seen (or nothing), and how fast it is gone through.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Stretch {
    pub from: Time,
    pub to: Time,
    pub clip: Option<Id>,
    pub speed: f64,
}
/// What is seen from the start of a timeline to its end. Titles, subtitles and adjustments lie over what is seen.
pub fn stretches(seq: &Sequence) -> Vec<Stretch> {
    let end = seq.duration();
    let seen = |c: &Clip| c.enabled && !matches!(c.kind, ClipKind::Title | ClipKind::Adjustment);
    let solo = seq.video.iter().any(|t| t.solo);
    let tracks: Vec<&Track> = seq.video.iter().rev().filter(|t| !t.muted && (t.solo || !solo)).map(|t| &**t).collect();
    let mut cuts: Vec<Time> = tracks.iter().flat_map(|t| &t.clips).filter(|c| seen(c)).flat_map(|c| [c.start, c.end()]).chain([Time::ZERO, end]).filter(|t| (Time::ZERO..=end).contains(t)).collect();
    cuts.sort();
    cuts.dedup();
    let mut out: Vec<Stretch> = vec![];
    for w in cuts.windows(2) {
        let clip = tracks.iter().find_map(|t| t.clips.iter().find(|c| seen(c) && c.start <= w[0] && c.end() > w[0])).map(|c| c.id);
        match out.last_mut().filter(|l| l.clip == clip) {
            Some(l) => l.to = w[1],
            None => out.push(Stretch { from: w[0], to: w[1], clip, speed: 1.0 }),
        }
    }
    out.iter_mut().for_each(|s| s.speed = speed_of(s.to - s.from));
    out
}
/// What playing goes through, of which timeline, and where the next change of speed has been asked for.
#[derive(Clone, Debug)]
pub(crate) struct Review {
    /// The timeline as it was planned for: another one is planned anew.
    pub of: usize,
    pub list: Vec<Stretch>,
    pub asked: Option<usize>,
}
impl Review {
    pub fn new(seq: &SequenceRef) -> Review {
        Review { of: std::sync::Arc::as_ptr(seq) as usize, list: stretches(seq), asked: None }
    }
    /// The part a place is in: what is before the start is in the first, what is behind the end in the last.
    pub fn at(&self, t: Time) -> Option<usize> {
        if self.list.is_empty() {
            return None;
        }
        Some(self.list.partition_point(|s| s.to <= t).min(self.list.len() - 1))
    }
    pub fn speed_at(&self, t: Time) -> f64 {
        self.at(t).map_or(1.0, |i| self.list[i].speed)
    }
    /// What comes after a part: how fast, from where. `lap`: what repeats.
    pub fn after(&self, i: usize, lap: Option<(Time, Time)>) -> Option<(f64, Time)> {
        match lap {
            Some((a, b)) if self.list[i].to >= b => Some((self.speed_at(a), a)),
            _ => self.list.get(i + 1).map(|s| (s.speed, s.from)),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }
    fn clip(id: Id, at: f64, dur: f64) -> ClipRef {
        Arc::new(Clip { id, kind: ClipKind::Generator, start: s(at), dur: s(dur), ..Default::default() })
    }
    fn track(id: Id, clips: Vec<ClipRef>) -> Arc<Track> {
        Arc::new(Track { id, clips, ..Default::default() })
    }
    /// A longer clip is gone through faster, and takes longer all the same; short ones are played as they are.
    #[test]
    fn longer_clips_are_faster_and_still_longer() {
        let mut last = (0.0, 0.0);
        for i in 1..=4000 {
            let d = i as f64 * 0.25;
            let v = speed_of(s(d));
            assert!((1.0..=16.0).contains(&v) && v >= last.0 && d / v > last.1, "{d} s at {v}");
            assert!(d > 3.0 || v == 1.0, "{d} s at {v}");
            assert!(d <= 3.25 || d > 300.0 || v > last.0, "{d} s at {v}");
            last = (v, d / v);
        }
        assert!((speed_of(s(60.0)) - 6.034).abs() < 0.001 && speed_of(s(3600.0)) == 16.0, "{}", speed_of(s(60.0)));
    }
    /// What is seen, whatever lies over or under it.
    #[test]
    fn parts_are_what_is_seen() {
        let mut title = Clip::clone(&clip(31, 1.0, 30.0));
        title.kind = ClipKind::Title;
        let mut off = Clip::clone(&clip(32, 40.0, 5.0));
        off.enabled = false;
        let mut hidden = Track::clone(&track(4, vec![clip(41, 0.0, 60.0)]));
        hidden.muted = true;
        let seq = Sequence {
            rate: FrameRate::new(25, 1),
            video: vec![
                track(1, vec![clip(11, 0.0, 20.0), clip(12, 20.0, 2.0), clip(13, 26.0, 30.0)]),
                track(2, vec![clip(21, 5.0, 4.0), clip(22, 50.0, 10.0)]),
                track(3, vec![Arc::new(title), Arc::new(off)]),
                Arc::new(hidden),
            ],
            ..Default::default()
        };
        let got: Vec<(f64, f64, Option<Id>)> = stretches(&seq).iter().map(|x| (x.from.secs(), x.to.secs(), x.clip)).collect();
        assert_eq!(
            got,
            [(0.0, 5.0, Some(11)), (5.0, 9.0, Some(21)), (9.0, 20.0, Some(11)), (20.0, 22.0, Some(12)), (22.0, 26.0, None), (26.0, 50.0, Some(13)), (50.0, 60.0, Some(22))]
        );
        for x in stretches(&seq) {
            assert_eq!(x.speed, speed_of(x.to - x.from));
        }
        let mut alone = seq.clone();
        Arc::make_mut(&mut alone.video[1]).solo = true;
        assert_eq!(stretches(&alone).iter().map(|x| x.clip).collect::<Vec<_>>(), [None, Some(21), None, Some(22)]);
        // a place is in one of them, and what comes next is the next one, or the start of what repeats
        let r = Review::new(&Arc::new(seq));
        assert_eq!([0.0, 4.99, 5.0, 25.0, 59.0, 99.0].map(|t| r.at(s(t)).unwrap()), [0, 0, 1, 4, 6, 6]);
        assert_eq!(r.after(0, None), Some((r.list[1].speed, s(5.0))));
        assert_eq!(r.after(6, None), None);
        assert_eq!(r.after(6, Some((s(0.0), s(60.0)))), Some((r.list[0].speed, s(0.0))));
        assert_eq!(r.after(1, Some((s(6.0), s(8.0)))), Some((r.list[1].speed, s(6.0))));
        assert_eq!(r.after(1, Some((s(6.0), s(12.0)))), Some((r.list[2].speed, s(9.0))));
        assert!(Review::new(&Arc::new(Sequence::default())).at(s(1.0)).is_none());
    }
}
