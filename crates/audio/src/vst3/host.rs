//! The helper process of VST 3 plug-ins (`pounce-vst3-host`): one plug-in, a socket on standard input, the messages of `crate::au::wire`.
//! It ends when the other side closes. Without a second channel everything happens on one thread. With it (a plug-in that plays and may
//! show its editor) the main thread has the controller and the window, and a thread of its own the sound: the sound never waits for the window.
use super::presets;
use crate::au::hand::Mouth;
use crate::au::link::Opened;
use crate::au::wire::{self, Event};
use crate::device::vst3::{Edit, Module, Plugin, view};
use parking_lot::Mutex;
use pn_base::{Context, Result, bail, ensure};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Sender, TryRecvError, channel};

/// "cid@bundle".
fn parse(address: &str) -> Result<(String, PathBuf)> {
    let (cid, path) = address.split_once('@').with_context(|| format!("'{address}' is no VST3 plug-in"))?;
    Ok((cid.into(), path.into()))
}
/// The plug-in, with what is known of it.
struct Plug {
    p: Plugin,
    address: String,
    rate: u32,
    vendor: String,
    name: String,
}
impl Plug {
    fn open(address: &str, rate: u32, state: &[u8]) -> Result<Plug> {
        let (cid, path) = parse(address)?;
        let module = Module::load(&path)?;
        let c = module.classes().into_iter().find(|c| c.cid == cid).with_context(|| format!("{} has no class {cid}", path.display()))?;
        drop(module);
        let mut p = Plugin::open(&path, &cid, rate as f64, wire::HOP)?;
        if !state.is_empty() {
            p.set_state(state)?;
        }
        Ok(Plug { p, address: address.into(), rate, vendor: c.vendor, name: c.name })
    }
    fn files(&self) -> Vec<(String, PathBuf)> {
        let cid = parse(&self.address).map(|a| a.0).unwrap_or_default();
        presets::files(&self.vendor, &self.name, &cid)
    }
    fn opened(&self) -> Opened {
        let r = self.rate as f64;
        let programs = self.p.programs().iter().enumerate().map(|(i, n)| (i as i32, n.clone()));
        let files = self.files().into_iter().enumerate().map(|(i, f)| ((self.p.programs().len() + i) as i32, f.0));
        Opened {
            latency: self.p.latency() as f64 / r,
            tail: self.p.tail() as f64 / r,
            params: self.p.params(),
            presets: programs.chain(files).collect(),
            instrument: self.p.instrument(),
            keyed: self.p.keyed(),
        }
        .tidy()
    }
    /// A block with the changes of the wire: parameters, and notes (marked in their frame).
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        key: wire::Key,
        events: &[Event],
        changes: &mut Vec<(u32, u32, f32)>,
        notes: &mut Vec<(u32, u8, u8, f32)>,
    ) -> Result<()> {
        changes.clear();
        notes.clear();
        for e in events {
            if e.frame & wire::NOTE != 0 {
                notes.push((e.frame & !wire::NOTE, (e.id >> 8) as u8 & 0xF, e.id as u8 & 0x7F, e.value.clamp(0.0, 1.0)));
            } else {
                changes.push((e.frame, e.id, e.value));
            }
        }
        notes.sort_by_key(|n| n.0);
        self.p.process_keyed(l, r, key, changes, notes)
    }
    fn flush(&mut self) -> Result<()> {
        self.p.process(&mut [], &mut [], &[], &[])
    }
    /// Chooses a preset: a program of its list, then its preset files. Returns the state.
    fn preset(&mut self, n: i32) -> Result<Vec<u8>> {
        ensure!(n >= 0, "no preset has the number {n}");
        let programs = self.p.programs().len();
        if (n as usize) < programs {
            self.p.program(n as usize)?;
        } else {
            let files = self.files();
            let (_, f) = files
                .get(n as usize - programs)
                .with_context(|| format!("no preset has the number {n}: there are {}", programs + files.len()))?;
            let parts = presets::read(f)?;
            self.p.set_parts(&parts.component, parts.controller.as_deref())?;
        }
        self.flush()?;
        self.p.mirror();
        self.p.state()
    }
}
/// What the plug-in is asked; the answer is the body of OK.
enum Ask {
    Info,
    State,
    Preset(i32),
}
fn answer(p: &mut Plug, a: Ask) -> Result<Vec<u8>> {
    Ok(match a {
        Ask::Info => serde_json::to_vec(&p.opened())?,
        Ask::State => p.p.state()?,
        Ask::Preset(n) => p.preset(n)?,
    })
}
/// Serves until the other side is gone.
pub fn run() -> Result<()> {
    let s = UnixStream::from(crate::device::unit::take_stdin().context("standard input")?);
    s.set_read_timeout(None).context("this program is started by Pounce, not by hand")?;
    crate::au::host::end_with_parent();
    if std::env::var_os(wire::CONTROL).is_none() {
        crate::device::promote_thread(10.0, 5.0);
        let mut here: Option<Plug> = None;
        return serve(s, &mut |m: Msg| match m {
            Msg::Open(a, rate, state) => {
                here = None;
                let p = Plug::open(&a, rate, &state)?;
                let o = serde_json::to_vec(&p.opened())?;
                here = Some(p);
                Ok(o)
            }
            Msg::Ask(a) => answer(here.as_mut().context("nothing is open")?, a),
            Msg::Process(f) => {
                let p = here.as_mut().context("nothing is open")?;
                f(p)?;
                p.p.mirror();
                Ok(vec![])
            }
        });
    }
    let second = crate::device::unit::take_stdout().context("standard output")?;
    with_window(s, UnixStream::from(second))
}
/// What `serve` hands to whoever has the plug-in.
enum Msg<'a> {
    Open(String, u32, Vec<u8>),
    Ask(Ask),
    /// Sound (and reset): on the thread of the sound, with the plug-in.
    Process(&'a mut dyn FnMut(&mut Plug) -> Result<()>),
}
fn serve(mut s: UnixStream, with: &mut dyn FnMut(Msg) -> Result<Vec<u8>>) -> Result<()> {
    let (mut buf, mut out) = (vec![], Vec::with_capacity(8 * wire::HOP));
    let (mut events, mut l, mut r, mut k): (Vec<Event>, Vec<f32>, Vec<f32>, [Vec<f32>; 2]) = Default::default();
    let (mut changes, mut notes) = (Vec::with_capacity(wire::EVENTS), Vec::with_capacity(wire::EVENTS));
    loop {
        let Ok(kind) = wire::receive(&mut s, &mut buf) else { return Ok(()) };
        out.clear();
        let a = (|| -> Result<()> {
            match kind {
                wire::OPEN => {
                    ensure!(buf.len() >= 8, "short message");
                    let word = |i: usize| u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                    let (rate, n) = (word(0), word(4) as usize);
                    ensure!(buf.len() >= 8 + n, "short message");
                    out = with(Msg::Open(std::str::from_utf8(&buf[8..8 + n])?.into(), rate, buf[8 + n..].to_vec()))?;
                }
                wire::SCAN => {
                    let m = Module::load(std::path::Path::new(std::str::from_utf8(&buf)?))?;
                    out = serde_json::to_vec(&m.classes())?;
                }
                wire::PROCESS => {
                    wire::unpack(&buf, &mut events, &mut l, &mut r, &mut k)?;
                    let n = l.len();
                    ensure!(n > 0 && n <= wire::HOP, "bad block");
                    let mut moves = false;
                    with(Msg::Process(&mut |p| {
                        let key = (!k[0].is_empty()).then(|| [&k[0][..], &k[1][..]]);
                        p.process(&mut l, &mut r, key, &events, &mut changes, &mut notes)?;
                        moves = p.p.latency_changed();
                        Ok(())
                    }))?;
                    for v in l.iter().chain(&r) {
                        out.extend((if v.is_finite() { *v } else { 0.0 }).to_le_bytes());
                    }
                    ensure!(l.iter().chain(&r).all(|v| v.is_finite()), "it produces numbers that are none");
                    if moves {
                        out.extend([0; 4]);
                    }
                }
                wire::LATE => {
                    let mut n = 0;
                    with(Msg::Process(&mut |p| {
                        // (deactivated and activated: then it may be asked, as the SDK says)
                        p.p.reset();
                        p.p.latency_changed();
                        n = p.p.latency();
                        Ok(())
                    }))?;
                    out.extend(n.to_le_bytes());
                }
                wire::RESET => {
                    with(Msg::Process(&mut |p| {
                        p.p.reset();
                        Ok(())
                    }))?;
                }
                wire::INFO => out = with(Msg::Ask(Ask::Info))?,
                wire::STATE => out = with(Msg::Ask(Ask::State))?,
                wire::PRESET => out = with(Msg::Ask(Ask::Preset(i32::from_le_bytes(*buf.as_array::<4>().context("short message")?))))?,
                k => bail!("unknown message {k}"),
            }
            Ok(())
        })();
        let sent = match &a {
            Ok(()) => wire::send(&mut s, wire::OK, &[&out]),
            Err(e) => wire::send(&mut s, wire::FAILED, &[format!("{e:#}").as_bytes()]),
        };
        if sent.is_err() {
            return Ok(());
        }
    }
}
/// What the main thread is asked.
enum Work {
    Open(String, u32, Vec<u8>, Sender<Result<Vec<u8>>>),
    Ask(Ask, Sender<Result<Vec<u8>>>),
    /// The processor has values that the controller is to have.
    Mirror,
    Show,
    Hide,
    Set(u32, f32),
    Quit,
}
type Shared = Arc<Mutex<Option<Plug>>>;
/// What a window that is open has: it, the state when it opened, the values it was last told of.
struct Open {
    w: view::Window,
    before: Vec<u8>,
}
fn with_window(s: UnixStream, second: UnixStream) -> Result<()> {
    let (tx, rx) = channel::<Work>();
    let mouth = Mouth::new(second.try_clone()?);
    let shared: Shared = Arc::new(Mutex::new(None));
    // one Mirror at a time is asked for: the sound does not fill the queue of the window
    let mirroring = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (asks, plug, asked) = (tx.clone(), shared.clone(), mirroring.clone());
    std::thread::Builder::new().name("sound".into()).spawn(move || {
        crate::device::promote_thread(10.0, 5.0);
        let _ = serve(s, &mut |m: Msg| {
            let (back, got) = channel();
            match m {
                Msg::Open(a, rate, state) => asks.send(Work::Open(a, rate, state, back)).ok().context("closed")?,
                Msg::Ask(a) => asks.send(Work::Ask(a, back)).ok().context("closed")?,
                Msg::Process(f) => {
                    let mut g = plug.lock();
                    let p = g.as_mut().context("nothing is open")?;
                    f(p)?;
                    let more = p.p.mirrors();
                    drop(g);
                    if more && !asked.swap(true, std::sync::atomic::Ordering::AcqRel) {
                        let _ = asks.send(Work::Mirror);
                    }
                    return Ok(vec![]);
                }
            }
            got.recv().context("closed")?
        });
        let _ = asks.send(Work::Quit);
        // a window that hangs does not keep the helper
        std::thread::sleep(std::time::Duration::from_secs(2));
        crate::device::unit::leave();
    })?;
    std::thread::Builder::new().name("window".into()).spawn(move || {
        let (mut second, mut buf) = (second, vec![]);
        while let Ok(k) = wire::receive(&mut second, &mut buf) {
            let w = match k {
                wire::SHOW => Work::Show,
                wire::HIDE => Work::Hide,
                wire::SET if buf.len() == 8 => {
                    let word = |i: usize| u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                    let v = f32::from_bits(word(4));
                    if !v.is_finite() {
                        continue;
                    }
                    Work::Set(word(0), v)
                }
                _ => continue,
            };
            if tx.send(w).is_err() {
                return;
            }
        }
        let _ = tx.send(Work::Hide);
    })?;
    let mut open: Option<Open> = None;
    loop {
        let work = match &mut open {
            None => rx.recv().ok(),
            Some(o) => match o.w.pump() {
                true => match rx.try_recv() {
                    Ok(w) => Some(w),
                    Err(TryRecvError::Empty) => continue,
                    Err(_) => None,
                },
                false => Some(Work::Hide),
            },
        };
        match work {
            None | Some(Work::Quit) => {
                if let Some(o) = open.take() {
                    let mut g = shared.lock();
                    if let Some(p) = g.as_mut() {
                        o.w.close(&mut p.p)
                    }
                }
                return Ok(());
            }
            Some(Work::Open(a, rate, state, back)) => {
                if let Some(o) = open.take() {
                    let mut g = shared.lock();
                    if let Some(p) = g.as_mut() {
                        o.w.close(&mut p.p)
                    }
                }
                *shared.lock() = None;
                let r = Plug::open(&a, rate, &state).and_then(|p| {
                    let o = serde_json::to_vec(&p.opened())?;
                    let m = mouth.clone();
                    let plain = p.p.converter();
                    p.p.on_edit(Box::new(move |e| match e {
                        Edit::Begin(id) => m.begin(id),
                        Edit::Perform(id, n) => m.value(id, plain(id, n)),
                        Edit::End(id) => m.end(id),
                    }));
                    *shared.lock() = Some(p);
                    Ok(o)
                });
                let _ = back.send(r);
            }
            Some(Work::Ask(a, back)) => {
                let mut g = shared.lock();
                let r = g.as_mut().context("nothing is open").and_then(|p| answer(p, a));
                let _ = back.send(r);
            }
            Some(Work::Mirror) => {
                mirroring.store(false, std::sync::atomic::Ordering::Release);
                if let Some(p) = shared.lock().as_mut() {
                    p.p.mirror()
                }
            }
            Some(Work::Set(id, v)) => {
                if let Some(p) = shared.lock().as_mut() {
                    p.p.set(id, v)
                }
            }
            Some(Work::Show) if open.is_some() => mouth.shown(true),
            Some(Work::Show) => {
                let mut g = shared.lock();
                let made = g.as_mut().and_then(|p| {
                    let before = p.p.state().unwrap_or_default();
                    let title = p.name.clone();
                    Some(Open { w: view::open(&mut p.p, &title)?, before })
                });
                mouth.shown(made.is_some());
                open = made;
            }
            Some(Work::Hide) => {
                let Some(o) = open.take() else { continue };
                let mut g = shared.lock();
                let state = g.as_mut().and_then(|p| {
                    o.w.close(&mut p.p);
                    beside(p, &o.before)
                });
                drop(g);
                mouth.closed(state.as_deref());
            }
        }
        // values that the plug-in changed by itself (a program of its own window)
        if let Some(p) = shared.lock().as_mut().filter(|p| p.p.values_changed()) {
            for (id, v) in p.p.values() {
                mouth.value(id, v)
            }
        }
    }
}
/// The state of the plug-in, when something in it is another that is no parameter: another instance that remembers what it did before and has
/// its values now is asked.
fn beside(p: &mut Plug, before: &[u8]) -> Option<Vec<u8>> {
    p.flush().ok()?;
    let now = p.p.state().ok().filter(|s| s != before)?;
    let mut other = Plug::open(&p.address, p.rate, before).ok()?;
    p.p.normalized().into_iter().for_each(|(id, v)| other.p.set_normalized(id, v));
    other.flush().ok()?;
    (other.p.state().ok()? != now).then_some(now)
}
