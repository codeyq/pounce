//! Renders what is wanted and not there: one thread, in the background, while the person does nothing that needs the machine.
use super::gate::Inside;
use super::survey::*;
use super::*;
use crate::background::Task;
use pn_base::pace::Class;
use pn_media::Priority;

#[derive(Default)]
pub(super) struct Work {
    /// Something has changed: look again.
    /// When the project was edited last.
    pub edited: Option<Instant>,
    /// When the playhead was moved last.
    pub moved: Option<Instant>,
    pub full: Option<store::Full>,
}
/// After an edit nothing is looked at, and nothing rendered, for so long: the next one may be coming.
const REST_LOOK: Duration = Duration::from_millis(300);
const REST_RENDER: Duration = Duration::from_millis(1500);
/// And after the playhead was moved: pictures that somebody waits for go first.
const REST_MOVED: Duration = Duration::from_millis(700);
/// Other processes write into the same folder, and throw away: it is looked at again whenever the thread has something to do, but not oftener.
const OTHERS: Duration = Duration::from_secs(2);
/// Frames of a measurement.
const MEASURED: i64 = 8;
/// Of them on the GPU at once, each with all its pictures in between: eight of an 8K source are some 16 GB.
const MEASURING: usize = 2;

/// Why a frame was not made.
#[derive(Debug)]
pub enum NotMade {
    /// A file it needs has just changed: later.
    Later,
    Never(String),
    Full(store::Full),
    Cancelled,
}
/// What a render of a stretch came to.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Made {
    pub made: i64,
    /// Were there already.
    pub had: i64,
    pub failed: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full: Option<store::Full>,
}
impl Made {
    pub fn done(&self) -> i64 {
        self.made + self.had + self.failed
    }
    /// With what another stretch came to.
    pub fn and(self, o: Made) -> Made {
        Made { made: self.made + o.made, had: self.had + o.had, failed: self.failed + o.failed, why: self.why.or(o.why), full: self.full.or(o.full) }
    }
}
pub(super) fn spawn(c: &Arc<Cache>) {
    let (me, bell) = (Arc::downgrade(c), c.work_bell.clone());
    sys::spawn("pounce.cache", sys::Qos::Utility, move || {
        let mut w = Worker::default();
        while let Some(c) = me.upgrade() {
            if c.quit.load(Acquire) {
                break;
            }
            let go = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| autorelease(|| w.turn(&c))));
            if go.is_err() {
                loge!("cache", "internal error while rendering ahead; it goes on with the next frame");
                if let Some(k) = w.current.take() {
                    c.failed.lock().insert(k, "internal error".into());
                }
                w.seen = None;
            }
            let wait = go.unwrap_or(Duration::from_secs(1));
            drop(c);
            if !wait.is_zero() {
                bell.wait(wait)
            }
        }
        if let Some(t) = w.task.take() {
            t.finish(Ok(()))
        }
    });
}
/// What a survey was made of: the same means that it still holds.
#[derive(Clone, PartialEq)]
struct Sight {
    project: usize,
    seq: Id,
    settings: Settings,
    viewing: (u32, u32, bool),
    costs: u64,
    late: u32,
    /// What the store has gained or lost by others.
    looked: u32,
}
#[derive(Default)]
struct Worker {
    seen: Option<Sight>,
    /// Keeps the project of `seen` alive, so that its address means something.
    project: Option<ProjectRef>,
    survey: Survey,
    /// Frames of which a part is not kept yet (`parts`).
    parts: std::collections::VecDeque<i64>,
    /// And how far each of them is.
    counts: Vec<parts::PartStatus>,
    task: Option<Task>,
    current: Option<Key>,
    looked: Option<Instant>,
    looks: u32,
    reader: Option<crate::frames::Reader>,
    /// Frames that were put off, until when.
    later: Option<Instant>,
    /// State of the memory that was published, and when.
    memory: (u64, Option<Instant>),
    /// Somebody cancelled the work for this: nothing more until something is different.
    refused: Option<Sight>,
}
impl Worker {
    fn idle(&mut self) {
        if let Some(t) = self.task.take() {
            t.finish(Ok(()))
        }
        self.reader = None;
    }
    /// One piece of work; how long to wait for the next.
    fn turn(&mut self, c: &Arc<Cache>) -> Duration {
        let s = c.settings();
        let p = c.doc.snapshot();
        let v = c.viewing.lock().clone();
        // (what the viewer shows is read: one of that number that is not is of another film, which was opened since)
        let seq = p.sequences.read_get(&v.seq).or_else(|| p.active()).cloned();
        let (Some(seq), true) = (seq, s.mode != Mode::Off) else {
            self.idle();
            self.seen = None;
            if c.status.swap(None).is_some() {
                c.changed()
            }
            return Duration::from_secs(10);
        };
        let store = c.store();
        if self.looked.is_none_or(|t| t.elapsed() > OTHERS) || !store.known() {
            let changed = store.look() || self.looks == 0;
            // what nobody used for a long time, once per session
            if self.looks == 0 && s.days > 0 {
                let gone = store.clean(Some(Duration::from_secs(s.days as u64 * 86_400)));
                if gone.pictures > 0 {
                    logi!("cache", "{} pictures were not used for {} days and are gone", gone.pictures, s.days)
                }
            }
            self.looked = Some(Instant::now());
            // everything is gone through again only when there is something else
            self.looks += changed as u32;
        }
        let edited = c.work.lock().edited;
        if let Some(left) = edited.and_then(|t| REST_LOOK.checked_sub(t.elapsed())) {
            return left;
        }
        // ---------------------------------------------------------------- what is there
        let sight = Sight {
            project: Arc::as_ptr(&p) as usize,
            seq: seq.id,
            settings: s.clone(),
            viewing: (v.w, v.h, v.proxy),
            costs: c.measured.load(Relaxed) + c.touched.load(Relaxed),
            late: c.late.lock().values().filter(|n| **n >= 12).count() as u32,
            looked: self.looks,
        };
        if self.seen.as_ref() != Some(&sight) {
            let project = sight.project;
            let newer = || Arc::as_ptr(&c.doc.snapshot()) as usize != project || c.quit.load(Acquire);
            let Some(found) = c.survey(&p, &seq, &newer) else { return Duration::ZERO };
            let Some(parts) = c.parts_in(&p, &seq, 0..seq.frame_count(), &newer) else { return Duration::ZERO };
            let failed = c.failed.lock().clone();
            self.parts = parts.iter().filter(|x| !parts::there(&store, &x.1) && !failed.contains_key(&x.1.key)).map(|x| x.0).collect();
            self.counts = c.counted(&p, &seq, &parts, &store, &failed);
            drop(parts);
            self.parts.make_contiguous().sort_unstable();
            self.survey = found;
            // what stands in the way may be gone
            c.work.lock().full = None;
            (self.seen, self.project) = (Some(sight), Some(p.clone()));
            self.memory = (c.ram.rev.load(Relaxed), Some(Instant::now()));
            c.publish(Status { parts: self.counts.clone(), ..c.status_of(&p, &seq, &self.survey) });
        } else if self.memory.0 != c.ram.rev.load(Relaxed) && self.memory.1.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            // what is in memory changes all the time while something plays
            self.memory = (c.ram.rev.load(Relaxed), Some(Instant::now()));
            c.publish(Status { parts: self.counts.clone(), ..c.status_of(&p, &seq, &self.survey) });
        }
        // ---------------------------------------------------------------- what is to be done
        let missing = self.survey.wanted.iter().any(|w| w.what == What::Missing);
        let full = c.work.lock().full.is_some();
        if self.survey.unknown.is_empty() && (!missing && self.parts.is_empty() || full) || self.refused.is_some() && self.refused == self.seen {
            self.idle();
            // playing changes what is in memory
            return Duration::from_secs(if self.memory.0 == c.ram.rev.load(Relaxed) { 10 } else { 1 });
        }
        if let Some(left) = edited.and_then(|t| REST_RENDER.checked_sub(t.elapsed())) {
            return left;
        }
        let moved = c.work.lock().moved;
        if let Some(left) = moved.and_then(|t| REST_MOVED.checked_sub(t.elapsed())) {
            return left;
        }
        let quiet = || {
            let g = c.work.lock();
            (g.edited, g.moved) == (edited, moved)
        };
        if let Some(left) = self.later.and_then(|t| t.checked_duration_since(Instant::now())) {
            return left;
        }
        let task = self.task.get_or_insert_with(|| c.background.start(Class::Cache, "Render cache", true)).clone();
        if task.cancelled() {
            self.refused = self.seen.clone();
            self.idle();
            return Duration::ZERO;
        }
        if !task.free() {
            // decoders are not held while others need them
            self.reader = None;
            return Duration::from_millis(250);
        }
        let reader = self.reader.get_or_insert_with(|| c.frames.reader(Priority::Background));
        let here = v.frame;
        let near = |f: i64| if f >= here { f - here } else { (here - f) * 4 };
        if let Some(i) = (0..self.survey.unknown.len()).min_by_key(|i| near(self.survey.unknown[*i].from)) {
            let u = self.survey.unknown.swap_remove(i);
            self.current = Some(u.recipe);
            task.progress(-1.0, "measuring");
            let stop = || !task.free() || !quiet();
            // windows of its own: those of the frames that are rendered stay where they are
            let cost = c.measure(&c.frames.reader(Priority::Background), &p, &seq, &u, &stop);
            self.current = None;
            if cost.is_none() && stop() {
                // it was interrupted
                self.survey.unknown.push(u);
                return Duration::from_millis(50);
            }
            // what cannot be drawn costs nothing
            let cost = cost.unwrap_or_default();
            c.learn(u.recipe, cost);
            // looking at everything again is worth it when there is something to do, or nothing more to measure
            if cost.heavy() || self.survey.unknown.is_empty() {
                c.measured.fetch_add(1, Relaxed);
            }
            return Duration::ZERO;
        }
        // parts that were chosen: whole pictures are drawn on nothing but the recordings
        if let Some(f) = self.parts.pop_front().filter(|_| !full) {
            for (_, part) in c.parts_in(&p, &seq, f..f + 1, &|| false).unwrap_or_default() {
                self.current = Some(part.key);
                task.progress(-1.0, "parts");
                match autorelease(|| c.press_part(reader, &part, &store, self.survey.since, &|| !task.free() || !quiet() || c.quit.load(Acquire))) {
                    Ok(true) => {
                        store.own(&p.uuid, &p.name, &parts::files(part.of, part.key));
                        self.counts.iter_mut().filter(|x| x.of == Some(part.of)).for_each(|x| x.kept += 1);
                        if let Some(st) = c.status() {
                            c.publish(Status { parts: self.counts.clone(), ..(*st).clone() })
                        }
                    }
                    Ok(false) => {}
                    Err(NotMade::Cancelled) => self.parts.push_front(f),
                    Err(NotMade::Later) => {
                        self.parts.push_back(f);
                        self.later = Some(Instant::now() + Duration::from_secs(1))
                    }
                    Err(NotMade::Full(x)) => c.work.lock().full = Some(x),
                    Err(NotMade::Never(e)) => drop(c.failed.lock().insert(part.key, e)),
                }
                self.current = None;
            }
            if self.parts.is_empty() {
                // (counted again: two parts may have had one picture)
                c.touched.fetch_add(1, Relaxed);
            }
            return Duration::ZERO;
        }
        let o = c.opts(&seq);
        let Some(i) = (0..self.survey.wanted.len())
            .filter(|i| self.survey.wanted[*i].what == What::Missing)
            .min_by_key(|i| near(self.survey.wanted[*i].frame))
        else {
            return Duration::from_secs(1);
        };
        // the frames after it, as decoders like them
        let t0 = Instant::now();
        let (mut n, mut made, mut rest) = (0, vec![], false);
        let mut press = Press::new(c, reader, &p, &seq, &o, &store, self.survey.since);
        let mut j = i;
        while !rest || !press.is_empty() {
            let w = self.survey.wanted.get(j).filter(|w| w.what == What::Missing);
            rest |= w.is_none() || t0.elapsed() > Duration::from_millis(400) || !task.breathe_if_free() || !quiet();
            let next = w.filter(|_| !rest).map(|w| (w.frame, w.key));
            self.current = next.and_then(|x| x.1);
            let done = autorelease(|| match next {
                Some((f, _)) => press.add(f, &|| !task.free() || c.quit.load(Acquire)),
                None => press.finish(),
            });
            self.current = None;
            j += next.is_some() as usize;
            for (f, r) in done {
                let Ok(k) = self.survey.wanted.binary_search_by_key(&f, |w| w.frame) else { continue };
                let w = &mut self.survey.wanted[k];
                match r {
                    Ok(new) => {
                        w.what = What::Kept;
                        made.extend(w.key.filter(|_| new));
                        n += 1;
                    }
                    Err(NotMade::Cancelled) => rest = true,
                    Err(NotMade::Later) => {
                        self.later = Some(Instant::now() + Duration::from_secs(1));
                        rest = true;
                    }
                    Err(NotMade::Full(x)) => {
                        logi!("cache", "nothing more is kept: {x:?}");
                        c.work.lock().full = Some(x);
                        rest = true;
                    }
                    Err(NotMade::Never(e)) => {
                        logd!("cache", "frame {f}: {e}");
                        if let Some(k) = w.key {
                            let mut g = c.failed.lock();
                            if g.len() > 50_000 {
                                g.clear()
                            }
                            g.insert(k, e.clone());
                        }
                        (w.what, w.why) = (What::Never, Some(e));
                        n += 1;
                    }
                }
            }
        }
        store.own(&p.uuid, &p.name, &made);
        drop(press);
        let st = Status { parts: self.counts.clone(), ..c.status_of(&p, &seq, &self.survey) };
        task.progress(st.kept as f32 / st.wanted.max(1) as f32, &format!("{} of {}", st.kept, st.wanted));
        c.publish(st);
        if n == 0 { Duration::from_millis(100) } else { Duration::ZERO }
    }
}
impl Cache {
    fn learn(&self, recipe: Key, c: Cost) {
        let mut g = self.costs.lock();
        if g.len() > 8192 {
            g.clear()
        }
        g.insert(recipe, c);
    }
    fn publish(&self, s: Status) {
        self.status.store(Some(Arc::new(s)));
        self.changed()
    }
    /// How long the pictures of a piece take. None: interrupted, or there are none.
    pub(super) fn measure(
        &self,
        reader: &crate::frames::Reader,
        p: &ProjectRef,
        seq: &SequenceRef,
        u: &Unknown,
        stop: &dyn Fn() -> bool,
    ) -> Option<Cost> {
        let o = self.playing(seq);
        let n = MEASURED.min(u.to - u.from);
        let from = (u.from + u.to - n) / 2;
        let plans: Vec<Plan> = (0..n).map(|i| Plan::build(p, seq, seq.rate.from_frame(from + i), &o)).collect();
        reader.hint(&plans[0], 1, n as u32, seq.rate);
        let q = &gpu().background;
        let mut sets = vec![];
        let mut first = None;
        for pl in &plans {
            let set = reader.collect_until(pl, Some(stop));
            if stop() {
                return None;
            }
            first.get_or_insert_with(Instant::now);
            sets.push(set);
        }
        // where nothing is decoded, waiting for a processor is not decoding
        let any = plans.iter().any(|p| !p.all_needs().is_empty());
        let decode = first.filter(|_| any).map_or(0.0, |t| t.elapsed().as_secs_f32() * 1000.0) / (n - 1).max(1) as f32;
        // one behind the other, so that the GPU is awake; what others do at the same time is not measured by the shortest
        let mut gpu_ms = f32::MAX;
        let mut flying = std::collections::VecDeque::new();
        let mut land = |x: Option<(Fence, crate::frames::FrameSet)>| {
            if let Some(g) = x.and_then(|x| x.0.wait().ok()) {
                gpu_ms = gpu_ms.min(g.gpu_ms as f32)
            }
        };
        for (pl, set) in plans.iter().zip(sets) {
            if flying.len() >= MEASURING {
                land(flying.pop_front())
            }
            let tex = pl.target(q, fmt::RGBA16F);
            let mut cmd = q.cmd("cache measure");
            Renderer::global().render(&mut cmd, pl, &reader.lookup(&set), &tex, q).ok()?;
            flying.push_back((cmd.commit(), set));
        }
        flying.into_iter().for_each(|x| land(Some(x)));
        let frame_ms = 1000.0 / seq.rate.fps().max(1.0) as f32;
        Some(Cost { gpu_ms: if gpu_ms == f32::MAX { 0.0 } else { gpu_ms }, decode_ms: if n > 1 { decode } else { 0.0 }, frame_ms })
    }
    /// Renders a stretch now, and waits for it: for a command. `keep_going` is asked before every frame.
    pub fn render(
        &self,
        seq: &SequenceRef,
        frames: std::ops::Range<i64>,
        progress: &dyn Fn(i64, i64),
        keep_going: &dyn Fn() -> bool,
    ) -> Made {
        let (p, o, store) = (self.doc.snapshot(), self.opts(seq), self.store());
        store.look();
        let reader = self.frames.reader(Priority::Background);
        let (mut m, n, since) = (Made::default(), frames.end - frames.start, store::clock());
        let mut press = Press::new(self, &reader, &p, seq, &o, &store, since);
        // frames that have to wait until their files have rested come again
        let mut todo: std::collections::VecDeque<(i64, u32)> = frames.clone().map(|f| (f, 0)).collect();
        let mut names = std::collections::HashMap::new();
        let (mut done, mut going, mut mine) = (0, true, vec![]);
        while !press.is_empty() || (going && !todo.is_empty()) {
            going &= keep_going() && !self.quit.load(Acquire);
            let next = if going { todo.pop_front() } else { None };
            let results = autorelease(|| match next {
                Some((f, tries)) => {
                    names.insert(f, tries);
                    press.add(f, &|| !keep_going() || self.quit.load(Acquire))
                }
                None => press.finish(),
            });
            for (f, r) in results {
                done += 1;
                if r.is_ok()
                    && let Ok(i) = Plan::build(&p, seq, seq.rate.from_frame(f), &o).identity()
                {
                    mine.push(self.on_disk(i.key))
                }
                match r {
                    Ok(true) => m.made += 1,
                    Ok(false) => m.had += 1,
                    Err(NotMade::Later) if names.get(&f).is_none_or(|t| *t < 40) => {
                        let t = names.get(&f).copied().unwrap_or(0) + 1;
                        todo.push_front((f, t));
                        done -= 1;
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    Err(NotMade::Later) => {
                        m.failed += 1;
                        m.why.get_or_insert("a file it needs keeps changing".into());
                    }
                    Err(NotMade::Never(e)) => {
                        m.failed += 1;
                        m.why.get_or_insert(e);
                    }
                    Err(NotMade::Full(x)) => {
                        m.full = Some(x);
                        going = false;
                        done -= 1;
                    }
                    Err(NotMade::Cancelled) => {
                        going = false;
                        done -= 1;
                    }
                }
                progress(done, n);
            }
        }
        drop(press);
        // (those that were there too: the one who works in the background may not have said yet whose they are)
        store.own_all(&p.uuid, &p.name, &mine);
        self.touched.fetch_add(1, Relaxed);
        self.changed();
        self.wake();
        m
    }
    /// Renders frames of a stretch again, as many as that, and compares them with what is kept, bit for bit: (frames that are kept and were
    /// compared, those that were not equal). What is not equal is thrown away.
    pub fn verify(
        &self,
        seq: &SequenceRef,
        frames: std::ops::Range<i64>,
        samples: i64,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<(i64, Vec<i64>)> {
        let (p, o, store) = (self.doc.snapshot(), self.opts(seq), self.store());
        let reader = self.frames.reader(Priority::Background);
        let step = ((frames.end - frames.start) / samples.max(1)).max(1);
        let (mut n, mut bad) = (0, vec![]);
        for f in frames.step_by(step as usize) {
            if !keep_going() {
                break;
            }
            autorelease(|| -> Result<()> {
                let plan = Plan::build(&p, seq, seq.rate.from_frame(f), &o);
                let Ok(id) = plan.identity() else { return Ok(()) };
                let k = self.on_disk(id.key);
                let Some(kept) = store.get(k, &gpu().background) else { return Ok(()) };
                n += 1;
                if !same(&reader, &plan, &kept)? {
                    loge!("cache", "frame {f} is not what it was: {k}");
                    store.remove(k);
                    self.ram.clear();
                    bad.push(f);
                }
                Ok(())
            })?
        }
        Ok((n, bad))
    }
    /// Costs of a stretch, measured now.
    pub fn measure_now(&self, seq: &SequenceRef, frames: std::ops::Range<i64>) -> Option<Cost> {
        let p = self.doc.snapshot();
        let recipe = Plan::build(&p, seq, seq.rate.from_frame((frames.start + frames.end) / 2), &self.playing(seq)).recipe().ok()?;
        let u = Unknown { from: frames.start, to: frames.end, recipe };
        let c = self.measure(&self.frames.reader(Priority::Background), &p, seq, &u, &|| false)?;
        self.learn(recipe, c);
        self.measured.fetch_add(1, Relaxed);
        self.wake();
        Some(c)
    }
}

/// The picture of a plan, made now, is the one that was kept, in every bit.
pub(super) fn same(reader: &crate::frames::Reader, plan: &Plan, kept: &Packed) -> Result<bool> {
    let set = reader.collect(plan);
    let q = &gpu().background;
    let tex = plan.target(q, fmt::RGBA16F);
    let mut cmd = q.cmd("cache verify");
    let info = Renderer::global().render(&mut cmd, plan, &reader.lookup(&set), &tex, q)?;
    cmd.commit().wait()?;
    Ok(info.final_() && (kept.w, kept.h) == (plan.opts.w, plan.opts.h) && pack::pack_as(q, &tex, kept.shift)?.parts() == kept.parts())
}
/// Renders frames and keeps them, a few at a time: while the GPU draws one, the next is decoded and the last is written.
struct Press<'a> {
    c: &'a Cache,
    reader: &'a crate::frames::Reader,
    p: &'a ProjectRef,
    seq: &'a SequenceRef,
    o: &'a RenderOpts,
    store: &'a Store,
    since: u32,
    flying: std::collections::VecDeque<Flying>,
    /// The furthest frame whose pictures were announced.
    hinted: std::cell::Cell<Option<i64>>,
    /// None: the process ends.
    inside: Option<Inside<'a>>,
}
struct Flying {
    f: i64,
    id: Identity,
    tex: Tex,
    fence: Fence,
}
type Done = (i64, Result<bool, NotMade>);
/// Frames between the decoder and the disk.
const FLYING: usize = 3;
fn never(e: AnyError) -> NotMade {
    NotMade::Never(format!("{e:#}"))
}
impl<'a> Press<'a> {
    fn new(
        c: &'a Cache,
        reader: &'a crate::frames::Reader,
        p: &'a ProjectRef,
        seq: &'a SequenceRef,
        o: &'a RenderOpts,
        store: &'a Store,
        since: u32,
    ) -> Self {
        Press { c, reader, p, seq, o, store, since, flying: Default::default(), hinted: Default::default(), inside: c.gate.enter() }
    }
    fn is_empty(&self) -> bool {
        self.flying.is_empty()
    }
    /// Begins a frame; what has come out meanwhile (true: it was not there yet).
    fn add(&mut self, f: i64, stop: &dyn Fn() -> bool) -> Vec<Done> {
        match self.begin(f, stop) {
            Ok(Some(x)) => self.flying.push_back(x),
            Ok(None) => return vec![(f, Ok(false))],
            Err(e) => return vec![(f, Err(e))],
        }
        if self.flying.len() >= FLYING { self.finish() } else { vec![] }
    }
    fn plan(&self, f: i64) -> Plan {
        Plan::build(self.p, self.seq, self.seq.rate.from_frame(f), self.o)
    }
    /// Announces what comes next. A frame that comes again after its files have rested pulls no window back, and a clip that begins soon is
    /// announced beside those that play.
    fn announce(&self, plan: &Plan, f: i64) {
        let rate = self.seq.rate;
        if self.hinted.get().is_some_and(|h| (h - FLYING as i64..=h).contains(&f)) {
            return;
        }
        let first = self.hinted.replace(Some(f)).is_none();
        self.reader.hint(plan, 1, 6, rate);
        if first || f % 12 == 0 {
            let (at, span) = (|k: i64| self.plan(f + k), rate.nominal() / 2);
            self.reader.hint_next(plan, &at(span), span, &|k| Some(at(k)), 1, 4, rate)
        }
    }
    fn begin(&self, f: i64, stop: &dyn Fn() -> bool) -> Result<Option<Flying>, NotMade> {
        if self.inside.is_none() || self.c.quit.load(Acquire) {
            return Err(NotMade::Cancelled);
        }
        let plan = self.plan(f);
        let id = plan.identity().map_err(|e| NotMade::Never(format!("{e:?}")))?;
        let k = self.c.on_disk(id.key);
        if self.store.there(k) {
            self.store.touch(k);
            return Ok(None);
        }
        if !id.rested {
            return Err(NotMade::Later);
        }
        self.announce(&plan, f);
        let set = self.reader.collect_until(&plan, Some(stop));
        if stop() {
            return Err(NotMade::Cancelled);
        }
        if let Some(x) = set.faults.first() {
            return Err(NotMade::Never(x.text.clone()));
        }
        let q = &gpu().background;
        let tex = plan.target(q, fmt::RGBA16F);
        let mut cmd = q.cmd("cache");
        let info = Renderer::global().render(&mut cmd, &plan, &self.reader.lookup(&set), &tex, q).map_err(never)?;
        if !info.final_() {
            let why = info.warnings.first().cloned().unwrap_or_else(|| "not complete".into());
            return Err(NotMade::Never(why));
        }
        Ok(Some(Flying { f, id, tex, fence: cmd.commit() }))
    }
    /// Waits for the oldest and keeps it.
    fn finish(&mut self) -> Vec<Done> {
        let Some(x) = self.flying.pop_front() else { return vec![] };
        vec![(x.f, self.keep(x))]
    }
    fn keep(&self, x: Flying) -> Result<bool, NotMade> {
        x.fence.wait().map_err(never)?;
        // what nobody has time to write any more is not packed either
        if self.c.quit.load(Acquire) {
            return Err(NotMade::Cancelled);
        }
        // what it was made from is what it was made from all the time
        match self.plan(x.f).identity_now() {
            Ok(now) if now.key == x.id.key && now.rested => {}
            _ => return Err(NotMade::Later),
        }
        // (written as it is written now, and called that)
        let (k, shift) = (self.c.on_disk(x.id.key), self.c.settings().format.shift());
        let packed = pack::pack_as(&gpu().background, &x.tex, shift).map_err(never)?;
        if self.c.quit.load(Acquire) {
            return Err(NotMade::Cancelled);
        }
        match self.store.put(k, &packed, self.since) {
            Ok(Ok(())) => Ok(true),
            Ok(Err(full)) => Err(NotMade::Full(full)),
            Err(e) => Err(never(e)),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::tests::rig;
    use std::collections::HashMap;
    /// As while playing (`the_window_of_a_playing_clip_never_jumps`): a window that jumps ahead and back makes the decoder of a long GOP start over.
    #[test]
    fn the_windows_of_rendering_ahead_never_jump() {
        let (spy, fs, p) = rig(&[90, 30]);
        let seq = p.sequences.values().next().unwrap().clone();
        let c = Cache::new(Arc::new(Document::new((*p).clone())), fs.clone(), Arc::new(crate::background::Background::default()));
        let d = std::env::temp_dir().join(format!("pn-windows-{}", std::process::id()));
        let (store, reader, o) = (Store::new(d.clone(), 1 << 20, 0), fs.reader(Priority::Background), RenderOpts::new(64, 36));
        let press = Press::new(&c, &reader, &p, &seq, &o, &store, 0);
        for f in 0..120 {
            press.announce(&press.plan(f), f);
            // pictures whose files had not rested come again
            if f % 7 == 3 {
                press.announce(&press.plan(f - 2), f - 2);
                press.announce(&press.plan(f), f)
            }
        }
        let told = spy.all.lock().clone();
        assert!(told.iter().all(|x| x.0 == Priority::Background));
        let (mut last, mut streams) = (HashMap::new(), vec![]);
        // (but for those that end: the clip is over)
        for (_, s, next, ..) in told.iter().filter(|x| x.3 != 0) {
            if !streams.contains(s) {
                streams.push(*s)
            }
            let was = last.insert(*s, *next).unwrap_or(*next);
            assert!(*next >= was, "the window went from {was} back to {next}");
        }
        assert_eq!(streams.len(), 2, "both clips are announced, each as its own stream");
        let second = told.iter().position(|x| x.1 == streams[1]).unwrap();
        assert_eq!(told[second].2, 90, "the second clip is announced from its first picture");
        let at = told[..second].iter().map(|x| x.2).max().unwrap();
        assert!((55..90).contains(&at), "it is announced about half a second early, not at frame {at}");
        let _ = std::fs::remove_dir_all(d);
    }
}
