//! What judge 36 found : angles over clips that are shown otherwise than they were recorded, early stops among takes, films of projects with effects of a newer version,
//! and paths that begin at home.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

// ------------------------------------------------------------------ fast-synced-angles
const R: FrameRate = FrameRate::new(25, 1);
/// Recordings with a timecode (hours, minutes) and so many minutes; the first one lies on the timeline.
fn day(name: &str, all: &[(&str, i64, i64, i64)], change: impl Fn(&mut Clip)) -> (Kit, Vec<Id>) {
    let k = empty(name);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let ids: Vec<Id> = all
        .iter()
        .map(|(n, h, m, long)| {
            let d = R.from_frame(long * 1500);
            let v = VideoStream { codec: "h264".into(), rate: R, duration: d, width: 640, height: 360, frames: long * 1500, par: 1.0, ..Default::default() };
            let info = MediaInfo { duration: d, start_tc: Some((h * 60 + m) * 1500), tc_rate: Some(R), video: vec![v], ..Default::default() };
            p.add_media(MediaItem { name: (*n).into(), path: format!("/nowhere/{n}"), info, offline: true, ..Default::default() })
        })
        .collect();
    let mut c = Clip { id: p.new_id(), media: ids[0], name: "x".into(), start: Time::ZERO, dur: R.from_frame(all[0].3 * 1500), ..Default::default() };
    change(&mut c);
    let t = Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 640, height: 360, video: vec![t], ..Default::default() });
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    (k, ids)
}
/// "The multiview of every clip synced to the playhead": faster, backwards, along a curve and still; every frame of what is laid over it is of the time of the frame below, as long as both last.
#[test]
fn angles_follow_whatever_lies_there() {
    let s = Time::from_secs;
    let all: [(&str, fn(&mut Clip)); 5] = [
        ("slower", |c| (c.speed, c.dur) = (0.5, R.from_frame(20 * 1500))),
        ("faster", |c| (c.speed, c.dur) = (4.0, R.from_frame(2 * 1500))),
        ("backwards", |c| c.reverse = true),
        ("along a curve", |c| {
            c.remap = vec![RemapPoint::new(Time::ZERO, Time::ZERO), RemapPoint::new(Time::from_secs(60.0), Time::from_secs(240.0)), RemapPoint::new(Time::from_secs(120.0), Time::from_secs(120.0)), RemapPoint::new(Time::from_secs(600.0), Time::from_secs(600.0))]
        }),
        ("still", |c| (c.freeze, c.src_in) = (true, Time::from_secs(130.0))),
    ];
    for (n, (what, change)) in all.into_iter().enumerate() {
        // b runs from the first to the fifth minute of a
        let (k, ids) = day(&format!("b42-angles-{n}"), &[("a.mov", 10, 0, 10), ("b.mov", 10, 1, 4)], change);
        let c = k.p().active().unwrap().video[0].clips[0].clone();
        let frames = R.to_frame(c.dur);
        let mut with = 0;
        for f in (0..frames).step_by(97) {
            let t = R.from_frame(f);
            let shown = c.source_time(t);
            let want: BTreeSet<&str> = [("a.mov", true), ("b.mov", shown >= s(60.0) && shown < s(300.0))].into_iter().filter(|x| x.1).map(|x| x.0).collect();
            let o = k.ok("media_sync", json!({"op": "angles", "at": format!("{f}f")}));
            let got: BTreeSet<&str> = o["angles"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
            assert_eq!(got, want, "{what}, frame {f}, {:.2} s of the recording", shown.secs());
            if let Some(b) = o["angles"].as_array().unwrap().iter().find(|x| x["name"] == "b.mov") {
                assert!((b["source_s"].as_f64().unwrap() - (shown.secs() - 60.0)).abs() < 0.001, "{what}, frame {f}: {b}");
                with += 1
            }
        }
        assert!(with > 3, "{what}: {with}");
        // laid over it: as long as it runs and the clip lasts, frame on frame
        let at = (0..frames).step_by(97).find(|f| (s(70.0)..s(290.0)).contains(&c.source_time(R.from_frame(*f)))).unwrap();
        let o = k.ok("place", json!({"mode": "synced_angle", "angle": format!("media:{}", ids[1]), "at": format!("{at}f")}));
        let q = k.p().active().unwrap().clone();
        let b = q.clip(pn_commands::args::parse_id(o["video"][0].as_str().unwrap()).unwrap()).unwrap().clone();
        assert_eq!(R.to_frame(b.start), at, "{what}");
        let last = (at..frames).take_while(|f| (s(60.0)..s(300.0)).contains(&c.source_time(R.from_frame(*f)))).last().unwrap();
        assert!((R.to_frame(b.end()) - 1 - last).abs() <= 1, "{what}: it ends at frame {}, the recording at {last}", R.to_frame(b.end()) - 1);
        for f in (at..R.to_frame(b.end())).step_by(31) {
            let t = R.from_frame(f);
            let d = (b.source_time(t) + s(60.0) - c.source_time(t)).secs();
            assert!(d.abs() < 0.001, "{what}: frame {f} is {d:.3} s beside the one below");
        }
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(k.p().active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>(), 1);
    }
}

// ------------------------------------------------------------------ ai-best-take
/// Who stops after a few words is a take of the line as well, and the last one; nobody names the line.
#[test]
fn an_early_stop_is_a_take() {
    let _home = Home::new();
    let k = empty("b42-takes");
    let take = |name: &str, words: &str| {
        let words: Vec<&str> = words.split(' ').collect();
        let f = k.dir.join(format!("{name}.wav"));
        let tone: Vec<f32> = (0..(1.6 + 0.36 * words.len() as f64) as usize * 48_000 + 48_000).map(|i| (i as f32 * 0.02).sin() * if i / 480 % 36 > 70 { 0.0 } else { 0.05 }).collect();
        pn_audio::offline::write_wav(&f, 48_000, 1, 16, &tone).unwrap();
        let id = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let items: Vec<Value> = words.iter().enumerate().map(|(i, w)| json!({"text": w, "start": 0.8 + 0.36 * i as f64, "end": 1.08 + 0.36 * i as f64})).collect();
        k.ok("transcript", json!({"op": "import", "id": id, "language": "en", "items": items}));
        id
    };
    let ids = [take("one", "we had driven all"), take("two", "we had driven all"), take("three", "we had driven all night to"), take("whole", "we had driven all night to see this.")];
    let o = k.ok("media_analyze", json!({"op": "takes", "ids": ids}));
    let l = o["lines"].as_array().unwrap();
    assert_eq!((l.len(), l[0]["line"].as_str()), (1, Some("we had driven all night to see this.")), "{o}");
    let v: Vec<(&str, &str)> = l[0]["takes"].as_array().unwrap().iter().map(|t| (file_stem(t["name"].as_str().unwrap()), t["why"][0]["what"].as_str().unwrap())).collect();
    assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), ["whole", "three", "one", "two"], "{o}");
    assert_eq!(v.iter().map(|x| x.1).collect::<Vec<_>>(), ["as_written", "unfinished", "unfinished", "unfinished"], "{o}");
}

// ------------------------------------------------------------------ jobs
/// "Stop if something is missing": effects, nodes, transitions, generators and parts of compositions that this version has never heard of stop it, those of sound a film of sound alone too.
/// Without the setting the film is made, and it is said what is left out; an effect that is known and does nothing where it is stops nothing.
#[test]
fn what_is_not_known_here_stops_a_film() {
    let _home = Home::new();
    let k = empty("b42-unknown");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    type Change = fn(&mut Sequence, &mut dyn FnMut() -> Id);
    let all: [(&str, bool, Change); 7] = [
        ("an effect of a clip", true, |s, id| Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]).fx.push(Effect::new(id(), "from_next_year"))),
        ("a node", true, |s, id| {
            let id = id();
            let g = Grade { output: id, nodes: vec![Node { id, fx: "from_next_year".into(), ..Default::default() }], ..Default::default() };
            Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]).grade = Some(Arc::new(g))
        }),
        ("a transition", true, |s, _| Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]).head = Some(Transition { kind: "from_next_year".into(), dur: Time::from_secs(0.04), ..Default::default() })),
        ("a generator", true, |s, _| Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]).generator = "from_next_year".into()),
        ("an effect of a track", true, |s, id| Arc::make_mut(&mut s.video[0]).fx.push(Effect::new(id(), "from_next_year"))),
        ("an effect of sound", false, |s, id| Arc::make_mut(&mut s.audio[0]).afx.push(Effect::new(id(), "from_next_year"))),
        ("one that is switched off", true, |s, id| Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]).fx.push(Effect { enabled: false, ..Effect::new(id(), "from_next_year") })),
    ];
    for (n, (what, picture, change)) in all.into_iter().enumerate() {
        k.ok("timeline", json!({"op": "create", "name": format!("T{n}"), "rate": "25", "size": [320, 180]}));
        k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "5f"}, "mode": "append"}));
        if k.p().active().unwrap().audio.iter().all(|t| t.clips.is_empty()) {
            k.ok("track", json!({"op": "add", "kind": "audio"}));
            k.ok("place", json!({"source": {"kind": "generator", "generator": "tone", "duration": "5f"}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
        }
        k.app
            .engine
            .doc
            .edit("from a newer version", "", |p| {
                let s = p.active_sequence;
                let mut ids: Vec<Id> = (0..4).map(|_| p.new_id()).collect();
                change(p.seq_mut(s)?, &mut || ids.pop().unwrap());
                Ok(())
            })
            .unwrap();
        let set = |whole: bool| if picture { json!({"codec": "dnxhr_lb", "audio": "none", "refuse_missing": whole}) } else { json!({"kind": "audio_only", "audio": "pcm24", "refuse_missing": whole}) };
        let path = k.dir.join(format!("{n}.{}", if picture { "mxf" } else { "wav" }));
        let film = |whole: bool| json!({"op": "add", "path": path, "settings": set(whole)});
        if what == "one that is switched off" {
            let j = k.ok("render", film(true))["job"].clone();
            k.ok("job", json!({"op": "wait", "job": j, "timeout": 60}));
            assert!(path.exists(), "{what}");
            continue;
        }
        let e = k.no("render", film(true));
        assert!(e.contains("not known to this version") && !path.exists(), "{what}: {e}");
        let j = k.ok("render", film(false))["job"].clone();
        let r = k.ok("job", json!({"op": "wait", "job": j, "timeout": 60}));
        println!("{what}: {}", r["warnings"]);
        assert!(path.exists() && r["warnings"].to_string().contains("from_next_year"), "{what}: {r}");
    }
}

// ------------------------------------------------------------------ paths
/// "~" is the home folder in every path that a command takes (nothing is written: the folders are not there).
#[test]
fn paths_begin_at_home() {
    let _home = Home::new();
    let k = empty("b42-home");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let home = home_dir().to_string_lossy().into_owned();
    let e = k.no("audio_process", json!({"op": "field_mix", "path": "~/b42 is not there/x.txt"}));
    assert!(e.contains(&format!("{home}/b42 is not there")), "{e}");
    let e = k.no("sound_library", json!({"op": "forget", "path": "~/b42 is not there"}));
    assert!(e.contains(&format!("'{home}/b42 is not there'")), "{e}");
    let e = k.no("sound_library", json!({"op": "tag", "paths": ["~/b42.wav"], "add": ["x"]}));
    assert!(e.contains(&format!("{home}/b42.wav")), "{e}");
    let r = k.ok("media_location", json!({"op": "map", "from": "/Volumes/Old", "to": "~/b42 is not there"}));
    assert_eq!(r["rules"][0]["to"], format!("{home}/b42 is not there"), "{r}");
    k.ok("media_location", json!({"op": "unmap", "from": "/Volumes/Old"}));
}
