//! Many calls at once, backpressure, slow and vanishing clients, and a shim between client and engine.
//! Sized for every test run; `PN_MCP_LOAD=n` multiplies the work.
mod common;
use common::*;
use pn_mcp::testing::Setup;
use pn_mcp::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

fn load() -> usize {
    std::env::var("PN_MCP_LOAD").ok().and_then(|n| n.parse().ok()).unwrap_or(1)
}

/// 200 calls in flight on one connection: every one is answered once, at most 16 run at a time, and reads overlap.
#[test]
fn many_calls_on_one_connection() {
    for k in LINES {
        let mut r = Rig::new(k);
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (n2, p2) = (now.clone(), peak.clone());
        r.srv.registry().tool(Tool::new("busy", "x").read_only().handler(move |_, _| {
            p2.fetch_max(n2.fetch_add(1, SeqCst) + 1, SeqCst);
            std::thread::sleep(ms(10));
            n2.fetch_sub(1, SeqCst);
            Ok("ok")
        }));
        for round in 0..load() {
            for i in 0..200 {
                r.send(&call(
                    i,
                    if i % 10 == 9 { "edit" } else { "busy" },
                    if i % 10 == 9 { json!({"name": format!("{round}-{i}")}) } else { json!({}) },
                ));
            }
            let ids: HashSet<i64> = (0..200).map(|_| r.next()["id"].as_i64().unwrap()).collect();
            assert_eq!(ids.len(), 200);
            r.silent();
        }
        let peak = peak.load(SeqCst);
        assert!((2..=16).contains(&peak), "{peak}");
        assert_eq!(r.probe.applied(), (0..load()).flat_map(|n| (0..20).map(move |i| format!("{n}-{}", i * 10 + 9))).collect::<Vec<_>>());
    }
}
/// The same over HTTP, where every call has its own connection.
#[test]
fn many_calls_over_http() {
    let r = Rig::new(Kind::Http);
    let threads: Vec<_> = (0..20)
        .map(|t| {
            let link = r.link.clone().unwrap();
            std::thread::spawn(move || {
                for i in 0..10 * load() {
                    let x = link.post(&call(t * 1000 + i as i64, "echo", json!({"text": format!("{t}/{i}")}))).unwrap();
                    assert_eq!(x.messages[0]["result"]["content"][0]["text"], format!("{t}/{i}"));
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
}
/// Several clients on one socket, both eras, all at once.
#[test]
fn many_clients() {
    let (srv, _) = server(fast());
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let threads: Vec<_> = (0..20)
        .map(|t| {
            let path = u.path().to_path_buf();
            std::thread::spawn(move || {
                let c = TestClient::unix(&path, if t % 2 == 0 { Setup::modern() } else { Setup::legacy() }).unwrap();
                let calls: Vec<_> = (0..10 * load()).map(|i| (i, c.call_start("echo", json!({"text": format!("{t}/{i}")})))).collect();
                for (i, p) in calls {
                    assert_eq!(p.wait(LONG * 3).unwrap().unwrap()["content"][0]["text"], format!("{t}/{i}"));
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    eventually("all gone", || srv.clients().is_empty());
    std::fs::remove_dir_all(u.path().parent().unwrap()).unwrap();
}
/// Cancellations that race with completion, from another thread: never two answers, never a hang.
#[test]
fn cancellation_races() {
    let (srv, _) = server(fast());
    let c = Arc::new(TestClient::new(&srv));
    let n = 300 * load();
    let done: usize = (0..n)
        .map(|i| {
            let p = c.call_start("sleep", json!({"ms": i % 3}));
            let (c2, id) = (c.clone(), p.id.clone());
            let t = std::thread::spawn(move || c2.cancel(&id));
            let answered = p.wait(ms(if i % 10 == 0 { 100 } else { 4 })).is_some();
            t.join().unwrap();
            answered as usize
        })
        .sum();
    assert_eq!(c.call("echo", json!({"text": "alive"})).unwrap().text(), "alive");
    assert!(c.stray(ms(1)).is_none_or(|m| m.get("error").is_none()));
    println!("{done} of {n} answered in spite of the cancellation");
}
/// A client that sends without reading is stopped by backpressure, not by growing buffers, and gets every answer once it reads.
#[test]
fn backpressure() {
    let (srv, _) = server(Config { max_queued: 64, ..fast() });
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let s = UnixStream::connect(u.path()).unwrap();
    let mut w = s.try_clone().unwrap();
    let (n, text) = (2500 * load(), "x".repeat(20_000));
    let sent = Arc::new(AtomicUsize::new(0));
    let sent2 = sent.clone();
    let t = std::thread::spawn(move || {
        for i in 0..n {
            w.write_all(format!("{}\n", call(i, "echo", json!({"text": text}))).as_bytes()).unwrap();
            sent2.store(i + 1, SeqCst);
        }
    });
    // Wait until the writer is stuck.
    let last = AtomicUsize::new(0);
    eventually("stuck", || {
        std::thread::sleep(ms(300));
        let now = sent.load(SeqCst);
        now == n || last.swap(now, SeqCst) == now
    });
    let stuck = sent.load(SeqCst);
    assert!(stuck < n, "nothing held the client back");
    assert!(stuck * 20_000 < 100 << 20, "{stuck}");
    // Others are served meanwhile.
    let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
    assert_eq!(c.call("echo", json!({"text": "other"})).unwrap().text(), "other");
    let mut r = BufReader::new(s);
    let mut ids = HashSet::new();
    let mut l = Vec::new();
    for _ in 0..n {
        l.clear();
        r.read_until(b'\n', &mut l).unwrap();
        ids.insert(serde_json::from_slice::<Value>(&l).unwrap()["id"].as_i64().unwrap());
    }
    assert_eq!(ids.len(), n);
    t.join().unwrap();
    std::fs::remove_dir_all(u.path().parent().unwrap()).unwrap();
}
/// Clients that vanish in the middle of their calls: the work stops, nothing is left behind.
#[test]
fn vanishing_clients() {
    let (srv, probe) = server(fast());
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let n = 20;
    for i in 0..n {
        let mut s = UnixStream::connect(u.path()).unwrap();
        let mut b =
            format!("{}\n{}\n", call(1, "sleep", json!({"ms": 30_000})), call(2, "edit", json!({"name": i.to_string(), "ms": 30_000})));
        if i % 2 == 0 {
            b += &call(3, "sleep", json!({})).to_string()[..40];
        }
        s.write_all(b.as_bytes()).unwrap();
        eventually("started", || probe.started.load(SeqCst) > i);
    }
    eventually("stopped", || probe.stopped.load(SeqCst) == n);
    let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
    assert!(!c.call("edit", json!({"name": "after"})).unwrap().is_error, "the serial lane is free again");
    assert_eq!(probe.applied(), ["after"]);
    std::fs::remove_dir_all(u.path().parent().unwrap()).unwrap();
}
/// Somebody's file that has the name of the socket stays, at the start and at the end.
#[test]
fn only_sockets_are_removed() {
    let (srv, _) = server(fast());
    let path = temp_socket();
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::set_permissions(path.parent().unwrap(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(&path, "precious").unwrap();
    assert!(UnixServer::at(&srv, &path).err().is_some_and(|e| format!("{e:#}").contains("not a socket")));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "precious");
    std::fs::remove_file(&path).unwrap();
    let mut u = UnixServer::at(&srv, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, "precious").unwrap();
    u.stop();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "precious");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
/// More clients than allowed are turned away; a deleted socket does not keep the server from stopping.
#[test]
fn socket_housekeeping() {
    let (srv, _) = server(fast());
    let path = temp_socket();
    let mut u = UnixServer::at(&srv, &path).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(UnixServer::at(&srv, &path).is_err(), "somebody serves it already");
    let held: Vec<_> = (0..64).map(|_| UnixStream::connect(&path).unwrap()).collect();
    std::thread::sleep(ms(100));
    let mut s = UnixStream::connect(&path).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    assert!(matches!(s.read(&mut [0; 8]), Ok(0) | Err(_)), "the 65th client is turned away");
    drop(held);
    eventually("room again", || TestClient::unix(&path, Setup::modern()).is_ok());
    u.stop();
    assert!(!path.exists());
    // What a dead process left behind is taken over.
    drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
    assert!(path.exists());
    let mut u = UnixServer::at(&srv, &path).unwrap();
    assert!(TestClient::unix(&path, Setup::modern()).is_ok());
    std::fs::remove_file(&path).unwrap();
    let t = Instant::now();
    u.stop();
    assert!(t.elapsed() < Duration::from_secs(5));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
/// The registry changes while clients list and call.
#[test]
fn registry_changes_under_load() {
    let (srv, _) = server(Config { list_interval: ms(1), ..fast() });
    let stop = Arc::new(AtomicUsize::new(0));
    let (reg, s2) = (srv.registry().clone(), stop.clone());
    let t = std::thread::spawn(move || {
        while s2.load(SeqCst) == 0 {
            reg.tool(Tool::new("extra", "x").read_only().handler(|_, _| Ok("extra")));
            reg.remove_tool("extra");
            std::thread::sleep(ms(1));
        }
    });
    let c = TestClient::new(&srv);
    for _ in 0..200 * load() {
        let n = c.request("tools/list", Value::Null).unwrap()["tools"].as_array().unwrap().len();
        assert!((17..=19).contains(&n), "{n}");
        match c.call("extra", json!({})) {
            Ok(r) => assert_eq!(r.text(), "extra"),
            Err(e) => assert_eq!(e.code, -32602),
        }
    }
    stop.store(1, SeqCst);
    t.join().unwrap();
}

// ------------------------------------------------------------------ shim
struct Relay {
    engine: Server,
    probe: Arc<Probe>,
    unix: Option<UnixServer>,
    shim: Server,
    path: std::path::PathBuf,
}
impl Relay {
    fn new(cfg: Config) -> Relay {
        let (engine, probe) = server(cfg.clone());
        let path = temp_socket();
        let unix = Some(UnixServer::at(&engine, &path).unwrap());
        let (shim, _) = server(cfg);
        Shim::new(&path).timeout(ms(800)).attach(&shim).unwrap();
        Relay { engine, probe, unix, shim, path }
    }
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.unix.take();
        let _ = std::fs::remove_dir_all(self.path.parent().unwrap());
    }
}
#[test]
fn shim_relays() {
    for setup in [Setup::modern().forms(), Setup::legacy().forms(), Setup::new(Rev::V2025_06_18).forms()] {
        let x = Relay::new(fast());
        let legacy = !setup.rev.modern();
        let c = TestClient::with(&x.shim, setup.name("claude-code"));
        // Static methods need no engine.
        assert!(c.request("tools/list", Value::Null).unwrap()["tools"].as_array().unwrap().len() > 10);
        c.request("prompts/list", Value::Null).unwrap();
        assert!(x.engine.clients().is_empty());
        // Everything else arrives there, with the client's identity.
        let who = c.call("whoami", json!({})).unwrap().structured.unwrap_or_default();
        assert!(who["name"] == "claude-code" && who["rev"] == c.rev().as_str() && who["elicit"] == true, "{who}");
        assert_eq!(x.engine.clients().iter().map(|c| c.name.clone()).collect::<Vec<_>>(), ["claude-code"]);
        assert_eq!(c.call("edit", json!({"name": "a"})).unwrap().text(), "applied \"a\"");
        assert_eq!(x.probe.applied(), ["a"]);
        assert!(c.call("typed", json!({})).unwrap().is_error);
        assert_eq!(c.call("nope", json!({})).unwrap_err().code, -32602);
        assert_eq!(
            c.request("resources/read", json!({"uri": "pounce://sequence/seq_1"})).unwrap()["contents"][0]["text"],
            "{\"id\":\"seq_1\"}"
        );
        assert!(c.request("prompts/get", json!({"name": "rough_cut", "arguments": {"target_seconds": "5"}})).is_ok());
        // Progress.
        let p = c.start("tools/call", json!({"name": "progress", "arguments": {}, "_meta": {"progressToken": "t"}}));
        assert!(p.wait(LONG).unwrap().is_ok());
        assert_eq!(c.notification("notifications/progress", SEC).unwrap()["params"]["progressToken"], "t");
        // Questions to the user.
        c.on_ask(|_, _| Ok(json!({"action": "accept", "content": {"confirm": true}})));
        assert_eq!(c.call("overwrite", json!({})).unwrap().text(), "replaced");
        // Cancellation reaches the engine.
        let p = c.call_start("sleep", json!({"ms": 30_000}));
        eventually("started", || x.probe.started.load(SeqCst) == 1);
        c.cancel(&p.id);
        eventually("stopped", || x.probe.stopped.load(SeqCst) == 1);
        assert!(p.wait(ms(50)).is_none());
        // Subscriptions.
        let uri = "pounce://sequence/seq_1";
        if legacy {
            c.request("resources/subscribe", json!({"uri": uri})).unwrap();
        } else {
            c.start_as(
                "l".into(),
                "subscriptions/listen",
                json!({"notifications": {"toolsListChanged": true, "resourceSubscriptions": [uri]}}),
            );
            c.notification("notifications/subscriptions/acknowledged", LONG).unwrap();
        }
        let reg = x.engine.registry().clone();
        eventually("updated", || {
            reg.resource_updated(uri);
            c.notification("notifications/resources/updated", ms(100)).is_some_and(|n| n["params"]["uri"] == uri)
        });
        reg.announce(Change::Tools);
        assert!(c.notification("notifications/tools/list_changed", LONG).is_some());
    }
}
/// The engine has other tools than the shim's copy: the client is told, and then sees the engine's list.
#[test]
fn shim_with_other_registry() {
    let x = Relay::new(fast());
    x.engine.registry().tool(Tool::new("brand_new", "x").title("New").read_only().handler(|_, _| Ok("new")));
    let c = TestClient::with(&x.shim, Setup::legacy());
    let has = |c: &TestClient| {
        c.request("tools/list", Value::Null).unwrap()["tools"].as_array().unwrap().iter().any(|t| t["name"] == "brand_new")
    };
    assert!(!has(&c));
    assert_eq!(c.call("brand_new", json!({})).unwrap().text(), "new");
    assert!(c.notification("notifications/tools/list_changed", LONG).is_some());
    assert!(has(&c));
}
/// The engine goes away in the middle of a call and comes back.
#[test]
fn shim_survives_the_engine() {
    let mut x = Relay::new(fast());
    let c = TestClient::with(&x.shim, Setup::modern());
    c.start_as("l".into(), "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}}));
    c.notification("notifications/subscriptions/acknowledged", LONG).unwrap();
    let p = c.call_start("sleep", json!({"ms": 30_000}));
    let q = c.start("resources/read", json!({"uri": "pounce://project"}));
    assert!(q.wait(LONG).unwrap().is_ok());
    eventually("started", || x.probe.started.load(SeqCst) == 1);
    x.unix.take();
    let r = p.wait(LONG).unwrap().unwrap();
    assert!(r["isError"] == true && r["content"][0]["text"].as_str().unwrap().contains("may or may not have taken effect"), "{r}");
    // Nobody there: a clear error, and the static methods still work.
    let r = c.call("noargs", json!({})).unwrap();
    assert!(r.is_error && r.text().contains("Pounce is not running"), "{}", r.text());
    assert_eq!(c.request("resources/read", json!({"uri": "pounce://project"})).unwrap_err().code, -32603);
    assert!(c.request("tools/list", Value::Null).is_ok());
    // Back again, with the subscription restored.
    x.unix = Some(UnixServer::at(&x.engine, &x.path).unwrap());
    assert_eq!(c.call("noargs", json!({})).unwrap().text(), "fine");
    let reg = x.engine.registry().clone();
    eventually("restored", || {
        reg.announce(Change::Tools);
        c.notification("notifications/tools/list_changed", ms(100)).is_some()
    });
}
/// Nobody listens: the supplied closure starts an engine, once, and every waiting call is answered.
#[test]
fn shim_starts_the_engine() {
    let (engine, _) = server(fast());
    let (shim, _) = server(fast());
    let path = temp_socket();
    let started = Arc::new(AtomicUsize::new(0));
    let (s2, p2, e2) = (started.clone(), path.clone(), engine.clone());
    let slot = Arc::new(std::sync::Mutex::new(None));
    let slot2 = slot.clone();
    Shim::new(&path)
        .start_with(move || {
            s2.fetch_add(1, SeqCst);
            let (p, e, slot) = (p2.clone(), e2.clone(), slot2.clone());
            std::thread::spawn(move || {
                std::thread::sleep(ms(150));
                *slot.lock().unwrap() = Some(UnixServer::at(&e, &p).unwrap());
            });
            Ok(())
        })
        .attach(&shim)
        .unwrap();
    let c = TestClient::with(&shim, Setup::modern());
    c.request("tools/list", Value::Null).unwrap();
    assert_eq!(started.load(SeqCst), 0, "listing starts nothing");
    let calls: Vec<_> = (0..5).map(|_| c.call_start("noargs", json!({}))).collect();
    for p in calls {
        assert_eq!(p.wait(LONG).unwrap().unwrap()["content"][0]["text"], "fine");
    }
    assert_eq!(started.load(SeqCst), 1);
    slot.lock().unwrap().take();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
/// A socket in a directory that others can enter may be somebody else's.
#[test]
fn shim_trusts_private_sockets_only() {
    use std::os::unix::fs::PermissionsExt;
    let x = Relay::new(fast());
    let c = TestClient::with(&x.shim, Setup::modern());
    let dir = x.path.parent().unwrap();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = c.call("noargs", json!({})).unwrap();
    assert!(r.is_error && r.text().contains("accessible by others"), "{}", r.text());
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(c.call("noargs", json!({})).unwrap().text(), "fine");
}
/// A client that keeps its connection but does not read for long is cut off; nobody else notices.
#[test]
fn client_that_does_not_read() {
    let (srv, _) = server(Config { write_timeout: ms(300), ..fast() });
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let mut s = UnixStream::connect(u.path()).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    for i in 0..100 {
        s.write_all(format!("{}\n", call(i, "echo", json!({"text": "x".repeat(10_000)}))).as_bytes()).unwrap();
    }
    let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
    for _ in 0..20 {
        assert_eq!(c.call("edit", json!({"name": "other"})).unwrap().text(), "applied \"other\"");
    }
    assert_eq!(srv.clients().len(), 2);
    eventually("cut off", || srv.clients().len() == 1);
    assert!(s.read_to_end(&mut vec![]).is_ok_and(|n| n < 1_000_000), "the connection has ended, without everything");
    std::fs::remove_dir_all(u.path().parent().unwrap()).unwrap();
}
/// A job that was started through one shim is found through the next one.
#[test]
fn jobs_survive_the_shim() {
    let x = Relay::new(fast());
    let c = TestClient::with(&x.shim, Setup::modern());
    let v = c.call("render", json!({"ms": 400, "wait_ms": 10})).unwrap().structured.unwrap();
    let id = v["job_id"].as_str().unwrap().to_string();
    drop(c);
    let (shim2, _) = server(fast());
    Shim::new(&x.path).attach(&shim2).unwrap();
    let c = TestClient::with(&shim2, Setup::modern().tasks());
    let t = c.request("tasks/get", json!({"taskId": id})).unwrap();
    assert!(t["status"] == "working" || t["status"] == "completed", "{t}");
    assert_eq!(c.call("job_wait", json!({"job_id": id})).unwrap().structured.unwrap()["state"], "completed");
}
