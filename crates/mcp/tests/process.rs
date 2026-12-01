//! Real processes on real stdio: rows 65 to 69 of mcp-spec.md 19.3. This binary is its own server: with PN_MCP_CHILD set it serves instead of testing,
//! which is why it does without the test harness (that prints to stdout).
mod common;
use common::*;
use pn_mcp::testing::Setup;
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn main() {
    match std::env::var("PN_MCP_CHILD").as_deref() {
        Ok("stdio") => child_stdio(),
        Ok("shim") => child_shim(),
        Ok("engine") => child_engine(),
        _ => run_tests(),
    }
}

// ------------------------------------------------------------------ child
fn child_stdio() {
    let (srv, _) = server(fast());
    // Everything that could ever print to stdout.
    srv.registry().tool(Tool::new("noisy", "x").read_only().handler(|_, _| {
        println!("stray print");
        print!("no newline");
        std::io::stdout().flush()?;
        Command::new("/bin/echo").arg("stray child").status()?;
        std::fs::OpenOptions::new().write(true).open("/dev/stdout")?.write_all(b"stray open\n")?;
        eprintln!("to stderr");
        Ok("quiet")
    }));
    serve_stdio(&srv).unwrap();
}
fn child_shim() {
    let (srv, _) = server(fast());
    let path = std::env::var("PN_MCP_SOCKET").unwrap();
    let mut shim = Shim::new(&path).timeout(Duration::from_secs(20));
    if std::env::var("PN_MCP_START").is_ok() {
        shim = shim.start_with(|| {
            let mut c = Command::new(std::env::current_exe()?);
            c.env("PN_MCP_CHILD", "engine").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
            Ok(())
        });
    }
    shim.serve(&srv).unwrap();
}
fn child_engine() {
    let path = std::env::var("PN_MCP_SOCKET").unwrap();
    let (srv, _) = server(fast());
    let u = UnixServer::at(&srv, Path::new(&path));
    // Lives until the test removes the directory, at most as long as the watchdog lets it.
    while u.is_ok() && Path::new(&path).exists() {
        std::thread::sleep(ms(50));
    }
}

// ------------------------------------------------------------------ tests
type Test = (&'static str, fn());
fn run_tests() {
    const TESTS: &[Test] = &[
        ("output_purity", output_purity),
        ("startup_is_quick", startup_is_quick),
        ("eof", eof),
        ("signals", signals),
        ("closed_stdout", closed_stdout),
        ("two_instances", two_instances),
        ("shim_without_app", shim_without_app),
        ("shim_starts_engine", shim_starts_engine),
    ];
    watchdog();
    let filter: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    let mut failed = vec![];
    for (name, f) in TESTS.iter().filter(|t| filter.is_empty() || filter.iter().any(|f| t.0.contains(f))) {
        let ok = std::panic::catch_unwind(f).is_ok();
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
        if !ok {
            failed.push(*name);
        }
    }
    println!("\ntest result: {}. {} failed {failed:?}", if failed.is_empty() { "ok" } else { "FAILED" }, failed.len());
    std::process::exit(failed.len() as i32);
}
fn command(mode: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.env("PN_MCP_CHILD", mode);
    c
}
/// The same with the default for ^C, however this test was started: a background shell lets its children ignore it, and so would theirs. Perl
/// sets it back and becomes the child.
fn interruptible(mode: &str) -> Command {
    let mut c = Command::new("/usr/bin/perl");
    c.args(["-e", "$SIG{INT} = 'DEFAULT'; exec { $ARGV[0] } @ARGV or die $!"]).arg(std::env::current_exe().unwrap()).env("PN_MCP_CHILD", mode);
    c
}
/// A child with raw pipes.
struct Raw {
    c: Child,
    r: BufReader<std::process::ChildStdout>,
}
impl Raw {
    fn new(mut cmd: Command) -> Raw {
        let mut c = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        Raw { r: BufReader::new(c.stdout.take().unwrap()), c }
    }
    fn send(&mut self, m: &Value) {
        self.c.stdin.as_mut().unwrap().write_all(format!("{m}\n").as_bytes()).unwrap()
    }
    fn next(&mut self) -> Value {
        let mut l = String::new();
        self.r.read_line(&mut l).unwrap();
        serde_json::from_str(&l).unwrap_or_else(|e| panic!("{e}: {l:?}"))
    }
    /// Waits for the end of the process; returns its status, what was left on stdout, stderr and how long it took.
    fn end(mut self) -> (std::process::ExitStatus, String, String, Duration) {
        let t = Instant::now();
        let s = self.c.wait().unwrap();
        let t = t.elapsed();
        let (mut out, mut err) = (String::new(), String::new());
        self.r.read_to_string(&mut out).unwrap();
        self.c.stderr.take().unwrap().read_to_string(&mut err).unwrap();
        (s, out, err, t)
    }
    fn close_input(&mut self) {
        drop(self.c.stdin.take())
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        let _ = self.c.kill();
        let _ = self.c.wait();
    }
}
fn kill(signal: &str, pid: u32) {
    assert!(Command::new("/bin/kill").args([signal, &pid.to_string()]).status().unwrap().success())
}

/// Nothing but messages on stdout, whatever the process does and however poor its environment is.
fn output_purity() {
    let mut poor = command("stdio");
    poor.env_clear()
        .env("PN_MCP_CHILD", "stdio")
        .env("HOME", std::env::temp_dir())
        .env("POUNCE_HOME", std::env::temp_dir().join("pn-mcp-home"));
    let mut dt = command("stdio");
    dt.env("OS_ACTIVITY_DT_MODE", "1").env_remove("TMPDIR");
    for cmd in [command("stdio"), poor, dt] {
        let mut r = Raw::new(cmd);
        r.send(&modern("p", "server/discover", json!({})));
        assert_eq!(r.next()["id"], "p");
        for i in 0..3 {
            r.send(&call(i, "noisy", json!({})));
            assert_eq!(r.next()["result"]["content"][0]["text"], "quiet");
        }
        r.close_input();
        let (s, out, err, _) = r.end();
        assert!(s.success() && out.is_empty(), "{out}");
        for want in ["stray print", "no newline", "stray child", "to stderr"] {
            assert_eq!(err.matches(want).count(), 3, "{want}: {err}");
        }
    }
}
/// A client probes and gives up within seconds; the shim must answer in far less.
fn startup_is_quick() {
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        let mut r = Raw::new(command("stdio"));
        r.send(&modern("p", "server/discover", json!({})));
        r.next();
        best = best.min(t.elapsed());
    }
    println!("first answer after {best:?} (best of 5)");
    assert!(best < Duration::from_secs(2));
}
/// The end of stdin ends the process: idle, with a call running, with a subscription open.
fn eof() {
    let (mut idle, mut busy, mut subscribed) = (Raw::new(command("stdio")), Raw::new(command("stdio")), Raw::new(command("stdio")));
    for r in [&mut idle, &mut busy, &mut subscribed] {
        r.send(&modern("p", "server/discover", json!({})));
        r.next();
    }
    busy.send(&call(1, "sleep", json!({"ms": 60_000})));
    subscribed.send(&modern("l", "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}})));
    assert_eq!(subscribed.next()["method"], "notifications/subscriptions/acknowledged");
    // A call that is nearly done is still answered.
    idle.send(&call(2, "sleep", json!({"ms": 20})));
    let mut times = vec![];
    for (name, mut r) in [("idle", idle), ("busy", busy), ("subscribed", subscribed)] {
        r.close_input();
        let (s, out, _, t) = r.end();
        assert_eq!(s.code(), Some(0), "{name}");
        times.push(format!("{name} {t:?}"));
        match name {
            "idle" => assert!(out.contains("slept"), "{out}"),
            "busy" => assert_eq!(out, ""),
            _ => {
                let l: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
                assert!(
                    l.len() == 2 && l[0]["params"]["requestId"] == "l" && l[1]["id"] == "l" && l[1]["result"]["resultType"] == "complete",
                    "{out}"
                );
            }
        }
        assert!(t < Duration::from_secs(5), "{name}: {t:?}");
    }
    println!("exit after EOF: {}", times.join(", "));
}
fn signals() {
    for sig in ["-INT", "-TERM"] {
        let mut r = Raw::new(interruptible("stdio"));
        r.send(&modern("p", "server/discover", json!({})));
        r.next();
        r.send(&call(1, "sleep", json!({"ms": 60_000})));
        kill(sig, r.c.id());
        let (s, out, _, t) = r.end();
        assert!(!s.success() && out.is_empty() && t < Duration::from_secs(5), "{sig} {s} {t:?}");
    }
}
/// The client stops reading for good: the process notices at its next message and leaves.
fn closed_stdout() {
    let mut c = command("stdio").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut w = c.stdin.take().unwrap();
    drop(c.stdout.take());
    w.write_all(format!("{}\n", modern(1, "tools/list", json!({}))).as_bytes()).unwrap();
    let t = Instant::now();
    c.wait().unwrap();
    assert!(t.elapsed() < Duration::from_secs(5));
    drop(w);
}
/// Clients may start two instances and kill one after its first answer.
fn two_instances() {
    let (mut a, mut b) = (Raw::new(command("stdio")), Raw::new(command("stdio")));
    for r in [&mut a, &mut b] {
        r.send(&modern("p", "server/discover", json!({})));
        r.next();
    }
    a.c.kill().unwrap();
    a.c.wait().unwrap();
    b.send(&call(1, "echo", json!({"text": "unaffected"})));
    assert_eq!(b.next()["result"]["content"][0]["text"], "unaffected");
}
fn shim_without_app() {
    let path = temp_socket();
    for setup in [Setup::modern(), Setup::legacy()] {
        let c = TestClient::spawn(command("shim").env("PN_MCP_SOCKET", &path).stderr(Stdio::null()), setup).unwrap();
        assert!(c.request("tools/list", Value::Null).unwrap()["tools"].as_array().unwrap().len() > 10);
        let r = c.call("noargs", json!({})).unwrap();
        assert!(r.is_error && r.text().contains("Pounce is not running"), "{}", r.text());
    }
    assert!(!path.parent().unwrap().exists(), "no side effects");
}
/// The shim starts a headless engine on the first call; the engine and its jobs outlive the shim, killed the hard way.
fn shim_starts_engine() {
    let path = temp_socket();
    let start = || {
        TestClient::spawn(command("shim").env("PN_MCP_SOCKET", &path).env("PN_MCP_START", "1").stderr(Stdio::null()), Setup::modern())
            .unwrap()
    };
    let mut c = start();
    c.request("tools/list", Value::Null).unwrap();
    assert!(!path.exists(), "listing starts nothing");
    assert_eq!(c.call("noargs", json!({})).unwrap().text(), "fine");
    let v = c.call("render", json!({"ms": 3000, "wait_ms": 0})).unwrap().structured.unwrap();
    let id = v["job_id"].as_str().unwrap().to_string();
    c.child().unwrap().kill().unwrap();
    drop(c);
    let c = start();
    let mut state = String::new();
    while !["completed", "failed", "cancelled"].contains(&state.as_str()) {
        state = c.call("job_wait", json!({"job_id": id})).unwrap().structured.unwrap()["state"].as_str().unwrap().into();
    }
    assert_eq!(state, "completed");
    // The engine ends when its socket is gone.
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
