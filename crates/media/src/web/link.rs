//! The helper `pounce-web`, seen from Pounce: started with one end of a pair of sockets as its standard input, asked, and ended when it is not wanted or does
//! not answer (it ends by itself when its socket closes). A message is a length (u32, little endian) and that many bytes of JSON; when the JSON says
//! "bytes": n, n raw bytes follow (files that a page may load, pixels). A helper that is not in the sandbox is not used.
use pn_base::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

const LONGEST: usize = 64 << 20;
const MOST_BYTES: usize = 512 << 20;

pub struct Link {
    s: UnixStream,
    child: Option<Child>,
    next: u64,
    dead: Option<String>,
}
/// What the page of a panel asks of Pounce while the helper is asked something: its answer goes back to the page.
pub type OnCall<'a> = &'a mut dyn FnMut(&Value) -> Value;

fn put(s: &mut UnixStream, v: &Value, bytes: Option<&[u8]>) -> Result<()> {
    let mut v = v.clone();
    if let Some(b) = bytes {
        v["bytes"] = json!(b.len());
    }
    let body = serde_json::to_vec(&v)?;
    ensure!(body.len() <= LONGEST, "a message of {} bytes", body.len());
    s.write_all(&(body.len() as u32).to_le_bytes())?;
    s.write_all(&body)?;
    if let Some(b) = bytes {
        s.write_all(b)?
    }
    s.flush()?;
    Ok(())
}
fn take(s: &mut UnixStream) -> Result<(Value, Vec<u8>)> {
    let mut head = [0u8; 4];
    s.read_exact(&mut head)?;
    let n = u32::from_le_bytes(head) as usize;
    ensure!(n <= LONGEST, "a message of {n} bytes");
    let mut body = vec![0u8; n];
    s.read_exact(&mut body)?;
    let v: Value = serde_json::from_slice(&body).context("a message that is no JSON")?;
    let mut bytes = vec![];
    if let Some(b) = v["bytes"].as_u64() {
        ensure!(b as usize <= MOST_BYTES, "a message with {b} bytes after it, more than {MOST_BYTES}");
        bytes = vec![0u8; b as usize];
        s.read_exact(&mut bytes)?;
    }
    Ok((v, bytes))
}
/// How it ended, when it did.
fn ended(c: &mut Child, within: Duration) -> Option<std::process::ExitStatus> {
    let until = Instant::now() + within;
    loop {
        if let Ok(Some(s)) = c.try_wait() {
            return Some(s);
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// Ends a helper whose socket is closed: it ends by itself, or at SIGTERM.
fn end(c: &mut Child) {
    if ended(c, Duration::from_millis(500)).is_some() {
        return;
    }
    // SAFETY: a signal to the process that this link started and has not reaped.
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
    if ended(c, Duration::from_secs(3)).is_none() {
        let _ = c.kill();
        let _ = c.wait();
    }
}
impl Link {
    /// Starts the helper and asks it who it is: one that is not in the sandbox of macOS is ended and refused.
    pub fn start() -> Result<Link> {
        Link::started(super::helper()?)
    }
    /// The same for graphics, whose language is one on every Mac (a panel's is the person's).
    pub fn start_for_graphics() -> Result<Link> {
        let mut c = super::helper()?;
        c.args(["-AppleLanguages", "(en-US)", "-AppleLocale", "en_US"]);
        Link::started(c)
    }
    fn started(mut c: std::process::Command) -> Result<Link> {
        let (mine, its) = UnixStream::pair()?;
        let say = std::env::var_os("POUNCE_WEB_STDERR").is_some();
        // (what it is told of the sandbox it finds out itself)
        c.env_remove("APP_SANDBOX_CONTAINER_ID").stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null()).stderr(if say { Stdio::inherit() } else { Stdio::null() });
        let child = c.spawn().context("the helper for HTML does not start")?;
        let mut l = Link { s: mine, child: Some(child), next: 0, dead: None };
        let hello = l.ask(&json!({"op": "hello"}), None, Duration::from_secs(20), &mut |_| json!({"error": "not now"}))?.0;
        if hello["sandboxed"] != true {
            bail!("the helper for HTML is not in the sandbox of macOS, and is not used: tools/bundle.sh signs it with tools/PounceWeb.entitlements")
        }
        // (the second layer: WebKit's own switches, which hold the network without the policy of the pages: helper.swift `switchedOff`)
        if let Some(m) = hello["missing"].as_array().filter(|m| !m.is_empty()) {
            let m: Vec<&str> = m.iter().filter_map(Value::as_str).collect();
            bail!("the WebKit of this Mac cannot switch off what keeps pages from the network ({}): HTML graphics and panels are not drawn here", m.join(", "))
        }
        Ok(l)
    }
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }
    pub fn dead(&self) -> Option<&str> {
        self.dead.as_deref()
    }
    /// Asks and waits for the answer, at most `wait` without a word from the helper. What a page asks meanwhile is answered by `on_call`.
    pub fn ask(&mut self, v: &Value, bytes: Option<&[u8]>, wait: Duration, on_call: OnCall) -> Result<(Value, Vec<u8>)> {
        if let Some(d) = &self.dead {
            bail!("{d}")
        }
        self.next += 1;
        let id = self.next;
        let mut v = v.clone();
        v["id"] = json!(id);
        self.s.set_write_timeout(Some(wait))?;
        let r = put(&mut self.s, &v, bytes).and_then(|()| loop {
            self.s.set_read_timeout(Some(wait))?;
            let (a, b) = take(&mut self.s)?;
            if a.get("call").is_some() {
                self.answer_call(&a, on_call)?;
                continue;
            }
            if let Some(f) = a["fatal"].as_str() {
                bail!("{f}")
            }
            if a.get("ended").is_some() || a["id"] != json!(id) {
                // (a page that ended is said by the next question about it)
                continue;
            }
            break Ok((a, b));
        });
        match r {
            Ok((a, b)) => match a["error"].as_str() {
                Some(e) => bail!("{e}"),
                None => Ok((a, b)),
            },
            Err(e) => {
                let timeout = e.downcast_ref::<std::io::Error>().is_some_and(|e| matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut));
                let why = if timeout { format!("the helper for HTML does not answer within {:.0} s, and was ended", wait.as_secs_f64()) } else { format!("the helper for HTML is gone: {e:#}") };
                self.close();
                self.dead = Some(why.clone());
                bail!("{why}")
            }
        }
    }
    fn answer_call(&mut self, a: &Value, on_call: OnCall) -> Result<()> {
        let c = &a["call"];
        let r = on_call(c);
        let mut back = json!({"op": "answer", "view": c["view"], "seq": c["seq"]});
        match r.get("error") {
            Some(e) => back["error"] = e.clone(),
            None => back["ok"] = r.get("ok").cloned().unwrap_or(Value::Null),
        }
        put(&mut self.s, &back, None)
    }
    /// What pages asked while nobody asked the helper anything: answered now, without waiting.
    pub fn pump(&mut self, on_call: OnCall) -> Result<usize> {
        if let Some(d) = &self.dead {
            bail!("{d}")
        }
        let mut n = 0;
        loop {
            let mut p = libc::pollfd { fd: self.s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one descriptor of this link.
            if unsafe { libc::poll(&mut p, 1, 0) } <= 0 {
                return Ok(n);
            }
            self.s.set_read_timeout(Some(Duration::from_secs(5)))?;
            let (a, _) = match take(&mut self.s) {
                Ok(x) => x,
                Err(e) => {
                    self.close();
                    self.dead = Some(format!("the helper for HTML is gone: {e:#}"));
                    return Err(e);
                }
            };
            if a.get("call").is_some() {
                self.answer_call(&a, on_call)?;
                n += 1
            }
        }
    }
    fn close(&mut self) {
        let _ = self.s.shutdown(std::net::Shutdown::Both);
        if let Some(mut c) = self.child.take() {
            let _ = std::thread::Builder::new().name("web-end".into()).spawn(move || end(&mut c));
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        self.close()
    }
}
