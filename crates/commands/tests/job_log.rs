//! The log of every job of the queue (out-queue): what happened to it, line by line, in both tries, for every timeline, and after a restart.
//! Pictures and sound only: nothing here needs an encoder.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.app.engine.exporter.shutdown(Duration::from_secs(60));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Two timelines of a still picture each: one of 4 s, one of a frame.
fn project() -> Project {
    let mut p = Project { next_id: 1000, uuid: "11112222-3333-4444-5555-666677778888".into(), ..Default::default() };
    let mut line = |name: &str, id: Id, dur: Time| {
        let c = Clip { id: id + 1, kind: ClipKind::Generator, generator: "smpte_bars".into(), dur, ..Default::default() };
        let v = Track { id, clips: vec![Arc::new(c)], ..Default::default() };
        let a = Track { id: id + 2, kind: TrackKind::Audio, ..Default::default() };
        p.add_sequence(Sequence { name: name.into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], audio: vec![Arc::new(a)], ..Default::default() })
    };
    let first = line("Long", 50, Time::SECOND * 4);
    line("Short", 60, FrameRate::new(25, 1).from_frame(1));
    p.active_sequence = first;
    p
}
impl Rig {
    fn new(name: &str) -> Rig {
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-joblog-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Rig { app: App::new(Engine::with(Document::new(project()))), dir, _home }
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a}: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    /// A sequence of pictures of a timeline, queued and not started.
    fn pictures(&self, name: &str, timeline: &str, size: [u32; 2]) -> String {
        let a = json!({"op": "add", "path": self.dir.join(format!("{name}/{name}.png")), "timeline": timeline, "start": false, "settings": {"kind": "image_sequence", "image_format": "png8", "width": size[0], "height": size[1]}});
        self.call("render", a)["job"].as_str().unwrap().into()
    }
    fn start(&self, job: &str) {
        self.call("render", json!({"op": "start", "job": job}));
    }
    /// (what, text) of every line.
    fn log(&self, job: &str) -> Vec<(String, String)> {
        let o = self.call("job", json!({"op": "log", "job": job}));
        assert_eq!(o["job"], job);
        let v = o["log"].as_array().unwrap();
        for l in v {
            let at = l["at"].as_str().unwrap();
            assert!(at.len() == 19 && at.as_bytes()[10] == b' ' && at.starts_with("20"), "{l}");
        }
        v.iter().map(|l| (l["what"].as_str().unwrap().into(), l["text"].as_str().unwrap_or("").into())).collect()
    }
    fn words(&self, job: &str) -> Vec<String> {
        self.log(job).into_iter().map(|l| l.0).collect()
    }
    fn status(&self, job: &str) -> Value {
        self.call("job", json!({"op": "get", "job": job}))
    }
    #[track_caller]
    fn until(&self, job: &str, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            let s = self.status(job);
            if f(&s) {
                return s;
            }
            assert!(Instant::now() < end, "{job} is never {what}: {s}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[track_caller]
    fn ended(&self, job: &str) -> Value {
        self.until(job, "ended", |s| !matches!(s["state"].as_str(), Some("queued" | "running")))
    }
}
/// The state machine of a job is what its log says: queued, started, paused, resumed, done; cancelled before and while; failed, and tried again.
#[test]
fn every_change_of_a_job_is_a_line() {
    let r = Rig::new("lines");
    let (long, short) = ("timeline:1000", "timeline:1001");
    let a = r.pictures("a", long, [1920, 1080]);
    assert!(r.log(&a).is_empty(), "nothing has happened to it");
    r.start(&a);
    r.until(&a, "under way", |s| s["frames_done"].as_i64().unwrap_or(0) > 0);
    r.call("render", json!({"op": "pause", "job": a}));
    // again is not another line
    r.call("render", json!({"op": "pause", "job": a}));
    // others wait behind it: one of another timeline, one that is cancelled while it waits
    let (b, c) = (r.pictures("b", short, [320, 180]), r.pictures("c", short, [320, 180]));
    r.start(&b);
    r.start(&c);
    r.call("render", json!({"op": "cancel", "job": c}));
    assert_eq!(r.log(&c).last().unwrap(), &("cancelled".to_string(), "before it was started".to_string()));
    r.call("render", json!({"op": "resume", "job": a}));
    let done = r.ended(&a);
    assert_eq!(done["state"], "done", "{done}");
    let v = r.log(&a);
    assert_eq!(v.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["queued", "started", "rendering", "paused", "resumed", "done"], "{v:?}");
    let path = r.dir.join("a/a.png");
    assert!(v[0].1.contains(&*path.to_string_lossy()) && v[0].1.contains("frames 0 to 100 of 'Long'") && v[0].1.contains("1920 × 1080"), "what it writes: {v:?}");
    assert!(v[5].1.contains("100 frames in") && v[5].1.contains(&*path.to_string_lossy()), "what it came to: {v:?}");
    assert_eq!(r.ended(&b)["state"], "done");
    assert_eq!(r.words(&b), ["queued", "started", "rendering", "done"]);
    assert!(r.log(&b)[0].1.contains("frames 0 to 1 of 'Short'"));
    assert_eq!(r.words(&c), ["queued", "cancelled"], "it never ran");
    // cancelled while it is written: how far it came
    let d = r.pictures("d", long, [1920, 1080]);
    r.start(&d);
    r.until(&d, "under way", |s| s["frames_done"].as_i64().unwrap_or(0) > 0);
    r.call("render", json!({"op": "cancel", "job": d}));
    assert_eq!(r.ended(&d)["state"], "cancelled");
    let v = r.log(&d);
    let last = v.last().unwrap();
    assert!(last.0 == "cancelled" && last.1.starts_with("after ") && last.1.ends_with(" of 100 frames"), "{v:?}");
}
/// Whoever sees that a job has ended finds how it ended in its log, at once: the line is there before the state is.
#[test]
fn how_a_job_ended_is_in_its_log_when_it_is_seen() {
    let r = Rig::new("seen");
    let mut missed = vec![];
    for i in 0..40 {
        let a = r.pictures(&format!("s{i}"), "timeline:1001", [64, 36]);
        r.start(&a);
        // (asked as often as it can be)
        let end = Instant::now() + Duration::from_secs(120);
        let s = loop {
            let s = r.status(&a);
            if !matches!(s["state"].as_str(), Some("queued" | "running")) {
                break s;
            }
            assert!(Instant::now() < end, "{a} never ends: {s}");
        };
        let v = r.words(&a);
        if v.last().map(String::as_str) != s["state"].as_str() {
            missed.push(format!("{a} is {} and its log ends with {:?}", s["state"], v.last()));
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}
/// What a job could not do as asked, why it failed, and the next try: all in one log.
#[test]
fn a_failure_its_warnings_and_the_next_try() {
    let r = Rig::new("tries");
    let e = &r.app.engine.doc;
    // media that is not there, and a LUT that is not there
    e.edit("m", "", |p| {
        let info = MediaInfo { duration: Time::SECOND, video: vec![VideoStream { width: 320, height: 180, rate: FrameRate::new(25, 1), frames: 25, duration: Time::SECOND, ..Default::default() }], ..Default::default() };
        let m = p.add_media(MediaItem { name: "gone.mov".into(), path: "/nowhere/gone.mov".into(), info, ..Default::default() });
        let t = p.seq_mut(1001)?.video[0].id;
        let c = Arc::make_mut(&mut p.track_mut(1001, t)?.clips[0]);
        (c.kind, c.media, c.generator) = (ClipKind::Media, m, String::new());
        let n = Node { id: 900, lut: "/nowhere/look.cube".into(), ..Default::default() };
        c.grade = Some(Arc::new(Grade { nodes: vec![n], output: 900, ..Default::default() }));
        Ok(())
    })
    .unwrap();
    let a = r.pictures("a", "timeline:1001", [320, 180]);
    r.call("render", json!({"op": "start", "job": a, "force": true}));
    let s = r.ended(&a);
    assert_eq!(s["state"], "failed", "{s}");
    let v = r.log(&a);
    assert_eq!(v.last().unwrap(), &("failed".to_string(), s["error"].as_str().unwrap().to_string()));
    let first = v.len();
    // repaired: the picture is made here, the LUT stays away
    e.edit("m", "", |p| {
        let t = p.seq_mut(1001)?.video[0].id;
        let c = Arc::make_mut(&mut p.track_mut(1001, t)?.clips[0]);
        (c.kind, c.media, c.generator) = (ClipKind::Generator, 0, "smpte_bars".into());
        Ok(())
    })
    .unwrap();
    let o = r.app.call(&Ctx { actor: "agent:tester", ..Ctx::none() }, "render", json!({"op": "start", "job": a, "force": true}));
    o.unwrap_or_else(|e| panic!("{e:#}"));
    let s = r.ended(&a);
    assert_eq!(s["state"], "done", "{s}");
    let v = r.log(&a);
    assert_eq!((v[first - 1].0.as_str(), v[first].0.as_str()), ("failed", "queued"), "the next try goes on in the same log: {v:?}");
    assert!(v[first].1.ends_with("· agent:tester") && v[0].1.ends_with("· cli"), "who started it: {v:?}");
    let told: Vec<&str> = v[first..].iter().filter(|l| l.0 == "warning").map(|l| l.1.as_str()).collect();
    let has: Vec<&str> = s["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(!told.is_empty() && told == has, "every warning once, as the card has it: {told:?} {has:?}");
    assert_eq!(v.last().unwrap().0, "done");
}
/// Another start of the app reads the same log; another project with a job of that number has its own.
#[test]
fn a_log_survives_a_restart() {
    let r = Rig::new("restart");
    let a = r.pictures("a", "timeline:1001", [320, 180]);
    r.start(&a);
    assert_eq!(r.ended(&a)["state"], "done");
    let was = r.log(&a);
    assert_eq!(was.len(), 4);
    let p = Project::clone(&r.app.project());
    let again = App::new(Engine::with(Document::new(p.clone())));
    let ask = |app: &App| app.call(&Ctx::none(), "job", json!({"op": "log", "job": a})).unwrap().json["log"].clone();
    let l = ask(&again);
    let l: Vec<(String, String)> = l.as_array().unwrap().iter().map(|l| (l["what"].as_str().unwrap().into(), l["text"].as_str().unwrap_or("").into())).collect();
    assert_eq!(l, was);
    let other = App::new(Engine::with(Document::new(Project { uuid: "99992222-3333-4444-5555-666677778888".into(), ..p })));
    assert_eq!(ask(&other), json!([]));
    // a job that is not there, and the draft
    assert!(r.no("job", json!({"op": "log", "job": "job:9999"})).contains("9999"));
    assert_eq!(r.call("job", json!({"op": "log", "job": "job:0"}))["log"], json!([]));
}
