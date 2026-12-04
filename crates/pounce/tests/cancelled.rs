//! V-6, N1 of round 14: a request that is cancelled, whose client is gone or whose server ends changes nothing afterwards, in the project and in the
//! folders; what it had done before is named. The real server over stdio, and cancellations at any time of every long tool.
//! PN_CANCELS=n cancels each tool n times (4), PN_SEED=n chooses other times.
use pn_media::{Image, ImageFormat, save_image};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// One `pounce mcp` and its client.
struct Session {
    p: Child,
    w: Option<ChildStdin>,
    got: Arc<Mutex<HashMap<i64, Value>>>,
    n: i64,
    /// What answers said of calls that were cancelled.
    told: String,
}
impl Session {
    fn new(home: &Path) -> Session {
        let mut p = Command::new(env!("CARGO_BIN_EXE_pounce"))
            .arg("mcp")
            .env("POUNCE_HOME", home)
            .env("POUNCE_AUDIO", "null")
            .env("POUNCE_ENCODER_LOCK", "/nonexistent/none")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let got: Arc<Mutex<HashMap<i64, Value>>> = Arc::default();
        let (g, r) = (got.clone(), BufReader::new(p.stdout.take().unwrap()));
        std::thread::spawn(move || {
            for l in r.lines() {
                let Ok(l) = l else { break };
                let v: Value = serde_json::from_str(&l).unwrap();
                if let Some(id) = v["id"].as_i64() {
                    g.lock().unwrap().insert(id, v);
                }
            }
        });
        let mut s = Session { w: p.stdin.take(), p, got, n: 0, told: String::new() };
        let id = s.send("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}));
        s.answer(id, 30);
        s.write(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        s
    }
    fn write(&mut self, v: Value) {
        writeln!(self.w.as_mut().unwrap(), "{v}").unwrap();
    }
    fn send(&mut self, method: &str, params: Value) -> i64 {
        self.n += 1;
        let id = self.n;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }
    fn start(&mut self, tool: &str, args: &Value) -> i64 {
        let call = if tool == "batch" { json!({"name": tool, "arguments": args}) } else { json!({"name": "command_run", "arguments": {"id": tool, "args": args}}) };
        self.send("tools/call", call)
    }
    fn cancel(&mut self, id: i64) {
        self.write(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "the person stopped it"}}));
    }
    fn take(&self, id: i64) -> Option<Value> {
        self.got.lock().unwrap().remove(&id)
    }
    fn answer(&self, id: i64, seconds: u64) -> Value {
        let t = Instant::now();
        loop {
            if let Some(v) = self.take(id) {
                return v;
            }
            assert!(t.elapsed().as_secs() < seconds, "no answer to {id}");
            std::thread::sleep(ms(2));
        }
    }
    /// Its value, or the text of the refusal.
    fn read(v: &Value) -> Result<Value, String> {
        let r = &v["result"];
        if r["isError"] == true || r.is_null() {
            return Err(v.to_string());
        }
        Ok(r["structuredContent"].clone())
    }
    fn call(&mut self, tool: &str, args: Value) -> Value {
        let id = self.start(tool, &args);
        let v = Session::read(&self.answer(id, 90)).unwrap_or_else(|e| panic!("{tool} {args}: {e}"));
        if !v["cancelled_calls"].is_null() {
            self.told += &v["cancelled_calls"].to_string()
        }
        v
    }
    fn rev(&mut self) -> i64 {
        self.call("project_get", json!({"fields": ["project"]}))["rev"].as_i64().unwrap()
    }
    /// The project as it is, without what a copy has of its own.
    fn project(&mut self, d: &Path) -> Value {
        let f = d.join(format!("copy{}.pounce", self.n));
        self.call("project", json!({"op": "save_copy", "path": f}));
        let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        std::fs::remove_file(&f).unwrap();
        let p = if v["project"].is_object() { &mut v["project"] } else { &mut v };
        for k in ["uuid", "origins", "path", "name", "saved", "modified"] {
            p.as_object_mut().unwrap().remove(k);
        }
        v
    }
    /// Nothing runs any more.
    fn quiet(&mut self) {
        let t = Instant::now();
        loop {
            let l = self.call("job", json!({"op": "list"}));
            let busy = l["jobs"].as_array().unwrap().iter().any(|j| j["state"] == "running" || j["state"] == "queued");
            if !busy {
                break;
            }
            assert!(t.elapsed().as_secs() < 60, "{l}");
            std::thread::sleep(ms(10));
        }
        // what changes something takes its turn
        self.call("project_settings", json!({"op": "set", "values": {"notes": "x"}, "dry_run": true}));
    }
    fn end(mut self) {
        drop(self.w.take());
        self.p.wait().unwrap();
    }
}
/// Pictures that move: a shaking, textured ground with a bright thing on it; another one from the middle on.
fn pictures(d: &Path, name: &str, n: usize) -> PathBuf {
    let (w, h) = (640u32, 360u32);
    for i in 0..n {
        let (dx, dy) = (6.0 * (i as f32 * 0.9).sin(), 5.0 * (i as f32 * 1.3).cos());
        let other = i >= n / 2;
        let px = (0..w * h)
            .map(|k| {
                let (x, y) = ((k % w) as f32 + dx, (k / w) as f32 + dy);
                let s = if other { 0.05 } else { 0.11 };
                let g = 0.35 + 0.12 * (x * s).sin() * (y * s * 1.3).cos() + 0.10 * (x * 0.31 + y * 0.17).sin() + 0.08 * (x * 0.73 - y * 0.57).cos();
                let r = ((x - 450.0).powi(2) + (y - 180.0).powi(2)).sqrt();
                let t = if r < 70.0 { 0.5 } else { 0.0 };
                if other { [g * 0.5, g, g * 0.9, 1.0] } else { [g + t, g * 0.8 + t, g * 0.6, 1.0] }
            })
            .collect();
        save_image(&d.join(format!("{name}_{i:04}.jpg")), &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 0.9).unwrap();
    }
    d.join(format!("{name}_0000.jpg"))
}
fn files(d: &Path) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    let mut todo = vec![d.to_path_buf()];
    while let Some(x) = todo.pop() {
        for e in std::fs::read_dir(&x).into_iter().flatten().flatten() {
            let m = std::fs::symlink_metadata(e.path()).unwrap();
            let name = e.path().strip_prefix(d).unwrap().to_string_lossy().into_owned();
            if m.is_dir() {
                out.insert(format!("{name}/"), 0);
                todo.push(e.path())
            } else {
                out.insert(name, m.len());
            }
        }
    }
    out
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}
fn env(k: &str, d: u64) -> u64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}
struct Film {
    d: PathBuf,
    film: PathBuf,
    /// What is called, and where it writes.
    tools: Vec<(&'static str, &'static str, Value)>,
}
/// A film in `d`, and long calls about it.
fn film(d: &Path, s: &mut Session) -> Film {
    let _ = std::fs::remove_dir_all(d);
    for x in ["media", "more", "card", "gone"] {
        std::fs::create_dir_all(d.join(x)).unwrap();
    }
    let first = pictures(&d.join("media"), "shot", 80);
    for i in 0..60u32 {
        let px = (0..320 * 180).map(|k: u32| [((k * (i + 3)) % 251) as f32 / 251.0, 0.3, 0.2, 1.0]).collect();
        save_image(&d.join(format!("more/still {i} x.jpg")), &Image { w: 320, h: 180, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 0.9).unwrap();
    }
    for i in 0..12u32 {
        let data: Vec<u8> = (0..12_000_000u32).map(|k| (k.wrapping_mul(2_654_435_761).wrapping_add(i * 7919) >> 24) as u8).collect();
        std::fs::write(d.join(format!("card/C{i:04}.MOV")), data).unwrap();
    }
    let wave: Vec<f32> = (0..48_000 * 60).map(|i| (i as f32 * 0.05).sin() * 0.2 * (1.0 + (i as f32 * 0.0001).sin())).collect();
    pn_media::write_wav(&d.join("media/tone.wav"), 48_000, 1, 16, &wave).unwrap();
    s.call("project", json!({"op": "new"}));
    s.call("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [640, 360]}));
    let m = s.call("media_import", json!({"paths": [first], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone();
    let wav = s.call("media_import", json!({"paths": [d.join("media/tone.wav")]}))["imported"][0]["id"].clone();
    for _ in 0..3 {
        s.call("place", json!({"source": {"media": m}, "mode": "append"}));
    }
    let a = s.call("place", json!({"source": {"media": wav}, "mode": "overwrite", "at": 0}));
    let l = s.call("timeline_get", json!({"format": "full"}));
    let v1 = l["tracks"].as_array().unwrap().iter().find(|t| t["track"] == "V1").unwrap();
    let clips: Vec<String> = v1["clips"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(clips.len(), 3, "{l}");
    let w = s.call("grade_node", json!({"op": "window_add", "clip": clips[0], "shape": "circle", "values": {"center": [0.7, 0.5], "size": [0.3, 0.3]}}));
    let window = w["window"].as_str().unwrap_or_else(|| panic!("{w}")).to_string();
    let node = s.call("grade_node", json!({"op": "window_add", "clip": clips[2], "shape": "linear"}))["node"].to_string().replace('"', "").replace("node:", "");
    s.call("param_set", json!({"target": clips[0], "values": {"zoom": 1.2}}));
    // media that moved
    for i in 0..8u32 {
        std::fs::copy(d.join(format!("more/still {i} x.jpg")), d.join(format!("gone/lost {i} x.jpg"))).unwrap();
    }
    s.call("media_import", json!({"paths": (0..8).map(|i| d.join(format!("gone/lost {i} x.jpg"))).collect::<Vec<_>>()}));
    std::fs::rename(d.join("gone"), d.join("found")).unwrap();
    let film = d.join("film.pounce");
    s.call("project", json!({"op": "save_as", "path": film}));
    let sound = a["audio"][0].clone();
    let many: Vec<Value> = (0..120).map(|i| json!({"tool": "marker", "args": {"op": "add", "at": i as f64 / 25.0, "name": format!("m{i}")}})).collect();
    let tools = vec![
        ("stabilize", "", json!({"op": "analyze", "clips": clips, "again": true})),
        ("stabilize", "", json!({"op": "reframe", "clips": [clips[0]], "max_zoom": 1.5})),
        ("motion_track", "", json!({"op": "run", "target": window, "range": "clip", "at": 0, "direction": "forward"})),
        ("mask", "", json!({"op": "object", "clip": clips[2], "subject": "objects", "point": [0.7, 0.5], "target": format!("node:{}/{node}", clips[2].trim_start_matches("clip:"))})),
        ("media_analyze", "", json!({"op": "split_at_cuts", "clips": clips, "sensitivity": 0.9})),
        ("audio_process", "", json!({"op": "normalize", "clips": [sound], "mode": "lufs", "level": -20})),
        ("grade", "", json!({"op": "auto", "clips": clips})),
        ("grade", "", json!({"op": "match", "clips": [clips[1], clips[2]], "reference": clips[0]})),
        ("media_import", "", json!({"paths": [d.join("more")], "as_sequence": false})),
        ("media_relink", "", json!({"op": "auto", "folders": [d.join("found"), d.join("more"), d.join("media")], "loose": true})),
        ("media_ingest", "copies", json!({"paths": [d.join("card")], "to": d.join("copies"), "import": true})),
        ("project", "archive", json!({"op": "archive", "path": d.join("archive/a")})),
        ("interchange", "out", json!({"op": "export", "format": "otio", "path": d.join("out/f.otio"), "overwrite": true})),
        ("frame_save", "sheet", json!({"op": "contact_sheet", "path": d.join("sheet.jpg"), "count": 12, "overwrite": true})),
        ("batch", "", json!({"ops": many})),
    ];
    Film { d: d.into(), film, tools }
}
fn root(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cancelled-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// The folder without what a call writes into (`out`), and that part.
fn split(all: BTreeMap<String, u64>, out: &str) -> (BTreeMap<String, u64>, BTreeMap<String, u64>) {
    all.into_iter().partition(|(k, _)| out.is_empty() || !k.starts_with(out))
}
#[test]
fn a_cancelled_request_changes_nothing_afterwards() {
    let d = root("calls");
    let mut s = Session::new(&d.join("home"));
    let f = film(&d.join("work"), &mut s);
    let mut r = Rng(env("PN_SEED", 0x9E37_79B9_7F4A_7C15) | 1);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut turn = 0;
    for (tool, out, args) in &f.tools {
        let name = format!("{tool} {}", args["op"].as_str().unwrap_or(""));
        if std::env::var("PN_ONLY").is_ok_and(|o| !name.contains(&o)) {
            continue;
        }
        // what was measured is not there already
        let mut fresh = || {
            let mut args = args.clone();
            if *tool == "mask" {
                turn += 1;
                args["size"] = json!(900 + 4 * turn)
            }
            args
        };
        let (before, there) = (s.project(&d), files(&f.d));
        let back = |s: &mut Session| {
            while s.project(&d) != before {
                s.call("history", json!({"op": "undo"}));
            }
            for (k, _) in files(&f.d).iter().filter(|(k, _)| !there.contains_key(*k) && !k.ends_with('/')) {
                std::fs::remove_file(f.d.join(k)).unwrap();
            }
            if !out.is_empty() {
                let _ = std::fs::remove_dir_all(f.d.join(out));
            }
        };
        // how long it takes, and that it does something (the second time pictures and sound were read before)
        let mut long = ms(0);
        let mut all = 0;
        for _ in 0..2 {
            let rev = s.rev();
            let t = Instant::now();
            let id = s.start(tool, &fresh());
            let mut v = Session::read(&s.answer(id, 90)).unwrap_or_else(|e| panic!("{name}: {e}"));
            if let Some(j) = v["job"].as_str().or(v["job_id"].as_str()).filter(|j| j.starts_with("job_")).map(str::to_string) {
                v = s.call("job", json!({"op": "wait", "job": j}));
                assert_eq!(v["state"], "done", "{name}: {v}");
            }
            long = t.elapsed();
            assert!(s.rev() != rev || files(&f.d) != there, "{name} does nothing that could be seen: {v}");
            all = split(files(&f.d), out).1.keys().filter(|k| !k.ends_with('/') && !there.contains_key(*k)).count();
            back(&mut s);
        }
        println!("{name}: {:.2} s", long.as_secs_f64());
        for _ in 0..env("PN_CANCELS", 4) {
            let at = long.mul_f64(r.next() * 1.02);
            let (rev, there) = (s.rev(), files(&f.d));
            let id = s.start(tool, &fresh());
            std::thread::sleep(at);
            s.cancel(id);
            // the first call after it
            let now = s.rev();
            s.quiet();
            std::thread::sleep(ms(30));
            let said = s.call("project_get", json!({"fields": ["project"]}));
            let answered = s.take(id);
            let why = format!("{name}, cancelled after {:.3} of {:.3} s", at.as_secs_f64(), long.as_secs_f64());
            if let Some(v) = answered {
                // too late: it was answered, and it did what it said
                *seen.entry(format!("{name}: answered before")).or_default() += 1;
                Session::read(&v).unwrap_or_else(|e| panic!("{why}: {e}"));
                back(&mut s);
                continue;
            }
            assert_eq!(said["rev"].as_i64().unwrap(), now, "{why}: the project was changed afterwards: {said}");
            let (told, jobs) = (std::mem::take(&mut s.told), s.call("job", json!({"op": "list"})).to_string());
            let (same, mine) = split(files(&f.d), out);
            if now == rev {
                assert!(s.project(&d) == before, "{why}");
            } else {
                // it was done when it was cancelled: that is said
                assert!(told.contains("step '"), "{why}: rev {rev} to {now}, and nobody says so: {told}");
            }
            assert_eq!(same, split(there.clone(), out).0, "{why}: outside of its place");
            let part: Vec<&String> = mine.keys().filter(|k| !k.ends_with('/') && !there.contains_key(*k)).collect();
            for k in &part {
                let file = k.rsplit('/').next().unwrap();
                assert!(!file.starts_with('.') && !file.ends_with(".part"), "{why}: {k} is left");
                if *tool == "media_ingest" {
                    assert!(file.ends_with(".mhl") || mine[*k] == 12_000_000, "{why}: {k} is no whole file");
                    if !file.ends_with(".mhl") {
                        assert!(told.contains(file), "{why}: {k} is not named: {told}; {jobs}");
                        let list = part.iter().find(|x| x.ends_with(".mhl")).unwrap_or_else(|| panic!("{why}: no list"));
                        assert!(std::fs::read_to_string(f.d.join(list)).unwrap().contains(file), "{why}: {k} is not in the list");
                    }
                } else {
                    // (an archive is named by its project, which is written last: then all of it is there)
                    let whole = name == "project archive" && part.len() == all && part.iter().any(|x| x.ends_with(".pounce") && told.contains(x.as_str()));
                    assert!(whole || told.contains(file), "{why}: {k} is not named: {told}");
                }
            }
            if part.is_empty() {
                assert!(mine.keys().all(|k| there.contains_key(k)), "{why}: folders are left: {mine:?}");
            }
            *seen.entry(format!("{name}: {}", if now != rev { "done and named" } else if part.is_empty() { "nothing" } else { "a part" })).or_default() += 1;
            back(&mut s);
        }
    }
    for (k, n) in &seen {
        println!("{n:3} {k}");
    }
    s.end();
    std::fs::remove_dir_all(d).unwrap();
}
/// How a session ends.
#[derive(Clone, Copy, Debug)]
enum End {
    /// The client dies: nobody writes, nobody reads.
    Gone,
    /// It closes the session and still reads.
    Closed,
    /// The server is told to end.
    Stopped,
}
/// The client is gone, the session is closed, the server is stopped, while long calls run and wait: nothing of them is in what is kept of the project,
/// no part of a file is left, and what was copied whole is listed.
#[test]
fn a_session_that_ends_takes_its_calls_with_it() {
    let d = root("ends");
    let mut s = Session::new(&d.join("home"));
    let f = film(&d.join("work"), &mut s);
    let saved = std::fs::read(&f.film).unwrap();
    let tool = |n: &str| f.tools.iter().find(|t| t.0 == n).unwrap();
    s.end();
    let kept = |d: &Path| files(&d.join("home")).into_keys().filter(|k| k.contains("Autosave/") && k.ends_with(".pounce")).collect::<Vec<_>>();
    let before = kept(&d);
    let mut r = Rng(env("PN_SEED", 0x9E37_79B9_7F4A_7C15) | 1);
    for end in [End::Gone, End::Closed, End::Stopped] {
        for (t, out, args) in ["stabilize", "motion_track", "media_ingest", "project"].map(tool) {
            let there = split(files(&f.d), out);
            let (read, write) = std::io::pipe().unwrap();
            let mut p = Command::new(env!("CARGO_BIN_EXE_pounce"))
                .arg("mcp")
                .env("POUNCE_HOME", d.join("home"))
                .env("POUNCE_AUDIO", "null")
                .env("POUNCE_ENCODER_LOCK", "/nonexistent/none")
                .stdin(Stdio::piped())
                .stdout(write)
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let (mut w, mut read) = (p.stdin.take().unwrap(), BufReader::new(read));
            let mut send = |id: i64, method: &str, params: Value| writeln!(w, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
            let mut until = |id: i64| loop {
                let mut l = String::new();
                assert!(read.read_line(&mut l).unwrap() > 0, "it ended");
                if serde_json::from_str::<Value>(&l).unwrap()["id"] == id {
                    break l;
                }
            };
            send(1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}));
            until(1);
            send(2, "tools/call", json!({"name": "project", "arguments": {"op": "open", "path": f.film}}));
            let l = until(2);
            assert!(l.contains("\"isError\":false") || !l.contains("isError\":true"), "{l}");
            // the long call, and one that waits for its turn behind another
            send(3, "tools/call", json!({"name": "command_run", "arguments": {"id": t, "args": args}}));
            send(4, "tools/call", json!({"name": "command_run", "arguments": {"id": "grade", "args": {"op": "auto", "clips": "all"}}}));
            send(5, "tools/call", json!({"name": "project", "arguments": {"op": "archive", "path": d.join("work/late")}}));
            std::thread::sleep(ms((r.next() * if *t == "project" { 6.0 } else if *t == "media_ingest" { 30.0 } else { 60.0 }) as u64));
            let why = format!("{end:?} {t}");
            match end {
                End::Gone => drop((w, read)),
                End::Closed => {
                    drop(w);
                    std::thread::spawn(move || read.lines().count());
                }
                End::Stopped => {
                    Command::new("kill").arg("-TERM").arg(p.id().to_string()).status().unwrap();
                    std::thread::spawn(move || (w, read.lines().count()));
                }
            }
            let t0 = Instant::now();
            p.wait().unwrap();
            assert!(t0.elapsed().as_secs_f64() < 8.0, "{why}: it took {:.1} s to end", t0.elapsed().as_secs_f64());
            assert!(std::fs::read(&f.film).unwrap() == saved, "{why}: the file was written");
            // what was done before its end came is a step that was made: none but the short one can be
            for k in kept(&d).iter().filter(|k| !before.contains(k)) {
                let kept = std::fs::read_to_string(d.join("home").join(k)).unwrap();
                assert!(!kept.contains("\"stabilization\"") && !kept.contains("track_pos"), "{why}: the project was changed: {k}");
                std::fs::remove_file(d.join("home").join(k)).unwrap();
            }
            let now = split(files(&f.d), out);
            let _ = std::fs::remove_dir_all(d.join("work/late"));
            let late: Vec<&String> = now.0.keys().filter(|k| k.starts_with("late")).collect();
            assert!(late.is_empty() || late.iter().any(|k| k.ends_with(".pounce")), "{why}: a part of an archive: {late:?}");
            let rest: BTreeMap<_, _> = now.0.iter().filter(|(k, _)| !k.starts_with("late")).collect();
            assert!(rest == there.0.iter().collect(), "{why}: {rest:?}");
            if *t == "media_ingest" {
                let names: Vec<&String> = now.1.keys().filter(|k| !k.ends_with('/')).collect();
                // (of twelve files; the list is one more name)
                assert!(names.iter().filter(|k| !k.ends_with(".mhl")).count() < 12, "{why}: the copying went on: {names:?}");
                let list = names.iter().find(|k| k.ends_with(".mhl")).map(|k| std::fs::read_to_string(f.d.join(k)).unwrap());
                for k in names.iter().filter(|k| !k.ends_with(".mhl")) {
                    let file = k.rsplit('/').next().unwrap();
                    assert!(now.1[k.as_str()] == 12_000_000 && list.as_ref().is_some_and(|l| l.contains(file)), "{why}: {k} is left: {names:?}");
                }
            } else if *t == "project" && !now.1.is_empty() {
                assert!(now.1.keys().any(|k| k.ends_with(".pounce")), "{why}: a part of an archive: {:?}", now.1);
            }
            if !out.is_empty() {
                let _ = std::fs::remove_dir_all(f.d.join(out));
            }
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
/// Several calls of one session: the one that is cancelled (as a client does when its time is up) leaves the others alone, and its number can be used
/// for another call at once.
#[test]
fn only_the_call_that_is_cancelled_ends() {
    let d = root("several");
    let mut s = Session::new(&d.join("home"));
    let f = film(&d.join("work"), &mut s);
    let args = |n: &str, op: &str| f.tools.iter().find(|t| t.0 == n && t.2["op"].as_str().unwrap_or("") == op).unwrap().2.clone();
    let rev = s.rev();
    let (a, b) = (s.start("stabilize", &args("stabilize", "analyze")), s.start("media_ingest", &args("media_ingest", "")));
    let c = s.start("motion_track", &args("motion_track", "run"));
    let short = s.start("marker", &json!({"op": "add", "at": 1, "name": "in between"}));
    std::thread::sleep(ms(25));
    s.cancel(a);
    Session::read(&s.answer(short, 60)).unwrap();
    // the number is free
    s.write(json!({"jsonrpc": "2.0", "id": a, "method": "tools/call", "params": {"name": "project_get", "arguments": {}}}));
    let again = Session::read(&s.answer(a, 30)).unwrap();
    assert!(again["project"].is_object(), "{again}");
    let done = Session::read(&s.answer(b, 90)).unwrap();
    assert!(done["complete"] == true && done["imported"].as_array().is_some() && files(&f.d).keys().filter(|k| k.starts_with("copies") && k.ends_with(".MOV")).count() == 12, "{done}");
    let t = Session::read(&s.answer(c, 90)).unwrap();
    assert!(t["stopped"] == false && t["rev"].as_i64() > Some(rev), "{t}");
    s.quiet();
    let l = s.call("timeline_get", json!({"format": "full"})).to_string();
    let p = s.project(&d).to_string();
    assert!(l.contains("in between") && p.contains("track_pos") && !p.contains("\"stabilization\""), "{l}");
    // who looks at what became of it
    let jobs = s.call("job", json!({"op": "list"}));
    let mine = jobs["jobs"].as_array().unwrap().iter().find(|j| j["tool"] == "command_run" && j["state"] == "cancelled").unwrap_or_else(|| panic!("{jobs}"));
    assert_eq!(mine["message"], "Cancelled by request; nothing was changed", "{mine}");
    s.end();
    std::fs::remove_dir_all(d).unwrap();
}
