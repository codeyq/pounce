//! Pictures of H.264, AV1 and VP9 that Pounce decoded one after the other (`intra`): what comes in another order than it is shown needs those beside it, and who goes backwards
//! over a group needs all of it. What all clips keep of them is counted in the budget of decoded pictures, and has its share of it: what was used longest ago goes
//! first, and a clip that is being played keeps what its next picture needs.
use super::cache::cache;
use super::soft;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// What decodes them.
pub enum Stream {
    Avc(pn_avc::Stream),
    Soft(soft::Stream),
}
impl Stream {
    fn bytes(&self) -> usize {
        match self {
            Stream::Avc(s) => s.bytes(),
            Stream::Soft(s) => s.bytes(),
        }
    }
}
pub enum Picture {
    Avc(pn_avc::Picture),
    Soft(soft::Picture),
}
impl Picture {
    fn bytes(&self) -> usize {
        match self {
            Picture::Avc(p) => p.bytes(),
            Picture::Soft(p) => p.bytes(),
        }
    }
    pub fn soft(&self) -> Option<soft::Picture> {
        match self {
            Picture::Soft(p) => Some(p.clone()),
            Picture::Avc(_) => None,
        }
    }
}
/// Pictures of a stream that were decoded one after the other.
pub struct Line {
    pub stream: Stream,
    /// The sample that it began with, the last one that a group begins with, and the sample that comes next.
    pub from: u32,
    pub sync: u32,
    pub next: u32,
    /// One of the pictures of this group was damaged; one of the group before.
    pub bad: bool,
    pub before: bool,
    pub kept: VecDeque<(u32, Picture, bool)>,
}
impl Line {
    pub fn new(stream: Stream, start: u32) -> Line {
        Line {
            stream,
            from: start,
            sync: start,
            next: start,
            bad: false,
            before: false,
            kept: Default::default(),
        }
    }
    /// What it takes in memory, at most (a picture that the next ones need and that is kept as well counts twice).
    fn bytes(&self) -> u64 {
        (self.stream.bytes() + self.kept.iter().map(|k| k.1.bytes()).sum::<usize>()) as u64
    }
    /// The sample went in, and its picture did not come yet.
    fn under_way(&self, sample: u32) -> bool {
        matches!(&self.stream, Stream::Soft(s) if s.has_under_way(sample))
    }
    /// Pictures that it keeps however little room there is.
    fn least(&self) -> usize {
        match &self.stream {
            Stream::Avc(_) => LEAST,
            // (what is under way comes before it is asked for)
            Stream::Soft(s) => s.ahead() as usize + 1,
        }
    }
}
/// Places of a stream that are gone on from, and pictures that each of them keeps: enough for those that come in another order, and for going backwards over a
/// group.
const LINES: usize = 3;
pub const KEPT: usize = 16;
/// Pictures that a line of H.264 keeps however little room there is: a frame of H.264 is shown at most so many pictures after it was decoded (max_num_reorder_frames of
/// the levels that such recordings have, Annex E).
const LEAST: usize = 4;
/// A clip that nothing was asked of for so long is not being played.
const IDLE: Duration = Duration::from_secs(2);

/// The lines of a clip.
#[derive(Default)]
pub struct Lines {
    list: Vec<Line>,
    bytes: u64,
    used: Option<Instant>,
}
type Shared = Arc<Mutex<Lines>>;
/// All of them that are open, what was used last at the end, and what they take together.
static OPEN: Mutex<(Vec<Weak<Mutex<Lines>>>, u64)> = Mutex::new((vec![], 0));

/// The lines of one clip, counted while it is open.
pub struct Counted(Shared);
impl Counted {
    pub fn new() -> Counted {
        let l = Shared::default();
        OPEN.lock().0.push(Arc::downgrade(&l));
        Counted(l)
    }
    pub fn lock(&self) -> parking_lot::MutexGuard<'_, Lines> {
        self.0.lock()
    }
    /// What these lines take has changed: it is counted, and where all together are too much those that were used longest ago give theirs up, these last.
    pub fn count(&self, own: &mut Lines) {
        own.used = Some(Instant::now());
        let room = cache().room_beside();
        let mut g = OPEN.lock();
        g.0.retain(|w| w.strong_count() > 0);
        if let Some(i) = g.0.iter().position(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(&self.0))) {
            let w = g.0.remove(i);
            g.0.push(w);
        }
        g.1 = recount(g.1, own);
        let (list, mut all) = (g.0.clone(), g.1);
        for l in list.iter().filter(|w| !std::ptr::eq(w.as_ptr(), Arc::as_ptr(&self.0))).filter_map(Weak::upgrade) {
            if all <= room {
                break;
            }
            // (one that is at work is not waited for: it counts itself)
            let Some(mut l) = l.try_lock() else { continue };
            if l.used.is_none_or(|t| t.elapsed() > IDLE) {
                l.list.clear();
                all = recount(all, &mut l);
            }
            while all > room && l.fewer() {
                all = recount(all, &mut l);
            }
        }
        while all > room && own.fewer() {
            all = recount(all, own);
        }
        g.1 = all;
        cache().set_beside(all);
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        let mut own = self.0.lock();
        let mut g = OPEN.lock();
        g.0.retain(|w| !std::ptr::eq(w.as_ptr(), Arc::as_ptr(&self.0)));
        own.list.clear();
        g.1 = recount(g.1, &mut own);
        cache().set_beside(g.1);
    }
}
fn recount(all: u64, l: &mut Lines) -> u64 {
    let was = std::mem::replace(&mut l.bytes, l.list.iter().map(Line::bytes).sum());
    all.saturating_sub(was) + l.bytes
}
impl Lines {
    /// The line that has a sample, or comes to it from where it is; else a new one from `start`.
    pub fn take(&mut self, start: u32, sample: u32, new: impl FnOnce() -> pn_base::Result<Line>) -> pn_base::Result<Line> {
        let l = &mut self.list;
        let at = l
            .iter()
            .position(|l| l.kept.iter().any(|k| k.0 == sample) || l.under_way(sample))
            .or_else(|| l.iter().position(|l| l.from <= start && (start..=sample).contains(&l.next)));
        Ok(match at {
            Some(k) => l.remove(k),
            None => {
                let line = new()?;
                if l.len() >= LINES {
                    l.remove(0);
                }
                line
            }
        })
    }
    /// The line that was used last is the last one to go.
    pub fn put(&mut self, line: Line) {
        self.list.push(line);
    }
    /// Less of it: the lines that were used before the last one, then pictures of that. False: no less than its next picture needs.
    fn fewer(&mut self) -> bool {
        if self.list.len() > 1 {
            self.list.remove(0);
            return true;
        }
        let Some(l) = self.list.last_mut().filter(|l| l.kept.len() > l.least()) else { return false };
        l.kept.pop_front();
        true
    }
}
impl Line {
    pub fn keep(&mut self, sample: u32, p: Picture, bad: bool) {
        if self.kept.len() >= KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back((sample, p, bad));
    }
}
