//! `mcp-jobs`: a long render is followed and ended by its handle. Real renders, of pictures and sound, without an encoder; what is compared are the
//! files that appear and the states that were seen, not a clock: at 25 pictures a second and more, the few that may follow a cancellation are far
//! less than its second.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FRAMES: usize = 3000;
/// Pictures that are on their way when a job is told to end.
const ON_THE_WAY: usize = 4;
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.app.engine.exporter.shutdown(Duration::from_secs(20));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    fn new(n: &str) -> Kit {
        let dir = std::env::temp_dir().join(format!("pn-jobs-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        ok(&app, "project", json!({"op": "new", "name": "film", "discard": true}));
        ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": FRAMES / 25}));
        Kit { app, dir }
    }
    /// A job that writes a picture for every frame, into a folder of its own.
    fn pictures(&self, name: &str, start: bool) -> (Value, PathBuf) {
        let d = self.dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let j = ok(&self.app, "render", json!({"op": "add", "start": start, "path": d.join("f.png"), "settings": {"kind": "image_sequence", "image_format": "png8"}}));
        (j["job"].clone(), d)
    }
    fn get(&self, j: &Value) -> Value {
        ok(&self.app, "job", json!({"op": "get", "job": j}))
    }
    fn state(&self, j: &Value) -> String {
        self.get(j)["state"].as_str().unwrap_or("none").to_string()
    }
    /// Until something is so; the limit is for what never comes.
    fn until(&self, what: &str, mut f: impl FnMut() -> bool) {
        let t0 = Instant::now();
        while !f() {
            assert!(t0.elapsed().as_secs() < 120, "{what}: {}", ok(&self.app, "job", json!({"op": "list"})));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn cancel(&self, j: &Value) -> Result<Value> {
        run(&self.app, "render", json!({"op": "cancel", "job": j}))
    }
}
fn files(d: &Path) -> usize {
    std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("f.")).count()
}
#[test]
fn progress_is_what_is_there_and_cancelling_ends_it() {
    let k = Kit::new("cancel");
    let (j, d) = k.pictures("a", true);
    let mut seen: Vec<(String, f64, usize)> = vec![];
    k.until("pictures", || {
        let before = files(&d);
        let o = k.get(&j);
        let after = files(&d);
        let p = o["progress"].as_f64().unwrap_or(0.0);
        let done = p * FRAMES as f64;
        // what it says lies between what was there before it was asked and after, but for what is on its way
        assert!(done + ON_THE_WAY as f64 + 0.5 >= before as f64 && done <= (after + ON_THE_WAY) as f64 + 0.5, "{before} to {after} pictures, and it says {done}");
        seen.push((o["state"].as_str().unwrap().to_string(), p, after));
        after >= 60
    });
    assert!(seen.windows(2).all(|w| w[0].1 <= w[1].1), "progress never goes back");
    assert!(seen.iter().all(|s| (0.0..1.0).contains(&s.1)) && seen.iter().filter(|s| s.1 > 0.0).count() > 5, "{:?}", seen.last());
    let mut states: Vec<&str> = seen.iter().map(|s| s.0.as_str()).collect();
    states.dedup();
    assert!(states == ["running"] || states == ["queued", "running"], "{states:?}");
    // somebody waits for it meanwhile, and is told
    let (app, w) = (k.app.clone(), j.clone());
    let waiting = std::thread::spawn(move || ok(&app, "job", json!({"op": "wait", "job": w, "timeout": 25})));
    k.cancel(&j).unwrap();
    let told = files(&d);
    let o = waiting.join().unwrap();
    assert_eq!(o["state"], "cancelled", "{o}");
    k.until("the end", || k.state(&j) == "cancelled");
    let at_end = files(&d);
    assert!(at_end <= told + ON_THE_WAY, "{told} pictures when it was told to end, {at_end} at the end");
    // and that was the end: another job runs, and of this one comes nothing more
    let (b, d2) = k.pictures("b", true);
    k.until("the next job", || files(&d2) >= 10);
    assert_eq!((files(&d), k.state(&j)), (at_end, "cancelled".into()));
    k.cancel(&b).unwrap();
    // no unfinished file is left
    assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains(".part-")));
}
/// queued, running, paused, cancelled, done: what leads where, and what is refused.
#[test]
fn the_states_of_a_job() {
    let k = Kit::new("states");
    let (held, hd) = k.pictures("held", false);
    assert_eq!(k.get(&held)["state"].as_str().unwrap_or("none"), k.state(&held), "not started: {}", k.get(&held));
    assert!(run(&k.app, "job", json!({"op": "wait", "job": held, "timeout": 1})).unwrap_err().to_string().contains("not been started"));
    let (a, ad) = k.pictures("a", true);
    let (b, bd) = k.pictures("b", true);
    k.until("the first", || files(&ad) >= 10);
    assert_eq!((k.state(&a).as_str(), k.state(&b).as_str()), ("running", "queued"));
    // paused: it stands still, whatever runs besides, and goes on
    ok(&k.app, "render", json!({"op": "pause", "job": a}));
    let mut still = files(&ad);
    k.until("stands still", || {
        let n = files(&ad);
        let same = n == still;
        still = n;
        std::thread::sleep(Duration::from_millis(50));
        same
    });
    ok(&k.app, "render", json!({"op": "resume", "job": a}));
    k.until("goes on", || files(&ad) > still + 5);
    // one that waits is cancelled without having begun
    k.cancel(&b).unwrap();
    assert_eq!((k.state(&b).as_str(), files(&bd)), ("cancelled", 0));
    // paused and cancelled: it does not wait to be resumed
    ok(&k.app, "render", json!({"op": "pause", "job": a}));
    k.cancel(&a).unwrap();
    k.until("the end", || k.state(&a) == "cancelled");
    // what is over is not cancelled again, nor paused
    for op in ["cancel", "pause", "resume"] {
        let r = run(&k.app, "render", json!({"op": op, "job": a}));
        assert!(r.as_ref().is_err() || k.state(&a) == "cancelled", "{op}: {r:?}");
    }
    assert_eq!((k.state(&a).as_str(), files(&hd)), ("cancelled", 0));
    // done: its file is there, its progress whole
    let wav = k.dir.join("mix.wav");
    let w = ok(&k.app, "render", json!({"op": "add", "start": true, "path": wav, "settings": {"kind": "audio_only", "audio": "pcm24"}}))["job"].clone();
    let o = ok(&k.app, "job", json!({"op": "wait", "job": w, "timeout": 25}));
    assert!(o["state"] == "done" && o["progress"] == 1.0 && wav.is_file(), "{o}");
    // the list has all of them, by the handles that were given
    let list = ok(&k.app, "job", json!({"op": "list"}));
    for j in [&held, &a, &b, &w] {
        assert!(list["jobs"].as_array().unwrap().iter().any(|x| x["job"] == *j), "{j} is not in {list}");
    }
    for bad in ["job:99999", "job_nothing", "clip:1"] {
        assert!(run(&k.app, "job", json!({"op": "get", "job": bad})).is_err(), "{bad}");
    }
}
/// Long tools end when their caller does: they look at it between two steps of their work.
#[test]
fn long_tools_look_whether_they_are_still_wanted() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let k = Kit::new("tools");
    let steps = json!((0..200).map(|i| json!({"tool": "marker", "args": {"op": "add", "at": i as f64 / 10.0, "name": format!("m{i}")}})).collect::<Vec<_>>());
    // not cancelled: all of them
    let asked = AtomicUsize::new(0);
    let call = |stop: usize| {
        asked.store(0, SeqCst);
        let cancelled = || asked.fetch_add(1, SeqCst) + 1 >= stop;
        pn_gpu::autorelease(|| k.app.call(&Ctx { actor: "agent:t", progress: &|_, _| {}, cancelled: &cancelled }, "batch", json!({"ops": steps, "dry_run": true})).map(|o| o.json))
    };
    call(usize::MAX).unwrap();
    let all = asked.load(SeqCst);
    assert!(all >= 200, "asked {all} times for 200 steps");
    // cancelled at the tenth question: not one more step
    let e = call(10).expect_err("it goes on");
    assert!(format!("{e:#}").contains("cancelled"), "{e:#}");
    assert!(asked.load(SeqCst) <= 11, "{} questions after it was not wanted any more", asked.load(SeqCst));
    assert!(k.app.project().sequences.values().all(|s| s.markers.is_empty()));
}
