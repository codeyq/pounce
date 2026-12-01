//! A real `pounce mcp` over stdio, with its client, and a folder of its own with a library and a film.
#![allow(dead_code)]
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// One `pounce mcp` and its client.
pub struct Session {
    pub p: Child,
    w: Option<ChildStdin>,
    got: Arc<Mutex<HashMap<i64, Value>>>,
    pub n: i64,
}
impl Session {
    pub fn new(home: &Path, client: &str) -> Session {
        Session::with(home, client, &[])
    }
    pub fn with(home: &Path, client: &str, args: &[&str]) -> Session {
        let mut p = Command::new(env!("CARGO_BIN_EXE_pounce")).arg("mcp").args(args).env("POUNCE_HOME", home).env("POUNCE_AUDIO", "null").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let got: Arc<Mutex<HashMap<i64, Value>>> = Arc::default();
        let (g, r) = (got.clone(), BufReader::new(p.stdout.take().unwrap()));
        std::thread::spawn(move || {
            for l in r.lines() {
                let Ok(l) = l else { break };
                let Ok(v) = serde_json::from_str::<Value>(&l) else { break };
                if let Some(id) = v["id"].as_i64() {
                    g.lock().unwrap().insert(id, v);
                }
            }
        });
        let mut s = Session { w: p.stdin.take(), p, got, n: 0 };
        s.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": client, "version": "1"}}));
        s.write(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        s
    }
    pub fn write(&mut self, v: Value) {
        writeln!(self.w.as_mut().unwrap(), "{v}").unwrap();
    }
    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        self.n += 1;
        let id = self.n;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let t = Instant::now();
        loop {
            if let Some(v) = self.got.lock().unwrap().remove(&id) {
                return v;
            }
            assert!(t.elapsed().as_secs() < 60, "no answer to {method}");
            std::thread::sleep(ms(2));
        }
    }
    pub fn call(&mut self, tool: &str, a: Value) -> Value {
        let v = self.ask("tools/call", json!({"name": "command_run", "arguments": {"id": tool, "args": a}}));
        let r = &v["result"];
        assert!(r["isError"] != true && v["error"].is_null(), "{tool} {a}: {v}");
        r["structuredContent"].clone()
    }
    pub fn refused(&mut self, tool: &str, a: Value) -> String {
        let v = self.ask("tools/call", json!({"name": "command_run", "arguments": {"id": tool, "args": a}}));
        assert!(v["result"]["isError"] == true || !v["error"].is_null(), "{tool} {a}: {v}");
        v.to_string()
    }
    pub fn marks(&mut self, from: usize, n: usize, who: &str) {
        for k in from..from + n {
            self.call("marker", json!({"op": "add", "at": format!("{}f", k + 1), "name": format!("{who}-{k}")}));
        }
    }
    /// What is open, by the names of its markers.
    pub fn names(&mut self) -> Vec<String> {
        let o = self.call("marker", json!({"op": "list"}));
        o["markers"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
    }
    pub fn autosaves(&mut self) -> Vec<Value> {
        self.call("project", json!({"op": "recover"}))["autosaves"].as_array().unwrap().clone()
    }
    /// Until what is open is kept, with the last of its edits.
    pub fn kept(&mut self, word: &str) -> PathBuf {
        let t = Instant::now();
        loop {
            for a in self.autosaves() {
                let f = PathBuf::from(a["path"].as_str().unwrap());
                if std::fs::read_to_string(&f).is_ok_and(|s| s.contains(&format!("\"{word}\""))) {
                    return f;
                }
            }
            assert!(t.elapsed().as_secs() < 30, "{word} is not kept");
            std::thread::sleep(ms(20));
        }
    }
    pub fn end(mut self, how: &str) {
        match how {
            "killed" => self.p.kill().unwrap(),
            "client gone" => drop(self.w.take()),
            _ => {
                Command::new("/bin/kill").arg("-TERM").arg(self.p.id().to_string()).status().unwrap();
            }
        }
        let t = Instant::now();
        while self.p.try_wait().unwrap().is_none() {
            assert!(t.elapsed().as_secs() < 60, "{how}: the server does not end");
            std::thread::sleep(ms(5));
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.p.kill();
        let _ = self.p.wait();
    }
}
pub struct Rig {
    pub dir: PathBuf,
    pub home: PathBuf,
    pub film: PathBuf,
}
impl Rig {
    /// A film with a timeline, saved.
    pub fn new(n: &str) -> Rig {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/unsaved").join(format!("{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("films")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let r = Rig { home: dir.join("home"), film: dir.join("films/film.pounce"), dir };
        let mut s = r.session("maker");
        s.call("project", json!({"op": "new", "name": "film", "path": r.film}));
        s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        s.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20s"}}));
        s.call("project", json!({"op": "save"}));
        s.end("client gone");
        r
    }
    pub fn session(&self, client: &str) -> Session {
        Session::new(&self.home, client)
    }
    pub fn open(&self, s: &mut Session) -> Value {
        s.call("project", json!({"op": "open", "path": self.film}))
    }
    /// Every file that Pounce keeps, with its content.
    pub fn library(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else { drop(out.insert(p.clone(), std::fs::read(&p).unwrap_or_default())) }
            }
        }
        let mut v = BTreeMap::new();
        walk(&self.dir, &mut v);
        v
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
