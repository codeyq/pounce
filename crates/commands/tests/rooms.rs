//! afx-reverb, the room that is imported: a convolution takes a sound file or a media item, refuses what cannot be one, is heard, is checked for before a
//! render, goes along in a package and is found again where it was moved to.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-room-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let mut click = vec![0f32; 48000 * 2];
    (click[0], click[1]) = (0.5, 0.5);
    pn_audio::offline::write_wav(&d.join("in.wav"), 48000, 2, 32, &click).unwrap();
    // a room: the sound again after a tenth of a second
    let mut room = vec![0f32; 4801];
    (room[0], room[4800]) = (1.0, 0.5);
    pn_audio::offline::write_wav(&d.join("room.wav"), 48000, 1, 32, &room).unwrap();
    pn_audio::offline::write_wav(&d.join("long.wav"), 8000, 1, 16, &vec![0.1; 8000 * 25]).unwrap();
    pn_audio::offline::write_wav(&d.join("three.wav"), 48000, 3, 16, &[0.1; 300]).unwrap();
    std::fs::write(d.join("words.txt"), "no sound").unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    for (id, n, secs) in [(7, "in.wav", 1.0), (8, "room.wav", 4801.0 / 48000.0)] {
        let dur = Time::from_secs(secs);
        let audio = vec![AudioStream { codec: "pcm".into(), channels: if id == 7 { 2 } else { 1 }, sample_rate: 48000, duration: dur, ..Default::default() }];
        p.add_media(MediaItem { id, name: n.into(), path: d.join(n).to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    }
    p.add_media(MediaItem { id: 9, name: "picture.png".into(), path: d.join("picture.png").to_string_lossy().into(), ..Default::default() });
    let t = Track { id: 20, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: 120, media: 7, dur: Time::SECOND, ..Default::default() })], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![Arc::new(t)], buses: vec![Arc::new(Bus { id: 60, name: "Verb".into(), ..Default::default() })], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn path(&self, n: &str) -> String {
        self.d.join(n).to_string_lossy().into_owned()
    }
    fn ir(&self, i: usize) -> String {
        self.app.project().active().unwrap().audio[0].afx[i].params.text("ir").to_string()
    }
    fn heard(&self) -> Vec<f32> {
        let p = self.app.project();
        let q = p.active().unwrap().clone();
        let mut x = vec![0f32; 48000 * 2];
        pn_audio::OfflineMix::new(&p, &q, 48000, self.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
        x.iter().step_by(2).copied().collect()
    }
}
/// A path, an item of the pool, none; one that cannot be is refused and nothing is put on; it is heard where it is put, and on a bus.
#[test]
fn a_room_is_a_sound_file() {
    let k = kit("file");
    let all = json!({"mix": 100, "normalize": false});
    let with = |ir: Value| { let mut v = all.clone(); v["ir"] = ir; v };
    for ir in [json!(k.path("room.wav")), json!("media:8")] {
        let o = k.run("fx", json!({"op": "add", "target": "track:A1", "type": "convolution", "values": with(ir)}));
        assert_eq!(k.ir(0), k.path("room.wav"), "{o}");
        let y = k.heard();
        assert!((y[0] - 0.5).abs() < 1e-4 && (y[4800] - 0.25).abs() < 1e-4, "{} {}", y[0], y[4800]);
        let shown = k.run("param_get", json!({"target": o["fx"][0], "params": ["ir"]}));
        assert!(shown.to_string().contains("room.wav"), "{shown}");
        k.run("fx", json!({"op": "clear", "target": "track:A1"}));
    }
    let o = k.run("fx", json!({"op": "add", "target": "bus:Verb", "type": "convolution", "values": with(json!("media:8"))}));
    k.run("audio_bus", json!({"op": "route", "sources": ["track:A1"], "to": "bus:Verb"}));
    assert!((k.heard()[4800] - 0.25).abs() < 1e-4);
    // another one, and none
    let fx = o["fx"][0].clone();
    k.run("param_set", json!({"target": fx, "values": {"ir": ""}}));
    let y = k.heard();
    assert!(y[4800] == 0.0, "nothing is there");
    k.run("param_set", json!({"target": fx, "values": {"ir": k.path("room.wav")}}));
    let before = k.app.project();
    for (ir, why) in [
        (json!(k.path("gone.wav")), "gone.wav"),
        (json!(k.path("words.txt")), "words.txt"),
        (json!(k.path("long.wav")), "at most 20 seconds"),
        (json!(k.path("three.wav")), "one, two or four channels"),
        (json!("media:77"), "no media:77"),
        (json!("media:9"), "has no sound"),
        (json!(3), "expected the path"),
    ] {
        for (tool, v) in [("param_set", json!({"target": fx, "values": {"ir": ir}})), ("fx", json!({"op": "add", "target": "track:A1", "type": "convolution", "values": {"ir": ir}}))] {
            let e = k.call(tool, v.clone()).err().unwrap_or_else(|| panic!("{tool} {v} went through"));
            assert!(e.contains(why), "{tool} {v}: {e}");
            assert!(k.app.project() == before, "{v}");
        }
    }
    // a rehearsal does nothing
    k.run("fx", json!({"op": "add", "target": "track:A1", "type": "convolution", "values": {"ir": "media:8"}, "dry_run": true}));
    assert!(k.app.project() == before);
}
/// A room that is not there any more is found before a render, is named by what is wrong with the project, and a render says it; left out, it goes.
#[test]
fn a_room_that_is_gone_is_told() {
    let k = kit("gone");
    let o = k.run("fx", json!({"op": "add", "target": "track:A1", "type": "convolution", "values": {"ir": "media:8"}}));
    let fx = o["fx"][0].clone();
    let check = |k: &Kit| k.run("render", json!({"op": "check", "job": "job:0"})).to_string();
    assert!(!check(&k).contains("impulse"), "{}", check(&k));
    std::fs::rename(k.d.join("room.wav"), k.d.join("moved.wav")).unwrap();
    let c = check(&k);
    assert!(c.contains("impulse_response") && c.contains("room.wav is not there"), "{c}");
    let all = k.run("project_check", json!({"op": "report"})).to_string();
    assert!(all.contains("impulse_response"), "{all}");
    let job = json!({"op": "add", "path": k.path("out.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}});
    let e = k.call("render", job.clone()).unwrap_err();
    assert!(e.contains("room.wav is not there"), "{e}");
    // although that was found: the render says it too, and writes nothing
    let mut late = job.clone();
    late["start"] = json!(false);
    let o = k.run("render", late);
    k.run("render", json!({"op": "start", "job": o["job"], "force": true}));
    let w = k.run("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
    assert!(w["state"] == "failed" && w.to_string().contains("room.wav") && !k.d.join("out.wav").exists(), "{w}");
    k.run("fx", json!({"op": "disable", "fx": fx}));
    assert!(!check(&k).contains("impulse"), "{}", check(&k));
    let o = k.run("render", job);
    assert_eq!(k.run("job", json!({"op": "wait", "job": o["job"], "timeout": 25}))["state"], "done");
}
/// The file of a room goes along in a package, and the project there names it there.
#[test]
fn a_room_goes_along() {
    let k = kit("along");
    k.run("fx", json!({"op": "add", "target": "track:A1", "type": "convolution", "values": {"ir": k.path("room.wav")}}));
    k.app.engine.doc.edit("out", "", |p| { p.media.remove(&8); Ok(()) }).unwrap();
    let all = pn_model::places::list(&k.app.project());
    assert_eq!(all.get(&(pn_model::places::Place::Response, k.path("room.wav"))), Some(&1));
    let o = pn_engine::carry::package::prepare(&k.app.project(), &pn_engine::carry::package::Options::new(pn_engine::carry::package::With::Originals), &|_, _| None).unwrap();
    let names: Vec<&str> = o.copies.iter().map(|f| f.item.path.as_str()).collect();
    assert!(names.contains(&"Rooms/room.wav"), "{names:?}");
    assert!(o.copies.iter().any(|c| c.from == k.d.join("room.wav")));
    assert_eq!(o.project.active().unwrap().audio[0].afx[0].params.text("ir"), "Rooms/room.wav");
    // and it is renamed like everything that a project names
    let mut p = Project::clone(&k.app.project());
    assert!(pn_model::places::rename(&mut p, |_, s| s.contains("room.wav").then(|| "/elsewhere/room.wav".into())) == 1);
    assert_eq!(p.active().unwrap().audio[0].afx[0].params.text("ir"), "/elsewhere/room.wav");
}
