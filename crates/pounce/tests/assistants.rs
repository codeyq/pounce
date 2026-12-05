//! Connecting an assistant as a person at the terminal does it, in a home of the test: the settings are written, and the server that they name answers.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn home() -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("assistants-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn call(home: &Path, a: Value) -> (bool, String) {
    given(home, &["call", "--allow", "assistants", "assistants", &a.to_string()])
}
fn given(home: &Path, args: &[&str]) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_pounce")).args(args).env("POUNCE_HOME", home).env("POUNCE_AUDIO", "null").stdin(Stdio::null()).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}
#[test]
fn a_written_configuration_answers() {
    let home = home();
    let file = home.join("Assistants/.cursor/mcp.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{\"mcpServers\": {\"other\": {\"command\": \"o\"}}}").unwrap();
    let (_, list) = call(&home, json!({"op": "list"}));
    assert!(list.contains(&file.to_string_lossy().into_owned()), "in the home of the test: {list}");
    let (ok, o) = call(&home, json!({"op": "connect", "id": "cursor"}));
    assert!(!ok && o.contains("agreed=true"), "{o}");
    // nobody is at a terminal here: saying that somebody agreed is not enough
    let agreed = json!({"op": "connect", "id": "cursor", "agreed": true});
    let (ok, o) = given(&home, &["call", "assistants", &agreed.to_string()]);
    assert!(!ok && o.contains("the word of a person"), "{o}");
    let (ok, o) = given(&home, &["call", "--allow", "everything", "assistants", &agreed.to_string()]);
    assert!(!ok && o.contains("review, assistants and connections"), "{o}");
    let mut c = Command::new(env!("CARGO_BIN_EXE_pounce")).args(["run"]).env("POUNCE_HOME", &home).env("POUNCE_AUDIO", "null").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    writeln!(c.stdin.take().unwrap(), "{}", json!({"tool": "assistants", "args": agreed})).unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(!o.status.success() && format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).contains("the word of a person"), "{o:?}");
    assert!(!std::fs::read_to_string(&file).unwrap().contains("pounce"));
    let (ok, o) = call(&home, agreed);
    assert!(ok && o.contains("connected"), "{o}");
    // the connection is tried by the command
    let (ok, o) = call(&home, json!({"op": "test", "id": "cursor"}));
    assert!(ok && o.contains("\"answers\"") && o.contains(env!("CARGO_PKG_VERSION")), "{o}");
    let said: Value = serde_json::from_str(&o[o.find('{').unwrap()..=o.rfind('}').unwrap()]).unwrap_or_else(|e| panic!("{e}: {o}"));
    assert!(said["tools"].as_u64() > Some(5), "{o}");
    // and as an assistant does it: what stands in the file is started and spoken to
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(v["mcpServers"]["other"]["command"], "o");
    let e = &v["mcpServers"]["pounce"];
    let mut c = Command::new(e["command"].as_str().unwrap())
        .args(e["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()))
        .env("POUNCE_HOME", &home)
        .env("POUNCE_AUDIO", "null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (mut to, mut from) = (c.stdin.take().unwrap(), BufReader::new(c.stdout.take().unwrap()).lines());
    let mut ask = |id: u64, method: &str, params: Value| -> Value {
        writeln!(to, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap();
        loop {
            let v: Value = serde_json::from_str(&from.next().unwrap().unwrap()).unwrap();
            if v["id"] == json!(id) {
                return v["result"].clone();
            }
        }
    };
    let hello = ask(1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Cursor", "version": "1"}}));
    assert_eq!(hello["serverInfo"]["version"], env!("CARGO_PKG_VERSION"), "{hello}");
    let tools = ask(2, "tools/list", json!({}));
    assert!(tools["tools"].as_array().unwrap().len() > 5, "{tools}");
    // an assistant that is connected like this does not connect others
    let o = ask(3, "tools/call", json!({"name": "command_run", "arguments": {"id": "assistants", "args": {"op": "connect", "id": "cursor", "agreed": true}}}));
    assert!(o["isError"] == true && o.to_string().contains("person at this Mac"), "{o}");
    drop(to);
    assert!(c.wait().unwrap().success());
    let (ok, _) = call(&home, json!({"op": "disconnect", "id": "cursor", "agreed": true}));
    assert!(ok && serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap() == json!({"mcpServers": {"other": {"command": "o"}}}));
    let _ = std::fs::remove_dir_all(&home);
}
