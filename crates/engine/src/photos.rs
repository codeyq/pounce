//! Photos of an album, one after the other. A film reads ahead by frames; in an album the next picture is another file, and takes a quarter of a second to develop.
//! So those beside the one that is looked at are developed before somebody goes to them, and until one is there the picture that its camera made of it stands in.
use crate::frames::FrameServer;
use parking_lot::Mutex;
use pn_base::*;
use pn_media::Priority;
use pn_model::*;
use pn_render::{Content, Need, Plan};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

/// The node that makes camera RAW look as its camera showed it, known by its label.
pub const CAMERA: &str = "As the camera showed it";
/// The one that a photo has instead whose profile is none: as light as with the other.
pub const NEUTRAL: &str = "Neutral";

/// Camera RAW that a picture of an album is made of.
fn raw<'a>(plan: &'a Plan, out: &mut Vec<(&'a Need, Id, Id)>) {
    if !plan.seq.album {
        return;
    }
    plan.visit(&mut |p, l| {
        if let (Content::Frame { need, .. }, Some(m)) = (&l.content, &l.media) {
            if m.is_raw_photo() {
                out.extend(p.needs.get(*need).map(|n| (n, l.clip.id, m.id)))
            }
        }
    });
}
/// The photo of an album that is seen at `t`: the clip on top there. A picture of one photo never stands in for another one.
pub fn photo_at(seq: &Sequence, t: Time) -> Option<Id> {
    seq.video.iter().rev().filter(|k| !k.muted).find_map(|k| k.at(t).map(|x| x.1.id))
}
/// The same of a picture that is drawn of a timeline: None of one that is no album (`ViewerFrame::photo`).
pub fn of_frame(seq: &Sequence, t: Time) -> Option<Id> {
    if seq.album { photo_at(seq, t) } else { None }
}
/// A photo that a picture needs and that is not developed yet: its clip, its medium, and how it is there already, if it is.
pub type Missing = (Id, Id, Option<Develop>);
pub fn missing(fs: &FrameServer, plan: &Plan) -> Vec<Missing> {
    let mut v = vec![];
    raw(plan, &mut v);
    v.into_iter().filter(|x| !fs.at_hand(x.0)).map(|x| (x.1, x.2, fs.other_way(x.0))).collect()
}
/// The project in which these photos are there at once: as they were developed before, or what their cameras made of them, with everything that was done to them since
/// (not the node that only makes camera RAW look like that). `large`: what their cameras made of them as large as a window; None where there is nothing of them.
pub fn stand_in(p: &ProjectRef, seq: &SequenceRef, of: &[Missing], large: bool) -> Option<(ProjectRef, SequenceRef)> {
    if large && of.iter().all(|m| m.2.is_some()) {
        return None;
    }
    let mut q = Project::clone(p);
    for (clip, media, was) in of {
        let m = Arc::make_mut(q.media.get_mut(media)?);
        if let Some(was) = was {
            let more = light(m, &m.decode.raw, was);
            m.decode.raw = *was;
            if more != [0.0; 3] {
                relight(&mut q, seq.id, *clip, more)
            }
            continue;
        }
        // (as light, so that what is done to the photo does the same to it; another rendering than Pounce's own makes another picture of that light)
        let (how, space) = match (matches!(p.color.drt.as_str(), "" | "pounce" | "pounce2" | "hue"), large) {
            (true, false) => (pn_media::AS_LIGHT, "davinci-intermediate"),
            (true, true) => (pn_media::AS_LIGHT_LARGE, "davinci-intermediate"),
            (false, false) => (pn_media::AS_SHOWN, "srgb"),
            (false, true) => (pn_media::AS_SHOWN_LARGE, "srgb"),
        };
        m.decode.raw = Develop { reduce: how, ..Default::default() };
        m.color_space_override.clear();
        m.info.color_space = space.into();
        let Ok(c) = q.clip_mut(seq.id, *clip) else { continue };
        // the camera has taken the edges of its lens out already
        for e in c.fx.iter_mut().filter(|e| e.kind == "chromatic_correction") {
            ["red", "blue"].iter().for_each(|k| e.params.reset(k))
        }
        if let Some(g) = c.grade.as_mut() {
            let g = Arc::make_mut(g);
            for n in g.nodes.iter_mut().filter(|n| n.label == CAMERA || n.label == NEUTRAL) {
                n.enabled = false
            }
            // (and not the profile that makes a picture of its light)
            if pn_color::dcp::is(&g.pipeline.lut) {
                g.pipeline = ColorPipeline { look: std::mem::take(&mut g.pipeline.look), look_mix: g.pipeline.look_mix, ..Default::default() }
            }
        }
    }
    let s = q.seq(seq.id)?.clone();
    Some((Arc::new(q), s))
}
/// These photos are there as they were developed for another light.
pub fn relit(p: &Project, of: &[Missing]) -> bool {
    of.iter().any(|(_, media, was)| {
        let d = p.media.get(media).map(|m| m.decode.raw);
        was.zip(d).is_some_and(|(was, d)| Develop { reduce: was.reduce, ..d } != was)
    })
}
/// What a node has to do to a photo that was developed one way (`was`) so that it looks much as if it had been the other way: exposure, temperature and tint. A value that
/// is dragged is seen with every frame so, and as it is when it rests (what a step of each does was measured: commands, `photo/white.rs`).
fn light(m: &MediaItem, d: &Develop, was: &Develop) -> [f32; 3] {
    let says = |k: &str| m.info.meta.get(k).and_then(|v| v.parse::<f32>().ok());
    let of = |d: &Develop| match d.kelvin {
        0 => (says("raw.kelvin").filter(|k| *k >= 1000.0).unwrap_or(5500.0), says("raw.tint").unwrap_or(0.0)),
        k => (k as f32, d.tint as f32 / 10.0),
    };
    let ((k, t), (wk, wt)) = (of(d), of(was));
    let white = if (d.kelvin, d.tint) == (was.kelvin, was.tint) { [0.0; 2] } else { [(1e6 / wk - 1e6 / k) / 0.75, (t - wt) * 1.5] };
    [(d.exposure as f32 - was.exposure as f32) / 100.0, white[0], white[1]]
}
fn relight(p: &mut Project, seq: Id, clip: Id, more: [f32; 3]) {
    let s = schemas::node();
    let r = pn_model::edit::mutate_grade(p, seq, clip, |g| {
        let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector && n.enabled).context("no corrector")?;
        for (k, x) in ["exposure", "temp", "tint"].into_iter().zip(more) {
            let was = n.params.float(s, k, Time::ZERO);
            n.params.set_f(s, k, was + x)?
        }
        Ok(())
    });
    // (without such a node it is seen as it was, until it is developed)
    if let Err(e) = r {
        logd!("photos", "{e:#}")
    }
}
/// A photo began as its camera showed it, and with what import found out about its lens; also when it has another profile now.
pub fn likeness(c: &Clip) -> bool {
    c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.label == CAMERA))
}
/// Where the photos beside one lie, the likeliest first: on in the direction that somebody goes, then back, then one further on.
pub fn beside(seq: &Sequence, t: Time, forward: bool) -> Vec<Time> {
    let mut at: Vec<Time> = seq.video.first().map_or(vec![], |v| v.clips.iter().map(|c| c.start).collect());
    at.sort_unstable();
    let Some(i) = at.partition_point(|s| *s <= t).checked_sub(1).map(|i| i as i64) else { return vec![] };
    let d = if forward { 1 } else { -1 };
    [d, -d, 2 * d].into_iter().filter_map(|k| at.get(usize::try_from(i + k).ok()?).copied()).collect()
}
/// Who comes to the next photo sooner than this looks at none of them.
const QUICK: Duration = Duration::from_millis(250);
/// So long they stay at the one that they were looking for.
pub const STAYS: u64 = 120;
/// And so long a value rests that nobody drags any more. (What is developed for one that has gone by keeps the next pictures waiting for the GPU.)
pub const DRAGS: u64 = 60;
/// Develops photos before they are looked at, one after the other, behind everything that somebody waits for.
pub struct Ahead {
    pub fs: Arc<FrameServer>,
    /// Reads what a picture needs, until it is not wanted any more.
    read: Read,
    todo: Mutex<(Vec<Plan>, bool)>,
    /// Grows with every change of what is wanted.
    rev: AtomicU64,
    /// Where somebody was last: an album, a time, how large it was seen.
    last: Mutex<(Id, Time, (u32, u32))>,
    /// When they came to another photo, and which one it is.
    came: Mutex<(Time, Instant)>,
    forward: AtomicBool,
    over: AtomicBool,
}
type Read = Box<dyn Fn(&Plan, &dyn Fn() -> bool) + Send + Sync>;
impl Ahead {
    pub fn new(fs: &Arc<FrameServer>) -> Arc<Ahead> {
        let reader = fs.reader(Priority::Background);
        Ahead::with(fs, Box::new(move |p, stop| drop(reader.collect_until(p, Some(stop)))))
    }
    fn with(fs: &Arc<FrameServer>, read: Read) -> Arc<Ahead> {
        Arc::new(Ahead { fs: fs.clone(), read, todo: Mutex::default(), rev: 0.into(), last: Mutex::default(), came: Mutex::new((Time(i64::MIN), Instant::now())), forward: true.into(), over: false.into() })
    }
    /// Somebody is at a photo, seen at this size: whether they go forward. None: they were there before.
    pub fn went(&self, seq: Id, t: Time, size: (u32, u32)) -> Option<bool> {
        let mut g = self.last.lock();
        if *g == (seq, t, size) {
            return None;
        }
        if g.0 == seq && g.1 != t {
            self.forward.store(t > g.1, Relaxed)
        }
        *g = (seq, t, size);
        Some(self.forward.load(Relaxed))
    }
    /// Somebody is at a photo that is not developed: whether they only go past it (a held key).
    pub fn past(&self, t: Time) -> bool {
        let mut g = self.came.lock();
        let quick = g.1.elapsed() < QUICK;
        if g.0 == t {
            return false;
        }
        *g = (t, Instant::now());
        quick
    }
    /// The photo that somebody is at has to be developed itself: until it is there nothing else is begun.
    pub fn leave(self: &Arc<Self>) {
        // (those beside it are asked for anew then)
        self.last.lock().2 = (0, 0);
        self.want(vec![])
    }
    /// These are wanted next, nothing else any more.
    pub fn want(self: &Arc<Self>, plans: Vec<Plan>) {
        let mut g = self.todo.lock();
        self.rev.fetch_add(1, AcqRel);
        g.0 = if self.over.load(Acquire) { vec![] } else { plans };
        g.0.reverse();
        if g.0.is_empty() || std::mem::replace(&mut g.1, true) {
            return;
        }
        drop(g);
        let me = self.clone();
        // (who looks may come to wait for a file that this thread is opening: in a low class it does not get to run beside an export)
        sys::spawn("pn.photo.ahead", sys::Qos::UserInitiated, move || me.work());
    }
    /// Nobody looks any more: nothing is read for later, whoever asks.
    pub fn end(&self) {
        self.over.store(true, Release);
        let mut g = self.todo.lock();
        self.rev.fetch_add(1, AcqRel);
        g.0.clear()
    }
    fn work(self: Arc<Self>) {
        /// A thread that goes down does not take reading ahead with it.
        struct Down<'a>(&'a Ahead);
        impl Drop for Down<'_> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    self.0.todo.lock().1 = false
                }
            }
        }
        let _down = Down(&self);
        loop {
            let (plan, rev) = {
                let mut g = self.todo.lock();
                match g.0.pop() {
                    // (what is asked for from here on is another list)
                    Some(p) => (p, self.rev.load(Acquire)),
                    None => {
                        g.1 = false;
                        return;
                    }
                }
            };
            // (what it finds wrong with a file is said when somebody looks at it)
            (self.read)(&plan, &|| self.rev.load(Acquire) != rev);
        }
    }
}
/// The most things that were made at a time, the most memory that several made at a time were counted with together, and the most that one made alone was
/// counted with (it takes what it takes), since `most_at_once` was last asked.
static AT_ONCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static HELD: AtomicU64 = AtomicU64::new(0);
static ALONE: AtomicU64 = AtomicU64::new(0);
pub fn most_at_once() -> (usize, u64, u64) {
    (AT_ONCE.swap(0, Relaxed), HELD.swap(0, Relaxed), ALONE.swap(0, Relaxed))
}
/// Makes things on several threads and takes them on this one, in their order; `take` is given what waits for the next one. What is made is never more than
/// `at_once` ahead of what was taken.
pub fn in_turn<T: Send>(n: usize, at_once: usize, make: &(dyn Fn(usize) -> Result<T> + Sync), cancelled: &(dyn Fn() -> bool + Sync), take: impl FnMut(usize, &mut dyn FnMut() -> Result<T>) -> Result<()>) -> Result<()> {
    in_turn_within(n, at_once, &Within { most: u64::MAX, making: &|_| 0, beside: &|_| 0, made: &|_| 0 }, &|k, _| make(k), cancelled, take)
}
/// The memory that things take which are made several at a time.
pub struct Within<'a, T> {
    /// All of them together at the most.
    pub most: u64,
    /// One while it is made, until whoever makes it says that it takes less from there on.
    pub making: &'a (dyn Fn(usize) -> u64 + Sync),
    /// What one of those takes beside that which are made at a time when this one is begun, never two of them at once.
    pub beside: &'a (dyn Fn(usize) -> u64 + Sync),
    /// One that is there, until it was taken.
    pub made: &'a (dyn Fn(&T) -> u64 + Sync),
}
/// The same, where they take memory: no more than `within.most` together, those that are made and those that wait to be taken. One that takes more is made alone; they are
/// begun in their order, so that a large one waits until there is room for it, and those after it wait for it. `make` is given what it says how much memory is left to it with.
pub fn in_turn_within<T: Send>(
    n: usize,
    at_once: usize,
    within: &Within<T>,
    make: &(dyn Fn(usize, &dyn Fn(u64)) -> Result<T> + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
    mut take: impl FnMut(usize, &mut dyn FnMut() -> Result<T>) -> Result<()>,
) -> Result<()> {
    if n < 2 {
        return (0..n).try_for_each(|k| take(k, &mut || make(k, &|_| ())));
    }
    struct State<T> {
        next: usize,
        taken: usize,
        over: bool,
        made: std::collections::BTreeMap<usize, (Result<T>, u64)>,
        /// What is being made, and the memory that it takes and that what is there takes.
        making: usize,
        held: u64,
    }
    let (most, weight) = (within.most, within.making);
    let st = (Mutex::new(State { next: 0, taken: 0, over: false, made: Default::default(), making: 0, held: 0 }), parking_lot::Condvar::new());
    let work = || loop {
        let (k, w) = {
            let mut g = st.0.lock();
            let mut known: Option<(usize, (u64, u64))> = None;
            let (k, (w, beside)) = loop {
                if g.over || g.next >= n {
                    return;
                }
                let k = g.next;
                if k < g.taken + at_once {
                    let need = match known {
                        Some((j, w)) if j == k => w,
                        _ => known.insert((k, (weight(k), (within.beside)(k)))).1,
                    };
                    if g.held == 0 || g.held.saturating_add(need.0).saturating_add(need.1) <= most {
                        break (k, need);
                    }
                }
                st.1.wait(&mut g)
            };
            (g.next, g.making, g.held) = (k + 1, g.making + 1, g.held.saturating_add(w));
            AT_ONCE.fetch_max(g.making, Relaxed);
            if g.making > 1 { &HELD } else { &ALONE }.fetch_max(g.held.saturating_add(beside), Relaxed);
            (k, w)
        };
        // (never more than it was begun with: those beside it were begun by that)
        let now = std::cell::Cell::new(w);
        let takes = |less: u64| {
            let (was, less) = (now.get(), less.min(now.get()));
            now.set(less);
            st.0.lock().held -= was - less;
            st.1.notify_all()
        };
        // (a thread that goes down says so: nobody waits for what it was making)
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| if cancelled() { Err(anyhow!("cancelled")) } else { make(k, &takes) }))).unwrap_or_else(|_| Err(anyhow!("internal error")));
        takes(r.as_ref().map_or(0, |r| (within.made)(r)));
        let mut g = st.0.lock();
        g.making -= 1;
        g.made.insert(k, (r, now.get()));
        drop(g);
        st.1.notify_all()
    };
    std::thread::scope(|s| {
        /// Whoever takes may go down too: the threads end all the same, or the scope would wait for them for ever.
        struct Over<'a>(&'a dyn Fn());
        impl Drop for Over<'_> {
            fn drop(&mut self) {
                (self.0)()
            }
        }
        let end = || {
            st.0.lock().over = true;
            st.1.notify_all();
        };
        let _over = Over(&end);
        (0..at_once.min(n)).for_each(|_| drop(sys::spawn_in(s, "pn.photo.out", sys::Qos::UserInitiated, work)));
        (0..n).try_for_each(|k| {
            let mut had = 0;
            let r = take(k, &mut || {
                let mut g = st.0.lock();
                loop {
                    if let Some((r, held)) = g.made.remove(&k) {
                        (g.taken, had) = (k + 1, held);
                        st.1.notify_all();
                        return r;
                    }
                    st.1.wait(&mut g)
                }
            });
            // (whoever took it has done with it)
            if had > 0 {
                st.0.lock().held -= had;
                st.1.notify_all()
            }
            r
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    const LONG: Duration = Duration::from_secs(20);
    fn plan(at: i64) -> Plan {
        let (p, s) = (Arc::new(Project::default()), Arc::new(Sequence::default()));
        Plan::build(&p, &s, Time(at), &pn_render::RenderOpts::new(16, 16))
    }
    /// Says what is read; what is at 0 is read until it is not wanted any more, and that at -1 brings the thread down.
    fn ahead() -> (Arc<Ahead>, Receiver<(i64, bool)>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let read = move |p: &Plan, stop: &dyn Fn() -> bool| {
            let t = std::time::Instant::now();
            tx.lock().send((p.t.0, false)).unwrap();
            assert!(p.t.0 != -1, "the thread goes down, as it should");
            while p.t.0 == 0 && !stop() && t.elapsed() < LONG / 4 {
                std::thread::sleep(Duration::from_millis(1))
            }
            tx.lock().send((p.t.0, stop())).unwrap()
        };
        (Ahead::with(&Arc::new(FrameServer::default()), Box::new(read)), rx)
    }
    /// The photo of a moment of an album is the clip on top there, of tracks that are heard and seen; between photos and after the last there is none, and a
    /// picture of one photo is never that of the next (a person who goes from photo to photo faster than they are developed rates what they see).
    #[test]
    fn the_photo_of_a_moment_is_the_clip_on_top_there() {
        let r = FrameRate::new(25, 1);
        let clip = |id: Id, at: i64| Arc::new(Clip { id, start: r.from_frame(at), dur: r.from_frame(1), ..Default::default() });
        let track = |clips: Vec<ClipRef>, muted: bool| Arc::new(Track { clips, muted, ..Default::default() });
        let mut q = Sequence { rate: r, album: true, video: vec![track(vec![clip(12, 0), clip(13, 1), clip(14, 3)], false)], ..Default::default() };
        let at = |q: &Sequence, f: i64| photo_at(q, r.from_frame(f));
        assert_eq!([0, 1, 2, 3, 4].map(|f| at(&q, f)), [Some(12), Some(13), None, Some(14), None]);
        assert_ne!(at(&q, 0), at(&q, 1));
        // what lies above wins; a track that is off does not
        q.video.push(track(vec![clip(20, 1)], true));
        assert_eq!(at(&q, 1), Some(13));
        q.video.push(track(vec![clip(21, 1)], false));
        assert_eq!((at(&q, 0), at(&q, 1)), (Some(12), Some(21)));
    }
    /// What is wanted anew takes the place of what was wanted before, all of it is read, and in its order.
    #[test]
    fn the_last_list_is_read() {
        let (a, rx) = ahead();
        a.want(vec![plan(0), plan(1)]);
        assert_eq!(rx.recv_timeout(LONG), Ok((0, false)));
        a.want(vec![plan(2), plan(3)]);
        let all: Vec<_> = (0..5).map(|_| rx.recv_timeout(LONG).unwrap()).collect();
        assert_eq!(all, [(0, true), (2, false), (2, false), (3, false), (3, false)]);
    }
    /// The player is over: what is read is let go of, and nothing more is.
    #[test]
    fn it_ends_with_the_player() {
        let (a, rx) = ahead();
        a.want(vec![plan(0), plan(1)]);
        assert_eq!(rx.recv_timeout(LONG), Ok((0, false)));
        a.end();
        assert_eq!(rx.recv_timeout(LONG), Ok((0, true)));
        a.want(vec![plan(2)]);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        let pb = crate::playback::Playback::new(Arc::new(Document::default()), Arc::new(FrameServer::default()));
        pb.shutdown();
        assert!(pb.beside.over.load(Acquire));
    }
    /// The viewer waits for a file that is being opened, whoever opens it: that thread has to run on a busy machine too.
    #[test]
    fn it_is_of_the_class_of_who_looks() {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let a = Ahead::with(&Arc::new(FrameServer::default()), Box::new(move |_, _| tx.lock().send(sys::thread_qos()).unwrap()));
        a.want(vec![plan(1)]);
        assert!(matches!(rx.recv_timeout(LONG), Ok(sys::Qos::UserInitiated)));
    }
    #[test]
    fn a_thread_that_goes_down_is_replaced() {
        let (a, rx) = ahead();
        a.want(vec![plan(-1)]);
        assert_eq!(rx.recv_timeout(LONG), Ok((-1, false)));
        let t = std::time::Instant::now();
        while a.todo.lock().1 {
            assert!(t.elapsed() < LONG, "nothing is read ahead any more");
            std::thread::sleep(Duration::from_millis(1))
        }
        a.want(vec![plan(7)]);
        assert_eq!(rx.recv_timeout(LONG), Ok((7, false)));
    }
    /// On in the direction that somebody goes, back, and one further on; nothing beyond the ends.
    #[test]
    fn those_beside_a_photo() {
        let clip = |i: i64| Arc::new(Clip { id: i as u64 + 1, start: Time(i * 10), dur: Time(10), ..Default::default() });
        let s = Sequence { album: true, video: vec![Arc::new(Track { clips: (0..5).map(clip).collect(), ..Default::default() })], ..Default::default() };
        let at = |t, on| beside(&s, Time(t), on).into_iter().map(|t| t.0).collect::<Vec<_>>();
        assert_eq!((at(20, true), at(25, false)), (vec![30, 10, 40], vec![10, 30, 0]));
        assert_eq!((at(0, true), at(40, true)), (vec![10, 20], vec![30]));
        let (a, _rx) = ahead();
        let went = |t| a.went(1, Time(t), (9, 9));
        assert_eq!([went(0), went(10), went(10), went(0)], [Some(true), Some(true), None, Some(false)]);
        // a held key goes past photos; one that is changed is stayed at, and so is the next one after a while
        assert_eq!([a.past(Time(0)), a.past(Time(10)), a.past(Time(10))], [true, true, false]);
        a.came.lock().1 -= QUICK;
        assert!(!a.past(Time(20)));
        // (one that was developed for itself: what is beside it is asked for again, and the direction stays)
        a.leave();
        assert_eq!(went(0), Some(false));
    }
    /// Instead of a photo that is not developed: what its camera made of it, with everything that was done to it but the node that only makes it look like that; where
    /// it is there at another size, that.
    #[test]
    fn what_stands_in_for_a_photo() {
        let node = |label: &str| Node { label: label.into(), enabled: true, ..Default::default() };
        let grade = Arc::new(Grade { nodes: vec![node(CAMERA), node("mine")], ..Default::default() });
        let mut p = Project::default();
        p.media.insert(3, Arc::new(MediaItem { id: 3, ..Default::default() }));
        let c = Clip { id: 4, media: 3, dur: Time(10), grade: Some(grade), ..Default::default() };
        p.sequences.insert(1, Arc::new(Sequence { id: 1, album: true, video: vec![Arc::new(Track { id: 2, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() }));
        let (p, s) = (Arc::new(p.clone()), p.sequences[&1].clone());
        let on = |p: &ProjectRef| p.sequences[&1].video[0].clips[0].grade.as_ref().unwrap().nodes.iter().map(|n| n.enabled).collect::<Vec<_>>();
        let (q, _) = stand_in(&p, &s, &[(4, 3, None)], false).unwrap();
        assert_eq!((q.media[&3].decode.raw.reduce, q.media[&3].info.color_space.as_str(), on(&q)), (pn_media::AS_LIGHT, "davinci-intermediate", vec![false, true]));
        assert_eq!(stand_in(&p, &s, &[(4, 3, None)], true).unwrap().0.media[&3].decode.raw.reduce, pn_media::AS_LIGHT_LARGE);
        assert!(stand_in(&p, &s, &[(4, 3, Some(Develop::default()))], true).is_none(), "it is there as it was developed");
        let (q, _) = stand_in(&p, &s, &[(4, 3, Some(Develop { reduce: 3, ..Default::default() }))], false).unwrap();
        assert_eq!((q.media[&3].decode.raw.reduce, on(&q)), (3, vec![true, true]));
        // a light that is dragged: the photo as it was developed before, and a node that makes the rest of the way
        let mut p = Project::clone(&p);
        Arc::make_mut(p.media.get_mut(&3).unwrap()).decode.raw = Develop { kelvin: 5000, tint: 40, exposure: 50, ..Default::default() };
        let was = Develop { kelvin: 4000, tint: 20, ..Default::default() };
        // (one that is only there at another size is developed at once)
        assert!(relit(&p, &[(4, 3, Some(was))]) && !relit(&p, &[(4, 3, Some(Develop { reduce: 3, ..p.media[&3].decode.raw }))]) && !relit(&p, &[(4, 3, None)]));
        let (q, _) = stand_in(&Arc::new(p), &s, &[(4, 3, Some(was))], false).unwrap();
        let n = &q.sequences[&1].video[0].clips[0].grade.as_ref().unwrap().nodes[0];
        let v = ["exposure", "temp", "tint"].map(|k| n.params.float(schemas::node(), k, Time::ZERO));
        assert_eq!(q.media[&3].decode.raw.kelvin, 4000);
        assert!(v.iter().zip([0.5, 66.67, 3.0]).all(|(a, b)| (a - b).abs() < 0.01), "{v:?}");
    }
    /// Whatever is made first is taken in its order, and never more than so much is made ahead of it.
    #[test]
    fn photos_are_written_in_their_order() {
        ends(|| {
            let (made, taken) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let make = |k: usize| {
                let n = made.fetch_add(1, Ordering::SeqCst) + 1;
                assert!(n <= taken.load(Ordering::SeqCst) + 4, "{n} were begun when {} had been taken", taken.load(Ordering::SeqCst));
                std::thread::sleep(std::time::Duration::from_millis([9, 1, 5][k % 3]));
                Ok(k)
            };
            let mut v = vec![];
            in_turn(20, 3, &make, &|| false, |k, made| {
                assert_eq!(made()?, k);
                v.push(k);
                taken.store(k + 1, Ordering::SeqCst);
                Ok(())
            }).unwrap();
            assert_eq!(v, (0..20).collect::<Vec<_>>());
        })
    }
    /// Things that take memory while they are made: small ones several at a time, never more than they may take together, a large one alone; in their order.
    #[test]
    fn several_at_once_within_their_memory() {
        ends(|| {
            let weight = |k: usize| if k % 5 == 3 { 9 } else { 2 };
            let (making, held, most) = (AtomicUsize::new(0), AtomicU64::new(0), AtomicUsize::new(0));
            let make = |k: usize, _: &dyn Fn(u64)| {
                let (m, h) = (making.fetch_add(1, Ordering::SeqCst) + 1, held.fetch_add(weight(k), Ordering::SeqCst) + weight(k));
                assert!(m == 1 || h <= 10, "{m} at a time with {h}");
                most.fetch_max(m, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(15));
                (making.fetch_sub(1, Ordering::SeqCst), held.fetch_sub(weight(k), Ordering::SeqCst));
                Ok(k)
            };
            let _ = most_at_once();
            let mut v = vec![];
            in_turn_within(20, 4, &Within { most: 10, making: &weight, beside: &|_| 0, made: &|_| 0 }, &make, &|| false, |k, made| {
                assert_eq!(made()?, k);
                v.push(k);
                Ok(())
            }).unwrap();
            assert_eq!(v, (0..20).collect::<Vec<_>>());
            let (at_once, counted, _) = most_at_once();
            assert!(most.load(Ordering::SeqCst) >= 3 && at_once >= 3 && at_once <= 4 && counted <= 10, "{} {at_once} {counted}", most.load(Ordering::SeqCst));
        })
    }
    /// Things of which each takes nearly all there is: the next one begins beside one that said that it takes less from there on, and not before.
    #[test]
    fn one_that_takes_less_makes_room() {
        ends(|| {
            for says in [true, false] {
                let (begun, light) = (AtomicUsize::new(0), AtomicUsize::new(0));
                let make = |k: usize, takes: &dyn Fn(u64)| {
                    // (all before it say so before it begins)
                    assert!(begun.fetch_add(1, Ordering::SeqCst) == light.load(Ordering::SeqCst), "it begins too soon");
                    std::thread::sleep(Duration::from_millis(10));
                    light.fetch_add(1, Ordering::SeqCst);
                    if says {
                        takes(2);
                        // until the next one has begun
                        let t = Instant::now();
                        while k < 4 && begun.load(Ordering::SeqCst) < k + 2 {
                            ensure!(t.elapsed() < LONG / 4, "there is room, and nobody begins");
                            std::thread::sleep(Duration::from_millis(1))
                        }
                    }
                    Ok(k)
                };
                let mut v = vec![];
                in_turn_within(5, 3, &Within { most: 10, making: &|_| 8, beside: &|_| 0, made: &|_| 0 }, &make, &|| false, |_, made| { v.push(made()?); Ok(()) }).unwrap();
                assert_eq!(v, (0..5).collect::<Vec<_>>());
            }
        })
    }
    /// What one of them takes beside the rest has room too, once, whichever it is.
    #[test]
    fn one_of_them_takes_more() {
        ends(|| {
            for (beside, at_once) in [(0, 3), (3, 2), (4, 2), (5, 1), (50, 1)] {
                let (making, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
                let make = |k: usize, _: &dyn Fn(u64)| {
                    most.fetch_max(making.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(15));
                    making.fetch_sub(1, Ordering::SeqCst);
                    Ok(k)
                };
                let mut v = vec![];
                in_turn_within(12, 4, &Within { most: 10, making: &|_| 3, beside: &|_| beside, made: &|_| 0 }, &make, &|| false, |_, made| { v.push(made()?); Ok(()) }).unwrap();
                // (on a Mac that has no time one of them may come too late to be beside the others)
                let n = most.load(Ordering::SeqCst);
                assert!(v == (0..12).collect::<Vec<_>>() && n <= at_once && n + 1 >= at_once, "{n} at a time beside {beside}, {v:?}");
            }
        })
    }
    /// One that is there takes memory until whoever takes it has done with it: those after it wait so long.
    #[test]
    fn what_waits_to_be_taken_takes_memory() {
        ends(|| {
            let (there, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let make = |k: usize, _: &dyn Fn(u64)| {
                most.fetch_max(there.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                Ok(k)
            };
            let mut v = vec![];
            in_turn_within(12, 4, &Within { most: 10, making: &|_| 4, beside: &|_| 0, made: &|_| 4 }, &make, &|| false, |_, made| {
                v.push(made()?);
                std::thread::sleep(Duration::from_millis(20));
                there.fetch_sub(1, Ordering::SeqCst);
                Ok(())
            }).unwrap();
            assert_eq!(v, (0..12).collect::<Vec<_>>());
            assert_eq!(most.load(Ordering::SeqCst), 2, "of four bytes each, of ten");
        })
    }
    /// One that cannot be made ends it, with those before it taken; so does one that brings its thread down, and nobody waits for it.
    #[test]
    fn one_that_goes_wrong_ends_it() {
        ends(|| {
            for goes_down in [false, true] {
                let make = |k: usize| if k == 2 && goes_down { panic!("as it should") } else if k == 2 { Err(anyhow!("it is damaged")) } else { Ok(k) };
                let mut v = vec![];
                let e = in_turn(6, 2, &make, &|| false, |_, made| { v.push(made()?); Ok(()) }).unwrap_err().to_string();
                assert_eq!((v, e.as_str()), (vec![0, 1], if goes_down { "internal error" } else { "it is damaged" }));
            }
        })
    }
    #[test]
    fn who_takes_may_go_down() {
        ends(|| {
            let r = std::panic::catch_unwind(|| in_turn(9, 2, &|k| Ok(k), &|| false, |k, made| { made()?; assert!(k < 2, "as it should"); Ok(()) }));
            assert!(r.is_err())
        })
    }
    /// It ends within `LONG`: threads that wait for one another for ever are an error here, and hold nobody up.
    /// (one at a time: what is counted of them, `most_at_once`, is counted for the whole program)
    fn ends(f: impl FnOnce() + Send + 'static) {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            drop(tx.send(r.is_ok()))
        });
        assert_eq!(rx.recv_timeout(LONG), Ok(true), "it went wrong, or stands still");
    }
}
