//! M3: markers of clips, three- and four-point editing, destinations, attributes by groups (roadmap edit-markers, edit-three-point, edit-track-target,
//! edit-paste-attributes).
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
// ------------------------------------------------------------------ markers
fn full_marker(t: i64) -> Marker {
    Marker { id: 0, t: f(t), dur: f(5), name: "Anna laughs".into(), note: "use this".into(), color: LabelColor::Pink, off: false, shapes: vec![], keywords: vec!["laugh".into(), "anna".into()], chapter: None, cue: None, comment: String::new(), others: None }
}
/// The picture of the source under a marker: what "it follows its clip" means.
fn under(g: &Rig, id: Id) -> i64 {
    let m = marker(g.seq(), id).unwrap();
    R24.to_frame(m.clip.unwrap().source_time(m.t))
}
/// Timeline and clip markers have colour, name, note, duration and keywords, and a file brings all of them back.
#[test]
fn markers_persist() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    let s = g.s;
    let on_timeline = add_marker(&mut g.p, s, full_marker(10)).unwrap();
    let on_clip = add_clip_marker(&mut g.p, s, v, full_marker(30)).unwrap();
    assert_ne!(on_timeline, on_clip);
    let text = serde_json::to_string(&g.p).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.sequences[&s], g.p.sequences[&s]);
    for (id, t, clip) in [(on_timeline, 10, None), (on_clip, 30, Some(v))] {
        let m = marker(&back.sequences[&s], id).unwrap();
        assert_eq!((m.t, m.clip.map(|c| c.id)), (f(t), clip));
        let want = full_marker(0);
        let got = m.marker;
        assert_eq!((&got.name, &got.note, got.color, got.dur, &got.keywords), (&want.name, &want.note, want.color, want.dur, &want.keywords));
    }
    g.ok();
}
/// A chapter is a marker of the timeline: its title and its picture come back from a file, the picture goes where the marker goes, on frames; a marker
/// of a clip is none.
#[test]
fn chapters_are_markers_of_the_timeline() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    let s = g.s;
    let chapter = |title: &str, thumb: Time| Some(Chapter { title: title.into(), thumb });
    let a = add_marker(&mut g.p, s, Marker { chapter: chapter("One", f(7) + Time(9)), ..full_marker(10) }).unwrap();
    let get = |p: &Project| { let m = marker(&p.sequences[&s], a).unwrap().marker.clone(); (m.t, m.thumb(), m.title().to_string()) };
    assert_eq!(get(&g.p), (f(10), f(17), "One".into()), "the picture lies on a frame");
    let back: Project = serde_json::from_str(&serde_json::to_string(&g.p).unwrap()).unwrap();
    assert_eq!(get(&back), get(&g.p));
    // moved, by hand and by a ripple: the same picture from it on
    let m = marker(g.seq(), a).unwrap().marker.clone();
    update_marker(&mut g.p, s, Marker { t: f(40), ..m.clone() }).unwrap();
    assert_eq!(get(&g.p), (f(40), f(47), "One".into()));
    let src = range(g.m, R24, 600, 630);
    place(&mut g.p, s, &src, PlaceMode::Insert, f(0), None, None, None).unwrap();
    assert_eq!(get(&g.p), (f(70), f(77), "One".into()));
    // a picture before the marker is never before the timeline
    update_marker(&mut g.p, s, Marker { t: f(5), chapter: chapter(" ", -f(9)), ..m.clone() }).unwrap();
    assert_eq!(get(&g.p), (f(5), f(0), "Anna laughs".into()), "an empty title is the name");
    for t in [i64::MAX / 4, i64::MIN / 4] {
        assert!(update_marker(&mut g.p, s, Marker { chapter: chapter("x", Time(t)), ..m.clone() }).is_err());
    }
    // not on a clip, neither new nor by a change, also one that a trim left outside
    let e = add_clip_marker(&mut g.p, s, v, Marker { chapter: chapter("x", Time::ZERO), ..full_marker(60) }).unwrap_err().to_string();
    assert!(e.contains("marker of the timeline"), "{e}");
    let on_clip = add_clip_marker(&mut g.p, s, v, full_marker(60)).unwrap();
    for trimmed in [false, true] {
        if trimmed {
            trim(&mut g.p, s, v, true, f(50), false, true).unwrap();
            assert!(!marker(g.seq(), on_clip).unwrap().seen());
        }
        let x = marker(g.seq(), on_clip).unwrap();
        let m = Marker { t: x.t, chapter: chapter("x", Time::ZERO), ..x.marker.clone() };
        assert!(update_marker(&mut g.p, s, m).is_err(), "trimmed {trimmed}");
    }
    g.ok();
}
/// A clip's marker follows its clip: it stays on the picture it was put on through every edit of the clip, and goes with its half of a cut.
#[test]
fn a_clip_marker_follows_its_clip() {
    type Act = fn(&mut Rig, Id);
    let acts: &[(&str, Act, bool)] = &[
        ("moved", |g, v| drop(move_clips(&mut g.p, g.s, &[v], f(37), 0, PlaceMode::Overwrite, false, true).unwrap()), true),
        ("head trimmed", |g, v| trim(&mut g.p, g.s, v, true, f(12), false, true).map(drop).unwrap(), true),
        ("tail trimmed", |g, v| trim(&mut g.p, g.s, v, false, f(-12), false, true).map(drop).unwrap(), true),
        ("cut before it", |g, _| split(&mut g.p, g.s, f(20), &[], true).map(drop).unwrap(), true),
        ("cut behind it", |g, _| split(&mut g.p, g.s, f(60), &[], true).map(drop).unwrap(), true),
        ("at 200 %", |g, v| set_speed(&mut g.p, g.s, v, 2.0, false, false, false, true).unwrap(), true),
        ("backwards", |g, v| set_speed(&mut g.p, g.s, v, 1.0, true, false, false, true).unwrap(), false),
        ("rippled by an insert", |g, _| {
            let (s, src) = (g.s, range(g.m, R24, 600, 630));
            place(&mut g.p, s, &src, PlaceMode::Insert, f(0), None, None, None).unwrap();
        }, true),
        ("slipped", |g, v| slip(&mut g.p, g.s, v, f(8), true).map(drop).unwrap(), true),
    ];
    for (what, act, exact) in acts {
        let mut g = Rig::new(R24);
        let (v, _) = g.put(0, 100, 200);
        let s = g.s;
        let id = add_clip_marker(&mut g.p, s, v, full_marker(40)).unwrap();
        assert_eq!(under(&g, id), 140);
        act(&mut g, v);
        g.ok();
        let m = marker(g.seq(), id).unwrap_or_else(|| panic!("{what}: the marker is gone"));
        assert!(m.seen(), "{what}");
        let at = under(&g, id);
        if *exact {
            assert_eq!(at, 140, "{what}");
        } else {
            // backwards its range begins with what was its end: the pictures of the range are the same
            let c = m.clip.unwrap();
            let mut shown: Vec<i64> = (0..5).map(|i| R24.to_frame(c.source_time(m.t + f(i)))).collect();
            shown.sort_unstable();
            assert!(shown.iter().zip(140..145).all(|(a, b)| (a - b).abs() <= 1), "{what}: {shown:?}");
        }
        assert_eq!(m.marker.keywords, ["laugh", "anna"], "{what}");
    }
    // trimmed away it waits, and is back when the clip is
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    let s = g.s;
    let id = add_clip_marker(&mut g.p, s, v, full_marker(40)).unwrap();
    trim(&mut g.p, s, v, true, f(50), false, true).map(drop).unwrap();
    assert!(!marker(g.seq(), id).unwrap().seen());
    assert!(next_marker(g.seq(), f(0), true, |_| true).is_none(), "nobody goes to what is not seen");
    trim(&mut g.p, s, v, true, f(-50), false, true).map(drop).unwrap();
    assert!(marker(g.seq(), id).unwrap().seen() && under(&g, id) == 140);
    // a copy has markers of its own
    let copy = copy_clips(&g.p, s, &[v]).unwrap();
    let new = paste_clips(&mut g.p, s, &copy, f(300), PlaceMode::Overwrite, 0).unwrap()[0];
    let own = g.c(new).markers[0].clone();
    assert!(own.id != id && own.keywords == ["laugh", "anna"]);
    g.ok();
}
/// Add, move, edit, delete: each alike for markers of the timeline and of clips, and each refused where it cannot be.
#[test]
fn markers_are_moved_edited_and_deleted() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(20, 100, 200);
    let s = g.s;
    for clip in [false, true] {
        let id = if clip { add_clip_marker(&mut g.p, s, v, full_marker(40)) } else { add_marker(&mut g.p, s, full_marker(40)) }.unwrap();
        let now = |g: &Rig| marker(g.seq(), id).map(|m| (m.t, Marker { t: m.t, ..m.marker.clone() })).unwrap();
        let m = now(&g).1;
        update_marker(&mut g.p, s, Marker { t: f(55), ..m }).unwrap();
        assert_eq!(now(&g).0, f(55), "moved");
        let m = now(&g).1;
        update_marker(&mut g.p, s, Marker { name: "x".into(), note: "y".into(), color: LabelColor::Teal, dur: f(9), keywords: vec!["k".into()], off: true, ..m }).unwrap();
        let m = now(&g).1;
        assert_eq!((m.t, m.name.as_str(), m.note.as_str(), m.color, m.dur, &m.keywords[..], m.off), (f(55), "x", "y", LabelColor::Teal, f(9), &["k".to_string()][..], true));
        if clip {
            // it cannot leave its clip
            let e = update_marker(&mut g.p, s, Marker { t: f(125), ..m.clone() }).unwrap_err().to_string();
            assert!(e.contains("lies in it"), "{e}");
            // its last frame is still in it, what comes after it is not
            let (from, to) = (g.c(v).start, g.c(v).end());
            for (t, ok) in [(from - f(1), false), (to, false), (from, true), (to - f(1), true), (f(55), true)] {
                assert_eq!(update_marker(&mut g.p, s, Marker { t, ..m.clone() }).is_ok(), ok, "{}", R24.to_frame(t));
                assert_eq!(now(&g).0 == t, ok);
            }
            // and a locked track keeps it
            g.tm("V1").locked = true;
            assert!(update_marker(&mut g.p, s, Marker { t: f(60), ..m }).is_err() && remove_marker(&mut g.p, s, id).is_err());
            assert!(add_clip_marker(&mut g.p, s, v, full_marker(40)).is_err());
            g.tm("V1").locked = false;
        }
        remove_marker(&mut g.p, s, id).unwrap();
        assert!(marker(g.seq(), id).is_none());
        assert!(remove_marker(&mut g.p, s, id).is_err());
        g.ok();
    }
    assert!(add_clip_marker(&mut g.p, s, v, full_marker(5)).is_err(), "outside of the clip");
}
/// Navigation goes through both kinds in time, over hidden ones and those of tracks without auto-select.
#[test]
fn markers_are_gone_to() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    let w = g.put_v(0, 300, 400, "V2");
    let s = g.s;
    let a = add_marker(&mut g.p, s, full_marker(10)).unwrap();
    let b = add_clip_marker(&mut g.p, s, v, full_marker(30)).unwrap();
    let c = add_clip_marker(&mut g.p, s, w, full_marker(50)).unwrap();
    let d = add_marker(&mut g.p, s, Marker { off: true, ..full_marker(60) }).unwrap();
    let e = add_marker(&mut g.p, s, full_marker(70)).unwrap();
    let way = |g: &Rig, forward: bool| {
        let mut t = if forward { Time(-1) } else { f(1000) };
        let mut v = vec![];
        while let Some(m) = next_marker(g.seq(), t, forward, |_| true) {
            v.push(m.marker.id);
            t = m.t;
        }
        v
    };
    assert_eq!(way(&g, true), [a, b, c, e]);
    assert_eq!(way(&g, false), [e, c, b, a]);
    g.tm("V2").auto_select = false;
    assert_eq!(way(&g, true), [a, b, e], "V2 has no auto-select");
    let _ = d;
}
// ------------------------------------------------------------------ three and four points
/// Every combination of the four marks: where it lands and what of the source it shows. 80 frames of media; source 20 to 60, timeline 150 to 198,
/// playhead 10.
#[test]
fn sixteen_combinations() {
    let table: [(&str, &str); 16] = [
        ("", "10-90@0"),
        ("i", "10-70@20"),
        ("o", "10-70@0"),
        ("io", "10-50@20"),
        ("I", "150-230@0"),
        ("Ii", "150-210@20"),
        ("Io", "150-210@0"),
        ("Iio", "150-190@20"),
        // an out point of the timeline alone: back-timed
        ("O", "118-198@0"),
        ("Oi", "138-198@20"),
        ("Oo", "138-198@0"),
        ("Oio", "158-198@20"),
        ("IO", "150-198@0"),
        ("IOi", "150-198@20"),
        // an out point of the source and a range: back-timed
        ("IOo", "150-198@12"),
        ("IOio", "refused"),
    ];
    for mode in [PlaceMode::Overwrite, PlaceMode::Insert, PlaceMode::PlaceOnTop] {
        for (marks, want) in table {
            let mut g = Rig::new(R24);
            let m = footage(&mut g.p, R24, 80, 1);
            let has = |c: char, n: i64| marks.contains(c).then(|| f(n));
            let src = SourceSpec { src_in: has('i', 20), src_out: has('o', 60), ..media(m) };
            let r = Range { start: has('I', 150), end: has('O', 198), ..Default::default() };
            let before = g.seq().clone();
            let x = place_range(&mut g.p, g.s, &src, mode, f(10), r, FourPoint::Ask, None, None);
            if want == "refused" {
                let e = x.unwrap_err().to_string();
                assert!(e.starts_with(DISAGREE) && e.contains("40 frames long, the range 48"), "{e}");
                assert_eq!(*g.seq(), before, "nothing was placed");
                continue;
            }
            x.unwrap_or_else(|e| panic!("{marks}: {e}"));
            let v = if mode == PlaceMode::PlaceOnTop { "V2" } else { "V1" };
            g.is(&format!("{v} {want} | A1 {want}"));
        }
    }
}
/// Four points that agree are placed; that do not are asked about, fitted, or one is left out.
#[test]
fn four_points() {
    let place4 = |four: FourPoint, so: i64| {
        let mut g = Rig::new(R24);
        let m = footage(&mut g.p, R24, 80, 1);
        let src = SourceSpec { src_in: Some(f(20)), src_out: Some(f(so)), ..media(m) };
        let r = Range { start: Some(f(150)), end: Some(f(198)), ..Default::default() };
        place_range(&mut g.p, g.s, &src, PlaceMode::Overwrite, f(10), r, four, None, None).map(|_| g.show())
    };
    assert_eq!(place4(FourPoint::Ask, 68).unwrap(), "V1 150-198@20 | A1 150-198@20", "they agree");
    assert!(place4(FourPoint::Ask, 60).is_err());
    let speed = 40.0 / 48.0;
    assert_eq!(place4(FourPoint::Fit, 60).unwrap(), format!("V1 150-198@20x{speed} | A1 150-198@20x{speed}"));
    assert_eq!(place4(FourPoint::IgnoreSourceIn, 60).unwrap(), "V1 150-198@12 | A1 150-198@12", "the ends meet");
    assert_eq!(place4(FourPoint::IgnoreSourceOut, 60).unwrap(), "V1 150-198@20 | A1 150-198@20");
    assert_eq!(place4(FourPoint::IgnoreRangeIn, 60).unwrap(), "V1 158-198@20 | A1 158-198@20", "the ends meet");
    assert_eq!(place4(FourPoint::IgnoreRangeOut, 60).unwrap(), "V1 150-190@20 | A1 150-190@20");
    // what has no length of its own has no fourth point
    let mut g = Rig::new(R24);
    let photo = still(&mut g.p);
    let src = SourceSpec { src_in: Some(f(0)), src_out: Some(f(30)), ..media(photo) };
    place_range(&mut g.p, g.s, &src, PlaceMode::Overwrite, f(0), Range { start: Some(f(10)), end: Some(f(60)), ..Default::default() }, FourPoint::Ask, None, None).unwrap();
    g.is("V1 10-60@0");
}
/// Back-timing meets the end, and what would begin before the timeline is refused.
#[test]
fn back_timing_has_to_fit() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let src = range(g.m, R24, 0, 100);
    let e = place_range(&mut g.p, s, &src, PlaceMode::Overwrite, f(0), Range { end: Some(f(60)), ..Default::default() }, FourPoint::Ask, None, None).unwrap_err();
    assert!(e.to_string().contains("before the start"), "{e}");
    assert!(g.seq().duration() == Time::ZERO);
}
/// Separate marks of picture and sound: the sound keeps its sync and has its own ends; by marks of the source and of the timeline.
#[test]
fn sound_has_marks_of_its_own() {
    // (source sound in, out, timeline sound in, out) → sound on the timeline
    let cases: &[([Option<i64>; 4], &str)] = &[
        ([Some(10), Some(70), None, None], "V1 100-140@20 | A1 90-150@10"),
        ([Some(30), None, None, None], "V1 100-140@20 | A1 110-140@30"),
        ([None, Some(50), None, None], "V1 100-140@20 | A1 100-130@20"),
        ([None, None, Some(94), Some(146)], "V1 100-140@20 | A1 94-146@14"),
        // the timeline's marks are the last word, edge by edge
        ([Some(10), Some(70), Some(96), None], "V1 100-140@20 | A1 96-150@16"),
    ];
    for (m, want) in cases {
        let mut g = Rig::new(R24);
        let id = footage(&mut g.p, R24, 80, 1);
        let t = |x: Option<i64>| x.map(f);
        let src = SourceSpec { src_in: Some(f(20)), src_out: Some(f(60)), sound_in: t(m[0]), sound_out: t(m[1]), ..media(id) };
        let r = Range { start: Some(f(100)), end: None, sound_start: t(m[2]), sound_end: t(m[3]) };
        place_range(&mut g.p, g.s, &src, PlaceMode::Overwrite, f(0), r, FourPoint::Ask, None, None).unwrap();
        g.is(want);
        // one link, and in sync: the same moment of the source at the same time
        let (v, a) = (g.track("V1").clips[0].clone(), g.track("A1").clips[0].clone());
        assert!(v.link != 0 && v.link == a.link);
        assert_eq!(v.source_time(f(120)), a.source_time(f(120)));
    }
    // only the sound of it: its marks are the marks
    let mut g = Rig::new(R24);
    let id = footage(&mut g.p, R24, 80, 1);
    let src = SourceSpec { src_in: Some(f(20)), src_out: Some(f(60)), sound_in: Some(f(10)), sound_out: Some(f(70)), want_video: false, ..media(id) };
    place_range(&mut g.p, g.s, &src, PlaceMode::Overwrite, f(5), Range::default(), FourPoint::Ask, None, None).unwrap();
    g.is("A1 5-65@10");
    // an insert moves what follows by the picture; the sound lies over its neighbours
    let mut g = Rig::new(R24);
    g.put(0, 300, 400);
    let id = footage(&mut g.p, R24, 80, 1);
    let src = SourceSpec { src_in: Some(f(20)), src_out: Some(f(60)), sound_in: Some(f(10)), sound_out: Some(f(70)), ..media(id) };
    place_range(&mut g.p, g.s, &src, PlaceMode::Insert, f(50), Range::default(), FourPoint::Ask, None, None).unwrap();
    g.is("V1 0-50@300 50-90@20 90-140@350 | A1 0-40@300 40-100@10 100-140@360");
    // what its media does not have is refused
    let mut g = Rig::new(R24);
    let id = footage(&mut g.p, R24, 80, 1);
    let src = SourceSpec { src_in: Some(f(20)), src_out: Some(f(60)), ..media(id) };
    let e = place_range(&mut g.p, g.s, &src, PlaceMode::Overwrite, f(100), Range { sound_start: Some(f(70)), ..Default::default() }, FourPoint::Ask, None, None).unwrap_err();
    assert!(e.to_string().contains("30 frames needed, 20 available"), "{e}");
}
// ------------------------------------------------------------------ destinations
/// Each track of a source lands on the track it was given, and only there; a track of the source without one is not placed.
#[test]
fn tracks_of_a_source_have_destinations() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let id = footage(&mut g.p, R24, 50, 2);
    for (track, source) in [("V2", 1), ("A2", 1), ("A1", 2)] {
        let t = g.tid(track);
        set_destination(&mut g.p, s, t, source).unwrap();
    }
    let x = place(&mut g.p, s, &media(id), PlaceMode::Overwrite, f(0), None, None, None).unwrap();
    g.is("V2 0-50@0 | A1 0-50@0 | A2 0-50@0");
    let stream = |g: &Rig, l: &str| g.track(l).clips[0].stream;
    assert_eq!((stream(&g, "A2"), stream(&g, "A1")), (0, 1));
    assert_eq!(x.audio.len(), 2);
    // the second track of the source goes nowhere
    let t = g.tid("A1");
    set_destination(&mut g.p, s, t, 0).unwrap();
    place(&mut g.p, s, &media(id), PlaceMode::Append, f(0), None, None, None).unwrap();
    g.is("V2 0-50@0 50-100@0 | A1 0-50@0 | A2 0-50@0 50-100@0");
    // a source track has one destination: the other one loses it
    let t = g.tid("V1");
    set_destination(&mut g.p, s, t, 1).unwrap();
    assert_eq!((g.track("V1").source, g.track("V2").source), (1, 0));
    // a track that is named is the last word
    let t = g.tid("V2");
    place(&mut g.p, s, &SourceSpec { want_audio: false, ..media(id) }, PlaceMode::Append, f(0), Some(t), None, None).unwrap();
    assert_eq!(g.track("V2").clips.len(), 3);
    // a locked destination is refused, not passed over
    g.tm("V1").locked = true;
    assert!(place(&mut g.p, s, &media(id), PlaceMode::Append, f(0), None, None, None).unwrap_err().to_string().contains("V1 is locked"));
}
// ------------------------------------------------------------------ attributes
/// A clip that differs from a new one in everything that can be chosen.
fn dressed(g: &mut Rig, v: Id, a: Id) {
    let s = g.s;
    let (cv, ca) = (schemas::clip_video(), schemas::clip_audio());
    let c = g.p.clip_mut(s, v).unwrap();
    for (id, x) in [("rotation", 10.0), ("opacity", 50.0), ("crop_soft", 5.0), ("distort", 0.2), ("stab_zoom", 0.5)] {
        c.video.set_f(cv, id, x).unwrap();
    }
    for (id, x, y) in [("pitch", 1.0, 5.0), ("opacity", 20.0, 80.0), ("motion_blur", 0.1, 0.4)] {
        c.video.add_key(cv, id, Keyframe::new(f(0), x)).unwrap();
        c.video.add_key(cv, id, Keyframe::new(f(20), y)).unwrap();
    }
    let mut glow = Effect::new(700_001, "glow");
    let sch = schemas::video_fx("glow").unwrap();
    let p = sch.defs.iter().find(|d| d.ty.comps() == 1 && !d.ty.discrete()).unwrap();
    glow.params.add_key(sch, p.id, Keyframe::new(f(0), p.min)).unwrap();
    glow.params.add_key(sch, p.id, Keyframe::new(f(10), p.max.min(p.smax))).unwrap();
    c.fx.push(glow);
    (c.fade_in, c.fade_out) = (f(6), f(7));
    let c = g.p.clip_mut(s, a).unwrap();
    c.audio.set_f(ca, "volume", -6.0).unwrap();
    c.audio.set_f(ca, "pitch", 2.0).unwrap();
    c.audio.add_key(ca, "pan", Keyframe::new(f(0), -50.0)).unwrap();
    c.audio.add_key(ca, "pan", Keyframe::new(f(20), 50.0)).unwrap();
    c.afx.push(Effect::new(700_002, "eq"));
    g.p.next_id = 800_000;
    mutate_grade(&mut g.p, s, v, |x| {
        x.name = "look".into();
        x.pipeline.look = "builtin:x".into();
        Ok(())
    })
    .unwrap();
    set_speed(&mut g.p, s, v, 2.0, false, false, true, true).unwrap();
}
/// What of a clip is not that of a new one, in the words of the choices.
fn worn(c: &Clip, sound: bool) -> Vec<String> {
    let mut v = vec![];
    let s = if sound { schemas::clip_audio() } else { schemas::clip_video() };
    let set = if sound { &c.audio } else { &c.video };
    for g in attribute_groups(sound) {
        if s.defs.iter().any(|d| d.group == g && !set.is_default(d.id)) {
            v.push(g.to_string())
        }
    }
    let mut on = |b: bool, n: &str| if b { v.push(n.into()) };
    if sound {
        on(!c.afx.is_empty(), "afx");
    } else {
        on(!c.fx.is_empty(), "fx");
        on(c.grade.as_ref().is_some_and(|g| !g.nodes.is_empty() || !g.name.is_empty()), "grade");
        on(c.grade.as_ref().is_some_and(|g| !g.pipeline.look.is_empty()), "pipeline");
    }
    on(c.fade_in.0 > 0 || c.fade_out.0 > 0, "fades");
    on(c.speed != 1.0, "speed");
    v.sort();
    v
}
fn choice(name: &str) -> Attributes {
    let mut a = Attributes::default();
    match name {
        "fx" => a.attrs.fx = true,
        "afx" => a.attrs.afx = true,
        "grade" => a.attrs.grade = true,
        "pipeline" => a.attrs.pipeline = true,
        "speed" => a.attrs.speed = true,
        "fades" => a.fades = true,
        g => a.groups = vec![g.into()],
    }
    a
}
const PICTURE: [&str; 10] = ["transform", "crop", "composite", "lens", "stabilization", "fx", "grade", "pipeline", "fades", "speed"];
const SOUND: [&str; 4] = ["volume", "pitch", "afx", "speed"];
/// Only the chosen groups change, pasted and removed, each alone and on many clips.
#[test]
fn only_chosen_groups_change() {
    let scene = || {
        let mut g = Rig::new(R24);
        let a = g.put(0, 0, 50);
        let others: Vec<(Id, Id)> = (1..4).map(|i| g.put(i * 60, 100 * i, 100 * i + 50)).collect();
        dressed(&mut g, a.0, a.1);
        (g, a, others)
    };
    for (names, sound) in [(&PICTURE[..], false), (&SOUND[..], true)] {
        let (g, a, _) = scene();
        let all = worn(g.c(if sound { a.1 } else { a.0 }), sound);
        assert!(names.iter().all(|n| all.contains(&n.to_string()) ), "the clip wears everything that can be chosen: {all:?} {names:?}");
        for n in names {
            // pasted: the others get this and nothing else
            let (mut g, a, others) = scene();
            let s = g.s;
            let load = copy_clips(&g.p, s, &[a.0, a.1]).unwrap();
            let to: Vec<Id> = others.iter().map(|o| if sound { o.1 } else { o.0 }).collect();
            paste_chosen(&mut g.p, s, &load, &to, &choice(n)).unwrap();
            for o in &to {
                assert_eq!(worn(g.c(*o), sound), [n.to_string()], "pasting {n}");
            }
            for o in others.iter().map(|o| if sound { o.0 } else { o.1 }) {
                assert!(worn(g.c(o), !sound).is_empty(), "pasting {n} on one kind leaves the other alone");
            }
            g.ok();
            // removed: this goes and nothing else
            let (mut g, a, _) = scene();
            let id = if sound { a.1 } else { a.0 };
            remove_attributes(&mut g.p, g.s, &[id], &choice(n), f(0)).unwrap();
            let want: Vec<String> = all.iter().filter(|x| *x != n).cloned().collect();
            assert_eq!(worn(g.c(id), sound), want, "removing {n}");
            g.ok();
        }
    }
}
/// Which channels a clip plays goes with the settings of its sound, pasted and removed, and with nothing else.
#[test]
fn channels_go_with_the_settings_of_the_sound() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put(0, 0, 50), g.put(60, 100, 150));
    let s = g.s;
    let c = g.p.clip_mut(s, a.1).unwrap();
    (c.channel_mode, c.channel_order) = (2, vec![2, 1]);
    let load = copy_clips(&g.p, s, &[a.0, a.1]).unwrap();
    let sound = Attributes { attrs: PasteAttrs { grade: false, transform: false, fx: false, audio: true, afx: false, speed: false, pipeline: false, title_style: false }, ..Default::default() };
    let of = |g: &Rig, id: Id| (g.c(id).channel_mode, g.c(id).channel_order.clone());
    paste_chosen(&mut g.p, s, &load, &[b.1], &choice("volume")).unwrap();
    assert_eq!(of(&g, b.1), (0, vec![]), "not with a group of settings");
    paste_chosen(&mut g.p, s, &load, &[b.1], &sound).unwrap();
    assert_eq!(of(&g, b.1), (2, vec![2, 1]));
    remove_attributes(&mut g.p, s, &[b.1], &choice("volume"), f(0)).unwrap();
    assert_eq!(of(&g, b.1), (2, vec![2, 1]));
    remove_attributes(&mut g.p, s, &[b.1], &sound, f(0)).unwrap();
    assert_eq!((of(&g, b.1), of(&g, a.1)), ((0, vec![]), (2, vec![2, 1])));
    g.ok();
}
/// Groups of keyframes: with their values, alone, or without.
#[test]
fn keyframes_are_chosen_by_groups() {
    let scene = || {
        let mut g = Rig::new(R24);
        let a = g.put(0, 0, 50);
        let b = g.put(60, 100, 150);
        dressed(&mut g, a.0, a.1);
        (g, a, b)
    };
    let cv = schemas::clip_video();
    let keyed = |c: &Clip| c.video.iter().filter(|v| v.keys.is_some()).map(|v| v.id.to_string()).collect::<Vec<_>>();
    let (mut g, a, b) = scene();
    let s = g.s;
    let load = copy_clips(&g.p, s, &[a.0, a.1]).unwrap();
    // alone: the animated parameters of the group, the values beside them stay
    let only = |n: &str| Attributes { keys: KeyGroups::Only, ..choice(n) };
    paste_chosen(&mut g.p, s, &load, &[b.0], &only("transform")).unwrap();
    assert_eq!((keyed(g.c(b.0)), g.c(b.0).video.float(cv, "rotation", f(0))), (vec!["pitch".to_string()], 0.0));
    let at: Vec<i64> = g.c(b.0).video.keys("pitch").unwrap().iter().map(|k| R24.to_frame(k.t - g.c(b.0).key_origin)).collect();
    // (the copied clip runs at 200 %: its keyframes lie 10 frames apart)
    assert_eq!(at, [0, 10], "their distance from the head");
    paste_chosen(&mut g.p, s, &load, &[b.0], &only("composite")).unwrap();
    assert_eq!(keyed(g.c(b.0)), ["opacity", "pitch"]);
    // of effects: those of the same type, none is added
    paste_chosen(&mut g.p, s, &load, &[b.0], &only("fx")).unwrap();
    assert!(g.c(b.0).fx.is_empty());
    let new = Effect::new(g.p.new_id(), "glow");
    g.p.clip_mut(s, b.0).unwrap().fx.push(new);
    paste_chosen(&mut g.p, s, &load, &[b.0], &only("fx")).unwrap();
    assert!(g.c(b.0).fx.len() == 1 && g.c(b.0).fx[0].params.any_animated());
    // without: the values of the head, nothing animated
    let (mut g, a, b) = scene();
    let load = copy_clips(&g.p, g.s, &[a.0, a.1]).unwrap();
    let mut w = Attributes { keys: KeyGroups::Without, ..choice("composite") };
    w.attrs.fx = true;
    paste_chosen(&mut g.p, g.s, &load, &[b.0], &w).unwrap();
    assert!(keyed(g.c(b.0)).is_empty() && !g.c(b.0).fx[0].params.any_animated());
    assert_eq!(g.c(b.0).video.float(cv, "opacity", f(0)), 20.0);
    // removed: the keyframes of the group go, the value at the moment stays, the other groups keep theirs
    let (mut g, a, _) = scene();
    let mid = g.c(a.0).video.float(cv, "opacity", f(10));
    remove_attributes(&mut g.p, g.s, &[a.0], &only("composite"), f(10)).unwrap();
    assert_eq!(keyed(g.c(a.0)), ["motion_blur", "pitch"]);
    assert_eq!(g.c(a.0).video.float(cv, "opacity", f(0)), mid);
    assert!(g.c(a.0).fx[0].params.any_animated());
    let mut all = only("fx");
    all.attrs.transform = true;
    remove_attributes(&mut g.p, g.s, &[a.0], &all, f(10)).unwrap();
    assert!(keyed(g.c(a.0)).is_empty() && !g.c(a.0).fx[0].params.any_animated());
    assert!(!g.c(a.0).fx.is_empty() && !g.c(a.0).video.is_default("rotation"), "only keyframes went");
    g.ok();
    let _ = Arc::new(());
}
