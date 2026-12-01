//! Assistants and their settings (mcp-setup), in a home of the test: found by what is there, the entry of Pounce written into copies of settings as they
//! look, everything else byte for byte as it was, and never by an agent, never unasked, never where it cannot be read for certain.
use pn_base::*;
use pn_commands::{App, Ctx, assistants};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Mac {
    app: Arc<App>,
    home: PathBuf,
    _home: Home,
}
impl Mac {
    fn new() -> Mac {
        let _home = Home::new();
        let home = _home.path().join("Assistants");
        assert_eq!(assistants::root(), home, "nothing of the person is looked into");
        Mac { app: App::new(Engine::new()), home, _home }
    }
    fn run(&self, who: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: who, ..Ctx::none() }, "assistants", a).map(|o| o.json)
    }
    fn ok(&self, a: Value) -> Value {
        self.run("person", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn no(&self, who: &str, a: Value) -> String {
        match self.run(who, a.clone()) {
            Ok(o) => panic!("{a} was done: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn put(&self, file: &str, text: &str) -> PathBuf {
        let p = self.home.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }
    fn of(&self, id: &str) -> Value {
        self.ok(json!({"op": "list"}))["assistants"].as_array().unwrap().iter().find(|a| a["id"] == id).unwrap().clone()
    }
    /// Everything that is there.
    fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(d: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else { out.push((p.clone(), std::fs::read(&p).unwrap())) }
            }
        }
        let mut v = vec![];
        walk(&self.home, &mut v);
        v.sort();
        v
    }
}
#[test]
fn what_is_there_is_found() {
    let m = Mac::new();
    let l = m.ok(json!({"op": "list"}));
    let v = l["assistants"].as_array().unwrap();
    assert!(v.len() == 7 && v.iter().all(|a| a["installed"] == false && a["state"] == "not_connected"), "{l}");
    assert!(v.iter().all(|a| Path::new(a["config"].as_str().unwrap()).starts_with(&m.home)));
    // what agents may do stands beside it
    let p = l["permissions"].as_object().unwrap();
    assert!(["replace", "move", "take_over", "eject"].iter().all(|r| ["asked", "allowed", "refused"].contains(&p[*r].as_str().unwrap())), "{l}");
    // by a program, a folder of settings, a file
    std::fs::create_dir_all(m.home.join("Applications/Cursor.app")).unwrap();
    std::fs::create_dir_all(m.home.join(".gemini")).unwrap();
    m.put(".claude.json", "{}");
    for (id, there) in [("cursor", true), ("gemini", true), ("claude_code", true), ("windsurf", false), ("codex", false), ("vscode", false), ("claude_desktop", false)] {
        assert_eq!(m.of(id)["installed"], there, "{id}");
    }
    assert_eq!(m.files().len(), 1, "looking writes nothing");
    assert!(m.no("person", json!({"op": "show", "id": "nobody"})).contains("Known: claude_desktop"));
    // what would be written is said before
    let s = m.ok(json!({"op": "show", "id": "cursor"}));
    assert!(s["writes"].as_str().unwrap().contains("\"mcp\"") && s["exists"] == false && s["config"].as_str().unwrap().ends_with(".cursor/mcp.json"), "{s}");
}
#[test]
fn settings_are_written_for_the_person_only() {
    let m = Mac::new();
    m.put(".cursor/mcp.json", "{\"mcpServers\": {}}");
    let before = m.files();
    // an agent does not let itself in, whatever it says and however it is wrapped
    for a in [json!({"op": "connect", "id": "cursor", "agreed": true}), json!({"op": "disconnect", "id": "cursor", "agreed": true})] {
        assert!(m.no("agent:claude", a.clone()).contains("by the person at this Mac only"), "{a}");
        let e = m.app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, "batch", json!({"ops": [{"tool": "assistants", "args": a}]})).map(|o| o.json);
        assert!(e.is_err() || e.unwrap().to_string().contains("person at this Mac"));
    }
    // and nobody unasked
    for who in ["person", "cli"] {
        assert!(m.no(who, json!({"op": "connect", "id": "cursor"})).contains("agreed=true"));
        assert!(m.no(who, json!({"op": "connect", "id": "cursor", "agreed": false})).contains("agreed=true"));
    }
    // a rehearsal shows the whole file as it would be
    let o = m.run("person", json!({"op": "connect", "id": "cursor", "dry_run": true})).unwrap();
    assert!(o["would_write"].as_str().unwrap().contains("pounce"), "{o}");
    // nothing for what is not there
    assert!(m.no("person", json!({"op": "connect", "id": "windsurf", "agreed": true})).contains("is not on this Mac"));
    assert_eq!(m.files(), before);
    // it is tried only where it is written
    assert!(m.no("person", json!({"op": "test", "id": "cursor"})).contains("is not connected"));
    let o = m.ok(json!({"op": "connect", "id": "cursor", "agreed": true}));
    assert_eq!((o["written"].as_bool(), o["state"].as_str()), (Some(true), Some("connected")), "{o}");
    let o = m.ok(json!({"op": "connect", "id": "cursor", "agreed": true}));
    assert_eq!(o["written"], false, "once: {o}");
}
/// `agreed` is the word of a person: who types gives it at the terminal (the program asks there) or begins the session with it; nobody gives it for them in a
/// batch, a macro or through another command.
#[test]
fn who_types_agrees_at_the_terminal() {
    let m = Mac::new();
    m.put(".cursor/mcp.json", "{\"mcpServers\": {}}");
    let before = m.files();
    let a = json!({"op": "connect", "id": "cursor", "agreed": true});
    let wrapped = [
        ("command_run", json!({"id": "assistants", "args": a})),
        ("batch", json!({"ops": [{"tool": "assistants", "args": a}]})),
    ];
    let go_round = |what: &str| {
        for (tool, x) in &wrapped {
            let r = m.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, x.clone());
            assert!(r.is_err(), "{what}: {tool}");
        }
        assert_eq!(m.files(), before, "{what}");
    };
    assert!(m.no("cli", a.clone()).contains("the word of a person"));
    // all of the rights of a session are not this one
    m.app.allow("all").unwrap();
    assert!(m.no("cli", a.clone()).contains("the word of a person"));
    go_round("without a word");
    // asked at the terminal: for this, once
    m.app.activity.grant("cli", &assistants::consent("connect", "windsurf"));
    assert!(m.no("cli", a.clone()).contains("the word of a person"), "that was another question");
    m.app.activity.grant("cli", &assistants::consent("connect", "cursor"));
    go_round("the word is for the call itself");
    m.app.activity.grant("cli", &assistants::consent("connect", "cursor"));
    assert_eq!(m.run("cli", a.clone()).unwrap()["state"], "connected");
    assert!(m.no("cli", a.clone()).contains("the word of a person"), "once");
    // (what was agreed to for connecting is nothing for disconnecting)
    m.app.activity.grant("cli", &assistants::consent("connect", "cursor"));
    assert!(m.no("cli", json!({"op": "disconnect", "id": "cursor", "agreed": true})).contains("the word of a person"));
    // begun with that word; an agent of such a session all the same not
    m.app.allow("assistants").unwrap();
    assert_eq!(m.run("cli", json!({"op": "disconnect", "id": "cursor", "agreed": true})).unwrap()["state"], "not_connected");
    let before = m.files();
    for (tool, x) in &wrapped {
        assert!(m.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, x.clone()).is_err(), "{tool}");
    }
    assert!(m.no("agent:claude", a).contains("by the person at this Mac only"));
    assert_eq!(m.files(), before);
}
/// Wherever the entry stands it is taken out alone.
#[test]
fn the_entry_alone_is_taken_out() {
    let own = json!({"command": assistants::exe(), "args": ["mcp"], "env": {"K": "}, {"}}).to_string();
    for (before, behind) in [("", ""), ("\"a\": {\"x\": \"}\"}, ", ""), ("", ", \"z\": {\"y\": [1, 2]}"), ("\"a\": {}, ", ", \"z\": {\"y\": \",\"}")] {
        let m = Mac::new();
        let file = |own: &str| format!("{{\"k\": \"{{\", \"mcpServers\": {{{before}{own}{behind}}}, \"last\": 1.50}}");
        let p = m.put(".cursor/mcp.json", &file(&format!("\"pounce\": {own}")));
        assert_eq!(m.of("cursor")["state"], "connected");
        m.ok(json!({"op": "disconnect", "id": "cursor", "agreed": true}));
        let now = std::fs::read_to_string(&p).unwrap();
        // the comma goes with it
        let rest = match (before, behind) {
            ("", b) => b.trim_start_matches(", ").to_string(),
            (a, "") => a.trim_end_matches(", ").to_string(),
            (a, b) => format!("{}{b}", a.trim_end_matches(", ")),
        };
        assert_eq!(now, format!("{{\"k\": \"{{\", \"mcpServers\": {{{rest}}}, \"last\": 1.50}}"));
    }
}
/// Settings as they look: each gets the entry, and loses nothing else, not a space of it.
#[test]
fn everything_else_stays_as_it_is() {
    let cases: Vec<(&str, &str, &str)> = vec![
        ("cursor", ".cursor/mcp.json", ""),
        ("cursor", ".cursor/mcp.json", "{}"),
        ("cursor", ".cursor/mcp.json", "{ }\n"),
        ("cursor", ".cursor/mcp.json", "{\"mcpServers\":{}}"),
        ("cursor", ".cursor/mcp.json", "{\n    \"mcpServers\": {\n        \"other\": {\"command\": \"a, b}\", \"args\": [\"{\", \"\\\"x\"]},\n        \"two\": {}\n    },\n    \"last\": 1.50\n}\n"),
        ("cursor", ".cursor/mcp.json", "{\"mcpServers\": {\"a\": {}, \"z\": {\"command\": \"x}, {\", \"args\": [\"]\", \"\\\\\"]}}, \"k\": [1]}"),
        ("claude_desktop", "Library/Application Support/Claude/claude_desktop_config.json", "{\n\t\"theme\" : \"dark\",\n\t\"big\": 123456789012345678901234567890,\n\t\"list\": [1, {\"a\": [2]}]\n}"),
        ("claude_code", ".claude.json", "{\"numStartups\":12,\"projects\":{\"/Users/x/with \\\"quotes\\\"\":{\"mcpServers\":{\"inner\":{\"command\":\"z\"}}}},\"oauth\":{\"k\":\"\\u00e9\"}}"),
        ("vscode", "Library/Application Support/Code/User/mcp.json", "{\n  \"inputs\": [],\n  \"servers\": {\n    \"x\": { \"type\": \"http\", \"url\": \"http://localhost\" }\n  }\n}\n"),
        ("gemini", ".gemini/settings.json", "{\"selectedAuthType\": \"none\", \"mcpServers\": { \"a\": { \"command\": \"a\" } , \"b\": {} } }"),
        ("windsurf", ".codeium/windsurf/mcp_config.json", "{\n  \"mcpServers\": {\n    \"pounce2\": {\"command\": \"no\"}\n  }\n}"),
        ("codex", ".codex/config.toml", ""),
        ("codex", ".codex/config.toml", "model = \"x\"  # a remark"),
        ("codex", ".codex/config.toml", "model = \"x\"\n\n[mcp_servers.other]\ncommand = \"o\"\nargs = [\"[mcp_servers.pounce]\"]\n\n[profiles.a]\nk = 1\n"),
    ];
    for (id, file, text) in cases {
        let m = Mac::new();
        let p = m.put(file, text);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        let o = m.ok(json!({"op": "connect", "id": id, "agreed": true}));
        assert_eq!(o["state"], "connected", "{id} {text:?}: {o}");
        let new = std::fs::read_to_string(&p).unwrap();
        // as it was, with one piece put in
        let (a, b) = (text.as_bytes(), new.as_bytes());
        let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
        let blank = |s: &str| s.trim().is_empty();
        assert!(blank(&text[head..text.len() - tail]) && new.contains("pounce"), "{id}: only put in, nothing taken out: {text:?} {new:?}");
        // it says what it should to whoever reads it
        if file.ends_with(".toml") {
            assert!(new.contains(&format!("[mcp_servers.pounce]\ncommand = {}\nargs = [\"mcp\"]", json!(assistants::exe()))), "{new}");
            assert_eq!(new.matches("[mcp_servers.pounce]\n").count(), 1);
        } else {
            let (mut v, old): (Value, Value) = (serde_json::from_str(&new).unwrap(), if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).unwrap() });
            let k = if id == "vscode" { "servers" } else { "mcpServers" };
            let e = v[k].as_object_mut().unwrap().remove("pounce").unwrap();
            assert_eq!((e["command"].as_str(), &e["args"]), (Some(assistants::exe().as_str()), &json!(["mcp"])));
            assert_eq!(e["type"] == "stdio", id == "vscode", "{e}");
            if old.get(k).is_none() {
                assert_eq!(v[k], json!({}));
                v.as_object_mut().unwrap().remove(k);
            }
            assert_eq!(v, old, "{id} {text:?}");
        }
        // rights as before, a copy of what was there, and nothing half-written
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let kept = PathBuf::from(o["kept"].as_str().unwrap());
        assert_eq!((mode(&p), mode(&kept)), (0o600, 0o600), "{id}");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
        assert_eq!(m.files().len(), 2, "{:?}", m.files().iter().map(|f| &f.0).collect::<Vec<_>>());
        // taken out again
        let o = m.ok(json!({"op": "disconnect", "id": id, "agreed": true}));
        assert_eq!((o["state"].as_str(), o["written"].as_bool()), (Some("not_connected"), Some(true)));
        let gone = std::fs::read_to_string(&p).unwrap();
        if file.ends_with(".toml") {
            assert_eq!(gone.trim_end(), text.trim_end(), "{id}");
        } else if !text.trim().is_empty() {
            let k = if id == "vscode" { "servers" } else { "mcpServers" };
            let (mut v, old): (Value, Value) = (serde_json::from_str(&gone).unwrap(), serde_json::from_str(text).unwrap());
            if old.get(k).is_none() {
                v.as_object_mut().unwrap().remove(k);
            }
            assert_eq!(v, old, "{id}: {gone:?}");
        }
        assert_eq!(m.ok(json!({"op": "disconnect", "id": id, "agreed": true}))["written"], false);
    }
}
#[test]
fn another_pounce_is_replaced_and_what_is_not_understood_is_left_alone() {
    // an entry of another program by that name: said, and replaced by the person
    for (id, file, text) in [
        ("cursor", ".cursor/mcp.json", "{\"a\": 1, \"mcpServers\": {\"pounce\": {\"command\": \"/old/pounce\", \"env\": {\"K\": \"}\"}}, \"b\": {}}}"),
        ("codex", ".codex/config.toml", "[mcp_servers.pounce]\ncommand = \"/old/pounce\"\nargs = [\"mcp\"]\n\n[mcp_servers.pounce.env]\nK = \"v\"\n\n[other]\nx = 1\n"),
    ] {
        let m = Mac::new();
        let p = m.put(file, text);
        let o = m.of(id);
        assert_eq!((o["state"].as_str(), o["command"].as_str()), (Some("other"), Some("/old/pounce")), "{o}");
        assert!(m.no("person", json!({"op": "test", "id": id})).contains("is not connected to this Pounce"), "what another entry names is not started");
        m.ok(json!({"op": "connect", "id": id, "agreed": true}));
        let new = std::fs::read_to_string(&p).unwrap();
        assert!(!new.contains("/old/pounce") && (new.contains("\"b\": {}") || new.contains("[other]\nx = 1\n")), "{new}");
        assert_eq!(m.of(id)["state"], "connected");
    }
    // no plain JSON, no object, twice, written in another way: said, refused, untouched
    for (id, file, text) in [
        ("cursor", ".cursor/mcp.json", "// my servers\n{\"mcpServers\": {}}"),
        ("cursor", ".cursor/mcp.json", "{\"mcpServers\": {},}"),
        ("cursor", ".cursor/mcp.json", "[]"),
        ("cursor", ".cursor/mcp.json", "{\"mcpServers\": []}"),
        ("cursor", ".cursor/mcp.json", "{\"mcpServers\": {\"a\""),
        ("codex", ".codex/config.toml", "mcp_servers = { other = { command = \"o\" } }\n"),
        ("codex", ".codex/config.toml", "[mcp_servers]\npounce = { command = \"p\" }\n"),
        ("codex", ".codex/config.toml", "[mcp_servers.pounce]\ncommand = \"\"\"\n[x]\n\"\"\"\n"),
    ] {
        let m = Mac::new();
        m.put(file, text);
        let before = m.files();
        let o = m.of(id);
        assert!(o["state"] == "unreadable" || o["state"] == "other" || id == "cursor", "{text:?}: {o}");
        let e = m.no("person", json!({"op": "connect", "id": id, "agreed": true}));
        assert!(e.contains("othing was written") || e.contains("could not be composed") || e.contains("is no object"), "{text:?}: {e}");
        assert_eq!(m.files(), before, "{text:?}");
    }
    // a file that may not be written
    let m = Mac::new();
    let p = m.put(".cursor/mcp.json", "{}");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o400)).unwrap();
    let before = m.files();
    assert!(m.no("person", json!({"op": "connect", "id": "cursor", "agreed": true})).contains("read-only"));
    assert_eq!(m.files(), before);
    // settings that are kept elsewhere and linked to: written there, the link stays
    let m = Mac::new();
    let real = m.put("dotfiles/cursor.json", "{\"mcpServers\": {\"a\": {}}}");
    std::fs::create_dir_all(m.home.join(".cursor")).unwrap();
    std::os::unix::fs::symlink(&real, m.home.join(".cursor/mcp.json")).unwrap();
    m.ok(json!({"op": "connect", "id": "cursor", "agreed": true}));
    assert!(std::fs::symlink_metadata(m.home.join(".cursor/mcp.json")).unwrap().file_type().is_symlink());
    assert!(std::fs::read_to_string(&real).unwrap().contains("pounce") && m.of("cursor")["state"] == "connected");
}
/// What does not answer, answers something else or takes its time: said in words, and nothing is left running.
#[test]
fn a_server_that_is_none_is_told() {
    use std::time::Duration;
    let m = Mac::new();
    let script = |name: &str, body: &str| {
        let p = m.put(name, &format!("#!/bin/sh\n{body}\n"));
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p.to_string_lossy().into_owned()
    };
    let shake = |p: &str, secs: f32| assistants::handshake(p, &[], Duration::from_secs_f32(secs)).map_err(|e| format!("{e:#}"));
    assert!(shake("/nowhere/pounce", 1.0).unwrap_err().contains("cannot be started"));
    assert!(shake(&script("ends", "exit 0"), 5.0).unwrap_err().contains("ended without an answer"));
    assert!(shake(&script("talks", "echo hello; cat > /dev/null"), 5.0).unwrap_err().contains("is no MCP"));
    let t = std::time::Instant::now();
    assert!(shake(&script("waits", "cat > /dev/null"), 0.5).unwrap_err().contains("did not answer"));
    assert!(t.elapsed() < Duration::from_secs(9), "it was let go");
    assert!(shake(&script("refuses", "read a; echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-1,\"message\":\"not today\"}}'; cat > /dev/null"), 5.0).unwrap_err().contains("not today"));
    let good = shake(&script("good", "read a; echo '{\"jsonrpc\":\"2.0\",\"method\":\"log\"}'; echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2025-06-18\",\"serverInfo\":{\"name\":\"x\",\"version\":\"9\"}}}'; read b; read c; echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[1,2,3]}}'; cat > /dev/null"), 5.0).unwrap();
    assert_eq!((good.name.as_str(), good.version.as_str(), good.protocol.as_str(), good.tools), ("x", "9", "2025-06-18", 3));
}
