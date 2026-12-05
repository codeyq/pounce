//! `color_manage(op=input_lut)`, step 5 of the M1 demo: a LUT as the camera transform, for media or single clips. It is what media_set(op=transform)
//! and grade(op=pipeline) do, and it says which space it assumes the LUT expects, and why.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    media: String,
    clip: String,
    other: String,
    title: String,
    dir: PathBuf,
}
/// An N-Log recording, in a timeline twice, and a title.
fn kit(name: &str) -> Kit {
    let dir = std::env::temp_dir().join(format!("pn-input-lut-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let cube = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    for n in ["plain.cube", "DLog-M_to_Rec709.cube", "other.cube"] {
        std::fs::write(dir.join(n), cube).unwrap();
    }
    let r = FrameRate::new(25, 1);
    let dur = Time::SECOND * 60;
    let mut p = Project::default();
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let info = MediaInfo { duration: dur, video: vec![video], ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, color_space_override: "nlog".into(), ..Default::default() });
    let s = edit::new_sequence(&mut p, "one", r, 64, 64, 2, 2).unwrap();
    p.active_sequence = s;
    let src = edit::SourceSpec { media, src_in: Some(Time::SECOND), src_out: Some(Time::SECOND * 5), ..Default::default() };
    let mut at = || edit::place(&mut p, s, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    let (a, b) = (at(), at());
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let mut k = Kit { app, media: format!("media:{media}"), clip: format!("clip:{a}"), other: format!("clip:{b}"), title: String::new(), dir };
    k.title = k.ok("title", json!({"op": "add", "text": "t", "at": 20, "dur": 2}))["clip"].as_str().unwrap().to_string();
    k
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn lut(&self, n: &str) -> String {
        self.dir.join(n).to_string_lossy().into_owned()
    }
    /// op=input_lut with these arguments besides.
    fn set(&self, a: Value) -> Result<Value> {
        let mut v = json!({"op": "input_lut"});
        v.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        self.run("color_manage", v)
    }
    fn of_media(&self) -> ColorPipeline {
        self.app.project().media.values().next().unwrap().pipeline.clone()
    }
    fn of_clip(&self, c: &str) -> Option<ColorPipeline> {
        let id = c[5..].parse().unwrap();
        self.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap().grade.as_ref().map(|g| g.pipeline.clone())
    }
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
#[test]
fn it_says_what_it_assumes() {
    let k = kit("says");
    let plain = k.lut("plain.cube");
    // nothing says which space the LUT expects
    let o = k.set(json!({"ids": [k.media], "lut": plain})).unwrap();
    let l = &o["luts"][0];
    assert_eq!((&l["media"], &l["space"], &l["assumes"], &l["converted"], &l["emits"]), (&json!(k.media), &json!("nlog"), &json!("nlog"), &json!(false), &json!("rec709")), "{o}");
    assert!(l["because"].as_str().unwrap().contains("own space"), "{o}");
    // its name does: the picture is converted to it
    let o = k.set(json!({"ids": [k.media], "lut": k.lut("DLog-M_to_Rec709.cube")})).unwrap();
    assert_eq!((&o["luts"][0]["assumes"], &o["luts"][0]["converted"]), (&json!("dlogm"), &json!(true)), "{o}");
    assert!(o["luts"][0]["because"].as_str().unwrap().contains("name"), "{o}");
    // it is declared; in the words of the demo, and what was declared for the LUT before does not go on
    let o = k.set(json!({"ids": [k.media], "path": plain, "in": "slog3_sgamut3cine", "out": "rec709_g24"})).unwrap();
    assert_eq!((&o["luts"][0]["assumes"], &o["luts"][0]["because"], &o["luts"][0]["emits"]), (&json!("slog3-sgamut3cine"), &json!("lut_input"), &json!("rec709")), "{o}");
    let o = k.set(json!({"ids": [k.media], "lut": k.lut("other.cube")})).unwrap();
    assert_eq!(o["luts"][0]["assumes"], "nlog", "{o}");
    // the same one again keeps what was declared
    k.set(json!({"ids": [k.media], "lut": plain, "lut_input": "dlogm"})).unwrap();
    let o = k.set(json!({"ids": [k.media], "lut": plain, "lut_mix": 0.5})).unwrap();
    assert_eq!((&o["luts"][0]["assumes"], &o["luts"][0]["mix"]), (&json!("dlogm"), &json!(0.5)), "{o}");
    let o = k.set(json!({"ids": [k.media], "lut": plain, "lut_input": "native"})).unwrap();
    assert_eq!((&o["luts"][0]["assumes"], &o["luts"][0]["converted"]), (&json!("nlog"), &json!(false)), "{o}");
}
/// The names under which these arguments were always read too, though other operations of the tool have arguments of that name; with both, one is refused.
#[test]
fn other_names_are_read() {
    let k = kit("names");
    let lut = k.lut("plain.cube");
    let o = k.set(json!({"media": k.media, "path": lut})).unwrap();
    assert_eq!(o["luts"][0]["media"], json!(k.media), "{o}");
    k.run("color_manage", json!({"op": "input", "media": k.media, "space": "nlog"})).unwrap();
    k.run("color_manage", json!({"op": "rule_set", "match": "nlog", "path": lut})).unwrap();
    assert!(k.app.project().camera_rules[0].pipeline.lut.ends_with("plain.cube"));
    let e = format!("{:#}", k.set(json!({"ids": [k.media], "lut": lut, "path": lut})).unwrap_err());
    assert!(e.contains("does not take path"), "{e}");
}
#[test]
fn it_does_what_the_others_do() {
    let k = kit("same");
    let lut = k.lut("plain.cube");
    let args = |more: Value| {
        let mut v = json!({"lut": lut, "lut_input": "dlogm", "lut_output": "display-p3", "lut_mix": 0.75});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    k.ok("media_set", args(json!({"op": "transform", "ids": [k.media], "mode": "lut"})));
    let want = k.of_media();
    assert_eq!((want.mode, want.lut.as_str(), want.lut_mix), (PipelineMode::Lut, lut.as_str(), 0.75));
    k.ok("history", json!({"op": "undo"}));
    assert_ne!(k.of_media(), want);
    let steps = k.app.engine.doc.history().len();
    k.set(args(json!({"ids": [k.media]}))).unwrap();
    assert_eq!((k.of_media(), k.app.engine.doc.history().len()), (want.clone(), steps), "one step, in the place of the one that was undone");
    // a clip: its own, the other one and the media keep theirs
    k.set(json!({"ids": [k.media], "lut": ""})).unwrap();
    let none = k.of_media();
    // (grade has no lut_mix)
    let plain = |more: Value| {
        let mut v = args(more);
        v.as_object_mut().unwrap().shift_remove("lut_mix");
        v
    };
    k.ok("grade", plain(json!({"op": "pipeline", "clips": [k.clip], "mode": "lut"})));
    let of_grade = k.of_clip(&k.clip).unwrap();
    k.ok("history", json!({"op": "undo"}));
    let o = k.set(plain(json!({"clips": [k.clip]}))).unwrap();
    assert_eq!((k.of_clip(&k.clip).unwrap(), &o["luts"][0]["clip"]), (of_grade, &json!(k.clip)));
    assert_eq!((k.of_media(), k.of_clip(&k.other).unwrap_or_default().lut), (none, String::new()));
    // both at once, and rehearsed
    let rev = k.app.engine.doc.revision();
    let o = k.set(json!({"ids": [k.media], "clips": [k.clip, k.other], "lut": lut, "dry_run": true})).unwrap();
    assert_eq!((o["luts"].as_array().unwrap().len(), k.app.engine.doc.revision()), (3, rev), "{o}");
}
#[test]
fn it_is_taken_away_and_the_look_stays() {
    let k = kit("away");
    k.ok("media_set", json!({"op": "transform", "ids": [k.media], "look": k.lut("other.cube"), "look_mix": 0.3}));
    let before = k.of_media();
    k.set(json!({"ids": [k.media], "lut": k.lut("plain.cube"), "lut_input": "dlogm"})).unwrap();
    assert_eq!((k.of_media().look, k.of_media().look_mix), (before.look.clone(), before.look_mix));
    let o = k.set(json!({"ids": [k.media], "lut": ""})).unwrap();
    assert!(k.of_media() == before, "{:?}", k.of_media());
    assert_eq!((&o["luts"][0]["space"], o["luts"][0]["assumes"].is_null()), (&json!("nlog"), true), "{o}");
}
#[test]
fn what_is_wrong_is_said() {
    let k = kit("wrong");
    let lut = k.lut("plain.cube");
    for (a, why) in [
        (json!({"ids": [k.media]}), "lut is required"),
        (json!({"lut": lut}), "give ids (media) or clips"),
        (json!({"ids": ["media:999"], "lut": lut}), "999"),
        (json!({"ids": [k.media], "lut": k.lut("missing.cube")}), "missing.cube"),
        (json!({"ids": [k.media], "lut": lut, "lut_input": "foo"}), "unknown color space 'foo'"),
        (json!({"ids": [k.media], "lut": lut, "lut_mix": 3}), "lut_mix"),
        (json!({"ids": [k.media], "lut": lut, "mode": "managed"}), "mode"),
        (json!({"clips": [k.title], "lut": lut}), "shows no media"),
    ] {
        let rev = k.app.engine.doc.revision();
        let e = format!("{:#}", k.set(a.clone()).expect_err(&a.to_string()));
        assert!(e.contains(why), "{a}: {e}");
        assert_eq!(k.app.engine.doc.revision(), rev);
    }
}
