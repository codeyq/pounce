//! What linked clips have to do with each other: partners, loss of sync, twins that are not linked. Made once per state of the timeline.
use super::prelude::*;

#[derive(Copy, Clone)]
struct Entry {
    link: Id,
    id: Id,
    kind: TrackKind,
    media: Id,
    /// Timeline position of media time 0; None when the media does not run at constant speed.
    zero: Option<(Time, f64)>,
    start: Time,
    end: Time,
}
#[derive(Default)]
pub struct Links {
    of: Option<SequenceRef>,
    linked: Vec<Entry>,
    /// (media, start, duration, kind, id) of unlinked media clips.
    single: Vec<(Id, Time, Time, TrackKind, Id)>,
}
fn zero(c: &Clip) -> Option<(Time, f64)> {
    pn_model::sync::zero(c).filter(|_| c.kind == ClipKind::Media && c.remap.len() < 2)
}
impl Links {
    pub fn sync(&mut self, seq: &SequenceRef) {
        if self.of.as_ref().is_some_and(|s| Arc::ptr_eq(s, seq)) {
            return;
        }
        self.linked.clear();
        self.single.clear();
        for t in seq.tracks() {
            for c in &t.clips {
                if c.link != 0 {
                    self.linked.push(Entry { link: c.link, id: c.id, kind: t.kind, media: c.media, zero: zero(c), start: c.start, end: c.end() });
                } else if c.kind == ClipKind::Media {
                    self.single.push((c.media, c.start, c.dur, t.kind, c.id));
                }
            }
        }
        self.linked.sort_unstable_by_key(|e| e.link);
        self.single.sort_unstable_by_key(|e| (e.0, e.1));
        self.of = Some(seq.clone());
    }
    fn group(&self, link: Id) -> &[Entry] {
        let a = self.linked.partition_point(|e| e.link < link);
        let n = self.linked[a..].partition_point(|e| e.link == link);
        &self.linked[a..a + n]
    }
    /// Clips of the link, the given one included.
    pub fn members(&self, link: Id) -> impl Iterator<Item = Id> + '_ {
        self.group(link).iter().map(|e| e.id)
    }
    /// Frames this clip is late (> 0) or early against the linked picture (the sound, for pictures).
    pub fn offset(&self, c: &Clip, kind: TrackKind, rate: FrameRate) -> i64 {
        if c.link == 0 {
            return 0;
        }
        let Some((z, v)) = zero(c) else { return 0 };
        let other = self.group(c.link).iter().find(|e| e.id != c.id && e.media == c.media && (e.kind == TrackKind::Audio) != (kind == TrackKind::Audio));
        match other.and_then(|e| e.zero) {
            Some((oz, ov)) if ov == v => rate.to_frame_round(z - oz),
            _ => 0,
        }
    }
    /// A split edit: the parts of this clip, before and behind, that its picture (the sound, for pictures) does not accompany, because their edges
    /// lie apart while they are in sync. Nothing of it where it is out of sync.
    pub fn split(&self, c: &Clip, kind: TrackKind, rate: FrameRate) -> [Option<(Time, Time)>; 2] {
        let Some((z, v)) = zero(c).filter(|_| c.link != 0) else { return [None; 2] };
        let half = Time(rate.frame_dur().0 / 2);
        let with = self.group(c.link).iter().filter(|e| e.id != c.id && e.media == c.media && (e.kind == TrackKind::Audio) != (kind == TrackKind::Audio));
        let sync = with.filter(|e| e.zero.is_some_and(|(oz, ov)| ov == v && (oz - z).abs() < half));
        let Some((a, b)) = sync.map(|e| (e.start, e.end)).reduce(|x, y| (x.0.min(y.0), x.1.max(y.1))) else { return [None; 2] };
        [(a - c.start >= half).then(|| (c.start, a.min(c.end()))), (c.end() - b >= half).then(|| (b.max(c.start), c.end()))]
    }
    /// Another clip has the other stream of the same media at the same place, and the two are not linked.
    pub fn twin(&self, c: &Clip, kind: TrackKind) -> bool {
        if c.link != 0 || c.kind != ClipKind::Media {
            return false;
        }
        let a = self.single.partition_point(|e| (e.0, e.1) < (c.media, c.start));
        self.single[a..].iter().take_while(|e| (e.0, e.1) == (c.media, c.start)).any(|e| e.2 == c.dur && (e.3 == TrackKind::Audio) != (kind == TrackKind::Audio))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_edits() {
        let r = FrameRate::new(24, 1);
        let f = |n: i64| r.from_frame(n);
        let clip = |id: Id, link: Id, start: i64, end: i64| Arc::new(Clip { id, link, media: 7, start: f(start), dur: f(end - start), src_in: f(100 + start), ..Default::default() });
        let track = |id: Id, kind, clips| Arc::new(Track { id, kind, clips, ..Default::default() });
        // pictures cut at 48; their sounds at 36: the second one's begins earlier
        let s = Arc::new(Sequence {
            rate: r,
            video: vec![track(1, TrackKind::Video, vec![clip(10, 5, 0, 48), clip(12, 6, 48, 96), clip(14, 7, 96, 144), clip(16, 8, 144, 160)])],
            audio: vec![track(2, TrackKind::Audio, vec![clip(11, 5, 0, 36), clip(13, 6, 36, 96), clip(15, 7, 96, 144), clip(17, 0, 144, 150)])],
            ..Default::default()
        });
        let mut l = Links::default();
        l.sync(&s);
        let of = |id: Id, k: TrackKind| l.split(s.clip(id).unwrap(), k, r).map(|x| x.map(|(a, b)| (r.to_frame(a), r.to_frame(b))));
        assert_eq!(of(13, TrackKind::Audio), [Some((36, 48)), None], "the sound leads");
        assert_eq!(of(10, TrackKind::Video), [None, Some((36, 48))], "the picture goes on without it");
        for (id, k) in [(11, TrackKind::Audio), (12, TrackKind::Video), (14, TrackKind::Video), (15, TrackKind::Audio), (16, TrackKind::Video), (17, TrackKind::Audio)] {
            assert_eq!(of(id, k), [None, None], "{id}");
        }
        // out of sync is something else and has its badge
        let mut s = (*s).clone();
        let x = Arc::make_mut(&mut Arc::make_mut(&mut s.audio[0]).clips[1]);
        x.src_in += f(3);
        let s = Arc::new(s);
        l.sync(&s);
        assert!(l.offset(s.clip(13).unwrap(), TrackKind::Audio, r) != 0 && l.split(s.clip(13).unwrap(), TrackKind::Audio, r) == [None, None]);
    }
    #[test]
    fn offsets_and_twins() {
        let r = FrameRate::new(24, 1);
        let f = |n: i64| r.from_frame(n);
        let clip = |id: Id, link: Id, start: i64, src: i64| Arc::new(Clip { id, link, media: 7, start: f(start), dur: f(48), src_in: f(src), ..Default::default() });
        let track = |id: Id, kind, clips| Arc::new(Track { id, kind, clips, ..Default::default() });
        let s = Arc::new(Sequence {
            rate: r,
            video: vec![track(1, TrackKind::Video, vec![clip(10, 5, 0, 24), clip(12, 0, 100, 0)])],
            audio: vec![track(2, TrackKind::Audio, vec![clip(11, 5, 3, 24), clip(13, 0, 100, 0)])],
            ..Default::default()
        });
        let mut l = Links::default();
        l.sync(&s);
        assert_eq!(l.offset(s.clip(11).unwrap(), TrackKind::Audio, r), 3);
        assert_eq!(l.offset(s.clip(10).unwrap(), TrackKind::Video, r), -3);
        assert_eq!(l.members(5).collect::<Vec<_>>().len(), 2);
        assert!(l.twin(s.clip(12).unwrap(), TrackKind::Video) && !l.twin(s.clip(10).unwrap(), TrackKind::Video));
    }
}
