//! One render is of one state of what it reads by path and keeps in memory: LUTs, OpenColorIO configurations, models with their pictures, pictures in titles, files of
//! one picture that are footage or mattes, Cryptomattes of such files. They are, for the threads of a render, what they were when they were first asked for, whatever is
//! written to their files meanwhile. Everybody else sees them as they are. Recordings and image sequences are too large to be held: who renders asks at the end whether
//! they are what they were (`others`).
use crate::ocio::Program;
use crate::*;
use pn_color::ocio::Config;
use pn_media::{Cryptomatte, OpenOptions, Pictures, Stamp, VideoSource};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

type Kept<K, V> = Mutex<HashMap<K, Result<V, String>>>;
#[derive(Default)]
pub struct Held {
    pub(crate) luts: Kept<String, (Arc<pn_color::Lut>, Tex)>,
    pub(crate) configs: Kept<String, Arc<Config>>,
    pub(crate) programs: Kept<(String, String), Arc<Program>>,
    /// (by the file and the variants that are chosen of it)
    pub(crate) models: Kept<(PathBuf, String), Arc<crate::three::assets::Loaded>>,
    /// Pictures in titles, with what their files were called by then.
    pub(crate) pictures: Mutex<HashMap<String, (u64, Arc<crate::titles::Picture>)>>,
    pub(crate) crypto: Mutex<HashMap<PathBuf, Arc<Cryptomatte>>>,
    /// What the files of all of these are called by (`identity`, `comp::crypto::written`).
    names: Mutex<HashMap<PathBuf, (u64, u64)>>,
    stills: Mutex<Stills>,
    /// A still is held: until then a frame asks nothing of them (a render that has none costs what it did).
    any: std::sync::atomic::AtomicBool,
}
/// Where a picture of a file comes from: the file, which of its streams, how it is opened.
pub type Of = (String, u32, OpenOptions);
struct Still {
    src: Arc<dyn VideoSource>,
    frame: Option<FrameRef>,
    used: u64,
}
#[derive(Default)]
struct Stills {
    of: HashMap<Of, Still>,
    /// Every file that was opened, how, and what it was then; and whether one of its pictures had to be given back.
    seen: HashMap<String, Vec<(Pictures, Stamp, bool)>>,
    clock: u64,
}
/// Bytes of decoded pictures that are held: those used last.
const MOST: u64 = 2 << 30;
thread_local! { static HELD: RefCell<Option<Arc<Held>>> = const { RefCell::new(None) } }
/// What this thread is bound to.
pub fn now() -> Option<Arc<Held>> {
    HELD.with_borrow(Clone::clone)
}
/// For as long as it lives; it does not leave its thread.
pub struct Bound(Option<Arc<Held>>, PhantomData<*const ()>);
impl Held {
    pub fn bind(self: &Arc<Self>) -> Bound {
        Bound(HELD.replace(Some(self.clone())), PhantomData)
    }
}
impl Drop for Bound {
    fn drop(&mut self) {
        HELD.set(self.0.take())
    }
}
impl Held {
    /// The file is called by what it is now from here on: what was read of it a moment ago is held.
    pub(crate) fn name(&self, p: &Path) {
        if !self.names.lock().contains_key(p) {
            self.name_as(p, crate::identity::file_now(p))
        }
    }
    pub(crate) fn name_as(&self, p: &Path, id: u64) {
        let written = crate::comp::crypto::written_now(&p.to_string_lossy());
        self.names.lock().entry(p.into()).or_insert((id, written));
    }
    pub(crate) fn named(&self, p: &Path) -> Option<(u64, u64)> {
        self.names.lock().get(p).copied()
    }
    /// A file that is opened is this one, if it is opened for the first time. False: it was another one before (and what is read of it now is not held as all of it).
    pub fn saw(&self, path: &str, how: Pictures, stamp: Stamp) -> bool {
        let mut g = self.stills.lock();
        if !g.seen.contains_key(path) {
            g.seen.insert(path.into(), vec![]);
        }
        let v = g.seen.get_mut(path).expect("just put there");
        let e = match v.iter().position(|x| x.0 == how) {
            Some(i) => &mut v[i],
            None => {
                v.push((how, stamp, false));
                v.last_mut().expect("just put there")
            }
        };
        if e.1 != stamp {
            e.2 = true
        }
        e.1 == stamp
    }
    /// (asked of every frame: nothing is made for it)
    pub fn was_seen(&self, path: &str, how: Pictures) -> bool {
        self.stills.lock().seen.get(path).is_some_and(|v| v.iter().any(|x| x.0 == how))
    }
    /// A still is held (frames ask nothing of them before).
    pub fn holds_stills(&self) -> bool {
        self.any.load(std::sync::atomic::Ordering::Acquire)
    }
    /// The picture of a file of one picture.
    pub fn still(&self, k: &Of) -> Option<(Arc<dyn VideoSource>, Option<FrameRef>)> {
        if !self.holds_stills() {
            return None;
        }
        let mut g = self.stills.lock();
        g.clock += 1;
        let now = g.clock;
        g.of.get_mut(k).map(|s| {
            s.used = now;
            (s.src.clone(), s.frame.clone())
        })
    }
    pub fn keep_source(&self, k: Of, src: Arc<dyn VideoSource>) {
        let mut g = self.stills.lock();
        g.clock += 1;
        let used = g.clock;
        self.name(Path::new(&k.0));
        g.of.entry(k).or_insert(Still { src, frame: None, used });
        self.any.store(true, std::sync::atomic::Ordering::Release)
    }
    pub fn keep_frame(&self, k: &Of, f: &FrameRef) {
        self.keep_within(k, f, MOST)
    }
    fn keep_within(&self, k: &Of, f: &FrameRef, most: u64) {
        if !self.holds_stills() {
            return;
        }
        let mut g = self.stills.lock();
        let Some(s) = g.of.get_mut(k) else { return };
        s.frame.get_or_insert_with(|| f.clone());
        let mut sum: u64 = g.of.values().filter_map(|s| s.frame.as_ref()).map(|f| f.bytes()).sum();
        while sum > most {
            let old = g.of.iter().filter(|x| x.0 != k && x.1.frame.is_some()).min_by_key(|x| x.1.used).map(|x| x.0.clone());
            let Some(old) = old else { break };
            let gone = g.of.remove(&old).and_then(|s| s.frame);
            sum -= gone.map_or(0, |f| f.bytes());
            // (used again it is read again)
            g.seen.get_mut(&old.0).into_iter().flatten().for_each(|x| x.2 = true)
        }
    }
    /// It could not be decoded: it is opened again.
    pub fn forget(&self, k: &Of) {
        if !self.holds_stills() {
            return;
        }
        let mut g = self.stills.lock();
        if g.of.get(k).is_some_and(|s| s.frame.is_none()) {
            g.of.remove(k);
            if !g.of.keys().any(|x| x.0 == k.0) {
                g.seen.remove(&k.0);
            }
        }
    }
    /// Files that were opened, as they were then, with those left out of which all that was read is held.
    pub fn opened(&self) -> Vec<(String, Pictures, Stamp)> {
        let g = self.stills.lock();
        let held = |p: &str| g.of.iter().any(|x| x.0.0 == p && x.1.frame.is_some());
        g.seen.iter().flat_map(|(p, v)| v.iter().filter(|x| x.2 || !held(p)).map(|x| (p.clone(), x.0, x.1))).collect()
    }
    /// All that was read of the file is held.
    pub fn has(&self, path: &str) -> bool {
        let g = self.stills.lock();
        g.seen.get(path).is_some_and(|v| v.iter().any(|x| !x.2)) && g.of.iter().any(|x| x.0.0 == path && x.1.frame.is_some())
    }
}
/// Of those that look things up by the path alone: what is held, or what `read` gives, held from now on.
pub(crate) fn once<K: std::hash::Hash + Eq + Clone, V: Clone>(of: impl Fn(&Held) -> &Kept<K, V>, k: &K, file: &Path, read: impl FnOnce() -> Result<V>) -> Result<V> {
    let Some(h) = now() else { return read() };
    if let Some(v) = of(&h).lock().get(k) {
        return v.clone().map_err(|e| anyhow!("{e}"));
    }
    let v = read();
    h.name(file);
    of(&h).lock().entry(k.clone()).or_insert_with(|| v.as_ref().map(Clone::clone).map_err(|e| format!("{e:#}")));
    v
}
