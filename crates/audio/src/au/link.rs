//! A helper process with one plug-in in it.
use super::wire::{self, Event};
use super::{UnitParam, helper};
use crossbeam_channel::{Sender, unbounded};
use pn_base::{Context, Id, Result, bail, ensure};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Opened {
    /// Seconds.
    pub latency: f64,
    pub tail: f64,
    pub params: Vec<UnitParam>,
    pub presets: Vec<(i32, String)>,
}
pub(super) struct Link {
    /// Option only to hand it to the reaper.
    run: Option<(UnixStream, Child)>,
    out: Vec<u8>,
    buf: Vec<u8>,
    wait: Option<Duration>,
    /// Its window, for an instance that plays.
    control: Option<Arc<super::control::Control>>,
}
/// Ends helpers away from the threads that make sound.
fn reaper() -> &'static Sender<(UnixStream, Child)> {
    static R: OnceLock<Sender<(UnixStream, Child)>> = OnceLock::new();
    R.get_or_init(|| {
        let (tx, rx) = unbounded::<(UnixStream, Child)>();
        let _ = std::thread::Builder::new().name("au-reaper".into()).spawn(move || {
            while let Ok((s, mut c)) = rx.recv() {
                // the helper ends by itself when nobody listens; one that hangs is ended
                drop(s);
                let mut gone = false;
                for _ in 0..50 {
                    if matches!(c.try_wait(), Ok(Some(_)) | Err(_)) {
                        gone = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                if !gone {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        });
        tx
    })
}
impl Drop for Link {
    fn drop(&mut self) {
        // (the window goes first: what it says then is said of one that is there)
        self.control = None;
        if let Some(r) = self.run.take() {
            let _ = reaper().send(r);
        }
    }
}
impl Link {
    pub fn start(wait: Duration) -> Result<Link> {
        Self::start_for(wait, 0, "")
    }
    /// With a channel for its window, when it is the instance of an effect that plays (not 0).
    pub fn start_for(wait: Duration, effect: Id, kind: &str) -> Result<Link> {
        reaper();
        let (mine, its) = UnixStream::pair()?;
        let mut c = helper()?;
        c.stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null()).stderr(Stdio::null());
        let mut second = None;
        if effect != 0 {
            let (a, b) = UnixStream::pair()?;
            a.set_write_timeout(Some(Duration::from_secs(1)))?;
            c.stdout(Stdio::from(OwnedFd::from(b))).env(wire::CONTROL, "1");
            second = Some(a);
        }
        let child = c.spawn().context("the helper for Audio Units does not start")?;
        // (it holds the other ends of the sockets: they have to close when the helper ends)
        drop(c);
        mine.set_read_timeout(Some(wait))?;
        mine.set_write_timeout(Some(wait))?;
        let control = second.map(|s| super::control::Control::start(effect, kind, s)).transpose()?;
        Ok(Link { run: Some((mine, child)), out: Vec::with_capacity(8 * wire::HOP + 16 + 12 * wire::EVENTS), buf: Vec::with_capacity(8 * wire::HOP + 1024), wait: Some(wait), control })
    }
    fn wait(&mut self, d: Duration) -> Result<()> {
        if self.wait != Some(d) {
            let (s, _) = self.run.as_ref().context("closed")?;
            s.set_read_timeout(Some(d))?;
            s.set_write_timeout(Some(d))?;
            self.wait = Some(d);
        }
        Ok(())
    }
    /// What went wrong, in words, when the helper is gone.
    fn gone(&mut self, e: pn_base::AnyError) -> pn_base::AnyError {
        let Some((_, c)) = &mut self.run else { return e };
        for _ in 0..20 {
            if let Ok(Some(s)) = c.try_wait() {
                return pn_base::anyhow!("the plug-in crashed ({s})");
            }
            let eof = e.downcast_ref::<std::io::Error>().is_some_and(|e| matches!(e.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset));
            if !eof {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        match e.downcast_ref::<std::io::Error>().map(|e| e.kind()) {
            Some(std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => pn_base::anyhow!("the plug-in does not answer"),
            _ => e,
        }
    }
    fn ask(&mut self, kind: u32, body: &[&[u8]]) -> Result<()> {
        let r = (|| -> Result<u32> {
            let (s, _) = self.run.as_mut().context("closed")?;
            wire::send(s, kind, body)?;
            wire::receive(s, &mut self.buf)
        })();
        match r {
            Ok(wire::OK) => Ok(()),
            Ok(wire::FAILED) => bail!("{}", String::from_utf8_lossy(&self.buf)),
            Ok(k) => bail!("the helper answered {k}"),
            Err(e) => Err(self.gone(e)),
        }
    }
    pub fn open(&mut self, id: &str, rate: u32, state: Option<&[u8]>) -> Result<Opened> {
        let state = state.unwrap_or_default();
        self.ask(wire::OPEN, &[&rate.to_le_bytes(), &(id.len() as u32).to_le_bytes(), id.as_bytes(), state])?;
        if let Some(c) = &self.control {
            c.opened()
        }
        serde_json::from_slice(&self.buf).context("the helper's answer")
    }
    /// As `open` told, but now.
    pub fn info(&mut self) -> Result<Opened> {
        self.ask(wire::INFO, &[])?;
        serde_json::from_slice(&self.buf).context("the helper's answer")
    }
    pub fn reset(&mut self) -> Result<()> {
        self.ask(wire::RESET, &[])
    }
    #[allow(dead_code)]
    pub fn state(&mut self) -> Result<Vec<u8>> {
        self.ask(wire::STATE, &[])?;
        Ok(self.buf.clone())
    }
    /// Chooses a factory preset and returns the state.
    pub fn preset(&mut self, number: i32) -> Result<Vec<u8>> {
        self.ask(wire::PRESET, &[&number.to_le_bytes()])?;
        Ok(self.buf.clone())
    }
    /// One block of at most `HOP` frames. No allocation once the buffers are there; one write and one read of a socket.
    pub fn process(&mut self, l: &[f32], r: &[f32], events: &[Event], ol: &mut [f32], or: &mut [f32], wait: Duration) -> Result<()> {
        self.wait(wait)?;
        let mut out = std::mem::take(&mut self.out);
        wire::pack(&mut out, l, r, events);
        let a = self.ask(wire::PROCESS, &[&out]);
        self.out = out;
        a?;
        let n = ol.len();
        ensure!(self.buf.len() == n * 8, "the helper returned {} bytes", self.buf.len());
        let w = self.buf.as_chunks::<4>().0;
        for (v, b) in ol.iter_mut().chain(or.iter_mut()).zip(w) {
            *v = f32::from_le_bytes(*b);
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn child(&self) -> u32 {
        self.run.as_ref().map_or(0, |r| r.1.id())
    }
}
