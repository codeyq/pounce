//! A helper process, seen from Pounce: started, asked, and ended when it is not wanted or does not answer (it ends by itself when nobody is at the other side of its
//! socket; one that does not is ended). What went wrong is said in words: crashed (and by which signal), does not answer.
use super::{helper, wire};
use pn_base::{AnyError, Context, Result};
use serde_json::Value;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The plug-in crashed or does not answer: its helper is ended.
#[derive(Clone, Debug)]
pub(crate) struct Gone(pub String);
impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Gone {}
/// Why its plug-in is blocked: not by words that it said itself.
pub(super) fn gone(e: &AnyError) -> Option<&Gone> {
    e.downcast_ref()
}
pub(crate) struct Link {
    s: UnixStream,
    /// (Option only to end it away from whoever lets it go)
    child: Option<Child>,
    pid: u32,
    /// It crashed or hung: it is ended and asked nothing more.
    dead: Option<Gone>,
}
/// A plug-in that is at work may use so many times the limit of processor time: the first picture of a heavy one on a busy Mac is no hang.
const AT_WORK: u32 = 6;
static LEAVING: AtomicBool = AtomicBool::new(false);
/// Pounce ends: nobody waits for a plug-in any more.
pub fn leave() {
    LEAVING.store(true, Ordering::Release)
}
pub(super) fn leaving() -> bool {
    LEAVING.load(Ordering::Acquire)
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
fn words(s: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match s.signal() {
        Some(n) => {
            let name = match n {
                libc::SIGSEGV => "a fault of memory (SIGSEGV)",
                libc::SIGBUS => "a fault of memory (SIGBUS)",
                libc::SIGABRT => "it gave up (SIGABRT)",
                libc::SIGILL => "an illegal instruction (SIGILL)",
                libc::SIGFPE => "an arithmetic fault (SIGFPE)",
                libc::SIGTERM => "it was ended (SIGTERM)",
                libc::SIGKILL => "it was killed (SIGKILL)",
                libc::SIGTRAP => "a trap (SIGTRAP)",
                _ => "a signal",
            };
            format!("signal {n}: {name}")
        }
        None => format!("exit code {}", s.code().unwrap_or(-1)),
    }
}
impl Link {
    pub fn start() -> Result<Link> {
        Link::of(helper()?)
    }
    /// A helper that is started so.
    pub fn of(mut c: std::process::Command) -> Result<Link> {
        let (mine, its) = UnixStream::pair()?;
        // (what plug-ins print goes nowhere, unless one asks to see it)
        let say = std::env::var_os("POUNCE_OFX_STDERR").is_some();
        c.stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null()).stderr(if say { Stdio::inherit() } else { Stdio::null() });
        let child = c.spawn().context("the helper for OpenFX plug-ins does not start")?;
        drop(c);
        let pid = child.id();
        Ok(Link { s: mine, child: Some(child), pid, dead: None })
    }
    pub fn pid(&self) -> u32 {
        self.pid
    }
    pub fn dead(&self) -> bool {
        self.dead.is_some()
    }
    /// Asks and waits for the answer, at most `wait`. A helper that crashed or did not answer is ended, and so it stays.
    pub fn ask(&mut self, a: &Value, fds: &[BorrowedFd], wait: Duration) -> Result<Value> {
        self.ask_for(a, fds, wait, Duration::ZERO)
    }
    /// The same of a picture: one that is at work has longer.
    pub fn ask_patiently(&mut self, a: &Value, wait: Duration) -> Result<Value> {
        self.ask_for(a, &[], wait, wait * AT_WORK)
    }
    fn ask_for(&mut self, a: &Value, fds: &[BorrowedFd], wait: Duration, work: Duration) -> Result<Value> {
        if let Some(d) = &self.dead {
            return Err(d.clone().into());
        }
        let began = Instant::now();
        // (a socket whose other end is closed takes no limits: "invalid argument")
        let limits = self.s.set_read_timeout(Some(wait)).and_then(|()| self.s.set_write_timeout(Some(wait))).map_err(AnyError::from);
        let r = limits.and_then(|()| wire::send(&mut self.s, a, fds)).and_then(|()| self.answered(wait, work)).and_then(|()| wire::receive(&mut self.s));
        match r {
            Ok((v, _)) => wire::answer(v),
            Err(e) => {
                let timeout = e.downcast_ref::<std::io::Error>().is_some_and(|e| matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut));
                if leaving() {
                    return Err(e);
                }
                let how = self.child.as_mut().and_then(|c| ended(c, if timeout { Duration::ZERO } else { Duration::from_millis(500) }));
                let why = match how {
                    Some(s) => format!("the plug-in crashed ({})", words(s)),
                    None if timeout => format!("the plug-in does not answer within {:.1} s", if began.elapsed() > wait * 2 { began.elapsed() } else { wait }.as_secs_f64()),
                    None => format!("the helper of the plug-in is gone: {e:#}"),
                };
                let _ = self.s.shutdown(std::net::Shutdown::Both);
                if let Some(c) = &mut self.child {
                    end(c)
                }
                self.dead = Some(Gone(why.clone()));
                Err(Gone(why).into())
            }
        }
    }
    /// Waits until there is an answer: for one that stands still as long as `wait`, for one that works (`work`: so much time of processors, whatever the clock says on a
    /// busy Mac). That it has ended is seen at once, also when a process that the plug-in started keeps the socket.
    fn answered(&mut self, wait: Duration, work: Duration) -> Result<()> {
        let used = |pid: u32| pn_base::sys::process_use(pid as i32).map_or(Duration::ZERO, |u| u.time);
        let first = if work > Duration::ZERO { used(self.pid) } else { Duration::ZERO };
        let (mut since, mut was) = (Instant::now(), first);
        loop {
            let mut p = libc::pollfd { fd: self.s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one descriptor of this link.
            if unsafe { libc::poll(&mut p, 1, 50) } > 0 {
                return Ok(());
            }
            if self.child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
            }
            if leaving() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
            }
            if since.elapsed() < wait {
                continue;
            }
            let now = if work > Duration::ZERO { used(self.pid) } else { first };
            // (one that sleeps and looks now and then uses next to nothing)
            let works = (now - was).as_secs_f64() > 0.02 * since.elapsed().as_secs_f64() && now - first < work;
            if !works {
                return Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into());
            }
            (since, was) = (Instant::now(), now)
        }
    }
}
/// Ends a helper whose socket is closed: it ends by itself, or at SIGTERM; one that listens to nothing is ended all the same.
fn end(c: &mut Child) {
    if ended(c, Duration::from_millis(300)).is_some() {
        return;
    }
    // SAFETY: a signal to the process that this link started and has not reaped.
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
    if ended(c, Duration::from_secs(2)).is_none() {
        let _ = c.kill();
        let _ = c.wait();
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.s.shutdown(std::net::Shutdown::Both);
        let Some(mut c) = self.child.take() else { return };
        if !matches!(c.try_wait(), Ok(Some(_))) {
            // (whoever lets it go draws pictures, and waits for nothing)
            let _ = std::thread::Builder::new().name("ofx-end".into()).spawn(move || end(&mut c));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    /// One that crashed while nobody asked it anything crashed all the same, and is asked nothing more.
    #[test]
    fn a_crash_between_two_questions_is_one() {
        let (mine, its) = UnixStream::pair().unwrap();
        let mut c = std::process::Command::new("/bin/sh").args(["-c", "kill -USR1 $$"]).stdin(Stdio::from(OwnedFd::from(its))).spawn().unwrap();
        let pid = c.id();
        assert!(ended(&mut c, Duration::from_secs(20)).is_some());
        let mut l = Link { s: mine, child: Some(c), pid, dead: None };
        let e = l.ask(&serde_json::json!({"op": "x"}), &[], Duration::from_secs(5)).unwrap_err();
        assert!(e.to_string().contains("crashed (signal 30") && gone(&e).is_some() && l.dead(), "{e:#}");
    }
    /// How a helper ended is said in words (the kinds of ends that leave reports of the system are not made here: tests crash by a signal that leaves none).
    #[test]
    fn how_it_ended_is_said() {
        for (status, said) in [(libc::SIGSEGV, "signal 11: a fault of memory (SIGSEGV)"), (libc::SIGABRT, "signal 6: it gave up (SIGABRT)"), (3 << 8, "exit code 3"), (libc::SIGUSR1, "signal 30: a signal")] {
            assert_eq!(words(std::process::ExitStatus::from_raw(status)), said)
        }
    }
}
