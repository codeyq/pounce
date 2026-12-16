mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use serde_json::{Value, json};

#[test]
fn everything_survives() {
    for seed in seeds(300) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, Can::ALL);
        let (q, back, _, report) = round_trip(&p, id, Format::Otio);
        assert_same(&canonical(&p, id), &canonical(&q, back), &format!("seed {seed}"));
        assert!(report.warnings.is_empty(), "seed {seed}: {:?}", report.warnings);
    }
}
#[test]
fn every_private_feature_is_reported() {
    let mut rng = Rng(7);
    let (p, id) = project(&mut rng, Can { grades: true, transform: true, keys: true, effects: true, titles: true, ..Can::default() });
    let (_, warnings) = export(&p, id, Format::Otio, &ExportOptions::default()).unwrap();
    let uses = |f: fn(&Clip) -> bool| p.seq(id).unwrap().tracks().flat_map(|t| &t.clips).any(|c| f(c));
    for (used, what) in [
        (uses(|c| c.grade.is_some()), "grades"),
        (uses(|c| !c.fx.is_empty()), "video effects"),
        (uses(|c| c.kind == ClipKind::Title), "titles"),
        (uses(|c| !c.video.is_default("zoom")), "zoom"),
    ] {
        assert_eq!(used, warnings.iter().any(|w| w.what == what && w.outcome == Outcome::Private), "{what}: {warnings:?}");
    }
}

fn rt(value: f64, rate: f64) -> Value {
    json!({"OTIO_SCHEMA": "RationalTime.1", "rate": rate, "value": value})
}
fn tr(start: f64, dur: f64, rate: f64) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "start_time": rt(start, rate), "duration": rt(dur, rate)})
}
fn track(kind: &str, children: Vec<Value>) -> Value {
    json!({"OTIO_SCHEMA": "Track.1", "kind": kind, "name": kind, "children": children, "metadata": {}, "effects": [], "markers": [], "source_range": null})
}
fn timeline(rate: f64, tracks: Vec<Value>) -> Value {
    json!({"OTIO_SCHEMA": "Timeline.1", "name": "Cut 3", "metadata": {}, "global_start_time": rt(86400.0, rate), "tracks": {"OTIO_SCHEMA": "Stack.1", "name": "tracks", "children": tracks, "markers": [], "effects": [], "metadata": {}, "source_range": null}})
}
fn clip(name: &str, range: Value, available: Value, effects: Vec<Value>) -> Value {
    json!({"OTIO_SCHEMA": "Clip.2", "name": name, "source_range": range, "effects": effects, "markers": [], "enabled": true, "metadata": {},
        "media_references": {"DEFAULT_MEDIA": {"OTIO_SCHEMA": "ExternalReference.1", "target_url": format!("file:///Volumes/A/{name}.mov"), "available_range": available, "metadata": {}, "name": ""}},
        "active_media_reference_key": "DEFAULT_MEDIA"})
}
fn read(v: &Value) -> (Project, Id, ImportReport) {
    let mut p = Project::default();
    let r = import(&mut p, v.to_string().as_bytes(), "otio", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    check(&p);
    let id = r.sequences[0];
    (p, id, r)
}
const NTSC: f64 = 24000.0 / 1001.0;

#[test]
fn standard_document() {
    let warp = json!({"OTIO_SCHEMA": "LinearTimeWarp.1", "time_scalar": 2.0, "name": "", "effect_name": "LinearTimeWarp", "metadata": {}});
    let back = json!({"OTIO_SCHEMA": "LinearTimeWarp.1", "time_scalar": -1.0});
    let freeze = json!({"OTIO_SCHEMA": "FreezeFrame.1", "time_scalar": 0.0});
    let dissolve = json!({"OTIO_SCHEMA": "Transition.1", "name": "Cross Dissolve", "transition_type": "SMPTE_Dissolve", "in_offset": rt(12.0, NTSC), "out_offset": rt(6.0, NTSC)});
    let available = tr(86400.0, 2400.0, NTSC);
    let gap = json!({"OTIO_SCHEMA": "Gap.1", "source_range": tr(0.0, 24.0, NTSC)});
    let mut second = clip("b", tr(86500.0, 48.0, NTSC), available.clone(), vec![warp]);
    second["markers"] =
        json!([{"OTIO_SCHEMA": "Marker.2", "name": "here", "color": "RED", "comment": "why", "marked_range": tr(86510.0, 2.0, NTSC)}]);
    let legacy = json!({"OTIO_SCHEMA": "Clip.1", "name": "old", "source_range": tr(86600.0, 24.0, NTSC), "effects": [back],
        "media_reference": {"OTIO_SCHEMA": "ExternalReference.1", "target_url": "/Volumes/A/a.mov", "available_range": available}});
    let mut v = timeline(
        NTSC,
        vec![
            track(
                "Video",
                vec![
                    clip("a", tr(86424.0, 48.0, NTSC), available.clone(), vec![]),
                    dissolve,
                    second,
                    gap,
                    clip("a", tr(86400.0, 24.0, NTSC), available.clone(), vec![freeze]),
                    legacy,
                ],
            ),
            track(
                "Audio",
                vec![clip("a", tr(172_972_800.0 + 48_048.0, 96_096.0, 48000.0), tr(172_972_800.0, 4_804_800.0, 48000.0), vec![])],
            ),
        ],
    );
    v["tracks"]["markers"] =
        json!([{"OTIO_SCHEMA": "Marker.2", "name": "tl", "color": "CYAN", "marked_range": tr(86400.0 + 10.0, 0.0, NTSC)}]);
    let (p, id, r) = read(&v);
    let s = p.seq(id).unwrap();
    let rate = FrameRate::new(24000, 1001);
    assert_eq!((s.rate, s.name.as_str(), s.start_tc), (rate, "Cut 3", rate.from_frame(86400)));
    let c = &s.video[0].clips;
    let frames: Vec<(i64, i64, i64)> = c.iter().map(|c| (rate.to_frame(c.start), rate.to_frame(c.dur), rate.to_frame(c.src_in))).collect();
    assert_eq!(frames, [(0, 48, 24), (48, 48, 100), (120, 24, 0), (144, 24, 200)]);
    let head = c[1].head.as_ref().unwrap();
    assert_eq!(
        (head.kind.as_str(), rate.to_frame_round(head.dur), rate.to_frame_round(head.dur.mul_f64(head.align as f64))),
        ("cross_dissolve", 18, 12)
    );
    assert_eq!((c[1].speed, c[2].freeze, c[3].reverse, c[3].speed), (2.0, true, true, 1.0));
    let m = &c[1].markers[0];
    assert_eq!((m.name.as_str(), m.note.as_str(), rate.to_frame(m.t), m.color), ("here", "why", 10, LabelColor::Orange));
    assert_eq!((s.markers[0].t, s.markers[0].color), (rate.from_frame(10), LabelColor::Teal), "timeline markers in timecode");
    // the picture and the sound name one file with one start timecode, so they are one item
    let a = &s.audio[0].clips[0];
    assert_eq!((a.src_in, a.dur, a.media), (rate.from_frame(24), rate.from_frame(48), c[0].media));
    let m = p.media_item(c[0].media).unwrap();
    assert_eq!(
        (m.path.as_str(), m.offline, m.info.start_tc, m.info.duration),
        ("/Volumes/A/a.mov", true, Some(86400), rate.from_frame(2400))
    );
    assert_eq!((m.info.video.len(), m.info.audio.len()), (1, 1));
    assert_eq!(r.unresolved.len(), 2, "a and b: {:?}", r.unresolved);
    assert!(r.warnings.iter().any(|w| w.what.contains("marker colors")), "{:?}", r.warnings);
}
#[test]
fn nests_and_odd_references() {
    let inner = json!({"OTIO_SCHEMA": "Stack.1", "name": "nest", "source_range": tr(5.0, 20.0, 25.0), "children": [track("Video", vec![clip("x", tr(0.0, 50.0, 25.0), Value::Null, vec![])]), track("Audio", vec![])], "markers": [{"OTIO_SCHEMA": "Marker.2", "name": "in nest", "color": "PINK", "marked_range": tr(7.0, 0.0, 25.0)}]});
    let seq = json!({"OTIO_SCHEMA": "Clip.2", "name": "plate", "source_range": tr(1001.0, 10.0, 25.0), "active_media_reference_key": "hi",
        "media_references": {"lo": {"OTIO_SCHEMA": "MissingReference.1"}, "hi": {"OTIO_SCHEMA": "ImageSequenceReference.1", "target_url_base": "file:///plates/sh010", "name_prefix": "sh010.", "name_suffix": ".exr", "start_frame": 1001, "frame_zero_padding": 4, "rate": 25.0, "available_range": tr(1001.0, 100.0, 25.0)}}});
    let missing = json!({"OTIO_SCHEMA": "Clip.2", "name": "lost", "source_range": tr(0.0, 10.0, 25.0), "media_references": {"DEFAULT_MEDIA": {"OTIO_SCHEMA": "MissingReference.1", "name": "lost.mov"}}});
    let bars = json!({"OTIO_SCHEMA": "Clip.2", "name": "Bars", "source_range": tr(0.0, 10.0, 25.0), "media_references": {"DEFAULT_MEDIA": {"OTIO_SCHEMA": "GeneratorReference.1", "generator_kind": "SMPTEBars", "parameters": {}}}});
    let no_range = json!({"OTIO_SCHEMA": "Clip.2", "name": "nothing"});
    let strange = json!({"OTIO_SCHEMA": "Wormhole.7", "name": "?", "source_range": tr(0.0, 5.0, 25.0)});
    let (p, id, r) = read(&timeline(
        25.0,
        vec![track("Video", vec![inner, seq, missing, bars, no_range, strange, clip("end", tr(0.0, 5.0, 25.0), Value::Null, vec![])])],
    ));
    let s = p.seq(id).unwrap();
    let c = &s.video[0].clips;
    let rate = s.rate;
    assert_eq!(c.len(), 5);
    assert_eq!(
        (c[0].kind, rate.to_frame(c[0].src_in), rate.to_frame(c[0].dur), rate.to_frame(c[0].markers[0].t)),
        (ClipKind::Compound, 5, 20, 2)
    );
    let n = p.seq(c[0].sequence).unwrap();
    assert_eq!((n.name.as_str(), n.video[0].clips.len(), n.audio.len()), ("nest", 1, 1));
    let plate = p.media_item(c[1].media).unwrap();
    assert_eq!((plate.path.as_str(), plate.name.as_str(), c[1].src_in), ("/plates/sh010/sh010.%04d.exr", "sh010.%04d.exr", Time::ZERO));
    assert_eq!(p.media_item(c[2].media).unwrap().name, "lost.mov");
    assert_eq!((c[3].kind, c[3].gen_params.text("text")), (ClipKind::Title, "Bars"));
    assert_eq!(rate.to_frame(c[4].start), 55, "unknown objects keep their place");
    for what in ["image sequences", "generator 'SMPTEBars'", "without a usable range", "Wormhole"] {
        assert!(r.warnings.iter().any(|w| w.what.contains(what)), "{what}: {:?}", r.warnings);
    }
}
#[test]
fn resolve_inspector() {
    let param = |id: &str, v: Value, keys: Value| json!({"Parameter ID": id, "Parameter Value": v, "Default Parameter Value": 0.0, "Key Frames": keys, "Variant Type": "Double", "maxValue": 100.0, "minValue": 0.0});
    let effect = |name: &str, params: Vec<Value>| json!({"OTIO_SCHEMA": "Effect.1", "name": "", "effect_name": "Resolve Effect", "metadata": {"Resolve_OTIO": {"Effect Name": name, "Enabled": true, "Name": name, "Parameters": params, "Type": 2}}});
    let eased = json!({"0": {"Value": 1.0, "Variant Type": "Double", "OutBez": {"OutBez": [20.0, 0.0], "Variant Type": "POINTF"}}, "60": {"Value": 2.0, "Variant Type": "Double", "InBez": {"InBez": [-20.0, 0.0], "Variant Type": "POINTF"}}});
    let mut v = clip(
        "a",
        tr(0.0, 100.0, 24.0),
        tr(0.0, 1000.0, 24.0),
        vec![
            effect(
                "Transform",
                vec![
                    param("transformationZoomX", json!(1.0), eased.clone()),
                    param("transformationZoomY", json!(1.0), eased),
                    param("transformationPan", json!(0.1), json!({})),
                    param("transformationTilt", json!(0.25), json!({})),
                    param("transformationRotationAngle", json!(30.0), json!({})),
                ],
            ),
            effect("Cropping", vec![param("cropLeft", json!(0.5), json!({}))]),
            effect("Composite", vec![param("opacity", json!(40.0), json!({}))]),
            effect("Video Faders", vec![param("videoFaderIn", json!(12.0), json!({}))]),
            effect("Lens Correction", vec![param("lensDistortion", json!(0.5), json!({}))]),
            effect("Dynamic Zoom", vec![]),
        ],
    );
    v["metadata"] = json!({"Resolve_OTIO": {"Link Group ID": 3}});
    let mut a = clip(
        "a",
        tr(0.0, 100.0, 24.0),
        tr(0.0, 1000.0, 24.0),
        vec![effect(
            "Fairlight Clip Volume and Fades",
            vec![param("volume", json!(-6.0), json!({})), param("faderOut", json!(6.0), json!({}))],
        )],
    );
    a["metadata"] = json!({"Resolve_OTIO": {"Link Group ID": 3}});
    let mut p = Project { default_rate: FrameRate::new(24, 1), default_w: 1920, default_h: 1080, ..Default::default() };
    let r = import(
        &mut p,
        timeline(24.0, vec![track("Video", vec![v]), track("Audio", vec![a])]).to_string().as_bytes(),
        "otio",
        &ImportOptions::default(),
    )
    .unwrap();
    check(&p);
    let s = p.seq(r.sequences[0]).unwrap();
    let (c, a) = (&s.video[0].clips[0], &s.audio[0].clips[0]);
    let sv = schemas::clip_video();
    assert_eq!(c.video.value(sv, "position", Time::ZERO)[..2], [192.0, -270.0]);
    assert_eq!((c.video.float(sv, "rotation", Time::ZERO), c.video.float(sv, "opacity", Time::ZERO)), (-30.0, 40.0));
    assert_eq!(c.video.value(sv, "crop", Time::ZERO), [960.0, 0.0, 0.0, 0.0]);
    let keys = c.video.keys("zoom").unwrap();
    assert_eq!(
        (keys.len(), keys[1].t, keys[1].v[..2].to_vec(), keys[0].interp),
        (2, s.rate.from_frame(60), vec![2.0, 2.0], Interp::Bezier)
    );
    assert!(
        (keys[0].ease[0] - 1.0 / 3.0).abs() < 1e-6
            && keys[0].ease[1] == 0.0
            && (keys[0].ease[2] - 2.0 / 3.0).abs() < 1e-6
            && keys[0].ease[3] == 1.0
    );
    assert_eq!((s.rate.to_frame(c.fade_in), s.rate.to_frame(a.fade_out)), (12, 6));
    assert_eq!(a.audio.float(schemas::clip_audio(), "volume", Time::ZERO), -6.0);
    assert!(c.link != 0 && c.link == a.link);
    assert!(r.warnings.iter().any(|w| w.what.contains("lensDistortion")), "{:?}", r.warnings);
}
#[test]
fn edits_made_elsewhere_win() {
    let mut p = Project { default_rate: FrameRate::new(25, 1), ..Default::default() };
    let mut rng = Rng(1);
    let m = media(&mut p, &mut rng, FrameRate::new(25, 1), 0);
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let base = Clip { id: p.new_id(), media: m, name: "c".into(), dur: f(100), src_in: f(50), speed: 2.0, ..Default::default() };
    let mut keyed = base.clone();
    keyed.video.set_keys(schemas::clip_video(), "opacity", vec![Keyframe::new(f(20), 0.0), Keyframe::new(f(40), 100.0)]).unwrap();
    let ramp = Clip {
        id: p.new_id(),
        start: f(100),
        speed: 1.0,
        remap: vec![
            RemapPoint { t: f(0), src: f(0), interp: Interp::Linear, ..Default::default() },
            RemapPoint { t: f(50), src: f(100), interp: Interp::Linear, ..Default::default() },
            RemapPoint { t: f(100), src: f(125), interp: Interp::Linear, ..Default::default() },
        ],
        src_in: f(0),
        ..base.clone()
    };
    let t = Track { id: p.new_id(), clips: vec![keyed.into(), ramp.into()], ..Default::default() };
    let id = p.add_sequence(Sequence { rate, video: vec![t.into()], ..Default::default() });
    let (files, _) = export(&p, id, Format::Otio, &ExportOptions::default()).unwrap();
    let doc: Value = serde_json::from_slice(&files[0].1).unwrap();
    let trim = |i: usize, start: f64, dur: f64| {
        let mut d = doc.clone();
        let r = &mut d["tracks"]["children"][0]["children"][i]["source_range"];
        let s = r["start_time"]["value"].as_f64().unwrap();
        r["start_time"]["value"] = json!(s + start);
        r["duration"]["value"] = json!(dur);
        let (q, sid, _) = read(&d);
        q.seq(sid).unwrap().video[0].clips[i].as_ref().clone()
    };
    // head trimmed by 10 timeline frames = 20 source frames at double speed
    let c = trim(0, 20.0, 90.0);
    assert_eq!((c.src_in, c.dur, c.key_origin, c.speed), (f(70), f(90), f(10), 2.0));
    let opacity = |c: &Clip, tl: Time| c.video.float(schemas::clip_video(), "opacity", c.local_time(tl));
    assert_eq!((opacity(&c, f(10)), opacity(&c, f(30))), (0.0, 100.0), "keyframes stay on their pictures");
    let c = trim(0, 0.0, 60.0);
    assert_eq!((c.src_in, c.dur, c.key_origin), (f(50), f(60), f(0)));
    // a ramp trimmed by 50 source frames starts 25 frames later
    let c = trim(1, 50.0, 75.0);
    assert_eq!((c.remap.len(), c.source_time(c.start)), (3, f(50)));
    // another speed replaces ours
    let mut d = doc.clone();
    d["tracks"]["children"][0]["children"][1]["effects"][0]["time_scalar"] = json!(-0.5);
    let (q, sid, _) = read(&d);
    let c = &q.seq(sid).unwrap().video[0].clips[1];
    assert_eq!((c.remap.len(), c.speed, c.reverse), (0, 0.5, true));
    // damaged metadata is ignored, the standard part still reads
    let mut d = doc.clone();
    d["tracks"]["children"][0]["children"][0]["metadata"]["pounce"]["clip"] = json!({"speed": "fast", "kind": 7});
    let (q, sid, _) = read(&d);
    assert_eq!((q.seq(sid).unwrap().video[0].clips[0].src_in, q.seq(sid).unwrap().video[0].clips[0].speed), (f(50), 2.0));
}
#[test]
fn collections_and_bare_items() {
    let one = timeline(24.0, vec![track("Video", vec![clip("a", tr(0.0, 10.0, 24.0), tr(0.0, 100.0, 24.0), vec![])])]);
    let bin = json!({"OTIO_SCHEMA": "SerializableCollection.1", "name": "bin", "children": [one.clone(), clip("loose", tr(0.0, 10.0, 24.0), tr(0.0, 100.0, 24.0), vec![]), one["tracks"]["children"][0].clone()]});
    let mut p = Project::default();
    let r = import(&mut p, bin.to_string().as_bytes(), "", &ImportOptions { name: String::new(), ..Default::default() }).unwrap();
    check(&p);
    assert_eq!((r.sequences.len(), p.media.len()), (2, 2));
    for bad in
        ["", "{}", "[]", "null", "{\"OTIO_SCHEMA\": 5}", "{\"OTIO_SCHEMA\": \"Timeline.1\"", "\"x\"", "{\"OTIO_SCHEMA\": \"Marker.2\"}"]
    {
        let before = p.clone();
        if import(&mut p, bad.as_bytes(), "otio", &ImportOptions::default()).is_err() {
            assert_eq!(p, before, "{bad}");
        }
    }
}
/// What newer versions of the model added: comments with drawings, fields of takes, good takes, subclips. All of it comes back.
#[test]
fn records_survive() {
    for seed in 1..40 {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, Can { records: true, audio: true, ..Can::default() });
        let (files, _) = export(&p, id, Format::Otio, &ExportOptions::default()).unwrap();
        // into an empty project: the document alone has to say everything
        let mut q = Project::default();
        let rep = import(&mut q, &files[0].1, "otio", &ImportOptions::default()).unwrap();
        check(&q);
        let (a, b) = (&p.sequences[&id], &q.sequences[&rep.sequences[0]]);
        assert_eq!(a.comments, b.comments, "seed {seed}");
        let facts = |p: &Project, s: &Sequence| {
            let mut v: Vec<_> = s.tracks().flat_map(|t| &t.clips).filter_map(|c| p.media_item(c.media)).map(|m| (m.name.clone(), m.good, m.limit, m.fields.clone())).collect();
            v.sort();
            v
        };
        assert_eq!(facts(&p, a), facts(&q, b), "seed {seed}");
    }
}
/// A cue of ADR, what is drawn on a marker and the gapless storyline are in the document, and it is said that only Pounce reads them there; a cut list has
/// none of them and says so.
#[test]
fn cues_drawings_and_the_storyline_survive() {
    let mut p = Project::default();
    let mark = Marker {
        id: 7,
        dur: Time::SECOND,
        name: "1".into(),
        cue: Some(Box::new(Cue { character: "ANNA".into(), ..Default::default() })),
        shapes: vec![Drawing { points: vec![[0.1, 0.2], [0.3, 0.4]], ..Default::default() }],
        ..Default::default()
    };
    let id = p.add_sequence(Sequence { name: "T".into(), gapless: true, markers: vec![mark.clone()], ..Default::default() });
    let (q, back, notes, _) = round_trip(&p, id, Format::Otio);
    let (a, b) = (q.seq(back).unwrap(), &mark);
    assert_eq!((a.gapless, &a.markers[0].cue, &a.markers[0].shapes), (true, &b.cue, &b.shapes));
    let (_, edl) = export(&p, id, Format::Edl, &ExportOptions::default()).unwrap();
    for what in ["cues of ADR", "drawings on markers", "gapless storyline"] {
        assert!(notes.iter().any(|w| w.what == what && w.outcome == Outcome::Private), "{what}: {notes:?}");
        assert!(edl.iter().any(|w| w.what == what && w.outcome == Outcome::Dropped), "{what}: {edl:?}");
    }
}
/// Takes what only Pounce reads out of a document; what is left is what every other reader sees.
fn bare(v: &mut Value) {
    match v {
        Value::Object(o) => {
            if let Some(m) = o.get_mut("metadata").and_then(Value::as_object_mut) {
                m.shift_remove("pounce");
            }
            o.values_mut().for_each(bare)
        }
        Value::Array(a) => a.iter_mut().for_each(bare),
        _ => {}
    }
}
/// What the standard fields of the format say of a timeline (xchg-otio: clips, gaps, transitions, markers, speed).
fn said(p: &Project, id: Id) -> Value {
    let s = p.seq(id).unwrap();
    let mark = |m: &Marker, from: Time| json!([m.t - from, m.dur, m.name, m.note, labels(m.color)]);
    let join = |t: &Option<Transition>| t.as_ref().filter(|t| !t.off).map(|t| json!([t.kind, t.dur, (t.align as f64 * t.dur.0 as f64).round()]));
    let clip = |c: &Clip| {
        json!({"name": c.name, "on": c.enabled, "at": [c.start, c.dur], "src": if c.has_source() { c.src_in } else { Time::ZERO }, "speed": if c.freeze { 0.0 } else { c.speed },
            "reverse": c.reverse && !c.freeze, "media": p.media_item(c.media).map(|m| (m.path.clone(), m.info.duration)), "kind": c.kind,
            "text": c.gen_params.text("text"), "head": join(&c.head), "tail": join(&c.tail), "markers": c.markers.iter().map(|m| mark(m, c.key_origin)).collect::<Vec<_>>(),
            "inside": if c.is_nested() { inner(said(p, c.sequence)) } else { Value::Null }})
    };
    let list = |l: &[TrackRef]| {
        let clips = |t: &Track| {
            t.clips.iter().map(|c| {
                let mut v = clip(c);
                // on a track of sound a nest is its sound
                if t.kind == TrackKind::Audio && c.is_nested() {
                    v["inside"]["video"] = Value::Null;
                }
                v
            }).collect::<Vec<_>>()
        };
        l.iter().map(|t| json!({"name": t.name, "muted": t.muted, "clips": clips(t)})).collect::<Vec<_>>()
    };
    json!({"name": s.name, "rate": s.rate, "start": s.start_tc, "video": list(&s.video), "audio": list(&s.audio), "markers": s.markers.iter().map(|m| mark(m, Time::ZERO)).collect::<Vec<_>>()})
}
/// A stack in a track is the clip and its timeline in one: the markers are those of the clip, the timeline has no place for its own (it is said).
fn inner(mut v: Value) -> Value {
    for k in ["markers", "start", "name", "rate"] {
        v[k] = Value::Null;
    }
    v
}
/// The colours that the format names.
fn labels(c: LabelColor) -> &'static str {
    match c {
        LabelColor::Blue | LabelColor::None => "blue or none",
        _ => "another",
    }
}
/// What others see is the cut: clips, gaps, transitions, markers and speeds come back when nothing of ours is in the document.
#[test]
fn the_standard_fields_alone_are_the_cut() {
    let can = Can { audio: true, gaps: true, dissolves: true, speed: true, any_speed: true, reverse: true, freeze: true, disabled: true, markers: true, clip_markers: true, titles: true, nested: true, tracks: true, ..Can::default() };
    let mut seen = [0usize; 6];
    for seed in seeds(150) {
        let mut rng = Rng(seed ^ 0x0710);
        let (p, id) = project(&mut rng, can);
        let (files, warnings) = export(&p, id, Format::Otio, &ExportOptions::default()).unwrap();
        let mut doc: Value = serde_json::from_slice(&files[0].1).unwrap();
        bare(&mut doc);
        assert!(!doc.to_string().contains("pounce\":"));
        let mut q = Project { default_rate: p.default_rate, default_w: p.default_w, default_h: p.default_h, ..Default::default() };
        let r = import(&mut q, doc.to_string().as_bytes(), "otio", &ImportOptions::default()).unwrap_or_else(|e| panic!("seed {seed}: {e:#}"));
        check(&q);
        assert_same(&said(&p, id), &said(&q, r.sequences[0]), &format!("seed {seed}"));
        let marked = p.seq(id).unwrap().tracks().flat_map(|t| &t.clips).any(|c| c.is_nested() && !p.seq(c.sequence).unwrap().markers.is_empty());
        assert_eq!(marked, warnings.iter().any(|w| w.outcome == Outcome::Private && w.what == "markers of nested timelines"), "seed {seed}: {warnings:?}");
        let s = p.seq(id).unwrap();
        for c in s.tracks().flat_map(|t| &t.clips) {
            let of = [c.speed != 1.0, c.reverse, c.freeze, c.head.is_some(), !c.markers.is_empty(), c.is_nested()];
            seen.iter_mut().zip(of).for_each(|(n, x)| *n += x as usize);
        }
    }
    assert!(seen.iter().all(|n| *n > 20), "{seen:?}");
}
/// Metadata of other applications goes on as it is, from every place of the format, through an edit and a project file.
#[test]
fn what_others_keep_is_handed_on() {
    let odd = |n: i64| json!({"cmx_3600": {"reel": format!("R{n}"), "events": [n, null, 1e300, {"id": 7, "name": null}]}, "Resolve_OTIO": {"Link Group ID": 3, "Clip Color": "Orange"}});
    let mut a = clip("a", tr(0.0, 100.0, 24.0), tr(0.0, 1000.0, 24.0), vec![]);
    a["metadata"] = odd(1);
    a["media_references"]["DEFAULT_MEDIA"]["metadata"] = odd(2);
    a["markers"] = json!([{"OTIO_SCHEMA": "Marker.2", "name": "m", "color": "RED", "marked_range": tr(10.0, 0.0, 24.0), "metadata": odd(3)}]);
    let dissolve = json!({"OTIO_SCHEMA": "Transition.1", "name": "", "transition_type": "SMPTE_Dissolve", "in_offset": rt(5.0, 24.0), "out_offset": rt(5.0, 24.0), "metadata": odd(4)});
    let mut b = clip("b", tr(50.0, 100.0, 24.0), tr(0.0, 1000.0, 24.0), vec![]);
    b["metadata"] = json!({"Resolve_OTIO": {"Link Group ID": 9}, "pounce": 4});
    let nest = json!({"OTIO_SCHEMA": "Stack.1", "name": "nest", "source_range": tr(0.0, 50.0, 24.0), "metadata": odd(5), "children": [track("Video", vec![clip("x", tr(0.0, 50.0, 24.0), Value::Null, vec![])])]});
    let mut v1 = track("Video", vec![a, dissolve, b, nest]);
    v1["metadata"] = odd(6);
    let mut doc = timeline(24.0, vec![v1]);
    doc["metadata"] = odd(7);
    doc["tracks"]["metadata"] = odd(8);
    doc["tracks"]["markers"] = json!([{"OTIO_SCHEMA": "Marker.2", "name": "t", "color": "RED", "marked_range": tr(3.0, 0.0, 24.0), "metadata": odd(9)}]);
    let (mut p, id, r) = read(&doc);
    assert!(!r.warnings.iter().any(|w| w.what.contains("metadata")), "{:?}", r.warnings);
    // a cut gives both halves what the clip had
    let first = p.seq(id).unwrap().video[0].clips[0].id;
    edit::split_clip(&mut p, id, first, FrameRate::new(24, 1).from_frame(40), false).unwrap();
    let mut bytes = serialize::project_bytes(&p, None).unwrap();
    for _ in 0..2 {
        p = serialize::project_from_str(&bytes, None).unwrap();
        assert!(p.foreign.notes.is_empty() && p.foreign.repairs().is_empty(), "{:?}", p.foreign.notes);
        assert_eq!(serialize::project_bytes(&p, None).unwrap(), bytes);
        bytes = serialize::project_bytes(&p, None).unwrap();
    }
    let (files, _) = export(&p, id, Format::Otio, &ExportOptions::default()).unwrap();
    let out: Value = serde_json::from_slice(&files[0].1).unwrap();
    let theirs = |v: &Value| -> Value {
        let mut m = v["metadata"].clone();
        m.as_object_mut().unwrap().shift_remove("pounce");
        // (that of the clips that are linked is ours)
        if let Some(r) = m.get_mut("Resolve_OTIO").and_then(Value::as_object_mut) {
            r.shift_remove("Link Group ID");
        }
        m
    };
    let without_link = |mut v: Value| -> Value {
        v["Resolve_OTIO"].as_object_mut().unwrap().shift_remove("Link Group ID");
        v
    };
    let c = &out["tracks"]["children"][0]["children"];
    for (v, n) in [
        (&c[0], 1),
        (&c[1], 1),
        (&c[0]["media_references"]["DEFAULT_MEDIA"], 2),
        (&c[1]["media_references"]["DEFAULT_MEDIA"], 2),
        (&c[0]["markers"][0], 3),
        (&c[2], 4),
        (&c[4], 5),
        (&out["tracks"]["children"][0], 6),
        (&out, 7),
        (&out["tracks"], 8),
        (&out["tracks"]["markers"][0], 9),
    ] {
        assert_eq!(theirs(v), without_link(odd(n)), "object {n}");
    }
    // a link is that of the cut, not that of the file: b had a group of its own with nobody in it
    assert_eq!((c[3]["name"].as_str(), theirs(&c[3])), (Some("b"), json!({})));
    // ours beside theirs is still read
    let (q, back, _) = read(&out);
    assert_same(&canonical(&p, id), &canonical(&q, back), "again");
    // a lump is said, not kept
    doc["metadata"] = json!({"big": "x".repeat(300_000)});
    let (p, id, r) = read(&doc);
    assert!(r.warnings.iter().any(|w| w.what.contains("larger than 256 KB")), "{:?}", r.warnings);
    assert!(p.seq(id).unwrap().others.is_none());
}
