//! Recordings put on one clock, multicam clips, switching by hand and by voice, external sound, alignment, takes: through the commands.
mod stage;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use stage::*;
use std::path::PathBuf;
use std::sync::Arc;

fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn fails(app: &App, tool: &str, a: Value) -> String {
    format!("{:#}", app.call(&Ctx::none(), tool, a).err().expect("it should fail"))
}
/// A project with the files, and their addresses in the same order.
fn project(files: &[PathBuf]) -> (Arc<App>, Vec<String>) {
    set_cache_dir(Some(dir().join("cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": files.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>()}));
    let p = app.engine.doc.snapshot();
    let ids = files.iter().map(|f| p.media.values().find(|m| m.path.ends_with(f.file_name().unwrap().to_str().unwrap())).map(|m| format!("media:{}", m.id)).unwrap()).collect();
    (app, ids)
}
fn timeline(app: &App) {
    call(app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
}
fn snapshot(app: &App) -> ProjectRef {
    app.engine.doc.snapshot()
}

#[test]
fn recordings_are_found_by_what_they_heard() {
    let (app, ids) = project(&sounds());
    let r = call(&app, "media_sync", json!({"op": "find", "ids": ids, "method": "waveform", "reference": ids[0]}));
    let truth = mics();
    let mut worst: f64 = 0.0;
    for (i, (name, m)) in truth.iter().enumerate() {
        let x = r["items"].as_array().unwrap().iter().find(|x| x["media"] == ids[i].as_str()).unwrap_or_else(|| panic!("{name} was not found: {r}"));
        assert!(x["confidence"].as_f64().unwrap() > 0.5, "{x}");
        // in the middle of what it recorded, where picture and sound meet
        let ppm = x["drift_ppm"].as_f64().unwrap_or(0.0);
        let mid = m.secs * 0.5;
        let at = x["at_s"].as_f64().unwrap() + mid * (1.0 + ppm * 1e-6);
        let want = m.start + mid * (1.0 + m.ppm * 1e-6);
        let e = (at - want) * 48000.0;
        worst = worst.max(e.abs());
        println!("sync {name}: {e:+.2} samples, drift {ppm:.2} of {} ppm, {}", m.ppm, x["evidence"]);
        assert!(e.abs() < 24.0, "{name}: {e} samples ({x})");
        if m.ppm != 0.0 {
            assert!((ppm - m.ppm).abs() < 2.0, "{x}");
        }
    }
    println!("sync: worst {worst:.2} samples");
    // another place
    assert_eq!(r["unmatched"][0]["media"], ids[4].as_str(), "{r}");
    assert!(r["offsets"][4].is_null());
    assert_eq!(snapshot(&app).media.len(), 5, "finding changes nothing");
}
#[test]
fn wind_and_distance() {
    let d = dir();
    let s = stage(21, 64);
    // gusts far above the voice on one side, and the sound takes 70 ms to the other microphone
    let near = Mic { start: 0.0, secs: 50.0, seed: 31, ..Default::default() };
    let windy = Mic { gain: [0.15, 0.15], start: 7.25, secs: 50.0, seed: 32, wind: 1.5, noise: 0.004, band: (120.0, 6000.0), ..Default::default() };
    let far = Mic { gain: [0.1, 0.1], start: 2.0 - 24.01 / 343.0, secs: 50.0, seed: 33, noise: 0.002, room: 0.4, ..Default::default() };
    let files: Vec<PathBuf> = [("near", near), ("windy", windy), ("far", far)]
        .iter()
        .map(|(n, m)| {
            let p = d.join(format!("w-{n}.wav"));
            if !p.exists() {
                wav(&p, &record(&s, m));
            }
            p
        })
        .collect();
    let (app, ids) = project(&files);
    let r = call(&app, "media_sync", json!({"op": "find", "ids": ids, "method": "waveform", "reference": ids[0], "distances": [0, 0, 24.01]}));
    let at = |i: usize| r["items"].as_array().unwrap().iter().find(|x| x["media"] == ids[i].as_str()).unwrap_or_else(|| panic!("{i}: {r}")).clone();
    let (w, f) = (at(1), at(2));
    println!("wind: {:+.3} ms {}; distance: {:+.3} ms {}", (w["at_s"].as_f64().unwrap() - 7.25) * 1e3, w["confidence"], (f["at_s"].as_f64().unwrap() - 2.0) * 1e3, f["confidence"]);
    assert!((w["at_s"].as_f64().unwrap() - 7.25).abs() < 0.001, "{w}");
    // it was seen at 2.0 s, the sound came later
    assert!((f["at_s"].as_f64().unwrap() - 2.0).abs() < 0.001, "{f}");
    assert_eq!(f["evidence"]["sound_delay_ms"], 70.0);
}
#[test]
fn timecode_marks_and_hand() {
    let Some(films) = films() else { return };
    let (app, ids) = project(&films);
    let r = call(&app, "media_sync", json!({"op": "find", "ids": ids, "method": "timecode", "reference": ids[0]}));
    for (i, (_, m)) in mics().iter().take(3).enumerate() {
        let x = r["items"].as_array().unwrap().iter().find(|x| x["media"] == ids[i].as_str()).unwrap();
        // timecode is as exact as its frames
        assert!((x["at_s"].as_f64().unwrap() - m.start).abs() <= 0.0201, "{x}");
        assert_eq!(x["at_s"].as_f64().unwrap(), ((m.start * 25.0).round()) / 25.0);
    }
    // waveform says what timecode cannot, and says by how much
    let w = call(&app, "media_sync", json!({"op": "find", "ids": ids, "method": "waveform", "reference": ids[0]}));
    let x = w["items"].as_array().unwrap().iter().find(|x| x["media"] == ids[1].as_str()).unwrap();
    let d = x["evidence"]["timecode_differs_ms"].as_f64().unwrap();
    assert!((d - ((mics()[1].1.start * 25.0).round() / 25.0 - mics()[1].1.start) * 1e3).abs() < 0.5, "{x}");
    call(&app, "media_set", json!({"op": "mark", "ids": [ids[0]], "in": "2"}));
    call(&app, "media_set", json!({"op": "mark", "ids": [ids[1]], "in": "5.48"}));
    let r = call(&app, "media_sync", json!({"op": "find", "ids": ids, "method": "in", "reference": ids[0]}));
    assert!((r["items"][1]["at_s"].as_f64().unwrap() + 3.48).abs() < 1e-6 && r["unmatched"][0]["media"] == ids[2].as_str(), "{r}");
    assert!(fails(&app, "media_sync", json!({"op": "find", "ids": ids, "method": "offset", "offsets": [0]})).contains("1 values for 3"));
}
#[test]
fn external_sound_goes_with_its_picture() {
    let Some(films) = films() else { return };
    let files: Vec<PathBuf> = films[..2].iter().cloned().chain(sounds().into_iter().skip(3)).collect();
    let (app, ids) = project(&files);
    timeline(&app);
    let r = call(&app, "media_sync", json!({"op": "attach", "ids": ids}));
    assert_eq!(r["items"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["unmatched"][0]["media"], ids[3].as_str(), "{r}");
    let o = call(&app, "place", json!({"source": {"media": ids[1], "in": "4", "out": "14"}}));
    let p = snapshot(&app);
    let q = p.active().unwrap();
    let clip = |v: &Value| q.clip(v.as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap()).unwrap().clone();
    let (v, a) = (clip(&o["video"][0]), clip(&o["audio"][0]));
    assert!(v.media != a.media && v.link == a.link && (v.start, v.dur) == (a.start, a.dur));
    // the same moment of the scene in both, at the head and at the end
    let m = mics();
    for t in [v.start, v.end() - Time(1)] {
        let seen = m[1].1.start + v.source_time(t).secs();
        let heard = m[3].1.start + a.source_time(t).secs() * (1.0 + m[3].1.ppm * 1e-6);
        let e = (seen - heard) * 48000.0;
        println!("external sound: {e:+.2} samples");
        assert!(e.abs() < 24.0, "{e}");
    }
    let before = call(&app, "media_sync", json!({"op": "list"}))["items"][0]["sound"][0]["at_s"].as_f64().unwrap();
    let n = call(&app, "media_sync", json!({"op": "nudge", "ids": [ids[0]], "by": "5ms"}));
    assert!((n["items"][0]["at_s"].as_f64().unwrap() - before - 0.005).abs() < 1e-9);
    call(&app, "media_sync", json!({"op": "detach", "ids": [ids[0], ids[1]]}));
    assert_eq!(call(&app, "media_sync", json!({"op": "list"}))["items"].as_array().unwrap().len(), 0);
}
/// A multicam clip of the three cameras and the recorder on a timeline: app, media, multicam timeline, picture clip.
fn cameras() -> Option<(Arc<App>, Vec<String>, String, String)> {
    let films = films()?;
    let files: Vec<PathBuf> = films.into_iter().chain([sounds()[3].clone()]).collect();
    let (app, ids) = project(&files);
    timeline(&app);
    let r = call(&app, "multicam", json!({"op": "create", "media": ids, "method": "waveform", "names": "file", "name": "Talk", "place": true, "bin": "Cameras"}));
    let (t, c) = (r["timeline"].as_str()?.to_string(), r["placed"]["video"][0].as_str()?.to_string());
    Some((app, ids, t, c))
}
#[test]
fn a_multicam_clip_by_sound() {
    let Some((app, ids, t, c)) = cameras() else { return };
    let i = call(&app, "multicam", json!({"op": "info", "timeline": t}));
    let names: Vec<&str> = i["angles"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["left", "right", "wide", "recorder"], "{i}");
    let m = mics();
    for k in 0..4 {
        let r = &i["angles"][k]["recordings"][0];
        assert_eq!(r["media"], ids[k].as_str());
        // the recorder began first: its time 0 is that of the multicam timeline, and its clock is the one that counts
        let want = (m[k].1.start - m[3].1.start) / (1.0 + m[3].1.ppm * 1e-6);
        let e = (r["at_s"].as_f64().unwrap() - want) * 48000.0;
        println!("angle {}: {e:+.2} samples", names[k]);
        assert!(e.abs() < 48.0, "{r}");
    }
    assert_eq!(i["sound_angle"], 3, "a recorder is there to be heard");
    let p = snapshot(&app);
    assert!(p.bins.iter().any(|b| b.name == "Cameras") && p.media.values().all(|m| m.bin != 0));
    // one step back, byte for byte
    let held = snapshot(&app);
    call(&app, "multicam", json!({"op": "switch", "clip": c, "cuts": [{"at": "8", "angle": "right"}, {"at": "12", "angle": 2}]}));
    let q = snapshot(&app).active().unwrap().clone();
    assert_eq!(q.video[0].clips.iter().map(|c| c.angle).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(q.audio[0].clips.len(), 1, "the recorder is heard throughout");
    call(&app, "history", json!({"op": "undo"}));
    assert_eq!(*snapshot(&app), *held);
    let e = fails(&app, "multicam", json!({"op": "switch", "clip": c, "at": "8", "angle": "top"}));
    assert!(e.contains("Angles: 0 left, 1 right, 2 wide, 3 recorder"), "{e}");
    // angles by number and name, and their rows
    call(&app, "multicam", json!({"op": "set", "timeline": t, "angle": "wide", "name": "Master", "enabled": false}));
    let i = call(&app, "multicam", json!({"op": "info", "clip": c}));
    assert!(i["angles"][2]["name"] == "Master" && i["angles"][2]["enabled"] == false, "{i}");
    // moved by half a frame and measured again: it goes back
    call(&app, "multicam", json!({"op": "set", "timeline": t, "angle": 1, "shift": 0.0173}));
    let r = call(&app, "multicam", json!({"op": "resync", "timeline": t, "method": "waveform"}));
    let back = r["moved"].as_array().unwrap().iter().find(|x| x["angle"] == 1).unwrap()["by_s"].as_f64().unwrap();
    assert!((back + 0.0173).abs() < 0.0005, "{r}");
}
#[test]
fn the_picture_follows_who_speaks() {
    let Some((app, _, t, c)) = cameras() else { return };
    let held = snapshot(&app);
    let a = json!({"op": "auto_switch", "clip": c, "rules": {"wide": ["wide"], "min_shot": 1.5, "reaction": 0}});
    // a look at it first: nothing changes
    let mut look = a.clone();
    look["dry_run"] = json!(true);
    let plan = call(&app, "multicam", look);
    assert!(plan["dry_run"] == true && *snapshot(&app) == *held);
    let r = call(&app, "multicam", a);
    assert_eq!(r["cuts"], plan["cuts"], "what was shown is what is done");
    let q = snapshot(&app).active().unwrap().clone();
    // labelled: where somebody speaks (the first half second of a turn is the cut's) that camera is shown
    let s = stage(5, SECS);
    let zero = -mics()[3].1.start;
    let (mut right, mut all) = (0, 0);
    for k in 0..((q.video[0].end().secs() * 10.0) as i64) {
        let at = k as f64 / 10.0;
        let scene = at - zero;
        let Some(turn) = s.turns.iter().find(|x| scene >= x.0 + 0.3 && scene < x.1) else { continue };
        let Some((_, x)) = q.video[0].at(Time::from_secs(at)) else { continue };
        // both cameras were running
        if scene < 3.3 || scene > 58.0 {
            continue;
        }
        all += 1;
        right += (x.angle as usize == turn.2) as usize;
    }
    println!("auto switch: {:.1} % of {all} tenths show who speaks, {} cuts; {}", right as f64 * 100.0 / all as f64, r["cuts"].as_array().unwrap().len(), r["voices"]);
    assert!(right as f64 / all as f64 >= 0.9, "{right} of {all}: {r}");
    for (x, y) in q.video[0].clips.iter().zip(q.video[0].clips.iter().skip(1)) {
        assert!(x.angle != y.angle && x.end() == y.start);
        assert!(x.dur.secs() >= 1.5 - 0.31, "{}", x.dur.secs());
    }
    // again, over what is there: the same
    let again = call(&app, "multicam", json!({"op": "auto_switch", "clip": format!("clip:{}", q.video[0].clips[2].id), "rules": {"wide": ["wide"], "min_shot": 1.5, "reaction": 0}}));
    assert_eq!(again["cuts"], plan["cuts"]);
    // sound after the picture, then flat
    call(&app, "multicam", json!({"op": "audio", "clip": c, "mode": "locked", "angle": "recorder"}));
    let before: Vec<(i64, Id)> = snapshot(&app).active().unwrap().video[0].clips.iter().map(|c| (c.start.0, c.angle as Id)).collect();
    let f = call(&app, "multicam", json!({"op": "flatten", "clips": ["track:V1"]}));
    let q = snapshot(&app).active().unwrap().clone();
    assert!(q.video[0].clips.iter().all(|c| c.kind == ClipKind::Media) && q.video[0].clips.len() >= before.len(), "{f}");
    assert!(q.audio[0].clips.iter().all(|c| c.kind == ClipKind::Media));
    let _ = t;
}
/// A compound clip of clips with grades, a transform, an effect, a fade and a transition looks as they did; it is opened and edited in place, and that
/// shows where it stands; it is renamed, graded itself, and comes apart into what it was.
#[test]
fn a_compound_of_graded_clips() {
    let app = App::new(Engine::new());
    timeline(&app);
    let put = |g: &str, at: &str, track: &str| {
        call(&app, "track", json!({"op": "add", "kind": "video"}));
        call(&app, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "4s"}, "mode": "overwrite", "at": at, "track": track}))["video"][0].as_str().unwrap().to_string()
    };
    let (a, b, c) = (put("gradient", "0", "V1"), put("smpte_bars", "4s", "V1"), put("gradient", "2s", "V2"));
    call(&app, "grade", json!({"op": "cdl_set", "clip": a, "slope": [1.3, 0.8, 0.6], "sat": 1.4}));
    call(&app, "grade", json!({"op": "cdl_set", "clip": c, "offset": [0.1, 0.0, -0.05], "sat": 0.2}));
    call(&app, "param_set", json!({"target": c, "values": {"zoom": [0.5, 0.5], "position": [40, -20], "opacity": 60}}));
    call(&app, "fade", json!({"op": "set", "clips": [b], "out": "1s"}));
    call(&app, "transition", json!({"op": "add", "edits": [format!("{b}.head")], "type": "cross_dissolve", "dur": "20f"}));
    let times = [0.4, 2.0, 2.52, 3.8, 4.0, 4.2, 5.0, 7.0, 7.6];
    let look = |app: &App| times.iter().map(|s| pixels(app, *s)).collect::<Vec<_>>();
    let (before, held) = (look(&app), snapshot(&app));
    for (x, y) in [(0, 1), (5, 6), (7, 8)] {
        assert!(before[x] != before[y], "there is something to see between {} and {} s", times[x], times[y]);
    }
    let o = call(&app, "compound", json!({"op": "create", "clips": [a, b, c], "name": "Opening"}));
    assert!(o["differs"].is_null(), "{o}");
    let same = |now: &[Vec<[f32; 4]>], what: &str| for ((x, y), s) in now.iter().zip(&before).zip(&times) {
        let far = x.iter().flatten().zip(y.iter().flatten()).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
        assert!(far < 1e-3, "{what}: {s} s differs by {far}");
    };
    same(&look(&app), "nested");
    let (outer, inner) = (o["clip"].as_str().unwrap().to_string(), o["timeline"].as_str().unwrap().to_string());
    let seq = |id: &str| snapshot(&app).seq(id.split(':').nth(1).unwrap().parse().unwrap()).unwrap().clone();
    let top = snapshot(&app).active_sequence;
    assert_eq!((seq(&inner).name.as_str(), snapshot(&app).active().unwrap().clip(outer[5..].parse().unwrap()).unwrap().name.as_str()), ("Opening", "Opening"));
    // opened: its clips have their grades; what is edited there is seen where it stands
    call(&app, "timeline", json!({"op": "activate", "timeline": inner}));
    assert_eq!(format!("timeline:{}", snapshot(&app).active_sequence), inner);
    let graded: Vec<Id> = seq(&inner).video.iter().flat_map(|t| &t.clips).filter(|c| c.grade.is_some()).map(|c| c.id).collect();
    assert_eq!(graded.len(), 2);
    let was = seq(&inner);
    let first = was.video[0].clips[0].id;
    call(&app, "grade", json!({"op": "cdl_set", "clip": format!("clip:{first}"), "sat": 0}));
    call(&app, "timeline", json!({"op": "activate", "timeline": format!("timeline:{top}")}));
    let x = colour(&app, 0.4);
    assert!((x[0] - x[2]).abs() < (0.5 * (before[0].iter().map(|p| p[0] - p[2]).sum::<f32>() / before[0].len() as f32)).abs(), "the edit inside shows outside: {x:?}");
    // (which timeline is open is a step too)
    while seq(&inner) != was {
        call(&app, "history", json!({"op": "undo"}));
    }
    if snapshot(&app).active_sequence != top {
        call(&app, "timeline", json!({"op": "activate", "timeline": format!("timeline:{top}")}));
    }
    same(&look(&app), "undone");
    // renamed, the clip and what it shows
    call(&app, "timeline", json!({"op": "rename", "timeline": inner, "name": "Titles"}));
    call(&app, "edit", json!({"op": "rename", "clips": [outer], "name": "Cold open"}));
    assert_eq!((seq(&inner).name.as_str(), snapshot(&app).active().unwrap().clip(outer[5..].parse().unwrap()).unwrap().name.as_str()), ("Titles", "Cold open"));
    same(&look(&app), "renamed");
    // a grade of its own lies over them, and goes
    call(&app, "grade", json!({"op": "cdl_set", "clip": outer, "sat": 0}));
    let x = colour(&app, 0.4);
    assert!((x[0] - x[2]).abs() < 0.02, "{x:?}");
    call(&app, "history", json!({"op": "undo"}));
    // apart: the same clips with their grades, and the same pictures
    call(&app, "compound", json!({"op": "decompose", "clip": outer}));
    same(&look(&app), "decomposed");
    let grades = |p: &Project| { let mut v: Vec<_> = p.active().unwrap().video.iter().flat_map(|t| &t.clips).map(|c| (c.start, c.name.clone(), c.grade.as_ref().map(|g| serde_json::to_string(&**g).unwrap().len()), c.fade_out)).collect(); v.sort(); v };
    assert_eq!(grades(&snapshot(&app)), grades(&held));
}
/// Mean colour of a frame.
fn colour(app: &App, secs: f64) -> [f32; 3] {
    let q = snapshot(app).active().unwrap().clone();
    let img = app.engine.render_frame(&q, Time::from_secs(secs), &pn_render::RenderOpts::new(64, 36)).unwrap();
    let n = img.px.len() as f32;
    img.px.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n])
}
fn pixels(app: &App, secs: f64) -> Vec<[f32; 4]> {
    let q = snapshot(app).active().unwrap().clone();
    app.engine.render_frame(&q, Time::from_secs(secs), &pn_render::RenderOpts::new(320, 180)).unwrap().px
}
#[test]
fn flattened_and_decomposed_look_the_same() {
    let Some((app, _, t, c)) = cameras() else { return };
    call(&app, "multicam", json!({"op": "switch", "clip": c, "cuts": [{"at": "9", "angle": 1}, {"at": "13", "angle": 2}, {"at": "17", "angle": 0}]}));
    // angles are who they say
    let strongest = |s: f64| { let x = colour(&app, s); (0..3).max_by(|a, b| x[*a].total_cmp(&x[*b])).unwrap() };
    assert_eq!([7.0, 10.0, 14.0, 18.0].map(strongest), [0, 1, 2, 0]);
    let times = [6.0, 8.96, 9.0, 10.52, 13.0, 16.96, 17.0, 20.0];
    let before: Vec<_> = times.iter().map(|s| pixels(&app, *s)).collect();
    call(&app, "multicam", json!({"op": "flatten", "clips": ["all"]}));
    for (s, b) in times.iter().zip(&before) {
        assert!(*b == pixels(&app, *s), "{s}: the flattened frame is another");
    }
    // a compound clip of it and back
    call(&app, "compound", json!({"op": "create", "clips": ["all"], "name": "All"}));
    for (s, b) in times.iter().zip(&before) {
        assert!(*b == pixels(&app, *s), "{s}: inside a compound clip the frame is another");
    }
    // a change inside is seen outside
    let inner = snapshot(&app).active().unwrap().video[0].clips[0].sequence;
    let first = snapshot(&app).seq(inner).unwrap().video[0].clips[0].id;
    call(&app, "edit", json!({"op": "disable", "clips": [format!("clip:{first}")], "timeline": format!("timeline:{inner}"), "linked": false}));
    assert!(pixels(&app, 6.0) != before[0]);
    call(&app, "history", json!({"op": "undo"}));
    call(&app, "compound", json!({"op": "decompose", "clip": "track:V1"}));
    for (s, b) in times.iter().zip(&before) {
        assert!(*b == pixels(&app, *s), "{s}: the decomposed frame is another");
    }
    let _ = t;
}
/// Flattened at another speed, backwards, along a ramp that goes back and forth over two angles: every frame is the one that the multicam clip showed.
#[test]
fn flattened_at_another_speed_it_looks_the_same() {
    let Some((app, ids, _, c)) = cameras() else { return };
    let held = snapshot(&app);
    let id: Id = c[5..].parse().unwrap();
    let times: Vec<f64> = (0..40).map(|k| k as f64 * 0.52).collect();
    for (what, set) in [
        ("half", vec![json!({"op": "set", "speed": 0.5})]),
        ("double", vec![json!({"op": "set", "speed": 2})]),
        ("backwards", vec![json!({"op": "set", "reverse": true})]),
        ("backwards, slower", vec![json!({"op": "set", "speed": 0.37, "reverse": true})]),
        ("a ramp", vec![json!({"op": "points", "points": [{"t": 0, "src": 1}, {"t": 4, "src": 9}, {"t": 8, "src": 5}, {"t": 14, "src": 12}]})]),
    ] {
        for angle in 0..3 {
            let mut args = vec![("multicam", json!({"op": "switch", "clip": c, "angle": angle, "cut": false}))];
            args.extend(set.iter().map(|v| {
                let mut v = v.clone();
                v["clip"] = json!(c);
                v["clips"] = json!([c]);
                v["ripple"] = json!(false);
                if v["op"] == "points" {
                    v.as_object_mut().unwrap().remove("clips");
                } else {
                    v.as_object_mut().unwrap().remove("clip");
                }
                ("speed", v)
            }));
            for (t, v) in args {
                call(&app, t, v);
            }
            let x = snapshot(&app).active().unwrap().clip(id).unwrap().clone();
            let at: Vec<f64> = times.iter().copied().filter(|t| *t + 0.04 < x.end().secs() && *t >= x.start.secs()).collect();
            assert!(at.len() > 8, "{what}");
            let before: Vec<_> = at.iter().map(|s| pixels(&app, *s)).collect();
            call(&app, "multicam", json!({"op": "flatten", "clips": [c]}));
            let q = snapshot(&app).active().unwrap().clone();
            assert!(q.video[0].clips.iter().all(|x| x.kind == ClipKind::Media && ids.contains(&format!("media:{}", x.media))), "{what}");
            let off: Vec<f64> = at.iter().zip(&before).filter(|(s, b)| **b != pixels(&app, **s)).map(|x| *x.0).collect();
            assert!(off.is_empty(), "{what}, angle {angle}: other frames at {off:?}");
            while *snapshot(&app) != *held {
                call(&app, "history", json!({"op": "undo"}));
            }
        }
    }
    // keyframes of a recording count in the time inside: told, nothing changed
    let t = snapshot(&app).active().unwrap().clip(id).unwrap().sequence;
    let inside = snapshot(&app).seq(t).unwrap().video[0].clips[0].id;
    call(&app, "keyframe", json!({"op": "add", "target": format!("clip:{inside}"), "param": "opacity", "at": "1", "value": 50, "timeline": format!("timeline:{t}")}));
    call(&app, "keyframe", json!({"op": "add", "target": format!("clip:{inside}"), "param": "opacity", "at": "3", "value": 100, "timeline": format!("timeline:{t}")}));
    call(&app, "speed", json!({"op": "set", "clips": [c], "speed": 2, "ripple": false}));
    let held = snapshot(&app);
    let e = fails(&app, "multicam", json!({"op": "flatten", "clips": [c]}));
    assert!(e.contains("has keyframes and") && *snapshot(&app) == *held, "{e}");
}
/// Another order, another place in time: clips go on showing the angle they showed, and what they show is where it belongs.
#[test]
fn angles_are_put_in_order_and_into_sync() {
    let Some((app, ids, t, c)) = cameras() else { return };
    call(&app, "multicam", json!({"op": "switch", "clip": c, "cuts": [{"at": "9", "angle": 1}, {"at": "13", "angle": 2}]}));
    let times = [6.0, 10.0, 14.0];
    let before: Vec<_> = times.iter().map(|s| pixels(&app, *s)).collect();
    let o = call(&app, "multicam", json!({"op": "set", "timeline": t, "angle": 0, "to": 2}));
    assert_eq!(o["angles"].as_array().unwrap().iter().take(3).map(|a| a["name"].as_str().unwrap()).collect::<Vec<_>>(), ["right", "wide", "left"], "{o}");
    assert_eq!(snapshot(&app).active().unwrap().video[0].clips.iter().map(|c| c.angle).collect::<Vec<_>>(), [2, 0, 1]);
    for (s, b) in times.iter().zip(&before) {
        assert!(*b == pixels(&app, *s), "{s}: another angle");
    }
    // its sound goes with it
    let inside = snapshot(&app).sequences[&t[9..].parse::<Id>().unwrap()].clone();
    for i in 0..3 {
        assert_eq!(inside.video[i].clips[0].media, inside.audio[i].clips[0].media, "angle {i}");
    }
    // later by ten frames: what was seen at a time is seen ten frames later
    call(&app, "multicam", json!({"op": "set", "timeline": t, "angle": "right", "shift": 0.4}));
    assert!(pixels(&app, 10.4) == before[1] && pixels(&app, 10.0) != before[1]);
    assert!(pixels(&app, 6.0) == before[0] && pixels(&app, 14.0) == before[2], "the others stay");
    let _ = ids;
}
#[test]
fn grades_of_angles_and_of_cuts_are_shown() {
    let Some((app, _, t, c)) = cameras() else { return };
    let p = snapshot(&app);
    let inner: Id = t.strip_prefix("timeline:").unwrap().parse().unwrap();
    let angle0 = p.seq(inner).unwrap().video[0].clips[0].id;
    call(&app, "multicam", json!({"op": "switch", "clip": c, "cuts": [{"at": "9", "angle": 1}, {"at": "13", "angle": 0}]}));
    let plain = [7.0, 10.0, 14.0].map(|s| colour(&app, s));
    // the angle: all its cuts
    call(&app, "grade", json!({"op": "cdl_set", "timeline": t, "clip": format!("clip:{angle0}"), "sat": 0}));
    let of_angle = [7.0, 10.0, 14.0].map(|s| colour(&app, s));
    let grey = |x: [f32; 3]| (x[0] - x[2]).abs() < 0.02;
    assert!(grey(of_angle[0]) && grey(of_angle[2]) && of_angle[1] == plain[1], "{of_angle:?}");
    // a grade of the clip lies over that of its angle, exactly as it does on a compound clip of the same picture
    let cdl = |clip: &str| call(&app, "grade", json!({"op": "cdl_set", "clip": clip, "slope": [1.2, 0.9, 0.7], "sat": 1}));
    cdl(&c);
    let over = colour(&app, 7.0);
    assert!((over[0] - over[2]).abs() > 0.05, "grey, and then tinted: {over:?}");
    let before = pixels(&app, 7.0);
    let id: Id = c[5..].parse().unwrap();
    let held = snapshot(&app);
    let sid = held.active_sequence;
    app.engine
        .doc
        .edit("as a compound clip", "", |p| {
            // the angles above are hidden: what a compound clip shows is angle 0
            for t in &mut p.seq_mut(inner)?.video[1..] {
                Arc::make_mut(t).muted = true;
            }
            p.clip_mut(sid, id)?.kind = ClipKind::Compound;
            Ok(())
        })
        .unwrap();
    assert!(before == pixels(&app, 7.0), "a multicam clip is graded as it always was");
    call(&app, "history", json!({"op": "undo"}));
    assert_eq!(*snapshot(&app), *held);
    // the angle's alone: the own one is kept
    call(&app, "multicam", json!({"op": "grade", "clip": c, "per": "angle"}));
    assert_eq!(colour(&app, 7.0), of_angle[0]);
    call(&app, "multicam", json!({"op": "grade", "clip": c, "per": "over"}));
    assert_eq!((colour(&app, 7.0), &*snapshot(&app)), (over, &*held), "back and forth loses nothing");
    // in place of the angle's: graded where the recording is, the angle's is not seen
    call(&app, "multicam", json!({"op": "grade", "clip": c, "per": "replace"}));
    call(&app, "grade", json!({"op": "cdl_set", "clip": c, "slope": [1, 1, 1], "sat": 1}));
    let own = [7.0, 10.0, 14.0].map(|s| colour(&app, s));
    assert!(!grey(own[0]) && own[2] == of_angle[2], "{own:?}");
    for k in 0..3 {
        assert!((own[0][k] - plain[0][k]).abs() < 0.004, "graded where the recording is: {own:?} {plain:?}");
    }
    let held = snapshot(&app);
    call(&app, "multicam", json!({"op": "grade", "clip": c, "per": "angle"}));
    assert_eq!(colour(&app, 7.0), of_angle[0]);
    call(&app, "multicam", json!({"op": "grade", "clip": c, "per": "replace"}));
    assert_eq!((colour(&app, 7.0), &*snapshot(&app)), (own[0], &*held));
    // a first grade in the angle's place starts as a copy of it
    let last = held.active().unwrap().video[0].clips[2].id;
    call(&app, "multicam", json!({"op": "grade", "clip": format!("clip:{last}"), "per": "replace"}));
    assert_eq!(colour(&app, 14.0), of_angle[2]);
    // saved and opened again, and through OTIO
    let d = dir().join(format!("round-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("g.pounce");
    call(&app, "project", json!({"op": "save_as", "path": file.to_string_lossy()}));
    let want: Vec<(AngleGrade, bool)> = snapshot(&app).active().unwrap().video[0].clips.iter().map(|c| (c.angle_grade, c.grade_off)).collect();
    assert_eq!(want, [(AngleGrade::Replace, false), (AngleGrade::Over, false), (AngleGrade::Replace, false)]);
    let again = App::new(Engine::new());
    call(&again, "project", json!({"op": "open", "path": file.to_string_lossy()}));
    assert_eq!(snapshot(&again).sequences, snapshot(&app).sequences);
    assert_eq!(colour(&again, 7.0), own[0]);
    let otio = d.join("g.otio");
    call(&app, "interchange", json!({"op": "export", "format": "otio", "path": otio.to_string_lossy()}));
    call(&again, "interchange", json!({"op": "import", "path": otio.to_string_lossy()}));
    let p = snapshot(&again);
    let q = p.sequences.values().filter(|q| !q.multicam && q.video.first().is_some_and(|t| t.clips.len() == 3)).max_by_key(|q| q.id).unwrap().clone();
    assert!(q.video[0].clips.iter().all(|c| c.kind == ClipKind::Multicam));
    assert_eq!(q.video[0].clips.iter().map(|c| (c.angle_grade, c.grade_off)).collect::<Vec<_>>(), want, "through OTIO");
    std::fs::remove_dir_all(&d).ok();
}
#[test]
fn clips_are_brought_into_sync() {
    let files = sounds();
    let (app, ids) = project(&files);
    timeline(&app);
    call(&app, "track", json!({"op": "add", "kind": "audio"}));
    call(&app, "track", json!({"op": "add", "kind": "audio"}));
    let put = |i: usize, at: &str, track: &str, src: (&str, &str)| {
        call(&app, "place", json!({"source": {"media": ids[i], "in": src.0, "out": src.1}, "mode": "overwrite", "at": at, "audio_track": track}))["audio"][0].as_str().unwrap().to_string()
    };
    let a = put(0, "10", "A1", ("2", "40"));
    let b = put(1, "70", "A2", ("3", "30"));
    let x = put(4, "30", "A4", ("0", "20"));
    let w = put(2, "90", "A3", ("5", "35"));
    let held = snapshot(&app);
    let r = call(&app, "media_sync", json!({"op": "align", "clips": [a, b, x, w], "reference": a, "method": "waveform"}));
    assert_eq!(r["left"][0]["clip"], x.as_str(), "unrelated sound stays: {r}");
    let m = mics();
    let find = |s: &str| snapshot(&app).active().unwrap().clip(s[5..].parse().unwrap()).unwrap().clone();
    let ref_ = find(&a);
    for (id, k) in [(&b, 1), (&w, 2)] {
        let c = find(id);
        let scene = |c: &Clip, k: usize, t: Time| m[k].1.start + c.source_time(t).secs();
        let t = c.start.max(ref_.start);
        let e = (scene(&c, k, t) - scene(&ref_, 0, t)) * 48000.0;
        println!("align: {e:+.2} samples");
        assert!(e.abs() < 24.0, "{e}");
        assert_eq!(snapshot(&app).active().unwrap().rate.snap(c.start), c.start, "on the frame grid");
    }
    assert_eq!(*find(&x), **held.active().unwrap().clip(x[5..].parse().unwrap()).unwrap());
    call(&app, "history", json!({"op": "undo"}));
    assert_eq!(*snapshot(&app), *held);
    // slipping: the clips stay
    call(&app, "edit", json!({"op": "move", "clips": [b], "to": "20"}));
    call(&app, "media_sync", json!({"op": "align", "clips": [a, b], "method": "waveform", "mode": "slip"}));
    let c = find(&b);
    assert_eq!(c.start, Time::SECOND * 20);
    let e = (m[1].1.start + c.src_in.secs() - (m[0].1.start + find(&a).source_time(c.start).secs())) * 48000.0;
    assert!(e.abs() < 24.0, "{e}");
}
/// A recording that is known by its description alone: where it lies, its camera, its timecode in seconds (None: it has none).
fn described(p: &mut Project, path: &str, camera: &str, at: Option<f64>, secs: f64) -> Id {
    let rate = FrameRate::new(25, 1);
    let dur = Time::from_secs(secs);
    let info = MediaInfo {
        duration: dur,
        video: vec![VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate, frames: rate.to_frame(dur), duration: dur, ..Default::default() }],
        audio: vec![AudioStream { sample_rate: 48000, channels: 1, duration: dur, ..Default::default() }],
        start_tc: at.map(|t| rate.to_frame(Time::from_secs(36000.0 + t))),
        tc_rate: Some(rate),
        meta: if camera.is_empty() { Default::default() } else { [("camera.model".to_string(), camera.to_string())].into() },
        ..Default::default()
    };
    p.add_media(MediaItem { name: path.rsplit('/').next().unwrap().into(), path: path.into(), info, offline: true, ..Default::default() })
}
/// Clips go where their timecode says, beside the clip that is chosen, by moving or by slipping; what has none stays and is named with its reason.
#[test]
fn clips_are_brought_into_sync_by_timecode() {
    let app = App::new(Engine::new());
    let begin = [0.0, 3.28, -12.0];
    let mut ids = vec![];
    app.engine.doc.edit("media", "", |p| {
        ids = begin.iter().map(|t| Some(*t)).chain([None]).enumerate().map(|(i, t)| format!("media:{}", described(p, &format!("/c/C{i}.mov"), "ZF", t, 120.0))).collect();
        Ok(())
    }).unwrap();
    timeline(&app);
    let mut v = vec![];
    for (i, (src, at)) in [(("5", "45"), "100"), (("2", "30"), "300"), (("20", "80"), "500"), (("0", "20"), "700")].into_iter().enumerate() {
        if i > 0 {
            call(&app, "track", json!({"op": "add", "kind": "video"}));
            call(&app, "track", json!({"op": "add", "kind": "audio"}));
        }
        let o = call(&app, "place", json!({"source": {"media": ids[i], "in": src.0, "out": src.1}, "mode": "overwrite", "at": at, "track": format!("V{}", i + 1), "audio_track": format!("A{}", i + 1)}));
        v.push((o["video"][0].as_str().unwrap().to_string(), o["audio"][0].as_str().unwrap().to_string()));
    }
    let held = snapshot(&app);
    let find = |p: &Project, s: &str| p.active().unwrap().clip(s[5..].parse().unwrap()).unwrap().clone();
    // how far the clock of a recording is from the timeline
    let clock = |p: &Project, i: usize, c: &str| { let c = find(p, c); begin[i] + c.src_in.secs() - c.start.secs() };
    for (mode, reference) in [("move", 0usize), ("move", 2), ("slip", 1)] {
        // a slip is for what is nearly in sync: there has to be media for it
        if mode == "slip" {
            call(&app, "edit", json!({"op": "move", "clips": [v[1].0], "to": "101"}));
            call(&app, "edit", json!({"op": "move", "clips": [v[2].0], "to": "104"}));
        }
        let held = snapshot(&app);
        let list: Vec<&String> = [1, 0, 2, 3].iter().map(|i: &usize| &v[*i].0).collect();
        let r = call(&app, "media_sync", json!({"op": "align", "clips": list, "reference": v[reference].0, "method": "timecode", "mode": mode}));
        let now = snapshot(&app);
        for i in 0..3 {
            for c in [&v[i].0, &v[i].1] {
                assert!((clock(&now, i, c) - clock(&now, reference, &v[reference].0)).abs() <= 0.0201, "{mode} {i} {c}: {r}");
                // one that moves keeps what it shows, one that slips where it is
                let (a, b) = (find(&held, c), find(&now, c));
                assert!(if mode == "move" { (a.src_in, a.dur) == (b.src_in, b.dur) } else { (a.start, a.dur) == (b.start, b.dur) }, "{mode} {c}");
            }
            // the report: how far, how sure, how
            let row = r["aligned"].as_array().unwrap().iter().find(|x| x["clip"] == v[i].0.as_str());
            if i == reference {
                assert!(row.is_none() && find(&held, &v[i].0) == find(&now, &v[i].0), "{r}");
                continue;
            }
            let row = row.unwrap_or_else(|| panic!("{r}"));
            let by = clock(&held, i, &v[i].0) - clock(&held, reference, &v[reference].0);
            assert!((row["by_s"].as_f64().unwrap() - by).abs() <= 0.0201 && row["confidence"].as_f64().unwrap() > 0.5 && row["method"] == "timecode", "{by} {row}");
        }
        assert_eq!((r["reference"].as_str(), r["left"].as_array().unwrap().len(), r["left"][0]["clip"].as_str()), (Some(v[reference].0.as_str()), 1, Some(v[3].0.as_str())), "{r}");
        assert!(!r["left"][0]["why"].as_str().unwrap().is_empty(), "{r}");
        assert_eq!(*find(&now, &v[3].0), *find(&held, &v[3].0));
        call(&app, "history", json!({"op": "undo"}));
        assert_eq!(*snapshot(&app), *held);
    }
    // the first of them, when none is chosen
    let r = call(&app, "media_sync", json!({"op": "align", "clips": [v[2].0, v[1].0], "method": "timecode"}));
    assert_eq!((r["reference"].as_str(), r["aligned"].as_array().unwrap().len()), (Some(v[2].0.as_str()), 1), "{r}");
    let held = snapshot(&app);
    let e = fails(&app, "media_sync", json!({"op": "align", "clips": [v[0].0, v[3].0], "method": "timecode"}));
    assert!(e.contains("nothing matches") && *snapshot(&app) == *held, "{e}");
}
/// What keeps groups apart besides time: the camera's name, the scene, the folder, the bin; who says none of it is listed with the reason.
#[test]
fn groups_are_kept_apart_by_what_is_asked() {
    let app = App::new(Engine::new());
    let mut ids: Vec<String> = vec![];
    let mut bins = vec![];
    app.engine.doc.edit("media", "", |p| {
        // four recordings of one minute, two units; a fifth that says nothing of itself but its time
        for (path, camera, scene) in [("/one/a.mov", "A7RV", "12A"), ("/one/b.mov", "ZF", "12A"), ("/two/c.mov", "A7RV", "12B"), ("/two/d.mov", "ZF", "12B"), ("/two/e.mov", "", "")] {
            let id = described(p, path, camera, Some(ids.len() as f64), 60.0);
            if !scene.is_empty() {
                Arc::make_mut(p.media.get_mut(&id).unwrap()).info.meta.insert("scene".into(), scene.into());
            }
            ids.push(format!("media:{id}"));
        }
        Ok(())
    }).unwrap();
    // what a person wrote counts, not what the file says
    call(&app, "media_set", json!({"op": "set", "ids": [ids[1]], "values": {"meta": {"scene": "12B", "camera": "A7RV"}}}));
    call(&app, "media_set", json!({"op": "set", "ids": [ids[2]], "values": {"meta": {"scene": "12A", "camera": "ZF"}}}));
    for n in ["first", "second"] {
        bins.push(call(&app, "media_set", json!({"op": "bin_create", "name": n}))["bin"].clone());
    }
    call(&app, "media_set", json!({"op": "bin_move", "ids": [ids[0], ids[3]], "bin": bins[0]}));
    call(&app, "media_set", json!({"op": "bin_move", "ids": [ids[1], ids[2], ids[4]], "bin": bins[1]}));
    let held = snapshot(&app);
    let of = |v: &[usize]| v.iter().map(|i| ids[*i].clone()).collect::<Vec<String>>();
    for (by, want, alone, why) in [
        ("overlap", vec![of(&[0, 1, 2, 3, 4])], of(&[]), ""),
        ("camera", vec![of(&[0, 1]), of(&[2, 3])], of(&[4]), "it names no camera"),
        ("scene", vec![of(&[0, 2]), of(&[1, 3])], of(&[4]), "it says no scene"),
        ("folder", vec![of(&[0, 1]), of(&[2, 3, 4])], of(&[]), ""),
        ("bin", vec![of(&[0, 3]), of(&[1, 2, 4])], of(&[]), ""),
    ] {
        let r = call(&app, "multicam", json!({"op": "auto_group", "by": by}));
        let mut got: Vec<Vec<String>> = r["groups"].as_array().unwrap().iter().map(|g| {
            let mut v: Vec<String> = g["angles"].as_array().unwrap().iter().flat_map(|a| a["media"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string())).collect();
            v.sort_by_key(|s| s[6..].parse::<u64>().unwrap());
            v
        }).collect();
        got.sort();
        let mut want = want;
        want.sort();
        assert_eq!(got, want, "{by}: {r}");
        let un: Vec<(String, String)> = r["ungrouped"].as_array().unwrap().iter().map(|u| (u["media"].as_str().unwrap().into(), u["why"].as_str().unwrap().into())).collect();
        assert_eq!(un, alone.iter().map(|a| (a.clone(), why.to_string())).collect::<Vec<_>>(), "{by}: {r}");
        // each is made, in one step
        let p = snapshot(&app);
        assert_eq!(p.sequences.values().filter(|q| q.multicam).count(), want.len(), "{by}");
        call(&app, "history", json!({"op": "undo"}));
        assert_eq!(*snapshot(&app), *held);
    }
    // not enough of them
    let r = call(&app, "multicam", json!({"op": "auto_group", "by": "camera", "min": 3}));
    assert_eq!((r["groups"].as_array().unwrap().len(), r["ungrouped"].as_array().unwrap().len()), (0, 5), "{r}");
    assert!(r["ungrouped"].as_array().unwrap().iter().filter(|u| u["why"] == "nothing else was recorded at the same time").count() == 4, "{r}");
}
/// Whatever is switched, at whatever time, picture and sound show of every moment what was recorded at that moment: only the angle changes, of what was
/// asked for, from there to the next cut; every step goes back to the byte.
#[test]
fn switching_keeps_sync() {
    let app = App::new(Engine::new());
    let mut ids = vec![];
    app.engine.doc.edit("media", "", |p| {
        ids = [0.0, 2.2, -1.0, 4.0].iter().enumerate().map(|(i, t)| format!("media:{}", described(p, &format!("/c/{i}.mov"), ["A7RV", "ZF", "Pocket 4", "Mini 4 Pro"][i], Some(*t), 60.0))).collect();
        Ok(())
    }).unwrap();
    timeline(&app);
    call(&app, "multicam", json!({"op": "create", "media": ids, "method": "timecode", "place": true}));
    let rate = FrameRate::new(25, 1);
    let first = snapshot(&app);
    let q = first.active().unwrap().clone();
    assert!(q.video[0].clips.len() == 1 && q.audio[0].clips.len() == 1, "{} {}", q.video[0].clips.len(), q.audio[0].clips.len());
    let whole = q.video[0].clips[0].clone();
    let n = rate.to_frame(whole.dur);
    // of every frame: the moment that is shown and heard, and the angles
    type Frame = (Time, u32, Time, u32);
    let frames = |p: &Project| -> Vec<Frame> {
        let q = p.active().unwrap();
        (0..n).map(|i| {
            let t = whole.start + rate.from_frame(i);
            let at = |k: &Track| k.clips.iter().find(|c| c.contains(t)).map(|c| (c.source_time(t), c.angle)).unwrap_or_else(|| panic!("nothing at frame {i}"));
            let (v, a) = (at(&q.video[0]), at(&q.audio[0]));
            (v.0, v.1, a.0, a.1)
        }).collect()
    };
    let begun = frames(&first);
    let mut x = 88172645463325252u64;
    let mut next = |k: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % k };
    let (mut changed, mut steps) = (0, 0);
    for _ in 0..120 {
        let before = snapshot(&app);
        let was = frames(&before);
        let i = next(n as u64) as i64;
        let (angle, av) = (next(4) as u32, ["video", "audio", "both"][next(3) as usize]);
        let q = before.active().unwrap();
        let t = whole.start + rate.from_frame(i);
        // up to the next cut: the picture to its own, the sound to its own
        let until = |k: &Track| { let c = k.clips.iter().find(|c| c.contains(t)).unwrap(); (c.id, rate.to_frame(c.end() - whole.start)) };
        let (pic, snd) = (until(&q.video[0]), until(&q.audio[0]));
        let c = if av == "audio" { snd.0 } else { pic.0 };
        // silence is never what following the picture means: the sound goes along to an angle that was recording then
        let (then, begun_at) = (begun[i as usize].2.secs(), [1.0, 3.2, 0.0, 5.0][angle as usize]);
        let heard = av == "audio" || (begun_at..begun_at + 60.0).contains(&then);
        call(&app, "multicam", json!({"op": "switch", "clip": format!("clip:{c}"), "angle": angle, "at": format!("{}f", rate.to_frame(t)), "av": av}));
        let now = frames(&snapshot(&app));
        for (k, (a, b)) in was.iter().zip(&now).enumerate() {
            let k = k as i64;
            assert_eq!((b.0, b.2), (begun[k as usize].0, begun[k as usize].2), "frame {k}: another moment");
            let want = (if av != "audio" && (i..pic.1).contains(&k) { angle } else { a.1 }, if av != "video" && heard && (i..snd.1).contains(&k) { angle } else { a.3 });
            let clips = |k: &Track| k.clips.iter().map(|c| (rate.to_frame(c.start - whole.start), rate.to_frame(c.end() - whole.start), c.angle, c.link)).collect::<Vec<_>>();
            assert_eq!((b.1, b.3), want, "frame {k}: {av} to {angle} from {i} to {} and {}: {:?} {:?}", pic.1, snd.1, clips(&q.video[0]), clips(&q.audio[0]));
        }
        if *snapshot(&app) != *before {
            changed += 1;
            steps += 1;
            let after = snapshot(&app);
            call(&app, "history", json!({"op": "undo"}));
            assert_eq!(*snapshot(&app), *before, "undo of {av} at {i}");
            call(&app, "history", json!({"op": "redo"}));
            assert_eq!(*snapshot(&app), *after);
        }
    }
    assert!(changed > 80, "{changed}");
    for _ in 0..steps {
        call(&app, "history", json!({"op": "undo"}));
    }
    assert_eq!(*snapshot(&app), *first);
}
#[test]
fn recordings_group_themselves() {
    // 60 recordings of 12 scenes: 2 to 4 cameras each, some stopping in between, six by themselves
    let app = App::new(Engine::new());
    let rate = FrameRate::new(25, 1);
    let mut want: Vec<Vec<String>> = vec![];
    let mut alone = vec![];
    app.engine
        .doc
        .edit("media", "", |p| {
            let add = |p: &mut Project, cam: &str, at: f64, secs: f64| {
                let dur = Time::from_secs(secs);
                let info = MediaInfo {
                    duration: dur,
                    video: vec![VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate, frames: rate.to_frame(dur), duration: dur, ..Default::default() }],
                    audio: vec![AudioStream { sample_rate: 48000, channels: 1, duration: dur, ..Default::default() }],
                    start_tc: Some(rate.to_frame(Time::from_secs(36000.0 + at))),
                    tc_rate: Some(rate),
                    meta: [("camera.model".to_string(), cam.to_string())].into(),
                    ..Default::default()
                };
                let n = p.media.len() + 1;
                format!("media:{}", p.add_media(MediaItem { name: format!("C{n:03}.mov"), path: format!("/c/C{n:03}.mov"), info, ..Default::default() }))
            };
            for k in 0..13 {
                let t = k as f64 * 100.0;
                let mut g = vec![add(p, "A7RV", t, 40.0), add(p, "ZF", t + 3.0, 50.0)];
                if k % 2 == 0 {
                    // two parts of one camera
                    g.push(add(p, "Pocket 4", t + 1.0, 10.0));
                    g.push(add(p, "Pocket 4", t + 20.0, 15.0));
                }
                if k % 3 == 0 {
                    g.push(add(p, "A7RV", t + 2.0, 20.0));
                }
                if k % 4 == 0 {
                    g.push(add(p, "Mini 4 Pro", t + 45.0, 10.0));
                }
                want.push(g);
            }
            while p.media.len() < 60 {
                let t = 5000.0 + 100.0 * p.media.len() as f64;
                alone.push(add(p, "ZF", t, 30.0));
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(snapshot(&app).media.len(), 60);
    let r = call(&app, "multicam", json!({"op": "auto_group", "dry_run": true}));
    let got: Vec<Vec<String>> = r["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let mut v: Vec<String> = g["angles"].as_array().unwrap().iter().flat_map(|a| a["media"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string())).collect();
            v.sort_by_key(|s| s[6..].parse::<u64>().unwrap());
            v
        })
        .collect();
    assert_eq!(got, want, "{r}");
    let un: Vec<&str> = r["ungrouped"].as_array().unwrap().iter().map(|u| u["media"].as_str().unwrap()).collect();
    assert_eq!(un, alone);
    assert_eq!(snapshot(&app).sequences.len(), 0, "a rehearsal");
    let r = call(&app, "multicam", json!({"op": "auto_group"}));
    let p = snapshot(&app);
    assert_eq!((p.sequences.len(), r["groups"].as_array().unwrap().len()), (13, 13));
    // the two parts are one angle, the second camera of a kind another
    let first = &r["groups"][0]["angles"];
    assert_eq!(first.as_array().unwrap().iter().map(|a| a["media"].as_array().unwrap().len()).collect::<Vec<_>>(), [1, 2, 1, 1, 1], "{first}");
    assert!(first.as_array().unwrap().iter().any(|a| a["name"] == "A7RV 2"), "{first}");
}
#[test]
fn takes_and_trimming_while_playing() {
    let files = sounds();
    let (app, ids) = project(&files);
    timeline(&app);
    for i in 0..3 {
        call(&app, "place", json!({"source": {"media": ids[i], "in": "10", "out": "20"}}));
    }
    let q = snapshot(&app).active().unwrap().clone();
    let c: Vec<String> = q.audio[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    let held = snapshot(&app);
    let r = call(&app, "take", json!({"op": "add", "clip": c[1], "media": [ids[3], ids[0]], "in": "5"}));
    assert_eq!(r["takes"].as_array().unwrap().len(), 3);
    call(&app, "take", json!({"op": "next", "clips": [c[1]]}));
    let now = snapshot(&app).active().unwrap().clip(q.audio[0].clips[1].id).unwrap().clone();
    assert_eq!((format!("media:{}", now.media), now.dur), (ids[3].clone(), q.audio[0].clips[1].dur));
    call(&app, "take", json!({"op": "rate", "clip": c[1], "rating": 5, "note": "this one"}));
    call(&app, "take", json!({"op": "previous", "clips": [c[1]]}));
    assert_eq!(call(&app, "take", json!({"op": "list", "clip": c[1]}))["clips"][0]["takes"][1]["rating"], 5);
    call(&app, "take", json!({"op": "finalise", "clip": c[1]}));
    assert_eq!(*snapshot(&app).active().unwrap().audio[0], *held.active().unwrap().audio[0], "as if there had been no takes");
    // stopped at t: the edge has moved by exactly that
    let r = call(&app, "trim", json!({"op": "dynamic", "clip": c[1], "edge": "head", "mode": "roll", "rate": 2, "seconds": 0.48}));
    assert_eq!(r["delta"]["f"], 24);
    let s = snapshot(&app).active().unwrap().clone();
    assert_eq!(s.rate.to_frame(s.audio[0].clips[1].start), 250 + 24);
    let r = call(&app, "trim", json!({"op": "dynamic", "clip": c[1], "edge": "head", "mode": "roll", "to": "10"}));
    assert_eq!((r["delta_s"].as_f64().unwrap(), r["stopped_at"]["f"].as_i64().unwrap()), (-0.96, 250));
    // two edges by what both can give
    let r = call(&app, "trim", json!({"op": "dynamic", "edits": [{"clip": c[0], "edge": "tail"}, {"clip": c[2], "edge": "head"}], "mode": "resize", "delta": "-12f"}));
    assert!(r["delta_s"].as_f64().unwrap() <= 0.0, "{r}");
}
/// The main output of a stretch of the active timeline, mono.
fn mix(app: &App, from: f64, secs: f64) -> Vec<f32> {
    let p = snapshot(app);
    let q = p.active().unwrap().clone();
    let mut m = pn_audio::Mixer::new(48000);
    let o = pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() };
    let (mut at, n) = ((from * 48000.0) as i64, (secs * 48000.0) as i64);
    let end = at + n;
    let mut out = vec![];
    while at < end {
        let n = (end - at).min(48000);
        let mut buf = vec![0f32; n as usize * 2];
        m.render(&p, &q, at, &mut buf, &*app.engine.sound.assets, &o);
        assert!(m.take_fault().is_none());
        out.extend(buf.chunks_exact(2).map(|x| (x[0] + x[1]) * 0.5));
        at += n;
    }
    out
}
/// Which of the three tones are heard.
fn heard(app: &App, from: f64) -> Vec<u32> {
    let x = mix(app, from, 0.5);
    [500u32, 1000, 2000]
        .into_iter()
        .filter(|f| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, v) in x.iter().enumerate() {
                let a = std::f64::consts::TAU * *f as f64 * i as f64 / 48000.0;
                re += *v as f64 * a.cos();
                im += *v as f64 * a.sin();
            }
            2.0 * (re * re + im * im).sqrt() / x.len() as f64 > 0.01
        })
        .collect()
}
#[test]
fn what_is_heard_of_the_angles() {
    let Some(films) = tones() else { return };
    let (app, ids) = project(&films);
    timeline(&app);
    let r = call(&app, "multicam", json!({"op": "create", "media": ids, "method": "start", "names": "file", "place": true, "sound": "locked", "sound_angle": 1}));
    let c = r["placed"]["video"][0].as_str().unwrap().to_string();
    let t = r["timeline"].as_str().unwrap().to_string();
    let cuts = json!({"op": "switch", "clip": c, "cuts": [{"at": "4", "angle": 1}, {"at": "8", "angle": 2}]});
    call(&app, "multicam", cuts.clone());
    let table = |app: &App| [1.0, 5.0, 9.0].map(|s| heard(app, s));
    // one angle all the time, whatever is seen
    assert_eq!(table(&app), [[1000], [1000], [1000]]);
    // what is seen
    call(&app, "multicam", json!({"op": "audio", "clips": ["track:V1"], "mode": "follow"}));
    assert_eq!(table(&app), [[500], [1000], [2000]]);
    // all of them
    call(&app, "multicam", json!({"op": "audio", "clips": ["track:V1"], "mode": "mix"}));
    assert_eq!(table(&app), [[500, 1000, 2000], [500, 1000, 2000], [500, 1000, 2000]]);
    // an angle that is off is left out of the mix
    call(&app, "multicam", json!({"op": "set", "multicam": t, "angle": 1, "enabled": false}));
    assert_eq!(table(&app), [[500, 2000], [500, 2000], [500, 2000]]);
    call(&app, "multicam", json!({"op": "audio", "clips": ["track:V1"], "mode": "locked", "angle": 2}));
    assert_eq!(table(&app), [[2000], [2000], [2000]]);
    // new cuts with the sound following
    call(&app, "multicam", json!({"op": "audio", "clips": ["track:V1"], "mode": "follow"}));
    let last = snapshot(&app).active().unwrap().video[0].clips[2].id;
    call(&app, "multicam", json!({"op": "switch", "clip": format!("clip:{last}"), "at": "10", "angle": 0}));
    assert_eq!((heard(&app, 9.0), heard(&app, 10.5)), (vec![2000], vec![500]));
    // the sound by itself
    let first = snapshot(&app).active().unwrap().audio[0].clips[0].id;
    call(&app, "multicam", json!({"op": "switch", "clip": format!("clip:{first}"), "at": "2", "angle": 2, "av": "audio"}));
    assert_eq!((heard(&app, 1.0), heard(&app, 3.0)), (vec![500], vec![2000]));
    // flattened it sounds the same, to the sample
    let before = mix(&app, 0.0, 12.0);
    call(&app, "multicam", json!({"op": "flatten", "clips": ["all"]}));
    let after = mix(&app, 0.0, 12.0);
    let worst = before.iter().zip(&after).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("flattened sound: worst difference {worst}");
    assert!(worst < 2e-4, "{worst}");
    // inside a compound clip too, and out again
    call(&app, "compound", json!({"op": "create", "clips": ["all"], "name": "All"}));
    let nested = mix(&app, 0.0, 12.0);
    let worst = after.iter().zip(&nested).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("compound sound: worst difference {worst}");
    assert!(worst < 2e-4, "{worst}");
    call(&app, "compound", json!({"op": "decompose", "clip": "track:V1"}));
    assert_eq!(mix(&app, 0.0, 12.0), after);
}
/// A multicam timeline that is placed by its name alone is one clip, and the only one there is need not be named to be switched; nor is what others call it refused.
#[test]
fn the_only_one_is_meant() {
    let app = App::new(Engine::new());
    let mut ids = vec![];
    app.engine.doc.edit("media", "", |p| {
        ids = (0..3).map(|i| format!("media:{}", described(p, &format!("/m/{i}.mov"), ["A7RV", "ZF", "Pocket 4"][i], Some(i as f64), 30.0))).collect();
        Ok(())
    }).unwrap();
    timeline(&app);
    let say = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let o = say("multicam", json!({"media": ids, "sync": "timecode", "name": "Talk"})).unwrap();
    let o = say("place", json!({"source": o["timeline"]})).unwrap();
    assert_eq!(o["video"].as_array().unwrap().len(), 1, "{o}");
    say("multicam", json!({"op": "switch", "at": "8s", "angle": "ZF"})).unwrap();
    say("multicam", json!({"op": "cut", "at": "12s", "angle": 2})).unwrap();
    assert_eq!(snapshot(&app).active().unwrap().video[0].clips.iter().map(|c| c.angle).collect::<Vec<_>>(), [0, 1, 2]);
    // of three nobody knows which
    let e = say("multicam", json!({"op": "auto_switch"})).unwrap_err();
    assert!(e.contains("'clip' or 'multicam'"), "{e}");
}
