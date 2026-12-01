//! S2 and S5 of the eighth V-6 review: clips that reach behind the end of their media are named, however they came to it, and what is broken is a
//! finding of every check. Nothing here needs the hardware encoder.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn fixtures() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn room(n: &str) -> PathBuf {
    let d = fixtures().join("out").join(format!("{}-behind-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_cache_dir(Some(fixtures().join("cache"))));
    d
}
fn wav(p: &Path, secs: f64) {
    let v: Vec<f32> = (0..(secs * 48000.0) as usize * 2).map(|i| 0.3 * (i as f32 * 0.03).sin()).collect();
    pn_media::write_wav(p, 48000, 2, 16, &v).unwrap()
}
/// A movie of so many seconds; None without ffmpeg.
fn movie(secs: f64) -> Option<PathBuf> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let p = fixtures().join(format!("behind-{secs}.mp4"));
    if !p.exists() {
        let tmp = fixtures().join(format!("tmp{}-behind.mp4", std::process::id()));
        let t = secs.to_string();
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=320x180:rate=25", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", &t])
            .args(["-threads", "4", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "12", "-c:a", "aac", "-movflags", "faststart"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        std::fs::rename(&tmp, &p).unwrap();
    }
    Some(p)
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
struct Rig {
    d: PathBuf,
    app: Arc<App>,
    media: Id,
    /// Ten seconds lie under this name, and five seconds are beside it.
    file: PathBuf,
    next: PathBuf,
}
impl Rig {
    fn new(n: &str) -> Option<Rig> {
        let d = room(n);
        let (file, next) = (d.join("a.mp4"), d.join("five.mp4"));
        std::fs::copy(movie(10.0)?, &file).unwrap();
        std::fs::copy(movie(5.0)?, &next).unwrap();
        let app = App::new(Engine::new());
        call(&app, "media_import", json!({"paths": [file]}));
        let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
        call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
        // 1 to 9 s of it are used
        call(&app, "edit", json!({"op": "extract", "from": "9s", "to": "10s"}));
        call(&app, "edit", json!({"op": "extract", "from": "0s", "to": "1s"}));
        Some(Rig { d, app, media, file, next })
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        call(&self.app, tool, a)
    }
    fn media(&self) -> String {
        format!("media:{}", self.media)
    }
    fn clips(&self) -> Vec<ClipRef> {
        self.app.engine.active().unwrap().tracks().flat_map(|t| t.clips.clone()).collect()
    }
    fn check(&self, deep: bool) -> Value {
        self.call("render", json!({"op": "check", "job": "job:0", "deep": deep}))
    }
    fn validate(&self) -> Value {
        self.call("project", json!({"op": "validate"}))
    }
    /// A shorter recording takes the place, and is taken as it is.
    fn shorten(&self) -> Value {
        std::fs::copy(&self.next, &self.file).unwrap();
        self.call("media_relink", json!({"op": "set", "id": self.media(), "path": self.file}))
    }
    /// Everything says of these clips that they reach behind the end at `end` by `by` seconds.
    fn said(&self, clips: &[Id], end: f64, by: f64, what: &str) {
        for (w, o) in [("check", self.check(false)), ("check deep", self.check(true)), ("validate", self.validate())] {
            let f: Vec<&Value> = o["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "short").collect();
            assert!(!f.is_empty() && f.iter().all(|f| f["level"] == "error") && o["ok"] == json!(false), "{what}, {w}: {o}");
            let t = json!(f).to_string();
            for c in clips {
                assert!(t.contains(&format!("clip:{c} ")), "{what}, {w}: clip:{c} is not named: {t}");
            }
            assert!(t.contains(&format!("{by:.2} s behind")) && t.contains(&Time::from_secs(end).clock().to_string()), "{what}, {w}: {t}");
        }
    }
    fn nothing(&self, what: &str) {
        for (w, o) in [("check", self.check(false)), ("validate", self.validate())] {
            assert!(!o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "short"), "{what}, {w}: {o}");
        }
        let o = self.call("frame_get", json!({"op": "frame", "at": ["1s"]}))["frames"][0].clone();
        assert!(o["behind_end"].is_null(), "{what}: {o}");
    }
    fn mark(&self, c: &Clip, video: bool) -> Option<pn_engine::damage::ClipHealth> {
        self.app.engine.clip_health(&self.app.engine.doc.snapshot(), c, video)
    }
}
#[test]
fn a_shorter_recording_taken_as_it_is() {
    let Some(r) = Rig::new("set") else { return };
    r.nothing("as it was");
    let o = r.shorten();
    let v = r.clips();
    let ids: Vec<Id> = v.iter().map(|c| c.id).collect();
    assert_eq!(v.len(), 2, "picture and sound");
    // the answer itself
    for c in &ids {
        assert!(o["behind_end"].as_array().is_some_and(|l| l.iter().any(|x| x["clip"].to_string().contains(&c.to_string()) && (x["by_s"].as_f64().unwrap() - 4.0).abs() < 0.05)), "{o}");
    }
    assert!(o["warnings"].to_string().contains("behind"), "{o}");
    r.said(&ids, 5.0, 4.0, "taken");
    // a picture of it
    let o = r.call("frame_get", json!({"op": "frame", "at": ["3s"]}))["frames"][0].clone();
    assert!(o["behind_end"].is_null(), "{o}");
    let o = r.call("frame_get", json!({"op": "frame", "at": ["6s"]}))["frames"][0].clone();
    let b = &o["behind_end"][0];
    assert!((b["by_s"].as_f64().unwrap() - 2.0).abs() < 0.1 && (b["ends_s"].as_f64().unwrap() - 5.0).abs() < 0.05, "{o}");
    // the window
    let q = r.app.engine.active().unwrap();
    for (c, video) in [(&q.video[0].clips[0], true), (&q.audio[0].clips[0], false)] {
        let h = r.mark(c, video).expect("no mark");
        assert_eq!(format!("{:?}", h.state), "Behind");
        assert!(h.ranges.len() == 1 && (h.ranges[0].0.secs() - 4.0).abs() < 0.06 && h.ranges[0].1 == c.end(), "{h:?}");
    }
    // the next session
    let film = r.d.join("film.pounce");
    r.call("project", json!({"op": "save_as", "path": film}));
    let next = Rig { d: r.d.clone(), app: App::new(Engine::new()), media: r.media, file: r.file.clone(), next: r.next.clone() };
    next.call("project", json!({"op": "open", "path": film}));
    next.said(&ids, 5.0, 4.0, "opened again");
    // and no more when it is trimmed
    r.call("edit", json!({"op": "extract", "from": "4s", "to": "8s"}));
    r.nothing("trimmed");
}
/// Replaced and not taken: the clips are named as well.
#[test]
fn a_replacement_names_its_clips() {
    let Some(r) = Rig::new("replaced") else { return };
    std::fs::copy(&r.next, &r.file).unwrap();
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    r.call("project_get", json!({}));
    r.said(&ids, 5.0, 4.0, "replaced");
}
#[test]
fn every_way_to_it() {
    // a compound
    let Some(r) = Rig::new("compound") else { return };
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    r.call("compound", json!({"op": "create", "clips": ids.iter().map(|i| format!("clip:{i}")).collect::<Vec<_>>(), "name": "Nest"}));
    let o = r.shorten();
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() >= 2), "{o}");
    r.said(&ids, 5.0, 4.0, "compound");
    assert!(r.check(false)["findings"].to_string().contains("Nest"));
    let o = r.call("frame_get", json!({"op": "frame", "at": ["6s"]}))["frames"][0].clone();
    assert!(o["behind_end"].to_string().contains("Nest"), "{o}");
    // by the time inside of it, wherever it lies
    let nest = r.app.engine.active().unwrap().video[0].clips[0].id;
    r.call("edit", json!({"op": "move", "clips": [format!("clip:{nest}")], "to": "2s"}));
    let o = r.call("frame_get", json!({"op": "frame", "at": ["8s"]}))["frames"][0].clone();
    assert!((o["behind_end"][0]["by_s"].as_f64().unwrap() - 2.0).abs() < 0.1, "{o}");
    let o = r.call("frame_get", json!({"op": "frame", "at": ["5s"]}))["frames"][0].clone();
    assert!(o["behind_end"].is_null(), "{o}");
    // retimed, reversed
    let Some(r) = Rig::new("retimed") else { return };
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    let all: Vec<String> = ids.iter().map(|i| format!("clip:{i}")).collect();
    r.call("speed", json!({"op": "set", "clips": all, "speed": 2.0}));
    r.shorten();
    r.said(&ids[..1], 5.0, 4.0, "retimed");
    let Some(r) = Rig::new("reversed") else { return };
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    let all: Vec<String> = ids.iter().map(|i| format!("clip:{i}")).collect();
    r.call("speed", json!({"op": "set", "clips": all, "speed": 2.0, "reverse": true}));
    r.shorten();
    r.said(&ids[..1], 5.0, 4.0, "reversed");
    let o = r.call("frame_get", json!({"op": "frame", "at": ["0.5s"]}))["frames"][0].clone();
    assert!((o["behind_end"][0]["by_s"].as_f64().unwrap() - 3.0).abs() < 0.2, "{o}");
    let q = r.app.engine.active().unwrap();
    let h = r.mark(&q.video[0].clips[0], true).unwrap();
    assert!(h.ranges[0].0 == Time::ZERO && (h.ranges[0].1.secs() - 2.0).abs() < 0.06, "{h:?}");
    // wholly behind
    let Some(r) = Rig::new("wholly") else { return };
    r.call("edit", json!({"op": "extract", "from": "0s", "to": "6s"}));
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    r.shorten();
    r.said(&ids, 5.0, 4.0, "wholly");
    let q = r.app.engine.active().unwrap();
    let h = r.mark(&q.video[0].clips[0], true).unwrap();
    assert_eq!(h.ranges, [(Time::ZERO, q.video[0].clips[0].end())]);
    // another path
    let Some(r) = Rig::new("path") else { return };
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    let o = r.call("media_relink", json!({"op": "set", "id": r.media(), "path": r.next}));
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() == 2), "{o}");
    r.said(&ids, 5.0, 4.0, "path");
    // told before it is done
    let Some(r) = Rig::new("dry") else { return };
    let o = r.call("media_relink", json!({"op": "set", "id": r.media(), "path": r.next, "dry_run": true}));
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() == 2), "{o}");
    r.nothing("dry");
    // looked for by its name
    let Some(r) = Rig::new("auto") else { return };
    let ids: Vec<Id> = r.clips().iter().map(|c| c.id).collect();
    let w = r.d.join("w");
    std::fs::create_dir_all(&w).unwrap();
    std::fs::rename(&r.next, w.join("a.mp4")).unwrap();
    std::fs::remove_file(&r.file).unwrap();
    let o = r.call("media_relink", json!({"op": "auto", "loose": true, "folders": [w]}));
    assert!(o["behind_end"].as_array().is_some_and(|l| l.len() == 2), "{o}");
    r.said(&ids, 5.0, 4.0, "auto");
}
/// A part of the film in which nothing is behind can be rendered; it is said all the same.
#[test]
fn a_range_without_it() {
    let Some(r) = Rig::new("range") else { return };
    r.shorten();
    let levels = |r: &Rig, from: &str, to: &str| {
        let j = r.call("render", json!({"op": "add", "start": false, "path": r.d.join(format!("{from}.mov")), "from": from, "to": to}))["job"].clone();
        let o = r.call("render", json!({"op": "check", "job": j}));
        let f: Vec<String> = o["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "short").map(|f| f["level"].as_str().unwrap().to_string()).collect();
        (f, o["ok"].as_bool().unwrap())
    };
    let o = r.check(false);
    let at = o["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "short").unwrap()["at"][0].as_f64().unwrap();
    assert!((at - 4.0).abs() < 0.06, "where it begins: {o}");
    assert_eq!(levels(&r, "0s", "3s"), (vec!["warning".to_string()], true));
    assert_eq!(levels(&r, "3s", "6s"), (vec!["error".to_string()], false));
    // reversed, the end comes first
    let Some(r) = Rig::new("range-reversed") else { return };
    let all: Vec<String> = r.clips().iter().map(|c| format!("clip:{}", c.id)).collect();
    r.call("speed", json!({"op": "set", "clips": all, "speed": 1.0, "reverse": true}));
    r.shorten();
    assert_eq!(levels(&r, "0s", "2s").0, ["error"]);
    assert_eq!(levels(&r, "3s", "5s").0, ["error"]);
    assert_eq!(levels(&r, "5s", "8s").0, ["warning"]);
}
/// Clips that a file or another program brought so, and speeds that reach behind.
#[test]
fn however_it_came_into_the_project() {
    let Some(r) = Rig::new("however") else { return };
    let (v, a) = (r.clips()[0].id, r.clips()[1].id);
    let set = |f: &dyn Fn(&mut Clip)| {
        r.app
            .engine
            .doc
            .edit("x", "", |p| {
                let s = p.active_sequence;
                for id in [v, a] {
                    f(p.seq_mut(s)?.clip_mut(id).context("no clip")?)
                }
                Ok(())
            })
            .unwrap();
    };
    r.nothing("as it was");
    set(&|c| c.src_in = Time::from_secs(4.0));
    r.said(&[v, a], 10.0, 2.0, "source in");
    set(&|c| (c.src_in, c.speed) = (Time::from_secs(1.0), 1.5));
    r.said(&[v], 10.0, 3.0, "speed");
    set(&|c| (c.src_in, c.speed, c.freeze) = (Time::from_secs(1.0), 1.0, true));
    r.nothing("a frame that stands");
    set(&|c| (c.src_in, c.freeze) = (Time::ZERO, false));
    r.nothing("from its beginning");
    // a frame more or less is how programs round
    set(&|c| c.src_in = Time::from_secs(2.03));
    r.nothing("rounding");
}
/// A picture without a picture, a sound without a sound.
#[test]
fn of_another_kind() {
    let Some(r) = Rig::new("kind") else { return };
    let w = r.d.join("sound.wav");
    wav(&w, 12.0);
    let v = r.clips()[0].id;
    let o = r.call("media_relink", json!({"op": "set", "id": r.media(), "path": w}));
    assert!(o["warnings"].to_string().contains("no picture"), "{o}");
    for (what, o) in [("check", r.check(false)), ("deep", r.check(true)), ("validate", r.validate())] {
        let f = o["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "broken");
        assert!(f.is_some_and(|f| f["level"] == "error" && f.to_string().contains(&format!("clip:{v} ")) && f.to_string().contains("no picture")), "{what}: {o}");
    }
    let Some(r) = Rig::new("kind2") else { return };
    let png = r.d.join("p.png");
    pn_media::save_image(&png, &pn_media::Image { w: 64, h: 36, px: vec![[1.0, 0.0, 0.0, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let a = r.clips()[1].id;
    r.call("media_relink", json!({"op": "set", "id": r.media(), "path": png}));
    for (what, o) in [("check", r.check(false)), ("deep", r.check(true)), ("validate", r.validate())] {
        let f = o["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "broken");
        assert!(f.is_some_and(|f| f["level"] == "error" && f.to_string().contains(&format!("clip:{a} ")) && f.to_string().contains("no sound")), "{what}: {o}");
    }
}
/// The sound of a camera that ends a little before the picture is no finding; one that ends long before it is said.
#[test]
fn sound_that_ends_before_the_picture() {
    let (Some(m), d) = (movie(10.0), room("sound")) else { return };
    for (secs, said) in [(9.9, false), (6.0, true)] {
        let (f, w) = (d.join(format!("m{secs}.mov")), d.join(format!("w{secs}.wav")));
        wav(&w, secs);
        assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&m).arg("-i").arg(&w).args(["-map", "0:v", "-map", "1:a", "-c", "copy"]).arg(&f).status().unwrap().success());
        let app = App::new(Engine::new());
        call(&app, "media_import", json!({"paths": [f]}));
        let id = *app.engine.doc.snapshot().media.keys().next().unwrap();
        call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{id}")]}));
        let o = call(&app, "render", json!({"op": "check", "job": "job:0"}));
        let s: Vec<&Value> = o["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "short").collect();
        assert_eq!(!s.is_empty(), said, "{secs}: {o}");
        assert!(s.iter().all(|f| f["level"] == "warning"), "{o}");
        assert_eq!(o["ok"], json!(true), "{o}");
    }
}

// ------------------------------------------------------------------ S5
#[test]
fn deep_gives_findings() {
    // no sound can be read
    let d = room("deep");
    let f = d.join("a.wav");
    wav(&f, 4.0);
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [f]}));
    let id = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{id}")]}));
    let check = |app: &App, deep: bool| app.call(&Ctx::none(), "render", json!({"op": "check", "job": "job:0", "deep": deep})).map(|o| o.json).map_err(|e| format!("{e:#}"));
    for (what, put) in [
        ("junk", &(|f: &Path| std::fs::write(f, vec![7u8; 20_000]).unwrap()) as &dyn Fn(&Path)),
        ("empty", &|f: &Path| std::fs::write(f, b"").unwrap()),
        ("gone", &|f: &Path| std::fs::remove_file(f).unwrap()),
        ("a folder", &|f: &Path| {
            std::fs::remove_file(f).unwrap();
            std::fs::create_dir(f).unwrap()
        }),
    ] {
        wav(&f, 4.0);
        put(&f);
        call(&app, "project_get", json!({}));
        for deep in [false, true] {
            let o = check(&app, deep).unwrap_or_else(|e| panic!("{what}, deep {deep}: {e}"));
            assert!(o["ok"] == json!(false) && o["findings"].to_string().contains("a.wav"), "{what}, deep {deep}: {o}");
        }
        if f.is_dir() {
            std::fs::remove_dir(&f).unwrap()
        }
    }
    // the same of a movie
    let Some(r) = Rig::new("deep-movie") else { return };
    for (what, put) in [
        ("junk", &(|f: &Path| std::fs::write(f, vec![7u8; 20_000]).unwrap()) as &dyn Fn(&Path)),
        ("a folder", &|f: &Path| {
            std::fs::remove_file(f).unwrap();
            std::fs::create_dir(f).unwrap()
        }),
    ] {
        put(&r.file);
        r.call("project_get", json!({}));
        for deep in [false, true] {
            let o = check(&r.app, deep).unwrap_or_else(|e| panic!("{what}, deep {deep}: {e}"));
            assert!(o["ok"] == json!(false) && o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "broken"), "{what}, deep {deep}: {o}");
        }
        let o = r.validate();
        assert!(o["ok"] == json!(false) && o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "broken"), "{what}: {o}");
        let i = r.call("media_get", json!({"ids": [r.media()]}));
        assert!(i["items"][0]["replaced"].is_string(), "{what}: {i}");
    }
}
/// A folder in the place of the recording: neither its old picture nor its old sound.
#[test]
fn a_folder_is_no_recording() {
    let Some(r) = Rig::new("folder") else { return };
    r.call("frame_get", json!({"op": "frame", "at": ["3s"]}));
    let o = r.call("audio_measure", json!({"op": "loudness"}));
    assert!(o["integrated_lufs"].is_number() || o["integrated"].is_number() || o["lufs"].is_number(), "{o}");
    std::fs::remove_file(&r.file).unwrap();
    std::fs::create_dir(&r.file).unwrap();
    r.call("project_get", json!({}));
    let o = r.call("frame_get", json!({"op": "frame", "at": ["3s"]}))["frames"][0].clone();
    assert!(o["no_picture"].is_array(), "{o}");
    let e = r.app.call(&Ctx::none(), "audio_measure", json!({"op": "loudness"}));
    let t = e.map(|o| o.json.to_string()).unwrap_or_else(|e| format!("{e:#}"));
    assert!(t.contains("a.mp4"), "{t}");
}
#[test]
fn a_lut_that_is_none() {
    let Some(r) = Rig::new("lut") else { return };
    let lut = r.d.join("look.cube");
    let good = {
        let mut t = String::from("LUT_3D_SIZE 2\n");
        for k in 0..8 {
            t += &format!("{} {} {}\n", (k & 1) as f32 * 0.5, (k >> 1 & 1) as f32, (k >> 2) as f32)
        }
        t
    };
    std::fs::write(&lut, &good).unwrap();
    r.call("color_manage", json!({"op": "input_lut", "ids": [r.media()], "lut": lut}));
    let lacks = |r: &Rig| {
        [r.check(false), r.check(true), r.validate()].map(|o| o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "lut" && f.to_string().contains("look.cube")))
    };
    assert_eq!(lacks(&r), [false; 3]);
    for bad in ["this is no LUT", "LUT_3D_SIZE 2\n0 0 0\n", ""] {
        std::fs::write(&lut, bad).unwrap();
        assert_eq!(lacks(&r), [true; 3], "{bad:?}");
    }
    std::fs::remove_file(&lut).unwrap();
    std::fs::create_dir(&lut).unwrap();
    assert_eq!(lacks(&r), [true; 3], "a folder");
    std::fs::remove_dir(&lut).unwrap();
    std::fs::write(&lut, &good).unwrap();
    assert_eq!(lacks(&r), [false; 3], "it is there again");
}
#[test]
fn the_state_of_proxies() {
    let Some(r) = Rig::new("proxy") else { return };
    let proxy = r.d.join("proxy.mp4");
    std::fs::copy(&r.file, &proxy).unwrap();
    r.call("media_proxy", json!({"op": "attach", "ids": [r.media()], "path": proxy}));
    let job = r.call("render", json!({"op": "add", "start": false, "path": r.d.join("out.mov"), "settings": {"use_proxies": true}}))["job"].clone();
    // and a render that would use it says so
    let state = |r: &Rig| {
        let s = r.call("media_proxy", json!({"op": "status"}))["items"][0]["state"].as_str().unwrap_or("").to_string();
        // (a proxy of another recording is not asked for)
        let asked = !r.app.engine.doc.snapshot().media[&r.media].proxy_of_another();
        for deep in [false, true] {
            let o = r.call("render", json!({"op": "check", "job": job, "deep": deep}));
            let bad = o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "proxies" && f["level"] == "error");
            assert_eq!(bad, asked && s != "ready", "{s}, deep {deep}: {o}");
        }
        s
    };
    assert_eq!(state(&r), "ready");
    std::fs::write(&proxy, vec![7u8; 20_000]).unwrap();
    assert_eq!(state(&r), "wrong");
    std::fs::copy(&r.next, &proxy).unwrap();
    assert_eq!(state(&r), "wrong");
    std::fs::remove_file(&proxy).unwrap();
    assert_eq!(state(&r), "missing");
    // the document finds it (the window looks by itself): the recording is shown, the same is said, and taking the recording anew keeps it attached
    r.app.engine.doc.refresh_media(pn_model::Looked::Glance);
    assert_eq!(state(&r), "missing");
    let q = r.app.engine.active().unwrap();
    let look = |proxy| {
        let p = r.app.engine.picture(&pn_render::Plan::build(&r.app.project(), &q, Time::SECOND, &pn_render::RenderOpts { proxy, ..pn_render::RenderOpts::new(64, 36) })).unwrap();
        p.whole().unwrap();
        p.image.px
    };
    assert!(look(true) == look(false));
    let i = r.call("media_get", json!({"ids": [r.media()]}))["items"][0].clone();
    assert!(i["proxy"].as_str().is_some_and(|t| t.contains("missing")), "{i}");
    let o = r.call("media_relink", json!({"op": "set", "id": r.media(), "path": r.file}));
    assert!(!o["warnings"].to_string().contains("detached"), "{o}");
    assert_eq!(state(&r), "missing");
    std::fs::create_dir(&proxy).unwrap();
    assert_eq!(state(&r), "missing");
    std::fs::remove_dir(&proxy).unwrap();
    std::fs::copy(&r.file, &proxy).unwrap();
    assert_eq!(state(&r), "ready");
    r.app.engine.doc.refresh_media(pn_model::Looked::Glance);
    assert!(r.app.project().media.values().any(|m| !m.proxy().is_empty()), "it stands for it again");
    std::fs::copy(&r.next, &r.file).unwrap();
    r.call("project_get", json!({}));
    assert_eq!(state(&r), "wrong");
}
/// S5: a LUT that holds something else than when it was chosen is followed and said as a replaced picture is: once with the next answer, at the opening,
/// by check and validate, until it is chosen again.
#[test]
fn a_lut_that_was_changed() {
    let Some(r) = Rig::new("lut-changed") else { return };
    let lut = r.d.join("look.cube");
    let cube = |k: f32| {
        let mut t = String::from("LUT_3D_SIZE 2\n");
        for i in 0..8 {
            t += &format!("{:.3} {:.3} {:.3}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k)
        }
        t
    };
    let film = r.d.join("film.pounce");
    let news = |app: &App| call(app, "project_get", json!({}))["replaced_luts"].clone();
    let found = |app: &App| {
        [call(app, "render", json!({"op": "check", "job": "job:0"})), call(app, "project", json!({"op": "validate"}))].map(|o| {
            o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "lut" && f["level"] == "warning" && f.to_string().contains("look.cube") && f.to_string().contains("when it was chosen"))
        })
    };
    let clip = format!("clip:{}", r.clips()[0].id);
    for (n, choose) in [
        ("media", json!(["color_manage", {"op": "input_lut", "ids": [r.media()], "lut": lut}])),
        ("look", json!(["lut", {"op": "look", "clips": [clip], "lut": lut}])),
        ("node", json!(["lut", {"op": "apply", "clips": [clip], "lut": lut}])),
        ("batch", json!(["batch", {"ops": [{"tool": "lut", "args": {"op": "look", "clips": [clip], "lut": lut}}]}])),
    ] {
        std::fs::write(&lut, cube(1.0)).unwrap();
        let choose = || r.call(choose[0].as_str().unwrap(), choose[1].clone());
        choose();
        assert!(news(&r.app).is_null() && found(&r.app) == [false; 2], "{n}: nothing happened");
        r.call("project", json!({"op": "save_as", "path": film, "overwrite": true}));
        std::fs::write(&lut, cube(0.25)).unwrap();
        let o = news(&r.app);
        assert!(o.as_array().is_some_and(|l| l.len() == 1 && l[0]["path"].as_str().unwrap().ends_with("look.cube")), "{n}: {o}");
        assert!(news(&r.app).is_null(), "{n}: once");
        assert_eq!(found(&r.app), [true; 2], "{n}");
        // it is only looked at, or rehearsed
        r.call("batch", json!({"ops": [{"tool": "lut", "args": {"op": "info", "lut": lut}}, {"tool": "param_set", "args": {"target": clip, "values": {"zoom": 1.2}}}]}));
        assert_eq!(found(&r.app), [true; 2], "{n}");
        r.call("history", json!({"op": "undo"}));
        r.call("lut", json!({"op": "look", "clips": [clip], "lut": lut, "dry_run": true}));
        // (it is refused)
        assert!(r.app.call(&Ctx::none(), "lut", json!({"op": "look", "clips": ["clip:999"], "lut": lut})).is_err());
        r.call("param_set", json!({"target": clip, "values": {"zoom": 1.1}}));
        assert_eq!(found(&r.app), [true; 2], "{n}");
        r.call("history", json!({"op": "undo"}));
        // another session
        let next = App::new(Engine::new());
        let o = call(&next, "project", json!({"op": "open", "path": film}));
        assert!(o["replaced_luts"].as_array().is_some_and(|l| l.len() == 1), "{n}: {o}");
        assert_eq!(found(&next), [true; 2], "{n}");
        // it changes back, and on
        std::fs::write(&lut, cube(1.0)).unwrap();
        assert_eq!((news(&r.app), found(&r.app)), (Value::Null, [false; 2]), "{n}: what was chosen");
        std::fs::write(&lut, cube(0.25)).unwrap();
        assert!(news(&r.app).is_array() && found(&r.app) == [true; 2], "{n}");
        // chosen again it is the one of this project; undone it is not
        choose();
        assert_eq!((news(&r.app), found(&r.app)), (Value::Null, [false; 2]), "{n}");
        r.call("history", json!({"op": "undo"}));
        assert_eq!(found(&r.app), [true; 2], "{n}");
        r.call("history", json!({"op": "redo"}));
        assert_eq!(found(&r.app), [false; 2], "{n}");
        // touched only
        let t = std::fs::File::options().write(true).open(&lut).unwrap();
        t.set_modified(std::time::SystemTime::now()).unwrap();
        assert_eq!((news(&r.app), found(&r.app)), (Value::Null, [false; 2]), "{n}");
        r.call("project", json!({"op": "save"}));
        let next = App::new(Engine::new());
        assert!(call(&next, "project", json!({"op": "open", "path": film}))["replaced_luts"].is_null(), "{n}");
        // and nothing is kept of one that is not used
        r.call("color_manage", json!({"op": "input_lut", "ids": [r.media()], "lut": ""}));
        r.call("lut", json!({"op": "clear", "clips": [clip]}));
        std::fs::write(&lut, cube(0.75)).unwrap();
        assert_eq!((news(&r.app), found(&r.app)), (Value::Null, [false; 2]), "{n}: it is not used");
    }
}
/// S5: the volume of a clip of pictures is no volume.
#[test]
fn normalising_leaves_pictures_alone() {
    let Some(r) = Rig::new("normalize") else { return };
    let q = r.app.engine.active().unwrap();
    let (v, a) = (q.video[0].clips[0].id, q.audio[0].clips[0].id);
    let o = r.call("audio_process", json!({"op": "normalize", "clips": ["all"], "mode": "peak", "level": -12}));
    let q = r.app.engine.active().unwrap();
    let st = pn_model::schemas::clip_audio();
    assert!(q.clip(v).unwrap().audio.is_default("volume"), "{o}");
    assert!(q.clip(a).unwrap().audio.float(st, "volume", Time::ZERO) != 0.0, "{o}");
    let done = o["clips"].as_array().unwrap();
    assert!(done.len() == 1 && done[0]["clip"] == json!(format!("clip:{a}")), "{o}");
    assert!(o["skipped"].as_array().unwrap().iter().any(|s| s["clip"] == json!(format!("clip:{v}")) && s["reason"].as_str().unwrap().contains("picture")), "{o}");
    // named by itself it is refused
    let e = r.app.call(&Ctx::none(), "audio_process", json!({"op": "normalize", "clips": [format!("clip:{v}")]}));
    assert!(e.as_ref().is_err_and(|e| format!("{e:#}").contains("picture")), "{:?}", e.map(|o| o.json));
}
/// Of a project from before it was kept counts what the LUT held when it was first looked at.
#[test]
fn a_lut_of_an_older_project() {
    let Some(r) = Rig::new("lut-older") else { return };
    let (lut, film) = (r.d.join("old.cube"), r.d.join("film.pounce"));
    let cube = |k: f32| std::fs::write(&lut, format!("LUT_3D_SIZE 2\n{}", (0..8).map(|i| format!("{:.3} {:.3} {:.3}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k)).collect::<String>())).unwrap();
    cube(1.0);
    r.call("lut", json!({"op": "look", "clips": [format!("clip:{}", r.clips()[0].id)], "lut": lut}));
    r.call("project", json!({"op": "save_as", "path": film, "overwrite": true}));
    let mut p = pn_model::serialize::load_project(&film).unwrap();
    assert!(p.luts.len() == 1 && p.luts[0].path == lut.to_string_lossy());
    p.luts.clear();
    pn_model::serialize::prepare(&p, &film, pn_base::output::Taken::Replace).unwrap().commit(false).unwrap();
    let app = App::new(Engine::new());
    assert!(call(&app, "project", json!({"op": "open", "path": film}))["replaced_luts"].is_null());
    cube(0.5);
    assert!(call(&app, "project_get", json!({}))["replaced_luts"].is_array());
    let o = call(&app, "project", json!({"op": "validate"}));
    assert!(o["findings"].as_array().unwrap().iter().any(|f| f["kind"] == "lut"), "{o}");
}
