//! Editing operations, one behaviour per test.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

// ------------------------------------------------------------------ place
#[test]
fn overwrite_carves_what_is_underneath() {
    for r in RATES {
        let mut g = Rig::new(r);
        g.put(0, 0, 100);
        g.is("V1 0-100@0 | A1 0-100@0");
        g.put(40, 500, 520);
        g.is("V1 0-40@0 40-60@500 60-100@60 | A1 0-40@0 40-60@500 60-100@60");
        // the right remainders are linked to each other, not to the left ones
        let t = g.track("V1").clips.clone();
        let a = g.track("A1").clips.clone();
        assert_eq!((t[0].link, t[1].link, t[2].link), (a[0].link, a[1].link, a[2].link));
        assert!(t[0].link != t[2].link && t[1].link != 0 && t[2].link != 0);
        g.put(90, 0, 50);
        g.is("V1 0-40@0 40-60@500 60-90@60 90-140@0 | A1 0-40@0 40-60@500 60-90@60 90-140@0");
        g.put(0, 10, 200);
        g.is("V1 0-190@10 | A1 0-190@10");
    }
}
#[test]
fn insert_splits_its_targets_only() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    let music = g.put_a(0, 0, 200, "A2");
    g.put_v(60, 300, 350, "V2");
    g.tm("V2").sync_lock = false;
    add_marker(&mut g.p, g.s, Marker { t: g.r.from_frame(80), ..Default::default() }).unwrap();
    add_marker(&mut g.p, g.s, Marker { t: g.r.from_frame(10), ..Default::default() }).unwrap();
    let (s, src, t) = (g.s, range(g.m, g.r, 600, 630), g.f(50));
    let x = place(&mut g.p, s, &src, PlaceMode::Insert, t, None, None, None).unwrap();
    assert_eq!((x.start, x.end), (g.f(50), g.f(80)));
    g.is("V1 0-50@0 50-80@600 80-130@50 | V2 60-110@300 | A1 0-50@0 50-80@600 80-130@50 | A2 0-200@0");
    assert_eq!(g.seq().markers.iter().map(|m| g.r.to_frame(m.t)).collect::<Vec<_>>(), [10, 110]);
    assert_eq!(g.c(music).end(), g.f(200));
}
#[test]
fn locked_tracks_are_never_touched() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    g.put_a(0, 0, 200, "A2");
    g.tm("A2").locked = true;
    let (s, src, t) = (g.s, range(g.m, g.r, 600, 630), g.f(50));
    place(&mut g.p, s, &src, PlaceMode::Insert, t, None, None, None).unwrap();
    g.is("V1 0-50@0 50-80@600 80-130@50 | A1 0-50@0 50-80@600 80-130@50 | A2 0-200@0");
    g.tm("V1").locked = true;
    let v1 = g.tid("V1");
    let e = place(&mut g.p, s, &src, PlaceMode::Insert, t, Some(v1), None, None).unwrap_err();
    assert!(e.to_string().contains("V1 is locked"), "{e}");
    // None never means another track than the targeted one, whatever lies on the next
    let e = place(&mut g.p, s, &src, PlaceMode::Overwrite, t, None, None, None).unwrap_err();
    assert!(e.to_string().contains("V1 is locked") && !g.show().contains("V2"), "{e}");
    g.tm("V1").target = false;
    let alone = SourceSpec { want_audio: false, ..src };
    place(&mut g.p, s, &alone, PlaceMode::Overwrite, t, None, None, None).unwrap();
    assert!(g.show().contains("V2 50-80@600"), "{}", g.show());
}
#[test]
fn append_goes_behind_both_targets() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    g.put_a(100, 0, 20, "A1");
    let (s, src) = (g.s, range(g.m, g.r, 600, 630));
    place(&mut g.p, s, &src, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    g.is("V1 0-100@0 120-150@600 | A1 0-100@0 100-120@0 120-150@600");
}
#[test]
fn place_on_top_finds_or_makes_a_free_track() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    let (s, src) = (g.s, range(g.m, g.r, 600, 630));
    for _ in 0..2 {
        place(&mut g.p, s, &src, PlaceMode::PlaceOnTop, g.r.from_frame(20), None, None, None).unwrap();
    }
    g.is("V1 0-100@0 | V2 20-50@600 | V3 20-50@600 | A1 0-100@0 | A2 20-50@600 | A3 20-50@600");
}
#[test]
fn replace_keeps_the_slot() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(10, 0, 100);
    let s = g.s;
    g.p.clip_mut(s, v).unwrap().video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
    let m2 = footage(&mut g.p, R24, 400, 1);
    let t = g.f(50);
    let x = place(&mut g.p, s, &SourceSpec { src_in: Some(R24.from_frame(30)), ..media(m2) }, PlaceMode::Replace, t, None, None, None).unwrap();
    assert_eq!((x.video, x.audio), (vec![v], vec![a]));
    g.is("V1 10-110@30 | A1 10-110@30");
    assert_eq!(g.c(v).media, m2);
    assert_eq!(g.c(v).video.float(schemas::clip_video(), "opacity", Time::ZERO), 50.0);
    let short = footage(&mut g.p, R24, 60, 1);
    let e = place(&mut g.p, s, &media(short), PlaceMode::Replace, t, None, None, None).unwrap_err();
    assert!(e.to_string().contains("100 frames needed, 60 available"), "{e}");
    assert!(place(&mut g.p, s, &media(m2), PlaceMode::Replace, g.r.from_frame(500), None, None, None).is_err());
}
#[test]
fn fit_to_fill_changes_the_speed() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 200);
    let (s, src, t, d) = (g.s, range(g.m, g.r, 600, 700), g.f(50), g.f(50));
    place(&mut g.p, s, &src, PlaceMode::FitToFill, t, None, None, Some(d)).unwrap();
    g.is("V1 0-50@0 50-100@600x2 100-200@100 | A1 0-50@0 50-100@600x2 100-200@100");
    assert!(place(&mut g.p, s, &src, PlaceMode::FitToFill, t, None, None, None).is_err());
    // 1 % to 10 000 %, both ends of it still go
    let before = g.p.clone();
    for (frames, range_of, goes) in [(100, 10_000, true), (100, 10_001, false), (400, 4, true), (404, 4, false), (401, 4, false)] {
        g.p = before.clone();
        let src = range(g.m, g.r, 500, 500 + frames);
        let r = place(&mut g.p, s, &src, PlaceMode::FitToFill, t, None, None, Some(g.r.from_frame(range_of)));
        match r {
            Ok(o) if goes => assert_eq!(g.c(o.video[0]).speed, frames as f64 / range_of as f64),
            Err(e) if !goes => assert!(e.to_string().contains("out of range") && g.p == before, "{e}"),
            r => panic!("{frames} frames into {range_of}: {r:?}"),
        }
    }
}
/// What was marked fills the range: the speed is their ratio, the first frame is the marked one, the last one is of the marked range and no frame behind
/// it is shown, for picture and sound.
#[test]
fn fit_to_fill_begins_and_ends_on_the_marked_frames() {
    for r in RATES {
        let mut n = 7u64;
        let mut int = |a: i64, b: i64| {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            a + ((n >> 33) % (b - a + 1) as u64) as i64
        };
        for _ in 0..60 {
            let mut g = Rig::new(r);
            let (a, len, at, dur) = (int(0, 500), int(1, 400), int(0, 300), int(4, 400));
            let (s, src) = (g.s, range(g.m, r, a, a + len));
            let o = place(&mut g.p, s, &src, PlaceMode::FitToFill, r.from_frame(at), None, None, Some(r.from_frame(dur))).unwrap();
            for id in o.video.iter().chain(&o.audio) {
                let c = g.c(*id);
                assert_eq!((c.start, c.dur), (r.from_frame(at), r.from_frame(dur)), "{r}");
                assert!((c.speed - r.from_frame(len).0 as f64 / r.from_frame(dur).0 as f64).abs() < 1e-12);
                let shown: Vec<i64> = (0..dur).map(|k| r.to_frame(c.source_time(c.start + r.from_frame(k)))).collect();
                assert_eq!((shown[0], shown[dur as usize - 1]), (a, a + (dur - 1) * len / dur), "{r} {len} in {dur}");
                assert!(shown.iter().all(|x| (a..a + len).contains(x)), "{r}: {shown:?} of {a}..{}", a + len);
                let (x, y) = c.source_range();
                assert!((x - r.from_frame(a)).abs().0 <= 32 && (y - r.from_frame(a + len)).abs().0 <= 256, "{r}: what is heard {x:?} {y:?}");
            }
        }
    }
}
#[test]
fn ripple_overwrite_moves_the_rest() {
    for (len, want) in [(30, "V1 0-50@0 50-80@600 80-180@200 | A1 0-50@0 50-80@600 80-180@200"), (250, "V1 0-50@0 50-300@600 300-400@200 | A1 0-50@0 50-300@600 300-400@200")] {
        let mut g = Rig::new(R24);
        g.put(0, 0, 50);
        g.put(50, 50, 200);
        g.put(200, 200, 300);
        let (s, src, t) = (g.s, range(g.m, g.r, 600, 600 + len), g.f(100));
        place(&mut g.p, s, &src, PlaceMode::RippleOverwrite, t, None, None, None).unwrap();
        g.is(want);
    }
}
/// Whatever is put in whatever place: the timeline gets longer or shorter by the difference of the two lengths, what lies before stays, what lies behind
/// moves by it and shows the same.
#[test]
fn ripple_overwrite_changes_the_length_by_the_difference() {
    let mut n = 11u64;
    let mut int = |a: i64, b: i64| {
        n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        a + ((n >> 33) % (b - a + 1) as u64) as i64
    };
    let (mut grew, mut shrank) = (0, 0);
    for r in RATES {
        for _ in 0..40 {
            let mut g = Rig::new(r);
            let (mut t, mut clips) = (0, vec![]);
            for _ in 0..int(2, 6) {
                let (a, len) = (int(0, 500), int(2, 120));
                clips.push((g.put(t, a, a + len).0, t, len, a));
                t += len + if int(0, 2) == 0 { int(1, 30) } else { 0 };
            }
            let k = int(0, clips.len() as i64 - 1) as usize;
            let (_, at, old, _) = clips[k];
            let (a, new) = (int(0, 500), int(1, 200));
            let (s, src) = (g.s, range(g.m, r, a, a + new));
            let was = g.seq().duration();
            let here = r.from_frame(at + int(0, old - 1));
            let o = place(&mut g.p, s, &src, PlaceMode::RippleOverwrite, here, None, None, None).unwrap();
            g.ok();
            let d = new - old;
            assert_eq!(g.seq().duration() - was, r.from_frame(d), "{r}: {new} for {old}");
            for track in ["V1", "A1"] {
                let v: Vec<(i64, i64, i64)> = g.track(track).clips.iter().map(|c| (r.to_frame(c.start), r.to_frame(c.end()), r.to_frame(c.source_time(c.start)))).collect();
                let want: Vec<(i64, i64, i64)> = clips
                    .iter()
                    .enumerate()
                    .map(|(i, (_, t, len, src))| match i {
                        i if i < k => (*t, t + len, *src),
                        i if i == k => (at, at + new, a),
                        _ => (t + d, t + d + len, *src),
                    })
                    .collect();
                assert_eq!(v, want, "{r} {track}: {new} for {old} at {at}");
            }
            assert_eq!((g.c(o.video[0]).start, g.c(o.video[0]).link), (r.from_frame(at), g.c(o.audio[0]).link));
            grew += (d > 0) as usize;
            shrank += (d < 0) as usize;
        }
    }
    assert!(grew > 50 && shrank > 20, "{grew} {shrank}");
}
#[test]
fn three_point_editing() {
    let mut g = Rig::new(R24);
    let (s, m, f) = (g.s, g.m, |n| R24.from_frame(n));
    // source in + timeline range
    place(&mut g.p, s, &SourceSpec { src_in: Some(f(100)), ..media(m) }, PlaceMode::Overwrite, f(0), None, None, Some(f(40))).unwrap();
    // source out + timeline range: back-timed
    place(&mut g.p, s, &SourceSpec { src_out: Some(f(100)), ..media(m) }, PlaceMode::Overwrite, f(40), None, None, Some(f(40))).unwrap();
    g.is("V1 0-40@100 40-80@60 | A1 0-40@100 40-80@60");
    let e = place(&mut g.p, s, &SourceSpec { src_in: Some(f(990)), ..media(m) }, PlaceMode::Overwrite, f(0), None, None, Some(f(40))).unwrap_err();
    assert!(e.to_string().contains("40 frames needed, 10 available"), "{e}");
    assert!(place(&mut g.p, s, &SourceSpec { src_in: Some(f(2000)), ..media(m) }, PlaceMode::Overwrite, f(0), None, None, None).is_err());
    assert!(place(&mut g.p, s, &media(m), PlaceMode::Overwrite, f(-5), None, None, None).is_err());
}
#[test]
fn stills_titles_and_generators_have_free_length() {
    let mut g = Rig::new(R24);
    let (s, photo) = (g.s, still(&mut g.p));
    place(&mut g.p, s, &media(photo), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    place(&mut g.p, s, &SourceSpec { kind: ClipKind::Title, generator: "lower_third".into(), src_out: Some(Time::from_secs(2.0)), ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let x = place(&mut g.p, s, &SourceSpec { kind: ClipKind::Generator, generator: "smpte_bars".into(), ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, Some(Time::SECOND)).unwrap();
    // bars come with their tone
    g.is("V1 0-120@0 120-168 168-192 | A1 168-192");
    assert_eq!((handle_head(&g.p, g.c(x.audio[0])), g.c(x.audio[0]).link == g.c(x.video[0]).link), (Time::MAX, true));
    assert_eq!((handle_head(&g.p, g.c(x.video[0])), handle_tail(&g.p, g.c(x.video[0]))), (Time::MAX, Time::MAX));
    assert!(place(&mut g.p, s, &SourceSpec { kind: ClipKind::Generator, generator: "nope".into(), ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap_err().to_string().contains("smpte_bars"));
    assert_eq!(g.c(g.track("V1").clips[1].id).gen_params.text("text"), "姓名\n职务");
}
#[test]
fn several_audio_streams_use_consecutive_tracks() {
    let mut g = Rig::new(R24);
    let (s, m) = (g.s, footage(&mut g.p, R24, 50, 4));
    let x = place(&mut g.p, s, &media(m), PlaceMode::Overwrite, Time::ZERO, None, None, None).unwrap();
    g.is("V1 0-50@0 | A1 0-50@0 | A2 0-50@0 | A3 0-50@0 | A4 0-50@0");
    assert_eq!(x.audio.iter().map(|a| g.c(*a).stream).collect::<Vec<_>>(), [0, 1, 2, 3]);
    assert_eq!(expand_linked(g.seq(), &[x.audio[2]]).len(), 5);
}
#[test]
fn mixed_rates_stay_inside_the_media() {
    for seq in RATES {
        for med in RATES {
            let mut p = Project::default();
            let m = footage(&mut p, med, 100, 1);
            let s = new_sequence(&mut p, "", seq, 1920, 1080, 1, 1).unwrap();
            let x = place(&mut p, s, &media(m), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
            let c = p.sequences[&s].clip(x.video[0]).unwrap();
            assert!(c.src_in.0 >= 0 && c.source_range().1 <= med.from_frame(100) + Time(32));
            assert!(c.dur + seq.frame_dur() > med.from_frame(100), "no more than a frame is lost");
            assert_eq!(seq.snap(c.dur), c.dur);
        }
    }
}
#[test]
fn nothing_to_place_is_an_error() {
    let mut g = Rig::new(R24);
    let (s, m, music) = (g.s, g.m, song(&mut g.p, 10.0));
    for src in [SourceSpec { want_video: false, want_audio: false, ..media(m) }, SourceSpec { want_audio: false, ..media(music) }, media(9999), SourceSpec { speed: 0.0, ..media(m) }, SourceSpec { video_stream: 3, ..media(m) }] {
        assert!(place(&mut g.p, s, &src, PlaceMode::Append, Time::ZERO, None, None, None).is_err(), "{src:?}");
    }
    let before = g.p.clone();
    assert!(place(&mut g.p, s, &media(9999), PlaceMode::Append, Time::ZERO, None, None, None).is_err());
    assert!(before == g.p, "a failing edit changes nothing");
    place(&mut g.p, s, &media(music), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    g.is("A1 0-240@0");
}
// ------------------------------------------------------------------ timelines & tracks
#[test]
fn timelines_from_media() {
    let mut p = Project::default();
    let a = footage(&mut p, FrameRate::new(60000, 1001), 120, 1);
    let b = footage(&mut p, FrameRate::new(24, 1), 48, 2);
    let s = sequence_from_media(&mut p, &[a, b], "Dailies").unwrap();
    let q = &p.sequences[&s];
    assert_eq!((q.rate, q.width, q.height, q.drop_frame, p.active_sequence), (FrameRate::new(60000, 1001), 1920, 1080, true, s));
    assert_eq!((q.video.len(), q.audio.len(), q.video[0].clips.len(), q.audio[1].clips.len()), (1, 2, 2, 1));
    assert!(sequence_from_media(&mut p, &[77], "x").is_err());
    assert!(new_sequence(&mut p, "", FrameRate::new(29733, 1000), 1920, 1080, 1, 1).unwrap_err().to_string().contains("29.97"));
    let d = duplicate_sequence(&mut p, s, "").unwrap();
    let (q, e) = (&p.sequences[&s], &p.sequences[&d]);
    assert_eq!((e.name.as_str(), e.video[0].clips.len()), ("Dailies copy", 2));
    let ids = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).flat_map(|c| [c.id, c.link]).collect::<Vec<_>>();
    assert!(ids(q).iter().all(|i| *i == 0 || !ids(e).contains(i)), "no shared ids");
    assert_eq!(e.video[0].clips[1].link, e.audio[1].clips[0].link);
    // sound continues behind the first clip's only stream: the second clip starts where both are free
    assert_eq!(q.video[0].clips[0].end(), q.video[0].clips[1].start);
    assert!(pn_model::validate::validate(&p).is_empty());
}
#[test]
fn track_management() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let v3 = add_track(&mut g.p, s, TrackKind::Video, None, "").unwrap();
    let bottom = add_track(&mut g.p, s, TrackKind::Video, Some(0), "Plate").unwrap();
    assert_eq!(g.seq().video.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Plate", "V1", "V2", ""]);
    assert_eq!((g.seq().track_label(v3).as_str(), g.seq().track_label(bottom).as_str()), ("V4", "V1"), "called by their place");
    move_track(&mut g.p, s, v3, 0).unwrap();
    assert_eq!(g.seq().track_label(bottom), "V2");
    assert!(move_track(&mut g.p, s, v3, 9).is_err() && add_track(&mut g.p, s, TrackKind::Audio, Some(9), "").is_err());
    g.p.track_mut(s, v3).unwrap().locked = true;
    assert!(remove_track(&mut g.p, s, v3).is_err());
    remove_track(&mut g.p, s, bottom).unwrap();
    assert_eq!(g.seq().video.len(), 3);
    g.ok();
}
/// On top is the first track above that is free for the whole of it: one that is there is used, however many there are; what only touches it
/// is no obstacle, what reaches into it by a frame is; a locked one is not used.
#[test]
fn place_on_top_uses_the_free_track_that_is_there() {
    let on_top = |g: &mut Rig, at: i64| {
        let (s, src) = (g.s, range(g.m, g.r, 600, 630));
        place(&mut g.p, s, &src, PlaceMode::PlaceOnTop, g.r.from_frame(at), None, None, None).unwrap();
        g.ok();
    };
    let count = |g: &Rig| (g.seq().video.len(), g.seq().audio.len());
    // V2 and A2 are there and empty
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    on_top(&mut g, 20);
    g.is("V1 0-100@0 | V2 20-50@600 | A1 0-100@0 | A2 20-50@600");
    assert_eq!(count(&g), (2, 2), "no track was made");
    // they have something elsewhere, and what touches the range
    on_top(&mut g, 50);
    g.is("V1 0-100@0 | V2 20-50@600 50-80@600 | A1 0-100@0 | A2 20-50@600 50-80@600");
    assert_eq!(count(&g), (2, 2));
    // one frame of something in it: the next, which is made once and then used
    on_top(&mut g, 79);
    g.is("V1 0-100@0 | V2 20-50@600 50-80@600 | V3 79-109@600 | A1 0-100@0 | A2 20-50@600 50-80@600 | A3 79-109@600");
    on_top(&mut g, 21);
    on_top(&mut g, 120);
    assert_eq!(count(&g), (3, 3));
    g.is("V1 0-100@0 | V2 20-50@600 50-80@600 120-150@600 | V3 21-51@600 79-109@600 | A1 0-100@0 120-150@600 | A2 20-50@600 50-80@600 | A3 21-51@600 79-109@600");
    // a locked track is passed
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    g.tm("V2").locked = true;
    g.tm("A2").locked = true;
    on_top(&mut g, 20);
    g.is("V1 0-100@0 | V3 20-50@600 | A1 0-100@0 | A3 20-50@600");
}
/// PT of the item: whatever lies there, no clip that is there changes, nothing overlaps, and no lower track above the first was free.
#[test]
fn place_on_top_changes_nothing_that_is_there() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut below = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut made, mut used) = (0, 0);
    for _ in 0..300 {
        let mut g = Rig::new(R24);
        for _ in 0..below(4) {
            let kind = if below(2) == 0 { TrackKind::Video } else { TrackKind::Audio };
            let s = g.s;
            add_track(&mut g.p, s, kind, None, "").unwrap();
        }
        for _ in 0..below(14) {
            let (v, a) = (below(g.seq().video.len() as u64) + 1, below(g.seq().audio.len() as u64) + 1);
            let (at, len) = (below(200) as i64, 1 + below(60) as i64);
            match below(3) {
                0 => drop(g.put_on(at, 0, len, &format!("V{v}"), &format!("A{a}"))),
                1 => drop(g.put_v(at, 0, len, &format!("V{v}"))),
                _ => drop(g.put_a(at, 0, len, &format!("A{a}"))),
            }
        }
        let before = g.seq().clone();
        let (at, len) = (below(220) as i64, 1 + below(80) as i64);
        let (s, src, t) = (g.s, range(g.m, g.r, 100, 100 + len), g.f(at));
        let x = place(&mut g.p, s, &src, PlaceMode::PlaceOnTop, t, None, None, None).unwrap();
        g.ok();
        let after = g.seq().clone();
        for old in before.tracks() {
            let now = after.track(old.id).unwrap();
            let kept: Vec<&ClipRef> = now.clips.iter().filter(|c| !x.video.contains(&c.id) && !x.audio.contains(&c.id)).collect();
            assert!(kept.len() == old.clips.len() && kept.iter().zip(&old.clips).all(|(a, b)| **a == *b), "{}", g.show());
        }
        let (i, j) = (t, g.f(at + len));
        let free = |t: &Track| t.clips.iter().all(|c| c.end() <= i || c.start >= j);
        for (list, id, first) in [(&before.video, x.video[0], 1), (&before.audio, x.audio[0], 0)] {
            let kind = &after.find(id).unwrap().0.kind;
            let at = after.list(*kind).iter().position(|t| t.clips.iter().any(|c| c.id == id)).unwrap();
            let want = (first..list.len()).find(|k| free(&list[*k])).unwrap_or(list.len().max(first));
            assert_eq!(at, want, "{}", g.show());
            assert_eq!(after.list(*kind).len(), list.len().max(want + 1), "no track besides it");
            if want < list.len() { used += 1 } else { made += 1 }
        }
    }
    assert!(made > 60 && used > 200, "{made} made, {used} used");
}
