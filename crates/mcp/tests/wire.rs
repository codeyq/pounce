//! Wire tests of  19.3; the numbers are the rows of that table.
mod common;
use common::*;
use pn_mcp::*;
use serde_json::{Value, json};
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;

const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Complete sessions of both eras, byte for byte (5.1).
#[test]
fn golden_transcripts() {
    let reg = Registry::new();
    reg.tool(
        Tool::new("clip_trim", "Trim a clip.")
            .title("Trim clip")
            .input(s::obj().prop("clip", s::id("Clip id like c12")).req(&["clip"]))
            .handler(|_, a| Ok(json!({"clip": a["clip"]}))),
    );
    let mut info = ServerInfo::new("pounce", "0.1.0");
    (info.title, info.instructions) = ("Pounce".into(), "Start with project_get.".into());
    let srv = Server::new(info, &reg, Config::default());
    let run = |input: &str| {
        let ((r1, mut w1), (mut r2, w2)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
        let srv = srv.clone();
        let t = std::thread::spawn(move || serve_stream(&srv, r1, w2));
        std::io::Write::write_all(&mut w1, input.as_bytes()).unwrap();
        drop(w1);
        t.join().unwrap();
        let mut out = String::new();
        std::io::Read::read_to_string(&mut r2, &mut out).unwrap();
        out
    };
    const META: &str =
        r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;
    const SERVER: &str = r#""_meta":{"io.modelcontextprotocol/serverInfo":{"name":"pounce","version":"0.1.0"}}"#;
    const TOOL: &str = concat!(
        r#"{"name":"clip_trim","title":"Trim clip","description":"Trim a clip.","inputSchema":{"type":"object","properties":{"clip":{"type":"string","description":"Clip id like c12","minLength":1,"maxLength":128}},"#,
        r#""required":["clip"],"additionalProperties":false},"annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false}}"#
    );
    const CAPS: &str = r#""capabilities":{"tools":{"listChanged":true},"resources":{"subscribe":true,"listChanged":true},"prompts":{"listChanged":true},"completions":{}"#;
    let modern = [
        format!(r#"{{"jsonrpc":"2.0","id":"server-discover-probe-1","method":"server/discover","params":{{{META}}}}}"#),
        format!(
            r#"{{"jsonrpc":"2.0","id":"listen:0","method":"subscriptions/listen","params":{{{META},"notifications":{{"toolsListChanged":true}}}}}}"#
        ),
        format!(r#"{{"method":"tools/list","jsonrpc":"2.0","id":1,"params":{{{META}}}}}"#),
        format!(r#"{{"method":"tools/call","jsonrpc":"2.0","id":2,"params":{{"name":"clip_trim","arguments":{{"clip":"c1"}},{META}}}}}"#),
    ];
    let expected = [
        format!(
            r#"{{"jsonrpc":"2.0","id":"server-discover-probe-1","result":{{"resultType":"complete","supportedVersions":["2026-07-28"],{CAPS},"extensions":{{"io.modelcontextprotocol/tasks":{{}}}}}},"instructions":"Start with project_get.","ttlMs":300000,"cacheScope":"public","_meta":{{"io.modelcontextprotocol/serverInfo":{{"name":"pounce","version":"0.1.0","title":"Pounce"}}}}}}}}"#
        ),
        r#"{"jsonrpc":"2.0","method":"notifications/subscriptions/acknowledged","params":{"_meta":{"io.modelcontextprotocol/subscriptionId":"listen:0"},"notifications":{"toolsListChanged":true}}}"#.into(),
        format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"resultType":"complete","tools":[{TOOL}],"ttlMs":300000,"cacheScope":"public",{SERVER}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":2,"result":{{"resultType":"complete","content":[{{"type":"text","text":"{{\"clip\":\"c1\"}}"}}],"structuredContent":{{"clip":"c1"}},"isError":false,{SERVER}}}}}"#),
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"listen:0","reason":"connection closed"}}"#.into(),
        r#"{"jsonrpc":"2.0","id":"listen:0","result":{"resultType":"complete","_meta":{"io.modelcontextprotocol/subscriptionId":"listen:0","io.modelcontextprotocol/serverInfo":{"name":"pounce","version":"0.1.0"}}}}"#.into(),
    ];
    assert_eq!(run(&(modern.join("\n") + "\n")).lines().collect::<Vec<_>>(), expected);
    let legacy = [
        r#"{"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"c","version":"1"}},"jsonrpc":"2.0","id":0}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"method":"tools/list","jsonrpc":"2.0","id":1}"#,
        r#"{"method":"tools/call","jsonrpc":"2.0","id":2,"params":{"name":"clip_trim","arguments":{}}}"#,
    ];
    let expected = [
        format!(r#"{{"jsonrpc":"2.0","id":0,"result":{{"protocolVersion":"2025-11-25",{CAPS}}},"serverInfo":{{"name":"pounce","version":"0.1.0","title":"Pounce"}},"instructions":"Start with project_get."}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"tools":[{TOOL}]}}}}"#),
        r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"Invalid arguments for clip_trim:\n- clip: missing, required string from 1 to 128 characters: Clip id like c12\nFix this and call clip_trim again."}],"isError":true}}"#.into(),
    ];
    assert_eq!(run(&(legacy.join("\n") + "\n")).lines().collect::<Vec<_>>(), expected);
}
#[test]
fn t01_02_unknown_method() {
    for k in ALL {
        Rig::new(k).rpc(&modern(1, "nope", json!({}))).error(-32601, Some(json!(1)), 404);
        Rig::legacy(k, "2025-11-25").rpc(&legacy(1, "nope", json!({}))).error(-32601, Some(json!(1)), 200);
    }
}
#[test]
fn t03_06_malformed() {
    for k in ALL {
        let mut r = Rig::legacy(k, "2025-11-25");
        r.rpc_bytes(br#"{"jsonrpc":"2.0","id":1,"method":"#).error(-32700, None, 400);
        r.rpc_bytes(br#"{"id":1,"method":"ping"}"#).error(-32600, Some(json!(1)), 400);
        r.rpc_bytes(br#"{"jsonrpc":"1.0","id":2,"method":"ping"}"#).error(-32600, Some(json!(2)), 400);
        for b in [r#""str""#, "42", "null", "true"] {
            r.rpc_bytes(b.as_bytes()).error(-32600, None, 400);
        }
        r.rpc_bytes(br#"{"jsonrpc":"2.0","id":3,"method":5}"#).error(-32600, Some(json!(3)), 400);
        r.rpc_bytes(br#"{"jsonrpc":"2.0","id":4}"#).error(-32600, None, 400);
    }
    for k in LINES {
        let mut r = Rig::new(k);
        r.send_bytes(b"garbage\n");
        assert_eq!(r.next()["error"]["code"], -32700);
        assert!(r.rpc(&modern(1, "tools/list", json!({}))).result()["tools"].is_array());
    }
}
#[test]
fn t07_10_batches() {
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let note = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 99}});
    for k in ALL {
        for mut r in [Rig::new(k), Rig::legacy(k, "2025-11-25")] {
            r.rpc_bytes(b"[]").error(-32600, None, 400);
            r.rpc(&json!([ping])).error(-32600, None, 400);
            r.rpc(&json!([modern(1, "tools/list", json!({}))])).error(-32600, None, 400);
        }
        let mut r = Rig::legacy(k, "2025-03-26");
        let b = r.rpc(&json!([ping, note, list, {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "sleep", "arguments": {"ms": 20}}}, 7])).body.unwrap();
        let mut ids: Vec<_> = b.as_array().unwrap().iter().map(|m| m.get("id").cloned()).collect();
        ids.sort_by_key(|i| i.as_ref().and_then(Value::as_i64));
        assert_eq!(ids, [None, Some(json!(1)), Some(json!(2)), Some(json!(3))], "{b}");
        r.rpc_bytes(b"[]").error(-32600, None, 400);
        r.rpc(&json!([init(5, "2025-03-26")])).error(-32600, None, 400);
        r.rpc(&json!([ping, modern(6, "subscriptions/listen", json!({"notifications": {}}))])).error(-32600, None, 400);
        if k == Kind::Http {
            assert_eq!(r.rpc(&json!([note, note])).status, Some(202));
        } else {
            r.send(&json!([note, note]));
            r.silent();
        }
    }
}
/// A batch whose slow member is cancelled is answered with the rest.
#[test]
fn t08_batch_with_cancellation() {
    let mut r = Rig::legacy(Kind::Pipe, "2025-03-26");
    let slow = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "sleep", "arguments": {"ms": 5000}}});
    r.send(&json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}, slow]));
    eventually("started", || r.probe.started.load(SeqCst) == 1);
    r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}));
    assert_eq!(r.next(), json!([{"jsonrpc": "2.0", "id": 1, "result": {}}]));
    r.send(&json!([slow]));
    eventually("started", || r.probe.started.load(SeqCst) == 2);
    r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 3}}));
    r.silent();
}
#[test]
fn t11_12_ids() {
    for k in ALL {
        let mut r = Rig::new(k);
        for id in [r#""abc""#, "0", "-5", "9007199254740993", r#""""#, "18446744073709551615"] {
            let m = modern(0, "tools/list", json!({})).to_string().replace("\"id\":0", &format!("\"id\":{id}"));
            let b = r.rpc_bytes(m.as_bytes()).body.unwrap();
            assert_eq!(b["id"].to_string(), id);
            assert!(b["result"]["tools"].is_array());
        }
        for id in ["null", "1.5", "true", "{}", "[]"] {
            let m = modern(0, "tools/list", json!({})).to_string().replace("\"id\":0", &format!("\"id\":{id}"));
            r.rpc_bytes(m.as_bytes()).error(-32600, None, 400);
        }
    }
}
#[test]
fn t13_duplicate_id() {
    for k in LINES {
        let mut r = Rig::new(k);
        r.send(&call(1, "sleep", json!({"ms": 100})));
        r.send(&call(1, "noargs", json!({})));
        assert_eq!(r.next()["error"]["code"], -32600);
        assert_eq!(r.next()["result"]["content"][0]["text"], "slept");
        // The id is free again.
        assert_eq!(r.rpc(&call(1, "noargs", json!({}))).result()["content"][0]["text"], "fine");
        r.send(&modern("l", "subscriptions/listen", json!({"notifications": {}})));
        assert_eq!(r.next()["method"], "notifications/subscriptions/acknowledged");
        assert_eq!(r.rpc(&modern("l", "tools/list", json!({}))).code(), -32600);
    }
}
#[test]
fn t14_16_params_and_notifications() {
    for k in ALL {
        let mut r = Rig::legacy(k, "2025-11-25");
        assert!(r.rpc(&json!({"method": "tools/list", "jsonrpc": "2.0", "id": 1})).result()["tools"].is_array());
        for p in [json!([]), json!("x"), json!(1)] {
            r.rpc(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": p})).error(-32602, Some(json!(1)), 200);
        }
        for n in [
            json!({"jsonrpc": "2.0", "method": "notifications/nope"}),
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": [1]}),
            json!({"jsonrpc": "2.0", "method": "tools/list"}),
        ] {
            let x = r.rpc(&n);
            assert!(x.body.is_none() && x.status.is_none_or(|s| s == 202), "{n}");
        }
    }
    // A modern request with malformed params is a 400.
    let r = Rig::new(Kind::Http).http_post(
        br#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":[]}"#,
        &[("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", "tools/list")],
    );
    assert_eq!((r.status, &r.messages[0]["error"]["code"]), (400, &json!(-32602)));
}
#[test]
fn t17_19_before_initialize() {
    for k in LINES {
        let mut r = Rig::new(k);
        let x = r.rpc(&legacy(1, "tools/list", json!({})));
        x.error(-32600, Some(json!(1)), 400);
        assert_eq!(x.body.unwrap()["error"]["message"], "Server not initialized");
        assert_eq!(r.rpc(&legacy(2, "ping", Value::Null)).result(), &json!({}));
        r.rpc(&init(3, "2025-11-25"));
        assert!(r.rpc(&legacy(4, "tools/list", json!({}))).result()["tools"].is_array());
    }
}
#[test]
fn t20_24_initialize() {
    for k in ALL {
        for v in LEGACY {
            let mut r = Rig::new(k);
            let x = r.rpc(&init(0, v));
            assert_eq!(x.result()["protocolVersion"], v);
            assert_eq!(x.result()["capabilities"].get("completions").is_some(), v != "2024-11-05");
            assert_eq!(x.result()["instructions"], "Test server.");
            assert!(x.result().get("resultType").is_none());
        }
        for v in ["2026-07-28", "2099-01-01", ""] {
            assert_eq!(Rig::new(k).rpc(&init(0, v)).result()["protocolVersion"], "2025-11-25");
        }
        Rig::new(k).rpc(&legacy(0, "initialize", json!({"capabilities": {}}))).error(-32602, Some(json!(0)), 200);
        Rig::new(k).rpc(&legacy(0, "initialize", json!({"protocolVersion": 5}))).error(-32602, Some(json!(0)), 200);
        let mut i = init(0, "2025-11-25");
        i["params"]["capabilities"] =
            json!({"zzz": {"a": 1}, "extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html;profile=mcp-app"]}}});
        assert!(Rig::new(k).rpc(&i).result()["serverInfo"]["name"] == "test");
        let mut i = init(1, "2026-07-28");
        i["params"]["_meta"] = meta();
        Rig::new(k).rpc(&i).error(-32601, Some(json!(1)), 404);
        // A second initialize starts over.
        let mut r = Rig::legacy(k, "2025-11-25");
        assert_eq!(r.rpc(&init(9, "2024-11-05")).result()["protocolVersion"], "2024-11-05");
    }
}
#[test]
fn t25_31_modern() {
    for k in ALL {
        let mut r = Rig::new(k);
        let d = r.rpc(&modern("server-discover-probe-1", "server/discover", json!({})));
        let d = d.result();
        assert_eq!(d["supportedVersions"], json!(["2026-07-28"]));
        assert!(d["resultType"] == "complete" && d["ttlMs"].is_u64() && d["cacheScope"] == "public");
        assert_eq!(d["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "test");
        assert_eq!(d["capabilities"]["extensions"], json!({"io.modelcontextprotocol/tasks": {}}));
        assert!(d["capabilities"].get("logging").is_none());
        for m in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover"}),
        ] {
            r.rpc(&m).error(-32602, Some(json!(1)), 400);
        }
        for (key, v) in [
            ("io.modelcontextprotocol/clientCapabilities", None),
            ("io.modelcontextprotocol/protocolVersion", None),
            ("io.modelcontextprotocol/protocolVersion", Some(json!(5))),
        ] {
            let mut m = modern(1, "tools/list", json!({}));
            match v {
                None => _ = m["params"]["_meta"].as_object_mut().unwrap().remove(key),
                Some(v) => m["params"]["_meta"][key] = v,
            }
            r.rpc(&m).error(-32602, Some(json!(1)), 400);
        }
        let mut m = modern(5, "tools/list", json!({}));
        for v in ["2027-03-30", "2025-11-25"] {
            m["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!(v);
            let x = r.rpc(&m);
            x.error(-32022, Some(json!(5)), 400);
            assert_eq!(x.body.unwrap()["error"]["data"], json!({"supported": ["2026-07-28"], "requested": v}));
        }
        for m in ["ping", "initialize", "logging/setLevel", "resources/subscribe", "resources/unsubscribe", "tasks/result", "tasks/list"] {
            r.rpc(&modern(1, m, json!({"level": "info", "uri": "pounce://project"}))).error(-32601, Some(json!(1)), 404);
        }
        let x = r.rpc(&modern(1, "prompts/list", json!({})));
        assert_eq!(x.result()["_meta"], json!({"io.modelcontextprotocol/serverInfo": {"name": "test", "version": "1.0"}}));
        for (m, p, scope) in [
            ("tools/list", json!({}), "public"),
            ("prompts/list", json!({}), "public"),
            ("resources/templates/list", json!({}), "public"),
            ("resources/list", json!({}), "private"),
            ("resources/read", json!({"uri": "pounce://project"}), "private"),
        ] {
            let x = r.rpc(&modern(1, m, p));
            assert!(x.result()["ttlMs"].is_u64() && x.result()["cacheScope"] == scope && x.result()["resultType"] == "complete", "{m}");
        }
        let x = r.rpc(&modern(1, "prompts/get", json!({"name": "rough_cut", "arguments": {"target_seconds": "90"}})));
        assert!(x.result().get("ttlMs").is_none() && x.result()["messages"][0]["content"]["text"] == "Build 90 s");
        let mut m = modern(1, "tools/list", json!({}));
        m["params"]["_meta"]["io.modelcontextprotocol/logLevel"] = json!("loud");
        r.rpc(&m).error(-32602, Some(json!(1)), 200);
    }
}
#[test]
fn t32_33_both_eras_on_one_connection() {
    for k in LINES {
        let mut r = Rig::new(k);
        assert!(r.rpc(&modern("p", "server/discover", json!({}))).result()["supportedVersions"].is_array());
        r.rpc(&init(0, "2025-11-25"));
        r.rpc(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        for i in 0..5 {
            assert!(r.rpc(&legacy(i, "tools/list", json!({}))).result().get("resultType").is_none());
            assert_eq!(r.rpc(&modern(i, "tools/list", json!({}))).result()["resultType"], "complete");
        }
        assert_eq!(r.rpc(&legacy(8, "tools/call", json!({"name": "whoami"}))).result()["structuredContent"]["rev"], "2025-11-25");
        assert_eq!(r.rpc(&call(9, "whoami", json!({}))).result()["structuredContent"]["rev"], "2026-07-28");
    }
}
#[test]
fn t34_36_lists() {
    for k in ALL {
        let mut r = Rig::new(k);
        let tools = |r: &mut Rig| r.rpc(&modern(1, "tools/list", json!({}))).result()["tools"].to_string();
        let first = tools(&mut r);
        assert_eq!(first, tools(&mut r));
        for c in ["eyJ2IjoxfQ==", "", "dG9vbHM6NQ", "tools:1", "dG9vbHM6OTk5"] {
            r.rpc(&modern(1, "tools/list", json!({"cursor": c}))).error(-32602, Some(json!(1)), 200);
        }
        r.rpc(&modern(1, "tools/list", json!({"cursor": 5}))).error(-32602, Some(json!(1)), 200);
        assert!(r.rpc(&modern(1, "tools/list", json!({"cursor": null}))).result()["tools"].is_array());
        let mut r = Rig::with(k, Config { page_items: 4, ..fast() });
        let (mut all, mut cursor, mut pages) = (vec![], Value::Null, 0);
        loop {
            let p = if cursor.is_null() { json!({}) } else { json!({"cursor": cursor}) };
            let x = r.rpc(&modern(1, "tools/list", p));
            all.extend(x.result()["tools"].as_array().unwrap().clone());
            cursor = x.result().get("nextCursor").cloned().unwrap_or_default();
            pages += 1;
            if cursor.is_null() {
                break;
            }
            // A cursor belongs to its list.
            r.rpc(&modern(1, "prompts/list", json!({"cursor": cursor}))).error(-32602, Some(json!(1)), 200);
        }
        assert!(pages > 3);
        assert_eq!(Value::from(all).to_string(), first);
    }
}
#[test]
fn t37_41_tool_calls() {
    for k in ALL {
        for era in [true, false] {
            let mut r = if era { Rig::new(k) } else { Rig::legacy(k, "2025-11-25") };
            let mk = |p: Value| if era { modern(1, "tools/call", p) } else { legacy(1, "tools/call", p) };
            r.rpc(&mk(json!({"name": "frobnicate"}))).error(-32602, Some(json!(1)), 200);
            r.rpc(&mk(json!({}))).error(-32602, Some(json!(1)), 200);
            r.rpc(&mk(json!({"name": 5}))).error(-32602, Some(json!(1)), 200);
            for p in [json!({"name": "noargs"}), json!({"name": "noargs", "arguments": null}), json!({"name": "noargs", "arguments": {}})] {
                let x = r.rpc(&mk(p));
                assert!(x.result()["content"][0]["text"] == "fine" && x.result()["isError"] == false);
            }
            for a in [json!([]), json!("x")] {
                r.rpc(&mk(json!({"name": "noargs", "arguments": a}))).error(-32602, Some(json!(1)), 200);
            }
            for (a, want) in [
                (json!({}), "time: missing, required string"),
                (json!({"time": [1]}), "time: expected string, got [1]"),
                (json!({"time": "1", "max_edge": 5}), "max_edge: expected integer from 160 to 2576, got 5"),
                (json!({"time": "1", "tiem": 1}), "tiem: unknown argument. Did you mean \"time\"? Valid: time, max_edge, format"),
                (json!({"time": "1", "format": "jpg"}), "Did you mean \"jpeg\"?"),
            ] {
                let x = r.rpc(&mk(json!({"name": "typed", "arguments": a})));
                assert_eq!(x.result()["isError"], true);
                let t = x.result()["content"][0]["text"].as_str().unwrap();
                assert!(t.contains(want), "{t}");
            }
            let x = r.rpc(&mk(json!({"name": "typed", "arguments": {"time": 5, "format": "PNG", "max_edge": "640"}})));
            assert_eq!(x.result()["content"][0]["text"], json!({"time": "5", "format": "png", "max_edge": 640}).to_string());
            let x = r.rpc(&mk(json!({"name": "fail"})));
            assert_eq!(
                (&x.result()["isError"], &x.result()["content"][0]["text"]),
                (&json!(true), &json!("time 95.0 is past the end. Pass a time from 0 to 62.44."))
            );
            let x = r.rpc(&mk(json!({"name": "boom"})));
            x.error(-32603, Some(json!(1)), 200);
            assert!(!x.body.unwrap().to_string().contains("secret"));
            assert_eq!(r.rpc(&mk(json!({"name": "noargs"}))).result()["isError"], false);
        }
    }
}
#[test]
fn t42_43_structured_and_down_conversion() {
    for k in ALL {
        let mut r = Rig::new(k);
        let x = r.rpc(&call(1, "stats", json!({})));
        let (sc, text) = (&x.result()["structuredContent"], x.result()["content"][0]["text"].as_str().unwrap());
        assert_eq!(&serde_json::from_str::<Value>(text).unwrap(), sc);
        let schema = r.srv.registry().get_tool("stats").unwrap().output.clone().unwrap();
        assert!(schema::violations(&schema, sc).is_empty() && sc["summary"] == "five");
        let types = |x: &Reply| {
            x.result()["content"].as_array().unwrap().iter().map(|c| c["type"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(types(&r.rpc(&call(1, "mixed", json!({})))), "image audio resource_link text");
        for (v, want, structured) in [
            ("2024-11-05", "image text text text", false),
            ("2025-03-26", "image audio text text", false),
            ("2025-06-18", "image audio resource_link text", true),
            ("2025-11-25", "image audio resource_link text", true),
        ] {
            let mut r = Rig::legacy(k, v);
            let x = r.rpc(&legacy(1, "tools/call", json!({"name": "mixed"})));
            assert_eq!(types(&x), want, "{v}");
            assert_eq!(x.result().get("structuredContent").is_some(), structured);
            let x = r.rpc(&legacy(1, "tools/list", json!({})));
            let stats = x.result()["tools"].as_array().unwrap().iter().find(|t| t["name"] == "stats").unwrap().clone();
            assert_eq!(stats.get("outputSchema").is_some(), structured);
            assert!(stats["annotations"]["readOnlyHint"] == true && stats["annotations"].get("destructiveHint").is_none());
        }
    }
}
#[test]
fn t44_schemas() {
    let (srv, _) = server(fast());
    assert_eq!(srv.registry().lint(40), Vec::<String>::new());
}
#[test]
fn t45_46_parallel_reads() {
    for k in LINES {
        let mut r = Rig::legacy(k, "2025-11-25");
        for (id, ms) in [(1, 900), (2, 600), (3, 300)] {
            r.send(&legacy(id, "tools/call", json!({"name": "sleep", "arguments": {"ms": ms}})));
        }
        r.send(&legacy(4, "ping", Value::Null));
        let order: Vec<i64> = (0..4).map(|_| r.next()["id"].as_i64().unwrap()).collect();
        assert_eq!(order, [4, 3, 2, 1], "they overlap");
    }
}
#[test]
fn t47_mutations_in_order() {
    for k in LINES {
        let mut r = Rig::new(k);
        for i in 0..20 {
            r.send(&call(i, "edit", json!({"name": format!("e{i}"), "ms": (20 - i) / 4})));
        }
        for i in 0..20 {
            r.answer(i);
        }
        assert_eq!(r.probe.applied(), (0..20).map(|i| format!("e{i}")).collect::<Vec<_>>());
    }
}
#[test]
fn t48_progress() {
    for k in LINES {
        let mut r = Rig::new(k);
        for token in [json!(7), json!("t"), Value::Null] {
            let mut m = call(1, "progress", json!({"steps": 6}));
            if !token.is_null() {
                m["params"]["_meta"]["progressToken"] = token.clone();
            }
            r.send(&m);
            let mut seen = vec![];
            loop {
                let m = r.next();
                if m["id"] == 1 {
                    break;
                }
                assert_eq!(
                    (&m["method"], &m["params"]["progressToken"], &m["params"]["total"]),
                    (&json!("notifications/progress"), &token, &json!(6))
                );
                assert_eq!(m["params"]["message"], "working");
                seen.push(m["params"]["progress"].as_f64().unwrap());
            }
            assert_eq!(seen, if token.is_null() { vec![] } else { vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0] });
            r.silent();
        }
        // At most four per second by default.
        let mut r = Rig::with(k, Config::default());
        let mut m = call(1, "progress", json!({"steps": 100, "ms": 5}));
        m["params"]["_meta"]["progressToken"] = json!(1);
        r.send(&m);
        let mut n = 0;
        while r.next()["id"] != 1 {
            n += 1;
        }
        assert!((2..=40).contains(&n), "{n} of 100");
    }
    // HTTP: a stream, progress first.
    let r = Rig::new(Kind::Http);
    let mut m = call(4, "progress", json!({}));
    m["params"]["_meta"]["progressToken"] = json!(4);
    let x = r.http_post(m.to_string().as_bytes(), &[]);
    assert_eq!(x.header("content-type"), Some("text/event-stream"));
    assert_eq!(x.header("cache-control"), Some("no-cache, no-transform"));
    assert_eq!(x.header("x-accel-buffering"), Some("no"));
    assert_eq!(x.messages.len(), 6);
    assert!(x.messages[..5].iter().all(|m| m["method"] == "notifications/progress") && x.messages[5]["id"] == 4);
    // Without event streams in Accept the progress is dropped.
    let x = r.http_post(m.to_string().as_bytes(), &[("Accept", "application/json")]);
    assert!(x.header("content-type") == Some("application/json") && x.messages.len() == 1);
}
#[test]
fn t49_50_cancellation() {
    for k in LINES {
        let mut r = Rig::new(k);
        let mut m = call(1, "sleep", json!({"ms": 5000}));
        m["params"]["_meta"]["progressToken"] = json!(1);
        r.send(&m);
        eventually("started", || r.probe.started.load(SeqCst) == 1);
        let t = Instant::now();
        r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1, "reason": "SdkError: Request timed out"}}));
        eventually("stopped", || r.probe.stopped.load(SeqCst) == 1);
        println!("{k:?}: cancelled work stopped after {:?}", t.elapsed());
        r.silent();
        for p in [json!({"requestId": 77}), json!({"requestId": 1}), json!({}), json!({"requestId": null}), json!({"requestId": {}})] {
            r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": p}));
            r.silent();
        }
        r.rpc(&init(0, "2025-11-25"));
        r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 0}}));
        r.silent();
        assert!(r.rpc(&legacy(1, "tools/list", json!({}))).result()["tools"].is_array());
    }
}
#[test]
fn t51_cancel_queued_mutation() {
    for k in LINES {
        let mut r = Rig::new(k);
        r.send(&call(1, "edit", json!({"name": "a", "ms": 300})));
        r.send(&call(2, "edit", json!({"name": "b"})));
        r.send(&call(3, "edit", json!({"name": "c"})));
        r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 2}}));
        assert_eq!(r.next()["id"], 1);
        assert_eq!(r.next()["id"], 3);
        r.silent();
        assert_eq!(r.probe.applied(), ["a", "c"]);
    }
}
#[test]
fn t52_cancel_race() {
    for k in LINES {
        let mut r = Rig::new(k);
        let mut answered = 0;
        for i in 0..1000 {
            r.send(&call(i, "noargs", json!({})));
            if i % 3 == 0 {
                std::thread::sleep(std::time::Duration::from_micros(i as u64 % 120));
            }
            r.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": i}}));
        }
        r.send(&call("end", "sleep", json!({"ms": 50})));
        let mut seen = std::collections::HashSet::new();
        loop {
            let m = r.next();
            if m["id"] == "end" {
                break;
            }
            assert!(seen.insert(m["id"].as_i64().unwrap()), "two answers for {m}");
            answered += 1;
        }
        r.silent();
        assert!(answered <= 1000);
        println!("{k:?}: {answered} of 1000 answered before the cancellation");
    }
}
#[test]
fn t55_57_sizes() {
    for k in LINES {
        let mut r = Rig::with(k, Config { max_message: 16 << 20, ..fast() });
        let text = "x".repeat(15 << 20);
        let m = call(1, "echo", json!({"text": text}));
        r.send(&m);
        // Served, and cut to what the client can take.
        assert!(r.next()["result"]["content"][1]["text"].as_str().unwrap().contains("Truncated"));
        let pad = (16 << 20) + 1 - call(1, "echo", json!({"text": ""})).to_string().len();
        r.send(&call(1, "echo", json!({"text": "x".repeat(pad)})));
        let e = r.next();
        assert!(e["error"]["code"] == -32600 && e.get("id").is_none() && e["error"]["message"] == "Message exceeds 16777216 bytes", "{e}");
        assert_eq!(r.rpc(&call(2, "noargs", json!({}))).result()["isError"], false);
        // Exactly at the limit.
        r.send(&call(3, "echo", json!({"text": "x".repeat(pad - 1)})));
        assert_eq!(r.next()["id"], 3);
        // Results above 8 MB lose their largest parts and say so.
        r.send(&call(4, "big", json!({"images": 3})));
        let l = r.recv_bytes(LONG).unwrap();
        let v: Value = serde_json::from_slice(&l).unwrap();
        assert!(l.len() < 8_000_000 && l.len() > 2_000_000);
        let s: Vec<_> = v["result"]["content"].as_array().unwrap().iter().map(|c| c["type"].as_str().unwrap()).collect();
        assert_eq!(s, ["image", "image", "text", "text"]);
        assert!(v["result"]["content"][2]["text"].as_str().unwrap().contains("omitted"));
    }
    // The default takes 64 MB lines.
    let mut r = Rig::new(Kind::Unix);
    r.send(&call(1, "echo", json!({"text": "y".repeat(63 << 20)})));
    assert_eq!(r.next()["id"], 1);
}
#[test]
fn t58_60_text() {
    for k in LINES {
        let mut r = Rig::new(k);
        for bad in [
            &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"\xff\"}"[..],
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"\xc0\xaf\"}",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"a\x01b\"}",
        ] {
            r.rpc_bytes(bad).error(-32700, None, 400);
        }
        let ask = |r: &mut Rig, raw: &str| {
            let m = call(1, "echo", json!({"text": "@"})).to_string().replace('@', raw);
            r.rpc_bytes(m.as_bytes()).result()["content"][0]["text"].as_str().unwrap().to_string()
        };
        assert_eq!(ask(&mut r, "a\\ud83db"), "a\u{fffd}b");
        for t in ["\u{1f600}", "\u{2028}\u{2029}", "\u{feff}x", "e\u{301}.mov", "שלום", "\u{0}", "a\tb\\\"c/"] {
            let raw = serde_json::to_string(t).unwrap();
            assert_eq!(ask(&mut r, &raw[1..raw.len() - 1]), t);
        }
        assert_eq!(ask(&mut r, "\\ud83d\\ude00"), "\u{1f600}");
    }
}
#[test]
fn t61_64_framing() {
    for k in LINES {
        let mut r = Rig::new(k);
        let m = modern(1, "tools/list", json!({})).to_string();
        r.send_bytes(format!("\u{feff}{m}\r\n\n   \r\n  {m}\r\n").as_bytes());
        for _ in 0..2 {
            assert!(r.next()["result"]["tools"].is_array());
        }
        let many: String = (0..100).map(|i| modern(i, "server/discover", json!({})).to_string() + "\n").collect();
        r.send_bytes(many.as_bytes());
        for i in 0..100 {
            assert_eq!(r.next()["id"], i);
        }
        for b in call(7, "noargs", json!({})).to_string().into_bytes() {
            r.send_bytes(&[b]);
        }
        r.send_bytes(b"\n");
        assert_eq!(r.next()["id"], 7);
        // The message itself is one level, params another.
        let deep = |n: usize| {
            format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"nope\",\"params\":{{\"x\":{}{}}}}}", "[".repeat(n - 2), "]".repeat(n - 2))
        };
        assert_eq!(r.rpc_bytes(deep(127).as_bytes()).code(), -32600, "accepted, then refused for want of initialize");
        r.rpc_bytes(deep(129).as_bytes()).error(-32700, None, 400);
        let dup =
            call(1, "echo", json!({"text": "first"})).to_string().replace("\"text\":\"first\"", "\"text\":\"first\",\"text\":\"last\"");
        assert_eq!(r.rpc_bytes(dup.as_bytes()).result()["content"][0]["text"], "last");
        // A last line without newline counts.
        r.send_bytes(modern(9, "tools/list", json!({})).to_string().as_bytes());
        r.close_input();
        assert_eq!(r.next()["id"], 9);
    }
}
