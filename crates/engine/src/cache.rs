//! Kept pictures. What was drawn is kept in memory under its identity and plays again without being drawn again (`ram`); stretches of a timeline
//! that cannot be drawn as fast as they play are rendered in the background and kept on disk (`store`), bit for bit what rendering gives (`pack`).
//!
//! A kept picture is found by the identity of the plan it was made from (pn_render::identity), so an edit does not invalidate anything: changed
//! frames simply have other keys, and an undo finds the old ones again. Nothing is ever shown that was not made from exactly these inputs by exactly
//! this program; renders use kept pictures only when they are asked to and have proven them equal first.
pub mod deliver;
mod gate;
pub mod owners;
pub mod pack;
pub mod parts;
pub mod ram;
pub mod settings;
pub mod store;
pub mod survey;
mod worker;
use crate::background::Background;
use crate::frames::FrameServer;
use crate::playback::ViewSettings;
use arc_swap::{ArcSwap, ArcSwapOption};
use pack::Packed;
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::identity::{Identity, Key};
use pn_render::*;
pub use settings::{Format, Mode, Scale, Settings};
pub use worker::Made;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use store::Store;
pub use survey::{Cost, Span, Status, What};

/// The end of the process waits this long for a picture that is being made.
const LEAVE: Duration = Duration::from_secs(10);
/// What the viewer shows: whose pictures are wanted, and at least how large.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Viewing {
    pub seq: Id,
    pub w: u32,
    pub h: u32,
    pub proxy: bool,
    /// Where the playhead is, frames.
    pub frame: i64,
}
/// A picture that was found.
pub struct Found {
    pub tex: Tex,
    pub from: From,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    Memory,
    Disk,
}
/// A picture that was just drawn, to be packed when the GPU has finished it.
struct Drawn {
    id: Identity,
    at: (Id, i64),
    tex: Tex,
    fence: Fence,
}
/// What will be shown soon.
struct Ahead {
    p: ProjectRef,
    seq: SequenceRef,
    o: RenderOpts,
    frames: Vec<i64>,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stats {
    pub memory_frames: u64,
    pub memory_bytes: u64,
    pub memory_budget: u64,
    pub memory_hits: u64,
    pub memory_misses: u64,
    /// Pictures shown from disk.
    pub disk_hits: u64,
    pub disk: store::Size,
    pub disk_limit: u64,
    /// Files that were damaged and are made again.
    pub spoiled: u64,
    pub evicted: u64,
}
type Listener = Arc<dyn Fn() + Send + Sync>;
/// Where a thread of a cache waits. It has nothing of the cache meanwhile (a project, its pictures), and is called when that goes.
#[derive(Default)]
struct Bell {
    rung: Mutex<bool>,
    cv: Condvar,
}
impl Bell {
    fn ring(&self) {
        *self.rung.lock() = true;
        self.cv.notify_all();
    }
    /// Until it rings, or so long; at once when it has rung since the last time.
    fn wait(&self, most: Duration) {
        let mut g = self.rung.lock();
        if !*g {
            self.cv.wait_for(&mut g, most);
        }
        *g = false
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.ahead_bell.ring();
        self.work_bell.ring()
    }
}
pub struct Cache {
    doc: Arc<Document>,
    frames: Arc<FrameServer>,
    background: Arc<Background>,
    settings: Mutex<Settings>,
    store: ArcSwap<Store>,
    /// When the place of the store was looked at last, and how often.
    placed_at: Mutex<Option<Instant>>,
    looked: AtomicU64,
    pub ram: ram::Ram,
    viewing: Mutex<Viewing>,
    /// Frames of timelines that were kept in memory while playing: what to look for when the ruler is drawn.
    placed: Mutex<HashMap<(Id, i64), Key>>,
    drawn: Mutex<Option<std::sync::mpsc::Sender<Drawn>>>,
    /// Bytes of the pictures that wait there.
    waiting: AtomicU64,
    ahead: Mutex<Option<Ahead>>,
    ahead_bell: Arc<Bell>,
    status: ArcSwapOption<Status>,
    costs: Mutex<HashMap<Key, Cost>>,
    /// Counts measurements that change what is wanted.
    measured: AtomicU64,
    /// Counts what others than the worker did to what is kept.
    touched: AtomicU64,
    /// Frames that were shown too late, by segment: what was measured is not all there is.
    late: Mutex<HashMap<(Id, i64), u32>>,
    failed: Mutex<HashMap<Key, String>>,
    work: Mutex<worker::Work>,
    work_bell: Arc<Bell>,
    by_itself: AtomicBool,
    /// Parts are kept of some timeline.
    parts: AtomicBool,
    /// Its settings are its own.
    alone: AtomicBool,
    reads: AtomicBool,
    /// What packing takes, microseconds.
    pack_us: AtomicU32,
    started: AtomicBool,
    quit: AtomicBool,
    /// Who draws and writes.
    gate: gate::Gate,
    disk_hits: AtomicU64,
    /// Counts what makes the ruler different.
    rev: AtomicU64,
    listener: Mutex<Option<Listener>>,
}
/// Pictures read ahead of the playhead.
const AHEAD: i64 = 16;
/// So much may wait for the packers (a second and more of HD, half a dozen of UHD): they come after everything that is shown, and catch up.
const WAITING: u64 = 512 << 20;
fn size_of_picture(t: &Tex) -> u64 {
    t.width() as u64 * t.height() as u64 * bytes_per_pixel(t.format()) as u64
}
impl Cache {
    pub fn new(doc: Arc<Document>, frames: Arc<FrameServer>, background: Arc<Background>) -> Arc<Cache> {
        let s = Settings::load();
        let dir = home_of(&doc.snapshot(), &s);
        let store = Arc::new(Store::new(dir.clone(), s.limit(), s.reserve(&dir)));
        let c = Arc::new(Cache {
            frames,
            background,
            store: ArcSwap::new(store),
            placed_at: Mutex::new(None),
            looked: 0.into(),
            ram: ram::Ram::default(),
            viewing: Mutex::default(),
            placed: Mutex::default(),
            drawn: Mutex::new(None),
            waiting: 0.into(),
            ahead: Mutex::new(None),
            ahead_bell: Arc::default(),
            status: ArcSwapOption::empty(),
            costs: Mutex::default(),
            measured: 0.into(),
            touched: 0.into(),
            late: Mutex::default(),
            failed: Mutex::default(),
            work: Mutex::default(),
            work_bell: Arc::default(),
            by_itself: false.into(),
            parts: (!s.parts.is_empty()).into(),
            alone: false.into(),
            reads: false.into(),
            pack_us: 0.into(),
            started: false.into(),
            quit: false.into(),
            gate: Default::default(),
            disk_hits: 0.into(),
            rev: 1.into(),
            listener: Mutex::new(None),
            settings: Mutex::new(s),
            doc: doc.clone(),
        });
        c.ram.set_budget(c.settings.lock().memory());
        c.background.set_on_battery(c.settings.lock().on_battery);
        let w = Arc::downgrade(&c);
        let what = |p: &Project| (p.uuid.clone(), p.path.clone(), p.folders.cache.clone());
        let of = Mutex::new(what(&doc.snapshot()));
        doc.listen(move |p, _| {
            if let Some(c) = w.upgrade() {
                c.work.lock().edited = Some(Instant::now());
                // another project, or another folder for its pictures, may be another place; no other edit is, and a drag makes 120 of them a second
                let mut of = of.lock();
                if (&of.0, &of.1, &of.2) != (&p.uuid, &p.path, &p.folders.cache) {
                    *of = what(p);
                    *c.placed_at.lock() = None;
                }
                drop(of);
                c.wake()
            }
        });
        c
    }
    // ---------------------------------------------------------------- settings
    pub fn settings(&self) -> Settings {
        self.settings.lock().clone()
    }
    pub fn mode(&self) -> Mode {
        self.settings.lock().mode
    }
    /// Changes the settings and keeps them.
    pub fn set(self: &Arc<Self>, f: impl FnOnce(&mut Settings) -> Result<()>) -> Result<Settings> {
        self.change(f, true)
    }
    /// For tests: settings of this one alone. From then on nothing that is set here is saved: other engines (of this process, of others) start with
    /// the settings that are kept, and would work, and clean up, in the folder of a test.
    #[doc(hidden)]
    pub fn pretend(self: &Arc<Self>, f: impl FnOnce(&mut Settings)) {
        self.alone.store(true, Release);
        let r = self.change(
            |s| {
                f(s);
                Ok(())
            },
            false,
        );
        r.expect("settings");
    }
    /// It works by itself from now on, as soon as somebody looks at a timeline (the application; a command that needs it starts it anyway).
    pub fn run(self: &Arc<Self>) {
        self.by_itself.store(true, Release)
    }
    fn change(self: &Arc<Self>, f: impl FnOnce(&mut Settings) -> Result<()>, save: bool) -> Result<Settings> {
        let mut g = self.settings.lock();
        let mut s = g.clone();
        f(&mut s)?;
        s.check()?;
        if save && s != *g && !self.alone.load(Acquire) {
            s.save()?;
        }
        *g = s.clone();
        drop(g);
        self.parts.store(!s.parts.is_empty(), Release);
        *self.placed_at.lock() = None;
        let store = self.store();
        store.set_limit(s.limit(), s.reserve(store.dir()));
        self.ram.set_budget(s.memory() >> pn_media::pressure::level());
        self.background.set_on_battery(s.on_battery);
        self.work.lock().full = None;
        self.changed();
        if s.mode != Mode::Off {
            self.start()
        }
        self.wake();
        Ok(s)
    }
    /// The limit on disk and the memory that the application's settings ask for (they are kept there).
    pub fn limits(&self, disk: u64, memory: u64) {
        let mut g = self.settings.lock();
        (g.limit_bytes, g.memory_bytes) = (disk, memory);
        let (s, m) = (g.clone(), g.memory());
        drop(g);
        let store = self.store();
        store.set_limit(s.limit(), s.reserve(store.dir()));
        self.ram.set_budget(m >> pn_media::pressure::level());
    }
    /// The folders of the open project may be other ones now.
    pub fn look_again(&self) {
        *self.placed_at.lock() = None
    }
    /// Where the pictures of the open project are kept.
    pub fn dir(&self) -> PathBuf {
        home_of(&self.doc.snapshot(), &self.settings.lock())
    }
    pub fn store(&self) -> Arc<Store> {
        loop {
            let p = self.doc.snapshot();
            // the folder follows the cache directory of the application, and the project
            let mut at = self.placed_at.lock();
            if let Some(t) = &mut *at {
                if t.elapsed() < Duration::from_secs(1) {
                    return self.store.load_full();
                }
                // (one looks for all: it is most likely where it was)
                *t = Instant::now()
            }
            drop(at);
            self.looked.fetch_add(1, Relaxed);
            let dir = home_of(&p, &self.settings.lock());
            // where it is another place, whoever asks gets that one and not the one of before, also while somebody else looks
            let mut at = self.placed_at.lock();
            let now = self.doc.snapshot();
            if (&now.uuid, &now.path, &now.folders.cache) != (&p.uuid, &p.path, &p.folders.cache) {
                continue;
            }
            let mut s = self.store.load_full();
            if *s.dir() != *dir {
                let g = self.settings.lock();
                s = Arc::new(Store::new(dir.clone(), g.limit(), g.reserve(&dir)));
                drop(g);
                self.store.store(s.clone())
            }
            *at = Some(Instant::now());
            return s;
        }
    }
    /// How often it was asked of the disk where pictures are kept.
    #[doc(hidden)]
    pub fn looked(&self) -> u64 {
        self.looked.load(Relaxed)
    }
    pub fn stats(&self) -> Stats {
        let s = self.store();
        Stats {
            memory_frames: self.ram.len() as u64,
            memory_bytes: self.ram.bytes(),
            memory_budget: self.ram.budget(),
            memory_hits: self.ram.hits.load(Relaxed),
            memory_misses: self.ram.misses.load(Relaxed),
            disk_hits: self.disk_hits.load(Relaxed),
            disk: s.size(),
            disk_limit: s.limit(),
            spoiled: s.spoiled.load(Relaxed),
            evicted: s.evicted.load(Relaxed),
        }
    }
    /// Called (on any thread) when what the ruler shows has changed.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.listener.lock() = Some(Arc::new(f))
    }
    fn changed(&self) {
        self.rev.fetch_add(1, AcqRel);
        let l = self.listener.lock().clone();
        if let Some(l) = l {
            l()
        }
    }
    pub fn revision(&self) -> u64 {
        self.rev.load(Acquire) + self.ram.rev.load(Relaxed)
    }
    /// What the ruler would show, looked at now.
    pub fn status_now(&self, seq: &SequenceRef) -> Status {
        let (p, store) = (self.doc.snapshot(), self.store());
        // what is said to be kept is there, whatever other processes did
        store.look();
        let s = self.survey(&p, seq, &|| false).unwrap_or_default();
        self.status_of(&p, seq, &s)
    }
    /// What the ruler shows. None: nothing was looked at yet.
    pub fn status(&self) -> Option<Arc<Status>> {
        self.status.load_full()
    }
    // ---------------------------------------------------------------- what is shown
    /// The viewer shows this timeline at this size.
    fn viewing(self: &Arc<Self>, v: Viewing, still: bool) {
        let mut g = self.viewing.lock();
        if *g != v {
            let other = (g.seq, g.w, g.h, g.proxy) != (v.seq, v.w, v.h, v.proxy);
            *g = v;
            drop(g);
            if still {
                self.work.lock().moved = Some(Instant::now());
            }
            if other {
                self.wake()
            }
        }
        if self.by_itself.load(Acquire) && self.settings.lock().mode != Mode::Off {
            self.start()
        }
    }
    /// What playback shows; `size`: of the viewer, when it is the whole one; `still`: it does not play.
    pub fn see(self: &Arc<Self>, seq: Id, size: Option<(u32, u32)>, proxy: bool, frame: i64, still: bool) {
        let v = self.viewing.lock().clone();
        let (w, h) = size.unwrap_or((v.w, v.h));
        self.viewing(Viewing { seq, w, h, proxy, frame }, still)
    }
    /// Work in the background makes room now, not when it is looked at the next time.
    pub fn playing_begins(&self) {
        self.background.poke()
    }
    /// How the kept pictures of a timeline are rendered: the best there is, at a size that the viewer does not enlarge.
    pub fn opts(&self, seq: &Sequence) -> RenderOpts {
        let v = self.viewing.lock().clone();
        let (w, h) = self.settings.lock().scale.size(seq, (v.w, v.h));
        RenderOpts { quality: Quality::High, exact: true, marks: true, proxy: v.proxy, ..RenderOpts::new(w, h) }
    }
    /// What a picture is called on disk as it is written now: of every way of writing it has another name.
    pub(crate) fn on_disk(&self, k: Key) -> Key {
        match self.settings.lock().format.shift() {
            0 => k,
            n => Key([k.0[0] ^ hash64(&[n as u8], 0x66), k.0[1] ^ hash64(&[n as u8], 0x67)]),
        }
    }
    fn plain(view: &ViewSettings) -> bool {
        !view.raw && view.only.is_none() && view.key.is_none() && view.job.is_none() && view.fmt == fmt::RGBA16F
    }
    /// `find` would find it. Nothing is read.
    pub fn will_show(self: &Arc<Self>, plan: &Plan, view: &ViewSettings) -> bool {
        self.place(plan, view).is_some_and(|(k, from)| from == From::Disk || self.ram.has(k)) || self.parts_alone(plan, view)
    }
    /// Where the picture is that would be shown, if it is kept.
    fn place(&self, plan: &Plan, view: &ViewSettings) -> Option<(Key, From)> {
        if !Self::plain(view) {
            return None;
        }
        // memory holds what was read from disk as well
        if let Some(k) = self.kept(plan, view) {
            return Some((k, From::Disk));
        }
        if self.ram.is_empty() {
            return None;
        }
        Some((plan.identity().ok()?.key, From::Memory))
    }
    /// A picture that takes the place of drawing `plan`: one from disk that is at least as large and better, or the same one from memory.
    pub fn find(&self, plan: &Plan, view: &ViewSettings, q: &Queue) -> Option<(Found, Cmd)> {
        let (id, from) = self.place(plan, view)?;
        let packed = match self.ram.get(id) {
            Some(p) => p,
            None if from == From::Disk => {
                let p = self.store().get(id, q)?;
                self.ram.put(id, p.clone());
                p
            }
            None => return None,
        };
        let mut cmd = q.cmd_unless("kept", &|| self.quit.load(Acquire))?;
        let tex = packed.unpack(&mut cmd, q).ok()?;
        if from == From::Disk {
            self.disk_hits.fetch_add(1, Relaxed);
        }
        Some((Found { tex, from }, cmd))
    }
    /// Key of the kept picture on disk for what `plan` shows.
    fn kept(&self, plan: &Plan, view: &ViewSettings) -> Option<Key> {
        if view.altered() || self.settings.lock().mode == Mode::Off {
            return None;
        }
        let store = self.store();
        if store.known() && store.size().pictures == 0 {
            return None;
        }
        // (the plan of a timeline that is seen for a target holds it as it is seen; what its clips have for that goes with the name)
        let o = RenderOpts { target: plan.opts.target.clone(), ..self.opts(&plan.seq) };
        if o.w < view.w || o.h < view.h {
            return None;
        }
        let k = self.on_disk(Plan::build(&plan.project, &plan.seq, plan.t, &o).identity().ok()?.key);
        (store.has(k) || (!store.known() && self.ram.has(k))).then_some(k)
    }
    /// Packing a picture that took the GPU so long fits into what is left of a frame's time.
    pub fn has_room(&self, gpu_us: u32, frame_us: u32) -> bool {
        (gpu_us + self.pack_us.load(Relaxed)) as f32 <= 0.8 * frame_us as f32
    }
    /// A picture was drawn for the viewer: it is kept in memory unless the packers are behind.
    pub fn keep(self: &Arc<Self>, plan: &Plan, view: &ViewSettings, frame: i64, info: &RenderInfo, tex: &Tex, fence: Fence) {
        if !Self::plain(view) || self.ram.budget() == 0 || self.quit.load(Acquire) {
            return;
        }
        if !info.final_() {
            // its files have been seen from now on: by the time a picture of them can be kept they have rested
            let _ = plan.identity();
            return;
        }
        let Ok(id) = plan.identity_now() else { return };
        if !id.rested || self.ram.has(id.key) {
            if id.rested {
                self.placed.lock().insert((plan.seq.id, frame), id.key);
            }
            return;
        }
        let mut g = self.drawn.lock();
        if g.is_none() {
            let (tx, rx) = std::sync::mpsc::channel::<Drawn>();
            let me = Arc::downgrade(self);
            sys::spawn("pounce.keep", sys::Qos::UserInitiated, move || {
                while let Ok(d) = rx.recv() {
                    let Some(me) = me.upgrade() else { return };
                    let bytes = size_of_picture(&d.tex);
                    autorelease(|| {
                        if d.fence.wait().is_err() {
                            return;
                        }
                        let t = Instant::now();
                        match pack::pack(&gpu().background, &d.tex) {
                            Ok(p) => {
                                let (us, old) = (t.elapsed().as_micros() as u32, me.pack_us.load(Relaxed));
                                me.pack_us.store(if old == 0 { us } else { (old * 7 + us) / 8 }, Relaxed);
                                me.ram.put(d.id.key, p);
                                let mut g = me.placed.lock();
                                if g.len() > 20_000 {
                                    g.clear()
                                }
                                g.insert(d.at, d.id.key);
                                drop(g);
                                // the ruler shows what is in memory
                                if me.ram.rev.load(Relaxed) % 16 == 0 {
                                    me.work_bell.ring();
                                }
                            }
                            Err(e) => logw!("cache", "{e:#}"),
                        }
                    });
                    me.waiting.fetch_sub(bytes, AcqRel);
                }
            });
            *g = Some(tx);
        }
        if let Some(tx) = &*g {
            // a picture nobody has time for is drawn again: that is all
            let bytes = size_of_picture(tex);
            if self.waiting.load(Acquire) + bytes <= WAITING.min(self.ram.budget() / 4).max(6 * bytes) {
                self.waiting.fetch_add(bytes, AcqRel);
                if tx.send(Drawn { id, at: (plan.seq.id, frame), tex: tex.clone(), fence }).is_err() {
                    self.waiting.fetch_sub(bytes, AcqRel);
                }
            }
        }
    }
    /// Reads what is kept of the next frames. The last call counts.
    pub fn read_ahead(self: &Arc<Self>, p: &ProjectRef, seq: &SequenceRef, view: &ViewSettings, frames: impl Fn(i64) -> i64) {
        if !Self::plain(view) || view.altered() || self.settings.lock().mode == Mode::Off || self.quit.load(Acquire) {
            return;
        }
        let store = self.store();
        if store.known() && store.size().pictures == 0 {
            return;
        }
        let o = self.opts(seq);
        if o.w < view.w || o.h < view.h {
            return;
        }
        let list = (1..=AHEAD).map(frames).filter(|f| *f >= 0).collect();
        *self.ahead.lock() = Some(Ahead { p: p.clone(), seq: seq.clone(), o, frames: list });
        if !self.reads.swap(true, AcqRel) {
            self.reading()
        }
        self.ahead_bell.ring();
    }
    fn reading(self: &Arc<Self>) {
        let (me, bell) = (Arc::downgrade(self), self.ahead_bell.clone());
        sys::spawn("pounce.ahead", sys::Qos::UserInitiated, move || {
            while let Some(c) = me.upgrade() {
                if c.quit.load(Acquire) {
                    return;
                }
                let next = c.ahead.lock().take();
                let Some(a) = next else {
                    drop(c);
                    bell.wait(Duration::from_secs(10));
                    continue;
                };
                let store = c.store();
                for f in a.frames {
                    // something newer is asked for
                    if c.ahead.lock().is_some() {
                        break;
                    }
                    autorelease(|| {
                        let plan = Plan::build(&a.p, &a.seq, a.seq.rate.from_frame(f), &a.o);
                        let Ok(id) = plan.identity() else { return };
                        let k = c.on_disk(id.key);
                        if !c.ram.has(k)
                            && store.has(k)
                            && let Some(p) = store.get(k, &gpu().background)
                        {
                            c.ram.put(k, p)
                        }
                    })
                }
            }
        });
    }
    /// A frame came too late while playing.
    pub fn was_late(&self, seq: Id, frame: i64) {
        let mut g = self.late.lock();
        if g.len() > 4096 {
            g.clear()
        }
        *g.entry((seq, frame.div_euclid(survey::STEP))).or_default() += 1;
    }
    // ---------------------------------------------------------------- what is kept
    /// The pictures in memory are let go of: the GPU was made anew.
    pub fn forget_pictures(&self) {
        self.ram.clear();
        self.placed.lock().clear();
        self.changed()
    }
    /// The system has less memory left (`pn_media::pressure`), or has some again: so much is kept.
    pub(crate) fn pressed(&self, level: u8) {
        self.ram.set_budget(self.settings.lock().memory() >> level);
        self.changed()
    }
    /// What may be thrown away: everything, what was not used for so long, or the frames of a stretch of a timeline.
    pub fn clean(&self, age: Option<Duration>) -> store::Size {
        let s = self.store().clean(age);
        if age.is_none() {
            self.ram.clear();
            self.placed.lock().clear();
        }
        self.touched.fetch_add(1, Relaxed);
        self.changed();
        self.wake();
        s
    }
    /// What was made for a project, but for what others have as well.
    pub fn disown(&self, project: &str) -> Result<store::Size> {
        let s = self.store().disown(project)?;
        self.touched.fetch_add(1, Relaxed);
        self.changed();
        self.wake();
        Ok(s)
    }
    pub fn forget(&self, seq: &SequenceRef, frames: std::ops::Range<i64>) -> store::Size {
        let (p, o, store) = (self.doc.snapshot(), self.opts(seq), self.store());
        let keys = frames.clone().filter_map(|f| Plan::build(&p, seq, seq.rate.from_frame(f), &o).identity().ok().map(|i| self.on_disk(i.key)));
        let mut s = store.forget(keys);
        // what is kept of the parts of it
        let of = store.forget(self.parts_in(&p, seq, frames, &|| false).unwrap_or_default().into_iter().flat_map(|x| parts::files(x.1.of, x.1.key)));
        (s.pictures, s.bytes) = (s.pictures + of.pictures, s.bytes + of.bytes);
        self.touched.fetch_add(1, Relaxed);
        self.changed();
        self.wake();
        s
    }
    fn wake(&self) {
        self.work_bell.ring()
    }
    /// The thread that renders; it starts when it is needed.
    fn start(self: &Arc<Self>) {
        if self.quit.load(Acquire) || self.started.swap(true, AcqRel) {
            return;
        }
        worker::spawn(self)
    }
    /// Nothing new begins, and what is going on ends as soon as it can.
    pub(crate) fn leave(&self) {
        self.quit.store(true, Release);
        *self.drawn.lock() = None;
        self.ahead_bell.ring();
        self.work_bell.ring()
    }
    pub fn shutdown(&self) {
        self.leave();
        if !self.gate.close(LEAVE) {
            logw!("cache", "a picture is still being written; what is half written is swept away by the next writer")
        }
    }
}
/// Where the pictures of a project are kept: in its own folder of caches, when it has one and the volume of it is there, else where this Mac keeps them.
/// A folder outside of the project's own is written into when somebody chose it on this Mac (`chosen`).
fn home_of(p: &Project, s: &Settings) -> PathBuf {
    let own = crate::chosen::folder(p, &p.folders.cache).filter(|d| {
        // a drive that is not there is not made up as a folder
        let there = d.ancestors().find(|a| a.is_dir());
        there.is_some_and(|a| a != Path::new("/") && a != Path::new("/Volumes"))
    });
    own.map_or_else(|| s.dir(), |d| d.join("Pounce Pictures"))
}
/// Other things that are kept to save time: what, and how large.
pub fn others() -> Vec<(String, store::Size)> {
    fn size(d: &std::path::Path, s: &mut store::Size, depth: u32) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < 8 => size(&e.path(), s, depth + 1),
                Ok(t) if t.is_file() => {
                    s.pictures += 1;
                    s.bytes += e.metadata().map_or(0, |m| m.len())
                }
                _ => {}
            }
        }
    }
    let mut v: Vec<(String, store::Size)> = std::fs::read_dir(cache_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != "pictures" && e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| {
            let mut s = store::Size::default();
            size(&e.path(), &mut s, 0);
            (e.file_name().to_string_lossy().into_owned(), s)
        })
        .filter(|e| e.1.bytes > 0)
        .collect();
    v.sort_by_key(|e| std::cmp::Reverse(e.1.bytes));
    v
}
