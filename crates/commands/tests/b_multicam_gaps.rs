//! multi-split-gaps: a multicam timeline of a day with pauses becomes one for every stretch in which something was recorded, at the gaps that
//! the fixture has; a timeline, and the timeline of a compound clip, become multicam ones with their tracks as angles.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::edit as ed;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn s(x: f64) -> Time {
    Time::from_secs(x)
}
/// Footage that is not there: `secs` long, with a picture or not, with sound.
fn item(p: &mut Project, name: &str, secs: f64, picture: bool) -> Id {
    let d = s(secs);
    let video = if picture { vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: R.to_frame(d), par: 1.0, ..Default::default() }] } else { vec![] };
    let info = MediaInfo { duration: d, video, audio: vec![AudioStream { codec: "pcm".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
fn call(app: &App, tool: &str, v: Value) -> Value {
    app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
fn no(app: &App, tool: &str, v: Value) -> String {
    let before = app.project();
    let e = match app.call(&Ctx::none(), tool, v.clone()) {
        Err(e) => format!("{e:#}"),
        Ok(o) => panic!("{tool} {v} went through: {}", o.json),
    };
    assert!(*app.project() == *before, "{tool} {v}: a refusal changed the project");
    e
}
/// Rehearsed, done, one step back to the same bytes, done again.
fn once(app: &App, tool: &str, v: Value) -> Value {
    let before = app.project();
    let bytes = project_bytes(&before, None).unwrap();
    let mut d = v.clone();
    d["dry_run"] = json!(true);
    let dry = call(app, tool, d);
    assert!(*app.project() == *before, "{v}: the rehearsal changed the project");
    let o = call(app, tool, v.clone());
    assert_eq!(dry["diff"], o["diff"], "{v}: the rehearsal says something else");
    let after = app.project();
    assert!(pn_model::validate::validate(&after).is_empty(), "{:?}", pn_model::validate::validate(&after));
    app.engine.doc.undo();
    assert!(project_bytes(&app.project(), None).unwrap() == bytes, "{v}: undo is not one step");
    app.engine.doc.redo();
    assert!(*app.project() == *after, "{v}: redo");
    o
}
/// (media, angle, where it begins on the clock of the day, seconds)
type Shot = (Id, &'static str, f64, f64);
/// Three cameras and a recorder over a day: recorded [0, 120), [290, 420) and [900, 1000), nothing between.
fn day() -> (Arc<App>, Id, Vec<Shot>) {
    let mut p = Project::default();
    let mut shots: Vec<Shot> = vec![];
    for (name, angle, at, len, pic) in [
        ("A001", "A", 0.0, 60.0, true),
        ("A002", "A", 300.0, 100.0, true),
        ("B001", "B", 10.0, 40.0, true),
        ("B002", "B", 320.0, 60.0, true),
        ("B003", "B", 900.0, 50.0, true),
        ("C001", "C", 910.0, 90.0, true),
        ("REC1", "Recorder", 0.0, 120.0, false),
        ("REC2", "Recorder", 290.0, 130.0, false),
    ] {
        let m = item(&mut p, name, len, pic);
        shots.push((m, angle, at, len));
    }
    let angles: Vec<ed::Angle> = ["A", "B", "C", "Recorder"]
        .iter()
        .map(|a| ed::Angle { name: a.to_string(), recordings: shots.iter().filter(|x| x.1 == *a).map(|x| ed::Recording { media: x.0, at: s(10_000.0 + x.2), speed: 1.0 }).collect() })
        .collect();
    let spec = ed::MulticamSpec { name: "Day".into(), rate: Some(R), start_tc: s(36_000.0), sound_angle: 3, ..Default::default() };
    let id = ed::make_multicam_of(&mut p, &angles, &spec).unwrap();
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    (app, id, shots)
}
#[test]
fn a_day_is_split_where_nothing_was_recorded() {
    let (app, day_id, shots) = day();
    let before = app.project().seq(day_id).cloned().unwrap();
    let o = once(&app, "multicam", json!({"op": "split_gaps", "timeline": format!("timeline:{day_id}")}));
    let parts = o["timelines"].as_array().unwrap().clone();
    assert_eq!(parts.len(), 3, "{o}");
    let p = app.project();
    // the original stays as it was
    assert!(**p.seq(day_id).unwrap() == *before);
    let want: [(f64, f64, &[&str]); 3] = [(0.0, 120.0, &["A", "B", "Recorder"]), (290.0, 420.0, &["A", "B", "Recorder"]), (900.0, 1000.0, &["B", "C"])];
    let mut seen = 0;
    for (k, (from, to, names)) in want.iter().enumerate() {
        let row = &parts[k];
        assert_eq!((row["from_s"].as_f64().unwrap(), row["to_s"].as_f64().unwrap()), (*from, *to), "{row}");
        assert_eq!(row["angles"], json!(names), "{row}");
        let id = pn_commands::id_of(&row["timeline"]).unwrap();
        let q = p.seq(id).unwrap();
        assert!(q.multicam);
        // its timecode is that of the day where it begins
        assert_eq!(q.start_tc, s(36_000.0 + from), "{row}");
        assert_eq!(q.rate.timecode(q.rate.to_frame(q.start_tc), false), row["start_timecode"].as_str().unwrap());
        for (i, name) in names.iter().enumerate() {
            assert_eq!(ed::angle_name(q, i), *name);
            // every recording of this angle in the stretch, where it was, from 0
            for x in shots.iter().filter(|x| x.1 == *name && x.2 >= *from && x.2 < *to) {
                let kind = if q.video[i].clips.is_empty() { TrackKind::Audio } else { TrackKind::Video };
                let c = q.list(kind)[i].clips.iter().find(|c| c.media == x.0).unwrap_or_else(|| panic!("{} is not in part {k}", x.0));
                assert_eq!(c.start, s(x.2 - from), "{name} in part {k}");
                assert_eq!(c.dur, s(x.3), "{name} in part {k}");
                seen += 1;
            }
            assert!(q.tracks().flat_map(|t| &t.clips).all(|c| shots.iter().any(|x| x.0 == c.media && x.2 >= *from && x.2 < *to)), "part {k} has only its own");
        }
        assert_eq!(ed::angles(q), names.len());
    }
    assert_eq!(seen, shots.len(), "every recording is in one part");
    // a longer gap joins what a shorter one keeps apart
    app.engine.doc.undo();
    let o = once(&app, "multicam", json!({"op": "split_gaps", "timeline": format!("timeline:{day_id}"), "gap": 200}));
    let parts = o["timelines"].as_array().unwrap();
    assert_eq!(parts.iter().map(|r| (r["from_s"].as_f64().unwrap(), r["to_s"].as_f64().unwrap())).collect::<Vec<_>>(), vec![(0.0, 420.0), (900.0, 1000.0)], "{o}");
    app.engine.doc.undo();
    let e = no(&app, "multicam", json!({"op": "split_gaps", "timeline": format!("timeline:{day_id}"), "gap": 600}));
    assert!(e.contains("no gap"), "{e}");
    let e = no(&app, "multicam", json!({"op": "split_gaps", "timeline": format!("timeline:{day_id}"), "gap": 0}));
    assert!(e.contains("from 0.001 to 86400"), "{e}");
}
/// V1 and V2 of two cameras with their sound linked on A1 and A2, a recorder on A3 that belongs to no picture.
fn cut() -> (Arc<App>, Id, [Id; 7]) {
    let mut p = Project::default();
    let (a, b, r) = (item(&mut p, "A", 100.0, true), item(&mut p, "B", 100.0, true), item(&mut p, "R", 100.0, false));
    let mut ids = [0; 7];
    let mut clip = |p: &mut Project, m: Id, at: f64, len: f64, src: f64, link: Id| Arc::new(Clip { id: p.new_id(), link, media: m, name: format!("m{m}"), start: s(at), dur: s(len), src_in: s(src), ..Default::default() });
    let (l1, l2, l3) = (p.new_id(), p.new_id(), p.new_id());
    let v1 = vec![clip(&mut p, a, 0.0, 10.0, 5.0, l1), clip(&mut p, a, 10.0, 6.0, 40.0, l2)];
    let a1 = vec![clip(&mut p, a, 0.0, 10.0, 5.0, l1), clip(&mut p, a, 10.0, 6.0, 40.0, l2)];
    let v2 = vec![clip(&mut p, b, 3.0, 8.0, 1.0, l3)];
    let a2 = vec![clip(&mut p, b, 3.0, 8.0, 1.0, l3)];
    let a3 = vec![clip(&mut p, r, 0.0, 16.0, 0.0, 0)];
    for (k, c) in v1.iter().chain(&a1).chain(&v2).chain(&a2).chain(&a3).enumerate() {
        ids[k] = c.id;
    }
    let tr = |p: &mut Project, kind, name: &str, clips| Arc::new(Track { id: p.new_id(), kind, name: name.into(), clips, ..Default::default() });
    let video = vec![tr(&mut p, TrackKind::Video, "V1", v1), tr(&mut p, TrackKind::Video, "V2", v2)];
    let audio = vec![tr(&mut p, TrackKind::Audio, "A1", a1), tr(&mut p, TrackKind::Audio, "A2", a2), tr(&mut p, TrackKind::Audio, "A3", a3)];
    let id = p.add_sequence(Sequence { name: "Scene".into(), rate: R, width: 1920, height: 1080, video, audio, ..Default::default() });
    p.active_sequence = id;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    (app, id, ids)
}
#[test]
fn a_timeline_and_a_compound_clip_become_multicam() {
    let (app, id, _) = cut();
    let before = app.project().seq(id).cloned().unwrap();
    let o = once(&app, "multicam", json!({"op": "from_timeline", "timeline": format!("timeline:{id}")}));
    let p = app.project();
    let m = p.seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap();
    assert!(m.multicam && **p.seq(id).unwrap() == *before);
    assert_eq!((0..ed::angles(m)).map(|i| ed::angle_name(m, i).to_string()).collect::<Vec<_>>(), vec!["V1", "V2", "A3"]);
    // each angle: its pictures and the sound linked to them, at their times; the recorder alone
    let spans = |t: &Track| t.clips.iter().map(|c| (c.media, c.start, c.dur, c.src_in)).collect::<Vec<_>>();
    assert_eq!(spans(&m.video[0]), spans(&before.video[0]));
    assert_eq!(spans(&m.audio[0]), spans(&before.audio[0]));
    assert_eq!(spans(&m.video[1]), spans(&before.video[1]));
    assert_eq!(spans(&m.audio[1]), spans(&before.audio[1]));
    assert!(m.video[2].clips.is_empty());
    assert_eq!(spans(&m.audio[2]), spans(&before.audio[2]));
    assert_eq!(m.sound_angle, 0);
    let info = call(&app, "multicam", json!({"op": "info", "timeline": o["timeline"]}));
    assert_eq!(info["angles"].as_array().unwrap().len(), 3);
    // a compound clip of it shows a multicam copy of its timeline instead, the same part of it
    let tl = call(&app, "timeline", json!({"op": "create", "name": "Edit", "rate": "25"}))["timeline"].clone();
    let placed = call(&app, "place", json!({"source": {"kind": "compound", "timeline": format!("timeline:{id}")}, "timeline": tl, "mode": "append"}));
    let v = placed["video"][0].clone();
    let before = app.project();
    let o = once(&app, "multicam", json!({"op": "from_timeline", "clip": v, "timeline": tl}));
    let p = app.project();
    let edit = p.seq(pn_commands::id_of(&tl).unwrap()).unwrap();
    let mc = pn_commands::id_of(&o["timeline"]).unwrap();
    for c in edit.tracks().flat_map(|t| &t.clips) {
        let was = before.seq(edit.id).unwrap().clip(c.id).unwrap();
        // (its sound is that of all angles, as it was)
        let sound = edit.find(c.id).unwrap().0.kind == TrackKind::Audio;
        let kind = if sound { ClipKind::Compound } else { ClipKind::Multicam };
        assert_eq!((c.kind, c.sequence, c.angle, c.start, c.dur, c.src_in), (kind, mc, 0, was.start, was.dur, was.src_in), "{}", c.name);
    }
    assert_eq!(p.seq(mc).unwrap().angle_sound, AngleSound::Mix);
    assert!(**p.seq(id).unwrap() == **before.seq(id).unwrap(), "the timeline it showed stays");
    // what cannot be
    let e = no(&app, "multicam", json!({"op": "from_timeline", "timeline": o["timeline"]}));
    assert!(e.contains("multicam timeline already"), "{e}");
}
#[test]
fn two_sounds_of_one_picture_at_once_are_said() {
    let (app, id, ids) = cut();
    // the recorder is linked to the pictures of V1 too: two sounds at once for one angle
    let mut p = (*app.project()).clone();
    let l1 = p.seq(id).unwrap().clip(ids[0]).unwrap().link;
    p.clip_mut(id, ids[6]).unwrap().link = l1;
    app.engine.doc.reset(p);
    let e = no(&app, "multicam", json!({"op": "from_timeline", "timeline": format!("timeline:{id}")}));
    assert!(e.contains("one track of sound"), "{e}");
}
/// A recorder writes a long recording as files one after the other, and the sound of a file runs on over the beginning of the next one: they are parts of one angle. Two
/// recordings that lie over each other for seconds are none.
#[test]
fn parts_whose_ends_run_on() {
    for (more, fits) in [(0.12, true), (0.7, true), (4.0, false)] {
        let mut p = Project::default();
        let m: Vec<Id> = (0..3).map(|i| item(&mut p, &format!("part {i}"), 10.0, true)).collect();
        let x = Arc::make_mut(p.media.get_mut(&m[0]).unwrap());
        x.info.audio[0].duration = s(10.0 + more);
        x.info.duration = s(10.0 + more);
        let angle = ed::Angle { name: "CAM 1".into(), recordings: m.iter().enumerate().map(|(i, m)| ed::Recording { media: *m, at: s(i as f64 * 10.0), speed: 1.0 }).collect() };
        let o = ed::make_multicam_of(&mut p, &[angle], &ed::MulticamSpec { name: "Show".into(), rate: Some(R), ..Default::default() });
        match o {
            Ok(id) => {
                assert!(fits, "{more}");
                let q = p.seq(id).unwrap();
                for t in q.video.iter().chain(&q.audio) {
                    assert_eq!(t.clips.iter().map(|c| (c.start, c.end())).collect::<Vec<_>>(), [(s(0.0), s(10.0)), (s(10.0), s(20.0)), (s(20.0), s(30.0))], "{more}");
                }
            }
            Err(e) => assert!(!fits && format!("{e:#}").contains("at the same time"), "{more}: {e:#}"),
        }
    }
}
/// A timeline that becomes a multicam one is as loud as it was: each angle has the level of the track that its sound lay on.
#[test]
fn levels_of_tracks_go_to_their_angles() {
    let mut p = Project::default();
    let m = item(&mut p, "A", 10.0, true);
    let music = item(&mut p, "M", 10.0, false);
    let link = p.new_id();
    let one = |p: &mut Project, media: Id, link: Id| Arc::new(Clip { id: p.new_id(), link, media, start: s(0.0), dur: s(10.0), ..Default::default() });
    let (v, a, b) = (one(&mut p, m, link), one(&mut p, m, link), one(&mut p, music, 0));
    let track = |p: &mut Project, kind, c: ClipRef, db: f32| {
        let mut t = Track { id: p.new_id(), kind, clips: vec![c], ..Default::default() };
        if kind == TrackKind::Audio {
            t.audio.set_f(schemas::track_audio(), "volume", db).unwrap()
        }
        Arc::new(t)
    };
    let q = Sequence { name: "Cut".into(), rate: R, width: 1920, height: 1080, video: vec![track(&mut p, TrackKind::Video, v, 0.0)], audio: vec![track(&mut p, TrackKind::Audio, a, -6.0), track(&mut p, TrackKind::Audio, b, -20.0)], ..Default::default() };
    let id = p.add_sequence(q);
    let mc = ed::multicam_of_timeline(&mut p, id, "").unwrap();
    assert!(validate::validate(&p).is_empty(), "{:?}", validate::validate(&p));
    let levels: Vec<f32> = p.seq(mc).unwrap().audio.iter().map(|t| t.audio.float(schemas::track_audio(), "volume", Time::ZERO)).collect();
    assert_eq!(levels, [-6.0, -20.0]);
}
