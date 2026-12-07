//! A socket for one program alone (`UnixServer::for_one`): the one that has the key and was started by the process that it was given to has the name that it was
//! given, whatever it calls itself; every other one is turned away before anything that it says counts.
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

const KEY: &str = "0123456789abcdef0123456789abcdef";
fn server() -> Server {
    let reg = Registry::new();
    reg.tool(Tool::new("who", "Says who calls.").input(s::obj()).handler(|c, _| Ok(json!({"name": c.client().name, "given": c.client().given}))));
    Server::new(ServerInfo::new("t", "1"), &reg, Config::default())
}
fn place(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-known-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join("s.sock")
}
struct Line(UnixStream, BufReader<UnixStream>);
impl Line {
    fn new(p: &std::path::Path) -> Line {
        let s = UnixStream::connect(p).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let r = BufReader::new(s.try_clone().unwrap());
        Line(s, r)
    }
    fn say(&mut self, v: Value) {
        let _ = writeln!(self.0, "{v}");
    }
    /// The next line; None: it was hung up.
    fn hear(&mut self) -> Option<Value> {
        let mut l = String::new();
        match self.1.read_line(&mut l) {
            Ok(0) => None,
            Ok(_) => Some(serde_json::from_str(&l).unwrap()),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe) => None,
            Err(e) => panic!("{e}"),
        }
    }
    fn hello(&mut self, key: Value) {
        self.say(json!({"pounceShim": 1, "key": key, "legacy": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Somebody", "version": "1"}}}))
    }
    fn who(&mut self) -> Option<Value> {
        self.say(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "who", "arguments": {}}}));
        loop {
            let v = self.hear()?;
            if v["id"] == 9 {
                return Some(v["result"]["structuredContent"].clone());
            }
        }
    }
}
#[test]
fn the_one_with_the_key_has_the_name_it_was_given() {
    let (srv, at) = (server(), place("key"));
    let me = Arc::new(AtomicI32::new(std::process::id() as i32));
    let who = Known { key: KEY.into(), name: "Assistant".into(), of: me.clone() };
    let _u = UnixServer::for_one(&srv, &at, who).unwrap();
    let mut a = Line::new(&at);
    a.hello(json!(KEY));
    assert_eq!(a.who(), Some(json!({"name": "Assistant", "given": true})));
    // (it stays so, also when it says hello again and calls itself something else)
    a.hello(json!("another"));
    assert_eq!(a.who(), Some(json!({"name": "Assistant", "given": true})));
    for bad in [json!("0123456789abcdef0123456789abcdeF"), json!(""), json!(null), json!(7), json!(format!("{KEY}0")), json!(&KEY[1..])] {
        let mut b = Line::new(&at);
        b.hello(bad.clone());
        assert_eq!(b.who(), None, "{bad}");
    }
    // without a hello, with the key somewhere else, with no JSON at all
    for first in [json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Assistant", "version": "1"}}}), json!({"key": KEY, "jsonrpc": "2.0", "id": 1, "method": "ping"}), json!([{"pounceShim": 1, "key": KEY}]), json!("x")] {
        let mut b = Line::new(&at);
        b.say(first.clone());
        assert_eq!(b.who(), None, "{first}");
    }
    let mut b = Line::new(&at);
    writeln!(b.0, "nonsense").unwrap();
    assert_eq!(b.who(), None);
    // the first one goes on
    assert!(a.who().is_some());
    // another process than the one it was given to: not even asked for the key (process 1 has started none of this)
    let parent = pn_base::sys::process_parent(std::process::id() as i32).unwrap();
    for other in [1, 0, -1, 999_999] {
        me.store(other, Ordering::Release);
        let mut c = Line::new(&at);
        c.hello(json!(KEY));
        assert_eq!(c.who(), None, "process {other}");
    }
    // one that the process has started is the process
    me.store(parent, Ordering::Release);
    let mut c = Line::new(&at);
    c.hello(json!(KEY));
    assert_eq!(c.who().map(|w| w["name"].clone()), Some(json!("Assistant")));
    drop(_u);
    let _ = std::fs::remove_dir_all(at.parent().unwrap());
}
#[test]
fn a_name_that_is_only_said_is_not_given() {
    let (srv, at) = (server(), place("said"));
    let _u = UnixServer::at(&srv, &at).unwrap();
    let mut a = Line::new(&at);
    a.say(json!({"pounceShim": 1, "key": KEY, "legacy": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Assistant", "version": "1"}}}));
    assert_eq!(a.who(), Some(json!({"name": "Assistant", "given": false})));
    let none = Arc::new(AtomicI32::new(1));
    assert!(UnixServer::for_one(&srv, &place("said").with_file_name("t.sock"), Known { key: String::new(), name: "x".into(), of: none }).is_err());
    drop(_u);
    let _ = std::fs::remove_dir_all(at.parent().unwrap());
}
