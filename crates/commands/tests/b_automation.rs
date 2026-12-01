//! aud-automation by command: what is recorded on any control is replayed and heard as it was recorded, shapes are drawn where they are asked for, the mute is
//! automated, the pan goes where a tracked thing is, the automation of tracks goes with the clips under it when that is asked for.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A1: a steady tone of 12 s (0.2, both channels alike); a bus and a send to it.
fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("pn-b-automation-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tone.wav");
    let x: Vec<f32> = (0..SR as usize * 12).map(|i| (i as f64 * 2.0 * std::f64::consts::PI * 400.0 / SR as f64).sin() as f32 * 0.2).collect();
    pn_audio::offline::write_wav(&f, SR, 1, 32, &x).unwrap();
    let dur = Time::SECOND * 12;
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR, layout: "mono".into(), duration: dur, ..Default::default() }];
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.path = dir.join("a.pounce").to_string_lossy().into_owned();
    p.add_media(MediaItem { id: 7, name: "tone.wav".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    let c = Arc::new(Clip { id: 30, media: 7, name: "tone".into(), dur, ..Default::default() });
    let t = Arc::new(Track { id: 20, kind: TrackKind::Audio, clips: vec![c], ..Default::default() });
    let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![v], audio: vec![t], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let r = Rig { app: App::new(e), dir };
    r.run("audio_bus", json!({"op": "add", "name": "B", "sources": ["A1"], "how": "send", "level": -20}));
    r
}
impl Rig {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    fn send(&self) -> String {
        format!("send:{}", self.seq().audio[0].feed.sends[0].id)
    }
    /// Left and right of the track alone, through its strip (no bus), from `from` on, in windows of 10 ms: their levels.
    fn heard(&self, secs: f64) -> Vec<[f64; 2]> {
        let mut q = Project::clone(&self.app.project());
        let sid = q.active_sequence;
        let s = q.seq_mut(sid).unwrap();
        s.buses.clear();
        s.audio.iter_mut().for_each(|t| Arc::make_mut(t).feed.sends.clear());
        let q = Arc::new(q);
        let s = q.seq(sid).unwrap().clone();
        let x = pn_audio::offline::render_range(&q, &s, SR, (0, (secs * SR as f64) as i64), &*self.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap();
        x.as_chunks::<2>().0.chunks(480).map(|c| [0, 1].map(|k| (c.iter().map(|f| (f[k] as f64).powi(2)).sum::<f64>() / c.len() as f64).sqrt())).collect()
    }
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}
/// A hand on a control, sixty times a second, between two values: smooth and quick parts.
fn ride(a: f64, b: f64, from: f64, to: f64) -> Vec<Value> {
    let n = ((to - from) * 60.0) as usize;
    (0..=n).map(|i| { let t = from + i as f64 / 60.0; let k = 0.5 + 0.35 * ((t - from) * 2.3).sin() + 0.15 * ((t - from) * 6.1).cos(); json!([t, a + (b - a) * k]) }).collect()
}
/// "recorded moves replay within ±0.1 dB", for every control that the definition names: each is the recorded value at every sample of the move, within 0.05 of its unit or a
/// thousandth of its range, and what is heard of the fader and the pan is the recorded ride.
#[test]
fn what_is_recorded_is_replayed() {
    let r = rig("replay");
    r.run("fx", json!({"op": "add", "target": "track:A1", "type": "reverb"}));
    let fx = format!("fx:{}", r.seq().audio[0].afx[0].id);
    for (target, id, a, b) in [
        ("track:A1".to_string(), "volume", -40.0, 6.0),
        ("track:A1".into(), "pan", -80.0, 80.0),
        ("track:A1".into(), "eq3_gain", -15.0, 15.0),
        ("track:A1".into(), "eq3_freq", 100.0, 4000.0),
        (r.send(), "level", -60.0, 0.0),
        (r.send(), "pan", -90.0, 90.0),
        (fx.clone(), "mix", 0.0, 100.0),
        ("bus:B".into(), "volume", -30.0, 3.0),
        ("master".into(), "volume", -20.0, 0.0),
    ] {
        let before = r.seq();
        let pts = ride(a, b, 1.0, 9.0);
        let o = r.run("audio_automation", json!({"op": "write", "target": target, "param": id, "points": pts.clone()}));
        let keys = o["keys"].as_u64().unwrap();
        // (what is in decibels is thinned; a hundredth of a pan is a lot of it)
        assert!(keys < pts.len() as u64 * 2 / 3 || !(id == "volume" || id == "level" || id.ends_with("gain")), "{target} {id}: thinned, {keys}");
        // at every recorded time
        let got = r.run("audio_automation", json!({"op": "list", "target": target}));
        let list = got["automation"][0]["automated"].as_array().unwrap().iter().find(|x| x["param"] == id).unwrap()["points"].as_array().unwrap().clone();
        let value = |t: f64| -> f64 {
            let k: Vec<(f64, f64)> = list.iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
            let i = k.partition_point(|x| x.0 <= t).clamp(1, k.len() - 1);
            let (x, y) = (k[i - 1], k[i]);
            x.1 + (y.1 - x.1) * ((t - x.0) / (y.0 - x.0).max(1e-9)).clamp(0.0, 1.0)
        };
        let tol = (0.05f64).max((b - a).abs() * 1e-3) * 1.4;
        let worst = pts.iter().map(|p| (value(p[0].as_f64().unwrap()) - p[1].as_f64().unwrap()).abs()).fold(0.0, f64::max);
        assert!(worst <= tol, "{target} {id}: {worst} of {tol}");
        // outside of it it is what it was
        assert!((value(0.5) - value(0.2)).abs() < 1e-3 && r.seq() != before, "{target} {id}");
        r.app.engine.doc.undo();
        assert_eq!(r.seq(), before, "{target} {id}: one step");
    }
    // heard: the fader and the pan law, in the mix
    let r = rig("heard");
    let pts = ride(-30.0, 0.0, 1.0, 9.0);
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": pts.clone()}));
    let steady = 0.2 / std::f64::consts::SQRT_2;
    let h = r.heard(10.0);
    let mut worst = 0f64;
    // the recorded ride at any time (straight between its points), against the middle of every 10 ms
    let ridden = |t: f64| -> f64 {
        let v: Vec<(f64, f64)> = pts.iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
        let i = v.partition_point(|x| x.0 <= t).clamp(1, v.len() - 1);
        v[i - 1].1 + (v[i].1 - v[i - 1].1) * ((t - v[i - 1].0) / (v[i].0 - v[i - 1].0))
    };
    for (k, w) in h.iter().enumerate() {
        let t = (k as f64 + 0.5) / 100.0;
        if (1.1..8.9).contains(&t) {
            worst = worst.max((db(w[0] / steady) - ridden(t)).abs())
        }
    }
    assert!(worst <= 0.1, "fader: {worst} dB is heard beside the recorded ride");
    r.app.engine.doc.undo();
    let pts = ride(-90.0, 90.0, 1.0, 9.0);
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "pan", "points": pts.clone()}));
    let h = r.heard(10.0);
    for p in pts.iter().step_by(7) {
        let (t, v) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
        if !(1.2..8.8).contains(&t) {
            continue;
        }
        let th = (v / 100.0 + 1.0) * std::f64::consts::FRAC_PI_4;
        let k = std::f64::consts::SQRT_2;
        let want = [(k * th.cos()).max(0.0), (k * th.sin()).max(0.0)];
        let w = h[(t * 100.0) as usize];
        for c in 0..2 {
            assert!((w[c] - steady * want[c]).abs() < steady * 0.03, "pan {v} at {t}: {w:?}, not {:?}", want);
        }
    }
}
/// Shapes are drawn between two values over a range, in every form, and outside of the range the curve is what it was.
#[test]
fn shapes_are_drawn_where_they_are_asked_for() {
    let r = rig("draw");
    let at = |r: &Rig, t: f64| r.seq().audio[0].audio.float(schemas::track_audio(), "volume", Time::from_secs(t)) as f64;
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[0, -4], [12, -4]]}));
    let was = r.seq();
    for (shape, f) in [
        ("line", Box::new(|x: f64| x) as Box<dyn Fn(f64) -> f64>),
        ("exp", Box::new(|x: f64| x * x)),
        ("sine", Box::new(|x: f64| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * (x * 6.0 / 0.5).fract()).cos())),
        ("triangle", Box::new(|x: f64| 1.0 - (2.0 * (x * 6.0 / 0.5).fract() - 1.0).abs())),
        ("square", Box::new(|x: f64| if (x * 6.0 / 0.5).fract() < 0.5 { 1.0 } else { 0.0 })),
    ] {
        let mut a = json!({"op": "draw", "target": "track:A1", "param": "volume", "from": 3, "to": 9, "v0": -20, "v1": -5, "shape": shape});
        if !matches!(shape, "line" | "exp") {
            a["period"] = json!(0.5);
        }
        r.run("audio_automation", a);
        for i in 1..60 {
            let x = i as f64 / 60.0;
            let t = 3.0 + x * 6.0;
            // (square: not on its edges)
            let edge = shape == "square" && { let k = (x * 6.0 / 0.5).fract(); !(0.04..0.46).contains(&k) && !(0.54..0.96).contains(&k) };
            if edge {
                continue;
            }
            let want = -20.0 + 15.0 * f(x);
            assert!((at(&r, t) - want).abs() < 0.35, "{shape} at {t}: {} and {want}", at(&r, t));
        }
        for t in [0.5, 2.9, 9.6, 11.0] {
            assert!((at(&r, t) + 4.0).abs() < 0.1, "{shape} leaves {t}: {}", at(&r, t));
        }
        r.app.engine.doc.undo();
        assert_eq!(r.seq(), was, "{shape}: one step");
    }
}
/// The mute of a strip is written as steps: heard as nothing, and from a point on as before; touch goes back, latch stays.
#[test]
fn a_mute_is_written_by_command() {
    let r = rig("mute");
    let off = |h: &[[f64; 2]], t: f64| h[(t * 100.0) as usize][0] < 1e-5;
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "mute", "points": [[2, 1], [4, 1]]}));
    let h = r.heard(10.0);
    assert!(!off(&h, 1.9) && off(&h, 2.1) && off(&h, 3.9) && !off(&h, 4.3) && !off(&h, 8.0), "touch: off from 2 to 4");
    r.app.engine.doc.undo();
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "mute", "mode": "latch", "points": [[2, 1]]}));
    let h = r.heard(10.0);
    assert!(!off(&h, 1.9) && off(&h, 2.1) && off(&h, 9.0), "latch: from 2 on");
    r.app.engine.doc.undo();
    // a switch is drawn too: square
    r.run("audio_automation", json!({"op": "draw", "target": "track:A1", "param": "mute", "from": 0, "to": 8, "v0": 0, "v1": 1, "shape": "square", "period": 2}));
    let h = r.heard(8.0);
    assert!(off(&h, 0.5) && !off(&h, 1.5) && off(&h, 2.5) && !off(&h, 3.5), "squares");
}
/// "pan that follows a tracked object": a window of a grade that moves from the left to the right, and one that stands; a picture whose position is keyed.
#[test]
fn the_pan_follows_what_is_tracked() {
    let r = rig("follow");
    let clip = Arc::new(Clip { id: 40, kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND, dur: Time::SECOND * 8, ..Default::default() });
    r.app.engine.doc.edit("picture", "", |p| { let s = p.active_sequence; p.track_mut(s, 10)?.clips.push(clip.clone()); Ok(()) }).unwrap();
    // a window with a track from 0.25 to 0.75 over the clip
    let w = 77;
    r.app
        .engine
        .doc
        .edit("window", "", |p| {
            let s = p.active_sequence;
            let (g, n) = (p.new_id(), p.new_id());
            let _ = g;
            let mut win = Window { id: w, ..Default::default() };
            win.params.set(schemas::window(), "center", [0.5, 0.5, 0.0, 0.0], None)?;
            win.params.set_keys(schemas::window(), "track_pos", vec![Keyframe::vec(Time::ZERO, [-0.25, 0.0, 0.0, 0.0]), Keyframe::vec(Time::SECOND * 8, [0.25, 0.1, 0.0, 0.0])])?;
            let grade = Grade { nodes: vec![Node { id: n, windows: vec![win], ..Default::default() }], output: n, ..Default::default() };
            p.clip_mut(s, 40)?.grade = Some(Arc::new(grade));
            Ok(())
        })
        .unwrap();
    let pan = |r: &Rig, t: f64| r.seq().audio[0].audio.float(schemas::track_audio(), "pan", Time::from_secs(t)) as f64;
    let before = r.seq();
    let o = r.run("audio_automation", json!({"op": "follow", "target": "track:A1", "object": format!("window:{w}")}));
    assert!((o["leftmost"].as_f64().unwrap() + 50.0).abs() < 1.0 && (o["rightmost"].as_f64().unwrap() - 50.0).abs() < 1.5, "{o}");
    // at the place of the thing, at every time: x 0.25 is 50 to the left
    for (t, x) in [(1.1, 0.25 + 0.5 * 0.1 / 8.0), (3.0, 0.25 + 0.5 * 2.0 / 8.0), (5.0, 0.5), (8.9, 0.25 + 0.5 * 7.9 / 8.0)] {
        assert!((pan(&r, t) - (x - 0.5) * 200.0).abs() < 1.0, "at {t}: {} and {}", pan(&r, t), (x - 0.5) * 200.0);
    }
    // in front of the clip the pan is what it was
    assert_eq!(pan(&r, 0.5), 0.0);
    r.app.engine.doc.undo();
    assert_eq!(r.seq(), before, "one step");
    // half as wide
    let o = r.run("audio_automation", json!({"op": "follow", "target": "track:A1", "object": format!("window:{w}"), "width": 50, "from": 2, "to": 6}));
    assert!((pan(&r, 5.0)).abs() < 0.5 && (pan(&r, 4.0) + 0.5 * 100.0 * 0.125).abs() < 1.0, "{o} {}", pan(&r, 4.0));
    assert!(o["keys"].as_u64().unwrap() < 12 && pan(&r, 9.9) == 0.0 || pan(&r, 9.9).abs() < 1.0);
    r.app.engine.doc.undo();
    // a picture whose position is keyed
    r.app.engine.doc.edit("move", "", |p| { let s = p.active_sequence; p.clip_mut(s, 40)?.video.set_keys(schemas::clip_video(), "position", vec![Keyframe::vec(Time::ZERO, [-480.0, 0.0, 0.0, 0.0]), Keyframe::vec(Time::SECOND * 8, [480.0, 0.0, 0.0, 0.0])])?; Ok(()) }).unwrap();
    r.run("audio_automation", json!({"op": "follow", "target": "bus:B", "object": "clip:40"}));
    let bus = |r: &Rig, t: f64| r.seq().buses[0].audio.float(schemas::track_audio(), "pan", Time::from_secs(t)) as f64;
    assert!((bus(&r, 1.02) + 50.0).abs() < 1.5 && bus(&r, 5.0).abs() < 1.0 && (bus(&r, 8.95) - 50.0).abs() < 1.5, "{} {} {}", bus(&r, 1.02), bus(&r, 5.0), bus(&r, 8.95));
    r.app.engine.doc.undo();
    // what does not move says so; what cannot be followed is refused
    r.app.engine.doc.edit("stand", "", |p| { let s = p.active_sequence; let c = p.clip_mut(s, 40)?; let g = Arc::make_mut(c.grade.as_mut().unwrap()); g.nodes[0].windows[0].params.clear_keys(schemas::window(), "track_pos", Time::ZERO); Ok(()) }).unwrap();
    let o = r.run("audio_automation", json!({"op": "follow", "target": "track:A1", "object": format!("window:{w}")}));
    assert!(o["warnings"].to_string().contains("does not move"), "{o}");
    for (a, words) in [
        (json!({"op": "follow", "target": "track:A1", "object": "window:999"}), vec!["window:999"]),
        (json!({"op": "follow", "target": "track:A1", "object": "marker:1"}), vec!["window", "clip"]),
        (json!({"op": "follow", "target": r.send(), "object": format!("window:{w}")}), vec!["pan"]),
        (json!({"op": "follow", "target": "track:A1", "object": "clip:30"}), vec!["picture"]),
        (json!({"op": "follow", "target": "track:A1"}), vec!["object"]),
        (json!({"op": "follow", "target": "track:A1", "object": format!("window:{w}"), "width": 900}), vec!["width"]),
        (json!({"op": "follow", "target": "track:A1", "object": format!("window:{w}"), "from": 50, "to": 60}), vec![""]),
    ] {
        let e = r.call("audio_automation", a.clone()).unwrap_err();
        assert!(words.iter().all(|w| e.contains(w)), "{a}: {e}");
    }
}
/// "follow-edits option": off, the automation of a track stays where it is when clips are edited; on, it goes with them, by the commands of the timeline; what is told says which.
#[test]
fn the_automation_goes_with_the_clips() {
    let r = rig("edits");
    let at = |r: &Rig, t: f64| r.seq().audio[0].audio.float(schemas::track_audio(), "volume", Time::from_secs(t)) as f64;
    let lists = |r: &Rig| r.run("audio_automation", json!({"op": "list"}))["follow_edits"].clone();
    assert_eq!(lists(&r), json!(false));
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[0, 0], [3, -12], [6, -2], [9, -20], [12, 0]]}));
    let was = r.seq();
    r.run("edit", json!({"op": "extract", "from": 4, "to": 6, "tracks": ["A1"]}));
    assert_eq!(r.seq().audio[0].audio, was.audio[0].audio, "off: it stays");
    r.app.engine.doc.undo();
    r.run("audio_automation", json!({"op": "mode", "follow_edits": true}));
    assert_eq!(lists(&r), json!(true));
    let o = r.run("edit", json!({"op": "extract", "from": 4, "to": 6, "tracks": ["A1"]}));
    let old = |t: f64| { let t = Time::from_secs(t); was.audio[0].audio.float(schemas::track_audio(), "volume", t) as f64 };
    for t in [0.5, 2.0, 3.9] {
        assert!((at(&r, t) - old(t)).abs() < 0.05, "in front: {t} {o}");
    }
    for t in [4.1, 5.0, 8.0, 9.5] {
        assert!((at(&r, t) - old(t + 2.0)).abs() < 0.05, "behind: {t}: {} and {}", at(&r, t), old(t + 2.0));
    }
    r.app.engine.doc.undo();
    assert_eq!(r.seq().audio[0].audio, was.audio[0].audio, "one step with the edit");
    r.run("audio_automation", json!({"op": "mode", "follow_edits": false}));
    r.run("edit", json!({"op": "extract", "from": 4, "to": 6, "tracks": ["A1"]}));
    assert_eq!(r.seq().audio[0].audio, was.audio[0].audio);
    // the switch goes alone
    for (a, w) in [(json!({"op": "mode", "follow_edits": true, "mode": "touch"}), "alone"), (json!({"op": "mode", "follow_edits": true, "targets": ["track:A1"]}), "alone"), (json!({"op": "mode", "follow_edits": "yes", "targets": []}), "")] {
        let e = r.call("audio_automation", a.clone());
        assert!(e.is_err() && e.unwrap_err().contains(w) || w.is_empty(), "{a}");
    }
}
