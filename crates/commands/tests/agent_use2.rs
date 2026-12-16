//! What the second agent stumbled over , one test per item, each on the smallest project that shows it. The overwrite
//! rule is tested in src/files.rs, ripples in src/ripple.rs, windows in src/windows.rs, the lock in pn-model.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 25 fps, 64 x 64: a clip v with a media source on V1 (frames 0 to 50) and its linked sound s on A1.
struct Kit {
    app: Arc<App>,
    v: Id,
    s: Id,
}
fn kit() -> Kit {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let dur = Time::SECOND * 60;
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info: MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() }, ..Default::default() });
    let link = p.new_id();
    let clip = |p: &mut Project| Clip { id: p.new_id(), media: m, dur: r.from_frame(50), src_in: Time::SECOND, link, ..Default::default() };
    let (v, s) = (clip(&mut p), clip(&mut p));
    let (vi, si) = (v.id, s.id);
    let mut track = |kind, clips: Vec<Clip>| Arc::new(Track { id: p.new_id(), kind, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
    let video = vec![track(TrackKind::Video, vec![v])];
    let audio = vec![track(TrackKind::Audio, vec![s]), track(TrackKind::Audio, vec![])];
    let id = p.add_sequence(Sequence { name: "one".into(), rate: r, width: 64, height: 64, video, audio, ..Default::default() });
    p.active_sequence = id;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, v: vi, s: si }
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<pn_commands::Out> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
}
fn warns(o: &Value, what: &str) -> bool {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|w| w.contains(what))
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-use2-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A second of sound: enough to import.
fn wav(p: &Path) {
    pn_audio::offline::write_wav(p, 48000, 1, 16, &vec![0.1; 48000]).unwrap();
}
/// N4: what was chosen stays; what follows the footage is said.
#[test]
fn import_keeps_a_chosen_rate() {
    let d = dir("import");
    let png = d.join("a.png");
    std::fs::write(&png, b"").unwrap();
    wav(&d.join("a.wav"));
    let footage = |p: &mut Project| {
        let v = VideoStream { width: 1280, height: 720, rate: FrameRate::new(60000, 1001), ..Default::default() };
        MediaItem { name: "a.mov".into(), path: "/a.mov".into(), info: MediaInfo { video: vec![v], duration: Time::SECOND, ..Default::default() }, id: p.new_id(), ..Default::default() }
    };
    let _ = footage;
    let app = App::new(Engine::new());
    let ok = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    ok("project", json!({"op": "new", "name": "n", "rate": "25", "discard": true}));
    assert!(app.project().default_chosen);
    ok("project", json!({"op": "new", "name": "n", "discard": true}));
    assert!(!app.project().default_chosen);
    for v in [json!({"rate": "24"}), json!({"size": [640, 360]})] {
        ok("project", json!({"op": "new", "name": "n", "discard": true}));
        ok("project_settings", json!({"op": "set", "values": v}));
        assert!(app.project().default_chosen, "{v}");
        ok("history", json!({"op": "undo"}));
        assert!(!app.project().default_chosen, "taken back with the step");
    }
    ok("param_set", json!({"target": "project", "values": {"rate": "50"}}));
    assert!(app.project().default_chosen);
    // it outlives the file
    ok("project", json!({"op": "save_as", "path": d.join("p.pounce")}));
    ok("project", json!({"op": "open", "path": d.join("p.pounce")}));
    assert!(app.project().default_chosen && app.project().default_rate == FrameRate::new(50, 1));
    // an import says what it changed, and can be rehearsed
    let o = ok("media_import", json!({"paths": [d.join("a.wav")], "dry_run": true}));
    assert!(o["dry_run"] == true && o["imported"].as_array().unwrap().len() == 1 && app.project().media.is_empty(), "{o}");
    let o = ok("media_import", json!({"paths": [d.join("a.wav")]}));
    assert!(o["diff"]["media_added"][0].as_str().unwrap().contains("a.wav") && o["diff"]["project"].is_null(), "{o}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// The same with real footage of another rate: the first clip decides only when nobody has.
#[test]
fn first_footage_decides_only_when_nobody_has() {
    let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit");
    let Some(mov) = std::fs::read_dir(&kit).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mov") || e.eq_ignore_ascii_case("mp4"))) else { return };
    let app = App::new(Engine::new());
    let ok = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    ok("project", json!({"op": "new", "name": "n", "rate": "12", "size": [320, 180], "discard": true}));
    let o = ok("media_import", json!({"paths": [mov]}));
    let p = app.project();
    assert_eq!((p.default_rate, p.default_w), (FrameRate::new(12, 1), 320), "{o}");
    assert!(o["warnings"].is_null() && o["diff"]["project"].is_null(), "{o}");
    ok("project", json!({"op": "new", "name": "n", "discard": true}));
    let o = ok("media_import", json!({"paths": [mov]}));
    assert!(warns(&o, "new timelines follow the first footage") && o["diff"]["project"].to_string().contains("rate"), "{o}");
}
/// N6: one language per file.
#[test]
fn srt_needs_a_track_when_there_are_several() {
    let k = kit();
    let d = dir("srt");
    for i in [1, 2] {
        k.ok("track", json!({"op": "add", "kind": "subtitle", "name": format!("lang {i}")}));
        k.ok("subtitle", json!({"op": "add", "text": format!("text {i}"), "at": "0s", "dur": "1s", "track": format!("S{i}")}));
    }
    let f = d.join("a.srt");
    let e = k.no("subtitle", json!({"op": "export_srt", "path": f}));
    assert!(e.contains("give track") && e.contains("S1 (lang 1") && e.contains("S2 (lang 2") && !f.exists(), "{e}");
    let o = k.ok("subtitle", json!({"op": "export_srt", "path": f, "track": "S2"}));
    assert_eq!((o["count"].as_i64(), o["track"].as_str()), (Some(1), Some("S2")));
    let s = std::fs::read_to_string(&f).unwrap();
    assert!(s.contains("text 2") && !s.contains("text 1"));
    assert!(k.no("subtitle", json!({"op": "export_srt", "path": f, "track": "V1", "overwrite": true})).contains("holds no subtitles"));
    // one with nothing in it does not count
    k.ok("subtitle", json!({"op": "clear", "track": "S1"}));
    assert_eq!(k.ok("subtitle", json!({"op": "export_srt", "path": d.join("b.srt")}))["track"], "S2");
    std::fs::remove_dir_all(&d).unwrap();
}
/// N12: a subtitle over another one says what happens to it.
#[test]
fn an_overlapping_subtitle_is_told() {
    let k = kit();
    k.ok("subtitle", json!({"op": "add", "text": "long", "at": "0s", "dur": "2s"}));
    let o = k.ok("subtitle", json!({"op": "add", "text": "short", "at": "10f", "dur": "10f"}));
    assert!(warns(&o, "covers part of") && warns(&o, "goes on behind it as clip:"), "{o}");
    let o = k.ok("subtitle", json!({"op": "add", "text": "after", "at": "3s", "dur": "1s"}));
    assert!(o["warnings"].is_null(), "{o}");
}
/// N7, item 6: check and validate see what is missing and what has no effect.
#[test]
fn what_is_missing_is_found() {
    let k = kit();
    k.ok("param_set", json!({"target": format!("node:{}/1", k.v), "values": {"exposure": 0.1}}));
    let mut p = (*k.app.project()).clone();
    let s = k.seq().id;
    let (w, f1, f2) = (p.new_id(), p.new_id(), p.new_id());
    let c = p.clip_mut(s, k.v).unwrap();
    c.stabilization = Some(Box::new(Stabilize { first: 0, last: 100, ..Default::default() }));
    let mut g = (**c.grade.as_ref().unwrap()).clone();
    g.nodes[0].lut = "/nowhere/look.cube".into();
    g.nodes[0].windows.push(Window { id: w, kind: WindowType::Matte, outline: Some(Outline { of: OutlineOf::People, at: None, frame: 0, first: 0, last: 100, size: 960, quad: None, ..Default::default() }), ..Default::default() });
    c.grade = Some(Arc::new(g));
    // effects as an older version let them in, and an animation that never shows
    c.afx.push(Effect::new(f1, "compressor"));
    let key = |t: f64| Keyframe::vec(Time::from_secs(t), [50.0, 0.0, 0.0, 0.0]);
    c.video.set_keys(schemas::clip_video(), "opacity", vec![key(60.0), key(61.0)]).unwrap();
    p.clip_mut(s, k.s).unwrap().fx.push(Effect::new(f2, "glow"));
    let t = p.new_id();
    let mut title = Clip { id: p.new_id(), kind: ClipKind::Title, name: "t".into(), dur: Time::SECOND, ..Default::default() };
    title.gen_params.set_text("font", "NoSuchFontAnywhere");
    p.seq_mut(s).unwrap().video.push(Arc::new(Track { id: t, clips: vec![Arc::new(title)], ..Default::default() }));
    k.app.engine.doc.reset(p);
    let kinds = |v: &Value| -> Vec<(String, String)> { v["findings"].as_array().unwrap().iter().map(|f| (f["kind"].as_str().unwrap().into(), f["level"].as_str().unwrap().into())).collect() };
    let all = [("stabilisation", "error"), ("mask", "error"), ("lut", "warning"), ("font", "warning"), ("effect", "warning"), ("keys", "warning")];
    let v = k.ok("project", json!({"op": "validate"}));
    assert!(v["ok"] == false && v["problems"].as_array().unwrap().is_empty(), "{v}");
    for (kind, level) in all {
        assert!(kinds(&v).contains(&(kind.into(), level.into())), "validate does not see {kind}: {v}");
    }
    let text = v.to_string();
    for x in ["stabilize(op=analyze", "mask(op=make", "/nowhere/look.cube", "NoSuchFontAnywhere", &format!("fx:{f1}"), &format!("fx:{f2}"), &format!("window:{w}"), "opacity"] {
        assert!(text.contains(x), "{x}: {v}");
    }
    // a render stops before it writes a wrong picture (whether the place may be written into is not asked here)
    k.app.allow("place").unwrap();
    k.ok("render", json!({"op": "set", "job": "job:0", "values": {"location": "/nonexistent-volume/dir"}}));
    let c = k.ok("render", json!({"op": "check", "job": "job:0"}));
    for (kind, level) in all.iter().chain(&[("place", "error")]) {
        assert!(kinds(&c).contains(&(kind.to_string(), level.to_string())), "check does not see {kind}: {c}");
    }
    assert_eq!(c["ok"], false);
    // sound alone does not need any of the pictures' things
    k.ok("render", json!({"op": "set", "job": "job:0", "preset": "wav"}));
    let c = k.ok("render", json!({"op": "check", "job": "job:0"}));
    assert!(!kinds(&c).iter().any(|x| ["stabilisation", "mask", "lut", "font"].contains(&x.0.as_str())), "{c}");
    let e = k.no("render", json!({"op": "add", "path": "/nonexistent-volume/dir/x.wav", "start": false, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    assert!(e.contains("does not exist and cannot be made"), "{e}");
    // a project of an earlier version says what it lost
    let o = k.ok("render", json!({"op": "add", "start": false, "preset": "master_prores"}));
    assert!(o["warnings"].is_array(), "what keeps it from being right is said when it is queued: {o}");
}
/// N8: effects that do not apply are refused, with the place where they do.
#[test]
fn effects_of_the_wrong_kind_are_refused() {
    let k = kit();
    let e = k.no("fx", json!({"op": "add", "target": format!("clip:{}", k.v), "type": "compressor"}));
    assert!(e.contains("effect for sound") && e.contains(&format!("its sound is clip:{}", k.s)), "{e}");
    let e = k.no("fx", json!({"op": "add", "target": format!("clip:{}", k.s), "type": "glow"}));
    assert!(e.contains("effect for pictures") && e.contains(&format!("its picture is clip:{}", k.v)), "{e}");
    let a = k.ok("fx", json!({"op": "add", "target": format!("clip:{}", k.s), "type": "compressor"}));
    k.ok("fx", json!({"op": "add", "target": format!("clip:{}", k.v), "type": "glow"}));
    // a picture and its sound at once: the one it applies to
    let o = k.ok("fx", json!({"op": "add", "clips": [format!("clip:{}", k.v), format!("clip:{}", k.s)], "type": "gaussian_blur"}));
    assert!(o["fx"].as_array().unwrap().len() == 1 && warns(&o, "1 of 2 targets did not get it"), "{o}");
    for op in ["move", "copy"] {
        let e = k.no("fx", json!({"op": op, "fx": a["fx"][0], "target": format!("clip:{}", k.v)}));
        assert!(e.contains("effect for sound"), "{op}: {e}");
    }
    assert!(k.ok("project", json!({"op": "validate"}))["findings"].as_array().unwrap().iter().all(|f| f["kind"] != "effect"));
    // what is looked for may be a parameter of tracks
    let l = k.ok("fx", json!({"op": "list", "text": "duck"}));
    assert!(l["track_parameters"].as_array().unwrap().contains(&json!("duck_on")) && l["note"].as_str().unwrap().contains("param_set"), "{l}");
}
/// N9: keys outside of the clip, moves that stop, fonts, selectors.
#[test]
fn accepted_without_a_hint_no_more() {
    let k = kit();
    let t = format!("clip:{}", k.v);
    let o = k.ok("keyframe", json!({"op": "add", "target": t, "param": "opacity", "at": "60s", "value": 50}));
    assert!(warns(&o, "lie outside of what clip:") && warns(&o, "[0..50)"), "{o}");
    let o = k.ok("keyframe", json!({"op": "add", "target": t, "param": "opacity", "at": "1s", "value": 50}));
    assert!(o["warnings"].is_null(), "{o}");
    let o = k.ok("keyframe", json!({"op": "move", "target": t, "param": "opacity", "at": "1s", "to": "50s"}));
    assert!(warns(&o, "lie outside"), "{o}");
    let o = k.ok("keyframe", json!({"op": "edit", "edits": [{"target": t, "param": "zoom", "at": "30s", "add": true}]}));
    assert!(warns(&o, "lie outside"), "{o}");
    let o = k.ok("edit", json!({"op": "move", "clips": [t], "dt": "-10f"}));
    assert_eq!((o["requested_f"].as_i64(), o["applied_f"].as_i64(), o["clamped"].as_bool()), (Some(-10), Some(0), Some(true)), "{o}");
    assert!(o["stopped_by"].as_str().unwrap().contains("the timeline starts"), "{o}");
    let o = k.ok("edit", json!({"op": "move", "clips": [t], "dt": "10f"}));
    assert!(o["clamped"].is_null(), "{o}");
    let o = k.ok("title", json!({"op": "add", "text": "x", "at": "5s", "values": {"font": "NoSuchFontAnywhere"}}));
    assert!(warns(&o, "NoSuchFontAnywhere"), "{o}");
    let o = k.ok("title", json!({"op": "add", "text": "x", "at": "5s", "values": {"font": "Helvetica Neue"}}));
    assert!(!warns(&o, "font"), "{o}");
    for (s, why) in [("kind:foo", "media, title"), ("space:nope", "Similar"), ("label:pinkish", "label color")] {
        let e = k.no("select", json!({"clips": [s]}));
        assert!(e.contains(why), "{s}: {e}");
    }
    assert_eq!(k.ok("select", json!({"clips": ["kind:media and label:none"]}))["count"], 2);
}
/// N11: what may be covered is not what stops a trim.
#[test]
fn the_reason_of_a_stop_is_the_reason() {
    let k = kit();
    // a neighbour in front, and three frames of head
    let s = k.seq();
    let mut p = (*k.app.project()).clone();
    let r = s.rate;
    let (a, b) = (p.new_id(), p.new_id());
    let m = s.clip(k.v).unwrap().media;
    let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: a, media: m, dur: r.from_frame(20), ..Default::default() }), Arc::new(Clip { id: b, media: m, start: r.from_frame(20), dur: r.from_frame(20), src_in: r.from_frame(3), ..Default::default() })], ..Default::default() };
    p.seq_mut(s.id).unwrap().audio.push(Arc::new(t));
    k.app.engine.doc.reset(p);
    let trim = |over: bool| k.ok("trim", json!({"op": "resize", "clip": format!("clip:{b}"), "edge": "head", "delta": "-12f", "overwrite": over, "dry_run": true}));
    let o = trim(true);
    assert_eq!(o["applied_f"], -3, "{o}");
    assert!(o["stopped_by"].as_str().unwrap().contains("media of clip:"), "{o}");
    assert!(trim(false)["stopped_by"].as_str().unwrap().contains(&format!("clip:{a}")));
}
/// S5, S17 and the errors of the second run.
#[test]
fn words_that_lead_on() {
    let k = kit();
    let e = k.no("param_set", json!({"target": "track:A2", "values": {"duck_source": 1}}));
    assert!(e.contains("A1, A2"), "a number would count from 0: {e}");
    assert!(k.no("param_set", json!({"target": "track:A1", "values": {"duck_source": "A1"}})).contains("itself"));
    let o = k.ok("param_set", json!({"target": "track:A2", "values": {"duck_source": "A1"}}));
    assert!(!o["diff"].to_string().contains("0→"), "tracks are named in the diff: {o}");
    assert!(k.no("media_get", json!({"ids": ["media:999"]})).contains("no media:999"));
    assert!(k.no("param_get", json!({"target": "app"})).contains("clip:12"));
    let e = k.no("param_set", json!({"target": "track:A1", "values": {"fade_in": "5f"}}));
    assert!(e.contains("track:A1 and audio"), "{e}");
    k.ok("param_set", json!({"targets": ["track:A1 and audio"], "values": {"fade_in": "5f"}}));
    // other names of arguments are read, for the tool's own too
    let o = k.ok("edit", json!({"op": "insert_gap", "time": "1s", "duration": "5f"}));
    assert!(warns(&o, "no time was opened"), "{o}");
    assert!(k.ok("edit", json!({"op": "insert_gap", "time": "0s", "duration": "5f", "dry_run": true}))["warnings"].is_null());
    k.ok("trim", json!({"op": "resize", "clips": [format!("clip:{}", k.v)], "edge": "tail", "offset": "-5f"}));
    assert!(k.no("edit", json!({"op": "insert_gap", "at": "1s", "wrong": 1})).contains("unknown argument 'wrong'"));
    assert!(k.no("frame_get", json!({"op": "frame", "path": "/tmp/x.png"})).contains("frame_save"));
    // what a change of rate does to lengths is counted in the frames of each side
    let o = k.ok("project_settings", json!({"op": "set", "values": {"timeline_rate": "50"}}));
    assert!(o["diff"].to_string().contains("rate 25→50") && !o["diff"].to_string().contains("→[0.."), "{o}");
    // a comparison has the digits that mean something
    assert!(k.no("frame_compare", json!({"a": "0s", "b": "1s"})).contains("no picture"), "the media of this kit are not there");
    let d = dir("compare");
    let file = |n: &str, k: f32| {
        let px = (0..64 * 36).map(|i| [i as f32 / 2304.0 * k, 0.4, 0.3 * k, 1.0]).collect();
        let p = d.join(n);
        pn_media::save_image(&p, &pn_media::Image { w: 64, h: 36, px, color_space: "rec709".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        p
    };
    let c = k.run("frame_compare", json!({"a": file("a.png", 1.0), "b": file("b.png", 0.83)})).unwrap().json;
    assert!(c.to_string().len() < 900 && !c.to_string().contains("000000001"), "{c}");
}
/// N7 (a): what a project of an earlier version loses is said when it is opened, checked and read.
#[test]
fn what_an_old_project_loses_is_said() {
    let k = kit();
    let d = dir("old");
    let f = d.join("old.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let s = v["sequences"].as_object_mut().unwrap().values_mut().next().unwrap();
    s["video"][0]["clips"][0]["stabilization"] = json!("/Users/me/Library/Caches/Pounce/stab/1.bin");
    k.ok("project", json!({"op": "new", "name": "n", "discard": true}));
    std::fs::write(&f, v.to_string()).unwrap();
    let o = k.ok("project", json!({"op": "open", "path": f}));
    assert!(o["notes"].to_string().contains("stabilise them again"), "{o}");
    assert!(k.ok("project", json!({"op": "validate"}))["notes"].to_string().contains("stabilise"));
    assert!(k.ok("project_get", json!({"fields": ["project"]}))["project"]["notes"].to_string().contains("stabilise"));
    std::fs::remove_dir_all(&d).unwrap();
}
