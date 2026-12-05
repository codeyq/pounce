//! Agents of other machines (mcp-remote), on this Mac alone: pairing, tokens, TLS, limits, and a client that means no good. Every request goes through the curl of
//! the system, which checks the certificate.
mod common;
use common::*;
use pn_mcp::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Kit {
    r: Option<Remote>,
    dir: PathBuf,
    srv: Server,
    port: u16,
}
#[derive(Debug, Clone)]
struct Reply {
    status: u16,
    head: BTreeMap<String, String>,
    body: String,
    err: String,
}
impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {self:?}"))
    }
}
fn cfg(dir: &std::path::Path) -> RemoteConfig {
    RemoteConfig { host: "127.0.0.1".into(), port: 0, names: vec![], dir: dir.into(), http: HttpConfig::default() }
}
fn kit(name: &str) -> Kit {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("remote-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (srv, _) = server(fast());
    let r = Remote::start(&srv, cfg(&dir)).unwrap();
    let port = r.port();
    Kit { r: Some(r), dir, srv, port }
}
impl Kit {
    fn r(&self) -> &Remote {
        self.r.as_ref().unwrap()
    }
    fn base(&self) -> String {
        format!("https://localhost:{}", self.port)
    }
    fn curl(&self, path: &str, args: &[&str], body: Option<&str>) -> Reply {
        let mut c = Command::new("/usr/bin/curl");
        c.args(["-q", "-sS", "-i", "--max-time", "20", "--cacert"]).arg(self.dir.join("certificate.pem")).args(args);
        if body.is_some() {
            c.args(["--data-binary", "@-"]);
        }
        c.arg(format!("{}{path}", self.base())).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut p = c.spawn().unwrap();
        p.stdin.take().unwrap().write_all(body.unwrap_or("").as_bytes()).ok();
        let o = p.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        // (an interim answer)
        let (head, body) = if head.contains(" 100 ") { body.split_once("\r\n\r\n").unwrap_or((body, "")) } else { (head, body) };
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        let h = head.lines().skip(1).filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
        Reply { status, head: h, body: body.into(), err: String::from_utf8_lossy(&o.stderr).into_owned() }
    }
    fn form(&self, path: &str, fields: &[(&str, &str)]) -> Reply {
        let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
        let body = fields.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
        self.curl(path, &["-H", "Content-Type: application/x-www-form-urlencoded"], Some(&body))
    }
    fn call(&self, token: &str, m: &Value) -> Reply {
        let auth = format!("Authorization: Bearer {token}");
        let mut a = vec!["-H", "Content-Type: application/json", "-H", "Accept: application/json, text/event-stream"];
        if !token.is_empty() {
            a.extend(["-H", &auth])
        }
        let (method, ver) = (format!("Mcp-Method: {}", m["method"].as_str().unwrap_or("")), "MCP-Protocol-Version: 2026-07-28");
        a.extend(["-H", &method, "-H", ver]);
        let name = format!("Mcp-Name: {}", m["params"]["name"].as_str().unwrap_or(""));
        if m["params"]["name"].is_string() {
            a.extend(["-H", &name])
        }
        self.curl("/mcp", &a, Some(&m.to_string()))
    }
    /// A device that is paired, as a person does it.
    fn pair(&self, name: &str, scopes: &[&str]) -> Value {
        let d = self.form("/oauth/device", &[("client_name", name), ("scope", &scopes.join(" "))]).json();
        let s: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
        self.r().approve(d["user_code"].as_str().unwrap(), &s).unwrap();
        let t = self.form("/oauth/token", &[("grant_type", DEVICE), ("device_code", d["device_code"].as_str().unwrap())]);
        assert_eq!(t.status, 200, "{t:?}");
        t.json()
    }
}
const DEVICE: &str = "urn:ietf:params:oauth:grant-type:device_code";
fn list() -> Value {
    modern(1, "tools/list", json!({}))
}
fn token(v: &Value) -> &str {
    v["access_token"].as_str().unwrap()
}
/// Nobody gets in without a token, and is told where one is had (RFC 9728, 5.1; MCP authorization).
#[test]
fn without_a_token_nobody_gets_in() {
    let k = kit("none");
    for t in ["", "nonsense", "0123456789abcdef0123456789abcdef"] {
        let r = k.call(t, &list());
        assert_eq!(r.status, 401, "{r:?}");
        let w = &r.head["www-authenticate"];
        assert!(w.starts_with("Bearer ") && w.contains(&format!("resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"", k.base())), "{w}");
        assert_eq!(w.contains("error=\"invalid_token\""), !t.is_empty());
        assert!(!r.body.contains("tools"));
    }
    // not in the address, not as a cookie, not as another kind
    for (path, h) in [("/mcp?access_token=x", "X: y"), ("/mcp", "Cookie: access_token=x"), ("/mcp", "Authorization: Basic eDp5")] {
        assert_eq!(k.curl(path, &["-H", "Content-Type: application/json", "-H", h], Some(&list().to_string())).status, 401);
    }
    assert_eq!(k.curl("/mcp", &["-X", "PUT"], Some("{}")).status, 401);
    assert_eq!(k.curl("/elsewhere", &[], None).status, 404);
    assert_eq!(k.curl("/", &[], None).status, 404);
}
#[test]
fn what_the_server_says_of_itself() {
    let k = kit("meta");
    for p in ["/.well-known/oauth-protected-resource", "/.well-known/oauth-protected-resource/mcp"] {
        let r = k.curl(p, &[], None);
        let v = r.json();
        assert!(r.status == 200 && r.head["content-type"] == "application/json" && r.head["cache-control"] == "no-store");
        assert_eq!((v["resource"].as_str(), v["authorization_servers"][0].as_str()), (Some(format!("{}/mcp", k.base()).as_str()), Some(k.base().as_str())));
        assert_eq!(v["bearer_methods_supported"], json!(["header"]));
    }
    let v = k.curl("/.well-known/oauth-authorization-server", &[], None).json();
    assert_eq!(v["issuer"], k.base());
    for e in ["authorization_endpoint", "token_endpoint", "device_authorization_endpoint", "registration_endpoint", "revocation_endpoint"] {
        assert!(v[e].as_str().unwrap().starts_with(&k.base()), "{e}");
    }
    assert_eq!(v["code_challenge_methods_supported"], json!(["S256"]), "no plain");
    assert!(v["grant_types_supported"].as_array().unwrap().contains(&json!(DEVICE)));
    assert_eq!(v["scopes_supported"], json!(SCOPES));
}
/// A device is paired by the code that it shows and the person types; until then it waits, and asks no oftener than it may.
#[test]
fn a_device_is_paired_by_its_code() {
    let k = kit("pair");
    let d = k.form("/oauth/device", &[("client_name", "Studio <b>"), ("scope", "read edit")]);
    assert_eq!(d.status, 200, "{d:?}");
    let d = d.json();
    let code = d["user_code"].as_str().unwrap();
    assert!(code.len() == 9 && code.chars().all(|c| c == '-' || "BCDFGHJKLMNPQRSTVWXZ".contains(c)) && d["interval"] == 5);
    let q = k.r().requests();
    assert!(q.len() == 1 && q[0].name == "Studio <b>" && q[0].from == "127.0.0.1" && q[0].scopes == ["read", "edit"]);
    assert!(!format!("{q:?}").contains(&code[..4]), "the Mac does not show the code");
    let ask = || k.form("/oauth/token", &[("grant_type", DEVICE), ("device_code", d["device_code"].as_str().unwrap())]);
    assert_eq!(ask().json()["error"], "authorization_pending");
    assert_eq!(ask().json()["error"], "slow_down");
    assert!(k.form("/oauth/token", &[("grant_type", DEVICE), ("device_code", "AAAA")]).json()["error"] == "expired_token");
    // the person types; small letters and spaces are the same code
    assert_eq!(k.r().approve(&code.to_lowercase().replace('-', " "), &["read".into()]).unwrap(), "Studio <b>");
    let t = ask();
    let v = t.json();
    assert_eq!((t.status, &v["token_type"], &v["scope"]), (200, &json!("Bearer"), &json!("read")), "what the person gave, not what was asked for");
    assert_eq!(t.head["cache-control"], "no-store");
    assert_eq!(ask().json()["error"], "expired_token", "once");
    let r = k.call(token(&v), &list());
    assert!(r.status == 200 && r.body.contains("\"tools\""), "{r:?}");
    // it is who it was paired as, whatever it calls itself
    let dv = k.r().devices();
    assert!(dv.len() == 1 && dv[0].name == "remote Studio <b>" && dv[0].scopes == ["read"]);
    assert_eq!(k.srv.clients().iter().filter(|c| c.name.starts_with("remote Studio")).count().min(1), k.srv.clients().len().min(1));
    // nothing that opens anything lies on the disk, and nobody else reads it
    let kept = std::fs::read_to_string(k.dir.join("devices.json")).unwrap();
    assert!(!kept.contains(token(&v)) && !kept.contains(v["refresh_token"].as_str().unwrap()));
    use std::os::unix::fs::PermissionsExt;
    for f in ["devices.json", "key.der"] {
        assert_eq!(std::fs::metadata(k.dir.join(f)).unwrap().permissions().mode() & 0o777, 0o600, "{f}");
    }
    // refused
    let d = k.form("/oauth/device", &[("client_name", "Other")]).json();
    assert!(k.r().refuse(&k.r().requests()[0].id));
    assert_eq!(k.form("/oauth/token", &[("grant_type", DEVICE), ("device_code", d["device_code"].as_str().unwrap())]).json()["error"], "access_denied");
    assert_eq!(k.form("/oauth/device", &[("scope", "everything")]).json()["error"], "invalid_scope");
    assert_eq!(k.form("/oauth/device", &[("resource", "https://elsewhere.example/mcp")]).json()["error"], "invalid_target");
}
/// Codes are not guessed: after a few that fit nothing all that wait are forgotten.
#[test]
fn codes_are_not_guessed() {
    let k = kit("guess");
    let d = k.form("/oauth/device", &[("client_name", "A")]).json();
    for i in 0..5 {
        let e = k.r().approve("BBBB-BBBB", &["read".into()]).unwrap_err().to_string();
        assert!(e.contains("no device"), "{e}");
        assert_eq!(e.contains("forgotten"), i == 4, "{e}");
    }
    assert!(k.r().requests().is_empty());
    assert!(k.r().approve(d["user_code"].as_str().unwrap(), &["read".into()]).is_err(), "also the right one");
    assert!(k.r().approve("", &["read".into()]).is_err());
    assert!(k.r().approve("X", &["all".into()]).is_err() && k.r().approve("X", &[]).is_err());
}
/// A token is renewed; one that comes twice was stolen, and nobody has it any more. A device can end itself, and the person can.
#[test]
fn tokens_are_renewed_and_end() {
    let k = kit("tokens");
    let a = k.pair("A", &["read", "edit"]);
    let refresh = |t: &str| k.form("/oauth/token", &[("grant_type", "refresh_token"), ("refresh_token", t)]);
    let b = refresh(a["refresh_token"].as_str().unwrap()).json();
    assert!(token(&b) != token(&a) && b["scope"] == "read edit");
    assert_eq!(k.call(token(&a), &list()).status, 401, "the old one is over");
    assert_eq!(k.call(token(&b), &list()).status, 200);
    let again = refresh(a["refresh_token"].as_str().unwrap());
    assert_eq!((again.status, again.json()["error"].as_str()), (400, Some("invalid_grant")));
    assert_eq!(k.call(token(&b), &list()).status, 401, "nor the thief nor the owner");
    assert!(k.r().devices().is_empty());
    assert_eq!(refresh(b["refresh_token"].as_str().unwrap()).status, 400);
    // what a device has open ends with it, whoever ends it
    let stream = |t: &str| {
        let mut p = Command::new("/usr/bin/curl")
            .args(["-q", "-sS", "-N", "--max-time", "30", "--cacert"]).arg(k.dir.join("certificate.pem"))
            .args(["-H", "Content-Type: application/json", "-H", "Accept: text/event-stream, application/json", "-H", &format!("Authorization: Bearer {t}"), "-H", "MCP-Protocol-Version: 2026-07-28", "-H", "Mcp-Method: subscriptions/listen"])
            .args(["--data-binary", &modern(7, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}})).to_string(), &format!("{}/mcp", k.base())])
            .stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(800));
        assert!(p.try_wait().unwrap().is_none(), "it stays open");
        p
    };
    let ends = |mut p: std::process::Child| {
        let t = Instant::now();
        p.wait().unwrap();
        assert!(t.elapsed() < Duration::from_secs(10), "its stream ended: {:?}", t.elapsed())
    };
    // ended by the device
    let c = k.pair("C", &["read"]);
    let p = stream(token(&c));
    assert_eq!(k.form("/oauth/revoke", &[("token", "unknown")]).status, 200);
    assert_eq!(k.call(token(&c), &list()).status, 200);
    k.form("/oauth/revoke", &[("token", token(&c))]);
    ends(p);
    assert_eq!(k.call(token(&c), &list()).status, 401);
    // by the person
    let d = k.pair("D", &["read"]);
    let p = stream(token(&d));
    let id = k.r().devices()[0].id.clone();
    assert!(k.r().forget(&id) && !k.r().forget(&id));
    ends(p);
    assert_eq!(k.call(token(&d), &list()).status, 401);
}
fn sha(s: &str) -> String {
    let mut p = Command::new("/usr/bin/openssl").args(["dgst", "-sha256", "-binary"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    p.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    let b = p.wait_with_output().unwrap().stdout;
    pn_base::base64_encode(&b).trim_end_matches('=').replace('+', "-").replace('/', "_")
}
/// A program with a browser: registration, the code of the page, PKCE, once; nothing is sent to an address that was not registered.
#[test]
fn a_program_with_a_browser() {
    let k = kit("browser");
    let reg = |v: Value| k.curl("/oauth/register", &["-H", "Content-Type: application/json"], Some(&v.to_string()));
    for bad in [json!({"redirect_uris": ["http://example.com/cb"]}), json!({"redirect_uris": ["javascript:alert(1)"]})] {
        assert_eq!(reg(bad).json()["error"], "invalid_redirect_uri");
    }
    let c = reg(json!({"client_name": "Writer", "redirect_uris": ["http://127.0.0.1:7777/cb"]}));
    assert_eq!(c.status, 201);
    let id = c.json()["client_id"].as_str().unwrap().to_string();
    let verifier = "v".repeat(50);
    let challenge = sha(&verifier);
    let go = |id: &str, redirect: &str, method: &str| k.curl(&format!("/oauth/authorize?response_type=code&client_id={id}&redirect_uri={redirect}&code_challenge={challenge}&code_challenge_method={method}&state=s%26t&scope=read"), &[], None);
    let uri = "http%3A%2F%2F127.0.0.1%3A9999%2Fcb";
    // a name that this server did not give, an address that is not the program's: a page, and no way back
    for (i, u) in [("forged.AAAA", uri), (&id[..id.len() - 1], uri), (&id, "https%3A%2F%2Fevil.example%2Fcb"), (&id, "http%3A%2F%2F127.0.0.1%3A9999%2Fother")] {
        let r = go(i, u, "S256");
        assert!(r.status == 400 && !r.head.contains_key("location"), "{r:?}");
    }
    let r = go(&id, uri, "plain");
    assert!(r.status == 302 && r.head["location"].starts_with("http://127.0.0.1:9999/cb?error=invalid_request") && r.head["location"].contains("state=s%26t"), "{r:?}");
    let page = go(&id, uri, "S256");
    assert!(page.status == 200 && page.head["content-security-policy"].contains("frame-ancestors 'none'"), "{page:?}");
    let code = page.body.split("<b>").nth(1).unwrap()[..9].to_string();
    let wait = page.head["refresh"].split("url=").nth(1).unwrap().trim_start_matches(&k.base()).to_string();
    assert_eq!(k.curl(&wait, &[], None).status, 200, "it waits");
    k.r().approve(&code, &["read".into()]).unwrap();
    let back = k.curl(&wait, &[], None);
    let to = back.head["location"].clone();
    assert!(back.status == 302 && to.starts_with("http://127.0.0.1:9999/cb?code=") && to.contains("&iss=https"), "{to}");
    let grant = to.split("code=").nth(1).unwrap().split('&').next().unwrap().to_string();
    let redeem = |code: &str, v: &str, u: &str| k.form("/oauth/token", &[("grant_type", "authorization_code"), ("code", code), ("client_id", &id), ("redirect_uri", u), ("code_verifier", v)]);
    let t = redeem(&grant, &verifier, "http://127.0.0.1:9999/cb");
    assert_eq!(t.status, 200, "{t:?}");
    assert_eq!(k.call(token(&t.json()), &list()).status, 200);
    assert_eq!(redeem(&grant, &verifier, "http://127.0.0.1:9999/cb").json()["error"], "invalid_grant", "once");
    // without the proof the code is worth nothing, and is gone
    let page = go(&id, uri, "S256");
    let code = page.body.split("<b>").nth(1).unwrap()[..9].to_string();
    let wait = page.head["refresh"].split("url=").nth(1).unwrap().trim_start_matches(&k.base()).to_string();
    k.r().approve(&code, &["read".into()]).unwrap();
    let grant = k.curl(&wait, &[], None).head["location"].split("code=").nth(1).unwrap().split('&').next().unwrap().to_string();
    assert_eq!(redeem(&grant, &"w".repeat(50), "http://127.0.0.1:9999/cb").json()["error"], "invalid_grant");
    assert_eq!(redeem(&grant, &verifier, "http://127.0.0.1:9999/cb").json()["error"], "invalid_grant");
    // a name with markup is text
    let c = reg(json!({"client_name": "<script>x</script>", "redirect_uris": ["http://127.0.0.1/cb"]})).json();
    let page = k.curl(&format!("/oauth/authorize?response_type=code&client_id={}&redirect_uri=http%3A%2F%2F127.0.0.1%2Fcb&code_challenge={challenge}&code_challenge_method=S256", c["client_id"].as_str().unwrap()), &[], None);
    assert!(page.body.contains("&lt;script&gt;") && !page.body.contains("<script>"), "{}", page.body);
}
/// One who means no good: another host or origin, requests without end, guessed tokens, pairings without end, bodies without end, no TLS or an old one, handshakes
/// that do not end, connections without end. Others go on.
#[test]
fn a_hostile_client() {
    let k = kit("hostile");
    let good = k.pair("Good", &["read"]);
    let auth = format!("Authorization: Bearer {}", token(&good));
    let post = |more: &[&str]| {
        let mut a = vec!["-H", "Content-Type: application/json", "-H", "Accept: application/json", "-H", &auth, "-H", "MCP-Protocol-Version: 2026-07-28", "-H", "Mcp-Method: tools/list"];
        a.extend(more);
        k.curl("/mcp", &a, Some(&list().to_string())).status
    };
    assert_eq!(post(&[]), 200);
    assert_eq!(post(&["-H", "Host: evil.example"]), 403);
    assert_eq!(post(&["-H", "Origin: https://evil.example"]), 403);
    assert_eq!(post(&["-H", "Origin: null"]), 403);
    assert_eq!(post(&["-H", &format!("Origin: {}", k.base())]), 200);
    // no certificate that is trusted, an old TLS, none
    let ca = k.dir.join("certificate.pem");
    let raw = |args: &[&str]| Command::new("/usr/bin/curl").args(["-q", "-sS", "--max-time", "5"]).args(args).arg(format!("{}/mcp", k.base())).output().unwrap().status.success();
    assert!(!raw(&[]) && !raw(&["--cacert", &ca.to_string_lossy(), "--tls-max", "1.2"]));
    let mut s = TcpStream::connect(("127.0.0.1", k.port)).unwrap();
    s.write_all(format!("POST /mcp HTTP/1.1\r\nHost: localhost:{}\r\n{auth}\r\nContent-Length: 2\r\n\r\n{{}}", k.port).as_bytes()).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut b = vec![];
    let _ = s.read_to_end(&mut b);
    assert!(!b.starts_with(b"HTTP/"), "without TLS nobody answers");
    // a body without end, or of nobody knows what length
    let big = "x".repeat(40_000);
    assert_eq!(k.curl("/oauth/token", &["-H", "Content-Type: application/x-www-form-urlencoded"], Some(&big)).status, 413);
    assert_eq!(k.curl("/oauth/token", &["-H", "Transfer-Encoding: chunked", "-H", "Content-Type: application/x-www-form-urlencoded"], Some("a=b")).status, 411);
    assert_eq!(k.curl("/oauth/token", &["-H", "Content-Type: application/json"], Some("{}")).status, 400);
    assert_eq!(k.curl("/oauth/token", &["-H", "Content-Type: application/x-www-form-urlencoded"], Some("grant_type=refresh_token&grant_type=password")).status, 400);
    assert_eq!(k.form("/oauth/token", &[("grant_type", "password"), ("username", "a"), ("password", "b")]).json()["error"], "unsupported_grant_type");
    // handshakes that never end are let go of
    let mut held: Vec<TcpStream> = (0..20).map(|_| TcpStream::connect(("127.0.0.1", k.port)).unwrap()).collect();
    assert_eq!(post(&[]), 200, "others go on");
    let t = Instant::now();
    let mut closed = 0;
    for h in &mut held {
        h.set_read_timeout(Some(Duration::from_secs(20).saturating_sub(t.elapsed()).max(Duration::from_millis(50)))).unwrap();
        let mut x = [0u8; 16];
        closed += matches!(h.read(&mut x), Ok(0) | Err(_)) as usize;
    }
    assert!(t.elapsed() < Duration::from_secs(19) && closed == 20, "{closed} in {:?}", t.elapsed());
}
#[test]
fn who_asks_too_often_waits() {
    let k = kit("often");
    // pairings without end
    let mut codes = vec![];
    for _ in 0..8 {
        codes.push(k.form("/oauth/device", &[("client_name", "Spam")]).status)
    }
    assert!(codes[..5].iter().all(|c| *c == 200) && codes[5..].iter().all(|c| *c == 429), "{codes:?}");
    assert_eq!(k.r().requests().len(), 5);
    // the person does not want them: that is no reason to begin again at once
    for q in k.r().requests() {
        assert!(k.r().refuse(&q.id));
    }
    let again = k.form("/oauth/device", &[("client_name", "Spam")]);
    assert!(again.status == 429 && again.head["retry-after"].parse::<u64>().unwrap() > 60, "{again:?}");
    // guessed tokens
    let mut first = None;
    for i in 0..40 {
        let r = k.call(&format!("{i:064x}"), &list());
        if r.status == 429 {
            assert!(r.head["retry-after"].parse::<u64>().unwrap() >= 30, "{r:?}");
            first = Some(i);
            break;
        }
        assert_eq!(r.status, 401);
    }
    assert!(first.is_some_and(|i| i <= 25), "{first:?}");
    // and then nothing from there is answered for a while, not even with a good one (its person waits too, the Mac does not)
    assert_eq!(k.call("", &list()).status, 429);
    assert_eq!(k.curl("/.well-known/oauth-protected-resource", &[], None).status, 429);
}
/// A device that is paired has its measure too.
#[test]
fn a_paired_device_has_its_measure() {
    let k = kit("measure");
    let t = k.pair("Busy", &["read"]);
    let mut p: Vec<String> = vec![];
    for _ in 0..150 {
        p.extend(["-H".into(), "X: y".into(), format!("{}/mcp", k.base())]);
    }
    let urls: Vec<String> = (0..260).map(|_| format!("{}/mcp", k.base())).collect();
    let o = Command::new("/usr/bin/curl")
        .args(["-q", "-s", "-o", "/dev/null", "-w", "%{http_code}\n", "--max-time", "30", "--cacert"]).arg(k.dir.join("certificate.pem"))
        .args(["-H", "Content-Type: application/json", "-H", &format!("Authorization: Bearer {}", token(&t)), "--data-binary", "{}"])
        .args(&urls).output().unwrap();
    let codes = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(codes.lines().filter(|c| *c == "429").count() > 20, "{codes}");
    assert!(codes.lines().take(40).all(|c| c != "429"), "{codes}");
}
/// A session is of the device that began it.
#[test]
fn a_session_is_of_whoever_began_it() {
    let k = kit("session");
    let (a, b) = (k.pair("A", &["read"]), k.pair("B", &["read"]));
    let go = |t: &str, sid: &str, m: Value| {
        let (auth, s) = (format!("Authorization: Bearer {t}"), format!("MCP-Session-Id: {sid}"));
        let mut x = vec!["-H", "Content-Type: application/json", "-H", "Accept: application/json, text/event-stream", "-H", &auth, "-H", "MCP-Protocol-Version: 2025-06-18"];
        if !sid.is_empty() {
            x.extend(["-H", &s])
        }
        k.curl("/mcp", &x, Some(&m.to_string()))
    };
    let i = go(token(&a), "", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "the person", "version": "1"}}}));
    assert_eq!(i.status, 200, "{i:?}");
    let sid = i.head["mcp-session-id"].clone();
    go(token(&a), &sid, json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let l = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    assert_eq!(go(token(&a), &sid, l.clone()).status, 200);
    assert_eq!(go(token(&b), &sid, l).status, 404);
    assert!(k.srv.clients().iter().any(|c| c.name == "remote A") && !k.srv.clients().iter().any(|c| c.name == "the person"), "{:?}", k.srv.clients());
}
/// Paired devices stay paired; the certificate stays the same; a file of a newer version is left alone. Off is off.
#[test]
fn off_and_on_again() {
    let mut k = kit("again");
    let t = k.pair("A", &["read"]);
    let print = k.r().fingerprint().to_string();
    let port = k.port;
    k.r = None;
    let end = Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(("127.0.0.1", port)).is_ok() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50))
    }
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the port is closed");
    let r = Remote::start(&k.srv, cfg(&k.dir)).unwrap();
    assert_eq!(r.fingerprint(), print);
    k.port = r.port();
    k.r = Some(r);
    assert_eq!(k.call(token(&t), &list()).status, 200);
    k.r = None;
    std::fs::write(k.dir.join("devices.json"), r#"{"version": 9, "devices": []}"#).unwrap();
    assert!(Remote::start(&k.srv, cfg(&k.dir)).is_err());
    assert!(std::fs::read_to_string(k.dir.join("devices.json")).unwrap().contains("9"));
    // the names of the Mac are another: another certificate
    std::fs::remove_file(k.dir.join("devices.json")).unwrap();
    let r = Remote::start(&k.srv, RemoteConfig { names: vec!["studio.local".into()], ..cfg(&k.dir) }).unwrap();
    assert!(r.fingerprint() != print && r.url().starts_with("https://studio.local:"));
}
