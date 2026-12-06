//! What is wrong with this Mac right now, in one list (plat-resilience). Each fault is told by whoever meets it and taken back by what mends it: nobody goes round
//! and asks, and as long as nothing is wrong a look at the list is one load of a number. The bottom bar, the messages of the window and agents (`app_info
//! topic=health`) read the same lines; every line has something that helps. Of disks and volumes the mending is seen by whoever looks at the list: room that somebody
//! made elsewhere tells nobody.
use parking_lot::Mutex;
use pn_base::*;
use pn_model::Document;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// The GPU draws nothing, also after everything on it was made anew.
    Gpu,
    /// There is no memory of the GPU for what is drawn.
    GpuMemory,
    /// The system has no memory left.
    Memory,
    /// A volume is full.
    Disk,
    /// A volume of the project's media has gone.
    Volume,
    /// The output device does not run.
    Sound,
    /// The system's decoders refuse.
    Decoder,
    /// What is not in the project's file cannot be kept elsewhere either.
    Unkept,
}
impl Fault {
    pub const ALL: [Fault; 8] = [Fault::Gpu, Fault::GpuMemory, Fault::Memory, Fault::Disk, Fault::Volume, Fault::Sound, Fault::Decoder, Fault::Unkept];
    pub fn id(self) -> &'static str {
        match self {
            Fault::Gpu => "gpu",
            Fault::GpuMemory => "gpu_memory",
            Fault::Memory => "memory",
            Fault::Disk => "disk",
            Fault::Volume => "volume",
            Fault::Sound => "sound",
            Fault::Decoder => "decoder",
            Fault::Unkept => "unkept",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub fault: Fault,
    /// Of which of them: a volume, a device, a file. Empty where there is one.
    pub what: String,
    /// In the words of whoever met it.
    pub why: String,
    pub since: SystemTime,
    /// Runs on: a line that comes again is another one.
    pub no: u64,
    /// Where it was met: what is asked whether it is over.
    at: PathBuf,
}
/// Something that is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub fault: Fault,
    pub what: String,
    pub since: SystemTime,
    pub until: SystemTime,
}
const PAST: usize = 20;
/// So much more than nothing must be free on a volume that was full before it counts as mended.
pub const ROOM: u64 = 1_000_000_000;
/// Who looks at the list often sees what a disk says as old as this.
const LOOKS: Duration = Duration::from_millis(800);

type Told = Box<dyn Fn() + Send + Sync>;
#[derive(Default)]
struct List {
    lines: Vec<Line>,
    past: Vec<Past>,
    no: u64,
    looked: Option<Instant>,
}
#[derive(Default)]
pub struct Health {
    l: Mutex<List>,
    /// Lines that are there (low half), and how often the list has changed.
    count: AtomicU64,
    told: OnceLock<Told>,
}
impl Health {
    /// How many faults there are now.
    pub fn count(&self) -> usize {
        (self.count.load(Acquire) & 0xffff) as usize
    }
    /// Another number whenever something has changed.
    pub fn rev(&self) -> u64 {
        self.count.load(Acquire) >> 16
    }
    /// `f` is called on whatever thread tells of a change: the window looks again.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        let _ = self.told.set(Box::new(f));
    }
    fn changed(&self, l: &List) {
        self.count.store((self.rev() + 1) << 16 | l.lines.len().min(0xffff) as u64, Release);
    }
    /// There is such a fault. True: it is news.
    pub fn tell(&self, fault: Fault, what: &str, why: &str) -> bool {
        self.tell_at(fault, what, why, Path::new(what))
    }
    fn tell_at(&self, fault: Fault, what: &str, why: &str, at: &Path) -> bool {
        let mut l = self.l.lock();
        if let Some(x) = l.lines.iter_mut().find(|x| x.fault == fault && x.what == what) {
            if x.why != why {
                x.why = why.into();
                self.changed(&l)
            }
            return false;
        }
        l.no += 1;
        let no = l.no;
        l.lines.push(Line { fault, what: what.into(), why: why.into(), since: SystemTime::now(), no, at: at.into() });
        self.changed(&l);
        drop(l);
        logw!("health", "{}{}{what}: {why}", fault.id(), if what.is_empty() { "" } else { " of " });
        self.say();
        true
    }
    fn say(&self) {
        if let Some(f) = self.told.get() {
            f()
        }
    }
    /// It is over; `None`: whatever it was about.
    pub fn over(&self, fault: Fault, what: Option<&str>) {
        // (said for every picture that is there)
        if self.count() == 0 {
            return;
        }
        let gone = self.end(|x| x.fault == fault && what.is_none_or(|w| w == x.what));
        if gone {
            self.say()
        }
    }
    fn end(&self, which: impl Fn(&Line) -> bool) -> bool {
        let mut l = self.l.lock();
        let gone: Vec<Line> = l.lines.extract_if(.., |x| which(x)).collect();
        for x in &gone {
            logi!("health", "{} is over", x.fault.id());
            l.past.push(Past { fault: x.fault, what: x.what.clone(), since: x.since, until: SystemTime::now() });
        }
        let n = l.past.len().saturating_sub(PAST);
        l.past.drain(..n);
        if !gone.is_empty() {
            self.changed(&l)
        }
        !gone.is_empty()
    }
    /// Something that was over before anybody had to know.
    pub fn was(&self, fault: Fault, what: &str, since: SystemTime) {
        let mut l = self.l.lock();
        l.past.push(Past { fault, what: what.into(), since, until: SystemTime::now() });
        let n = l.past.len().saturating_sub(PAST);
        l.past.drain(..n);
    }
    /// What is wrong now, the oldest first.
    pub fn list(&self) -> Vec<Line> {
        if self.count() == 0 {
            return vec![];
        }
        let look = {
            let mut l = self.l.lock();
            let due = l.looked.is_none_or(|t| t.elapsed() > LOOKS);
            if due {
                l.looked = Some(Instant::now())
            }
            due
        };
        if look {
            // (what is asked of a disk is asked without the list)
            let asked: Vec<Line> = self.l.lock().lines.iter().filter(|x| matches!(x.fault, Fault::Disk | Fault::Volume)).cloned().collect();
            let well: Vec<u64> = asked.iter().filter(|x| mended(x)).map(|x| x.no).collect();
            if !well.is_empty() {
                self.end(|x| well.contains(&x.no));
            }
        }
        self.l.lock().lines.clone()
    }
    /// What was wrong lately, the last one last.
    pub fn past(&self) -> Vec<Past> {
        self.l.lock().past.clone()
    }
    /// A file could not be written for want of room.
    pub fn full(&self, at: &Path) {
        let v = volume_of(at);
        let free = output::room(at).unwrap_or(0);
        let why = format!("no room for {} ({} MB free)", file_name(&at.to_string_lossy()), free / 1_000_000);
        self.tell_at(Fault::Disk, &v.to_string_lossy(), &why, at.parent().unwrap_or(at));
    }
    /// What a file of the project lies on is not there.
    pub fn away(&self, at: &str) {
        let v = volume_of(Path::new(at));
        // (what a file was found to be is remembered for a moment: the volume may be back; and what is said of it stays)
        if v.exists() || self.l.lock().lines.iter().any(|x| x.fault == Fault::Volume && Path::new(&x.what) == v) {
            return;
        }
        self.tell(Fault::Volume, &v.to_string_lossy(), &format!("{} is not mounted", v.display()));
    }
    /// The disk that the film itself lies on is looked for: as soon as a volume goes, with every save and beat of the lock, and when somebody asks what is wrong.
    pub fn film(&self, d: &Document) {
        let Some(v) = d.path().and_then(|p| pn_media::volume_root(&p)).filter(|v| !v.exists()) else { return };
        self.tell(Fault::Volume, &v.to_string_lossy(), &format!("{} is not mounted, and the project lies on it: what is not saved is kept on this Mac", v.display()));
    }
}
fn mended(x: &Line) -> bool {
    match x.fault {
        Fault::Disk => output::room(&x.at).is_some_and(|n| n >= ROOM),
        Fault::Volume => x.at.exists(),
        _ => false,
    }
}
/// The folder under which a volume lies: what a person knows it by. Of one that has gone the place where it was.
fn volume_of(p: &Path) -> PathBuf {
    if let Some(r) = pn_media::volume_root(p) {
        return r;
    }
    let m = sys::mounts();
    let own = m.iter().filter(|m| p.starts_with(&m.path) && !m.path.starts_with("/System/Volumes")).max_by_key(|m| m.path.len());
    own.map_or("/".into(), |m| PathBuf::from(&m.path))
}
/// Connects what is told for the whole process with the list of one engine.
pub(crate) fn connect(e: &Arc<crate::Engine>) {
    let of = |e: &Arc<crate::Engine>| Arc::downgrade(&e.health);
    let h = of(e);
    output::on_full(move |p| h.upgrade().map(|h| h.full(p)).is_some());
    let h = of(e);
    pn_gpu::on_short(move |on| {
        let Some(h) = h.upgrade() else { return false };
        match on {
            true => _ = h.tell(Fault::GpuMemory, "", "there is no memory of the GPU for what is drawn"),
            false => h.over(Fault::GpuMemory, None),
        }
        true
    });
    let w = Arc::downgrade(e);
    pn_media::pressure::on_change(move |l| {
        let Some(e) = w.upgrade() else { return false };
        e.cache.pressed(l);
        if l == 0 {
            e.health.over(Fault::Memory, None);
            return true;
        }
        pn_render::forget_pictures();
        pn_gpu::gpu().trim(0.0);
        e.health.tell(Fault::Memory, "", "the system has little memory left; Pounce keeps fewer pictures");
        true
    });
    gpu(e);
    let h = of(e);
    e.doc.on_kept(move |why| {
        let Some(h) = h.upgrade() else { return };
        match why {
            Some(w) => _ = h.tell(Fault::Unkept, "", w),
            None => h.over(Fault::Unkept, None),
        }
    });
    e.frames.set_health(&e.health);
    e.sound.set_health(&e.health);
}
/// The GPU gives up: what is kept of it is forgotten, playing goes on; and when that does not help the work is put on disk first.
fn gpu(e: &Arc<crate::Engine>) {
    use pn_gpu::lost::State;
    let e: Weak<crate::Engine> = Arc::downgrade(e);
    let since = Mutex::new(SystemTime::UNIX_EPOCH);
    pn_gpu::lost::on_change(move |s| {
        let Some(e) = e.upgrade() else { return false };
        match s {
            State::Lost => *since.lock() = SystemTime::now(),
            State::Well => {
                pn_render::forget_pictures();
                e.cache.forget_pictures();
                if e.health.list().iter().any(|l| l.fault == Fault::Gpu) {
                    e.health.over(Fault::Gpu, None)
                } else {
                    e.health.was(Fault::Gpu, "", *since.lock())
                }
                [&e.playback, &e.source].into_iter().for_each(|p| p.gpu_is_back());
            }
            State::Gone => {
                keep(&e.doc);
                e.health.tell(Fault::Gpu, "", "the GPU draws nothing, also after everything on it was made anew");
            }
        }
        true
    })
}
/// What is not in the file goes into the journal now, not when its turn comes.
pub(crate) fn keep(d: &Arc<Document>) {
    if let Err(e) = d.autosave_at_end(pn_model::keeper::A_WRITE) {
        loge!("health", "what is not saved could not be kept: {e:#}")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_fault_is_said_once_until_it_is_over() {
        let h = Health::default();
        let n = Arc::new(AtomicU64::new(0));
        let m = n.clone();
        h.on_change(move || drop(m.fetch_add(1, SeqCst)));
        assert_eq!((h.count(), h.rev(), h.list().len()), (0, 0, 0));
        assert!(h.tell(Fault::Sound, "A", "x") && !h.tell(Fault::Sound, "A", "x") && !h.tell(Fault::Sound, "A", "y"));
        assert_eq!((h.count(), h.rev(), n.load(SeqCst), h.list()[0].why.as_str()), (1, 2, 1, "y"));
        assert!(h.tell(Fault::Sound, "B", "x") && h.tell(Fault::Decoder, "", "x"));
        h.over(Fault::Sound, Some("A"));
        assert_eq!(h.list().iter().map(|l| (l.fault, l.what.as_str())).collect::<Vec<_>>(), [(Fault::Sound, "B"), (Fault::Decoder, "")]);
        h.over(Fault::Sound, None);
        h.over(Fault::Sound, None);
        assert_eq!((h.count(), h.past().len(), n.load(SeqCst)), (1, 2, 5));
        assert!(h.tell(Fault::Sound, "A", "x"), "another time it is news again");
        for i in 0..50 {
            h.was(Fault::Gpu, &i.to_string(), SystemTime::now())
        }
        assert_eq!((h.past().len(), h.past().last().unwrap().what.as_str()), (PAST, "49"));
    }
    #[test]
    fn a_disk_is_well_when_there_is_room() {
        let d = std::env::temp_dir().join(format!("pn-health-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let h = Health::default();
        output::simulate_full(&d, Some(1000));
        h.full(&d.join("x.mov"));
        let l = h.list();
        assert!(l.len() == 1 && l[0].why.contains("x.mov"), "{l:?}");
        std::thread::sleep(LOOKS + Duration::from_millis(50));
        assert_eq!(h.list().len(), 1, "it is still full");
        output::simulate_full(&d, None);
        std::thread::sleep(LOOKS + Duration::from_millis(50));
        assert_eq!((h.list().len(), h.past().len()), (0, 1), "somebody made room");
        std::fs::remove_dir(&d).unwrap();
        h.away("/Volumes/NO SUCH CARD/a/b.mov");
        std::thread::sleep(LOOKS + Duration::from_millis(50));
        let l = h.list();
        assert_eq!(l.iter().map(|l| l.what.as_str()).collect::<Vec<_>>(), ["/Volumes/NO SUCH CARD"]);
    }
}
