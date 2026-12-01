//! Subscriptions, questions to the user, jobs and tasks: rows 53, 54 and 70 to 80 of mcp-spec.md 19.3.
mod common;
use common::*;
use pn_mcp::testing::Setup;
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufReader, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

const SUB: &str = "io.modelcontextprotocol/subscriptionId";

/// Opens an SSE stream with one POST or GET and passes on its messages.
struct Stream {
    s: TcpStream,
    r: BufReader<TcpStream>,
}
impl Stream {
    fn open(rig: &Rig, method: &str, m: &Value, extra: &[(&str, &str)]) -> Stream {
        let link = rig.link.as_ref().unwrap();
        let mut h = link.headers(m);
        h.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let body = if m.is_null() { String::new() } else { m.to_string() };
        let mut s = TcpStream::connect(link.addr).unwrap();
        s.write_all(&link.raw(method, &h, body.as_bytes())).unwrap();
        s.set_read_timeout(Some(LONG)).unwrap();
        Stream { r: BufReader::new(s.try_clone().unwrap()), s }
    }
    fn line(&mut self) -> String {
        use std::io::BufRead;
        let mut l = String::new();
        self.r.read_line(&mut l).expect("stream");
        assert!(!l.is_empty(), "stream ended");
        l.trim_end().to_string()
    }
    fn next(&mut self) -> Value {
        loop {
            if let Some(d) = self.line().strip_prefix("data: ") {
                return serde_json::from_str(d).unwrap();
            }
        }
    }
    /// No event arrives for a while; only framing is left over.
    fn quiet(&mut self, t: Duration) {
        use std::io::BufRead;
        self.s.set_read_timeout(Some(t)).unwrap();
        let mut l = String::new();
        while self.r.read_line(&mut l).is_ok() {
            assert!(!l.is_empty() && !l.contains("data: "), "unexpected event {l}");
            l.clear();
        }
        self.s.set_read_timeout(Some(LONG)).unwrap();
    }
}
/// A subscription on either kind of transport.
enum Listen {
    Line,
    Http(Stream),
}
impl Listen {
    fn open(rig: &mut Rig, id: &Value, filter: Value) -> Listen {
        let m = modern(id.clone(), "subscriptions/listen", json!({"notifications": filter}));
        if rig.kind == Kind::Http {
            return Listen::Http(Stream::open(rig, "POST", &m, &[]));
        }
        rig.send(&m);
        Listen::Line
    }
    fn next(&mut self, rig: &mut Rig) -> Value {
        match self {
            Listen::Line => rig.next(),
            Listen::Http(s) => s.next(),
        }
    }
    fn quiet(&mut self, rig: &mut Rig) {
        std::thread::sleep(ms(80));
        match self {
            Listen::Line => rig.silent(),
            Listen::Http(s) => s.quiet(ms(60)),
        }
    }
}

#[test]
fn t70_72_listen() {
    for k in ALL {
        for id in [json!("listen:0"), json!(7)] {
            let mut r = Rig::new(k);
            let reg = r.srv.registry().clone();
            let filter = json!({"toolsListChanged": true, "promptsListChanged": false, "resourceSubscriptions": ["pounce://sequence/seq_1", "file:///etc/passwd"], "future": true});
            let mut l = Listen::open(&mut r, &id, filter);
            let a = l.next(&mut r);
            assert_eq!(a["method"], "notifications/subscriptions/acknowledged");
            assert_eq!(
                a["params"],
                json!({"_meta": {SUB: id}, "notifications": {"toolsListChanged": true, "resourceSubscriptions": ["pounce://sequence/seq_1"]}})
            );
            assert_eq!(r.srv.watched_resources().into_iter().collect::<Vec<_>>(), ["pounce://sequence/seq_1"]);
            reg.announce(Change::Prompts);
            reg.announce(Change::Resources);
            reg.resource_updated("pounce://sequence/seq_2");
            l.quiet(&mut r);
            reg.remove_tool("echo");
            let n = l.next(&mut r);
            assert_eq!((&n["method"], &n["params"]), (&json!("notifications/tools/list_changed"), &json!({"_meta": {SUB: id}})));
            reg.resource_updated("pounce://sequence/seq_1");
            let n = l.next(&mut r);
            assert_eq!(
                (&n["method"], &n["params"]["uri"], &n["params"]["_meta"][SUB]),
                (&json!("notifications/resources/updated"), &json!("pounce://sequence/seq_1"), &id)
            );
            // A burst is coalesced: at once, and once more at the end of the interval.
            std::thread::sleep(ms(60));
            for _ in 0..100 {
                reg.announce(Change::Tools);
            }
            for _ in 0..2 {
                assert_eq!(l.next(&mut r)["method"], "notifications/tools/list_changed");
            }
            l.quiet(&mut r);
        }
        // Two subscriptions, one is cancelled.
        let mut r = Rig::new(k);
        let reg = r.srv.registry().clone();
        let mut a = Listen::open(&mut r, &json!("a"), json!({"toolsListChanged": true}));
        a.next(&mut r);
        let mut b = Listen::open(&mut r, &json!("b"), json!({"toolsListChanged": true, "resourcesListChanged": true}));
        b.next(&mut r);
        match a {
            Listen::Line => r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": "a"}})),
            Listen::Http(s) => drop(s),
        }
        std::thread::sleep(ms(200));
        reg.announce(Change::Tools);
        assert_eq!(b.next(&mut r)["params"]["_meta"][SUB], "b");
        reg.resources_changed();
        assert_eq!(b.next(&mut r)["method"], "notifications/resources/list_changed");
        b.quiet(&mut r);
        for p in [
            json!({}),
            json!({"notifications": []}),
            json!({"notifications": {"toolsListChanged": 1}}),
            json!({"notifications": {"resourceSubscriptions": "x"}}),
            json!({"notifications": {"resourceSubscriptions": [1]}}),
        ] {
            r.rpc(&modern(1, "subscriptions/listen", p)).error(-32602, Some(json!(1)), 200);
        }
        r.rpc(&modern(1, "subscriptions/listen", json!({"notifications": {"taskIds": ["job_x"]}}))).error(-32021, Some(json!(1)), 400);
        if k != Kind::Http {
            for i in 0..15 {
                r.send(&modern(100 + i, "subscriptions/listen", json!({"notifications": {}})));
                assert_eq!(r.next()["method"], "notifications/subscriptions/acknowledged");
            }
            let e = r.rpc(&modern(200, "subscriptions/listen", json!({"notifications": {}})));
            assert_eq!(e.body.unwrap()["error"], json!({"code": -32603, "message": "Subscription limit reached"}));
        }
    }
    // Over HTTP a subscription needs an event stream.
    let r = Rig::new(Kind::Http);
    let m = modern(1, "subscriptions/listen", json!({"notifications": {}}));
    assert_eq!(r.http_post(m.to_string().as_bytes(), &[("Accept", "application/json")]).status, 400);
}
#[test]
fn t66_subscriptions_end_gracefully() {
    for k in LINES {
        let mut r = Rig::new(k);
        r.send(&modern("listen:0", "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}})));
        r.next();
        r.close_input();
        let c = r.next();
        assert_eq!((&c["method"], &c["params"]["requestId"]), (&json!("notifications/cancelled"), &json!("listen:0")));
        let e = r.next();
        assert_eq!(
            (&e["id"], &e["result"]["resultType"], &e["result"]["_meta"][SUB]),
            (&json!("listen:0"), &json!("complete"), &json!("listen:0"))
        );
        assert!(r.recv(SEC).is_none());
    }
    let mut r = Rig::new(Kind::Http);
    let m = modern(5, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}}));
    let mut s = Stream::open(&r, "POST", &m, &[]);
    assert_eq!(s.next()["method"], "notifications/subscriptions/acknowledged");
    let h = std::thread::spawn(move || {
        let e = s.next();
        assert_eq!((&e["id"], &e["result"]["_meta"][SUB]), (&json!(5), &json!(5)));
    });
    r.http.as_mut().unwrap().stop();
    h.join().unwrap();
}
#[test]
fn t73_legacy_subscriptions() {
    for k in ALL {
        let mut r = Rig::legacy(k, "2025-11-25");
        let reg = r.srv.registry().clone();
        let uri = "pounce://sequence/seq_1";
        let mut l = if k == Kind::Http { Listen::Http(Stream::open(&r, "GET", &Value::Null, &[])) } else { Listen::Line };
        std::thread::sleep(ms(50));
        assert_eq!(r.rpc(&legacy(1, "resources/subscribe", json!({"uri": uri}))).result(), &json!({}));
        reg.resource_updated(uri);
        reg.resource_updated("pounce://sequence/seq_2");
        assert_eq!(l.next(&mut r), json!({"jsonrpc": "2.0", "method": "notifications/resources/updated", "params": {"uri": uri}}));
        assert_eq!(r.rpc(&legacy(2, "resources/unsubscribe", json!({"uri": uri}))).result(), &json!({}));
        std::thread::sleep(ms(60));
        reg.resource_updated(uri);
        l.quiet(&mut r);
        reg.announce(Change::Tools);
        assert_eq!(l.next(&mut r), json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
        r.rpc(&legacy(3, "resources/subscribe", json!({"uri": "nope://x"}))).error(-32002, Some(json!(3)), 200);
        r.rpc(&legacy(3, "resources/subscribe", json!({}))).error(-32602, Some(json!(3)), 200);
    }
    // Nothing before `initialized`.
    let mut r = Rig::new(Kind::Pipe);
    r.rpc(&init(0, "2025-11-25"));
    r.srv.registry().announce(Change::Tools);
    std::thread::sleep(ms(60));
    r.silent();
}
#[test]
fn t74_75_resources() {
    for k in ALL {
        let mut m = Rig::new(k);
        let mut l = Rig::legacy(k, "2025-11-25");
        for uri in [
            "pounce://sequence/nope",
            "file:///etc/passwd",
            "pounce://media/../..",
            "pounce://media/..",
            "pounce://media/%2e%2e",
            "pounce://sequence/seq_1/..%2f",
            "",
            "pounce://",
        ] {
            let x = m.rpc(&modern(23, "resources/read", json!({"uri": uri})));
            x.error(-32602, Some(json!(23)), 200);
            assert_eq!(x.body.unwrap()["error"]["data"], json!({"uri": uri}));
            l.rpc(&legacy(23, "resources/read", json!({"uri": uri}))).error(-32002, Some(json!(23)), 200);
        }
        let x = m.rpc(&modern(1, "resources/read", json!({"uri": "pounce://sequence/seq_1"})));
        assert_eq!(
            x.result()["contents"],
            json!([{"uri": "pounce://sequence/seq_1", "mimeType": "application/json", "text": "{\"id\":\"seq_1\"}"}])
        );
        let x = m.rpc(&modern(1, "resources/list", json!({})));
        assert_eq!(
            x.result()["resources"][0],
            json!({"uri": "pounce://project", "name": "project", "title": "Project", "mimeType": "application/json"})
        );
        assert_eq!(x.result()["resources"][1]["uri"], "pounce://sequence/seq_1");
        let x = m.rpc(&modern(1, "resources/templates/list", json!({})));
        assert_eq!(x.result()["resourceTemplates"].as_array().unwrap().len(), 2);
        // Prompts and completion.
        m.rpc(&modern(1, "prompts/get", json!({"name": "nope"}))).error(-32602, Some(json!(1)), 200);
        m.rpc(&modern(1, "prompts/get", json!({"name": "rough_cut"}))).error(-32602, Some(json!(1)), 200);
        let x = m.rpc(&modern(1, "prompts/get", json!({"name": "rough_cut", "arguments": {"target_seconds": 90}})));
        assert_eq!(x.result()["messages"], json!([{"role": "user", "content": {"type": "text", "text": "Build 90 s"}}]));
        let c = |r: &mut Rig, p: Value| r.rpc(&modern(1, "completion/complete", p));
        let x = c(
            &mut m,
            json!({"ref": {"type": "ref/resource", "uri": "pounce://sequence/{sequence_id}"}, "argument": {"name": "sequence_id", "value": "seq_"}}),
        );
        let v = &x.result()["completion"];
        assert!(v["values"].as_array().unwrap().len() == 100 && v["total"] == 199 && v["hasMore"] == true);
        let x = c(
            &mut m,
            json!({"ref": {"type": "ref/prompt", "name": "rough_cut"}, "argument": {"name": "target_seconds", "value": "9"}, "context": {"arguments": {}}}),
        );
        assert_eq!(x.result()["completion"], json!({"values": ["90"], "total": 1, "hasMore": false}));
        for p in [
            json!({"ref": {"type": "ref/prompt", "name": "nope"}, "argument": {"name": "a", "value": ""}}),
            json!({"ref": {"type": "ref/prompt", "name": "rough_cut"}, "argument": {"name": "nope", "value": ""}}),
            json!({"ref": {"type": "ref/resource", "uri": "nope://{x}"}, "argument": {"name": "x", "value": ""}}),
            json!({"ref": {"type": "ref/tool"}, "argument": {"name": "x", "value": ""}}),
            json!({"argument": {"name": "x"}}),
            json!({}),
        ] {
            c(&mut m, p).error(-32602, Some(json!(1)), 200);
        }
    }
}
#[test]
fn t76_77_modern_elicitation() {
    for k in ALL {
        let mut r = Rig::new(k);
        let ask = |args: Value, more: Value| {
            let mut m = call(1, "overwrite", args);
            m["params"]["_meta"] = meta_with(json!({"elicitation": {"form": {}, "url": {}}}));
            m["params"].as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            m
        };
        let first = r.rpc(&ask(json!({}), json!({})));
        let q = first.result().clone();
        assert_eq!(q["resultType"], "input_required");
        assert_eq!(q["inputRequests"]["confirm_overwrite"]["method"], "elicitation/create");
        let p = &q["inputRequests"]["confirm_overwrite"]["params"];
        assert!(
            p["mode"] == "form"
                && p["requestedSchema"]["properties"]["confirm"]["type"] == "boolean"
                && p["requestedSchema"].get("additionalProperties").is_none()
        );
        assert_eq!(r.probe.written.load(SeqCst), 0);
        let state = q["requestState"].as_str().unwrap().to_string();
        let yes = json!({"action": "accept", "content": {"confirm": true}});
        let retry =
            |r: &mut Rig, answers: Value, state: &str| r.rpc(&ask(json!({}), json!({"inputResponses": answers, "requestState": state})));
        for (answer, text) in [
            (json!({"action": "decline"}), "did not confirm"),
            (json!({"action": "cancel"}), "did not confirm"),
            (json!({"action": "accept", "content": {"confirm": false}}), "did not confirm"),
        ] {
            let x = retry(&mut r, json!({"confirm_overwrite": answer}), &state);
            assert!(x.result()["isError"] == true && x.result()["content"][0]["text"].as_str().unwrap().contains(text), "{}", x.result());
        }
        // Missing, unknown and malformed answers: asked again.
        for answers in [
            json!({}),
            json!({"other": yes}),
            json!({"confirm_overwrite": 5}),
            json!({"confirm_overwrite": {"action": "maybe"}}),
            json!({"confirm_overwrite": {"action": "accept", "content": {"confirm": "perhaps"}}}),
            json!({"confirm_overwrite": {"action": "accept"}}),
        ] {
            let x = retry(&mut r, answers.clone(), &state);
            assert!(
                x.result()["resultType"] == "input_required" && x.result()["inputRequests"]["confirm_overwrite"].is_object(),
                "{answers}"
            );
        }
        retry(&mut r, json!([]), &state).error(-32602, Some(json!(1)), 200);
        let mut tampered =
            vec![format!("{state}A"), state[..state.len() - 1].to_string(), "x".into(), String::new(), state.replacen('.', "..", 1)];
        let mut flipped = state.clone().into_bytes();
        flipped[10] = if flipped[10] == b'A' { b'B' } else { b'A' };
        tampered.push(String::from_utf8(flipped).unwrap());
        for s in tampered {
            let x = retry(&mut r, json!({"confirm_overwrite": yes}), &s);
            x.error(-32602, Some(json!(1)), 200);
            assert_eq!(x.body.unwrap()["error"]["message"], "requestState failed integrity verification");
        }
        r.rpc(&ask(json!({}), json!({"requestState": 5}))).error(-32602, Some(json!(1)), 200);
        // State of another tool or of other arguments.
        let mut other = call(1, "form", json!({}));
        other["params"]["_meta"] = meta_with(json!({"elicitation": {}}));
        let theirs = r.rpc(&other).result()["requestState"].as_str().unwrap().to_string();
        retry(&mut r, json!({"confirm_overwrite": yes}), &theirs).error(-32602, Some(json!(1)), 200);
        r.rpc(&ask(json!({"path": "b"}), json!({"inputResponses": {"confirm_overwrite": yes}, "requestState": state}))).error(
            -32602,
            Some(json!(1)),
            200,
        );
        assert_eq!(r.probe.written.load(SeqCst), 0);
        let x = retry(&mut r, json!({"confirm_overwrite": yes, "extra": {"action": "accept"}}), &state);
        assert_eq!(x.result()["content"][0]["text"], "replaced");
        assert_eq!(r.probe.written.load(SeqCst), 1);
        // Answers without the state of their question do not count.
        let x = r.rpc(&ask(json!({}), json!({"inputResponses": {"confirm_overwrite": yes}})));
        assert!(x.result()["resultType"] == "input_required" && r.probe.written.load(SeqCst) == 1);
        // Form answers are converted like arguments.
        other["params"]["requestState"] = json!(theirs);
        other["params"]["inputResponses"] = json!({"f": {"action": "accept", "content": {"name": "Ann", "count": "3"}}});
        assert_eq!(r.rpc(&other).result()["content"][0]["text"], "Accept(Object {\"name\": String(\"Ann\"), \"count\": Number(3)})");
        other["params"]["inputResponses"] = json!({"f": {"action": "accept", "content": {"name": "Ann", "count": 9}}});
        assert_eq!(r.rpc(&other).result()["resultType"], "input_required");
        // Without the capability: the fallback, and no question.
        for caps in [json!({}), json!({"elicitation": {"url": {}}}), json!({"elicitation": null})] {
            let mut m = call(1, "overwrite", json!({}));
            m["params"]["_meta"] = meta_with(caps);
            let x = r.rpc(&m);
            assert!(
                x.result()["isError"] == true
                    && x.result()["content"][0]["text"] == "cut_v3.mov already exists. Replace it? Pass overwrite: true to replace it."
            );
        }
        assert_eq!(r.rpc(&call(1, "overwrite", json!({"overwrite": true}))).result()["content"][0]["text"], "replaced");
    }
}
#[test]
fn t78_legacy_elicitation() {
    for k in LINES {
        for v in ["2025-11-25", "2025-06-18"] {
            let mut r = Rig::legacy_with(k, v, json!({"elicitation": {}}), Config { elicit_timeout: LONG * 6, ..fast() });
            let ask = |r: &mut Rig| {
                r.send(&legacy(1, "tools/call", json!({"name": "overwrite"})));
                let q = r.next();
                assert_eq!(q["method"], "elicitation/create");
                assert_eq!(q["params"].get("mode").is_some(), v == "2025-11-25");
                q["id"].clone()
            };
            let id = ask(&mut r);
            assert!(id.as_str().unwrap().starts_with("srv-"));
            // A ping is answered meanwhile, and other answers do not count.
            r.send(&legacy(2, "ping", Value::Null));
            assert_eq!(r.next()["id"], 2);
            r.send(&json!({"jsonrpc": "2.0", "id": "srv-999", "result": {"action": "accept"}}));
            r.send(&json!({"jsonrpc": "2.0", "id": id, "result": {"action": "accept", "content": {"confirm": true}}}));
            assert_eq!(r.next()["result"]["content"][0]["text"], "replaced");
            for answer in [
                json!({"error": {"code": -32601, "message": "Method not found"}}),
                json!({"result": {"action": "decline"}}),
                json!({"result": {"action": "cancel"}}),
            ] {
                let id = ask(&mut r);
                let mut m = json!({"jsonrpc": "2.0", "id": id});
                m.as_object_mut().unwrap().extend(answer.as_object().unwrap().clone());
                r.send(&m);
                let x = r.next();
                assert!(
                    x["result"]["isError"] == true && x["result"]["content"][0]["text"].as_str().unwrap().contains("did not confirm"),
                    "{x}"
                );
            }
            // Nobody answers.
            let mut impatient = Rig::legacy_with(k, v, json!({"elicitation": {}}), Config { elicit_timeout: ms(150), ..fast() });
            let (id, t) = (ask(&mut impatient), Instant::now());
            let c = impatient.next();
            assert_eq!((&c["method"], &c["params"]["requestId"]), (&json!("notifications/cancelled"), &id));
            assert!(
                impatient.next()["result"]["content"][0]["text"].as_str().unwrap().contains("did not confirm") && t.elapsed() >= ms(100)
            );
            // Other edits go on while the question is open.
            let id = ask(&mut r);
            r.send(&legacy(5, "tools/call", json!({"name": "edit", "arguments": {"name": "x"}})));
            assert_eq!(r.next()["id"], 5);
            r.send(&json!({"jsonrpc": "2.0", "id": id, "result": {"action": "accept", "content": {"confirm": true}}}));
            assert_eq!(r.next()["result"]["content"][0]["text"], "replaced");
            // The call is cancelled while the question is open, or just before it is asked.
            for i in 0..30 {
                r.send(&legacy(7, "tools/call", json!({"name": "overwrite"})));
                std::thread::sleep(Duration::from_micros(i * 10));
                r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 7}}));
            }
            // None of them is still waiting for an answer: that would take up all places.
            r.send(&legacy(8, "tools/call", json!({"name": "noargs"})));
            r.answer(8);
            while r.recv(ms(100)).is_some() {}
            ask(&mut r);
            r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}}));
            std::thread::sleep(ms(80));
            r.silent();
            assert_eq!(r.probe.written.load(SeqCst), 2);
        }
        // No capability, or a revision without elicitation: fallback at once.
        for (v, caps) in
            [("2025-11-25", json!({})), ("2025-03-26", json!({"elicitation": {}})), ("2025-11-25", json!({"elicitation": {"url": {}}}))]
        {
            let mut r = Rig::legacy_with(k, v, caps, fast());
            let x = r.rpc(&legacy(1, "tools/call", json!({"name": "overwrite"})));
            assert!(x.result()["content"][0]["text"].as_str().unwrap().contains("Pass overwrite: true"));
        }
    }
    // HTTP session: the question comes on the stream of the POST, the answer in another POST.
    let mut r = Rig::legacy_with(Kind::Http, "2025-11-25", json!({"elicitation": {}}), fast());
    let mut s = Stream::open(&r, "POST", &legacy(1, "tools/call", json!({"name": "overwrite"})), &[]);
    let q = s.next();
    assert_eq!(q["method"], "elicitation/create");
    assert_eq!(
        r.rpc(&json!({"jsonrpc": "2.0", "id": q["id"], "result": {"action": "accept", "content": {"confirm": true}}})).status,
        Some(202)
    );
    assert_eq!(s.next()["result"]["content"][0]["text"], "replaced");
    // Sessionless HTTP cannot ask.
    let (srv, _) = server(fast());
    let h = HttpServer::start(&srv, HttpConfig { token: None, sessions: false, ..HttpConfig::default() }).unwrap();
    let link = testing::HttpLink::new(h.addr(), None);
    let x = link.post(&legacy(1, "tools/call", json!({"name": "overwrite"}))).unwrap();
    assert!(x.messages[0]["result"]["content"][0]["text"].as_str().unwrap().contains("Pass overwrite: true"));
    let x = link.post(&init(0, "2025-11-25")).unwrap();
    assert!(
        x.header("mcp-session-id").is_none()
            && x.messages[0]["result"]["capabilities"]["tools"]["listChanged"] == false
            && x.messages[0]["result"]["capabilities"]["resources"]["subscribe"] == false
    );
}
#[test]
fn t79_80_jobs_and_tasks() {
    for k in ALL {
        let mut r = Rig::new(k);
        let tasks = || meta_with(json!({"extensions": {"io.modelcontextprotocol/tasks": {}}}));
        let with = |mut m: Value| {
            m["params"]["_meta"] = tasks();
            m
        };
        // Task.
        let x = r.rpc(&with(call(1, "render", json!({"ms": 100}))));
        let t = x.result().clone();
        assert!(t["resultType"] == "task" && t["status"] == "working" && t.get("content").is_none(), "{t}");
        assert!(t["ttlMs"] == 86_400_000 && t["pollIntervalMs"].is_u64() && t["createdAt"].as_str().unwrap().ends_with('Z'));
        let id = t["taskId"].as_str().unwrap().to_string();
        assert!(id.len() == 36 && id.starts_with("job_"));
        let get = |r: &mut Rig, id: &str| r.rpc(&with(modern(2, "tasks/get", json!({"taskId": id}))));
        let x = get(&mut r, &id);
        assert!(x.result()["resultType"] == "complete" && x.result()["taskId"] == id.as_str());
        eventually("task", || r.srv.jobs().get(&id).unwrap().state.done());
        let x = get(&mut r, &id);
        assert!(
            x.result()["status"] == "completed"
                && x.result()["result"]["content"][0]["text"] == "rendered"
                && x.result()["result"]["isError"] == false
        );
        // A failing tool is a completed task with an error result.
        let id2 = r.rpc(&with(call(1, "render", json!({"ms": 5, "fail": true})))).result()["taskId"].as_str().unwrap().to_string();
        eventually("task", || r.srv.jobs().get(&id2).unwrap().state.done());
        let x = get(&mut r, &id2);
        assert!(
            x.result()["status"] == "completed"
                && x.result()["result"]["isError"] == true
                && x.result()["result"]["content"][0]["text"] == "disk full"
        );
        // Cancelled.
        let id3 = r.rpc(&with(call(1, "render", json!({"ms": 60000})))).result()["taskId"].as_str().unwrap().to_string();
        let x = r.rpc(&with(modern(3, "tasks/cancel", json!({"taskId": id3}))));
        assert_eq!(x.result()["resultType"], "complete");
        eventually("cancel", || r.srv.jobs().get(&id3).unwrap().state.done());
        assert_eq!(get(&mut r, &id3).result()["status"], "cancelled");
        assert_eq!(r.rpc(&with(modern(3, "tasks/cancel", json!({"taskId": id3})))).result()["resultType"], "complete");
        assert_eq!(
            r.rpc(&with(modern(3, "tasks/update", json!({"taskId": id3, "inputResponses": {"x": {}}})))).result()["resultType"],
            "complete"
        );
        // Errors.
        for m in ["tasks/get", "tasks/cancel", "tasks/update"] {
            r.rpc(&with(modern(1, m, json!({"taskId": "job_x", "inputResponses": {}})))).error(-32602, Some(json!(1)), 200);
            r.rpc(&with(modern(1, m, json!({})))).error(-32602, Some(json!(1)), 200);
            let x = r.rpc(&modern(1, m, json!({"taskId": id, "inputResponses": {}})));
            x.error(-32021, Some(json!(1)), 400);
            assert_eq!(
                x.body.unwrap()["error"]["data"],
                json!({"requiredCapabilities": {"extensions": {"io.modelcontextprotocol/tasks": {}}}})
            );
        }
        // Without the extension: the result if it is there in time, else a handle.
        let x = r.rpc(&call(1, "render", json!({"ms": 20})));
        assert!(
            x.result()["resultType"] == "complete"
                && x.result()["content"][0]["text"] == "rendered"
                && x.result()["content"][1]["type"] == "resource_link"
        );
        let x = r.rpc(&call(1, "render", json!({"ms": 5, "fail": true})));
        assert!(x.result()["isError"] == true && x.result()["content"][0]["text"] == "disk full");
        let x = r.rpc(&call(1, "render", json!({"ms": 200, "wait_ms": 10})));
        let text = x.result()["content"][0]["text"].as_str().unwrap().to_string();
        assert!(x.result()["isError"] == false && text.contains("Call job_wait with job_id job_"), "{text}");
        let v = &x.result()["structuredContent"];
        assert!(v["state"] == "running" && v["progress"].is_number() && v["summary"].as_str().unwrap().contains("is still running"), "{v}");
        let id4 = v["job_id"].as_str().unwrap().to_string();
        let x = r.rpc(&call(1, "job_wait", json!({"job_id": id4, "wait_ms": 10})));
        assert!(
            x.result()["structuredContent"]["state"] == "running"
                && x.result()["structuredContent"]["next"].as_str().unwrap().contains("job_wait")
        );
        let t = Instant::now();
        let x = r.rpc(&call(1, "job_status", json!({"job_id": id4})));
        assert!(
            x.result()["structuredContent"]["state"] == "completed"
                && x.result()["structuredContent"]["result"] == "rendered"
                && x.result()["content"][0]["type"] == "resource_link"
        );
        assert!(t.elapsed() < Duration::from_secs(5), "answers when the job ends");
        let x = r.rpc(&call(1, "job_wait", json!({"job_id": id2})));
        assert!(
            x.result()["isError"] == false
                && x.result()["structuredContent"]["state"] == "failed"
                && x.result()["structuredContent"]["message"] == "disk full"
        );
        let x = r.rpc(&call(1, "job_wait", json!({"job_id": "job_x"})));
        assert!(x.result()["isError"] == true && x.result()["content"][0]["text"].as_str().unwrap().contains("List the jobs"));
        let id5 = r.srv.jobs().start("export", "Started in the app", |j| {
            while !j.is_cancelled() {
                std::thread::sleep(ms(2));
            }
            j.check()?;
            Ok("".into())
        });
        // a job is queued until its thread has begun, which takes a while on a loaded machine
        let want = format!("2 of 7 jobs, newest first:\n{id5} running Started in the app: 0% done");
        let since = std::time::Instant::now();
        loop {
            let x = r.rpc(&call(1, "job_list", json!({"limit": 2})));
            let text = x.result()["content"][0]["text"].as_str().unwrap().to_string();
            if text.starts_with(&want) {
                break;
            }
            assert!(text.contains(&format!("{id5} queued")) && since.elapsed().as_secs() < 20, "{text}");
            std::thread::sleep(ms(5));
        }
        let x = r.rpc(&call(1, "job_cancel", json!({"job_id": id5})));
        assert_eq!(x.result()["structuredContent"]["state"], "cancelled");
        // The legacy era has no tasks, whatever the request says.
        let mut l = Rig::legacy(k, "2025-11-25");
        let x = l.rpc(&legacy(1, "tools/call", json!({"name": "render", "arguments": {"ms": 5}, "task": {"ttl": 60000}})));
        assert_eq!(x.result()["content"][0]["text"], "rendered");
        for m in ["tasks/get", "tasks/result", "tasks/list", "tasks/cancel"] {
            l.rpc(&legacy(1, m, json!({"taskId": "x"}))).error(-32601, Some(json!(1)), 200);
        }
    }
}
/// A tool may start a job without declaring it, and a server may describe its own way to wait.
#[test]
fn undeclared_jobs() {
    let (srv, _) = server(Config { job_hint: Some("Call job with op=wait and job={id}".into()), ..fast() });
    let quick = |c: &CallCtx, _| c.job("Quick", |_| Ok("done".into()));
    srv.registry().tool(Tool::new("quick", "x").handler(quick)).tool(Tool::new("slow", "x").long_running().handler(|c, _| {
        c.job("Slow", |j| {
            while !j.is_cancelled() {
                std::thread::sleep(ms(2));
            }
            j.check().map(|_| "".into())
        })
    }));
    let c = TestClient::new(&srv);
    assert_eq!(c.call("quick", json!({})).unwrap().text(), "done");
    let t = c.call("slow", json!({"wait_ms": 0})).unwrap().text();
    let id = srv.jobs().list()[0].id.clone();
    assert!(t.contains(&format!("Call job with op=wait and job={id} to wait for the result.")), "{t}");
    srv.jobs().cancel(&id);
}
/// A job goes on when its connection is gone once the answer of its call has named it, and another connection finds it. A call that ends before
/// that, cancelled or with its connection, takes its job with it: nobody would know of it.
#[test]
fn jobs_survive_the_connection() {
    let (srv, _) = server(fast());
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
    let v = c.call("render", json!({"ms": 300, "wait_ms": 0})).unwrap().structured.unwrap();
    let id = v["job_id"].as_str().unwrap().to_string();
    drop(c);
    let c = TestClient::unix(u.path(), Setup::legacy()).unwrap();
    let x = c.call("job_wait", json!({"job_id": id})).unwrap();
    assert_eq!(x.structured.unwrap()["state"], "completed");
    // its request is cancelled, or the client is gone, before the answer
    for gone in [false, true] {
        let known = srv.jobs().list().len();
        let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
        let p = c.call_start("render", json!({"ms": 3000}));
        eventually("started", || srv.jobs().list().len() > known);
        let id = srv.jobs().list()[0].id.clone();
        if gone { drop((c, p)) } else { c.cancel(&p.id) }
        eventually("ended", || srv.jobs().get(&id).unwrap().state.done());
        let i = srv.jobs().get(&id).unwrap();
        assert!(i.state.as_str() == "cancelled" && i.message == "Cancelled by request; nothing was changed" && i.progress < 0.9, "{i:?}");
    }
    let _ = std::fs::remove_dir_all(u.path().parent().unwrap());
}
/// A client that has sent its last request is still answered; for one that is gone nothing is finished, not even what would take a moment.
#[test]
fn nothing_is_finished_for_a_client_that_is_gone() {
    use std::io::{BufRead, BufReader, Write};
    let (srv, probe) = server(fast());
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let call = |name: &str| {
        let mut c = std::os::unix::net::UnixStream::connect(u.path()).unwrap();
        let mut r = BufReader::new(c.try_clone().unwrap()).lines();
        writeln!(c, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}})).unwrap();
        r.next().unwrap().unwrap();
        writeln!(c, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "edit", "arguments": {"name": name, "ms": 60}}})).unwrap();
        std::thread::sleep(ms(15));
        (c, r)
    };
    let (c, mut r) = call("answered");
    c.shutdown(std::net::Shutdown::Write).unwrap();
    assert!(r.any(|l| l.unwrap().contains("applied")) && probe.applied() == ["answered"]);
    drop(call("gone"));
    std::thread::sleep(ms(200));
    assert_eq!(probe.applied(), ["answered"]);
    let _ = std::fs::remove_dir_all(u.path().parent().unwrap());
}
#[test]
fn t53_54_http_hang_up() {
    let r = Rig::new(Kind::Http);
    let p = Stream::open(&r, "POST", &call(1, "sleep", json!({"ms": 3000})), &[]);
    eventually("started", || r.probe.started.load(SeqCst) == 1);
    let t = Instant::now();
    drop(p);
    eventually("stopped", || r.probe.stopped.load(SeqCst) == 1);
    assert!(t.elapsed() < ms(500), "{:?}", t.elapsed());
    // While a stream is open, too.
    let mut m = call(1, "progress", json!({"steps": 1000, "ms": 5}));
    m["params"]["_meta"]["progressToken"] = json!(1);
    let mut s = Stream::open(&r, "POST", &m, &[]);
    s.next();
    drop(s);
    // Legacy: goes on, with and without session.
    let l = Rig::legacy(Kind::Http, "2025-11-25");
    let p = Stream::open(&l, "POST", &legacy(1, "tools/call", json!({"name": "edit", "arguments": {"name": "kept", "ms": 150}})), &[]);
    std::thread::sleep(ms(50));
    drop(p);
    eventually("applied", || l.probe.applied() == ["kept"]);
    let (srv, probe) = server(fast());
    let h = HttpServer::start(&srv, HttpConfig { token: None, sessions: false, ..HttpConfig::default() }).unwrap();
    let link = testing::HttpLink::new(h.addr(), None);
    let m = legacy(1, "tools/call", json!({"name": "edit", "arguments": {"name": "kept", "ms": 150}}));
    let mut s = TcpStream::connect(h.addr()).unwrap();
    s.write_all(&link.raw("POST", &link.headers(&m), m.to_string().as_bytes())).unwrap();
    std::thread::sleep(ms(50));
    drop(s);
    eventually("applied", || probe.applied() == ["kept"]);
}
/// The test client: both eras over every transport.
#[test]
fn test_client() {
    let (srv, probe) = server(fast());
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let h = HttpServer::start(&srv, HttpConfig::default()).unwrap();
    for rev in [Rev::V2026_07_28, Rev::V2025_11_25, Rev::V2025_06_18, Rev::V2025_03_26, Rev::V2024_11_05] {
        let setup = || Setup::new(rev).forms().name("claude-code");
        for c in [
            TestClient::with(&srv, setup()),
            TestClient::unix(u.path(), setup()).unwrap(),
            TestClient::http(h.addr(), h.token(), setup()).unwrap(),
        ] {
            assert!(c.request("tools/list", Value::Null).unwrap()["tools"].as_array().unwrap().len() > 10);
            assert_eq!(c.call("echo", json!({"text": "hi"})).unwrap().text(), "hi");
            assert_eq!(c.call("nope", json!({})).unwrap_err().code, -32602);
            assert!(c.call("fail", json!({})).unwrap().is_error);
            let n = Arc::new(AtomicUsize::new(0));
            let n2 = n.clone();
            c.on_ask(move |m, p| {
                assert!(m == "elicitation/create" && p["message"].as_str().unwrap().contains("exists"));
                n2.fetch_add(1, SeqCst);
                Ok(json!({"action": "accept", "content": {"confirm": true}}))
            });
            let before = probe.written.load(SeqCst);
            let x = c.call("overwrite", json!({})).unwrap();
            let can = rev >= Rev::V2025_06_18;
            assert_eq!(
                (x.is_error, n.load(SeqCst), probe.written.load(SeqCst) - before),
                (!can, can as usize, can as usize),
                "{rev:?} {x:?}"
            );
            let p = c.start("tools/call", json!({"name": "progress", "arguments": {}, "_meta": {"progressToken": "t"}}));
            assert!(p.wait(LONG).unwrap().unwrap()["isError"] == false);
            assert_eq!(c.notification("notifications/progress", SEC).unwrap()["params"]["progressToken"], "t");
        }
    }
    let _ = std::fs::remove_dir_all(u.path().parent().unwrap());
}
