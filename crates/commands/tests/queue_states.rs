//! out-queue: jobs run in the order of the queue, across timelines, whatever order they were started in; and what every operation does to a job in every state.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.app.engine.exporter.shutdown(Duration::from_secs(20));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    /// Two timelines: 40 pictures, and 5000.
    fn new(name: &str) -> Kit {
        let _home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-queue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 1000, ..Default::default() }));
        e.sound.set_silent();
        let k = Kit { app: App::new(e), dir, _home };
        for (n, secs) in [("Short", 1.6), ("Long", 200.0)] {
            k.run("timeline", json!({"op": "create", "name": n, "rate": "25", "size": [64, 36]}));
            k.run("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": secs.to_string()}, "mode": "append"}));
        }
        k
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v)).map(|o| o.json)
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    /// Pictures of a timeline, in a folder of their own.
    fn job(&self, name: &str, timeline: &str, start: bool) -> String {
        let d = self.dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let o = self.run("render", json!({"op": "add", "start": start, "timeline": timeline, "path": d.join("f.png"), "name": name, "settings": {"kind": "image_sequence", "image_format": "png8"}}));
        o["job"].as_str().unwrap().to_string()
    }
    fn get(&self, j: &str) -> Value {
        self.run("job", json!({"op": "get", "job": j}))
    }
    /// waiting, held, queued, running, paused, done, failed, cancelled, gone.
    fn state(&self, j: &str) -> String {
        match self.call("job", json!({"op": "get", "job": j})) {
            Ok(o) if o["enabled"] == false && o["state"] == "waiting" => "held".into(),
            Ok(o) if o["paused"] == true && matches!(o["state"].as_str(), Some("running" | "queued")) => "paused".into(),
            Ok(o) => o["state"].as_str().unwrap().into(),
            Err(_) => "gone".into(),
        }
    }
    #[track_caller]
    fn until(&self, what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed().as_secs() < 60, "{what}: {}", self.run("job", json!({"op": "list"})));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    /// When a job wrote its first picture.
    fn began(&self, name: &str) -> Option<SystemTime> {
        std::fs::metadata(self.dir.join(name).join("f.000000.png")).ok()?.modified().ok()
    }
    /// The names in the order in which they began.
    fn order(&self, names: &[&str]) -> Vec<String> {
        let mut v: Vec<(SystemTime, String)> = names.iter().filter_map(|n| Some((self.began(n)?, n.to_string()))).collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    }
    /// A render that stands in the way of the others.
    fn block(&self) -> String {
        let b = self.job("block", "Long", true);
        self.until("it runs", || self.state(&b) == "running");
        self.run("render", json!({"op": "pause", "job": b}));
        b
    }
    fn index(&self, j: &str) -> usize {
        self.run("job", json!({"op": "list"}))["jobs"].as_array().unwrap().iter().position(|x| x["job"] == j).unwrap()
    }
}
/// What is started last and stands first runs first; what is held does not run until it is not; what is moved while others run takes its new place; jobs of
/// two timelines stand in one queue.
#[test]
fn jobs_run_in_the_order_of_the_queue() {
    let k = Kit::new("order");
    let block = k.block();
    // added in this order, started in another one
    let jobs: Vec<(&str, String)> = [("a", "Short"), ("b", "Short"), ("c", "Long"), ("d", "Short"), ("e", "Short")].iter().map(|(n, t)| (*n, k.job(n, t, false))).collect();
    let of = |n: &str| jobs.iter().find(|j| j.0 == n).unwrap().1.clone();
    // the long one is only two pictures long
    k.run("render", json!({"op": "set", "job": of("c"), "from": 0, "to": "0.08s", "timeline": "Long"}));
    for n in ["d", "c", "a", "e", "b"] {
        k.run("render", json!({"op": "start", "job": of(n)}));
    }
    assert!(["a", "b", "c", "d", "e"].iter().all(|n| k.state(&of(n)) == "queued"));
    // e to the front of all, b held, d away
    k.run("render", json!({"op": "move", "job": of("e"), "index": 0}));
    k.run("render", json!({"op": "set", "job": of("b"), "enabled": false}));
    k.run("render", json!({"op": "cancel", "job": of("d")}));
    assert_eq!((k.index(&of("e")), k.state(&of("d")).as_str()), (0, "cancelled"));
    assert!(k.order(&["a", "b", "c", "d", "e"]).is_empty(), "nothing has begun");
    k.run("render", json!({"op": "cancel", "job": block}));
    k.until("the last of them", || k.state(&of("c")) == "done");
    assert_eq!(k.order(&["a", "b", "c", "d", "e"]), ["e", "a", "c"]);
    assert_eq!((k.began("b"), k.began("d")), (None, None));
    // not held any more, it runs without being started again
    k.run("render", json!({"op": "set", "job": of("b"), "enabled": true}));
    k.until("the held one", || k.state(&of("b")) == "done");
    // again: what was cancelled, and what is done when it may replace its files
    k.run("render", json!({"op": "start", "job": of("d")}));
    k.until("the cancelled one", || k.state(&of("d")) == "done");
    let was = k.began("a").unwrap();
    let e = k.call("render", json!({"op": "start", "job": of("a")})).unwrap_err();
    assert!(format!("{e:#}").contains("exists"), "{e:#}");
    k.run("render", json!({"op": "start", "job": of("a"), "overwrite": true}));
    k.until("once more", || k.began("a").is_some_and(|t| t > was) && k.state(&of("a")) == "done");
    // everything that waits, in its order
    for n in ["x", "y", "z"] {
        k.job(n, "Short", false);
    }
    let y = k.run("job", json!({"op": "list"}))["jobs"].as_array().unwrap().iter().find(|j| j["name"] == "y").unwrap()["job"].as_str().unwrap().to_string();
    k.run("render", json!({"op": "move", "job": y, "index": 0}));
    k.run("render", json!({"op": "start"}));
    k.until("all of them", || ["x", "y", "z"].iter().all(|n| std::fs::read_dir(k.dir.join(n)).unwrap().count() == 40));
    assert_eq!(k.order(&["x", "y", "z"]), ["y", "x", "z"]);
}
/// A job in a state. "failed": a sound whose room is not there.
fn in_state(k: &Kit, state: &str) -> String {
    let long = || k.job("it", "Long", true);
    match state {
        "waiting" => k.job("it", "Short", false),
        "held" => {
            let j = k.job("it", "Short", false);
            k.run("render", json!({"op": "set", "job": j, "enabled": false}));
            j
        }
        "queued" => {
            k.block();
            k.job("it", "Short", true)
        }
        "running" => {
            let j = long();
            k.until("running", || k.state(&j) == "running");
            j
        }
        "paused" => {
            let j = long();
            k.until("running", || k.state(&j) == "running");
            k.run("render", json!({"op": "pause", "job": j}));
            j
        }
        "done" => {
            let j = k.job("it", "Short", true);
            k.until("done", || k.state(&j) == "done");
            j
        }
        "cancelled" => {
            let j = long();
            // (with a picture that is there: of one that is cancelled before it has written any nothing stands in the way)
            k.until("running", || k.state(&j) == "running" && k.began("it").is_some());
            k.run("render", json!({"op": "cancel", "job": j}));
            k.until("cancelled", || k.state(&j) == "cancelled");
            j
        }
        _ => {
            let p = k.dir.join("room.wav");
            pn_audio::offline::write_wav(&p, 48000, 1, 16, &[0.5; 100]).unwrap();
            k.run("timeline", json!({"op": "activate", "name": "Short"}));
            k.run("fx", json!({"op": "add", "target": "master", "type": "convolution", "values": {"ir": p}}));
            let o = k.run("render", json!({"op": "add", "start": false, "timeline": "Short", "path": k.dir.join("it.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}}));
            std::fs::remove_file(&p).unwrap();
            let j = o["job"].as_str().unwrap().to_string();
            k.run("render", json!({"op": "start", "job": j, "force": true}));
            k.until("failed", || k.state(&j) == "failed");
            j
        }
    }
}
/// What each does: the state that it is in then, or, where it is refused and stays as it is, why.
#[test]
fn every_operation_in_every_state() {
    const OPS: [&str; 8] = ["start", "pause", "resume", "cancel", "hold", "move", "duplicate", "remove"];
    const NOT: &str = "!is not being rendered";
    const TABLE: [(&str, [&str; 8]); 8] = [
        // it begins at once; "hold" of a held one releases it; nothing is left of one that is removed before it was started
        ("waiting", ["running", NOT, NOT, NOT, "held", "waiting", "waiting", "gone"]),
        ("held", ["!it is disabled", NOT, NOT, NOT, "waiting", "held", "held", "gone"]),
        ("queued", ["!waits in the queue already", "paused", "queued", "cancelled", "queued", "queued", "queued", "cancelled"]),
        ("running", ["!is being rendered already", "paused", "running", "cancelled", "!cancel it to change it", "running", "running", "cancelled"]),
        ("paused", ["!is being rendered already", "paused", "running", "cancelled", "!cancel it to change it", "paused", "paused", "cancelled"]),
        // the files that are there are not replaced unasked
        ("done", ["!exists", NOT, NOT, NOT, "done", "done", "done", "done"]),
        ("cancelled", ["!exists", NOT, NOT, NOT, "cancelled", "cancelled", "cancelled", "cancelled"]),
        ("failed", ["!room.wav is not there", NOT, NOT, NOT, "failed", "failed", "failed", "failed"]),
    ];
    for (state, row) in TABLE {
        for (op, want) in OPS.iter().zip(row) {
            let what = format!("{op} of a job that is {state}");
            let k = Kit::new(&format!("{state}-{op}"));
            let j = in_state(&k, state);
            assert_eq!(k.state(&j), state, "{op}");
            let other = k.job("other", "Short", false);
            let n = k.app.project().queue.len() as i64;
            let r = k.call("render", match *op {
                "hold" => json!({"op": "set", "job": j, "enabled": state == "held"}),
                "move" => json!({"op": "move", "job": other, "index": 0}),
                "remove" => json!({"op": "remove", "jobs": [j]}),
                op => json!({"op": op, "job": j}),
            });
            match (want.strip_prefix('!'), r) {
                (Some(why), Err(e)) => {
                    assert!(format!("{e:#}").contains(why), "{what}: {e:#}");
                    std::thread::sleep(Duration::from_millis(20));
                    assert_eq!(k.state(&j), state, "{what} is refused and changes nothing");
                }
                (None, Ok(_)) => {
                    // (a short one may be done already)
                    let t = Instant::now();
                    let ok = || k.state(&j) == want || want == "running" && k.state(&j) == "done";
                    while !ok() {
                        assert!(t.elapsed().as_secs() < 20, "{what}: it is {}, not {want}", k.state(&j));
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    assert!(ok(), "{what}: it does not stay {want}: {}", k.state(&j));
                }
                (w, r) => panic!("{what}: {w:?}, and {r:?}"),
            }
            let more = match *op { "duplicate" => 1, "remove" => -1, _ => 0 };
            assert_eq!(k.app.project().queue.len() as i64 - n, more, "{what}");
            // what is removed is not rendered on
            if *op == "remove" && state == "running" {
                let count = || std::fs::read_dir(k.dir.join("it")).unwrap().count();
                let now = count();
                std::thread::sleep(Duration::from_millis(60));
                assert_eq!(count(), now, "{what}");
            }
        }
    }
}
