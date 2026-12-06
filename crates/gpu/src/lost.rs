//! A GPU that gives up. No device goes away on a Mac that has one: what happens is that every command fails, because the system takes nothing more from a queue in
//! which too much went wrong, or had to begin the GPU again. Work that is wrong fails as well (a shader of a plug-in that never ends) and is no loss: after `MANY`
//! failures of one queue in a row something is asked of it that cannot go wrong. When that fails too, queues, pools and pipelines are made anew, on a thread of its
//! own, and whoever keeps pictures is told to forget them (`Kept`, `on_change`). What is still wrong after the second time is said and left until somebody asks
//! again (`again`) or something is drawn.
//!
//! Nothing is asked while all is well: a command that went well looks at one number.
use crate::*;
use parking_lot::Condvar;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::time::{Duration, Instant};

/// Failures of one queue in a row after which it is asked. (What is tried again by itself, smaller and later, has been by then.)
pub const MANY: u32 = 3;
/// How long what is under way may take to end before the queues are changed, and what cannot go wrong to be done: the system ends what hangs after some seconds.
const ENDS: Duration = Duration::from_secs(5);
const ANSWERS: Duration = Duration::from_secs(12);
/// Work that is wrong fails again and again: it is not asked more often than this.
const ASKED: Duration = Duration::from_millis(500);
const TRIES: u32 = 2;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Well,
    /// Everything fails; it is being made anew.
    Lost,
    /// Making it anew did not help.
    Gone,
}
#[derive(Default)]
struct Now {
    state: State,
    /// A thread asks or makes anew.
    busy: bool,
    asked: Option<Instant>,
}
static NOW: Mutex<Now> = Mutex::new(Now { state: State::Well, busy: false, asked: None });
static CHANGED: Condvar = Condvar::new();
/// Failures in a row, of the interactive queue and of the other.
static FAILS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// It is gone: what goes well is news.
static GONE: AtomicBool = AtomicBool::new(false);
static LIVES: AtomicU32 = AtomicU32::new(0);
type Told = Box<dyn Fn(State) -> bool + Send>;
static TOLD: Mutex<Vec<Told>> = Mutex::new(vec![]);

/// How often it was made anew.
pub fn lives() -> u32 {
    LIVES.load(Acquire)
}
pub fn state() -> State {
    NOW.lock().state
}
/// `f` is told of every change, on a thread of its own, until it answers no. `Well` comes when everything was made anew, or when something is drawn again.
pub fn on_change(f: impl Fn(State) -> bool + Send + 'static) {
    TOLD.lock().push(Box::new(f))
}
/// What was said last. Held while it is said: who listens may take long (it writes what is not saved), and what came of it meanwhile is said afterwards, not lost.
static SAID: Mutex<State> = Mutex::new(State::Well);
fn tell() {
    let mut said = SAID.lock();
    let now = state();
    if std::mem::replace(&mut *said, now) == now {
        return;
    }
    let mut l = std::mem::take(&mut *TOLD.lock());
    l.retain(|f| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(now))).unwrap_or(true));
    TOLD.lock().extend(l)
}
fn set(s: State) {
    let mut g = NOW.lock();
    let was = std::mem::replace(&mut g.state, s);
    GONE.store(s == State::Gone, Release);
    drop(g);
    CHANGED.notify_all();
    if was != s {
        tell()
    }
}
/// What a command that the GPU could not do says (`Fence::wait`).
#[derive(Debug)]
pub struct Failed(pub String);
impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "GPU error: {}", self.0)
    }
}
impl std::error::Error for Failed {}
/// For work that must not be lost with the GPU: `f` is done again when it failed because everything did and was made anew, and once when the GPU is well (what
/// somebody else did wrong ends what runs beside it). What is wrong fails the second time.
pub fn retried<T>(stop: &dyn Fn() -> bool, mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let (mut once, mut tries) = (false, 0);
    loop {
        let life = lives();
        let e = match f() {
            Err(e) if e.chain().any(|c| c.is::<Failed>()) && !stop() => e,
            r => return r,
        };
        let anew = asked(life, stop);
        if state() != State::Well {
            return Err(e.context("the GPU draws nothing, also after everything on it was made anew"));
        }
        let again = if anew { tries < TRIES } else { !std::mem::replace(&mut once, true) };
        tries += anew as u32;
        if !again || stop() {
            return Err(e);
        }
        logw!("gpu", "{e:#}: it is done again");
    }
}
/// Whether the GPU is well is asked now, and waited for. True: everything was made anew since `life`.
fn asked(life: u32, stop: &dyn Fn() -> bool) -> bool {
    let mut g = NOW.lock();
    if !g.busy && g.state == State::Well && lives() == life {
        g.busy = true;
        drop(g);
        look();
        g = NOW.lock();
    }
    while (g.busy || g.state == State::Lost) && !stop() {
        CHANGED.wait_for(&mut g, Duration::from_millis(20));
    }
    lives() != life
}
/// A command has ended. `queue`: which of both.
#[inline]
pub(crate) fn ended(queue: usize, ok: bool) {
    if !ok {
        failed(queue)
    } else if FAILS[queue].load(Relaxed) != 0 || GONE.load(Relaxed) {
        FAILS[queue].store(0, Relaxed);
        if GONE.swap(false, AcqRel) {
            sys::spawn("gpu.back", sys::Qos::UserInitiated, || {
                logi!("gpu", "the GPU draws again");
                set(State::Well)
            });
        }
    }
}
#[cold]
fn failed(queue: usize) {
    if FAILS[queue].fetch_add(1, Relaxed) + 1 < MANY {
        return;
    }
    let mut g = NOW.lock();
    if g.busy || g.state != State::Well || g.asked.is_some_and(|t| t.elapsed() < ASKED) {
        return;
    }
    (g.busy, g.asked) = (true, Some(Instant::now()));
    drop(g);
    look()
}
/// It is tried again now: somebody asks for it, or the Mac has slept.
pub fn again() {
    let mut g = NOW.lock();
    if g.busy || g.state != State::Gone {
        return;
    }
    g.busy = true;
    drop(g);
    look()
}
/// The same, waited for: how it is then.
pub fn ask(stop: &dyn Fn() -> bool) -> State {
    again();
    let mut g = NOW.lock();
    while (g.busy || g.state == State::Lost) && !stop() {
        CHANGED.wait_for(&mut g, Duration::from_millis(20));
    }
    g.state
}
fn look() {
    sys::spawn("gpu.anew", sys::Qos::UserInitiated, || {
        // (over, whatever happens in it)
        struct Over(Option<State>);
        impl Drop for Over {
            fn drop(&mut self) {
                FAILS.iter().for_each(|f| f.store(0, Relaxed));
                let mut g = NOW.lock();
                g.busy = false;
                if let Some(s) = self.0 {
                    g.state = s;
                    GONE.store(s == State::Gone, Release)
                }
                drop(g);
                CHANGED.notify_all();
            }
        }
        let mut over = Over(None);
        over.0 = autorelease(|| mend(gpu()));
        drop(over);
        tell()
    });
}
/// None: it is well and was.
fn mend(g: &Gpu) -> Option<State> {
    let well = || [&g.main, &g.background].into_iter().all(answers);
    if well() {
        if state() == State::Well {
            logw!("gpu", "commands fail, and the GPU draws what it is asked for now: what was asked was wrong, or somebody else brought it to a halt");
            return None;
        }
        return Some(State::Well);
    }
    set(State::Lost);
    for n in 1..=TRIES {
        logw!("gpu", "every command fails: queues, pools and pipelines are made anew ({n} of {TRIES})");
        if let Err(e) = g.renew() {
            loge!("gpu", "{e:#}");
        } else if well() {
            logi!("gpu", "the GPU draws again");
            return Some(State::Well);
        }
    }
    loge!("gpu", "the GPU draws nothing, also after everything was made anew");
    Some(State::Gone)
}
/// It does what cannot go wrong.
fn answers(q: &Queue) -> bool {
    let go = || -> Option<bool> {
        let raw = q.raw();
        let b = raw.device().newBufferWithLength_options(64, MTLResourceOptions::StorageModeShared)?;
        let cb = raw.commandBuffer()?;
        let e = cb.blitCommandEncoder()?;
        e.fillBuffer_range_value(&b, objc2_foundation::NSRange::new(0, 64), 0xa5);
        e.endEncoding();
        cb.commit();
        let t = Instant::now();
        while !matches!(cb.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error) {
            if t.elapsed() > ANSWERS {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1))
        }
        // SAFETY: 64 bytes of shared memory that the GPU has finished with.
        let there = unsafe { *(b.contents().as_ptr() as *const u8) } == 0xa5;
        Some(there && cb.status() == MTLCommandBufferStatus::Completed && !pretended())
    };
    go().unwrap_or(false)
}
impl Gpu {
    fn renew(&self) -> Result<()> {
        let t = Instant::now();
        // what comes after it waits until what is under way has ended: it may read what that draws, and the order holds in one queue only
        let _shut = [&self.main, &self.background].map(|q| q.line.shut(ENDS));
        self.renew_pipelines();
        LIVES.fetch_add(1, AcqRel);
        for (q, label) in [(&self.main, MAIN), (&self.background, BACKGROUND)] {
            q.renew(&self.device, label)?
        }
        self.tex_cache.flush();
        logi!("gpu", "made anew in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
        Ok(())
    }
}
/// Made once, and once more after everything was made anew. What was handed out before stays as it is.
pub struct Kept<T>(OnceLock<Life<T>>);
struct Life<T> {
    of: u32,
    v: T,
    next: OnceLock<Box<Life<T>>>,
}
impl<T> Default for Kept<T> {
    fn default() -> Self {
        Kept::new()
    }
}
impl<T> Kept<T> {
    pub const fn new() -> Self {
        Kept(OnceLock::new())
    }
    /// What there is of now.
    pub fn get(&self) -> Option<&T> {
        let (now, mut at) = (lives(), self.0.get()?);
        while at.of < now {
            at = at.next.get()?
        }
        Some(&at.v)
    }
    pub fn get_or_init(&self, f: impl FnOnce() -> T) -> &T {
        let (now, mut f) = (lives(), Some(f));
        // (whoever makes one makes that of now, and looks no further)
        let mut make = || Life { of: now, v: f.take().expect("made once")(), next: OnceLock::new() };
        let mut at = self.0.get_or_init(&mut make);
        while at.of < now {
            at = at.next.get_or_init(|| Box::new(make()))
        }
        &at.v
    }
}

/// How many more times everything has to be made anew until commands go well again, as a test wants it.
static PRETEND: AtomicU32 = AtomicU32::new(0);
/// A GPU that gives up (tests; none is ever brought to a hang for it): every command fails until everything was made anew `times` times. 0: it is well.
#[doc(hidden)]
pub fn pretend(times: u32) {
    PRETEND.store(if times > 0 { lives() + times } else { 0 }, Release);
    // (commands look at this only where something is armed)
    fault::arm("gpu.gives.up", (times > 0) as u32);
}
/// Every command of now goes wrong.
pub(crate) fn pretended() -> bool {
    lives() < PRETEND.load(Acquire)
}
