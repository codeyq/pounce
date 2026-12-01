//! Recordings put on one clock without listening to them: by timecode to the sample, by in and out points, by markers, by hand; kept with pictures,
//! made into multicam clips, brought together on a timeline.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn fails(app: &App, tool: &str, a: Value) -> String {
    let held = app.project();
    let e = format!("{:#}", app.call(&Ctx::none(), tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} went through")));
    assert!(*app.project() == *held, "{tool} {a}: a refusal changed the project");
    e
}
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-sync-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A Broadcast Wave file of silence: its time reference (samples since midnight), and the timecode rate in iXML.
fn bwf(path: &Path, rate: u32, secs: u32, reference: Option<u64>, tc: Option<&str>) -> PathBuf {
    let mut out: Vec<u8> = vec![];
    let chunk = |out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]| {
        out.extend(id);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        if body.len() % 2 == 1 {
            out.push(0)
        }
    };
    if let Some(n) = reference {
        let mut b = vec![0u8; 602];
        b[..4].copy_from_slice(b"take");
        b[338..346].copy_from_slice(&n.to_le_bytes());
        b[346..348].copy_from_slice(&1u16.to_le_bytes());
        chunk(&mut out, b"bext", &b);
    }
    if let Some(t) = tc {
        let x = format!("<?xml version=\"1.0\"?><BWFXML><SPEED><TIMECODE_RATE>{t}</TIMECODE_RATE><TIMECODE_FLAG>NDF</TIMECODE_FLAG></SPEED></BWFXML>");
        chunk(&mut out, b"iXML", x.as_bytes());
    }
    let mut f = vec![];
    f.extend(1u16.to_le_bytes());
    f.extend(1u16.to_le_bytes());
    f.extend(rate.to_le_bytes());
    f.extend((rate * 2).to_le_bytes());
    f.extend(2u16.to_le_bytes());
    f.extend(16u16.to_le_bytes());
    chunk(&mut out, b"fmt ", &f);
    chunk(&mut out, b"data", &vec![0u8; (rate * secs * 2) as usize]);
    let mut all = b"RIFF".to_vec();
    all.extend((out.len() as u32 + 4).to_le_bytes());
    all.extend(b"WAVE");
    all.extend(out);
    std::fs::write(path, all).unwrap();
    path.to_path_buf()
}
/// A camera that says its timecode (frames from midnight), its name and its reel.
fn camera(p: &mut Project, name: &str, rate: FrameRate, tc: Option<i64>, secs: f64) -> String {
    let dur = rate.snap(Time::from_secs(secs));
    let info = MediaInfo {
        duration: dur,
        video: vec![VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate, frames: rate.to_frame(dur), duration: dur, ..Default::default() }],
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() }],
        start_tc: tc,
        tc_rate: Some(rate),
        reel: format!("R{name}"),
        meta: [("camera.model".to_string(), format!("Model {name}"))].into(),
        ..Default::default()
    };
    let id = p.add_media(MediaItem { name: format!("{name}.mov"), path: format!("/c/{name}.mov"), info, offline: true, ..Default::default() });
    format!("media:{id}")
}
struct Kit {
    app: Arc<App>,
    cams: Vec<String>,
}
fn kit(cams: &[(&str, FrameRate, Option<i64>, f64)]) -> Kit {
    let app = App::new(Engine::new());
    let mut v = vec![];
    app.engine.doc.edit("media", "", |p| {
        v = cams.iter().map(|c| camera(p, c.0, c.1, c.2, c.3)).collect();
        Ok(())
    }).unwrap();
    Kit { app, cams: v }
}
impl Kit {
    fn import(&self, f: &Path) -> String {
        let o = call(&self.app, "media_import", json!({"paths": [f]}));
        o["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
    }
    fn at(&self, r: &Value, m: &str) -> f64 {
        r["items"].as_array().unwrap().iter().find(|x| x["media"] == m).unwrap_or_else(|| panic!("{m}: {r}"))["at_s"].as_f64().unwrap()
    }
    fn clip(&self, v: &Value) -> ClipRef {
        self.app.project().active().unwrap().clip(v.as_str().unwrap()[5..].parse().unwrap()).unwrap().clone()
    }
}
const R25: FrameRate = FrameRate::new(25, 1);
const R23: FrameRate = FrameRate::new(24000, 1001);
const SMP: f64 = 1.0 / 48000.0;

/// Sound to the sample of its time reference, pictures to their frame; what says no timecode is named with the reason.
#[test]
fn timecode_puts_sound_to_the_sample() {
    let d = dir("tc");
    let k = kit(&[("A", R25, Some(36000 * 25 + 10), 20.0), ("B", R25, Some(36000 * 25 + 85), 20.0), ("N", R25, None, 20.0)]);
    // 10:00:00 and 12345 samples; at 96 kHz 10:00:03 and 77; before midnight of the day
    let one = k.import(&bwf(&d.join("one.wav"), 48000, 12, Some(36000 * 48000 + 12345), Some("25/1")));
    let two = k.import(&bwf(&d.join("two.wav"), 96000, 12, Some(36003 * 96000 + 77), Some("25/1")));
    // a recorder that says no rate counts all the same
    let bare = k.import(&bwf(&d.join("bare.wav"), 48000, 12, Some(36001 * 48000 + 5), None));
    let none = k.import(&bwf(&d.join("none.wav"), 48000, 12, None, None));
    let ids = json!([k.cams[0], k.cams[1], k.cams[2], one, two, bare, none]);
    let r = call(&k.app, "media_sync", json!({"op": "find", "ids": ids, "method": "timecode", "reference": k.cams[0]}));
    for (m, want) in [(&k.cams[0], 0.0), (&k.cams[1], 3.0), (&one, 12345.0 * SMP - 0.4), (&two, 3.0 + 77.0 / 96000.0 - 0.4), (&bare, 1.0 + 5.0 * SMP - 0.4)] {
        let got = k.at(&r, m);
        assert!((got - want).abs() < SMP * 0.01, "{m}: {} samples off: {r}", (got - want) / SMP);
    }
    let un: Vec<(&str, &str)> = r["unmatched"].as_array().unwrap().iter().map(|u| (u["media"].as_str().unwrap(), u["why"].as_str().unwrap())).collect();
    assert_eq!(un, [(&*k.cams[2], "it has no timecode"), (&*none, "it has no timecode")]);
    assert!(r["items"].as_array().unwrap().iter().any(|x| x["evidence"]["time_reference"] == "3456288077 samples at 96000 Hz" || x["evidence"]["time_reference"] == format!("{} samples at 96000 Hz", 36003u64 * 96000 + 77)), "{r}");
    // the clock of 23.976: an hour of its timecode is 3603.6 s, for the camera and for the recorder that says so
    let k = kit(&[("F", R23, Some(36000 * 24 + 48), 20.0)]);
    let s = k.import(&bwf(&d.join("film.wav"), 48000, 12, Some((36000u64 * 24 * 2002) + 2002 * 24 + 7), Some("24000/1001")));
    let r = call(&k.app, "media_sync", json!({"op": "find", "ids": [k.cams[0], s], "method": "timecode", "reference": k.cams[0]}));
    // one second of 24 frames before the camera, and 7 samples
    let want = -24.0 * 1001.0 / 24000.0 + 7.0 * SMP;
    assert!((k.at(&r, &s) - want).abs() < SMP * 0.01, "{r}");
    let _ = std::fs::remove_dir_all(&d);
}
/// What is kept with a picture by timecode comes with it onto a timeline, in place of its own sound or beside it, to the sample.
#[test]
fn external_sound_replaces_or_joins_the_embedded() {
    let d = dir("attach");
    for (mode, want) in [("replace", 1), ("append", 2)] {
        let k = kit(&[("A", R25, Some(36000 * 25), 20.0), ("B", R25, Some(40000 * 25), 20.0)]);
        let s = k.import(&bwf(&d.join("s.wav"), 48000, 12, Some(36000 * 48000 + 48000 * 2 + 1234), Some("25/1")));
        let r = call(&k.app, "media_sync", json!({"op": "attach", "ids": [k.cams[0], k.cams[1], s], "method": "timecode", "mode": mode}));
        assert_eq!((r["items"].as_array().unwrap().len(), r["items"][0]["mode"].as_str()), (1, Some(mode)), "{r}");
        // the other camera recorded at another time: it is reported
        assert_eq!((r["unmatched"][0]["media"].as_str(), r["unmatched"][0]["why"].as_str()), (Some(&*k.cams[1]), Some("nothing was recorded at the same time")), "{r}");
        call(&k.app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        for a in ["A2", "A3"].iter().take(1) {
            let _ = a;
            call(&k.app, "track", json!({"op": "add", "kind": "audio"}));
        }
        let o = call(&k.app, "place", json!({"source": {"media": k.cams[0], "in": "4", "out": "9"}}));
        let sounds: Vec<ClipRef> = o["audio"].as_array().unwrap().iter().map(|a| k.clip(a)).collect();
        assert_eq!(sounds.len(), want, "{mode}: {o}");
        let sid: Id = s[6..].parse().unwrap();
        let x = sounds.iter().find(|c| c.media == sid).unwrap_or_else(|| panic!("{o}"));
        // second 4 of the picture is second 2 less 1234 samples of the sound
        assert_eq!(x.source_time(x.start), Time::from_scale(48000 * 2 - 1234, 48000), "{mode}");
        assert_eq!(sounds.iter().any(|c| c.media != sid), mode == "append");
        // its name is told where it is kept
        let l = call(&k.app, "media_sync", json!({"op": "list", "ids": [k.cams[0]]}));
        assert_eq!((l["items"][0]["sound"][0]["name"].as_str(), l["items"][0]["sound"][0]["method"].as_str()), (Some("s.wav"), Some("timecode")), "{l}");
    }
    let _ = std::fs::remove_dir_all(&d);
}
/// By hand: an offset, the in or the out points, a marker; moved by samples; taken away again. To the sample wherever it says.
#[test]
fn sound_is_kept_by_hand() {
    let d = dir("hand");
    let k = kit(&[("A", R25, None, 20.0)]);
    let a = k.cams[0].clone();
    let s = k.import(&bwf(&d.join("s.wav"), 48000, 12, None, None));
    let kept = || {
        let l = call(&k.app, "media_sync", json!({"op": "list", "ids": [a]}));
        l["items"][0]["sound"][0].clone()
    };
    let exact = |want: f64| {
        let m: Id = a[6..].parse().unwrap();
        let got = k.app.project().media[&m].synced[0].at.secs();
        assert!((got - want).abs() < SMP * 0.001, "{} samples off", (got - want) / SMP);
    };
    for off in [1.5, -2.25, 12345.0 * SMP, 0.0] {
        call(&k.app, "media_sync", json!({"op": "attach", "ids": [a], "sounds": [s], "method": "offset", "offsets": [off]}));
        exact(off);
        // again: the one that was there is replaced, not doubled
        assert_eq!(k.app.project().media[&a[6..].parse::<Id>().unwrap()].synced.len(), 1);
    }
    assert!(fails(&k.app, "media_sync", json!({"op": "attach", "ids": [a], "sounds": [s], "method": "offset", "offsets": [1, 2, 3]})).contains("3 values for 2"));
    // by samples of the sound, by parts of a frame
    call(&k.app, "media_sync", json!({"op": "nudge", "ids": [a], "by": "3smp"}));
    exact(3.0 * SMP);
    call(&k.app, "media_sync", json!({"op": "nudge", "ids": [a], "by": "-20ms"}));
    exact(3.0 * SMP - 0.02);
    call(&k.app, "media_sync", json!({"op": "nudge", "ids": [a], "sounds": [s], "by": "2.5ms"}));
    exact(3.0 * SMP - 0.0175);
    // in and out points
    call(&k.app, "media_set", json!({"op": "mark", "ids": [a], "in": "4", "out": "10"}));
    call(&k.app, "media_set", json!({"op": "mark", "ids": [s], "in": "1.2345", "out": "9"}));
    call(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "in"}));
    exact(4.0 - 1.2345);
    call(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "out"}));
    exact(1.0);
    assert_eq!(kept()["method"], "out");
    // a marker of the clips that show them, wherever they are
    call(&k.app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    call(&k.app, "media_sync", json!({"op": "detach", "ids": [a]}));
    assert!(call(&k.app, "media_sync", json!({"op": "list"}))["items"].as_array().unwrap().is_empty());
    let e = fails(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "marker"}));
    assert!(e.contains("none of its clips has a marker"), "{e}");
    let o = call(&k.app, "place", json!({"source": {"media": a, "in": "2", "out": "12", "audio": false}}));
    let v = o["video"][0].clone();
    let o = call(&k.app, "place", json!({"source": {"media": s, "in": "0", "out": "10"}, "mode": "overwrite", "at": "3"}));
    let x = o["audio"][0].clone();
    // second 5 of the picture (2 + 3), second 4.5 of the sound
    call(&k.app, "marker", json!({"op": "add", "clip": v, "at": "3", "name": "clap"}));
    call(&k.app, "marker", json!({"op": "add", "clip": x, "at": "7.52", "name": "clap"}));
    call(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "marker"}));
    exact(5.0 - 4.52);
    // several: which one is asked for
    call(&k.app, "marker", json!({"op": "add", "clip": x, "at": "9", "name": "second"}));
    let e = fails(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "marker"}));
    assert!(e.contains("it has 2 markers (clap, second): marker says which"), "{e}");
    call(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "marker", "marker": "Clap"}));
    exact(5.0 - 4.52);
    let e = fails(&k.app, "media_sync", json!({"op": "attach", "ids": [a, s], "method": "marker", "marker": "bell"}));
    assert!(e.contains("it has no marker 'bell'"), "{e}");
    assert!(fails(&k.app, "media_sync", json!({"op": "find", "ids": [a, s], "method": "timecode", "marker": "clap"})).contains("takes marker with method=marker only"));
    // of two the one that is named is taken away, the other stays; then all
    let other = k.import(&bwf(&d.join("t.wav"), 48000, 12, None, None));
    call(&k.app, "media_sync", json!({"op": "attach", "ids": [a], "sounds": [other], "method": "offset", "offsets": [2], "mode": "append"}));
    let names = || call(&k.app, "media_sync", json!({"op": "list", "ids": [a]}))["items"][0]["sound"].as_array().map_or(vec![], |v| v.iter().map(|x| x["name"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!(names(), ["s.wav", "t.wav"]);
    call(&k.app, "media_sync", json!({"op": "detach", "ids": [a], "sounds": [s]}));
    assert_eq!(names(), ["t.wav"]);
    call(&k.app, "media_sync", json!({"op": "detach", "ids": [a]}));
    assert!(names().is_empty());
    let _ = std::fs::remove_dir_all(&d);
}
/// Clips of a timeline by their markers: moved, whatever their speed; the marker of a linked clip counts; what has none stays and is named.
#[test]
fn clips_are_brought_together_by_their_markers() {
    let k = kit(&[("A", R25, None, 60.0), ("B", R25, None, 60.0), ("C", R25, None, 60.0), ("D", R25, None, 60.0)]);
    call(&k.app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let mut v = vec![];
    for (i, at) in ["50", "100", "150", "200"].into_iter().enumerate() {
        if i > 0 {
            call(&k.app, "track", json!({"op": "add", "kind": "video"}));
            call(&k.app, "track", json!({"op": "add", "kind": "audio"}));
        }
        let o = call(&k.app, "place", json!({"source": {"media": k.cams[i], "in": "5", "out": "25"}, "mode": "overwrite", "at": at, "track": format!("V{}", i + 1), "audio_track": format!("A{}", i + 1)}));
        v.push((o["video"][0].clone(), o["audio"][0].clone()));
    }
    call(&k.app, "speed", json!({"op": "set", "clips": [v[2].0], "speed": 2, "ripple": false}));
    call(&k.app, "marker", json!({"op": "add", "clip": v[0].0, "at": "57", "name": "clap"}));
    // on the sound that is linked with the second
    call(&k.app, "marker", json!({"op": "add", "clip": v[1].1, "at": "103.32", "name": "clap"}));
    call(&k.app, "marker", json!({"op": "add", "clip": v[2].0, "at": "152.48", "name": "clap"}));
    let held = k.app.project();
    let list: Vec<Value> = v.iter().map(|x| x.0.clone()).collect();
    let r = call(&k.app, "media_sync", json!({"op": "align", "clips": list, "reference": v[0].0, "method": "marker"}));
    let start = |x: &Value| k.clip(x).start.secs();
    for (i, want) in [(0, 50.0), (1, 100.0 + 57.0 - 103.32), (2, 150.0 + 57.0 - 152.48), (3, 200.0)] {
        assert!((start(&v[i].0) - want).abs() < 1e-6, "{i}: {} {r}", start(&v[i].0));
        assert!((start(&v[i].1) - want).abs() < 1e-6, "{i}: its sound: {r}");
    }
    assert_eq!((r["aligned"].as_array().unwrap().len(), r["left"][0]["clip"].as_str(), r["left"][0]["why"].as_str()), (2, v[3].0.as_str(), Some("it has no marker")), "{r}");
    call(&k.app, "history", json!({"op": "undo"}));
    assert_eq!(*k.app.project(), *held);
    let e = fails(&k.app, "media_sync", json!({"op": "align", "clips": [v[3].0, v[1].0], "method": "marker"}));
    assert!(e.contains("cannot be the reference: it has no marker"), "{e}");
}
/// Angles where timecode, in and out points, and markers say; named after what the files say; the originals in a bin.
#[test]
fn angles_lie_where_timecode_marks_and_markers_say() {
    let k = kit(&[("A", R25, Some(36000 * 25), 30.0), ("B", R25, Some(36000 * 25 + 83), 30.0), ("C", R25, Some(36000 * 25 + 250), 30.0)]);
    let ids = json!(k.cams);
    for (i, (a, b)) in [("2", "20"), ("5.48", "21"), ("1", "24.04")].into_iter().enumerate() {
        call(&k.app, "media_set", json!({"op": "mark", "ids": [k.cams[i]], "in": a, "out": b}));
    }
    call(&k.app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    for (i, at) in ["3", "4", "7.2"].into_iter().enumerate() {
        let o = call(&k.app, "place", json!({"source": {"media": k.cams[i], "in": "1", "out": "15", "audio": false}, "mode": "append"}));
        let c = k.clip(&o["video"][0]);
        call(&k.app, "marker", json!({"op": "add", "clip": o["video"][0], "at": format!("{}", c.start.secs() + at.parse::<f64>().unwrap() - 1.0), "name": "slate"}));
    }
    // second of the common clock at which each began, from the first of them on
    for (method, begin) in [("timecode", [0.0, 3.32, 10.0]), ("in", [-2.0, -5.48, -1.0]), ("out", [-20.0, -21.0, -24.04]), ("marker", [-3.0, -4.0, -7.2])] {
        let first = begin.iter().copied().fold(f64::MAX, f64::min);
        let held = k.app.project();
        let o = call(&k.app, "multicam", json!({"op": "create", "media": ids, "method": method, "name": method, "bin": format!("Angles {method}"), "names": "reel"}));
        let i = call(&k.app, "multicam", json!({"op": "info", "timeline": o["timeline"]}));
        for (j, b) in begin.iter().enumerate() {
            let a = i["angles"].as_array().unwrap().iter().find(|a| a["recordings"][0]["media"] == k.cams[j].as_str()).unwrap_or_else(|| panic!("{i}"));
            assert!((a["recordings"][0]["at_s"].as_f64().unwrap() - (b - first)).abs() < 1e-6, "{method} {j}: {i}");
            assert_eq!(a["name"].as_str(), Some(["RA", "RB", "RC"][j]), "{i}");
        }
        let p = k.app.project();
        let bin = p.bins.iter().find(|b| b.name == format!("Angles {method}")).unwrap().id;
        assert!(k.cams.iter().all(|c| p.media[&c[6..].parse::<Id>().unwrap()].bin == bin));
        call(&k.app, "history", json!({"op": "undo"}));
        assert_eq!(*k.app.project(), *held, "{method}: one step");
    }
    for (names, want) in [("camera", "Model A"), ("file", "A"), ("number", "1")] {
        let o = call(&k.app, "multicam", json!({"op": "create", "media": ids, "method": "timecode", "names": names}));
        assert_eq!(o["angles"][0]["name"].as_str(), Some(want), "{o}");
    }
}
