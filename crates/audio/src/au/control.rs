//! The second channel to the helper of a plug-in that plays: its window, and what is turned in it. The mix thread has nothing to do with it and never waits for
//! it: sound goes over the first channel. Window and sound are the same instance, so what its window shows is what is heard.
use super::wire;
use parking_lot::Mutex;
use pn_base::{Context, Id, Result, ensure};
use std::collections::HashMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, OnceLock, Weak};

/// What a window says.
#[derive(Clone, Debug, PartialEq)]
pub enum Say {
    /// It is there; false: the plug-in has none.
    Shown(bool),
    /// A parameter is taken hold of, has a new value, is let go.
    Begin(u32),
    Value(u32, f32),
    End(u32),
    /// It is closed. What the plug-in remembers, where something was changed in it that is no parameter.
    Closed(Option<Vec<u8>>),
    /// The helper is gone, and the window with it.
    Gone,
}
/// What was said: of which effect (id in the project, type), what.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub effect: Id,
    pub kind: String,
    pub say: Say,
}
#[derive(Default)]
struct Book {
    open: HashMap<Id, Weak<Control>>,
    /// Instances that were let go of before their plug-in was open.
    failed: HashMap<Id, u32>,
    said: Vec<Said>,
    wake: Option<Box<dyn Fn() + Send>>,
}
fn book() -> &'static Mutex<Book> {
    static B: OnceLock<Mutex<Book>> = OnceLock::new();
    B.get_or_init(Default::default)
}
pub(super) struct Control {
    effect: Id,
    kind: String,
    to: Mutex<UnixStream>,
    /// The plug-in is open. (The channel is there before: the helper starts, and the plug-in in it may take its time.)
    open: AtomicBool,
    shown: AtomicBool,
    /// It has no window.
    without: AtomicBool,
}
impl Control {
    pub fn opened(&self) {
        self.open.store(true, Release)
    }
    /// The channel of the instance that plays this effect; what the helper says on it is kept for `take`.
    pub fn start(effect: Id, kind: &str, s: UnixStream) -> Result<Arc<Control>> {
        let mut from = s.try_clone()?;
        let c = Arc::new(Control { effect, kind: kind.into(), to: Mutex::new(s), open: AtomicBool::new(false), shown: AtomicBool::new(false), without: AtomicBool::new(false) });
        book().lock().open.insert(effect, Arc::downgrade(&c));
        let me = Arc::downgrade(&c);
        let kind = kind.to_string();
        std::thread::Builder::new().name("au-window".into()).spawn(move || {
            let mut buf = vec![];
            while let Ok(k) = wire::receive(&mut from, &mut buf) {
                let Some(say) = read(k, &buf) else { break };
                if let Some(c) = me.upgrade() {
                    match say {
                        Say::Shown(yes) => {
                            c.shown.store(yes, Release);
                            c.without.store(!yes, Release);
                        }
                        Say::Closed(_) => c.shown.store(false, Release),
                        _ => {}
                    }
                }
                tell(effect, &kind, say);
            }
            // only of a window that was there (one that is taken away says it itself)
            if me.upgrade().is_some_and(|c| c.shown.swap(false, AcqRel)) {
                tell(effect, &kind, Say::Gone);
            }
        })?;
        Ok(c)
    }
    fn send(&self, kind: u32, body: &[&[u8]]) -> Result<()> {
        Ok(wire::send(&mut *self.to.lock(), kind, body)?)
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        let _ = self.to.lock().shutdown(Shutdown::Both);
        let mut b = book().lock();
        if b.open.get(&self.effect).is_some_and(|w| w.strong_count() == 0) {
            b.open.remove(&self.effect);
        }
        if !self.open.load(Acquire) {
            *b.failed.entry(self.effect).or_default() += 1
        }
        drop(b);
        if self.shown.swap(false, AcqRel) {
            tell(self.effect, &self.kind, Say::Gone);
        }
    }
}
fn tell(effect: Id, kind: &str, say: Say) {
    let mut b = book().lock();
    b.said.push(Said { effect, kind: kind.into(), say });
    if let Some(w) = &b.wake {
        w()
    }
}
fn read(kind: u32, b: &[u8]) -> Option<Say> {
    let word = |i: usize| Some(u32::from_le_bytes(*b.get(4 * i..4 * i + 4)?.as_array::<4>()?));
    Some(match kind {
        wire::SHOWN => Say::Shown(*b.first()? != 0),
        wire::BEGIN => Say::Begin(word(0)?),
        wire::VALUE => Say::Value(word(0)?, Some(f32::from_bits(word(1)?)).filter(|v| v.is_finite())?),
        wire::END => Say::End(word(0)?),
        wire::CLOSED => Say::Closed((*b.first()? != 0).then(|| b[1..].to_vec())),
        _ => return None,
    })
}
fn control(effect: Id) -> Result<Arc<Control>> {
    let c = book().lock().open.get(&effect).and_then(Weak::upgrade);
    c.with_context(|| format!("the plug-in of fx:{effect} is not open: it opens when the timeline that it is on is played"))
}
/// The plug-in of an effect is open and can show its window.
pub fn ready(effect: Id) -> bool {
    control(effect).is_ok_and(|c| c.open.load(Acquire))
}
/// It is being opened: its helper runs, and the plug-in is not there yet.
pub fn opening(effect: Id) -> bool {
    control(effect).is_ok_and(|c| !c.open.load(Acquire))
}
/// How often it was begun to be opened and was not.
pub fn failures(effect: Id) -> u32 {
    book().lock().failed.get(&effect).copied().unwrap_or(0)
}
/// Opens the window of a plug-in (it says `Shown`), or brings it to the front. One that is still being opened is not asked: its helper has nothing that could have
/// a window, and would say that there is none.
pub fn show(effect: Id) -> Result<()> {
    let c = control(effect)?;
    ensure!(c.open.load(Acquire), "the plug-in of fx:{effect} is still being opened: ask again when it is open");
    c.without.store(false, Release);
    c.send(wire::SHOW, &[])
}
/// The plug-in said that it has no window.
pub fn without(effect: Id) -> bool {
    control(effect).is_ok_and(|c| c.without.load(Acquire))
}
/// Tells the window that the project has another value.
pub fn set(effect: Id, param: u32, v: f32) -> Result<()> {
    control(effect)?.send(wire::SET, &[&param.to_le_bytes(), &v.to_le_bytes()])
}
/// Closes it (it says `Closed`).
pub fn hide(effect: Id) -> Result<()> {
    control(effect)?.send(wire::HIDE, &[])
}
pub fn shown(effect: Id) -> bool {
    control(effect).is_ok_and(|c| c.shown.load(Acquire))
}
/// What windows have said since the last call.
pub fn take() -> Vec<Said> {
    std::mem::take(&mut book().lock().said)
}
/// Called when something is said.
pub fn wake_with(f: impl Fn() + Send + 'static) {
    book().lock().wake = Some(Box::new(f))
}
