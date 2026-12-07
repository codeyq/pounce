mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;

const CAN: Can = Can {
    records: false,
    audio: true,
    gaps: true,
    dissolves: true,
    free_transitions: true,
    kinds: true,
    speed: true,
    any_speed: true,
    reverse: true,
    freeze: true,
    ramps: false,
    disabled: false,
    markers: true,
    clip_markers: false,
    chapters: false,
    clip_notes: true,
    switched_off: false,
    labels: true,
    titles: false,
    nested: false,
    multicam: false,
    subtitles: false,
    transform: false,
    keys: false,
    levels: false,
    fades: false,
    grades: false,
    effects: false,
    tracks: false,
    settings: true,
    mixed_rates: false,
    unlinked: true,
    handles: false,
};
/// The media stays, the timelines go: what an editor has when a list comes back.
fn without_timelines(p: &Project) -> Project {
    Project { sequences: Default::default(), active_sequence: 0, ..p.clone() }
}
/// What CMX 3600 says about a track.
fn facts(p: &Project, s: &Sequence, t: &Track) -> Vec<String> {
    t.clips
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = |t: Time| s.rate.to_frame_round(t);
            let touches = t.adjacent_prev(i).is_some();
            let head = c.head.as_ref().map(|h| (h.kind.clone(), f(h.dur), if touches { f(h.dur.mul_f64(h.align as f64)) } else { 0 }));
            let tail = c.tail.as_ref().filter(|_| t.adjacent_next(i).is_none()).map(|h| (h.kind.clone(), f(h.dur)));
            let src = if c.freeze || c.speed == 1.0 { f(c.src_in).to_string() } else { "~".into() };
            let speed = if c.freeze {
                0.0
            } else if c.reverse {
                -c.speed
            } else {
                c.speed
            };
            format!("{:?} {:?} {} {}+{} src {src} ×{speed} {head:?} {tail:?}", c.name, c.note, p.media[&c.media].name, f(c.start), f(c.dur))
        })
        .collect()
}
#[test]
fn round_trip_of_everything_the_format_has() {
    for seed in seeds(400) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, CAN);
        let s = p.seq(id).unwrap();
        let (files, _) = export(&p, id, Format::Edl, &ExportOptions::default()).unwrap();
        let tracks: Vec<&TrackRef> = s.video.iter().filter(|t| !t.clips.is_empty()).collect();
        assert_eq!(files.len(), tracks.len());
        for (i, (file, t)) in files.iter().zip(tracks).enumerate() {
            let text = String::from_utf8(file.1.clone()).unwrap();
            let mut q = without_timelines(&p);
            let r = import(&mut q, &file.1, "edl", &ImportOptions::default()).unwrap_or_else(|e| panic!("seed {seed}: {e:#}\n{text}"));
            check(&q);
            let b = q.seq(r.sequences[0]).unwrap();
            let ctx = format!("seed {seed} {} {}\n{text}", file.0, s.rate);
            assert_eq!((b.rate, b.start_tc, b.drop_frame, &b.name), (s.rate, s.start_tc, s.drop_frame, &s.name), "{ctx}");
            assert_eq!(facts(&q, b, &b.video[0]), facts(&p, s, t), "{ctx}");
            // the source of a retimed clip is exact to the frame the list can name
            for (x, y) in b.video[0].clips.iter().zip(&t.clips) {
                assert!((x.src_in - y.src_in).abs() <= s.rate.frame_dur(), "{ctx}\n{:?} {:?}", x.src_in, y.src_in);
            }
            if i == 0 {
                for (a, o) in b.audio.iter().zip(s.audio.iter()) {
                    assert_eq!(facts(&q, b, a), facts(&p, s, o), "{ctx}");
                }
            }
            let marks = |s: &Sequence| s.markers.iter().map(|m| (m.t, m.name.clone(), m.color)).collect::<Vec<_>>();
            assert_eq!(marks(b), marks(s), "{ctx}");
            assert!(r.unresolved.is_empty() && r.media_created.is_empty(), "{ctx}");
            let odd: Vec<&Warning> = r.warnings.iter().collect();
            assert!(odd.is_empty(), "{odd:?}\n{ctx}");
        }
    }
}
fn project_with(rate: FrameRate, media: &[(&str, &str, Option<i64>)]) -> Project {
    let mut p = Project { default_rate: rate, ..Default::default() };
    for (path, reel, tc) in media {
        let v = VideoStream { rate, duration: rate.from_frame(10_000), frames: 10_000, width: 1920, height: 1080, ..Default::default() };
        let info = MediaInfo {
            duration: rate.from_frame(10_000),
            video: vec![v],
            audio: vec![AudioStream { channels: 2, sample_rate: 48000, duration: rate.from_frame(10_000), ..Default::default() }],
            start_tc: *tc,
            tc_rate: tc.map(|_| rate),
            reel: reel.to_string(),
            ..Default::default()
        };
        p.add_media(MediaItem { name: file_name(path).into(), path: path.to_string(), info, offline: true, ..Default::default() });
    }
    p
}
fn read(p: &mut Project, text: &str, o: &ImportOptions) -> (SequenceRef, ImportReport) {
    let r = import(p, text.as_bytes(), "edl", o).unwrap_or_else(|e| panic!("{e:#}"));
    check(p);
    (p.seq(r.sequences[0]).unwrap().clone(), r)
}
#[test]
fn as_premiere_writes_it() {
    let text = "TITLE: Sequence 01\r\nFCM: NON-DROP FRAME\r\n\r\n\
        001  AX       V     C        00:00:10:00 00:00:14:00 00:00:00:00 00:00:04:00 \r\n* FROM CLIP NAME: A001.mov\r\n\r\n\
        002  AX       AA    C        00:00:10:00 00:00:14:00 00:00:00:00 00:00:04:00 \r\n* FROM CLIP NAME: A001.mov\r\n\r\n\
        003  AX       V     C        00:00:14:00 00:00:14:00 00:00:04:00 00:00:04:00 \r\n\
        003  AX       V     D    024 00:00:01:00 00:00:03:00 00:00:04:00 00:00:06:00 \r\nEFFECTS NAME IS CROSS DISSOLVE\r\n* FROM CLIP NAME: A001.mov\r\n* TO CLIP NAME: B002.mov\r\n\r\n\
        004  AX       V     C        00:00:00:00 00:00:04:00 00:00:06:00 00:00:08:00 \r\nM2   AX       048.0                00:00:00:00 \r\n* FROM CLIP NAME: B002.mov\r\n\r\n\
        005  BL       V     C        00:00:00:00 00:00:02:00 00:00:08:00 00:00:10:00 \r\n\r\n\
        006  AX       V     C        00:00:05:00 00:00:06:00 00:00:10:00 00:00:11:00 \r\n* FROM CLIP NAME: missing.mov\r\n* COMMENT: hello\r\n* COMMENT: again\r\n* VFX: none\r\n\r\n";
    let mut p = project_with(FrameRate::new(24, 1), &[("/m/A001.mov", "", None), ("/m/B002.mov", "", None)]);
    let (s, r) = read(&mut p, text, &ImportOptions::default());
    let f = |t: Time| s.rate.to_frame_round(t);
    let v: Vec<_> =
        s.video[0].clips.iter().map(|c| (f(c.start), f(c.dur), f(c.src_in), c.speed, p.media[&c.media].name.as_str())).collect();
    assert_eq!(
        v,
        [(0, 96, 240, 1.0, "A001.mov"), (96, 48, 24, 1.0, "B002.mov"), (144, 48, 0, 2.0, "B002.mov"), (240, 24, 0, 1.0, "missing.mov")]
    );
    let head = s.video[0].clips[1].head.as_ref().unwrap();
    assert_eq!((f(head.dur), head.align), (24, 0.0));
    assert_eq!((s.audio.len(), s.audio[0].clips.len(), s.audio[1].clips.len()), (2, 1, 1));
    assert!(s.audio[0].clips[0].link != 0 && s.audio[0].clips[0].link == s.audio[1].clips[0].link);
    assert_eq!((r.unresolved.len(), r.unresolved[0].name.as_str()), (1, "missing.mov"));
    assert_eq!(s.video[0].clips[3].note, "hello\nagain\nVFX: none", "what is no word of a list is somebody's");
    let lost = p.media_item(r.unresolved[0].media).unwrap();
    assert_eq!(
        (lost.info.start_tc, f(lost.info.duration), lost.offline),
        (Some(120), 24, true),
        "the range used is kept with its timecode"
    );
    assert!(
        r.warnings.iter().any(|w| w.what.contains("no frame rate")) && !r.warnings.iter().any(|w| w.what.contains("comments")),
        "{:?}",
        r.warnings
    );
}
#[test]
fn as_avid_and_resolve_write_it() {
    let text = "TITLE:   SHOW_R1 \nFCM: DROP FRAME\n\n\
        001  A001C003 V     C        01:02:00:02 01:02:02:02 00:59:59:28 01:00:01:28 \n>>> SOURCE A001C003 A001C003_230101_R1AB\n* FROM CLIP NAME:  Wide shot\n* LOC: 01:00:00:10 RED     DGU01_0010\n\
        002  A001C004 A3    C        01:10:00:00 01:10:01:00 01:00:01:28 01:00:02:28 \nAUD   4\n\
        003  A001C005 V     W012 010 10:00:00:00 10:00:02:02 01:00:01:28 01:00:04:00 \nM2   A001C005 -029.9               10:00:00:00\n* ASC_SOP (1 1 1)(0 0 0)(1 1 1)\n* ASC_SAT 0.9\n\
        004  BL       V     C        00:00:00:00 00:00:00:00 01:00:04:00 01:00:04:00\n004  A001C003 V     D    030 01:02:10:00 01:02:12:00 01:00:04:00 01:00:06:00\n\
        005  A001C003 V     C        01:02:12:00 01:02:12:00 01:00:06:00 01:00:06:00\n005  BL       V     D    015 00:00:00:00 00:00:01:00 01:00:06:00 01:00:07:00\n\
        006  A001C004 V     C        01:10:05:00 01:10:05:01 01:00:08:00 01:00:09:00\n* FREEZE FRAME\n\
        SPLIT:    AUDIO DELAY=  00:00:00:05\n";
    let rate = FrameRate::new(30000, 1001);
    let tc = |s: &str| rate.parse_timecode(s).unwrap().0;
    let mut p = project_with(
        rate,
        &[
            ("/v/A001C003_230101_R1AB.mxf", "A001C003_230101_R1AB", Some(tc("01;00;00;00"))),
            ("/v/x.mxf", "A001C004", Some(tc("01;09;00;00"))),
            ("/v/y.mxf", "A001C005", Some(tc("10;00;00;00"))),
        ],
    );
    let (s, r) = read(&mut p, text, &ImportOptions::default());
    let f = |t: Time| s.rate.to_frame_round(t);
    assert_eq!((s.name.as_str(), s.drop_frame, s.rate), ("SHOW_R1", true, rate));
    assert_eq!(f(s.start_tc), tc("00;00;00;00"), "the first event is before one o'clock");
    let base = tc("01;00;00;00");
    let v: Vec<_> = s.video[0]
        .clips
        .iter()
        .map(|c| (f(c.start) - base, f(c.dur), f(c.src_in), c.speed, c.reverse, c.freeze, p.media[&c.media].path.as_str()))
        .collect();
    assert_eq!(v[0], (-2, 60, tc("01;02;00;02") - base, 1.0, false, false, "/v/A001C003_230101_R1AB.mxf"));
    assert_eq!((v[1].3, v[1].4, v[1].6), (1.0, true, "/v/y.mxf"), "reverse at normal speed");
    let wipe = s.video[0].clips[1].head.as_ref().unwrap();
    assert_eq!(f(wipe.dur), 10);
    // dissolve from black right after a clip: a fade of the new clip alone
    let c = &s.video[0].clips[2];
    assert_eq!((c.head.is_none(), f(c.fade_in)), (true, 30));
    // dissolve to black: the clip plays on under it
    assert_eq!((f(c.dur), f(c.tail.as_ref().unwrap().dur)), (60 + 15, 15));
    assert_eq!((v[3].5, v[3].6), (true, "/v/x.mxf"));
    assert_eq!(s.audio.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), [0, 0, 1, 1]);
    assert_eq!((s.markers[0].name.as_str(), s.markers[0].color, f(s.markers[0].t) - base), ("DGU01_0010", LabelColor::Orange, 10));
    let sat = s.video[0].clips[1].grade.as_ref().map(|g| pn_interchange::cdl::of(g).sat);
    assert!(sat.is_some_and(|s| (s - 0.9).abs() < 1e-5), "its ASC CDL: {sat:?}");
    assert!(r.warnings.iter().any(|w| w.what.contains("lines that are not understood")), "{:?}", r.warnings);
    assert!(r.unresolved.is_empty(), "{:?}", r.unresolved);
}
#[test]
fn reels_are_short_and_distinct() {
    let rate = FrameRate::new(25, 1);
    let mut p = project_with(
        rate,
        &[
            ("/a.mov", "A001_C001_0101AB", None),
            ("/b.mov", "A001_C001_0202CD", None),
            ("/c.mov", "", None),
            ("/d.mov", "BL", None),
            ("/e.mov", "带子 1", None),
        ],
    );
    let clips: Vec<ClipRef> = p
        .media
        .keys()
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            Clip {
                id: p.new_id(),
                media: m,
                name: format!("c{i}"),
                start: rate.from_frame(i as i64 * 25),
                dur: Time::SECOND,
                ..Default::default()
            }
            .into()
        })
        .collect();
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    let id = p.add_sequence(Sequence { rate, video: vec![t.into()], ..Default::default() });
    let text = String::from_utf8(export(&p, id, Format::Edl, &ExportOptions::default()).unwrap().0.remove(0).1).unwrap();
    let reels: Vec<&str> = text.lines().filter(|l| l.starts_with("00")).map(|l| l.split_whitespace().nth(1).unwrap()).collect();
    assert_eq!(reels, ["A001_C00", "A001_C01", "AX", "BL01", "1"], "{text}");
    assert!(text.contains("* REEL NAME: A001_C001_0202CD") && text.lines().all(|l| !l.contains("REEL NAME: A001_C00\r")));
    let mut q = without_timelines(&p);
    let (s, _) = read(&mut q, &text, &ImportOptions::default());
    assert_eq!(s.video[0].clips.iter().map(|c| c.media).collect::<Vec<_>>(), p.media.keys().copied().collect::<Vec<_>>());
    // without the media, the reels come back from the comments
    let mut q = Project::default();
    read(&mut q, &text, &ImportOptions::default());
    assert!(q.media.values().any(|m| m.info.reel == "A001_C001_0202CD"));
}
#[test]
fn timecode_is_exact_in_every_rate() {
    for rate in RATES {
        for drop in [false, true] {
            if drop && !(rate.is_ntsc() && rate.nominal() % 30 == 0) {
                continue;
            }
            let mut p = project_with(rate, &[("/a.mov", "R1", Some(rate.nominal() * 3600))]);
            let m = *p.media.keys().next().unwrap();
            // ten minutes of one-frame-longer clips across every drop frame boundary
            let clips: Vec<ClipRef> = (0..40i64)
                .map(|i| {
                    let a = i * (i + 1) / 2 + i * 400;
                    Clip {
                        id: p.new_id(),
                        media: m,
                        name: "x".into(),
                        start: rate.from_frame(a),
                        dur: rate.from_frame(a + 400 + i) - rate.from_frame(a),
                        src_in: rate.from_frame(i * 37),
                        ..Default::default()
                    }
                    .into()
                })
                .collect();
            let t = Track { id: p.new_id(), clips, ..Default::default() };
            let id = p.add_sequence(Sequence {
                rate,
                drop_frame: drop,
                start_tc: rate.from_frame(rate.nominal() * 3600 - 100),
                video: vec![t.into()],
                ..Default::default()
            });
            let (files, _) = export(&p, id, Format::Edl, &ExportOptions::default()).unwrap();
            let text = String::from_utf8(files[0].1.clone()).unwrap();
            assert_eq!(text.contains(';'), drop, "{rate}");
            let mut q = without_timelines(&p);
            let (s, r) = read(&mut q, &text, &ImportOptions::default());
            let a = p.seq(id).unwrap();
            assert_eq!((s.rate, s.start_tc, s.drop_frame), (a.rate, a.start_tc, drop));
            assert!(
                s.video[0].clips.iter().zip(&a.video[0].clips).all(|(x, y)| (x.start, x.dur, x.src_in) == (y.start, y.dur, y.src_in)),
                "{rate} {drop}"
            );
            assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        }
    }
}
#[test]
fn midnight_and_overlaps() {
    let mut p = project_with(FrameRate::new(25, 1), &[("/a.mov", "R1", Some(0))]);
    let text = "TITLE: x\nFCM: NON-DROP FRAME\n001 R1 V C 00:00:00:00 00:00:02:00 23:59:59:00 00:00:01:00\n002 R1 V C 00:00:05:00 00:00:06:00 00:00:01:00 00:00:02:00\n003 R1 V C 00:00:08:00 00:00:09:00 00:00:01:12 00:00:02:12\n004 R1 V C 00:00:08:00 00:00:09:00 00:00:01:99 00:00:02:12\n";
    let (s, r) = read(&mut p, text, &ImportOptions { rate: Some(FrameRate::new(25, 1)), ..Default::default() });
    let f = |t: Time| s.rate.to_frame_round(t);
    let v: Vec<_> = s.video[0].clips.iter().map(|c| (f(c.start), f(c.dur), f(c.src_in))).collect();
    let zero = 59 * 60 * 25 + 59 * 25;
    assert_eq!(v, [(zero, 50, 0), (zero + 50, 12, 125), (zero + 62, 25, 200)]);
    assert!(
        r.warnings.iter().any(|w| w.what.contains("overlapping")) && r.warnings.iter().any(|w| w.what.contains("do not exist")),
        "{:?}",
        r.warnings
    );
}
#[test]
fn marker_lists() {
    for seed in seeds(60) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, Can { markers: true, labels: true, settings: true, ..Can::default() });
        let mut q = p.clone();
        q.seq_mut(id).unwrap().markers.clear();
        let (files, _) = export(&p, id, Format::MarkerEdl, &ExportOptions::default()).unwrap();
        let r = import(&mut q, &files[0].1, "marker_edl", &ImportOptions { target: Some(id), ..Default::default() }).unwrap();
        check(&q);
        let (a, b) = (&p.seq(id).unwrap().markers, &q.seq(id).unwrap().markers);
        let blue = |c: LabelColor| if c == LabelColor::None { LabelColor::Blue } else { c };
        assert_eq!(
            a.iter().map(|m| (m.t, m.dur, m.name.clone(), m.note.clone(), blue(m.color))).collect::<Vec<_>>(),
            b.iter().map(|m| (m.t, m.dur, m.name.clone(), m.note.clone(), m.color)).collect::<Vec<_>>()
        );
        assert_eq!((r.markers, r.sequences), (a.len(), vec![id]));
    }
    let text = "TITLE: Timeline 1\nFCM: NON-DROP FRAME\n\n001  001      V     C        01:00:02:11 01:00:02:12 01:00:02:11 01:00:02:12  \nfix this |C:ResolveColorCream |M:Marker 1 |D:25\n\n002  001      V     C        00:00:00:00 00:00:00:01 00:00:00:00 00:00:00:01  \n |C:ResolveColorBlue |M: |D:1\n";
    let mut p = Project { default_rate: FrameRate::new(24, 1), ..Default::default() };
    let r = import(&mut p, text.as_bytes(), "edl", &ImportOptions { offset: Time::SECOND, ..Default::default() }).unwrap();
    let s = p.seq(r.sequences[0]).unwrap();
    assert_eq!(s.markers.len(), 2);
    assert_eq!(
        (s.markers[1].name.as_str(), s.markers[1].note.as_str(), s.markers[1].color, s.markers[1].dur),
        ("Marker 1", "fix this", LabelColor::Tan, s.rate.from_frame(25))
    );
    assert_eq!((s.markers[0].t, s.markers[0].dur), (Time::SECOND, Time::ZERO));
}
/// B-38: V2 lies above V1, it does not cut it.
#[test]
fn a_track_per_number() {
    let line = |n: &str, ch: &str, rec: &str, name: &str| format!("{n}  AX       {ch:5} C        00:00:00:00 00:00:{:02}:00 {rec}\n* FROM CLIP NAME: {name}\n", if n == "001" { 10 } else { 2 });
    let edl = format!(
        "TITLE: x\nFCM: NON-DROP FRAME\n\n{}{}{}{}",
        line("001", "V", "01:00:00:00 01:00:10:00", "LONG.MOV"),
        line("002", "V2", "01:00:03:00 01:00:05:00", "OVER.MOV"),
        line("003", "V4", "01:00:04:00 01:00:06:00", "TOP.MOV"),
        line("004", "A2/V", "01:00:10:00 01:00:12:00", "BOTH.MOV"),
    );
    let mut p = Project { default_rate: FrameRate::new(25, 1), ..Default::default() };
    let r = import(&mut p, edl.as_bytes(), "edl", &ImportOptions::default()).unwrap();
    check(&p);
    let q = p.seq(r.sequences[0]).unwrap();
    let on = |t: &Track| t.clips.iter().map(|c| (c.name.clone(), c.start.secs(), c.dur.secs())).collect::<Vec<_>>();
    let v: Vec<_> = q.video.iter().map(|t| on(t)).collect();
    let c = |n: &str, a: f64, d: f64| (n.to_string(), a, d);
    assert_eq!(v, [vec![c("LONG.MOV", 0.0, 10.0), c("BOTH.MOV", 10.0, 2.0)], vec![c("OVER.MOV", 3.0, 2.0)], vec![], vec![c("TOP.MOV", 4.0, 2.0)]]);
    assert_eq!(q.audio.iter().map(|t| on(t)).collect::<Vec<_>>(), [vec![], vec![c("BOTH.MOV", 10.0, 2.0)]]);
    assert!(!r.warnings.iter().any(|w| w.what.contains("overlapping")), "{:?}", r.warnings);
}
/// Colour decisions stand beside their events and come back: slope, offset, power and saturation to six digits.
#[test]
fn color_decisions() {
    use pn_interchange::cdl;
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let m = media(&mut p, &mut Rng(3), r, 0);
    let c = cdl::Cdl { slope: [1.1, 0.95, 1.0], offset: [-0.02, 0.0, 0.013], power: [1.0, 1.1, 0.9], sat: 0.8 };
    let mut clips = vec![];
    for i in 0..3i64 {
        let mut x = Clip { id: p.new_id(), media: m, name: format!("c{i}"), start: r.from_frame(50 * i), dur: r.from_frame(50), src_in: r.from_frame(100 * i), ..Default::default() };
        if i != 1 {
            let mut g = cdl::grade(&c).unwrap();
            g.nodes[0].id = p.new_id();
            g.output = g.nodes[0].id;
            if i == 2 {
                g.nodes[0].params.set_f(schemas::node(), "exposure", 1.0).unwrap();
            }
            x.grade = Some(std::sync::Arc::new(g));
        }
        clips.push(std::sync::Arc::new(x));
    }
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    let id = p.add_sequence(Sequence { name: "cut".into(), rate: r, video: vec![std::sync::Arc::new(t)], ..Default::default() });
    let (files, notes) = export(&p, id, Format::Edl, &ExportOptions::default()).unwrap();
    let text = String::from_utf8(files[0].1.clone()).unwrap();
    assert_eq!(text.matches("* ASC_SOP: (1.100000 0.950000 1.000000)(-0.020000 0.000000 0.013000)(1.000000 1.100000 0.900000)").count(), 2, "{text}");
    assert_eq!(text.matches("* ASC_SAT: 0.800000").count(), 2);
    assert_eq!(notes.iter().filter(|n| n.what.contains("only what a CDL")).count(), 1, "the third grade is more than that: {notes:?}");
    let mut q = Project { sequences: Default::default(), active_sequence: 0, ..p.clone() };
    let rep = import(&mut q, &files[0].1, "edl", &ImportOptions::default()).unwrap();
    assert_eq!(pn_model::validate::validate(&q), Vec::<String>::new());
    let got: Vec<Option<cdl::Cdl>> = q.sequences[&rep.sequences[0]].video[0].clips.iter().map(|c| c.grade.as_ref().map(|g| cdl::of(g))).collect();
    assert!(got[1].is_none());
    for d in [got[0].unwrap(), got[2].unwrap()] {
        for (x, y) in [(c.slope, d.slope), (c.offset, d.offset), (c.power, d.power), ([c.sat; 3], [d.sat; 3])] {
            assert!(x.iter().zip(y).all(|(a, b)| (a - b).abs() < 2e-6), "{x:?} {y:?}");
        }
    }
    // what cannot be read is said
    let bad = text.replace("(1.100000 0.950000 1.000000)", "(1.1 x)");
    let rep = import(&mut q, bad.as_bytes(), "edl", &ImportOptions::default()).unwrap();
    assert!(rep.warnings.iter().any(|w| w.what.contains("cannot be read")), "{:?}", rep.warnings);
}
