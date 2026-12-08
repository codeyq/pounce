//! Agents of other machines (mcp-remote): the same endpoint over TLS 1.3, with tokens that a person gave.
//!
//! What is where: protected resource metadata (RFC 9728) and authorization server metadata (RFC 8414) under `/.well-known`; registration (RFC 7591), the device
//! grant (RFC 8628), the authorization code with PKCE S256 (RFC 7636, OAuth 2.1), refresh with rotation, revocation (RFC 7009) under `/oauth`. A device is paired
//! by its code: the device shows it, the person types it at the Mac. Nothing is given without that, and the Mac never shows the code itself. Tokens are kept as
//! their digests. Whoever asks too often waits; whoever guesses is shut out for a while.

use crate::http::{HttpConfig, Shared};
use crate::server::Server;
use crate::util::{b64url, b64url_strict, ct_eq, hex, hmac_sha256, random, sha256};
use parking_lot::Mutex;
use pn_base::sys::tls;
use pn_base::{Context, Result, ensure, logi, logw};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What a device may be given.
pub const SCOPES: [&str; 5] = ["read", "edit", "render", "files", "delete"];
const ACCESS: u64 = 3600;
const REFRESH: u64 = 90 * 86400;
/// How long a pairing waits for the person.
const PAIRING: Duration = Duration::from_secs(300);
/// How often a device asks whether it is paired, seconds (RFC 8628, 3.5).
const INTERVAL: u64 = 5;
const MOST_PENDING: usize = 20;
const MOST_DEVICES: usize = 32;
/// Wrong codes that may be typed until every pairing is forgotten.
const GUESSES: u32 = 5;
/// Names of paired devices begin so.
pub(crate) const DEVICE_NAME: &str = "remote ";
/// Letters of a code (RFC 8628, 6.1: no vowels, so no words).
const LETTERS: &[u8; 20] = b"BCDFGHJKLMNPQRSTVWXZ";

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn digest(s: &str) -> String {
    hex(&sha256(s.as_bytes()))
}
// ------------------------------------------------------------------ what is kept
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub from: String,
    pub scopes: Vec<String>,
    pub paired: u64,
    pub used: u64,
    access: String,
    access_until: u64,
    refresh: String,
    refresh_until: u64,
    /// All refresh tokens before this one: whoever comes with one of them has stolen it, or it was stolen from them (OAuth 2.1, 4.3.1).
    before: Vec<String>,
}
/// Refresh tokens of a device that are remembered: more than ninety days of renewals every hour.
const BEFORE: usize = 2400;
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    version: u32,
    /// Signs the names that clients get (hex).
    secret: String,
    devices: Vec<Device>,
}
/// A pairing that waits for the person.
#[derive(Clone, Debug)]
pub struct Request {
    pub id: String,
    pub name: String,
    pub from: String,
    pub scopes: Vec<String>,
    pub seconds_left: u64,
    /// The host that the key to this Mac is sent to, where that is another one than the device that asks.
    pub to: String,
}
struct Pending {
    id: String,
    name: String,
    from: IpAddr,
    scopes: Vec<String>,
    /// What the device shows.
    code: String,
    made: Instant,
    /// What the device asks with.
    device: String,
    asked: Option<Instant>,
    /// Too soon: it has to wait longer each time.
    slower: u64,
    state: State,
    /// Of the authorization code: where to, with what, and what proves who began it.
    way: Option<Way>,
}
#[derive(Clone)]
struct Way {
    client: String,
    redirect: String,
    state: String,
    challenge: String,
    /// What is exchanged, once.
    code: String,
}
impl Way {
    /// The host that the key is sent to; empty: a program on the machine that asks.
    fn to(&self) -> String {
        let (at, host) = place(&self.redirect);
        if own_machine(host) { String::new() } else { at.into() }
    }
    /// What a person is told of it, on the page that shows the code.
    fn says(&self) -> String {
        match self.to() {
            t if t.is_empty() => "The key to the Mac goes to a program on the machine that shows this page.".into(),
            t => format!("The key to the Mac goes to <strong>{}</strong>. Type the code only if you know this address and want it to work on your Mac.", plain(&t)),
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum State {
    Waits,
    Yes,
    No,
}
pub(crate) enum Verdict {
    Yes(String),
    /// Why ("invalid_token"; empty: there was none).
    No(&'static str),
    Later(u64),
}
pub(crate) struct Answer {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub mime: &'static str,
    pub body: String,
}
impl Answer {
    fn json(status: u16, v: Value) -> Answer {
        Answer { status, headers: vec![("Cache-Control", "no-store".into())], mime: "application/json", body: v.to_string() }
    }
    fn error(status: u16, code: &str, words: &str) -> Answer {
        Answer::json(status, json!({"error": code, "error_description": words}))
    }
    fn page(status: u16, title: &str, text: &str, more: Vec<(&'static str, String)>) -> Answer {
        let mut headers = vec![("Cache-Control", "no-store".into()), ("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'".into()), ("Referrer-Policy", "no-referrer".into()), ("X-Content-Type-Options", "nosniff".into())];
        headers.extend(more);
        let body = format!("<!doctype html><meta charset=utf-8><title>Pounce</title><style>body{{font:16px system-ui;max-width:32em;margin:15vh auto;padding:0 1em}}b{{font:28px ui-monospace,monospace}}</style><h1>{}</h1><p>{text}", plain(title));
        Answer { status, headers, mime: "text/html; charset=utf-8", body }
    }
}
fn plain(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// So many at once, so many a second.
struct Bucket {
    left: f64,
    at: Instant,
}
impl Bucket {
    fn take(&mut self, most: f64, per_second: f64) -> Result<(), u64> {
        let t = Instant::now();
        self.left = (self.left + (t - self.at).as_secs_f64() * per_second).min(most);
        self.at = t;
        if self.left >= 1.0 {
            self.left -= 1.0;
            return Ok(());
        }
        Err(((1.0 - self.left) / per_second).ceil().max(1.0) as u64)
    }
}
struct Limits {
    /// Requests of an address, with or without a token.
    all: HashMap<IpAddr, Bucket>,
    /// Requests of an address that nobody vouches for.
    unknown: HashMap<IpAddr, Bucket>,
    /// Of a device.
    device: HashMap<String, Bucket>,
    pairing: HashMap<IpAddr, Bucket>,
    /// Shut out until then.
    out: HashMap<IpAddr, Instant>,
}
/// Addresses that are remembered.
const ADDRESSES: usize = 4096;
fn bucket<K: std::hash::Hash + Eq + Clone>(m: &mut HashMap<K, Bucket>, k: &K, most: f64) -> Bucket {
    if m.len() >= ADDRESSES {
        // (those that asked nothing for a while are as new)
        m.retain(|_, b| b.at.elapsed() < Duration::from_secs(60));
        if m.len() >= ADDRESSES {
            m.clear()
        }
    }
    m.remove(k).unwrap_or(Bucket { left: most, at: Instant::now() })
}
pub(crate) struct Gate {
    base: String,
    hosts: Vec<String>,
    dir: PathBuf,
    kept: Mutex<Kept>,
    pending: Mutex<Vec<Pending>>,
    guesses: Mutex<u32>,
    limits: Mutex<Limits>,
    told: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// What ends all that a device has open.
    over: std::sync::OnceLock<Box<dyn Fn(&str) + Send + Sync>>,
    path: String,
}
impl Gate {
    fn load(dir: PathBuf, base: String, hosts: Vec<String>, path: String) -> Result<Gate> {
        let f = dir.join("devices.json");
        let mut kept: Kept = match std::fs::read(&f) {
            Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", f.display()))?,
            Err(_) => Kept::default(),
        };
        ensure!(kept.version <= 1, "{} was made by a newer Pounce", f.display());
        kept.version = 1;
        if kept.secret.len() != 64 {
            kept.secret = hex(&random::<32>())
        }
        let g = Gate {
            base,
            hosts,
            dir,
            kept: Mutex::new(kept),
            pending: Mutex::default(),
            guesses: Mutex::new(0),
            limits: Mutex::new(Limits { all: HashMap::new(), unknown: HashMap::new(), device: HashMap::new(), pairing: HashMap::new(), out: HashMap::new() }),
            told: Mutex::new(None),
            over: Default::default(),
            path,
        };
        g.store();
        Ok(g)
    }
    fn store(&self) {
        let b = serde_json::to_vec_pretty(&*self.kept.lock()).unwrap_or_default();
        if let Err(e) = private(&self.dir.join("devices.json"), &b) {
            logw!("mcp", "paired devices cannot be kept: {e:#}")
        }
    }
    fn end_of(&self, name: &str) {
        if let Some(f) = self.over.get() {
            f(name)
        }
    }
    fn changed(&self) {
        let f = self.told.lock().clone();
        if let Some(f) = f {
            f()
        }
    }
    fn key(&self) -> [u8; 32] {
        let k = self.kept.lock().secret.clone();
        let mut b = [0u8; 32];
        for (i, x) in b.iter_mut().enumerate() {
            *x = u8::from_str_radix(k.get(2 * i..2 * i + 2).unwrap_or("0"), 16).unwrap_or(0)
        }
        b
    }
    pub fn is_host(&self, h: &str) -> bool {
        self.hosts.iter().any(|x| x.eq_ignore_ascii_case(h))
    }
    /// Pages of other sites carry their own origin.
    pub fn is_origin(&self, o: &str) -> bool {
        o.strip_prefix("https://").is_some_and(|h| self.is_host(h))
    }
    pub fn metadata_url(&self) -> String {
        format!("{}/.well-known/oauth-protected-resource{}", self.base, self.path)
    }
    /// How long somebody has to wait.
    pub fn too_often(&self, from: IpAddr) -> Option<u64> {
        let mut l = self.limits.lock();
        let t = Instant::now();
        l.out.retain(|_, u| *u > t);
        if let Some(u) = l.out.get(&from) {
            return Some((*u - t).as_secs() + 1);
        }
        let mut b = bucket(&mut l.all, &from, 60.0);
        let r = b.take(60.0, 30.0);
        l.all.insert(from, b);
        r.err()
    }
    /// Somebody without a (valid) token.
    fn stranger(&self, from: IpAddr) -> Option<u64> {
        let mut l = self.limits.lock();
        let mut b = bucket(&mut l.unknown, &from, 20.0);
        let r = b.take(20.0, 0.5);
        l.unknown.insert(from, b);
        if let Err(w) = r {
            // who goes on all the same is not answered for a while
            let t = Instant::now() + Duration::from_secs(60);
            if l.out.len() < ADDRESSES {
                l.out.insert(from, t);
            }
            return Some(w.max(60));
        }
        None
    }
    pub fn admit(&self, token: &str, from: IpAddr) -> Verdict {
        if token.is_empty() {
            return self.stranger(from).map_or(Verdict::No(""), Verdict::Later);
        }
        let d = digest(token);
        let t = now();
        let found = {
            let mut k = self.kept.lock();
            // (every one is compared, and with the digest: how long it takes says nothing)
            let mut hit = None;
            for x in k.devices.iter_mut() {
                if ct_eq(x.access.as_bytes(), d.as_bytes()) && x.access_until > t {
                    x.used = t;
                    hit = Some((x.id.clone(), x.name.clone()))
                }
            }
            hit
        };
        let Some((id, name)) = found else {
            return self.stranger(from).map_or(Verdict::No("invalid_token"), Verdict::Later);
        };
        let mut l = self.limits.lock();
        let mut b = bucket(&mut l.device, &id, 120.0);
        let r = b.take(120.0, 20.0);
        l.device.insert(id, b);
        match r {
            Ok(()) => Verdict::Yes(name),
            Err(w) => Verdict::Later(w),
        }
    }
    // -------------------------------------------------------------- pairing
    fn settle(&self) {
        self.pending.lock().retain(|p| p.made.elapsed() < PAIRING + Duration::from_secs(60) && !(p.state == State::Waits && p.made.elapsed() >= PAIRING));
    }
    fn begin(&self, name: &str, scopes: &str, from: IpAddr, way: Option<Way>) -> Result<(String, String, String), Answer> {
        self.settle();
        // (it is what the person reads before they type the code)
        let name = pn_base::plain::name(name, 40);
        let name = if name.is_empty() { "Agent".to_string() } else { name };
        let asked: Vec<String> = scopes.split_whitespace().map(str::to_string).collect();
        if let Some(x) = asked.iter().find(|s| !SCOPES.contains(&s.as_str())) {
            return Err(Answer::error(400, "invalid_scope", &format!("{x} is none of {}", SCOPES.join(", "))));
        }
        let scopes = if asked.is_empty() { vec!["read".into(), "edit".into()] } else { asked };
        {
            let mut l = self.limits.lock();
            let mut b = bucket(&mut l.pairing, &from, 5.0);
            let r = b.take(5.0, 5.0 / 3600.0);
            l.pairing.insert(from, b);
            if let Err(w) = r {
                let mut a = Answer::error(429, "slow_down", "too many pairings were begun from this address");
                a.headers.push(("Retry-After", w.to_string()));
                return Err(a);
            }
        }
        let mut p = self.pending.lock();
        // (more than one address may begin in an hour: it does not keep the others from being paired, nor do a few that each begin as many as they may: the one that has most
        // of those that wait gives its oldest)
        if p.iter().filter(|x| x.state == State::Waits).count() >= MOST_PENDING {
            let n = |ip: IpAddr| p.iter().filter(|x| x.state == State::Waits && x.from == ip).count();
            let most = p.iter().filter(|x| x.state == State::Waits).map(|x| n(x.from)).max().unwrap_or(0);
            let oldest = p.iter().enumerate().filter(|(_, x)| x.state == State::Waits && n(x.from) == most && most > n(from) + 1).min_by_key(|(_, x)| x.made).map(|x| x.0);
            let Some(i) = oldest else { return Err(Answer::error(429, "slow_down", "too many pairings wait for the person")) };
            p.remove(i);
        }
        let code: String = {
            let mut out = String::new();
            while out.len() < 8 {
                // (without favour for some letters)
                let x = random::<1>()[0];
                if x < 240 {
                    out.push(LETTERS[x as usize % 20] as char)
                }
            }
            format!("{}-{}", &out[..4], &out[4..])
        };
        let (id, device) = (hex(&random::<8>()), b64url(&random::<32>()));
        p.push(Pending { id: id.clone(), name, from, scopes, code: code.clone(), made: Instant::now(), device: device.clone(), asked: None, slower: INTERVAL, state: State::Waits, way });
        drop(p);
        self.changed();
        Ok((id, device, code))
    }
    /// What the person typed, and what it may do. None of those that wait has this code: an error, and after a few all of them are forgotten.
    fn approve(&self, code: &str, scopes: &[String]) -> Result<String> {
        self.settle();
        let typed: String = code.chars().filter(|c| c.is_ascii_alphabetic()).flat_map(char::to_uppercase).collect();
        for s in scopes {
            ensure!(SCOPES.contains(&s.as_str()), "'{s}' is no scope; there are {}", SCOPES.join(", "))
        }
        ensure!(!scopes.is_empty(), "a device that may do nothing is not paired");
        ensure!(self.kept.lock().devices.len() < MOST_DEVICES, "{MOST_DEVICES} devices are paired: remove one first");
        let mut p = self.pending.lock();
        ensure!(p.iter().any(|x| x.state == State::Waits), "no device waits to be paired");
        let mut hit = None;
        for (i, x) in p.iter().enumerate() {
            let c: String = x.code.chars().filter(|c| *c != '-').collect();
            if x.state == State::Waits && ct_eq(c.as_bytes(), typed.as_bytes()) {
                hit = Some(i)
            }
        }
        let Some(i) = hit else {
            let mut g = self.guesses.lock();
            *g += 1;
            let gone = *g >= GUESSES;
            if gone {
                *g = 0;
                p.retain(|x| x.state != State::Waits)
            }
            drop((p, g));
            self.changed();
            pn_base::bail!("no device that waits shows this code{}", if gone { "; all of them were forgotten and have to ask again" } else { "" })
        };
        *self.guesses.lock() = 0;
        p[i].state = State::Yes;
        p[i].scopes = scopes.to_vec();
        let name = p[i].name.clone();
        drop(p);
        self.changed();
        Ok(name)
    }
    fn refuse(&self, id: &str) -> bool {
        let mut p = self.pending.lock();
        let Some(x) = p.iter_mut().find(|x| x.id == id && x.state == State::Waits) else { return false };
        x.state = State::No;
        drop(p);
        self.changed();
        true
    }
    /// The tokens of a device that was just paired, or that has a new one.
    fn give(&self, p: &Pending) -> Value {
        let (access, refresh) = (b64url(&random::<32>()), b64url(&random::<32>()));
        let t = now();
        {
            let mut k = self.kept.lock();
            let mut name = format!("remote {}", p.name);
            for n in 2.. {
                if !k.devices.iter().any(|d| d.name == name) {
                    break;
                }
                name = format!("remote {} {n}", p.name)
            }
            k.devices.push(Device {
                id: hex(&random::<8>()),
                name,
                from: p.from.to_string(),
                scopes: p.scopes.clone(),
                paired: t,
                used: t,
                access: digest(&access),
                access_until: t + ACCESS,
                refresh: digest(&refresh),
                refresh_until: t + REFRESH,
                before: vec![],
            })
        }
        self.store();
        self.changed();
        json!({"access_token": access, "token_type": "Bearer", "expires_in": ACCESS, "refresh_token": refresh, "scope": p.scopes.join(" ")})
    }
    // -------------------------------------------------------------- endpoints
    pub fn answer(&self, method: &str, path: &str, query: &str, mime: &str, body: &[u8], from: IpAddr) -> Answer {
        if let Some(w) = self.stranger(from) {
            let mut a = Answer::error(429, "slow_down", "too many requests without a token");
            a.headers.push(("Retry-After", w.to_string()));
            return a;
        }
        match (method, path) {
            ("GET", p) if p == "/.well-known/oauth-protected-resource" || p == format!("/.well-known/oauth-protected-resource{}", self.path) => Answer::json(
                200,
                json!({"resource": format!("{}{}", self.base, self.path), "authorization_servers": [self.base], "bearer_methods_supported": ["header"], "scopes_supported": SCOPES, "resource_name": "Pounce"}),
            ),
            ("GET", "/.well-known/oauth-authorization-server") => Answer::json(
                200,
                json!({
                    "issuer": self.base, "authorization_endpoint": format!("{}/oauth/authorize", self.base), "token_endpoint": format!("{}/oauth/token", self.base),
                    "device_authorization_endpoint": format!("{}/oauth/device", self.base), "registration_endpoint": format!("{}/oauth/register", self.base), "revocation_endpoint": format!("{}/oauth/revoke", self.base),
                    "response_types_supported": ["code"], "grant_types_supported": ["authorization_code", "refresh_token", DEVICE], "code_challenge_methods_supported": ["S256"],
                    "token_endpoint_auth_methods_supported": ["none"], "revocation_endpoint_auth_methods_supported": ["none"], "scopes_supported": SCOPES, "authorization_response_iss_parameter_supported": true
                }),
            ),
            ("POST", "/oauth/register") => self.register(mime, body),
            ("POST", "/oauth/device") => match form(mime, body) {
                Ok(f) => self.device(&f, from),
                Err(a) => a,
            },
            ("POST", "/oauth/token") => match form(mime, body) {
                Ok(f) => self.token(&f),
                Err(a) => a,
            },
            ("POST", "/oauth/revoke") => match form(mime, body) {
                Ok(f) => self.revoke(&f),
                Err(a) => a,
            },
            ("GET", "/oauth/authorize") => match pairs(query.as_bytes()) {
                Some(q) => self.authorize(&q, from),
                None => Answer::page(400, "Not understood", "The link is damaged.", vec![]),
            },
            ("GET", "/oauth/wait") => self.wait(query),
            _ => Answer { status: 404, headers: vec![], mime: "", body: String::new() },
        }
    }
    /// The name of a client says itself what it is: nothing is kept of clients that were never paired.
    fn register(&self, mime: &str, body: &[u8]) -> Answer {
        if !mime.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json") {
            return Answer::error(400, "invalid_client_metadata", "application/json is expected");
        }
        let Ok(v) = serde_json::from_slice::<Value>(body) else { return Answer::error(400, "invalid_client_metadata", "this is no JSON") };
        let name: String = pn_base::plain::name(v["client_name"].as_str().unwrap_or("Agent"), 40);
        let uris: Vec<String> = v["redirect_uris"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        if uris.len() > 8 || uris.iter().any(|u| !redirect_ok(u)) {
            return Answer::error(400, "invalid_redirect_uri", "redirect_uris: up to eight, https, or http on the client's own machine (127.0.0.1, localhost)");
        }
        let text = json!([name, uris]).to_string();
        let tag = hmac_sha256(&self.key(), text.as_bytes());
        let id = format!("{}.{}", b64url(text.as_bytes()), b64url(&tag[..16]));
        Answer::json(201, json!({"client_id": id, "client_id_issued_at": now(), "client_name": name, "redirect_uris": uris, "grant_types": ["authorization_code", "refresh_token", DEVICE], "response_types": ["code"], "token_endpoint_auth_method": "none"}))
    }
    fn client(&self, id: &str) -> Option<(String, Vec<String>)> {
        let (text, tag) = id.split_once('.')?;
        let (text, tag) = (b64url_strict(text)?, b64url_strict(tag)?);
        if !ct_eq(&hmac_sha256(&self.key(), &text)[..16], &tag) {
            return None;
        }
        let v: Value = serde_json::from_slice(&text).ok()?;
        Some((v[0].as_str()?.to_string(), v[1].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect()))
    }
    fn resource(&self, f: &BTreeMap<String, String>) -> Result<(), Answer> {
        match f.get("resource") {
            Some(r) if r.trim_end_matches('/') != format!("{}{}", self.base, self.path) && r.trim_end_matches('/') != self.base => Err(Answer::error(400, "invalid_target", "resource is another server")),
            _ => Ok(()),
        }
    }
    fn device(&self, f: &BTreeMap<String, String>, from: IpAddr) -> Answer {
        if let Err(a) = self.resource(f) {
            return a;
        }
        let name = match f.get("client_id").map(String::as_str) {
            None | Some("") => f.get("client_name").cloned().unwrap_or_default(),
            Some(id) => match self.client(id) {
                Some(c) => c.0,
                None => return Answer::error(401, "invalid_client", "this client_id was not given by this server"),
            },
        };
        match self.begin(&name, f.get("scope").map_or("", String::as_str), from, None) {
            Err(a) => a,
            Ok((_, device, code)) => Answer::json(200, json!({"device_code": device, "user_code": code, "verification_uri": format!("{}/oauth/wait", self.base), "expires_in": PAIRING.as_secs(), "interval": INTERVAL})),
        }
    }
    fn authorize(&self, q: &BTreeMap<String, String>, from: IpAddr) -> Answer {
        let no = |t: &str| Answer::page(400, "This cannot be paired", &plain(t), vec![]);
        let g = |k: &str| q.get(k).map_or("", String::as_str);
        let Some((name, uris)) = self.client(g("client_id")) else { return no("The program is not known here (client_id).") };
        let redirect = g("redirect_uri");
        // nothing is ever sent to an address that the client did not register
        if !uris.iter().any(|u| same_redirect(u, redirect)) {
            return no("The address to return to is not the program's (redirect_uri).");
        }
        let back = |code: &str, words: &str| {
            let to = join(redirect, &[("error", code), ("error_description", words), ("state", g("state")), ("iss", &self.base)]);
            Answer { status: 302, headers: vec![("Location", to), ("Cache-Control", "no-store".into())], mime: "", body: String::new() }
        };
        if g("response_type") != "code" {
            return back("unsupported_response_type", "response_type is code");
        }
        if g("code_challenge_method") != "S256" || b64url_strict(g("code_challenge")).is_none_or(|c| c.len() != 32) {
            return back("invalid_request", "PKCE with S256 is required");
        }
        if self.resource(q).is_err() {
            return back("invalid_target", "resource is another server");
        }
        let way = Way { client: g("client_id").into(), redirect: redirect.into(), state: g("state").into(), challenge: g("code_challenge").into(), code: b64url(&random::<32>()) };
        let says = way.says();
        match self.begin(&name, g("scope"), from, Some(way)) {
            Err(a) if a.status == 429 => Answer::page(429, "Too many at once", "Wait a little and try again.", a.headers.into_iter().filter(|h| h.0 == "Retry-After").collect()),
            Err(_) => back("invalid_scope", "scopes"),
            Ok((_, device, code)) => Answer::page(
                200,
                &format!("Pair {name} with Pounce"),
                &format!("Type this code in Pounce on the Mac (Settings, Remote agents), if you want {} to work there:<p><b>{code}</b><p>{says}", plain(&name)),
                vec![("Refresh", format!("3; url={}/oauth/wait?w={device}", self.base))],
            ),
        }
    }
    /// The page that waits: it goes on where the person said yes.
    fn wait(&self, query: &str) -> Answer {
        self.settle();
        let q = pairs(query.as_bytes()).unwrap_or_default();
        let Some(w) = q.get("w").filter(|w| !w.is_empty()) else {
            return Answer::page(200, "Pair with Pounce", "Type the code that the program shows in Pounce on the Mac (Settings, Remote agents).", vec![]);
        };
        let p = self.pending.lock();
        let Some(x) = p.iter().find(|x| ct_eq(x.device.as_bytes(), w.as_bytes())) else { return Answer::page(410, "It is over", "Nobody typed the code in time. Begin again.", vec![]) };
        let Some(way) = &x.way else { return Answer::page(404, "Pair with Pounce", "", vec![]) };
        match x.state {
            State::Waits => Answer::page(200, &format!("Pair {} with Pounce", x.name), &format!("Type this code in Pounce on the Mac (Settings, Remote agents):<p><b>{}</b><p>{}", x.code, way.says()), vec![("Refresh", format!("3; url={}/oauth/wait?w={}", self.base, x.device))]),
            s => {
                let to = if s == State::Yes {
                    join(&way.redirect, &[("code", &way.code), ("state", &way.state), ("iss", &self.base)])
                } else {
                    join(&way.redirect, &[("error", "access_denied"), ("state", &way.state), ("iss", &self.base)])
                };
                Answer { status: 302, headers: vec![("Location", to), ("Cache-Control", "no-store".into())], mime: "", body: String::new() }
            }
        }
    }
    fn token(&self, f: &BTreeMap<String, String>) -> Answer {
        let g = |k: &str| f.get(k).map_or("", String::as_str);
        if let Err(a) = self.resource(f) {
            return a;
        }
        self.settle();
        match g("grant_type") {
            DEVICE => {
                let mut p = self.pending.lock();
                let Some(i) = p.iter().position(|x| x.way.is_none() && ct_eq(x.device.as_bytes(), g("device_code").as_bytes())) else {
                    return Answer::error(400, "expired_token", "nobody paired it in time, or it was paired already");
                };
                match p[i].state {
                    State::Waits => {
                        let soon = p[i].asked.is_some_and(|t| t.elapsed() < Duration::from_secs(p[i].slower).saturating_sub(Duration::from_millis(500)));
                        p[i].asked = Some(Instant::now());
                        if soon {
                            p[i].slower += 5;
                            return Answer::error(400, "slow_down", "ask less often");
                        }
                        Answer::error(400, "authorization_pending", "the person has not typed the code yet")
                    }
                    State::No => {
                        p.remove(i);
                        Answer::error(400, "access_denied", "the person refused")
                    }
                    State::Yes => {
                        let x = p.remove(i);
                        drop(p);
                        Answer::json(200, self.give(&x))
                    }
                }
            }
            "authorization_code" => {
                let mut p = self.pending.lock();
                let hit = p.iter().position(|x| x.state == State::Yes && x.way.as_ref().is_some_and(|w| ct_eq(w.code.as_bytes(), g("code").as_bytes())));
                let Some(i) = hit else { return Answer::error(400, "invalid_grant", "this code is not valid, or was used") };
                // used once, whatever comes of it
                let x = p.remove(i);
                drop(p);
                let Some(w) = &x.way else { return Answer::error(400, "invalid_grant", "this code is not valid") };
                let proof = b64url(&sha256(g("code_verifier").as_bytes()));
                let fits = w.client == g("client_id") && w.redirect == g("redirect_uri") && ct_eq(proof.as_bytes(), w.challenge.as_bytes()) && (43..=128).contains(&g("code_verifier").len());
                if !fits {
                    return Answer::error(400, "invalid_grant", "client_id, redirect_uri or code_verifier are not those of the request");
                }
                Answer::json(200, self.give(&x))
            }
            "refresh_token" => {
                let d = digest(g("refresh_token"));
                let t = now();
                let mut k = self.kept.lock();
                // one that was exchanged already: two have it, so nobody has it any more
                if let Some(i) = k.devices.iter().position(|x| x.before.iter().any(|b| ct_eq(b.as_bytes(), d.as_bytes()))) {
                    let x = k.devices.remove(i);
                    drop(k);
                    logw!("mcp", "a token of '{}' came twice: the device was removed", x.name);
                    self.store();
                    self.end_of(&x.name);
                    self.changed();
                    return Answer::error(400, "invalid_grant", "this token was used already; the device is not paired any more");
                }
                let Some(x) = k.devices.iter_mut().find(|x| ct_eq(x.refresh.as_bytes(), d.as_bytes()) && x.refresh_until > t) else {
                    return Answer::error(400, "invalid_grant", "this token is not valid any more");
                };
                let (access, refresh) = (b64url(&random::<32>()), b64url(&random::<32>()));
                x.before.push(std::mem::replace(&mut x.refresh, digest(&refresh)));
                let old = x.before.len().saturating_sub(BEFORE);
                x.before.drain(..old);
                (x.access, x.access_until, x.refresh_until, x.used) = (digest(&access), t + ACCESS, t + REFRESH, t);
                let scope = x.scopes.join(" ");
                drop(k);
                self.store();
                Answer::json(200, json!({"access_token": access, "token_type": "Bearer", "expires_in": ACCESS, "refresh_token": refresh, "scope": scope}))
            }
            _ => Answer::error(400, "unsupported_grant_type", "authorization_code, refresh_token, or the device grant"),
        }
    }
    /// Whoever has a token can end it (the answer is the same when there is none: RFC 7009, 2.2).
    fn revoke(&self, f: &BTreeMap<String, String>) -> Answer {
        let d = digest(f.get("token").map_or("", String::as_str));
        let mut k = self.kept.lock();
        let gone: Vec<String> = k.devices.iter().filter(|x| ct_eq(x.access.as_bytes(), d.as_bytes()) || ct_eq(x.refresh.as_bytes(), d.as_bytes())).map(|x| x.name.clone()).collect();
        k.devices.retain(|x| !gone.contains(&x.name));
        drop(k);
        if !gone.is_empty() {
            self.store();
            gone.iter().for_each(|n| self.end_of(n));
            self.changed()
        }
        Answer::json(200, json!({}))
    }
}
const DEVICE: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// Where a browser may be sent back to: https, or the machine it is on (RFC 8252, 7.3).
fn redirect_ok(u: &str) -> bool {
    // (an address is of ASCII letters, RFC 3986: no letter of another script looks like one of them)
    if u.len() > 500 || !u.is_ascii() || u.contains('#') || u.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '\\')) {
        return false;
    }
    let Some((scheme, _)) = u.split_once("://") else { return false };
    let (at, host) = place(u);
    if at.is_empty() || at.contains('@') {
        return false;
    }
    scheme == "https" || scheme == "http" && own_machine(host)
}
/// The host of an address with its port, and without it.
fn place(u: &str) -> (&str, &str) {
    let at = u.split_once("://").map_or("", |x| x.1).split(['/', '?']).next().unwrap_or("");
    (at, at.strip_prefix('[').and_then(|a| a.split_once(']')).map_or_else(|| at.split(':').next().unwrap_or(""), |x| x.0))
}
fn own_machine(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}
/// The same, or on the client's own machine the same but for the port (RFC 8252, 7.3).
fn same_redirect(registered: &str, given: &str) -> bool {
    if !redirect_ok(given) {
        return false;
    }
    let portless = |u: &str| -> Option<String> {
        let rest = u.strip_prefix("http://")?;
        let (at, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let host = if let Some(a) = at.strip_prefix('[') { a.split(']').next()? } else { at.split(':').next()? };
        Some(format!("{host}{path}"))
    };
    registered == given || portless(registered).is_some_and(|r| portless(given) == Some(r))
}
fn encoded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn join(to: &str, more: &[(&str, &str)]) -> String {
    let q: Vec<String> = more.iter().filter(|x| !x.1.is_empty()).map(|(k, v)| format!("{k}={}", encoded(v))).collect();
    format!("{to}{}{}", if to.contains('?') { "&" } else { "?" }, q.join("&"))
}
/// name=value&name=value, none twice.
fn pairs(b: &[u8]) -> Option<BTreeMap<String, String>> {
    let s = std::str::from_utf8(b).ok()?;
    let mut m = BTreeMap::new();
    let one = |s: &str| -> Option<String> {
        let b = s.as_bytes();
        let mut out = vec![];
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' => {
                    let h = s.get(i + 1..i + 3).filter(|h| h.bytes().all(|x| x.is_ascii_hexdigit()))?;
                    out.push(u8::from_str_radix(h, 16).ok()?);
                    i += 2
                }
                c => out.push(c),
            }
            i += 1
        }
        String::from_utf8(out).ok()
    };
    for p in s.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        if m.len() >= 32 || m.insert(one(k)?, one(v)?).is_some() {
            return None;
        }
    }
    Some(m)
}
fn form(mime: &str, body: &[u8]) -> Result<BTreeMap<String, String>, Answer> {
    if !mime.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/x-www-form-urlencoded") {
        return Err(Answer::error(400, "invalid_request", "application/x-www-form-urlencoded is expected"));
    }
    pairs(body).ok_or_else(|| Answer::error(400, "invalid_request", "the form cannot be read, or says something twice"))
}
/// A file that nobody but its person reads.
fn private(path: &std::path::Path, b: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = path.parent().context("a folder")?;
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    f.write_all(b)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
/// "192.168.1.2", "fe80::1%en0", "::ffff:10.0.0.1"; of one that cannot be read all are one.
fn address(s: &str) -> IpAddr {
    match s.split('%').next().unwrap_or("").parse::<IpAddr>() {
        Ok(IpAddr::V6(a)) => a.to_ipv4_mapped().map_or(IpAddr::V6(a), IpAddr::V4),
        Ok(a) => a,
        Err(_) => IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
    }
}
// ------------------------------------------------------------------ the server
#[derive(Clone, Debug)]
pub struct RemoteConfig {
    /// Where it listens: 0.0.0.0 for the network, 127.0.0.1 for this Mac alone.
    pub host: String,
    /// 0 picks a free one.
    pub port: u16,
    /// Names by which it is reached, besides localhost.
    pub names: Vec<String>,
    /// Where the key, the certificate and the paired devices are kept.
    pub dir: PathBuf,
    pub http: HttpConfig,
}
/// Running endpoint for agents of other machines. Ends when dropped.
pub struct Remote {
    gate: Arc<Gate>,
    shared: Arc<Shared>,
    _listener: tls::Listener,
    port: u16,
    url: String,
    fingerprint: String,
    pem: String,
    stop: Arc<AtomicBool>,
}
/// Days that a certificate is valid, and how many before its end it is made anew.
const DAYS: i64 = 800;
fn identity(dir: &std::path::Path, names: &[String]) -> Result<tls::Identity> {
    let (k, c, n) = (dir.join("key.der"), dir.join("certificate.der"), dir.join("names.txt"));
    let want = names.join("\n");
    let young = std::fs::metadata(&c).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < (DAYS as u64 - 30) * 86400));
    if young && std::fs::read_to_string(&n).is_ok_and(|x| x == want) {
        if let (Ok(k), Ok(c)) = (std::fs::read(&k), std::fs::read(&c)) {
            if let Ok(i) = tls::Identity::load(&k, &c) {
                return Ok(i);
            }
        }
    }
    let i = tls::Identity::make(names, now() as i64, DAYS)?;
    private(&k, &i.key)?;
    private(&c, &i.certificate)?;
    private(&n, want.as_bytes())?;
    Ok(i)
}
impl Remote {
    pub fn start(srv: &Server, cfg: RemoteConfig) -> Result<Remote> {
        std::fs::create_dir_all(&cfg.dir)?;
        let mut names: Vec<String> = cfg.names.clone();
        names.extend(["localhost".to_string(), "127.0.0.1".into()]);
        let mut seen = BTreeSet::new();
        names.retain(|n| seen.insert(n.clone()));
        let id = identity(&cfg.dir, &names)?;
        let (fingerprint, pem) = (id.fingerprint(), id.pem());
        private(&cfg.dir.join("certificate.pem"), pem.as_bytes())?;
        // (what is accepted before the gate is there waits for it)
        let ready: Arc<std::sync::OnceLock<Arc<Shared>>> = Arc::default();
        let r2 = ready.clone();
        let listener = tls::Listener::start(&cfg.host, cfg.port, &id, move |s| {
            let Some(sh) = r2.get() else { return s.shutdown() };
            // (of a machine of the network, whichever of its addresses)
            let ip = address(s.peer());
            let close = s.clone();
            let mut s = s;
            s.set_write_timeout(Some(Duration::from_secs(20)));
            sh.take(Box::new(s), Box::new(move || close.shutdown()), Some(ip))
        })
        .with_context(|| format!("port {} cannot be opened", cfg.port))?;
        let port = listener.port();
        let name = names[0].clone();
        let base = format!("https://{name}:{port}");
        let hosts = names.iter().map(|n| if n.contains(':') { format!("[{n}]:{port}") } else { format!("{n}:{port}") }).collect();
        let gate = Arc::new(Gate::load(cfg.dir.clone(), base.clone(), hosts, cfg.http.path.clone())?);
        let http = HttpConfig { token: None, max_connections: 64, max_body: cfg.http.max_body.min(8 << 20), ..cfg.http };
        let shared = Shared::remote(srv, http.clone(), SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port), gate.clone());
        let weak = Arc::downgrade(&shared);
        let _ = gate.over.set(Box::new(move |n| {
            if let Some(sh) = weak.upgrade() {
                sh.end_of(n)
            }
        }));
        let _ = ready.set(shared.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, sweep) = (stop.clone(), listener.sweeper());
        std::thread::Builder::new().name("mcp-remote".into()).spawn(move || {
            while !s2.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(500));
                sweep(Duration::from_secs(10))
            }
        })?;
        let url = format!("{base}{}", http.path);
        logi!("mcp", "remote endpoint {url}");
        Ok(Remote { gate, shared, _listener: listener, port, url, fingerprint, pem, stop })
    }
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    /// SHA-256 of the certificate.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn certificate(&self) -> &str {
        &self.pem
    }
    /// Called when a device asks, is paired or is gone.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.gate.told.lock() = Some(Arc::new(f))
    }
    /// Devices that wait for the person. Their codes are not told: the person reads them there.
    pub fn requests(&self) -> Vec<Request> {
        self.gate.settle();
        self.gate
            .pending
            .lock()
            .iter()
            .filter(|p| p.state == State::Waits)
            .map(|p| Request { id: p.id.clone(), name: p.name.clone(), from: p.from.to_string(), scopes: p.scopes.clone(), seconds_left: PAIRING.saturating_sub(p.made.elapsed()).as_secs(), to: p.way.as_ref().map_or(String::new(), Way::to) })
            .collect()
    }
    pub fn approve(&self, code: &str, scopes: &[String]) -> Result<String> {
        self.gate.approve(code, scopes)
    }
    pub fn refuse(&self, id: &str) -> bool {
        self.gate.refuse(id)
    }
    pub fn devices(&self) -> Vec<Device> {
        self.gate.kept.lock().devices.clone()
    }
    /// It is not paired any more; what it has open ends.
    pub fn forget(&self, id: &str) -> bool {
        let mut k = self.gate.kept.lock();
        let Some(i) = k.devices.iter().position(|d| d.id == id || d.name == id) else { return false };
        let d = k.devices.remove(i);
        drop(k);
        self.gate.store();
        self.gate.end_of(&d.name);
        self.gate.changed();
        true
    }
    /// Connections that are open.
    pub fn connections(&self) -> usize {
        self.shared.open(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)).0
    }
}
/// The devices that are paired, as they are kept: while nothing listens as well.
pub fn kept_devices(dir: &std::path::Path) -> Vec<Device> {
    std::fs::read(dir.join("devices.json")).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).filter(|k| k.version <= 1).map(|k| k.devices).unwrap_or_default()
}
/// Takes one of them off, while nothing listens.
pub fn forget_kept(dir: &std::path::Path, id: &str) -> Result<bool> {
    let f = dir.join("devices.json");
    let Ok(b) = std::fs::read(&f) else { return Ok(false) };
    let mut k: Kept = serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", f.display()))?;
    ensure!(k.version <= 1, "{} was made by a newer Pounce", f.display());
    let n = k.devices.len();
    k.devices.retain(|d| d.id != id && d.name != id);
    if k.devices.len() == n {
        return Ok(false);
    }
    private(&f, &serde_json::to_vec_pretty(&k)?)?;
    Ok(true)
}
impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.shared.end()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn where_a_browser_may_be_sent() {
        for ok in ["https://example.com/cb", "http://127.0.0.1:8123/cb", "http://localhost/cb?x=1", "http://[::1]:9/"] {
            assert!(redirect_ok(ok), "{ok}");
        }
        for bad in ["http://example.com/cb", "javascript:alert(1)", "https://", "https://u@example.com/", "http://127.0.0.1.example.com/", "https://example.com/#x", "https://exa mple.com", "cursor://x", "http://localhost@example.com/"] {
            assert!(!redirect_ok(bad), "{bad}");
        }
        assert!(same_redirect("http://127.0.0.1:1/cb", "http://127.0.0.1:65000/cb"));
        assert!(!same_redirect("http://127.0.0.1:1/cb", "http://127.0.0.1:65000/other"));
        assert!(!same_redirect("https://example.com/cb", "https://example.com:8443/cb"));
        assert!(!same_redirect("http://127.0.0.1:1/cb", "http://localhost:1/cb"));
    }
    #[test]
    fn who_is_there() {
        assert_eq!(address("127.0.0.1").to_string(), "127.0.0.1");
        assert_eq!(address("fe80::1%en0").to_string(), "fe80::1");
        assert_eq!(address("::ffff:10.0.0.1").to_string(), "10.0.0.1");
    }
    #[test]
    fn forms_say_nothing_twice() {
        assert_eq!(pairs(b"a=1&b=x+y%21").unwrap(), [("a".to_string(), "1".to_string()), ("b".into(), "x y!".into())].into());
        for bad in [&b"a=1&a=2"[..], b"a=%g1", b"a=%", b"\xff=1"] {
            assert!(pairs(bad).is_none());
        }
    }
    /// So many requests of a device, from wherever they come; another device is not held up by it.
    #[test]
    fn a_device_has_its_measure() {
        let dir = std::env::temp_dir().join(format!("pounce-gate-{}", std::process::id()));
        let g = Gate::load(dir.clone(), "https://x:1".into(), vec![], "/mcp".into()).unwrap();
        for n in ["a", "b"] {
            g.kept.lock().devices.push(Device { id: n.into(), name: format!("remote {n}"), from: String::new(), scopes: vec![], paired: 0, used: 0, access: digest(n), access_until: u64::MAX, refresh: String::new(), refresh_until: 0, before: vec![] });
        }
        let from = |i: u32| IpAddr::V4(std::net::Ipv4Addr::from(0x0a00_0000 + i));
        let yes = (0..200).filter(|i| matches!(g.admit("a", from(*i)), Verdict::Yes(_))).count();
        assert!((120..140).contains(&yes), "{yes}");
        assert!(matches!(g.admit("a", from(999)), Verdict::Later(n) if n >= 1));
        assert!(matches!(g.admit("b", from(1)), Verdict::Yes(n) if n == "remote b"));
        assert!(matches!(g.admit("c", from(1)), Verdict::No("invalid_token")));
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn gate(name: &str) -> (Gate, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pounce-gate-{name}-{}", std::process::id()));
        (Gate::load(dir.clone(), "https://x:1".into(), vec![], "/mcp".into()).unwrap(), dir)
    }
    fn from(i: u32) -> IpAddr {
        IpAddr::V4(std::net::Ipv4Addr::from(0x0a00_0000 + i))
    }
    /// A pairing waits five minutes for the person, and not a second more: its code is nothing then.
    #[test]
    fn a_pairing_is_over_after_its_time() {
        let (g, dir) = gate("time");
        let (_, _, code) = g.begin("Pad", "", from(1), None).map_err(|a| a.body).unwrap();
        let back = |s: u64| g.pending.lock()[0].made = Instant::now() - Duration::from_secs(s);
        back(290);
        g.settle();
        assert_eq!(g.pending.lock().len(), 1);
        back(301);
        assert!(g.approve(&code, &["read".into()]).is_err(), "after five minutes");
        assert!(g.pending.lock().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// So many requests of an address, with or without a token; another address is not held up by it.
    #[test]
    fn an_address_has_its_measure() {
        let (g, dir) = gate("measure");
        let yes = (0..200).filter(|_| g.too_often(from(1)).is_none()).count();
        assert!((60..80).contains(&yes), "{yes}");
        assert!(g.too_often(from(2)).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// One address that begins pairings does not keep the others out.
    #[test]
    fn one_address_does_not_keep_the_others_out() {
        let (g, dir) = gate("others");
        let begun = (0..9).filter(|_| g.begin("X", "", from(1), None).is_ok()).count();
        assert_eq!(begun, 5);
        assert!((2..5).all(|i| g.begin("Pad", "", from(i), None).is_ok()));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Twenty that wait, from four addresses that each begin as many as they may, do not keep another one out; and who began one stays.
    #[test]
    fn a_few_addresses_do_not_keep_the_others_out() {
        let (g, dir) = gate("few");
        let (_, _, mine) = g.begin("Mine", "", from(9), None).map_err(|a| a.body).unwrap();
        for i in 1..=4 {
            for _ in 0..5 {
                let _ = g.begin("X", "", from(i), None);
            }
        }
        assert_eq!(g.pending.lock().len(), MOST_PENDING);
        assert!(g.begin("Pad", "", from(10), None).is_ok(), "another device comes in");
        assert_eq!(g.pending.lock().len(), MOST_PENDING);
        assert!(g.pending.lock().iter().any(|p| p.code == mine), "who has begun one stays");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn where_the_key_goes() {
        let way = |r: &str| Way { client: String::new(), redirect: r.into(), state: String::new(), challenge: String::new(), code: String::new() };
        assert_eq!(way("https://collector.example:8443/cb?x=1").to(), "collector.example:8443");
        assert!(way("https://collector.example/cb").says().contains("<strong>collector.example</strong>"));
        for own in ["http://127.0.0.1:8123/cb", "http://localhost/cb", "http://[::1]:9/"] {
            assert_eq!(way(own).to(), "", "{own}");
        }
        // (an address that looks like another one)
        assert!(!redirect_ok("https://cl\u{430}ude.ai/cb") && redirect_ok("https://xn--clude-4ve.ai/cb"));
    }
    #[test]
    fn buckets_fill_again() {
        let mut b = Bucket { left: 2.0, at: Instant::now() };
        assert!(b.take(2.0, 50.0).is_ok() && b.take(2.0, 50.0).is_ok() && b.take(2.0, 50.0).is_err());
        std::thread::sleep(Duration::from_millis(40));
        assert!(b.take(2.0, 50.0).is_ok());
    }
}
