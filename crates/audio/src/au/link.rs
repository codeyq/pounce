//! A helper process with one plug-in in it.
use super::wire::{self, Event};
use super::{UnitParam, helper};
use crossbeam_channel::{Sender, unbounded};
use pn_base::{AnyError, Context, Id, Result, bail, ensure};
use std::io::ErrorKind;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Opened {
    /// Seconds.
    pub latency: f64,
    pub tail: f64,
    pub params: Vec<UnitParam>,
    pub presets: Vec<(i32, String)>,
    #[serde(default)]
    pub instrument: bool,
    /// It has a second input.
    #[serde(default)]
    pub keyed: bool,
}
impl Opened {
    /// What a plug-in says of itself may be no number: such a parameter begins at its lowest value, one without a range is left out, a latency is none.
    pub fn tidy(mut self) -> Opened {
        self.params.retain(|p| p.min.is_finite() && p.max.is_finite());
        for p in &mut self.params {
            for v in [&mut p.def, &mut p.value] {
                if !v.is_finite() {
                    *v = p.min
                }
            }
        }
        for v in [&mut self.latency, &mut self.tail] {
            if !v.is_finite() {
                *v = 0.0
            }
        }
        self
    }
}
/// Why a block has no sound.
#[derive(Debug)]
pub(crate) enum Trouble {
    /// The plug-in said an error, or gave what is no sound. It goes on: the next block may have one.
    Block(String),
    /// Its process ended by itself.
    Crashed(AnyError),
    /// It does not answer in time.
    Slow(AnyError),
    Other(AnyError),
}
impl From<Trouble> for AnyError {
    fn from(t: Trouble) -> AnyError {
        match t {
            Trouble::Block(s) => pn_base::anyhow!("{s}"),
            Trouble::Crashed(e) | Trouble::Slow(e) | Trouble::Other(e) => e,
        }
    }
}
pub(crate) const NO_SOUND: &str = "it gives what is no sound (numbers that are none, or 60 dB above full scale)";
/// A helper that is to end, with the effect that it was too slow for (when that was a crash, it is said).
struct Going {
    s: UnixStream,
    child: Child,
    slow: Option<&'static str>,
}
pub(crate) struct Link {
    /// Option only to hand it to the reaper.
    run: Option<(UnixStream, Child)>,
    out: Vec<u8>,
    buf: Vec<u8>,
    wait: Option<Duration>,
    /// Its window, for an instance that plays.
    control: Option<Arc<super::control::Control>>,
    /// The effect that it was too slow for.
    slow: Option<&'static str>,
    /// It said that it is late by another number of frames now.
    moves: bool,
}
/// Ends helpers away from the threads that make sound.
fn reaper() -> &'static Sender<Going> {
    static R: OnceLock<Sender<Going>> = OnceLock::new();
    R.get_or_init(|| {
        let (tx, rx) = unbounded::<Going>();
        let _ = std::thread::Builder::new().name("au-reaper".into()).spawn(move || {
            while let Ok(Going { s, mut child, slow }) = rx.recv() {
                // the helper ends by itself when nobody listens; one that hangs is ended
                drop(s);
                let mut gone = false;
                for _ in 0..50 {
                    match child.try_wait() {
                        Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                        end => {
                            gone = true;
                            // (it did not answer because it was crashing, which takes a while on a Mac that is busy)
                            if let (Some(kind), Ok(Some(st))) = (slow, end)
                                && st.signal().is_some()
                            {
                                super::fx::crashed(kind)
                            }
                            break;
                        }
                    }
                }
                if !gone {
                    let _ = child.kill();
                    let _ = child.wait();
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
        if let Some((s, child)) = self.run.take() {
            let _ = reaper().send(Going { s, child, slow: self.slow });
        }
    }
}
impl Link {
    pub fn start(wait: Duration) -> Result<Link> {
        Self::start_for(wait, 0, "")
    }
    /// The helper of the family of an effect ("au:", "vst3:").
    pub fn start_of(wait: Duration, kind: &str) -> Result<Link> {
        Self::start_for(wait, 0, kind)
    }
    /// With a channel for its window, when it is the instance of an effect that plays (not 0).
    pub fn start_for(wait: Duration, effect: Id, kind: &str) -> Result<Link> {
        reaper();
        let (mine, its) = UnixStream::pair()?;
        let mut c = if kind.starts_with(pn_model::plugins::VST3) { crate::vst3::helper()? } else { helper()? };
        c.stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null()).stderr(Stdio::null());
        let mut second = None;
        if effect != 0 {
            let (a, b) = UnixStream::pair()?;
            a.set_write_timeout(Some(Duration::from_secs(1)))?;
            c.stdout(Stdio::from(OwnedFd::from(b))).env(wire::CONTROL, "1");
            second = Some(a);
        }
        let child = c.spawn().context("the helper for plug-ins does not start")?;
        // (it holds the other ends of the sockets: they have to close when the helper ends)
        drop(c);
        mine.set_read_timeout(Some(wait))?;
        mine.set_write_timeout(Some(wait))?;
        let control = second.map(|s| super::control::Control::start(effect, kind, s)).transpose()?;
        Ok(Link { run: Some((mine, child)), out: Vec::with_capacity(16 * wire::HOP + 16 + 12 * wire::EVENTS), buf: Vec::with_capacity(8 * wire::HOP + 1024), wait: Some(wait), control, slow: None, moves: false })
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
    /// What went wrong when there is no answer.
    fn gone(&mut self, e: AnyError) -> Trouble {
        let kind = e.downcast_ref::<std::io::Error>().map(|e| e.kind());
        let Some((_, c)) = &mut self.run else { return Trouble::Other(e) };
        for _ in 0..20 {
            if let Ok(Some(s)) = c.try_wait() {
                return Trouble::Crashed(pn_base::anyhow!("the plug-in crashed ({s})"));
            }
            if !matches!(kind, Some(ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionReset)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        match kind {
            Some(ErrorKind::WouldBlock | ErrorKind::TimedOut) => Trouble::Slow(pn_base::anyhow!("the plug-in does not answer")),
            _ => Trouble::Other(e),
        }
    }
    fn ask(&mut self, kind: u32, body: &[&[u8]]) -> Result<(), Trouble> {
        let r = (|| -> Result<u32> {
            let (s, _) = self.run.as_mut().context("closed")?;
            wire::send(s, kind, body)?;
            wire::receive(s, &mut self.buf)
        })();
        match r {
            Ok(wire::OK) => Ok(()),
            Ok(wire::FAILED) => Err(Trouble::Block(String::from_utf8_lossy(&self.buf).into())),
            Ok(k) => Err(Trouble::Other(pn_base::anyhow!("the helper answered {k}"))),
            Err(e) => Err(self.gone(e)),
        }
    }
    /// It is given up because it was too slow for this effect.
    pub fn too_slow(&mut self, kind: &'static str) {
        self.slow = Some(kind)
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
        Ok(self.ask(wire::RESET, &[])?)
    }
    pub fn state(&mut self) -> Result<Vec<u8>> {
        self.ask(wire::STATE, &[])?;
        Ok(self.buf.clone())
    }
    /// The classes of a VST3 bundle (its helper loads it).
    pub fn scan(&mut self, bundle: &str) -> Result<Vec<crate::device::vst3::ClassEntry>> {
        self.ask(wire::SCAN, &[bundle.as_bytes()])?;
        serde_json::from_slice(&self.buf).context("the helper's answer")
    }
    /// Chooses a factory preset and returns the state.
    pub fn preset(&mut self, number: i32) -> Result<Vec<u8>> {
        self.ask(wire::PRESET, &[&number.to_le_bytes()])?;
        Ok(self.buf.clone())
    }
    /// It said while it played that it is late by another number of frames now (`late` takes that up).
    pub fn moves(&self) -> bool {
        self.moves
    }
    /// Takes up the latency that it says now: frames. What sounds in it is gone.
    pub fn late(&mut self, wait: Duration) -> Result<usize, Trouble> {
        self.moves = false;
        self.wait(wait).map_err(Trouble::Other)?;
        self.ask(wire::LATE, &[])?;
        let n = self.buf.as_array::<4>().map(|b| u32::from_le_bytes(*b));
        Ok(n.ok_or_else(|| Trouble::Other(pn_base::anyhow!("the helper's answer")))?.min(20 * 192_000) as usize)
    }
    /// One block of at most `HOP` frames. No allocation once the buffers are there; one write and one read of a socket. What is no sound is an error, and
    /// the block is silent.
    pub fn process(&mut self, l: &[f32], r: &[f32], events: &[Event], ol: &mut [f32], or: &mut [f32], wait: Duration) -> Result<(), Trouble> {
        self.process_keyed(l, r, None, events, ol, or, wait)
    }
    /// With what its second input hears.
    #[allow(clippy::too_many_arguments)]
    pub fn process_keyed(&mut self, l: &[f32], r: &[f32], key: wire::Key, events: &[Event], ol: &mut [f32], or: &mut [f32], wait: Duration) -> Result<(), Trouble> {
        let a = self.exchange(l, r, key, events, ol, or, wait);
        if a.is_err() {
            ol.fill(0.0);
            or.fill(0.0);
        }
        a
    }
    #[allow(clippy::too_many_arguments)]
    fn exchange(&mut self, l: &[f32], r: &[f32], key: wire::Key, events: &[Event], ol: &mut [f32], or: &mut [f32], wait: Duration) -> Result<(), Trouble> {
        self.wait(wait).map_err(Trouble::Other)?;
        let mut out = std::mem::take(&mut self.out);
        wire::pack(&mut out, l, r, key, events);
        let a = self.ask(wire::PROCESS, &[&out]);
        self.out = out;
        a?;
        let n = ol.len();
        let w = self.buf.as_chunks::<4>().0;
        // (four bytes more: it is late by another number of frames than before)
        match self.buf.len() as i64 - n as i64 * 8 {
            0 => {}
            4 => self.moves = true,
            _ => return Err(Trouble::Other(pn_base::anyhow!("the helper returned {} bytes", self.buf.len()))),
        }
        for (v, b) in ol.iter_mut().chain(or.iter_mut()).zip(w) {
            *v = f32::from_le_bytes(*b);
        }
        // (asked on this side: whatever the helper has become, nothing else reaches the mix)
        if wire::is_sound(ol) && wire::is_sound(or) { Ok(()) } else { Err(Trouble::Block(NO_SOUND.into())) }
    }
    #[cfg(test)]
    pub fn child(&self) -> u32 {
        self.run.as_ref().map_or(0, |r| r.1.id())
    }
}
