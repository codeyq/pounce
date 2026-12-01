//! Media that are missing, or must not be read, are said by the plain checks (Z7): `render check` and `render validate` without `deep`, and
//! `project validate`, also when the media are only inside of a compound. Nothing is decoded and nothing is written.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
struct Stage {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A project with one picture and one sound, each a file of its own, and one timeline.
fn stage(name: &str) -> Stage {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/gone-inside").join(format!("{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let px = (0..64 * 36).map(|i| [(i % 64) as f32 / 64.0, 0.4, 0.5, 1.0]).collect();
    pn_media::save_image(
        &dir.join("a.png"),
        &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() },
        pn_media::ImageFormat::Png8,
        1.0,
    )
    .unwrap();
    let s: Vec<f32> = (0..48000 * 10).flat_map(|i| [0.2 * (i as f32 * 0.03).sin(); 2]).collect();
    pn_media::write_wav(&dir.join("v.wav"), 48000, 2, 24, &s).unwrap();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 36], "discard": true}));
    ok(&app, "media_import", json!({"paths": [dir.join("a.png"), dir.join("v.wav")]}));
    ok(&app, "timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36]}));
    Stage { app, dir }
}
impl Stage {
    fn media(&self, name: &str) -> String {
        format!("media:{}", self.app.project().media.values().find(|m| m.name == name).unwrap().id)
    }
    fn place(&self, name: &str, at: &str, dur: &str) -> String {
        let o = ok(
            &self.app,
            "place",
            json!({"source": {"media": self.media(name), "in": 0, "duration": dur}, "mode": "overwrite", "at": at, "track": "V1", "audio_track": "A1"}),
        );
        o["video"][0].as_str().or(o["audio"][0].as_str()).unwrap().into()
    }
    fn nest(&self, clips: &[&str], name: &str) -> String {
        ok(&self.app, "compound", json!({"op": "create", "clips": clips, "name": name}))["clip"].as_str().unwrap().into()
    }
    fn gone(&self, name: &str) {
        std::fs::remove_file(self.dir.join(name)).unwrap()
    }
    fn forbid(&self, name: &str) {
        std::fs::set_permissions(self.dir.join(name), std::fs::Permissions::from_mode(0o0)).unwrap()
    }
    fn check(&self) -> Value {
        ok(&self.app, "render", json!({"op": "check", "job": "job:0"}))
    }
    fn validate(&self, more: Value) -> Value {
        let mut a = json!({"op": "validate", "path": self.dir.join("x.mov"), "settings": {"codec": "prores422"}});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ok(&self.app, "render", a)
    }
    /// All three say it of `name`: the kind of the finding, the word of the fault, inside of what.
    #[track_caller]
    fn says(&self, kind: &str, fault: &str, name: &str, inside: &str) {
        let c = self.check();
        let f =
            c["findings"].as_array().unwrap().iter().find(|f| f["kind"] == kind).unwrap_or_else(|| panic!("check: no finding {kind}: {c}"));
        assert!(
            c["ok"] == false && f["level"] == "error" && f["names"] == json!([name]) && f["message"].as_str().unwrap().contains(inside),
            "check: {c}"
        );
        let v = self.validate(json!({}));
        let g = &v["offline_media"][0];
        assert!(
            v["ok"] == false && g["name"] == name && g["fault"] == fault && g["inside"].as_str().unwrap_or("").contains(inside),
            "render validate: {v}"
        );
        let v = ok(&self.app, "project", json!({"op": "validate"}));
        assert!(v["ok"] == false, "project validate: {v}");
        let f = v["findings"].as_array().unwrap().iter().find(|f| f["kind"] == kind).unwrap_or_else(|| panic!("project validate: {v}"));
        assert!(f["names"] == json!([name]) && f["timeline"].as_str().is_some(), "project validate: {v}");
        let o =
            v["offline_media"].as_array().unwrap().iter().find(|o| o["name"] == name).unwrap_or_else(|| panic!("project validate: {v}"));
        assert!(o["fault"] == fault && !o["used_in"].as_array().unwrap().is_empty(), "project validate: {v}");
    }
    /// None of the three says anything of media.
    #[track_caller]
    fn silent(&self) {
        let c = self.check();
        assert!(c["findings"].as_array().unwrap().iter().all(|f| f["kind"] != "offline" && f["kind"] != "forbidden"), "check: {c}");
        let v = self.validate(json!({}));
        assert!(v["ok"] == true && v["offline_media"] == json!([]), "render validate: {v}");
    }
}
#[test]
fn a_project_that_is_whole_has_nothing() {
    let s = stage("whole");
    let a = s.place("a.png", "0", "2s");
    s.place("v.wav", "0", "2s");
    s.nest(&[&a], "Nest");
    s.silent();
    let v = ok(&s.app, "project", json!({"op": "validate"}));
    assert!(v["ok"] == true && v["offline_media"].is_null(), "{v}");
}
#[test]
fn a_picture_that_is_missing() {
    let s = stage("picture");
    s.place("a.png", "0", "2s");
    s.gone("a.png");
    s.says("offline", "missing", "a.png", "");
}
#[test]
fn only_inside_of_a_compound() {
    let s = stage("nest");
    let a = s.place("a.png", "0", "2s");
    s.nest(&[&a], "Nest");
    s.gone("a.png");
    s.says("offline", "missing", "a.png", "Nest");
    // and nothing is rendered of it
    let j = ok(&s.app, "render", json!({"op": "add", "path": s.dir.join("x.mov"), "settings": {"codec": "prores422"}, "start": false}));
    let e = format!("{:#}", run(&s.app, "render", json!({"op": "start", "job": j["job"]})).unwrap_err());
    assert!(e.contains("a.png") && !s.dir.join("x.mov").exists(), "{e}");
}
#[test]
fn inside_of_a_compound_inside_of_another() {
    let s = stage("deep");
    let a = s.place("a.png", "0", "2s");
    let n = s.nest(&[&a], "Inner");
    s.nest(&[&n], "Outer");
    s.gone("a.png");
    // named by the clip that lies on the timeline
    s.says("offline", "missing", "a.png", "Outer");
}
#[test]
fn a_sound_inside_of_a_compound() {
    let s = stage("sound");
    let a = s.place("v.wav", "0", "2s");
    s.nest(&[&a], "Nest");
    s.gone("v.wav");
    s.says("offline", "missing", "v.wav", "Nest");
}
#[test]
fn what_must_not_be_read() {
    for nested in [false, true] {
        for name in ["a.png", "v.wav"] {
            let s = stage(&format!("forbidden-{nested}-{name}"));
            let a = s.place(name, "0", "2s");
            if nested {
                s.nest(&[&a], "Nest");
            }
            s.forbid(name);
            s.says("forbidden", "forbidden", name, if nested { "Nest" } else { "" });
        }
    }
}
#[test]
fn what_is_not_shown_is_no_fault_of_a_render() {
    // beyond the range
    let s = stage("range");
    s.place("a.png", "0", "2s");
    let v = s.place("v.wav", "4s", "2s");
    s.nest(&[&v], "Late");
    s.gone("v.wav");
    s.says("offline", "missing", "v.wav", "Late");
    assert_eq!(s.validate(json!({"to": "3s"}))["ok"], true);
    assert_eq!(s.validate(json!({"to": "5s"}))["offline_media"][0]["at"], "00:00:04:00");
    ok(&s.app, "timeline", json!({"op": "set_range", "in": "0", "out": "3s"}));
    s.silent();
    ok(&s.app, "timeline", json!({"op": "clear_range"}));
    // disabled, muted
    let id = s.app.project().active().unwrap().tracks().flat_map(|t| t.clips.clone()).find(|c| c.name == "Late").unwrap().id;
    ok(&s.app, "edit", json!({"op": "disable", "clips": [format!("clip:{id}")]}));
    s.silent();
    // the project is not whole all the same: the timeline of the compound uses it
    let v = ok(&s.app, "project", json!({"op": "validate"}));
    assert!(v["ok"] == false && v["offline_media"][0]["name"] == "v.wav", "{v}");
    // used nowhere: listed, and nothing is wrong with what is there
    let s = stage("unused");
    s.place("a.png", "0", "2s");
    s.gone("v.wav");
    s.silent();
    let v = ok(&s.app, "project", json!({"op": "validate"}));
    assert!(v["ok"] == true && v["offline_media"][0]["fault"] == "missing" && v["offline_media"][0]["used_in"] == json!([]), "{v}");
}
/// Only the part of a compound that shows counts, whatever its speed and direction.
#[test]
fn the_part_of_a_compound_that_shows() {
    for (speed, reverse) in [(1.0, false), (2.0, false), (0.5, false), (1.0, true), (2.0, true)] {
        let s = stage(&format!("part-{speed}-{reverse}"));
        // the sound is in the second half of it
        ok(
            &s.app,
            "place",
            json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "overwrite", "at": "0", "track": "V1"}),
        );
        let a = s.place("a.png", "4s", "4s");
        let first = s.app.project().active().unwrap().video[0].clips[0].id;
        let n = s.nest(&[&format!("clip:{first}"), &a], "Nest");
        if speed != 1.0 || reverse {
            ok(&s.app, "speed", json!({"op": "set", "clips": [n], "speed": speed, "reverse": reverse}));
        }
        s.gone("a.png");
        let len = 8.0 / speed;
        let part = |from: f64, to: f64| {
            let v = s.validate(json!({"from": from, "to": to}));
            (v["ok"].as_bool().unwrap(), v["offline_media"][0]["at"].clone())
        };
        let (gone, fine) = if reverse { ((0.0, len / 2.0), (len / 2.0, len)) } else { ((len / 2.0, len), (0.0, len / 2.0)) };
        assert!(!part(gone.0, gone.1).0, "speed {speed} reverse {reverse}");
        assert!(part(fine.0, fine.1).0, "speed {speed} reverse {reverse}");
        if !reverse {
            let tc = FrameRate::new(25, 1).timecode((len / 2.0 * 25.0).round() as i64, false);
            assert_eq!(part(0.0, len), (false, json!(tc)), "speed {speed}: where it begins");
        }
    }
}
/// Of a multicam clip the angle that shows.
#[test]
fn the_angle_that_shows() {
    let s = stage("angle");
    std::fs::copy(s.dir.join("a.png"), s.dir.join("b.png")).unwrap();
    ok(&s.app, "media_import", json!({"paths": [s.dir.join("b.png")]}));
    let m =
        ok(&s.app, "compound", json!({"op": "multicam", "media": [s.media("a.png"), s.media("b.png")], "offsets": [0, 0], "name": "Cams"}));
    let o = ok(
        &s.app,
        "place",
        json!({"source": {"kind": "multicam", "timeline": m["timeline"], "duration": "2s"}, "mode": "overwrite", "at": "0", "track": "V1"}),
    );
    let clip = o["video"][0].as_str().unwrap().to_string();
    let angle = |i: u32| ok(&s.app, "compound", json!({"op": "switch", "clip": clip, "angle": i, "cut": false}));
    s.gone("b.png");
    angle(0);
    s.silent();
    angle(1);
    s.says("offline", "missing", "b.png", "Cams");
}
/// What is known of the media inside of a compound is said where the clips are listed.
#[test]
fn the_list_of_clips_says_it_too() {
    let s = stage("list");
    let a = s.place("a.png", "0", "2s");
    let n = s.nest(&[&a], "Nest");
    assert!(ok(&s.app, "timeline_get", json!({}))["damaged_media"].is_null());
    let id = s.app.project().media.values().find(|m| m.name == "a.png").unwrap().id;
    s.app
        .engine
        .doc
        .edit("gone", "", |p| {
            p.media_mut(id)?.offline = true;
            Ok(())
        })
        .unwrap();
    let o = ok(&s.app, "timeline_get", json!({}));
    let d = &o["damaged_media"][0];
    assert!(
        d["clip"] == n && d["state"] == "offline" && d["inside"].as_str().unwrap().contains("a.png") && d["at"] == "00:00:00:00",
        "{o}"
    );
    // the project counts it as gone: so do the checks, although a file lies there
    s.says("offline", "missing", "a.png", "Nest");
}
