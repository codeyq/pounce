//! What is asked in every frame of the interface and for every call is found without going through the timeline, and says what going through it says.
use pn_base::*;
use pn_model::edit::{Gap, gap_at, gaps_of};
use pn_model::*;
use std::sync::Arc;

fn rng(seed: u64) -> impl FnMut(u64) -> u64 {
    let mut x = seed;
    move |n| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    }
}
/// Tracks of clips with gaps between some of them; sound begins and ends between frames.
fn timeline(clips: usize) -> Sequence {
    let mut r = rng(0x1234_5678_9abc);
    let rate = FrameRate::new(30000, 1001);
    let mut id = 1;
    let mut track = |kind: TrackKind, r: &mut dyn FnMut(u64) -> u64| {
        let (mut t, mut v) = (Time::ZERO, vec![]);
        for _ in 0..clips {
            t += match r(4) {
                0 => rate.from_frame(r(9) as i64),
                1 if kind == TrackKind::Audio => Time(r(40_000_000) as i64),
                _ => Time::ZERO,
            };
            let off = if kind == TrackKind::Audio { Time(r(1_000_000) as i64) } else { Time::ZERO };
            let dur = rate.from_frame(1 + r(30) as i64) + off;
            id += 1;
            let markers = if r(50) == 0 { vec![Marker { id: 100_000 + id, t: Time(r(1000) as i64), ..Default::default() }] } else { vec![] };
            v.push(Arc::new(Clip { id, start: t, dur, media: 1 + r(5), link: if r(3) == 0 { 0 } else { 1 + r(clips as u64) }, markers, ..Default::default() }));
            t += dur
        }
        id += 1;
        Arc::new(Track { id, kind, clips: v, ..Default::default() })
    };
    let video = (0..3).map(|_| track(TrackKind::Video, &mut r)).collect();
    let audio = (0..3).map(|_| track(TrackKind::Audio, &mut r)).collect();
    Sequence { id: 1, rate, video, audio, ..Default::default() }
}
#[test]
fn a_gap_is_the_one_that_is_there() {
    let s = timeline(60);
    let mut r = rng(77);
    let mut hits = 0;
    for t in s.tracks() {
        let all = gaps_of(&s, &[t.id]);
        let end = t.end().0;
        let mut at: Vec<Time> = (0..4000).map(|_| Time(r(end as u64 + 1_000_000) as i64)).collect();
        // and where things begin and end, and beside that
        at.extend(t.clips.iter().flat_map(|c| [c.start, c.end()]).flat_map(|t| [t - Time(1), t, t + Time(1)]));
        at.extend(all.iter().flat_map(|g| [g.from, g.to, g.from - Time(1), g.to - Time(1)]));
        for x in at.into_iter().filter(|x| x.0 >= 0) {
            let want: Option<Gap> = all.iter().find(|g| g.from <= x && x < g.to).copied();
            assert_eq!(gap_at(&s, t.id, x), want, "{x:?}");
            hits += want.is_some() as u32
        }
    }
    assert!(hits > 500, "{hits}");
    assert_eq!(gap_at(&s, 99_999_999, Time::ZERO), None);
}
#[test]
fn a_clip_that_was_found_is_not_searched() {
    let s = timeline(2000);
    let of = |id: Id| s.tracks().find_map(|t| t.clips.iter().position(|c| c.id == id).map(|i| (t.id, i, id)));
    let ids: Vec<Id> = s.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).step_by(37).collect();
    for id in ids.iter().chain(&[0, 7_777_777]) {
        assert_eq!(s.find(*id).map(|f| (f.0.id, f.1, f.2.id)), of(*id));
    }
    let id = s.audio[2].clips[1999].id;
    s.find(id);
    #[cfg(debug_assertions)]
    let before = searched();
    for _ in 0..1000 {
        assert_eq!(s.clip(id).unwrap().id, id)
    }
    #[cfg(debug_assertions)]
    assert_eq!(searched(), before, "it was looked for again");
    // a clip that went somewhere else, and another timeline
    let mut o = s.clone();
    let c = Arc::make_mut(&mut o.audio[2]).clips.pop().unwrap();
    assert!(o.find(id).is_none());
    Arc::make_mut(&mut o.video[0]).clips.insert(0, c);
    assert_eq!(o.find(id).map(|f| (f.0.id, f.1)), Some((o.video[0].id, 0)));
    assert_eq!(s.find(id).map(|f| (f.0.id, f.1)), Some((s.audio[2].id, 1999)));
}
#[test]
fn markers_and_uses_are_what_they_were() {
    let s = timeline(400);
    let all = pn_model::edit::markers(&s);
    let mut naive: Vec<Id> = s.tracks().flat_map(|t| t.clips.iter()).flat_map(|c| c.markers.iter().map(|m| m.id)).collect();
    let mut found: Vec<Id> = all.iter().map(|m| m.marker.id).collect();
    assert!(all.windows(2).all(|w| w[0].t <= w[1].t));
    (naive.sort(), found.sort());
    assert_eq!(naive, found);
    // a picture and the sound linked to it are one use
    let mut p = Project::default();
    let mut uses: std::collections::HashMap<Id, std::collections::HashSet<(Id, Id)>> = Default::default();
    for c in s.tracks().flat_map(|t| t.clips.iter()) {
        uses.entry(c.media).or_default().insert(if c.link == 0 { (0, c.id) } else { (1, c.link) });
    }
    p.sequences.insert(1, Arc::new(s));
    let counted = use_counts(&p);
    assert_eq!(counted.len(), uses.len());
    uses.into_iter().for_each(|(m, n)| assert_eq!(counted[&m] as usize, n.len()));
}
