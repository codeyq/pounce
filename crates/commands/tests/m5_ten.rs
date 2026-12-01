//! M5 features as commands, each sentence of their definition: fmt-hfr, key-ease-presets.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match self.app.call(&Ctx::none(), tool, v.clone()) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().cloned().unwrap()
    }
}
fn footage(p: &mut Project, name: &str, rate: FrameRate, frames: i64) -> Id {
    let d = rate.from_frame(frames);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "hevc".into(), rate, duration: d, width: 1920, height: 1080, frames, par: 1.0, ..Default::default() }],
        audio: vec![AudioStream { track: 1, codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        ..Default::default()
    };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
/// Footage of many frames a second lasts as long as its frames do at the rate it is played at: every frame of it stands for one frame of the timeline,
/// the first with the first, and its sound is as long.
#[test]
fn footage_is_played_frame_by_frame() {
    let pairs = [((120, 1), (24, 1)), ((240, 1), (25, 1)), ((120_000, 1001), (24_000, 1001)), ((60_000, 1001), (24_000, 1001)), ((100, 1), (25, 1)), ((90, 1), (30, 1)), ((960, 1), (24, 1)), ((240_000, 1001), (30_000, 1001)), ((50, 1), (24, 1))];
    for ((n, d), (tn, td)) in pairs {
        let (own, line) = (FrameRate::new(n, d), FrameRate::new(tn, td));
        let mut p = Project::default();
        let m = footage(&mut p, "hfr.mov", own, 600);
        p.active_sequence = edit::new_sequence(&mut p, "T", line, 1920, 1080, 1, 1).unwrap();
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        let k = Kit { app };
        let id = format!("media:{m}");
        // as it was recorded: in its own time
        let o = k.call("place", json!({"source": id, "mode": "append"}));
        let clip = |o: &Value, kind: &str| k.seq().clip(o[kind][0].as_str().unwrap()[5..].parse().unwrap()).unwrap().clone();
        let c = clip(&o, "video");
        assert!((c.speed, c.preserve_pitch) == (1.0, true) && (c.dur.secs() - own.from_frame(600).secs()).abs() <= line.frame_dur().secs(), "{own}");
        k.call("history", json!({"op": "undo"}));
        k.call("media_set", json!({"op": "set", "ids": [id], "values": {"attributes": {"conform_rate": line.to_string()}}}));
        assert_eq!(k.call("param_get", json!({"target": id, "params": ["conform_rate"]}))["params"][0]["value"], json!(line.to_string()));
        let o = k.call("place", json!({"source": id, "mode": "append"}));
        let (c, a) = (clip(&o, "video"), clip(&o, "audio"));
        assert_eq!((line.to_frame_round(c.dur), line.to_frame_round(a.dur)), (600, 600), "{own} at {line}: as many frames as it has");
        assert_eq!((a.speed, a.start, a.preserve_pitch, c.preserve_pitch), (c.speed, c.start, false, false), "its sound goes with it");
        for f in 0..600 {
            assert_eq!(own.to_frame(c.source_time(c.start + line.from_frame(f))), f, "{own} at {line}: frame {f}");
        }
        // a part of it, and faster than that
        let o = k.call("place", json!({"source": {"media": id, "in": "120f", "out": "240f"}, "mode": "append"}));
        let c = clip(&o, "video");
        assert_eq!((line.to_frame_round(c.dur), own.to_frame(c.source_time(c.start)), own.to_frame(c.source_time(c.end() - line.frame_dur()))), (120, 120, 239), "{own} at {line}");
        let o = k.call("place", json!({"source": {"media": id, "speed": 2.0}, "mode": "append"}));
        assert_eq!(line.to_frame_round(clip(&o, "video").dur), 300, "twice as fast as it is played");
        // and back
        k.call("media_set", json!({"op": "set", "ids": [id], "values": {"attributes": {"conform_rate": ""}}}));
        let o = k.call("place", json!({"source": id, "mode": "append"}));
        assert_eq!((clip(&o, "video").speed, clip(&o, "video").preserve_pitch), (1.0, true));
        for bad in [json!("fast"), json!("0"), json!("5000")] {
            let e = k.no("media_set", json!({"op": "set", "ids": [id], "values": {"attributes": {"conform_rate": bad}}}));
            assert!(e.contains("not a frame rate"), "{e}");
        }
    }
    // five times as long
    let mut p = Project::default();
    let m = footage(&mut p, "hfr.mov", FrameRate::new(120, 1), 600);
    Arc::make_mut(p.media.get_mut(&m).unwrap()).decode.conform = Some(FrameRate::new(24, 1));
    let s = edit::new_sequence(&mut p, "T", FrameRate::new(24, 1), 1920, 1080, 1, 1).unwrap();
    let o = edit::place(&mut p, s, &edit::SourceSpec { media: m, ..Default::default() }, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    assert_eq!(p.seq(s).unwrap().clip(o.video[0]).unwrap().dur, Time::SECOND * 25, "5 s at 120 are 25 s at 24");
    // through a file; what reads its file is not concerned
    let d = p.media[&m].decode;
    let q: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!((q.media[&m].decode.conform, d.source().conform), (Some(FrameRate::new(24, 1)), None));
    // a picture that stands has no rate
    let app = App::new(Engine::new());
    let mut p = Project::default();
    let s = footage(&mut p, "still.png", FrameRate::new(25, 1), 1);
    Arc::make_mut(p.media.get_mut(&s).unwrap()).info.video[0].codec = "image".into();
    app.engine.doc.reset(p);
    let k = Kit { app };
    let e = k.no("media_set", json!({"op": "set", "ids": [format!("media:{s}")], "values": {"attributes": {"conform_rate": "24"}}}));
    assert!(e.contains("no rate of its own"), "{e}");
}
/// What is heard is what was recorded, five times as slow and as deep: a second of it, a tone of 1000 Hz and a click, lasts five.
#[test]
fn the_sound_of_slow_footage_follows() {
    let d = std::env::temp_dir().join(format!("pn-hfr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // a tone of 1000 Hz that stops at 1 s
    let x: Vec<f32> = (0..2 * 48000).flat_map(|i| [if i < 48000 { 0.3 * (i as f32 * 1000.0 * std::f32::consts::TAU / 48000.0).sin() } else { 0.0 }; 2]).collect();
    pn_media::write_wav(&d.join("tone.wav"), 48000, 2, 24, &x).unwrap();
    let f = d.join("hfr.mov");
    let args = ["-y", "-v", "error", "-f", "lavfi", "-i", "color=gray:s=64x36:r=120:d=2", "-i"];
    match std::process::Command::new("ffmpeg").args(args).arg(d.join("tone.wav")).args(["-c:v", "prores_ks", "-c:a", "pcm_s24le"]).arg(&f).output() {
        Ok(o) => assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr)),
        Err(_) => return pn_base::skips::missing("ffmpeg"),
    }
    let app = App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })));
    let k = Kit { app };
    k.call("media_import", json!({"paths": [f]}));
    let id = format!("media:{}", k.app.project().media.keys().next().unwrap());
    k.call("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [64, 36]}));
    k.call("media_set", json!({"op": "set", "ids": [id], "values": {"attributes": {"conform_rate": "24"}}}));
    k.call("place", json!({"source": id, "mode": "append"}));
    let (p, s) = (k.app.project(), k.seq());
    assert_eq!(s.duration(), Time::SECOND * 10);
    let y = pn_audio::offline::render_range(&p, &s, 48000, (0, 480_000), &*k.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap();
    let left: Vec<f32> = y.iter().step_by(2).copied().collect();
    // it stops at 5 s
    let loud = |a: f64, b: f64| left[(a * 48000.0) as usize..(b * 48000.0) as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(loud(0.5, 4.95) > 0.25 && loud(5.05, 9.9) < 0.01, "{} {}", loud(0.5, 4.95), loud(5.05, 9.9));
    // 200 Hz: crossings upwards between 1 and 4 s
    let part = &left[48000..4 * 48000];
    let n = part.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64 / 3.0;
    assert!((n - 200.0).abs() < 0.5, "{n} Hz");
    k.app.engine.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}

/// key-ease-presets. Eases by name shape the segment after a key, whichever way they are given; what repeats outside of the keyframes is what is
/// read, shown, copied and rendered; a refusal changes nothing.
#[test]
fn keyframes_are_eased_by_name_and_repeat() {
    let app = App::new(Engine::new());
    let k = Kit { app };
    k.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let solid = || k.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "10s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let (c, other) = (solid(), solid());
    let at = |c: &str, param: &str, t: f64| k.call("param_get", json!({"target": c, "params": [param], "at": t}))["params"][0]["value"].clone();
    let num = |c: &str, t: f64| at(c, "opacity", t).as_f64().unwrap();
    let keys = |c: &str, param: &str| k.call("keyframe", json!({"op": "list", "target": c, "param": param}))["value"].clone();
    let key = |t: f64, v: f64| k.call("keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": t, "value": v}));
    // keys at 2 s and 3 s: something can be before and after them
    key(2.0, 10.0);
    key(3.0, 60.0);
    // a third of the way, of every ease (the table of them all is in the model's tests)
    for (name, want) in [("back_in", -0.0802), ("back_out", 0.90713), ("bounce_out", 0.68062), ("bounce_in", 0.06937), ("elastic_in_out", -0.01553), ("spring_out", 1.13944), ("ease_out", 0.44519), ("hold", 0.0), ("linear", 0.3)] {
        k.call("keyframe", json!({"op": "ease", "target": c, "param": "opacity", "at": 2, "preset": name}));
        assert!((num(&c, 2.3) - (10.0 + 50.0 * want)).abs() < 2e-3, "{name}: {}", num(&c, 2.3));
        // what is shown gives the same when it is set
        let v = keys(&c, "opacity");
        k.call("param_set", json!({"target": other, "values": {"opacity": v}}));
        assert_eq!(keys(&other, "opacity"), v, "{name}");
        assert!((num(&other, 12.3) - num(&c, 2.3)).abs() < 1e-3, "{name}");
        let word = v["keys"][0]["preset"].as_str();
        assert_eq!(word, ["bounce", "elastic", "spring"].iter().any(|x| name.starts_with(x)).then_some(name), "{v}");
    }
    // given with the key, and among many
    k.call("keyframe", json!({"op": "add", "target": c, "param": "rotation", "at": 2, "value": 0, "preset": "spring_out"}));
    k.call("keyframe", json!({"op": "add", "target": c, "param": "rotation", "at": 3, "value": 100}));
    assert!((at(&c, "rotation", 2.3).as_f64().unwrap() - 113.944).abs() < 0.01);
    k.call("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "rotation", "at": 2, "preset": "bounce_out"}, {"target": c, "param": "opacity", "at": 2, "preset": "elastic_out"}]}));
    assert!((at(&c, "rotation", 2.3).as_f64().unwrap() - 68.062).abs() < 0.01 && (num(&c, 2.1) - (10.0 + 50.0 * 1.24995)).abs() < 2e-3);
    // a word of the interpolation alone is where it arrives
    k.call("keyframe", json!({"op": "ease", "target": c, "param": "rotation", "at": 2, "interp": "bounce"}));
    assert_eq!(keys(&c, "rotation")["keys"][0]["preset"], "bounce_out");
    k.call("keyframe", json!({"op": "ease", "target": c, "param": "rotation", "at": 2, "interp": "bezier"}));
    assert_eq!(keys(&c, "rotation")["keys"][0]["ease"], json!([0.42, 0.0, 0.58, 1.0]), "a side is no handle");
    // a motion path keeps its way, and has the ease along it
    for (t, v) in [(2, [0.0, 0.0]), (3, [100.0, 0.0])] {
        k.call("keyframe", json!({"op": "add", "target": c, "param": "position", "at": t, "value": v}));
    }
    k.call("keyframe", json!({"op": "ease", "target": c, "param": "position", "at": 2, "interp": "path", "handles": {"out": [0, 80], "in": [0, 80]}}));
    k.call("keyframe", json!({"op": "ease", "target": c, "param": "position", "at": 2, "preset": "ease_in"}));
    let v = at(&c, "position", 2.5);
    assert!(keys(&c, "position")["keys"][0]["interp"] == "path" && v[1].as_f64().unwrap() > 20.0 && v[0].as_f64().unwrap() < 45.0, "{v}");
    // what is shown of a curve is all of it, its handles too
    k.call("param_set", json!({"target": other, "values": {"position": keys(&c, "position")}}));
    assert_eq!(keys(&other, "position"), keys(&c, "position"));
    let e = k.no("keyframe", json!({"op": "ease", "target": c, "param": "position", "at": 2, "preset": "bounce_out"}));
    assert!(e.contains("motion path"), "{e}");
    for (v, why) in [
        (json!({"op": "ease", "preset": "boing"}), "boing"),
        (json!({"op": "ease"}), "needs interp"),
        (json!({"op": "ease", "preset": "back_in", "interp": "hold"}), "not both"),
        (json!({"op": "ease", "preset": "back_in", "ease": [0, 0, 1, 1]}), "not both"),
        (json!({"op": "add", "preset": "back_in", "handles": {"out": 1}}), "not both"),
    ] {
        let mut v = v;
        (v["target"], v["param"], v["at"]) = (json!(c), json!("opacity"), json!(2));
        let e = k.no("keyframe", v.clone());
        assert!(e.contains(why), "{v}: {e}");
    }
    k.call("keyframe", json!({"op": "add", "target": other, "param": "flip_h", "at": 12, "value": true}));
    let e = k.no("keyframe", json!({"op": "ease", "target": other, "param": "flip_h", "at": 12, "preset": "back_in"}));
    assert!(e.contains("has steps"), "{e}");

    // -------------------------------------------------- what is outside of them
    k.call("keyframe", json!({"op": "ease", "target": c, "param": "opacity", "at": 2, "preset": "linear"}));
    let again = |v: Value| {
        let mut v = v;
        (v["op"], v["target"], v["param"]) = (json!("loop"), json!(c), json!("opacity"));
        k.call("keyframe", v)
    };
    let seen = |t: [f64; 4]| t.map(|t| (num(&c, t) * 10.0).round() / 10.0);
    const T: [f64; 4] = [0.6, 1.2, 3.2, 4.6];
    assert_eq!(seen(T), [10.0, 10.0, 60.0, 60.0], "it stays where it is");
    again(json!({"mode": "loop"}));
    assert_eq!(seen(T), [40.0, 20.0, 20.0, 40.0]);
    assert_eq!(keys(&c, "opacity")["loop"], json!({"before": "loop", "after": "loop"}));
    k.call("history", json!({"op": "undo"}));
    assert_eq!(seen(T), [10.0, 10.0, 60.0, 60.0]);
    again(json!({"mode": "ping_pong", "side": "both"}));
    assert_eq!(seen(T), [40.0, 50.0, 50.0, 40.0]);
    again(json!({"mode": "relative", "side": "after"}));
    assert_eq!(seen(T), [40.0, 50.0, 70.0, 100.0], "from where it has come to, inside of what is possible");
    again(json!({"mode": "relative", "side": "before"}));
    assert_eq!(seen(T), [0.0, 0.0, 70.0, 100.0], "and on the other side");
    again(json!({"mode": "stay", "side": "after"}));
    assert_eq!(seen(T), [0.0, 0.0, 60.0, 60.0]);
    again(json!({"mode": "loop"}));
    // the value that is shown is all of it
    k.call("param_set", json!({"target": other, "values": {"opacity": keys(&c, "opacity")}}));
    assert!((num(&other, 13.2) - 20.0).abs() < 1e-3 && (num(&other, 11.2) - 20.0).abs() < 1e-3);
    // also of a place in the picture, whichever way its numbers are written
    k.call("param_set", json!({"target": other, "values": {"position": {"keys": [{"t": 0, "v": [0, 0]}, {"t": 1, "v": [100, 50]}], "loop": {"after": "relative"}}}}));
    assert_eq!(at(&other, "position", 12.5), json!([250, 125]));
    // keys that are moved, taken and added stay in what repeats; without keyframes nothing does
    key(2.5, 90.0);
    assert!((num(&c, 3.5) - 90.0).abs() < 1e-3 && (num(&c, 1.5) - 90.0).abs() < 1e-3);
    k.call("param_set", json!({"target": c, "values": {"rotation": null, "position": null}}));
    // what is rendered, through every cache: a length of them later the same picture, in between another one
    let same = |a: f64, b: f64| k.call("frame_compare", json!({"a": a, "b": b, "metrics": ["psnr"]}))["psnr_db"].clone();
    for _ in 0..2 {
        assert_eq!((same(2.4, 3.4), same(2.4, 4.4), same(0.4, 5.4)), (json!("identical"), json!("identical"), json!("identical")));
        assert_ne!(same(3.4, 3.8), json!("identical"));
    }
    // and nothing of it is what was seen when it repeated otherwise
    again(json!({"mode": "ping_pong"}));
    assert!(same(3.4, 2.6) == "identical" && same(3.4, 2.4) != "identical");
    again(json!({"mode": "stay"}));
    assert!(same(3.4, 3.0) == "identical" && same(3.4, 2.6) != "identical");
    again(json!({"mode": "loop"}));
    for (v, why) in [(json!({"mode": "twice"}), "mode"), (json!({"mode": "loop", "side": "left"}), "side"), (json!({}), "mode")] {
        let mut v = v;
        (v["op"], v["target"], v["param"]) = (json!("loop"), json!(c), json!("opacity"));
        let e = k.no("keyframe", v.clone());
        assert!(e.contains(why), "{v}: {e}");
    }
    k.call("keyframe", json!({"op": "add", "target": c, "param": "pitch", "at": 2, "value": 5}));
    let e = k.no("keyframe", json!({"op": "loop", "target": c, "param": "pitch", "mode": "loop"}));
    assert!(e.contains("two keyframes"), "{e}");
    let e = k.no("keyframe", json!({"op": "loop", "target": other, "param": "flip_h", "mode": "relative"}));
    assert!(e.contains("two keyframes") || e.contains("has steps"), "{e}");
    k.call("keyframe", json!({"op": "add", "target": other, "param": "flip_h", "at": 13, "value": false}));
    let e = k.no("keyframe", json!({"op": "loop", "target": other, "param": "flip_h", "mode": "relative"}));
    assert!(e.contains("has steps"), "{e}");
    k.call("keyframe", json!({"op": "clear", "target": c, "param": "opacity", "at": 2}));
    assert!(keys(&c, "opacity").get("loop").is_none() && k.seq().clip(c[5..].parse().unwrap()).unwrap().video.around("opacity").stays());
    // an animation that repeats into its clip is none that is never shown
    let third = solid();
    let keys = json!({"keys": [{"t": -2.0, "v": 10}, {"t": -1.0, "v": 60}], "loop": "loop"});
    let told = |k: &Kit| pn_engine::needs::findings(&k.app.project(), &k.seq(), Time::ZERO, k.seq().duration(), true, true).iter().any(|f| f.kind == "keys");
    k.call("param_set", json!({"target": third, "values": {"opacity": {"keys": keys["keys"]}}}));
    assert!(told(&k));
    k.call("param_set", json!({"target": third, "values": {"opacity": keys}}));
    assert!(!told(&k));
    // a move of a fader cannot be written over what repeats
    k.call("track", json!({"op": "add", "kind": "audio"}));
    for (t, v) in [(0, -10), (1, -20)] {
        k.call("keyframe", json!({"op": "add", "target": "track:A1", "param": "volume", "at": t, "value": v}));
    }
    k.call("keyframe", json!({"op": "loop", "target": "track:A1", "param": "volume", "mode": "ping_pong"}));
    let e = k.no("audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[2, -5], [3, -6]]}));
    assert!(e.contains("repeat"), "{e}");
}

/// play-speeds: the transport by command. (What is heard and where the speed changes: engine/review, engine/sound, audio/player.)
#[test]
fn playing_at_speeds_and_fast_review() {
    let mut p = Project { next_id: 100, ..Default::default() };
    let c = |id: Id, at: i64, secs: i64| Arc::new(Clip { id, kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * at, dur: Time::SECOND * secs, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(Track { id: 5, clips: vec![c(11, 0, 60), c(12, 60, 2)], ..Default::default() })], ..Default::default() });
    let k = Kit { app: App::new(Engine::with(Document::new(p))) };
    let st = || k.call("ui_control", json!({"op": "state"}));
    for v in [0.25, 0.5, 2.0, 4.0, -1.0] {
        k.call("ui_control", json!({"op": "play", "speed": v}));
        let s = st();
        assert!(s["playing"] == true && s["speed"] == json!(v) && s["review"] == false, "{s}");
    }
    k.call("ui_control", json!({"op": "pause"}));
    // (another name of the same)
    k.call("ui_control", json!({"op": "play", "rate": 0.5}));
    assert_eq!(st()["speed"], 0.5);
    // a review is as fast as what is seen
    k.call("ui_control", json!({"op": "seek", "at": 0}));
    k.call("ui_control", json!({"op": "play", "review": true}));
    let seq = k.app.engine.doc.snapshot().active().unwrap().clone();
    let want = pn_engine::review::stretches(&seq)[0].speed;
    let s = st();
    assert!(s["playing"] == true && s["review"] == true && s["speed"] == json!(want), "{s}");
    assert_eq!(k.call("playback", json!({"op": "state"}))["review"], true);
    // a speed ends it, and so does pausing
    k.call("ui_control", json!({"op": "play", "speed": 2}));
    assert!(st()["review"] == false && st()["speed"] == 2.0);
    k.call("ui_control", json!({"op": "play", "review": true}));
    k.call("ui_control", json!({"op": "pause"}));
    assert!(st()["review"] == false && st()["playing"] == false);
    for (a, why) in [
        (json!({"op": "play", "speed": 0}), "0.1 to 64"),
        (json!({"op": "play", "speed": 0.05}), "0.1 to 64"),
        (json!({"op": "play", "speed": 65}), "64"),
        (json!({"op": "play", "speed": 2, "review": true}), "not both"),
    ] {
        let e = k.no("ui_control", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    assert!(st()["playing"] == false);
}
