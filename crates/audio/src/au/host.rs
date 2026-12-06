//! The helper process: one plug-in, a socket on standard input. It ends when the other side closes.
use super::hand::Mouth;
use super::link::Opened;
use super::wire::{self, Event};
use crate::device::unit::{Unit, UnitParam};
use pn_base::{Context, Result, bail, ensure};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Sender, TryRecvError, channel};

/// A value that the test units and their hands share.
type Shared = Arc<AtomicU32>;
fn get(v: &Shared) -> f32 {
    f32::from_bits(v.load(Relaxed))
}
fn put(v: &Shared, x: f32) {
    v.store(x.to_bits(), Relaxed)
}
/// Units that only exist for tests (`POUNCE_AU_TEST`): they fail in every way a plug-in can, and have windows in which a hand turns knobs.
enum Fake {
    Gain { db: Shared },
    /// What it does is no parameter: it is in its state alone.
    Secret { db: Shared },
    /// Late by 100 frames, which it says; `test:moves` by 300 more after 60 blocks, or by fewer.
    Late { ring: Vec<[f32; 2]>, at: usize, then: Option<(u32, usize)> },
    /// A compressor that a second input drives: the sound is as much quieter as that is loud, at once.
    Keyed,
    Crash { left: u32 },
    Hang { left: u32 },
    Nan,
    /// Half as loud, and no sound for `n` blocks after `left` of them: it says an error, or gives one number that is none, or 180 dB above full scale.
    Fails { left: u32, n: u32, how: &'static str },
}
impl Fake {
    fn open(id: &str) -> Option<Fake> {
        std::env::var_os("POUNCE_AU_TEST")?;
        Some(match id {
            "test:gain" | "test:window_crash" | "test:window_hang" | "test:closes" | "test:slow" | "test:slower" | "test:refuses" => Fake::Gain { db: Default::default() },
            "test:secret" => Fake::Secret { db: Default::default() },
            "test:late" => Fake::Late { ring: vec![[0.0; 2]; 100], at: 0, then: None },
            "test:moves" => Fake::Late { ring: vec![[0.0; 2]; 100], at: 0, then: Some((60, 400)) },
            "test:moves_less" => Fake::Late { ring: vec![[0.0; 2]; 100], at: 0, then: Some((60, 90)) },
            "test:keyed" => Fake::Keyed,
            "test:crash" => Fake::Crash { left: 60 },
            "test:crash_at_once" => Fake::Crash { left: 0 },
            "test:hang" => Fake::Hang { left: 60 },
            "test:nan" => Fake::Nan,
            "test:error_once" => Fake::Fails { left: 60, n: 1, how: "error" },
            "test:nan_once" => Fake::Fails { left: 60, n: 1, how: "nan" },
            "test:loud_once" => Fake::Fails { left: 60, n: 1, how: "loud" },
            "test:loud" => Fake::Fails { left: 60, n: u32::MAX, how: "loud" },
            _ => return None,
        })
    }
    /// Some take their time where they are to play (they are asked for their window before they are open), and one does not open there.
    fn enter(id: &str) -> Result<()> {
        if std::env::var_os("POUNCE_AU_TEST").is_some() {
            match id {
                "test:slow" => std::thread::sleep(std::time::Duration::from_millis(700)),
                "test:slower" => std::thread::sleep(std::time::Duration::from_secs(3600)),
                "test:refuses" => bail!("refused"),
                _ => {}
            }
        }
        Ok(())
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], key: wire::Key) -> Result<()> {
        match self {
            Fake::Keyed => {
                for (v, k) in [l, r].into_iter().zip(key.iter().flatten()) {
                    v.iter_mut().zip(*k).for_each(|(v, k)| *v *= (1.0 - k.abs()).max(0.0));
                }
            }
            Fake::Gain { db } | Fake::Secret { db } => {
                let g = crate::dsp::math::lin(get(db));
                l.iter_mut().chain(r).for_each(|v| *v *= g);
            }
            Fake::Late { ring, at, then } => {
                if let Some((left, _)) = then {
                    *left = left.saturating_sub(1)
                }
                for (a, b) in l.iter_mut().zip(r) {
                    let x = std::mem::replace(&mut ring[*at], [*a, *b]);
                    (*a, *b) = (x[0], x[1]);
                    *at = (*at + 1) % ring.len();
                }
            }
            Fake::Crash { left } => {
                if *left == 0 {
                    std::process::abort()
                }
                *left -= 1;
            }
            Fake::Hang { left } => {
                while *left == 0 {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
                *left -= 1;
            }
            Fake::Nan => l.fill(f32::NAN),
            Fake::Fails { left, n, how } => {
                l.iter_mut().chain(&mut *r).for_each(|v| *v *= 0.5);
                if *left > 0 {
                    *left -= 1
                } else if *n > 0 {
                    *n -= 1;
                    match *how {
                        "error" => bail!("the unit said -50"),
                        "nan" => r[7] = f32::NAN,
                        _ => l[100..].fill(1e9),
                    }
                }
            }
        }
        Ok(())
    }
    fn params(&self) -> Vec<UnitParam> {
        match self {
            Fake::Gain { db } => vec![UnitParam { id: 3, name: "Gain".into(), unit: "dB".into(), min: -60.0, max: 12.0, def: 0.0, value: get(db), choices: vec![], toggle: false, writable: true }],
            _ => vec![],
        }
    }
}
enum Plug {
    Real(Unit),
    Fake(Fake),
}
impl Plug {
    fn open(id: &str, rate: u32, state: &[u8]) -> Result<Plug> {
        if let Some(f) = Fake::open(id) {
            if let (Fake::Gain { db } | Fake::Secret { db }, Some(b)) = (&f, state.as_array::<4>()) {
                put(db, f32::from_le_bytes(*b));
            }
            return Ok(Plug::Fake(f));
        }
        let mut u = Unit::open(id, rate as f64, wire::HOP)?;
        if !state.is_empty() {
            u.set_state(state)?;
        }
        Ok(Plug::Real(u))
    }
    fn opened(&self) -> Opened {
        self.says().tidy()
    }
    fn says(&self) -> Opened {
        match self {
            Plug::Real(u) => Opened { latency: u.latency(), tail: u.tail(), params: u.params(), presets: u.presets(), instrument: false, keyed: u.keyed() },
            Plug::Fake(f) => Opened { latency: if let Fake::Late { ring, .. } = f { ring.len() as f64 / 48000.0 } else { 0.0 }, params: f.params(), keyed: matches!(f, Fake::Keyed), ..Default::default() },
        }
    }
    fn set(&mut self, id: u32, v: f32) {
        match self {
            Plug::Real(u) => u.set(id, v),
            Plug::Fake(Fake::Gain { db }) if id == 3 => put(db, v),
            Plug::Fake(_) => {}
        }
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], key: wire::Key) -> Result<()> {
        match self {
            Plug::Real(u) => u.process_keyed(l, r, key),
            Plug::Fake(f) => f.process(l, r, key),
        }
    }
    /// It is late by another number of frames than it said before.
    fn moves(&self) -> bool {
        match self {
            Plug::Real(u) => u.moves(),
            Plug::Fake(Fake::Late { then: Some((0, _)), .. }) => true,
            Plug::Fake(_) => false,
        }
    }
    /// Takes that up: frames.
    fn late(&mut self, rate: u32) -> u32 {
        match self {
            Plug::Real(u) => {
                u.reset();
                (u.latency() * rate as f64).round() as u32
            }
            Plug::Fake(Fake::Late { ring, at, then }) => {
                if let Some((0, n)) = then.take_if(|t| t.0 == 0) {
                    (*ring, *at) = (vec![[0.0; 2]; n], 0)
                }
                ring.len() as u32
            }
            Plug::Fake(_) => 0,
        }
    }
    fn reset(&mut self) {
        match self {
            Plug::Real(u) => u.reset(),
            Plug::Fake(Fake::Late { ring, at, .. }) => {
                ring.fill([0.0; 2]);
                *at = 0;
            }
            Plug::Fake(_) => {}
        }
    }
    fn state(&self) -> Result<Vec<u8>> {
        self.seat().state()
    }
    fn seat(&self) -> Seat {
        match self {
            Plug::Real(u) => Seat::Real(u.seat()),
            Plug::Fake(Fake::Gain { db }) => Seat::Gain(db.clone()),
            Plug::Fake(Fake::Secret { db }) => Seat::Secret(db.clone()),
            Plug::Fake(_) => Seat::None,
        }
    }
}
/// What the window has of the plug-in that another thread makes sound with.
#[derive(Clone)]
enum Seat {
    Real(crate::device::unit::UnitSeat),
    Gain(Shared),
    Secret(Shared),
    None,
}
impl Seat {
    fn state(&self) -> Result<Vec<u8>> {
        Ok(match self {
            Seat::Real(u) => u.state()?,
            Seat::Gain(db) | Seat::Secret(db) => get(db).to_le_bytes().to_vec(),
            Seat::None => vec![],
        })
    }
    fn set(&self, id: u32, v: f32) {
        match self {
            Seat::Real(u) => u.set(id, v),
            Seat::Gain(db) if id == 3 => put(db, v),
            _ => {}
        }
    }
    fn values(&self) -> Vec<(u32, f32)> {
        match self {
            Seat::Real(u) => u.values(),
            Seat::Gain(db) => vec![(3, get(db))],
            _ => vec![],
        }
    }
}
/// A window, or a hand that does what somebody would do in one. `turn` does a little of its work and says whether it is still open.
trait Face {
    fn turn(&mut self) -> bool;
}
/// What happens in the windows of the test units.
struct Hand {
    id: String,
    db: Shared,
    mouth: Mouth,
    step: usize,
}
impl Face for Hand {
    fn turn(&mut self) -> bool {
        std::thread::sleep(std::time::Duration::from_millis(4));
        self.step += 1;
        match self.id.as_str() {
            "test:window_crash" => std::process::abort(),
            "test:window_hang" => loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            },
            "test:secret" => put(&self.db, -20.0),
            // two moves of a knob, a while apart: down by one decibel a step
            _ => match self.step {
                5 | 25 => self.mouth.begin(3),
                n @ (6..=11 | 26..=31) => {
                    let v = if n < 20 { 5.0 - n as f32 } else { 19.0 - n as f32 };
                    put(&self.db, v);
                    self.mouth.value(3, v)
                }
                12 | 32 => self.mouth.end(3),
                40 if self.id == "test:closes" => return false,
                _ => {}
            },
        }
        true
    }
}
fn face(id: &str, seat: &Seat, mouth: &Mouth) -> Option<Box<dyn Face>> {
    match seat {
        Seat::Real(u) => crate::device::view::open(u, mouth.clone().into_says()).map(|w| Box::new(w) as Box<dyn Face>),
        Seat::Gain(db) | Seat::Secret(db) => Some(Box::new(Hand { id: id.into(), db: db.clone(), mouth: mouth.clone(), step: 0 })),
        Seat::None => None,
    }
}
impl Face for crate::device::view::Window {
    fn turn(&mut self) -> bool {
        self.pump()
    }
}
/// A plug-in that hangs must not outlive the program that started it: nobody would read the socket then.
pub(crate) fn end_with_parent() {
    let parent = std::os::unix::process::parent_id();
    let _ = std::thread::Builder::new().name("parent".into()).spawn(move || {
        while parent > 1 && std::os::unix::process::parent_id() == parent {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        crate::device::unit::leave();
    });
}
/// Serves until the other side is gone.
pub fn run() -> Result<()> {
    let s = UnixStream::from(crate::device::unit::take_stdin().context("standard input")?);
    s.set_read_timeout(None).context("this program is started by Pounce, not by hand")?;
    end_with_parent();
    if std::env::var_os(wire::CONTROL).is_none() {
        crate::device::promote_thread(10.0, 5.0);
        return serve(s, &mut |id, rate, state| Plug::open(id, rate, state));
    }
    // what plug-ins print goes nowhere, not into the second channel
    let second = crate::device::unit::take_stdout().context("standard output")?;
    with_window(s, UnixStream::from(second))
}
/// What the thread of the windows is asked.
enum Work {
    Open(String, u32, Vec<u8>, Sender<Result<Plug>>),
    Show,
    Hide,
    Set(u32, f32),
    /// Nobody listens any more.
    Quit,
}
/// Sound on a thread of its own; this one opens the plug-in and has its window.
fn with_window(s: UnixStream, second: UnixStream) -> Result<()> {
    let (tx, rx) = channel::<Work>();
    let mouth = Mouth::new(second.try_clone()?);
    let asks = tx.clone();
    std::thread::Builder::new().name("sound".into()).spawn(move || {
        crate::device::promote_thread(10.0, 5.0);
        let _ = serve(s, &mut |id, rate, state| {
            Fake::enter(id)?;
            let (back, answer) = channel();
            asks.send(Work::Open(id.into(), rate, state.to_vec(), back)).context("closed")?;
            answer.recv().context("closed")?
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
    let mut here: Option<(String, u32, Seat)> = None;
    // the window, and what the plug-in remembered when it was opened
    let mut open: Option<(Box<dyn Face>, Vec<u8>)> = None;
    loop {
        let work = match &mut open {
            None => rx.recv().ok(),
            Some((f, _)) => match f.turn() {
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
                drop(open.take());
                return Ok(());
            }
            Some(Work::Open(id, rate, state, back)) => {
                let p = Plug::open(&id, rate, &state);
                if let Ok(p) = &p {
                    here = Some((id, rate, p.seat()));
                }
                let _ = back.send(p);
            }
            Some(Work::Set(p, v)) => {
                if let Some((_, _, seat)) = &here {
                    seat.set(p, v)
                }
            }
            Some(Work::Show) if open.is_some() => mouth.shown(true),
            Some(Work::Show) => {
                let made = here.as_ref().and_then(|(id, _, seat)| Some((face(id, seat, &mouth)?, seat.state().unwrap_or_default())));
                mouth.shown(made.is_some());
                open = made;
            }
            Some(Work::Hide) => {
                let Some((f, before)) = open.take() else { continue };
                drop(f);
                let state = here.as_ref().and_then(|(id, rate, seat)| beside(id, *rate, seat, &before));
                mouth.closed(state.as_deref());
            }
        }
    }
}
/// The state of the plug-in, when something in it is another that is no parameter: one that remembers what it did before and has its values now is asked.
fn beside(id: &str, rate: u32, seat: &Seat, before: &[u8]) -> Option<Vec<u8>> {
    let now = seat.state().ok().filter(|s| s != before)?;
    let mut other = Plug::open(id, rate, before).ok()?;
    seat.values().into_iter().for_each(|(p, v)| other.set(p, v));
    (other.state().ok()? != now).then_some(now)
}
fn serve(mut s: UnixStream, open: &mut dyn FnMut(&str, u32, &[u8]) -> Result<Plug>) -> Result<()> {
    let (mut buf, mut out) = (vec![], Vec::with_capacity(8 * wire::HOP));
    let (mut events, mut l, mut r, mut k): (Vec<Event>, Vec<f32>, Vec<f32>, [Vec<f32>; 2]) = Default::default();
    let mut plug: Option<Plug> = None;
    let mut at_rate = 48000;
    loop {
        let Ok(kind) = wire::receive(&mut s, &mut buf) else { return Ok(()) };
        let mut answer = || -> Result<()> {
            out.clear();
            match kind {
                wire::OPEN => {
                    ensure!(buf.len() >= 8, "short message");
                    let word = |i: usize| u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
                    let (rate, n) = (word(0), word(4) as usize);
                    ensure!(buf.len() >= 8 + n, "short message");
                    let p = open(std::str::from_utf8(&buf[8..8 + n])?, rate, &buf[8 + n..])?;
                    out.extend(serde_json::to_vec(&p.opened())?);
                    (plug, at_rate) = (Some(p), rate);
                }
                wire::PROCESS => {
                    let p = plug.as_mut().context("nothing is open")?;
                    wire::unpack(&buf, &mut events, &mut l, &mut r, &mut k)?;
                    let n = l.len();
                    ensure!(n > 0 && n <= wire::HOP, "bad block");
                    let (mut at, mut e) = (0, 0);
                    while at < n {
                        while e < events.len() && events[e].frame as usize <= at {
                            p.set(events[e].id, events[e].value);
                            e += 1;
                        }
                        let end = events.get(e).map_or(n, |x| (x.frame as usize).clamp(at + 1, n));
                        let key = (!k[0].is_empty()).then(|| [&k[0][at..end], &k[1][at..end]]);
                        p.process(&mut l[at..end], &mut r[at..end], key)?;
                        at = end;
                    }
                    for v in l.iter().chain(&r) {
                        out.extend((if v.is_finite() { *v } else { 0.0 }).to_le_bytes());
                    }
                    ensure!(l.iter().chain(&r).all(|v| v.is_finite()), "it produces numbers that are none");
                    if p.moves() {
                        out.extend([0; 4]);
                    }
                }
                wire::LATE => out.extend(plug.as_mut().context("nothing is open")?.late(at_rate).to_le_bytes()),
                wire::INFO => out.extend(serde_json::to_vec(&plug.as_ref().context("nothing is open")?.opened())?),
                wire::RESET => plug.as_mut().context("nothing is open")?.reset(),
                wire::STATE => out = plug.as_ref().context("nothing is open")?.state()?,
                wire::PRESET => {
                    let n = i32::from_le_bytes(*buf.as_array::<4>().context("short message")?);
                    match plug.as_mut().context("nothing is open")? {
                        Plug::Real(u) => u.set_preset(n)?,
                        Plug::Fake(_) => bail!("no presets"),
                    }
                    out = plug.as_ref().context("nothing is open")?.state()?;
                }
                k => bail!("unknown message {k}"),
            }
            Ok(())
        };
        let a = answer();
        let sent = match &a {
            Ok(()) => wire::send(&mut s, wire::OK, &[&out]),
            Err(e) => wire::send(&mut s, wire::FAILED, &[format!("{e:#}").as_bytes()]),
        };
        if sent.is_err() {
            return Ok(());
        }
    }
}
