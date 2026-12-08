//! The page for browsers: HTTPS of the system (TLS 1.3, `pn_base::sys::tls`), a code, then picture and sound in one answer that does not end.
use crate::gate::{Enter, Gate};
use crate::http::{self, Request};
use crate::hub::{Hub, Unit};
use parking_lot::Mutex;
use pn_base::sys::{self, tls};
use pn_base::{Context, Result, ensure};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Connections at once, and of one address.
const ALL: usize = 48;
const OF_ONE: usize = 16;
/// For the request, and for a part of the picture to be taken.
const SLOW: Duration = Duration::from_secs(10);
/// A wrong code is answered after it.
const WRONG: Duration = Duration::from_secs(1);
const COOKIE: &str = "pounce";

/// What is asked for is answered here, whatever carries it.
pub struct Page {
    pub gate: Gate,
    pub hub: Arc<Hub>,
    /// Names and ports by which a browser may call this Mac: pages of others that send their visitors here say another one.
    pub hosts: Vec<String>,
    /// How long a wrong code takes.
    pub wrong: Duration,
    open: Mutex<HashMap<IpAddr, usize>>,
}
impl Page {
    pub fn new(hosts: Vec<String>, hub: Arc<Hub>) -> Page {
        Page { gate: Gate::default(), hub, hosts, wrong: WRONG, open: Mutex::default() }
    }
    fn host(&self, h: &str) -> bool {
        self.hosts.iter().any(|x| x.eq_ignore_ascii_case(h))
    }
    /// One connection, from its request to its end.
    pub fn serve(&self, s: &mut (impl Read + Write), from: IpAddr) {
        let r = match http::read(s, Instant::now() + SLOW) {
            Ok(r) => r,
            Err(0) => return,
            Err(e) => return drop(answer(s, e, "text/plain", "", b"")),
        };
        if !self.host(&r.host) {
            return drop(answer(s, 421, "text/plain", "", b""));
        }
        let _ = match (r.post, r.path.split('?').next().unwrap_or("")) {
            (false, "/") => answer(s, 200, "text/html; charset=utf-8", "", include_bytes!("page.html")),
            (false, "/watch.js") => answer(s, 200, "text/javascript; charset=utf-8", "", include_bytes!("watch.js")),
            (false, "/xr.js") => answer(s, 200, "text/javascript; charset=utf-8", "", include_bytes!("xr.js")),
            (false, "/sound.js") => answer(s, 200, "text/javascript; charset=utf-8", "", include_bytes!("sound.js")),
            (true, "/enter") => self.enter(s, &r, from),
            (false, "/live") => self.live(s, &r, from),
            _ => answer(s, 404, "text/plain", "", b""),
        };
    }
    fn enter(&self, s: &mut impl Write, r: &Request, from: IpAddr) -> std::io::Result<()> {
        // (only the page itself types codes)
        if !r.origin.strip_prefix("https://").is_some_and(|o| self.host(o)) {
            return answer(s, 403, "text/plain", "", b"");
        }
        match self.gate.enter(from, std::str::from_utf8(&r.body).unwrap_or(""), Instant::now()) {
            Enter::Yes(t) => answer(s, 204, "text/plain", &format!("Set-Cookie: {COOKIE}={t}; Path=/; Secure; HttpOnly; SameSite=Strict\r\n"), b""),
            Enter::No => {
                std::thread::sleep(self.wrong);
                answer(s, 401, "text/plain", "", b"")
            }
            Enter::Later(n) => answer(s, 429, "text/plain", &format!("Retry-After: {n}\r\n"), b""),
            Enter::Shut => answer(s, 410, "text/plain", "", b""),
        }
    }
    fn live(&self, s: &mut impl Write, r: &Request, from: IpAddr) -> std::io::Result<()> {
        let token = http::cookie(&r.cookie, COOKIE);
        if !self.gate.knows(token) {
            return answer(s, 401, "text/plain", "", b"");
        }
        let Some(seat) = self.hub.join(&called(&r.agent, from)) else {
            return answer(s, 503, "text/plain", "", b"");
        };
        s.write_all(head(200, "application/octet-stream", None, "").as_bytes())?;
        s.flush()?;
        loop {
            let next = seat.next(Duration::from_secs(1));
            // (a new code: who came with the one before gets nothing more)
            if !self.gate.knows(token) {
                return Ok(());
            }
            match next {
                Some(u) => s.write_all(&packed(&u))?,
                None if self.hub.ended() => return Ok(()),
                // (whoever is gone is noticed)
                None => s.write_all(&[0; 16])?,
            }
            s.flush()?
        }
    }
    fn come(&self, from: IpAddr) -> bool {
        let mut o = self.open.lock();
        if o.values().sum::<usize>() >= ALL || o.get(&from).copied().unwrap_or(0) >= OF_ONE {
            return false;
        }
        *o.entry(from).or_default() += 1;
        true
    }
    fn gone(&self, from: IpAddr) {
        let mut o = self.open.lock();
        if let Some(n) = o.get_mut(&from) {
            *n -= 1;
            if *n == 0 {
                o.remove(&from);
            }
        }
    }
}
/// Kind, does it stand alone, two zeros; how long it is; when it is seen (microseconds): 16 bytes, then what it is. One of nothing but zeros says that somebody is there.
pub fn packed(u: &Unit) -> Vec<u8> {
    let mut b = Vec::with_capacity(16 + u.data.len());
    b.extend([u.kind as u8, u.key as u8, 0, 0]);
    b.extend((u.data.len() as u32).to_be_bytes());
    b.extend(u.at.to_be_bytes());
    b.extend(&u.data);
    b
}
/// "iPhone · 192.168.1.7": what a browser says of its machine, and from where it is.
fn called(agent: &str, from: IpAddr) -> String {
    let kind = [("OculusBrowser", "Quest"), ("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Macintosh", "Mac"), ("Windows", "Windows"), ("Linux", "Linux")].into_iter().find(|k| agent.contains(k.0));
    kind.map_or_else(|| from.to_string(), |k| format!("{} · {from}", k.1))
}
fn head(status: u16, mime: &str, len: Option<usize>, more: &str) -> String {
    let say = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        _ => "No",
    };
    let len = len.map_or(String::new(), |n| format!("Content-Length: {n}\r\n"));
    format!(
        "HTTP/1.1 {status} {say}\r\nContent-Type: {mime}\r\n{len}{more}Connection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'\r\n\r\n"
    )
}
fn answer(s: &mut impl Write, status: u16, mime: &str, more: &str, body: &[u8]) -> std::io::Result<()> {
    s.write_all(head(status, mime, Some(body.len()), more).as_bytes())?;
    s.write_all(body)?;
    s.flush()
}
/// The page, where it is listened.
pub struct Watch {
    pub page: Arc<Page>,
    pub urls: Vec<String>,
    /// Of the certificate, as browsers show it.
    pub fingerprint: String,
    _listen: Vec<tls::Listener>,
}
impl Watch {
    /// Listens at these addresses, which are of this Mac or a network near it (port 0: a free one, the same of all).
    pub fn start(places: &[IpAddr], port: u16, hub: Arc<Hub>) -> Result<Watch> {
        ensure!(!places.is_empty(), "this Mac is in no network in which somebody could look");
        ensure!(places.iter().all(sys::net::is_near), "only the local network is listened to");
        let names: Vec<String> = places.iter().map(|p| p.to_string()).chain(["localhost".into()]).collect();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
        // a key for this one time: it is in no file and in no keychain
        let id = tls::Identity::make(&names, now, 2).context("no certificate could be made")?;
        let mut port = port;
        let page: Arc<std::sync::OnceLock<Arc<Page>>> = Arc::default();
        let mut listen = vec![];
        for p in places {
            let to = page.clone();
            let l = tls::Listener::start(&p.to_string(), port, &id, move |mut s| {
                let Some(page) = to.get().cloned() else { return };
                let Some(from) = address(s.peer()).filter(sys::net::is_near) else { return s.shutdown() };
                if !page.come(from) {
                    return s.shutdown();
                }
                let p2 = page.clone();
                let work = move || {
                    s.set_read_timeout(Some(SLOW));
                    s.set_write_timeout(Some(SLOW));
                    p2.serve(&mut s, from);
                    // what was said last gets out before it closes
                    std::thread::sleep(Duration::from_millis(50));
                    s.shutdown();
                    p2.gone(from)
                };
                sys::spawn("pounce.watch", sys::Qos::Utility, work);
            })
            .with_context(|| format!("port {port} of {p} cannot be listened to"))?;
            port = l.port();
            let sweep = l.sweeper();
            listen.push((l, sweep))
        }
        let hosts = names.iter().map(|n| format!("{n}:{port}")).collect();
        let p = Arc::new(Page::new(hosts, hub.clone()));
        let _ = page.set(p.clone());
        let urls = places.iter().map(|p| format!("https://{p}:{port}/")).collect();
        let (l, sweeps): (Vec<_>, Vec<_>) = listen.into_iter().unzip();
        sys::spawn("pounce.watch.sweep", sys::Qos::Utility, move || {
            while !hub.ended() {
                std::thread::sleep(Duration::from_secs(1));
                sweeps.iter().for_each(|s| s(SLOW))
            }
        });
        Ok(Watch { page: p, urls, fingerprint: id.fingerprint(), _listen: l })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.page.hub.end()
    }
}
fn address(s: &str) -> Option<IpAddr> {
    // "192.168.1.7:50312", "[fe80::1%en0]:50312", "fe80::1%en0.50312"
    let s = s.trim_start_matches('[');
    let s = s.split(['%', ']']).next().unwrap_or("");
    s.parse().ok().or_else(|| s.rsplit_once(':').and_then(|x| x.0.parse().ok())).map(|a: IpAddr| a.to_canonical())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        for (s, want) in [("127.0.0.1", "127.0.0.1"), ("127.0.0.1:5", "127.0.0.1"), ("fe80::1%en0", "fe80::1"), ("[::1]:9", "::1"), ("::ffff:10.0.0.1", "10.0.0.1")] {
            assert_eq!(address(s), want.parse().ok(), "{s}")
        }
        assert_eq!(address("nowhere"), None);
        assert_eq!(called("Mozilla/5.0 (iPhone; CPU like Mac OS X)", "10.0.0.3".parse().unwrap()), "iPhone · 10.0.0.3");
    }
}
