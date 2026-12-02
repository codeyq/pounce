//! Layers of a track go as its clips do (G-97 i): whatever opens or closes time on the track, what is heard of a layer at a moment is still of the same moment of
//! the recording as what is heard of its track.
use pn_base::*;
use pn_model::edit::{self, PlaceMode, RippleOptions, RippleReport, RippleTracks, SourceSpec, TrimBy};
use pn_model::*;
use std::sync::Arc;

const R: FrameRate = FrameRate { num: 25, den: 1 };
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// V1 (10): two pictures. A1 (20): two clips with a gap between them, 30 [0..50), 31 [60..150). A2 (21), A3 (22): layers of A1; A2 has one long recording (32), A3
/// two (33 [0..40), 34 [70..150)). A4 (23): another track with a long sound (35). Every clip plays what lies at its place: source = timeline.
fn project() -> Project {
    let mut p = Project { next_id: 500, ..Default::default() };
    for id in [1, 2, 3, 4, 6] {
        let a = AudioStream { codec: "pcm".into(), channels: 1, sample_rate: 48000, duration: Time::SECOND * 60, ..Default::default() };
        let v = VideoStream { width: 64, height: 64, rate: R, frames: 1500, duration: Time::SECOND * 60, ..Default::default() };
        p.add_media(MediaItem { id, name: format!("m{id}"), info: MediaInfo { duration: Time::SECOND * 60, video: if id == 6 { vec![v] } else { vec![] }, audio: vec![a], ..Default::default() }, ..Default::default() });
    }
    let c = |id: Id, media: Id, a: i64, b: i64| Arc::new(Clip { id, media, start: f(a), dur: f(b - a), src_in: f(a) + f(100), ..Default::default() });
    let t = |id: Id, kind, layer_of: Id, clips: Vec<ClipRef>| Arc::new(Track { id, kind, clips, feed: Feed { layer_of, ..Default::default() }, ..Default::default() });
    let s = Sequence {
        id: 5,
        rate: R,
        width: 64,
        height: 64,
        video: vec![t(10, TrackKind::Video, 0, vec![c(40, 6, 0, 60), c(41, 6, 60, 150)])],
        audio: vec![
            t(20, TrackKind::Audio, 0, vec![c(30, 1, 0, 50), c(31, 1, 60, 150)]),
            t(21, TrackKind::Audio, 20, vec![c(32, 2, 0, 150)]),
            t(22, TrackKind::Audio, 20, vec![c(33, 3, 0, 40), c(34, 3, 70, 150)]),
            t(23, TrackKind::Audio, 0, vec![c(35, 4, 0, 150)]),
        ],
        ..Default::default()
    };
    p.active_sequence = 5;
    p.sequences.insert(5, Arc::new(s));
    p
}
fn at(p: &Project, track: Id, n: i64) -> Option<Time> {
    let t = f(n) + Time(FLICKS / 50);
    p.seq(5).unwrap().track(track).unwrap().at(t).map(|(_, c)| c.source_time(t))
}
/// Frames at which a layer has something else than its track, where both have something.
fn beside(p: &Project, layer: Id) -> Vec<(i64, Option<Time>, Option<Time>)> {
    (0..400).map(|n| (n, at(p, 20, n), at(p, layer, n))).filter(|(_, a, b)| a.is_some() && b.is_some() && a != b).collect()
}
fn run(p: &mut Project, what: &str, op: impl FnOnce(&mut Project) -> Result<()>) -> RippleReport {
    let before = p.clone();
    let (_, r) = edit::rippling(RippleOptions::default(), || op(p)).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    let bad = pn_model::validate::validate(p);
    assert!(bad.is_empty(), "{what}: {bad:?}");
    let _ = before;
    r
}
type Op = fn(&mut Project) -> Result<()>;
fn ops() -> Vec<(&'static str, Op)> {
    vec![
        ("ripple delete of the first clip", |p| edit::remove_clips(p, 5, &[30], true, true)),
        ("ripple delete of a part", |p| {
            edit::split(p, 5, f(20), &[20], true)?;
            edit::remove_clips(p, 5, &[30], true, true)
        }),
        ("gap closed", |p| edit::close_gap(p, 5, 20, f(55))),
        ("all gaps closed", |p| edit::close_all_gaps(p, 5, 20).map(drop)),
        ("a range taken out", |p| edit::extract(p, 5, f(70), f(90), &[20])),
        ("two ranges taken out", |p| edit::extract_ranges(p, 5, &[(f(10), f(20), vec![20]), (f(70), f(90), vec![20])])),
        ("a gap put in", |p| edit::paste_gap(p, 5, f(25), f(10), &[20])),
        ("a gap made everywhere", |p| edit::insert_gap(p, 5, f(55), f(10))),
        ("head trimmed", |p| edit::trim_to(p, 5, &[31], f(75), true, true)),
        ("head extended", |p| edit::trim_to(p, 5, &[31], f(55), true, true)),
        ("tail trimmed", |p| edit::trim_to(p, 5, &[30], f(35), false, true)),
        ("tail extended", |p| edit::trim_to(p, 5, &[30], f(58), false, true)),
        ("several heads and tails", |p| {
            edit::trim_set(p, 5, &[(30, false), (31, true)], TrimBy::Ripple, -f(5), true).map(drop)
        }),
        ("heads that ripple", |p| {
            edit::split(p, 5, f(100), &[20], true)?;
            let right = p.seq(5).unwrap().track(20).unwrap().clips[2].id;
            edit::trim_set(p, 5, &[(31, true), (right, true)], TrimBy::Ripple, f(6), true).map(drop)
        }),
        ("a source put in", |p| edit::place(p, 5, &SourceSpec { media: 4, want_video: false, src_in: Some(f(300)), src_out: Some(f(320)), ..Default::default() }, PlaceMode::Insert, f(25), None, Some(20), None).map(drop)),
        ("moved by insert", |p| edit::move_clips(p, 5, &[30], f(80), 0, PlaceMode::Insert, false, true).map(drop)),
        ("a part moved by insert", |p| {
            edit::split(p, 5, f(20), &[20], true)?;
            edit::move_clips(p, 5, &[30], f(70), 0, PlaceMode::Insert, false, true).map(drop)
        }),
        ("a gap on the track of pictures", |p| edit::extract(p, 5, f(50), f(55), &[10])),
    ]
}
#[test]
fn layers_stay_beside_their_track() {
    for (what, op) in ops() {
        let mut p = project();
        for l in [21, 22] {
            assert_eq!(beside(&p, l), []);
        }
        let r = run(&mut p, what, op);
        let named = |l: Id| r.stayed.contains(&l);
        for l in [21, 22] {
            let b = beside(&p, l);
            assert!(b.is_empty() || named(l), "{what}: layer {l}: {:?}", b.first());
            // what is edited itself takes its layers along whatever there is
            if !what.contains("pictures") {
                assert!(b.is_empty() && !named(l), "{what}: layer {l} stayed: {:?}", b.first())
            }
        }
        // the sound of another track is never cut
        let other = p.seq(5).unwrap().track(23).unwrap().clone();
        assert_eq!((other.clips.len(), other.clips[0].dur), (1, f(150)), "{what}");
    }
}
/// What a layer had in the time that closes is gone with it and named; where nothing was nothing is named.
#[test]
fn what_layers_lose_is_named() {
    let mut p = project();
    let r = run(&mut p, "part", |p| edit::extract(p, 5, f(45), f(65), &[20]));
    assert_eq!(r.layers, [21]);
    let mut p = project();
    let r = run(&mut p, "opened", |p| edit::paste_gap(p, 5, f(25), f(10), &[20]));
    assert!(r.layers.is_empty());
    // the edit of a layer is of the layer alone
    let mut p = project();
    let before = p.seq(5).unwrap().track(20).unwrap().clips.clone();
    edit::rippling(RippleOptions { tracks: RippleTracks::Only(vec![]) }, || edit::extract(&mut p, 5, f(10), f(20), &[21])).unwrap();
    assert_eq!(p.seq(5).unwrap().track(20).unwrap().clips, before);
    assert_eq!(p.seq(5).unwrap().track(22).unwrap().clips.len(), 2);
}
/// Without sync lock, and where only the edited tracks go, layers go with their track all the same; a locked one stays as it is, and so does all of the edit that
/// would need it.
#[test]
fn layers_go_whatever_follows() {
    let mut p = project();
    for id in [21, 22] {
        p.track_mut(5, id).unwrap().sync_lock = false;
    }
    edit::rippling(RippleOptions { tracks: RippleTracks::Only(vec![]) }, || edit::extract(&mut p, 5, f(70), f(90), &[20])).unwrap();
    for l in [21, 22] {
        assert_eq!(beside(&p, l), []);
    }
    assert_eq!(at(&p, 23, 95), Some(f(195) + Time(FLICKS / 50)), "another track stays");
    // nor does its own sync lock count where the track goes along with another edit
    let mut p = project();
    for id in [21, 22] {
        p.track_mut(5, id).unwrap().sync_lock = false;
    }
    let (_, r) = edit::rippling(RippleOptions::default(), || edit::extract(&mut p, 5, f(50), f(55), &[10])).unwrap();
    assert_eq!((p.seq(5).unwrap().track(20).unwrap().clips[1].start, p.seq(5).unwrap().track(22).unwrap().clips[1].start), (f(55), f(65)), "{r:?}");
    assert!(!r.stayed.contains(&22), "{r:?}");
    // and a track that does not go keeps its layers where they are
    let mut p = project();
    p.track_mut(5, 20).unwrap().sync_lock = false;
    let was = p.seq(5).unwrap().track(22).unwrap().clips.clone();
    edit::rippling(RippleOptions::default(), || edit::extract(&mut p, 5, f(50), f(55), &[10])).unwrap();
    assert_eq!(p.seq(5).unwrap().track(22).unwrap().clips, was);
    let mut p = project();
    p.track_mut(5, 21).unwrap().locked = true;
    let was = p.seq(5).unwrap().track(21).unwrap().clips.clone();
    let (_, r) = edit::rippling(RippleOptions::default(), || edit::extract(&mut p, 5, f(70), f(90), &[20])).unwrap();
    assert_eq!(p.seq(5).unwrap().track(21).unwrap().clips, was);
    assert!(r.stayed.contains(&21), "{r:?}");
    assert_eq!(beside(&p, 22), []);
}
/// Where the track itself cannot go, because it is locked, its layers stay beside it.
#[test]
fn layers_stay_with_a_locked_track() {
    for tracks in [RippleTracks::Locked, RippleTracks::All] {
        let mut p = project();
        p.track_mut(5, 20).unwrap().locked = true;
        let was = p.seq(5).unwrap().clone();
        edit::rippling(RippleOptions { tracks }, || edit::extract(&mut p, 5, f(50), f(55), &[10])).unwrap();
        for id in [20, 21, 22] {
            assert_eq!(p.seq(5).unwrap().track(id).unwrap().clips, was.track(id).unwrap().clips, "{id}");
        }
    }
}
