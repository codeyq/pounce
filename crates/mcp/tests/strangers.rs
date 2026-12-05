//! Strangers at the port for agents of other machines (mcp-remote), on this Mac alone: what a program that writes its own bytes gets, tokens that were stolen a
//! while ago, names that are made to deceive.
mod common;
use common::*;
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Kit {
    r: Remote,
    dir: PathBuf,
    port: u16,
}
const DEVICE: &str = "urn:ietf:params:oauth:grant-type:device_code";
fn kit(name: &str) -> Kit {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("strangers-{name}-{}", std::process::id()));
    let (srv, _) = server(fast());
    let r = Remote::start(&srv, RemoteConfig { host: "127.0.0.1".into(), port: 0, names: vec![], dir: dir.clone(), http: HttpConfig::default() }).unwrap();
    let port = r.port();
    Kit { r, dir, port }
}
impl Kit {
    /// Bytes as they are, through TLS; what comes back until the other end closes, or for so long.
    fn raw(&self, b: &[u8], time: Duration) -> String {
        let mut p = Command::new("/usr/bin/openssl")
            .args(["s_client", "-quiet", "-servername", "localhost", "-connect", &format!("127.0.0.1:{}", self.port), "-CAfile"]).arg(self.dir.join("certificate.pem"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut to = p.stdin.take().unwrap();
        let mut from = p.stdout.take().unwrap();
        let b = b.to_vec();
        let w = std::thread::spawn(move || {
            let _ = to.write_all(&b).and_then(|_| to.flush());
            std::thread::sleep(time);
        });
        let r = std::thread::spawn(move || {
            let mut v = vec![];
            let _ = from.read_to_end(&mut v);
            v
        });
        w.join().unwrap();
        // (its input ended: it ends)
        let end = Instant::now() + Duration::from_secs(5);
        while p.try_wait().unwrap().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20))
        }
        if p.try_wait().unwrap().is_none() {
            let _ = Command::new("/bin/kill").args(["-TERM", &p.id().to_string()]).status();
            let _ = p.wait();
        }
        String::from_utf8_lossy(&r.join().unwrap()).into_owned()
    }
    fn form(&self, path: &str, fields: &[(&str, &str)]) -> Value {
        let mut c = Command::new("/usr/bin/curl");
        c.args(["-q", "-sS", "--max-time", "20", "--cacert"]).arg(self.dir.join("certificate.pem"));
        for (k, v) in fields {
            c.args(["--data-urlencode", &format!("{k}={v}")]);
        }
        let o = c.arg(format!("https://localhost:{}{path}", self.port)).output().unwrap();
        serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }
    fn pair(&self, name: &str) -> Value {
        let d = self.form("/oauth/device", &[("client_name", name), ("scope", "read")]);
        self.r.approve(d["user_code"].as_str().unwrap(), &["read".into()]).unwrap();
        self.form("/oauth/token", &[("grant_type", DEVICE), ("device_code", d["device_code"].as_str().unwrap())])
    }
    fn request(&self, token: &str, more: &str, body: &str) -> String {
        let auth = if token.is_empty() { String::new() } else { format!("Authorization: Bearer {token}\r\n") };
        format!("POST /mcp HTTP/1.1\r\nHost: localhost:{}\r\nContent-Type: application/json\r\nAccept: application/json\r\nMCP-Protocol-Version: 2026-07-28\r\nMcp-Method: tools/list\r\n{auth}{more}Content-Length: {}\r\n\r\n{body}", self.port, body.len())
    }
}
fn statuses(s: &str) -> Vec<u16> {
    s.match_indices("HTTP/1.1 ").filter_map(|(i, _)| s.get(i + 9..i + 12)?.parse().ok()).collect()
}
/// A refresh token that was stolen and used twice: the owner comes with the one that the thief has exchanged long ago. Two have had it, so nobody has it any more
/// (OAuth 2.1, 4.3.1: the refresh tokens of the grant are revoked when an invalidated one comes).
#[test]
fn a_token_that_was_stolen_twice_over_is_found_out() {
    let k = kit("stolen");
    let a = k.pair("Pad");
    let refresh = |t: &Value| k.form("/oauth/token", &[("grant_type", "refresh_token"), ("refresh_token", t["refresh_token"].as_str().unwrap())]);
    let thief = refresh(&refresh(&a));
    assert!(thief["access_token"].is_string(), "{thief}");
    let owner = refresh(&a);
    assert_eq!(owner["error"], "invalid_grant");
    assert!(k.r.devices().is_empty(), "the thief goes on, and nobody is told: {:?}", k.r.devices());
}
/// Each request of a connection stands for itself: a token holds for the request that it came with.
#[test]
fn a_connection_is_not_a_token() {
    let k = kit("pipe");
    let a = k.pair("Pad");
    let t = a["access_token"].as_str().unwrap();
    let list = modern(1, "tools/list", json!({})).to_string();
    let s = k.raw(format!("{}{}", k.request(t, "", &list), k.request("", "", &list)).as_bytes(), Duration::from_secs(3));
    assert_eq!(statuses(&s), [200, 401], "{s}");
    // a request in the body of another one, by every way to say how long it is
    let inner = k.request(t, "", &list);
    for more in ["Transfer-Encoding: chunked\r\n", "Transfer-Encoding: identity\r\n", "Content-Length: 0\r\n", "Transfer-Encoding: chunked, chunked\r\n"] {
        let s = k.raw(k.request("", more, &format!("0\r\n\r\n{inner}")).as_bytes(), Duration::from_secs(2));
        assert!(!statuses(&s).contains(&200), "{more}: {s}");
        let s = k.raw(k.request(t, more, &list).as_bytes(), Duration::from_secs(2));
        assert!(!statuses(&s).contains(&200), "{more} with a token: {s}");
    }
    // a host twice, none, another one in the address; a header that is folded; a token in two headers
    let one = k.request(t, "", &list);
    for (from, to) in [
        ("Host: localhost", "Host: evil.example\r\nHost: localhost"),
        ("Host: localhost", "X-Host: localhost"),
        ("Accept:", "X: a\r\n b\r\nAccept:"),
        ("POST /mcp ", "POST /mcp\u{b}HTTP/1.1 x "),
    ] {
        let s = k.raw(one.replacen(from, to, 1).as_bytes(), Duration::from_secs(2));
        assert!(!statuses(&s).contains(&200), "{to:?}: {s}");
    }
    assert_eq!(statuses(&k.raw(one.as_bytes(), Duration::from_secs(2))), [200], "as it should be");
}
/// The name of a device is what the person reads before they say yes: it has nothing that turns the line round or hides in it.
#[test]
fn the_name_of_a_device_is_what_is_read() {
    let k = kit("name");
    k.form("/oauth/device", &[("client_name", "Pad\u{202e}gnihton\u{2066}\u{200b}\u{200f}")]);
    let n = k.r.requests()[0].name.clone();
    assert!(!n.chars().any(|c| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')), "{:?}", n);
}
/// What OAuth clients look for (RFC 8414, RFC 9728, MCP authorization): the answers fit one another, and refusals say what they are.
#[test]
fn the_answers_fit_one_another() {
    let k = kit("fits");
    let get = |p: &str| -> Value {
        let o = Command::new("/usr/bin/curl").args(["-q", "-sS", "--max-time", "20", "--cacert"]).arg(k.dir.join("certificate.pem")).arg(format!("https://localhost:{}{p}", k.port)).output().unwrap();
        serde_json::from_slice(&o.stdout).unwrap()
    };
    let r = get("/.well-known/oauth-protected-resource/mcp");
    assert_eq!(r["resource"], k.r.url(), "the resource is the address that clients are told");
    let s = get("/.well-known/oauth-authorization-server");
    assert_eq!(r["authorization_servers"][0], s["issuer"]);
    for (m, p) in [("GET", "/mcp"), ("DELETE", "/mcp")] {
        let t = k.raw(format!("{m} {p} HTTP/1.1\r\nHost: localhost:{}\r\nAccept: text/event-stream\r\nMcp-Session-Id: {}\r\n\r\n", k.port, "0".repeat(32)).as_bytes(), Duration::from_secs(2));
        assert_eq!(statuses(&t), [401], "{m}: {t}");
    }
}
impl Kit {
    /// Off, the file of the devices as `f` makes it, and on again.
    fn later(self, f: impl Fn(&mut Value)) -> Kit {
        let dir = self.dir.clone();
        drop(self);
        let p = dir.join("devices.json");
        let mut v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        v["devices"].as_array_mut().unwrap().iter_mut().for_each(f);
        std::fs::write(&p, v.to_string()).unwrap();
        let (srv, _) = server(fast());
        let r = Remote::start(&srv, RemoteConfig { host: "127.0.0.1".into(), port: 0, names: vec![], dir: dir.clone(), http: HttpConfig::default() }).unwrap();
        let port = r.port();
        Kit { r, dir, port }
    }
    fn lists(&self, token: &Value, more: &str) -> Vec<u16> {
        let list = modern(1, "tools/list", json!({})).to_string();
        statuses(&self.raw(self.request(token["access_token"].as_str().unwrap(), more, &list).as_bytes(), Duration::from_millis(1500)))
    }
}
/// A token holds for its hour, and what renews it for its ninety days.
#[test]
fn what_is_over_is_over() {
    let k = kit("over");
    let a = k.pair("Pad");
    assert_eq!(k.lists(&a, ""), [200]);
    let k = k.later(|d| d["access_until"] = json!(1_000_000));
    assert_eq!(k.lists(&a, ""), [401], "its hour is over");
    let refresh = |k: &Kit, t: &Value| k.form("/oauth/token", &[("grant_type", "refresh_token"), ("refresh_token", t["refresh_token"].as_str().unwrap())]);
    let b = refresh(&k, &a);
    assert_eq!(k.lists(&b, ""), [200], "it is renewed");
    let k = k.later(|d| d["refresh_until"] = json!(1_000_000));
    assert_eq!(refresh(&k, &b)["error"], "invalid_grant", "its ninety days are over");
}
/// A page that some other server of this Mac has sent is of another origin.
#[test]
fn another_port_is_another_origin() {
    let k = kit("origin");
    let a = k.pair("Pad");
    assert_eq!(k.lists(&a, &format!("Origin: https://localhost:{}\r\n", k.port)), [200]);
    assert_eq!(k.lists(&a, "Origin: https://localhost:1\r\n"), [403]);
    assert_eq!(k.lists(&a, &format!("Origin: http://localhost:{}\r\n", k.port)), [403]);
}
/// Who has what renews the tokens of a device can end it as well (RFC 7009, 2.1).
#[test]
fn what_renews_a_device_ends_it() {
    let k = kit("revoke");
    let a = k.pair("Pad");
    k.form("/oauth/revoke", &[("token", a["refresh_token"].as_str().unwrap())]);
    assert!(k.r.devices().is_empty() && k.lists(&a, "") == [401]);
}
/// A certificate is made anew before it ends.
#[test]
fn an_old_certificate_is_made_anew() {
    let k = kit("old");
    let was = k.r.fingerprint().to_string();
    let c = k.dir.join("certificate.der");
    assert!(Command::new("/usr/bin/touch").args(["-t", "202401010000"]).arg(&c).status().unwrap().success());
    let k = k.later(|_| {});
    assert_ne!(k.r.fingerprint(), was);
}
/// One address holds a dozen connections at once, and no more.
#[test]
fn one_address_holds_a_dozen_connections() {
    let k = kit("many");
    let mut held: Vec<_> = (0..15)
        .map(|_| {
            let p = Command::new("/usr/bin/openssl")
                .args(["s_client", "-quiet", "-connect", &format!("127.0.0.1:{}", k.port), "-CAfile"]).arg(k.dir.join("certificate.pem"))
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            std::thread::sleep(Duration::from_millis(60));
            p
        })
        .collect();
    let end = Instant::now() + Duration::from_secs(6);
    let mut open = 15;
    while Instant::now() < end && open > 12 {
        std::thread::sleep(Duration::from_millis(50));
        open = held.iter_mut().map(|p| p.try_wait().unwrap().is_none() as usize).sum();
    }
    for p in &mut held {
        drop(p.stdin.take());
        let _ = Command::new("/bin/kill").args(["-TERM", &p.id().to_string()]).stderr(Stdio::null()).status();
        let _ = p.wait();
    }
    assert!((10..=12).contains(&open), "{open} are open");
}
