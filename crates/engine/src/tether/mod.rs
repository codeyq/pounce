//! Tethered shooting (photo-tether): a camera that is connected to this Mac is used from here. Its settings, its focus, what it sees now, and its button; what it takes is written into a
//! folder under the names that were asked for, from where it comes into an album (`watched`). One camera at a time. Nothing is looked for or opened by itself: somebody hands over a link.
pub mod camera;
pub mod mac;
pub mod ptp;
pub mod simulated;
pub use camera::{Camera, Focus, SETTINGS, Setting, Shot};
pub use ptp::Link;

use parking_lot::Mutex;
use pn_base::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// How often a camera is asked what it has and what it is set to.
const LOOK: Duration = Duration::from_millis(500);
/// Pictures of what it sees come no closer together (Sony's cameras ask for that).
const FRAME: Duration = Duration::from_millis(34);
/// Nothing that is asked of a camera takes longer.
const WAIT: Duration = Duration::from_secs(30);
/// A camera whose answers make no sense, or that refuses everything, for so long is let go.
const TROUBLE: Duration = Duration::from_secs(20);
/// Before a camera is let go: how long a picture that was asked for is waited for, beyond its exposure (a picture of 60 megapixels is there one to several seconds after its shutter); and for
/// how long nothing more may have come from one that keeps its pictures only until they are fetched: somebody at the camera has just pressed its button.
const LAST: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_secs(2);
/// And at most, whatever a camera says of its exposure.
const LONGEST: Duration = Duration::from_secs(120);
/// The time begins anew with each picture that comes, but not for ever: somebody may go on taking pictures.
const ENDLESS: Duration = Duration::from_secs(300);
/// What could not be written is tried again after `LOOK`, then less and less often, down to this.
const AGAIN: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Status {
    pub camera: String,
    /// Percent.
    pub battery: Option<i64>,
    pub settings: Vec<Setting>,
    /// It focuses by steps from here.
    pub steps: bool,
    /// It can show what it sees.
    pub sees: bool,
    /// What it sees is being shown.
    pub live: bool,
    /// Pictures that came.
    pub shots: usize,
    /// Pictures that are under way.
    pub waiting: usize,
    /// Pictures that came and could not be written into the folder yet: they are kept, and it is tried again.
    pub aside: usize,
    pub last: Option<PathBuf>,
    pub folder: PathBuf,
}
/// Where pictures go, and what they are called: the words of the names of an ingest (`ingest_presets::WORDS`); empty: as the camera calls them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct To {
    pub folder: PathBuf,
    pub name: String,
}
/// What the camera sees: a number that grows, and the picture.
pub type Seen = (u64, Arc<pn_media::Image>);
/// The largest picture of what a camera sees, in bytes of its pixels.
const LARGE: usize = 256 << 20;
enum Ask {
    Set(String, String),
    Focus(Focus),
    Shoot,
    Live(bool),
    End,
}
type Answer = Sender<Result<bool>>;
#[derive(Default)]
struct Shared {
    status: Mutex<Option<Status>>,
    seen: Mutex<Option<Seen>>,
    /// Why it ended by itself, or what went wrong, and how often something did.
    error: Mutex<(String, u64)>,
    /// Pictures that could not be written into their folders yet.
    aside: Mutex<Vec<Aside>>,
    /// When one last came: whoever waits for the last ones waits from then.
    came: Mutex<Option<Instant>>,
    told: Mutex<Vec<Box<dyn Fn() + Send>>>,
}
impl Shared {
    fn tell(&self) {
        self.told.lock().iter().for_each(|f| f())
    }
    fn wrong(&self, why: String) {
        logw!("tether", "{why}");
        let mut e = self.error.lock();
        *e = (why, e.1 + 1)
    }
}
/// A picture that could not be written where it goes: the place, and what has it meanwhile.
struct Aside {
    to: PathBuf,
    has: Has,
}
enum Has {
    /// A file in the library of this Mac.
    File(PathBuf),
    /// There is no room on this Mac either: nothing more is asked of the camera before it is written.
    Memory(Vec<u8>),
}
fn all_aside() -> PathBuf {
    support_path().join("Tethered")
}
/// Where pictures are kept that cannot be written into this folder.
fn aside(folder: &Path) -> PathBuf {
    all_aside().join(format!("{:016x}", hash64(folder.as_os_str().as_encoded_bytes(), 0)))
}
/// Which folder the pictures in a folder of those are for.
const FOR: &str = ".folder";
/// The pictures in such a folder.
fn kept_in(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.is_file() && !file_name(&f.to_string_lossy()).starts_with('.')).collect();
    v.sort();
    v
}
/// One of them comes into its folder. (Whether anything can be written there is known before it is read.)
fn brought(from: &Path, to: &Path) -> Result<PathBuf> {
    let f = pn_base::output::Output::clone_of(to, from, pn_base::output::Taken::Number)?.commit()?;
    let _ = std::fs::remove_file(from);
    // (the folder goes when it has nothing else)
    if let Some(d) = from.parent().filter(|d| kept_in(d).is_empty()) {
        let _ = std::fs::remove_file(d.join(FOR));
        let _ = std::fs::remove_dir(d);
    }
    Ok(f)
}
#[derive(Default)]
pub struct Tether {
    sh: Arc<Shared>,
    run: Mutex<Option<(Sender<(Ask, Answer)>, std::thread::JoinHandle<()>)>>,
    /// Cameras that stand in for those of this Mac (tests), by their names.
    stand_in: Mutex<Vec<(String, simulated::Simulated)>>,
    /// The cameras that were connected when somebody last asked for one and did not say which.
    several: Mutex<Vec<String>>,
}
impl Tether {
    pub fn stand_in(&self, c: simulated::Simulated) {
        *self.stand_in.lock() = vec![("Stand-in".into(), c)]
    }
    /// One more.
    pub fn stand_in_too(&self, name: &str, c: simulated::Simulated) {
        self.stand_in.lock().push((name.into(), c))
    }
    pub fn stands_in(&self) -> bool {
        !self.stand_in.lock().is_empty()
    }
    /// The cameras to choose from, where several are connected.
    pub fn several(&self) -> Vec<String> {
        self.several.lock().clone()
    }
    /// The way to the camera that is connected, or to the one of that name. (Only after the person's own press.)
    pub fn link(&self, name: Option<&str>) -> Result<Box<dyn Link>> {
        let there = self.stand_in.lock().clone();
        let found = match there.iter().find(|c| name.is_none_or(|n| c.0.eq_ignore_ascii_case(n))) {
            Some(_) if there.len() > 1 && name.is_none() => mac::Found::Several(there.into_iter().map(|c| c.0).collect()),
            Some(c) => mac::Found::One(c.1.boxed()),
            None => mac::camera(name)?,
        };
        match found {
            mac::Found::One(l) => Ok(l),
            mac::Found::Several(names) => {
                *self.several.lock() = names.clone();
                bail!("several cameras are connected to this Mac: {}. Say which one is meant (source)", names.join(", "))
            }
        }
    }
    pub fn status(&self) -> Option<Status> {
        self.sh.status.lock().clone()
    }
    /// What the camera sees now, while it is shown.
    pub fn seen(&self) -> Option<Seen> {
        self.sh.seen.lock().clone()
    }
    /// Why the last one ended by itself; empty: it did not.
    pub fn error(&self) -> String {
        self.sh.error.lock().0.clone()
    }
    /// How often something went wrong: the same words again are another time.
    pub fn errors(&self) -> u64 {
        self.sh.error.lock().1
    }
    /// Whoever shows it is told when something is another.
    pub fn listen(&self, f: impl Fn() + Send + 'static) {
        self.sh.told.lock().push(Box::new(f))
    }
    /// Uses the camera at the end of the link, until `end`.
    pub fn start(&self, link: Box<dyn Link>, to: To) -> Result<()> {
        let mut run = self.run.lock();
        ensure!(run.as_ref().is_none_or(|r| r.1.is_finished()), "a camera is connected already: end that first");
        crate::ingest_presets::check("name", &to.name)?;
        ensure!(to.folder.is_dir(), "{} is no folder", to.folder.display());
        self.sh.error.lock().0.clear();
        // (what could not be written into this folder the last time, also before Pounce was quit)
        {
            let mut l = self.sh.aside.lock();
            for f in kept_in(&aside(&to.folder)) {
                let name = f.file_name().map(PathBuf::from).unwrap_or_default();
                if !l.iter().any(|a| matches!(&a.has, Has::File(x) if *x == f)) {
                    l.push(Aside { to: to.folder.join(name), has: Has::File(f) })
                }
            }
        }
        let (tx, rx) = channel::<(Ask, Answer)>();
        let (ready, opened) = channel();
        let sh = self.sh.clone();
        let t = sys::spawn("pounce.tether", sys::Qos::UserInitiated, move || {
            let c = match Camera::open(link) {
                Ok(c) => c,
                Err(e) => return drop(ready.send(Err(e))),
            };
            *sh.status.lock() = Some(Status { folder: to.folder.clone(), ..Default::default() });
            let count = highest(&to);
            let mut w = Work { c, sh: sh.clone(), to, live: false, under_way: None, names: HashMap::new(), count, pictures: 0, came: Instant::now(), tried: None, blind: None };
            w.say();
            let _ = ready.send(Ok(()));
            if let Err(e) = w.run(&rx) {
                sh.wrong(format!("{e:#}"))
            }
            w.keep_what_is_left();
            drop(w);
            (*sh.status.lock(), *sh.seen.lock()) = (None, None);
            sh.tell()
        });
        let r = opened.recv_timeout(WAIT).unwrap_or_else(|_| Err(anyhow!("the camera does not answer")));
        if r.is_ok() {
            *run = Some((tx, t))
        }
        r
    }
    fn ask(&self, a: Ask) -> Result<bool> {
        let (tx, rx) = channel();
        let to = self.run.lock().as_ref().map(|r| r.0.clone()).context("no camera is connected")?;
        to.send((a, tx)).map_err(|_| anyhow!("no camera is connected"))?;
        rx.recv_timeout(WAIT).map_err(|e| match e {
            RecvTimeoutError::Timeout => anyhow!("the camera does not answer"),
            RecvTimeoutError::Disconnected => anyhow!("the camera is not connected any more"),
        })?
    }
    pub fn set(&self, id: &str, value: &str) -> Result<()> {
        self.ask(Ask::Set(id.into(), value.into())).map(drop)
    }
    /// Whether it found what it focuses on.
    pub fn focus(&self, f: Focus) -> Result<bool> {
        self.ask(Ask::Focus(f))
    }
    /// The button is pressed; the picture comes by itself.
    pub fn shoot(&self) -> Result<()> {
        self.ask(Ask::Shoot).map(drop)
    }
    pub fn live(&self, on: bool) -> Result<()> {
        self.ask(Ask::Live(on)).map(drop)
    }
    /// Lets the camera go, after what it has taken has come. False: there was none.
    pub fn end(&self) -> bool {
        let Some((to, t)) = self.run.lock().take() else { return false };
        let r = !t.is_finished() && to.send((Ask::End, channel().0)).is_ok();
        let began = Instant::now();
        // (as long as pictures come: what ends with the process is lost)
        let late = || self.sh.came.lock().map_or(began, |c| c.max(began)).elapsed() > LONGEST + WAIT;
        while !t.is_finished() && !late() {
            std::thread::sleep(Duration::from_millis(5))
        }
        r
    }
    /// Pictures that could not be written into their folders, of a camera that is not connected any more (also before Pounce was quit), come there where they can be by now. Those that are
    /// left: how many, for which folder.
    pub fn bring_in(&self) -> Vec<(PathBuf, usize)> {
        // (one that is connected does so itself, and none is meanwhile)
        let run = self.run.lock();
        if run.as_ref().is_some_and(|r| !r.1.is_finished()) {
            return vec![];
        }
        let mut left = vec![];
        for d in std::fs::read_dir(all_aside()).into_iter().flatten().flatten().map(|e| e.path()).filter(|d| d.is_dir()) {
            let Ok(to) = pn_base::bounded::text(&d.join(FOR), 64 << 10).map(PathBuf::from) else { continue };
            let all = kept_in(&d);
            // (where one cannot be written the others cannot)
            let done = all.iter().take_while(|f| to.is_dir() && brought(f, &to.join(f.file_name().unwrap_or_default())).is_ok()).count();
            if done < all.len() {
                left.push((to, all.len() - done))
            }
        }
        self.sh.aside.lock().retain(|a| matches!(&a.has, Has::File(f) if f.exists()) || matches!(a.has, Has::Memory(_)));
        left
    }
}
/// The highest number that pictures of these names have in the folder: a camera that is connected again goes on from there.
fn highest(to: &To) -> usize {
    // (the number, and anything, in the place of the other words)
    let Ok(p) = crate::ingest_presets::fill("name", to.name.trim(), &mut |w, _| Some(if w == "counter" { "\u{1}" } else { "\u{2}" }.into())) else { return 0 };
    if !p.contains('\u{1}') {
        return 0;
    }
    fn number(p: &[char], s: &[char]) -> Option<usize> {
        match p.first() {
            None => s.is_empty().then_some(0),
            Some('\u{1}') => {
                let n = s.iter().take(9).take_while(|c| c.is_ascii_digit()).count();
                (1..=n).rev().find_map(|k| number(&p[1..], &s[k..]).and_then(|_| s[..k].iter().collect::<String>().parse().ok()))
            }
            Some('\u{2}') => (0..=s.len()).find_map(|k| number(&p[1..], &s[k..])),
            Some(c) => s.first().filter(|x| *x == c).and_then(|_| number(&p[1..], &s[1..])),
        }
    }
    let p: Vec<char> = p.chars().collect();
    let names = std::fs::read_dir(&to.folder).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    names.filter_map(|n| number(&p, &file_stem(&n).chars().collect::<Vec<_>>())).max().unwrap_or(0)
}
struct Work {
    c: Camera,
    sh: Arc<Shared>,
    to: To,
    live: bool,
    /// Pictures that were asked for and have not come, and until when they are waited for.
    under_way: Option<(usize, Instant)>,
    /// What a picture of the camera's is called here, and which kinds of it came: camera RAW and the picture beside it are called the same. Another one of the same kind is another picture.
    names: HashMap<String, (String, Vec<String>)>,
    count: usize,
    /// Pictures that came, in how many files ever.
    pictures: usize,
    /// When the last one came.
    came: Instant,
    /// When those that could not be written were tried again, and how long after that they are.
    tried: Option<(Instant, Duration)>,
    /// When it last refused to show what it sees.
    blind: Option<Instant>,
}
impl Work {
    fn say(&self) {
        if let Some(s) = self.sh.status.lock().as_mut() {
            (s.camera, s.battery, s.settings) = (self.c.name(), self.c.battery(), self.c.settings());
            (s.steps, s.sees, s.live) = (self.c.steps(), self.c.sees(), self.live);
            (s.waiting, s.aside) = (self.under_way.map_or(0, |u| u.0), self.sh.aside.lock().len())
        }
        self.sh.tell()
    }
    fn run(&mut self, rx: &Receiver<(Ask, Answer)>) -> Result<()> {
        let (mut looked, mut n, mut trouble) = (Instant::now(), 0u64, None::<Instant>);
        loop {
            let pace = if self.live { FRAME } else if self.under_way.is_some() { Duration::from_millis(60) } else { LOOK };
            match rx.recv_timeout(pace) {
                Ok((Ask::End, a)) => {
                    let r = self.last_ones();
                    let _ = a.send(Ok(true));
                    return r;
                }
                Ok((what, a)) => {
                    let r = self.does(what);
                    self.say();
                    let _ = a.send(r);
                }
                Err(RecvTimeoutError::Timeout) => {}
                // (nobody has it any more)
                Err(RecvTimeoutError::Disconnected) => return self.last_ones(),
            }
            // (an answer that makes no sense, or a refusal, is one answer: the next may be right)
            match self.turn(&mut looked, &mut n) {
                Ok(()) => trouble = None,
                Err(e) if camera::is_gone(&e) => return Err(e),
                Err(e) if trouble.is_some_and(|t| t.elapsed() > TROUBLE) => {
                    // (what it has all the same)
                    let _ = self.last_ones();
                    return Err(e);
                }
                Err(e) => {
                    logw!("tether", "{e:#}");
                    trouble.get_or_insert_with(Instant::now);
                    looked = Instant::now();
                    std::thread::sleep(Duration::from_millis(60))
                }
            }
        }
    }
    fn turn(&mut self, looked: &mut Instant, n: &mut u64) -> Result<()> {
        if self.live && self.blind.is_none_or(|t| t.elapsed() >= LOOK) {
            match self.c.picture() {
                Ok(None) => {}
                Ok(Some(j)) => {
                    self.blind = None;
                    *n += 1;
                    // (one that cannot be read is left out: the next one comes at once)
                    match pn_media::stored_image(&j, LARGE) {
                        Ok(m) => *self.sh.seen.lock() = Some((*n, Arc::new(m))),
                        Err(e) => logw!("tether", "{e:#}"),
                    }
                    self.sh.tell()
                }
                Err(e) if camera::is_gone(&e) => return Err(e),
                // (somebody is in its menu: it shows nothing, and takes pictures all the same)
                Err(e) => {
                    if self.blind.is_none() {
                        logw!("tether", "{e:#}");
                        *self.sh.seen.lock() = None;
                        self.sh.tell()
                    }
                    self.blind = Some(Instant::now())
                }
            }
        }
        if looked.elapsed() >= LOOK || self.under_way.is_some() {
            let was = self.c.settings();
            self.come()?;
            // (somebody turned a wheel of the camera)
            self.c.look()?;
            *looked = Instant::now();
            if self.c.settings() != was {
                self.say()
            }
        }
        Ok(())
    }
    /// What was taken comes before the camera is let go.
    fn last_ones(&mut self) -> Result<()> {
        let most = (LAST + self.c.exposure()).min(LONGEST);
        let quiet = if self.c.forgets() { QUIET } else { Duration::ZERO };
        let began = Instant::now();
        loop {
            match self.come() {
                Err(e) if camera::is_gone(&e) => return Err(e),
                Err(e) => logw!("tether", "{e:#}"),
                Ok(()) => {}
            }
            // (those of a burst are developed one after the other: the time begins anew with each)
            let since = began.max(self.came).elapsed();
            let more = self.under_way.is_some() || self.c.waits();
            if !more && since >= quiet {
                return Ok(());
            }
            if since > most || began.elapsed() > ENDLESS {
                if more {
                    self.sh.wrong("the camera was let go before all of its pictures had come".into())
                }
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(60))
        }
    }
    fn does(&mut self, a: Ask) -> Result<bool> {
        match a {
            Ask::Set(id, v) => self.c.set(&id, &v).map(|_| true),
            Ask::Focus(f) => self.c.focus(f),
            Ask::Live(on) => {
                if on {
                    self.c.look()?;
                    ensure!(self.c.sees(), "{} does not show what it sees: cameras of Sony in the mode PC Remote do", self.c.name())
                }
                (self.live, self.blind) = (on, None);
                if !on {
                    *self.sh.seen.lock() = None
                }
                Ok(on)
            }
            Ask::Shoot => {
                self.c.shoot()?;
                let n = self.under_way.map_or(0, |u| u.0) + 1;
                self.under_way = Some((n, Instant::now() + self.c.patience()));
                Ok(true)
            }
            Ask::End => Ok(true),
        }
    }
    /// Whatever the camera took comes into the folder, one after the other.
    fn come(&mut self) -> Result<()> {
        self.try_again();
        let (mut some, mut r, was) = (false, Ok(()), self.pictures);
        // (where there is no room for one, the others are safest in the camera. As many as there are, but for a camera that has no end of them)
        for _ in 0..500 {
            if self.sh.aside.lock().iter().any(|a| matches!(a.has, Has::Memory(_))) {
                break;
            }
            match self.c.next() {
                Ok(Some(s)) => self.keep(s),
                Ok(None) => match self.c.lost() {
                    Some(w) => {
                        self.pictures += 1;
                        self.lost(w)
                    }
                    None => break,
                },
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
            some = true
        }
        if some {
            self.came = Instant::now();
            *self.sh.came.lock() = Some(self.came)
        } else if r.is_ok() && self.c.forgets() && !self.c.waits() && self.came.elapsed() >= QUIET {
            // (a camera without a card may call every picture the same: RAW comes right behind the picture beside it, while the camera says that there is more. What comes later is another one)
            self.names.clear()
        }
        if let Some((n, until)) = self.under_way {
            // (camera RAW and the picture beside it are one)
            let came = self.pictures - was;
            if came > 0 {
                self.under_way = (n > came).then_some((n - came.min(n), until))
            } else if Instant::now() > until {
                self.under_way = None;
                self.sh.wrong("the camera was told to take a picture, and none came".into())
            }
            self.say()
        } else if some {
            self.say()
        }
        r
    }
    /// A picture did not come whole: what came of one that the camera has let go is kept beside, and that is said.
    fn lost(&mut self, why: String) {
        let part = self.c.part().and_then(|s| {
            let name = clean(&s.name);
            self.put_aside("Not whole", &name, &s.data).ok()
        });
        self.sh.wrong(part.map_or(why.clone(), |f| format!("{why}; what came is kept in {}", with_tilde(&f.to_string_lossy()))))
    }
    /// A picture that came is in its folder, or it is kept until it can be: the camera may have let it go.
    fn keep(&mut self, s: Shot) {
        let to = self.named(&s.name);
        let e = match pn_base::output::write_output(&to, &s.data, pn_base::output::Taken::Number) {
            Ok(f) => return self.written(f),
            Err(e) => e,
        };
        let name = file_name(&to.to_string_lossy()).to_string();
        let (has, kept) = match self.put_aside("", &name, &s.data) {
            Ok(f) => (Has::File(f.clone()), format!("it is kept in {} and comes into the folder when it can be written", with_tilde(&f.to_string_lossy()))),
            Err(_) => (Has::Memory(s.data), "there is no room on this Mac either: it is kept in memory, and the camera keeps the others, until there is room".into()),
        };
        self.sh.aside.lock().push(Aside { to, has });
        self.sh.wrong(format!("{name} could not be written: {e:#}; {kept}"));
        self.tried = Some((Instant::now(), LOOK))
    }
    /// Into the library of this Mac; `sub`: what stays there.
    fn put_aside(&self, sub: &str, name: &str, data: &[u8]) -> Result<PathBuf> {
        let of = aside(&self.to.folder);
        let d = of.join(sub);
        std::fs::create_dir_all(&d)?;
        // (for when Pounce was quit meanwhile: `Tether::bring_in`)
        if !of.join(FOR).exists()
            && let Err(e) = write_atomic(&of.join(FOR), self.to.folder.as_os_str().as_encoded_bytes())
        {
            logw!("tether", "{e:#}")
        }
        pn_base::output::write_own(&d.join(name), data, pn_base::output::Taken::Number)
    }
    fn written(&self, f: PathBuf) {
        if let Some(x) = self.sh.status.lock().as_mut() {
            (x.shots, x.last) = (x.shots + 1, Some(f))
        }
    }
    /// What could not be written before is tried again.
    fn try_again(&mut self) {
        if self.sh.aside.lock().is_empty() || self.tried.is_some_and(|(t, wait)| t.elapsed() < wait) {
            return;
        }
        let (mut left, mut shut) = (vec![], false);
        let all = std::mem::take(&mut *self.sh.aside.lock());
        let n = all.len();
        for a in all {
            // (one of another folder waits for that; where one cannot be written the others cannot)
            if shut || a.to.parent() != Some(&*self.to.folder) {
                left.push(a);
                continue;
            }
            let r = match &a.has {
                Has::Memory(d) => pn_base::output::write_output(&a.to, d, pn_base::output::Taken::Number),
                // (somebody has taken it out by hand)
                Has::File(f) if !f.exists() => continue,
                Has::File(f) => brought(f, &a.to),
            };
            match r {
                Ok(f) => self.written(f),
                Err(_) => {
                    shut = true;
                    left.push(a)
                }
            }
        }
        let done = n > left.len();
        let wait = if done { LOOK } else { self.tried.map_or(LOOK, |t| (t.1 * 2).min(AGAIN)) };
        self.tried = Some((Instant::now(), wait));
        if done && left.is_empty() {
            self.sh.error.lock().0.clear()
        }
        self.sh.aside.lock().extend(left);
        if done {
            self.say()
        }
    }
    /// The camera is gone: what is in memory alone goes into the library, where there is room by now.
    fn keep_what_is_left(&mut self) {
        self.tried = None;
        self.try_again();
        for a in self.sh.aside.lock().iter_mut() {
            if let Has::Memory(d) = &a.has
                && let Ok(f) = self.put_aside("", file_name(&a.to.to_string_lossy()), d)
            {
                a.has = Has::File(f)
            }
        }
    }
    /// Where a picture goes that the camera calls so.
    fn named(&mut self, name: &str) -> PathBuf {
        let name = clean(name);
        let (stem, ext) = (file_stem(&name).to_string(), file_ext(&name));
        let called = match self.names.get_mut(&stem).filter(|n| !n.1.contains(&ext)) {
            // (the RAW of a picture that came, or the other way round)
            Some((called, kinds)) => {
                kinds.push(ext.clone());
                called.clone()
            }
            None => {
                self.pictures += 1;
                let called = self.free(&stem);
                self.names.insert(stem, (called.clone(), vec![ext.clone()]));
                called
            }
        };
        self.to.folder.join(format!("{called}.{ext}"))
    }
    /// The name of a new picture, which nothing in the folder has, of no kind: what is beside it is of it.
    fn free(&mut self, stem: &str) -> String {
        let low = |s: &str| s.to_lowercase();
        let mut there: std::collections::HashSet<String> = std::fs::read_dir(&self.to.folder).into_iter().flatten().flatten().map(|e| low(file_stem(&e.file_name().to_string_lossy()))).collect();
        there.extend(self.sh.aside.lock().iter().map(|a| low(file_stem(&a.to.to_string_lossy()))));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let (t, camera, mut counted) = (sys::local_time(now), self.c.name(), false);
        let part = |a: usize, b: usize| t.get(a..b).unwrap_or("").to_string();
        let template = self.to.name.trim().to_string();
        for _ in 0..100_000 {
            let n = self.count + 1;
            let s = crate::ingest_presets::fill("name", &template, &mut |w, digits| {
                counted |= w == "counter";
                Some(match w {
                    "name" => stem.to_string(),
                    "camera" => camera.clone(),
                    "date" => part(0, 10),
                    "time" => part(11, 19).replace(':', ""),
                    "year" => part(0, 4),
                    "month" => part(5, 7),
                    "day" => part(8, 10),
                    "hour" => part(11, 13),
                    "minute" => part(14, 16),
                    "second" => part(17, 19),
                    "counter" => format!("{n:0digits$}"),
                    _ => return None,
                })
            })
            .unwrap_or_default();
            let s = pn_base::plain::name(&s.replace(['/', '\\', ':'], "-"), 120);
            let s = s.trim_start_matches('.');
            let s = if s.is_empty() { stem } else { s };
            self.count = n;
            if !there.contains(&low(s)) {
                return s.to_string();
            }
            // (without a number in its name: a number behind it)
            if !counted {
                return (2..).map(|k| format!("{s} {k}")).find(|x| !there.contains(&low(x))).unwrap_or_default();
            }
        }
        stem.to_string()
    }
}
/// What a camera calls a picture is a name, and no way to somewhere.
fn clean(name: &str) -> String {
    let name = pn_base::plain::name(&name.replace(['/', '\\', ':'], "-"), 120);
    let name = name.trim_start_matches('.');
    let (stem, ext) = (file_stem(name), Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "jpg".into()));
    format!("{}.{ext}", if stem.is_empty() { "Photo" } else { stem })
}
