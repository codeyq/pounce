//! Two people on one gapless timeline: the order of its clips and their lengths come together, and what lies over a picture lies over it still.
use pn_base::*;
use pn_model::edit as ed;
use pn_model::merge3::{Conflict, Side};
use pn_model::*;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Six shots of 50 frames with their sound, of one recording; over each a title, a caption, a marker, from its tenth frame on.
fn film() -> (Project, Id) {
    let mut p = Project::default();
    let d = f(20_000);
    let v = VideoStream { codec: "h264".into(), rate: R, duration: d, frames: 20_000, width: 64, height: 36, par: 1.0, ..Default::default() };
    let a = AudioStream { channels: 2, sample_rate: 48000, duration: d, ..Default::default() };
    let m = p.add_media(MediaItem { name: "film.mov".into(), path: "/m/film.mov".into(), info: MediaInfo { duration: d, video: vec![v], audio: vec![a], ..Default::default() }, offline: true, ..Default::default() });
    let (mut v, mut a, mut over, mut subs, mut marks) = (vec![], vec![], vec![], vec![], vec![]);
    for i in 0..6i64 {
        let link = p.new_id();
        let x = Clip { id: p.new_id(), link, media: m, name: format!("shot {i}"), start: f(i * 50), dur: f(50), src_in: f(1000 * (i + 1)), ..Default::default() };
        a.push(Arc::new(Clip { id: p.new_id(), ..x.clone() }));
        v.push(Arc::new(x));
        for (l, n) in [(&mut over, "title"), (&mut subs, "said")] {
            let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("{n} {i}"), start: f(i * 50 + 10), dur: f(20), ..Default::default() };
            t.gen_params.set_text("text", "x");
            l.push(Arc::new(t))
        }
        marks.push(Marker { id: p.new_id(), t: f(i * 50 + 12), name: format!("mark {i}"), ..Default::default() })
    }
    let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
    let (video, audio, subs) = (vec![track(TrackKind::Video, v), track(TrackKind::Video, over)], vec![track(TrackKind::Audio, a)], vec![track(TrackKind::Subtitle, subs)]);
    let s = p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 64, height: 36, video, audio, subs, markers: marks, ..Default::default() });
    ed::gapless::set_gapless(&mut p, s, true).unwrap();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    (p, s)
}
fn shot(p: &Project, s: Id, n: &str) -> ClipRef {
    p.seq(s).unwrap().video[0].clips.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no {n}")).clone()
}
type Edit = fn(&mut Project, Id);
fn cut(p: &mut Project, s: Id, n: &str, at: i64) {
    let c = shot(p, s, n);
    ed::split_clip(p, s, c.id, c.start + f(at), true).unwrap();
}
fn out(p: &mut Project, s: Id, n: &str) {
    let c = shot(p, s, n).id;
    ed::remove_clips(p, s, &[c], true, true).unwrap()
}
fn trim(p: &mut Project, s: Id, n: &str, head: bool, by: i64) {
    let c = shot(p, s, n).id;
    ed::trim(p, s, c, head, f(by), true, true).unwrap();
}
fn add(p: &mut Project, s: Id, n: &str, mode: ed::PlaceMode, at: i64) {
    let m = *p.media.keys().next().unwrap();
    let spec = ed::SourceSpec { media: m, src_in: Some(f(9000)), src_out: Some(f(9030)), ..Default::default() };
    let track = p.seq(s).unwrap().video[0].id;
    let r = ed::place(p, s, &spec, mode, f(at), Some(track), None, None).unwrap();
    p.clip_mut(s, r.video[0]).unwrap().name = n.into()
}
/// The film as it is seen: its shots in order with their first frame and length; what is wrong with it: gaps, sound beside its picture, what lies over another picture than its own.
fn look(p: &Project, s: Id) -> (Vec<(String, i64, i64)>, Vec<String>) {
    let q = p.seq(s).unwrap();
    let fr = |t: Time| R.to_frame_round(t);
    let (mut at, mut bad) = (Time::ZERO, validate::validate(p));
    for c in &q.video[0].clips {
        if c.start != at {
            bad.push(format!("'{}' begins at {} and not at {}", c.name, fr(c.start), fr(at)))
        }
        at = c.end();
        let sound = q.audio.iter().flat_map(|t| &t.clips).find(|x| x.link == c.link && c.link != 0);
        if sound.is_none_or(|x| (x.start, x.dur, x.src_in) != (c.start, c.dur, c.src_in)) {
            bad.push(format!("the sound of '{}' is elsewhere: {:?}", c.name, sound.map(|x| (fr(x.start), fr(x.dur), fr(x.src_in)))))
        }
    }
    // (the moment of the recording that each belongs to)
    let under = |t: Time| q.video[0].clips.iter().find(|c| c.contains(t)).map(|c| fr(c.source_time(t)));
    let there = |m: i64| q.video[0].clips.iter().any(|c| fr(c.src_in) <= m && m < fr(c.src_in + c.dur));
    // (of a caption its middle counts)
    let over = q.video[1..].iter().flat_map(|t| &t.clips).map(|c| (c.name.clone(), c.start, 10));
    let over = over.chain(q.subs.iter().flat_map(|t| &t.clips).map(|c| (c.name.clone(), c.start + c.dur / 2, 20))).chain(q.markers.iter().map(|m| (m.name.clone(), m.t, 12)));
    for (n, t, k) in over {
        let Some(i) = n.rsplit(' ').next().and_then(|x| x.parse::<i64>().ok()) else { continue };
        let want = 1000 * (i + 1) + k;
        if there(want) && under(t) != Some(want) {
            bad.push(format!("'{n}' lies over {:?}, not {want}", under(t)))
        }
    }
    (q.video[0].clips.iter().map(|c| (c.name.clone(), fr(c.src_in), fr(c.dur))).collect(), bad)
}
fn both(a: Edit, b: Edit, side: Option<Side>) -> (Project, Id, Vec<Conflict>, Vec<Conflict>) {
    let (p, s) = film();
    let (mut x, mut y) = (p.clone(), p.clone());
    a(&mut x, s);
    b(&mut y, s);
    let j = ways::join(&p, &x, &y, &|_| side).unwrap();
    (j.p, s, j.open, j.settled.into_iter().map(|x| x.0).collect())
}
/// What comes together without anybody deciding: the same as if both had been done one after the other, whoever was first.
#[test]
fn both_hold() {
    let last: &[(&str, i64)] = &[("shot 0", 50), ("shot 1", 50), ("shot 2", 50), ("shot 3", 50), ("shot 4", 50)];
    let cases: Vec<(Edit, Edit, Vec<(&str, i64)>)> = vec![
        (|p, s| out(p, s, "shot 5"), |p, s| add(p, s, "new", ed::PlaceMode::Append, 0), [last, &[("new", 30)]].concat()),
        (|p, s| out(p, s, "shot 1"), |p, s| out(p, s, "shot 2"), vec![("shot 0", 50), ("shot 3", 50), ("shot 4", 50), ("shot 5", 50)]),
        (|p, s| out(p, s, "shot 1"), |p, s| out(p, s, "shot 1"), vec![("shot 0", 50), ("shot 2", 50), ("shot 3", 50), ("shot 4", 50), ("shot 5", 50)]),
        (|p, s| trim(p, s, "shot 2", true, 8), |p, s| trim(p, s, "shot 2", false, -9), vec![("shot 0", 50), ("shot 1", 50), ("shot 2", 33), ("shot 3", 50), ("shot 4", 50), ("shot 5", 50)]),
        (|p, s| add(p, s, "new", ed::PlaceMode::Insert, 70), |p, s| out(p, s, "shot 4"), vec![("shot 0", 50), ("shot 1", 20), ("new", 30), ("shot 1", 30), ("shot 2", 50), ("shot 3", 50), ("shot 5", 50)]),
        (|p, s| cut(p, s, "shot 3", 20), |p, s| trim(p, s, "shot 0", false, -5), vec![("shot 0", 45), ("shot 1", 50), ("shot 2", 50), ("shot 3", 20), ("shot 3", 30), ("shot 4", 50), ("shot 5", 50)]),
    ];
    for (i, (a, b, want)) in cases.into_iter().enumerate() {
        for (x, y) in [(a, b), (b, a)] {
            let (p, s, open, _) = both(x, y, None);
            assert_eq!(open, vec![], "case {i}");
            let (is, bad) = look(&p, s);
            assert!(bad.is_empty(), "case {i}: {bad:#?}");
            assert_eq!(is.iter().map(|c| (&*c.0, c.2)).collect::<Vec<_>>(), want, "case {i}");
            assert!(p.seq(s).unwrap().tracks().all(|t| !t.clips.is_empty()), "case {i}: a track that had room once is left over")
        }
    }
}
fn over(p: &mut Project, s: Id, kind: TrackKind, name: &str, at: i64) -> Id {
    let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, name: name.into(), start: f(at), dur: f(8), ..Default::default() };
    t.gen_params.set_text("text", name);
    let (id, q) = (t.id, p.seq_mut(s).unwrap());
    let l = &mut Arc::make_mut(if kind == TrackKind::Subtitle { &mut q.subs[0] } else { &mut q.video[1] }).clips;
    l.push(Arc::new(t));
    l.sort_by_key(|c| c.start);
    ed::gapless::connect_all(q);
    id
}
/// Titles that both have put at one place lie on two tracks; captions at one time are a conflict, and the one that does not hold is on a track beside it.
#[test]
fn two_at_one_place() {
    let a: Edit = |p, s| drop(over(p, s, TrackKind::Video, "a", 135));
    let b: Edit = |p, s| drop(over(p, s, TrackKind::Video, "b", 138));
    let (p, s, open, _) = both(a, b, None);
    assert_eq!((open, look(&p, s).1), (vec![], vec![]));
    let at = |n: &str, p: &Project| p.seq(s).unwrap().tracks().flat_map(|t| t.clips.iter().map(move |c| (t.id, c))).find(|c| c.1.name == n).map(|(t, c)| (t, R.to_frame_round(c.start))).unwrap();
    assert!(at("a", &p).0 != at("b", &p).0 && (at("a", &p).1, at("b", &p).1) == (135, 138));
    let a: Edit = |p, s| drop(over(p, s, TrackKind::Subtitle, "a", 135));
    let b: Edit = |p, s| drop(over(p, s, TrackKind::Subtitle, "b", 138));
    assert!(both(a, b, None).2.iter().any(|c| c.text.contains("would lie over")));
    let (p, s, _, _) = both(a, b, Some(Side::Theirs));
    assert_eq!((look(&p, s).1, at("b", &p).0), (vec![], p.seq(s).unwrap().subs[0].id));
    assert_ne!(at("a", &p).0, at("b", &p).0);
}
/// One makes a shot twice as fast, the other puts a title over a moment of it: it lies over that moment.
#[test]
fn over_a_shot_that_became_faster() {
    let fast: Edit = |p, s| {
        let c = shot(p, s, "shot 2").id;
        ed::set_speed(p, s, c, 2.0, false, true, false, true).unwrap()
    };
    let title: Edit = |p, s| drop(over(p, s, TrackKind::Video, "late", 100 + 40));
    for (x, y) in [(fast, title), (title, fast)] {
        let (p, s, open, _) = both(x, y, None);
        assert_eq!((open, look(&p, s).1), (vec![], vec![]));
        let t = p.seq(s).unwrap().tracks().flat_map(|t| &t.clips).find(|c| c.name == "late").unwrap().start;
        assert_eq!(R.to_frame_round(t), 100 + 20);
    }
}
/// What cannot is named, and is as one of them had it, whole.
#[test]
fn what_does_not_come_together() {
    let cases: Vec<(&str, Edit, Edit)> = vec![
        ("cut, and shortened", |p, s| cut(p, s, "shot 2", 20), |p, s| trim(p, s, "shot 2", false, -10)),
        ("cut, and taken out", |p, s| cut(p, s, "shot 2", 20), |p, s| out(p, s, "shot 2")),
        ("taken out, and cut", |p, s| out(p, s, "shot 2"), |p, s| cut(p, s, "shot 2", 20)),
        ("cut twice", |p, s| cut(p, s, "shot 2", 20), |p, s| cut(p, s, "shot 2", 35)),
        ("something in its middle, and taken out", |p, s| add(p, s, "new", ed::PlaceMode::Insert, 120), |p, s| out(p, s, "shot 2")),
    ];
    for (what, a, b) in cases {
        let (_, s, open, _) = both(a, b, None);
        assert!(open.iter().any(|c| c.object.starts_with("clip:") && c.text.contains("cut in two")), "{what}: {open:?}");
        for side in [Side::Ours, Side::Theirs] {
            let (p, _, open, settled) = both(a, b, Some(side));
            assert!(open.is_empty() && !settled.is_empty(), "{what}: {open:?}");
            let (is, bad) = look(&p, s);
            assert!(bad.is_empty(), "{what} {side:?}: {bad:#?}");
            // the shot as that one has it
            let (mut q, _) = film();
            if side == Side::Ours { a(&mut q, s) } else { b(&mut q, s) }
            let of = |v: &[(String, i64, i64)]| v.iter().filter(|c| c.0 == "shot 2").cloned().collect::<Vec<_>>();
            assert_eq!(of(&is), of(&look(&q, s).0), "{what} {side:?}");
        }
    }
    // a shot that one has shortened and the other taken out comes back with what lies over it
    for (a, b, side) in [((|p, s| out(p, s, "shot 2")) as Edit, (|p, s| trim(p, s, "shot 2", true, 4)) as Edit, Side::Theirs), (|p, s| trim(p, s, "shot 2", true, 4), |p, s| out(p, s, "shot 2"), Side::Ours)] {
        let (p, s, _, settled) = both(a, b, Some(side));
        let (is, bad) = look(&p, s);
        assert!(bad.is_empty() && is.len() == 6 && !settled.is_empty(), "{side:?}: {is:?} {bad:#?}");
    }
    // a title that both have moved
    let to = |i: i64| move |p: &mut Project, s: Id| { let t = p.seq(s).unwrap().video[1].clips[2].id; ed::move_clips(p, s, &[t], f(i), 0, ed::PlaceMode::Overwrite, false, true).unwrap(); };
    let (p, s) = film();
    let (mut x, mut y) = (p.clone(), p.clone());
    to(30)(&mut x, s);
    to(-60)(&mut y, s);
    let open = ways::join(&p, &x, &y, &|_| None).unwrap().open;
    assert_eq!(open.len(), 1, "{open:?}");
    assert!(open[0].field == "start" && open[0].text.contains("another place"), "{open:?}");
}
/// Somebody's step is taken back from under another's: without a gap, or not at all.
#[test]
fn taken_back_from_under_another() {
    let under = |a: Edit, b: Edit| {
        let (p, s) = film();
        let mut after = p.clone();
        a(&mut after, s);
        let mut now = after.clone();
        b(&mut now, s);
        merge3::merge(&after, &now, &p).map(|q| (look(&q, s), s))
    };
    let ((is, bad), _) = under(|p, s| out(p, s, "shot 5"), |p, s| add(p, s, "new", ed::PlaceMode::Append, 0)).unwrap();
    assert!(bad.is_empty() && is.len() == 7, "{is:?} {bad:?}");
    let ((is, bad), _) = under(|p, s| cut(p, s, "shot 2", 20), |p, s| out(p, s, "shot 4")).unwrap();
    assert!(bad.is_empty() && is.len() == 5 && is[2] == ("shot 2".into(), 3000, 50), "{is:?} {bad:?}");
    // (what was put into the middle of a shot had cut it)
    let ((is, bad), _) = under(|p, s| add(p, s, "new", ed::PlaceMode::Insert, 120), |p, s| p.clip_mut(s, shot(p, s, "shot 4").id).unwrap().label = LabelColor::Orange).unwrap();
    assert!(bad.is_empty() && is.len() == 6 && is[2] == ("shot 2".into(), 3000, 50), "{is:?} {bad:?}");
    // a cut under what was put between its halves, or under a half that is gone, stays
    for b in [(|p, s| add(p, s, "new", ed::PlaceMode::Insert, 120)) as Edit, |p, s| {
        let half = p.seq(s).unwrap().video[0].clips[3].id;
        ed::remove_clips(p, s, &[half], true, true).unwrap()
    }] {
        let e = under(|p, s| cut(p, s, "shot 2", 20), b).unwrap_err();
        assert!(e.iter().any(|c| c.text.contains("cut in two")), "{e:?}");
    }
}
/// One makes the film gapless while the other leaves a gap in it.
#[test]
fn gapless_meanwhile() {
    let (mut p, s) = film();
    ed::gapless::set_gapless(&mut p, s, false).unwrap();
    let (mut x, mut y) = (p.clone(), p.clone());
    ed::gapless::set_gapless(&mut x, s, true).unwrap();
    let c = shot(&y, s, "shot 2").id;
    ed::remove_clips(&mut y, s, &[c], false, true).unwrap();
    let j = ways::join(&p, &x, &y, &|_| None).unwrap();
    assert!(j.open.iter().any(|c| c.field == "gapless"), "{:?}", j.open);
    for side in [Side::Ours, Side::Theirs] {
        let j = ways::join(&p, &x, &y, &|_| Some(side)).unwrap();
        let q = j.p.seq(s).unwrap();
        assert_eq!((q.gapless, ed::gapless::gaps(q).is_empty()), if side == Side::Ours { (true, true) } else { (false, false) });
        if side == Side::Ours {
            assert_eq!(look(&j.p, s).1, Vec::<String>::new())
        }
    }
}
