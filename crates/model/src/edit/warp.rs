//! Warp markers of a clip's sound: places of its recording that are put at a moment of the clip; between them it is stretched or pressed together. They are the
//! points of its map from time to source (`Clip::remap`) between the first and the last one, joined by straight pieces.
use crate::model::*;
use crate::params::Interp;
use pn_base::*;

/// Markers are at least so far apart, on the clip and in its recording.
pub const APART: Time = Time(FLICKS / 100);
/// How fast and how slow a piece may be.
pub const PACE: [f64; 2] = [0.1, 10.0];

fn clip(p: &mut Project, seq: Id, id: Id) -> Result<&mut Clip> {
    let s = p.seq(seq).with_context(|| format!("no timeline:{seq}"))?;
    let (t, _, c) = s.find(id).with_context(|| format!("no clip:{id}"))?;
    ensure!(t.kind == TrackKind::Audio, "clip:{id} is not sound: warp markers are of the clip on the audio track");
    ensure!(!t.locked, "track {} is locked", s.track_label(t.id));
    ensure!(c.has_source() && !c.freeze, "clip:{id} has no recording to stretch");
    ensure!(!c.reverse, "clip:{id} plays backwards: warp markers need it to go forwards");
    ensure!(straight(c), "clip:{id} has a speed ramp, whose pieces are no straight ones: warp markers need it taken away (speed op=reset)");
    p.clip_mut(seq, id)
}
fn straight(c: &Clip) -> bool {
    c.remap.iter().all(|r| r.interp == Interp::Linear) && c.remap.windows(2).all(|w| w[1].src > w[0].src)
}
/// The markers: where each is on the timeline and what of the recording it holds.
pub fn markers(c: &Clip) -> Vec<(Time, Time)> {
    if c.remap.len() < 3 || !straight(c) {
        return vec![];
    }
    let inner = &c.remap[1..c.remap.len() - 1];
    inner.iter().map(|r| (r.t - c.key_origin + c.start, r.src)).filter(|m| m.0 > c.start && m.0 < c.end()).collect()
}
/// Its two ends as points of the map.
fn ends(c: &mut Clip) {
    if c.remap.len() >= 2 {
        return;
    }
    let head = c.key_origin;
    let (a, b) = c.source_range();
    c.remap = vec![RemapPoint::new(head, a), RemapPoint::new(head + c.dur, b)];
}
/// Without a marker it has one speed again.
fn settle(c: &mut Clip) {
    if c.remap.len() != 2 {
        return;
    }
    let (a, b) = (c.remap[0], c.remap[1]);
    let head = c.source_time(c.start);
    let (dt, ds) = ((b.t - a.t).0, (b.src - a.src).0);
    let v = ds as f64 / dt.max(1) as f64;
    // (what it had before, when that is what comes out)
    if (v - c.speed).abs() > 1e-9 {
        c.speed = if ds == dt { 1.0 } else { v };
    }
    c.src_in = head;
    c.remap.clear();
}
/// The point of a marker that is at a time of the timeline: of those that the clip shows (a clip that was cut has those of the other part, too).
fn near(c: &Clip, at: Time) -> Option<usize> {
    let t = at - c.start + c.key_origin;
    let shown = |t: Time| t > c.key_origin && t < c.key_origin + c.dur;
    (1..c.remap.len().saturating_sub(1)).filter(|i| shown(c.remap[*i].t) && (c.remap[*i].t - t).0.abs() <= FLICKS / 100).min_by_key(|i| (c.remap[*i].t - t).0.abs())
}
fn within(c: &Clip, at: Time) -> Result<()> {
    ensure!(at > c.start + APART && at < c.end() - APART, "a warp marker lies inside of the clip, {:.3} to {:.3} s, not at {:.3}", c.start.secs(), c.end().secs(), at.secs());
    Ok(())
}
/// Holds what is heard at `at` there. Nothing sounds different.
pub fn add(p: &mut Project, seq: Id, id: Id, at: Time) -> Result<()> {
    let c = clip(p, seq, id)?;
    within(c, at)?;
    ensure!(near(c, at).is_none(), "a warp marker of clip:{id} is at {:.3} s already", at.secs());
    let src = c.source_time(at);
    ends(c);
    let t = at - c.start + c.key_origin;
    let i = c.remap.partition_point(|r| r.t < t);
    c.remap.insert(i, RemapPoint::new(t, src));
    Ok(())
}
/// What a marker holds is heard at `to` from now on.
pub fn shift(p: &mut Project, seq: Id, id: Id, at: Time, to: Time) -> Result<()> {
    let c = clip(p, seq, id)?;
    let i = near(c, at).with_context(|| format!("no warp marker of clip:{id} is at {:.3} s{}", at.secs(), told(c)))?;
    within(c, to)?;
    let t = to - c.start + c.key_origin;
    let (a, b) = (c.remap[i - 1], c.remap[i + 1]);
    let m = c.remap[i];
    ensure!(t > a.t + APART && t < b.t - APART, "the marker stays between its neighbours, {:.3} to {:.3} s", (a.t - c.key_origin + c.start).secs(), (b.t - c.key_origin + c.start).secs());
    for (from, till) in [((a.t, a.src), (t, m.src)), ((t, m.src), (b.t, b.src))] {
        let v = (till.1 - from.1).0 as f64 / (till.0 - from.0).0 as f64;
        ensure!((PACE[0]..=PACE[1]).contains(&v), "a piece would be played at {:.0} %: {:.0} to {:.0} % is possible", v * 100.0, PACE[0] * 100.0, PACE[1] * 100.0);
    }
    let was = c.clone();
    c.remap[i].t = t;
    super::retime::markers_go(c, &was);
    Ok(())
}
pub fn remove(p: &mut Project, seq: Id, id: Id, at: Time) -> Result<()> {
    let c = clip(p, seq, id)?;
    let i = near(c, at).with_context(|| format!("no warp marker of clip:{id} is at {:.3} s{}", at.secs(), told(c)))?;
    let was = c.clone();
    c.remap.remove(i);
    settle(c);
    super::retime::markers_go(c, &was);
    Ok(())
}
/// All of them.
pub fn clear(p: &mut Project, seq: Id, id: Id) -> Result<usize> {
    let c = clip(p, seq, id)?;
    let n = c.remap.len().saturating_sub(2);
    if n > 0 {
        let last = c.remap.len() - 1;
        let was = c.clone();
        c.remap = vec![c.remap[0], c.remap[last]];
        settle(c);
        super::retime::markers_go(c, &was);
    }
    Ok(n)
}
fn told(c: &Clip) -> String {
    let m = markers(c);
    if m.is_empty() { "; it has none (op=add puts one)".into() } else { format!("; they are at {}", m.iter().map(|m| format!("{:.3}", m.0.secs())).collect::<Vec<_>>().join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn project() -> Project {
        let mut p = Project { next_id: 500, ..Default::default() };
        let a = AudioStream { codec: "pcm".into(), channels: 1, sample_rate: 48000, duration: Time::SECOND * 60, ..Default::default() };
        p.add_media(MediaItem { id: 7, info: MediaInfo { duration: Time::SECOND * 60, audio: vec![a], ..Default::default() }, ..Default::default() });
        let c = Clip { id: 30, media: 7, start: Time::SECOND * 2, dur: Time::SECOND * 10, src_in: Time::SECOND * 5, key_origin: Time::SECOND * 3, ..Default::default() };
        let t = Track { id: 20, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
        p.sequences.insert(5, Arc::new(Sequence { id: 5, rate: FrameRate::new(25, 1), audio: vec![Arc::new(t)], ..Default::default() }));
        p
    }
    fn c(p: &Project) -> Clip {
        (**p.seq(5).unwrap().clip(30).unwrap()).clone()
    }
    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }
    #[test]
    fn the_map_is_exact_at_markers_and_straight_between() {
        let mut p = project();
        let before = c(&p);
        add(&mut p, 5, 30, s(4.0)).unwrap();
        add(&mut p, 5, 30, s(8.0)).unwrap();
        // nothing is heard elsewhere yet
        for i in 0..=1000 {
            let t = s(2.0) + Time(Time::SECOND.0 * 10 * i / 1000);
            assert_eq!(c(&p).source_time(t), before.source_time(t), "{i}");
        }
        shift(&mut p, 5, 30, s(4.0), s(5.5)).unwrap();
        shift(&mut p, 5, 30, s(8.0), s(7.25)).unwrap();
        let k = c(&p);
        assert_eq!(markers(&k), [(s(5.5), s(7.0)), (s(7.25), s(11.0))]);
        // to the flick, at the markers and at both ends
        for (t, src) in [(2.0, 5.0), (5.5, 7.0), (7.25, 11.0)] {
            assert_eq!(k.source_time(s(t)), s(src), "{t}");
        }
        assert!((k.source_time(s(12.0) - Time(1)) - s(15.0)).0.abs() <= 2);
        // straight: half of a piece is half of its recording
        assert!((k.source_time(s(3.75)) - s(6.0)).0.abs() <= 1 && (k.source_time(s(6.375)) - s(9.0)).0.abs() <= 1);
        // taken away: as it was, in every field
        assert_eq!(clear(&mut p, 5, 30).unwrap(), 2);
        assert_eq!(c(&p), before);
    }
    /// What is marked on the clip is marked on its content.
    #[test]
    fn markers_of_the_clip_go_with_it() {
        let mut p = project();
        let k = c(&p);
        let here = |k: &Clip| k.markers.iter().map(|m| (k.start + (m.t - k.key_origin), m.dur)).collect::<Vec<_>>();
        p.clip_mut(5, 30).unwrap().markers = [(2.0, 0.0), (4.0, 0.0), (7.0, 1.0), (11.0, 0.0)].iter().enumerate().map(|(i, (t, d))| Marker { id: 900 + i as u64, t: s(*t) - k.start + k.key_origin, dur: s(*d), ..Default::default() }).collect();
        let held: Vec<Time> = here(&c(&p)).iter().map(|m| c(&p).source_time(m.0)).collect();
        let was = here(&c(&p));
        add(&mut p, 5, 30, s(6.0)).unwrap();
        assert_eq!(here(&c(&p)), was);
        shift(&mut p, 5, 30, s(6.0), s(8.0)).unwrap();
        let k = c(&p);
        for (m, src) in here(&k).iter().zip(&held) {
            assert!((k.source_time(m.0) - *src).0.abs() <= 2, "{m:?} {src:?}");
        }
        assert!((here(&k)[1].0 - s(5.0)).0.abs() <= 2 && (here(&k)[2].1 - s(2.0 / 3.0)).0.abs() <= 4, "{:?}", here(&k));
        remove(&mut p, 5, 30, s(8.0)).unwrap();
        for (a, b) in here(&c(&p)).iter().zip(&was) {
            assert!((a.0 - b.0).0.abs() <= 4 && (a.1 - b.1).0.abs() <= 4, "{a:?} {b:?}");
        }
    }
    #[test]
    fn what_cannot_be_is_refused() {
        let mut p = project();
        let e = |r: Result<()>| format!("{:#}", r.unwrap_err());
        assert!(e(add(&mut p, 5, 30, s(1.0))).contains("inside of the clip"));
        assert!(e(shift(&mut p, 5, 30, s(4.0), s(5.0))).contains("it has none"));
        add(&mut p, 5, 30, s(4.0)).unwrap();
        assert!(e(add(&mut p, 5, 30, s(4.005))).contains("already"));
        assert!(e(shift(&mut p, 5, 30, s(4.0), s(2.02))).contains("%"));
        add(&mut p, 5, 30, s(6.0)).unwrap();
        assert!(e(shift(&mut p, 5, 30, s(4.0), s(6.5))).contains("between its neighbours"));
        assert!(e(remove(&mut p, 5, 30, s(5.0))).contains("4.000, 6.000"));
        remove(&mut p, 5, 30, s(4.0)).unwrap();
        remove(&mut p, 5, 30, s(6.0)).unwrap();
        assert!(c(&p).remap.is_empty());
        p.clip_mut(5, 30).unwrap().reverse = true;
        assert!(e(add(&mut p, 5, 30, s(4.0))).contains("backwards"));
        // at another speed: that speed again
        let mut p = project();
        p.clip_mut(5, 30).unwrap().speed = 1.5;
        let was = c(&p);
        add(&mut p, 5, 30, s(4.0)).unwrap();
        shift(&mut p, 5, 30, s(4.0), s(6.0)).unwrap();
        remove(&mut p, 5, 30, s(6.0)).unwrap();
        assert_eq!(c(&p), was);
    }
}
